//! **删除账本（墓碑记录）**：永久删除后只保留必要元数据，不保存 TOML 正文与参数快照。
//!
//! 落点：`<appDataDir>/run/deleted-presets.json`。它不是归档、不是备份、不可参与参数对比；
//! 只用于历史展示（用户知道某份预设曾经存在过）与清理机制。

use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use postprocess::diag::messages;

use crate::error::AppError;

use super::catalog::hex;
use super::identity::PresetIdentity;
use super::recovery::RecoveryEntry;

pub const LEDGER_REL: &str = "run/deleted-presets.json";
const LEDGER_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedPresetRecord {
    pub id: String,
    #[serde(default)]
    pub pid: Option<String>,
    #[serde(default)]
    pub logical_key: Option<String>,
    pub name: String,
    #[serde(default)]
    pub machine: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    pub original_path: String,
    #[serde(default)]
    pub sha256: Option<String>,
    pub deleted_at: u64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LedgerFile {
    #[serde(default = "schema")]
    schema: u32,
    #[serde(default)]
    entries: Vec<DeletedPresetRecord>,
}

fn schema() -> u32 {
    LEDGER_SCHEMA
}

impl Default for LedgerFile {
    fn default() -> Self {
        Self {
            schema: LEDGER_SCHEMA,
            entries: Vec::new(),
        }
    }
}

fn ledger_path(root: &Path) -> std::path::PathBuf {
    root.join(LEDGER_REL)
}

fn load(root: &Path) -> Result<LedgerFile, AppError> {
    let path = ledger_path(root);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LedgerFile::default()),
        Err(e) => {
            return Err(AppError::io(messages::text("ui.recovery.read_failed", &[]))
                .with_detail(e.to_string()))
        }
    };
    serde_json::from_slice::<LedgerFile>(&bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.recovery.corrupt", &[])).with_detail(e.to_string())
    })
}

fn save(root: &Path, ledger: &LedgerFile) -> Result<(), AppError> {
    let path = ledger_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?;
    }
    let body = serde_json::to_vec_pretty(ledger).map_err(|e| {
        AppError::io(messages::text("ui.recovery.manifest_write_failed", &[]))
            .with_detail(e.to_string())
    })?;
    crate::fsx::atomic::atomic_write(&path, &body)
}

/// 列出永久删除记录（最新删除的在前）。
pub fn list(root: &Path) -> Result<Vec<DeletedPresetRecord>, AppError> {
    let mut entries = load(root)?.entries;
    entries.sort_by(|a, b| {
        b.deleted_at
            .cmp(&a.deleted_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(entries)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 永久删除回收条目时写入一条墓碑记录（只存元数据）。
pub fn record_purged(
    root: &Path,
    entry: &RecoveryEntry,
    sha256: Option<&str>,
) -> Result<DeletedPresetRecord, AppError> {
    let identity: Option<PresetIdentity> = entry
        .preset_identity
        .as_ref()
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let asset_key = identity
        .as_ref()
        .and_then(|i| {
            i.current_version
                .as_ref()
                .and_then(|v| v.asset_key.clone())
                .or_else(|| i.upstream.as_ref().and_then(|u| u.asset_key.clone()))
        });
    let (mut machine, mut version) = match asset_key.as_deref().and_then(|k| k.split_once('/')) {
        Some((m, v)) => (Some(m.to_owned()), Some(v.to_owned())),
        None => (None, None),
    };
    if machine.is_none() || version.is_none() {
        let path = super::recovery::recovery_dir(root)
            .join(&entry.id)
            .join(&entry.file_name);
        if let Ok(text) = std::fs::read_to_string(&path) {
            if machine.is_none() {
                machine = super::provenance::parse_machine_from_content(&text);
            }
            if version.is_none() {
                version = super::provenance::parse_variant_from_content(&text);
            }
        }
    }
    let sha = sha256.map(str::to_owned).or_else(|| {
        let path = super::recovery::recovery_dir(root)
            .join(&entry.id)
            .join(&entry.file_name);
        std::fs::read(&path)
            .ok()
            .map(|b| hex(&Sha256::digest(&b)))
    });
    let record = DeletedPresetRecord {
        id: format!("deleted_{}", uuid::Uuid::now_v7()),
        pid: identity.as_ref().map(|i| i.id.clone()),
        logical_key: identity.as_ref().and_then(|i| i.logical_key.clone()),
        name: entry.file_name.clone(),
        machine,
        version,
        original_path: entry.path.clone(),
        sha256: sha,
        deleted_at: now_secs(),
        reason: "permanent_delete".to_owned(),
    };
    let mut ledger = load(root)?;
    ledger.schema = LEDGER_SCHEMA;
    ledger.entries.push(record.clone());
    save(root, &ledger)?;
    Ok(record)
}

/// 清除一条删除记录。
pub fn remove(root: &Path, id: &str) -> Result<bool, AppError> {
    let mut ledger = load(root)?;
    let before = ledger.entries.len();
    ledger.entries.retain(|e| e.id != id);
    let changed = ledger.entries.len() != before;
    if changed {
        save(root, &ledger)?;
    }
    Ok(changed)
}

/// 清除全部删除记录（用户主动清理，避免账本无限增长）。
pub fn clear(root: &Path) -> Result<usize, AppError> {
    let ledger = load(root)?;
    let count = ledger.entries.len();
    if count > 0 {
        save(root, &LedgerFile::default())?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tombstone_only_keeps_metadata_and_can_clear() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let entry = RecoveryEntry {
            id: "1-abcd".to_owned(),
            path: "presets-local/old/A1.toml".to_owned(),
            file_name: "A1.toml".to_owned(),
            deleted_at: 10,
            provenance: None,
            has_origin: false,
            preset_identity: None,
            snapshot: Default::default(),
        };
        let rec = record_purged(root, &entry, Some("abc")).unwrap();
        assert!(rec.id.starts_with("deleted_"));
        assert_eq!(rec.name, "A1.toml");
        assert_eq!(rec.sha256.as_deref(), Some("abc"));
        assert_eq!(rec.reason, "permanent_delete");
        let raw = std::fs::read_to_string(ledger_path(root)).unwrap();
        assert!(!raw.contains("offset_x"));
        assert_eq!(list(root).unwrap().len(), 1);
        assert_eq!(clear(root).unwrap(), 1);
        assert!(list(root).unwrap().is_empty());
    }
}
