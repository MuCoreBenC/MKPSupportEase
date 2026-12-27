//! **逻辑预设显示名索引**（`run/logical-presets.json`）。
//!
//! 逻辑预设的名称是共享显示名，可跨分支生效；它**不写进任何实例的 TOML 文件字节**，
//! 也不改上游文件名 / 远端路径。本地文件名仍属于各自实例。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::AppError;

pub const LOGICAL_PRESETS_REL: &str = "run/logical-presets.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogicalPresetEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    #[serde(default)]
    entries: BTreeMap<String, LogicalPresetEntry>,
}

fn path_of(root: &Path) -> std::path::PathBuf {
    root.join(LOGICAL_PRESETS_REL)
}

pub fn load(root: &Path) -> BTreeMap<String, LogicalPresetEntry> {
    std::fs::read_to_string(path_of(root))
        .ok()
        .and_then(|t| serde_json::from_str::<Store>(&t).ok())
        .map(|s| s.entries)
        .unwrap_or_default()
}

fn save(root: &Path, entries: BTreeMap<String, LogicalPresetEntry>) -> Result<(), AppError> {
    let file = path_of(root);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?;
    }
    let body = serde_json::to_vec_pretty(&Store { entries }).map_err(|e| {
        AppError::internal("逻辑预设名称索引写不出来".to_owned()).with_detail(e.to_string())
    })?;
    crate::fsx::atomic::atomic_write(&file, &body)
}

/// 设置逻辑预设显示名；传空串 = 清除覆盖（回落到目录版本名 / 文件名）。
pub fn set_display_name(
    root: &Path,
    logical_key: &str,
    name: Option<&str>,
) -> Result<LogicalPresetEntry, AppError> {
    let key = logical_key.trim();
    if key.is_empty() {
        return Err(AppError::invalid_argument("缺少逻辑预设键".to_owned()));
    }
    let mut entries = load(root);
    let clean = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let entry = LogicalPresetEntry {
        display_name: clean,
        updated_at: crate::runtime::identity::now_unix(),
    };
    if entry.display_name.is_none() {
        entries.remove(key);
    } else {
        entries.insert(key.to_owned(), entry.clone());
    }
    save(root, entries)?;
    Ok(entry)
}

pub fn display_name(root: &Path, logical_key: &str) -> Option<String> {
    load(root)
        .get(logical_key)
        .and_then(|e| e.display_name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_is_stored_outside_instance_files() {
        let dir = tempfile::tempdir().unwrap();
        let got = set_display_name(dir.path(), "A1_MINI/COMPAT_DELBC", Some("涂胶测试")).unwrap();
        assert_eq!(got.display_name.as_deref(), Some("涂胶测试"));
        assert_eq!(
            display_name(dir.path(), "A1_MINI/COMPAT_DELBC").as_deref(),
            Some("涂胶测试")
        );
        set_display_name(dir.path(), "A1_MINI/COMPAT_DELBC", None).unwrap();
        assert!(display_name(dir.path(), "A1_MINI/COMPAT_DELBC").is_none());
    }
}
