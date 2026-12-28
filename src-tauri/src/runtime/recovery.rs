//! **回收站**：删掉的用户预设进这里，而不是真的消失；它是生命周期的唯一保留区。
//!
//! # 一个条目里有什么
//!
//! ```text
//! recovery/<id>/
//!   <file_name>                 用户删掉那一份（删那一刻的字节）
//!   <file_name>.origin.toml     它的原文镜像（「恢复默认值」退回去的那份）
//!   recovery.json               { path, file_name, deleted_at, provenance, has_origin, presetIdentity, snapshot }
//! ```
//!
//! `snapshot` 保存删除那一刻的备注覆盖、参数决定与来源、修改历史、参数草稿与文本编辑草稿。
//! 恢复 = 把文件、镜像、来源账、身份与管理记录搬回原位，**不自动设为使用中**。
//! 回收站不按时间或条数自动清理；只有用户手动永久删除 / 清空时才移除条目。
//! 清理只动回收目录，不碰 `content/`（内容是否还在由 [`super::content::gc`] 的引用检查决定）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;
use postprocess::diag::messages;

use super::app_state::{ParamDecision, ParamOrigin};
use super::catalog::hex;
use super::history::HistoryFile;
use super::source_ledger::LocalProvenance;
use super::state::{ActiveOrigin, DraftSubject, PresetDraft, PresetTextDraft};

/// 回收区的目录名。相对**内部根**。
pub const RECOVERY_DIR: &str = "recovery";

/// 兼容旧常量：新生命周期不再按时间 / 条数自动清理回收站。
pub const KEEP_DAYS: u64 = 0;
pub const KEEP_COUNT: usize = 0;

/// 删除那一刻随文件一起保留的管理记录快照（恢复时还原）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverySnapshot {
    /// 备注覆盖账（键 = path / contentId / pid 等历史键）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub remarks: BTreeMap<String, String>,
    /// 逐参数决定账（按原来的键保存）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_decisions: BTreeMap<String, BTreeMap<String, ParamDecision>>,
    /// 逐参数上次云端值（按原来的键保存）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_origins: BTreeMap<String, BTreeMap<String, ParamOrigin>>,
    /// 修改历史（键 = 原始 history 落盘键）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub history: BTreeMap<String, HistoryFile>,
    /// 参数草稿（若删除时正改着这一份）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_draft: Option<PresetDraft>,
    /// 文本编辑草稿（若删除时正文编辑器正改着这一份）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_draft: Option<PresetTextDraft>,
}

impl RecoverySnapshot {
    pub fn is_empty(&self) -> bool {
        self.remarks.is_empty()
            && self.param_decisions.is_empty()
            && self.param_origins.is_empty()
            && self.history.is_empty()
            && self.preset_draft.is_none()
            && self.text_draft.is_none()
    }

    /// 清除 live 账目时用到的全部键（含别名）。
    pub fn cleanup_keys(&self) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        keys.extend(self.remarks.keys().cloned());
        keys.extend(self.param_decisions.keys().cloned());
        keys.extend(self.param_origins.keys().cloned());
        keys
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryEntry {
    /// 目录名（时间戳 + 路径短哈希）
    pub id: String,
    /// 原相对路径（`presets-local/xxx.toml`）
    pub path: String,
    pub file_name: String,
    /// 删除时刻（UTC epoch 秒）
    pub deleted_at: u64,
    /// 删除那一刻的来源账（恢复时原样写回）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<LocalProvenance>,
    /// 有没有一起收进来的原文镜像
    pub has_origin: bool,
    /// 删除那一刻的稳定身份快照（恢复时拿回同一个 ID；旧条目没有 ⇒ 按文件/路径重新登记）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_identity: Option<serde_json::Value>,
    /// 删除那一刻的备注 / 参数决定 / 历史 / 草稿快照（旧条目为空）
    #[serde(default, skip_serializing_if = "RecoverySnapshot::is_empty")]
    pub snapshot: RecoverySnapshot,
}

pub fn recovery_dir(root: &Path) -> PathBuf {
    root.join(RECOVERY_DIR)
}

fn entry_dir(root: &Path, id: &str) -> PathBuf {
    recovery_dir(root).join(id)
}

fn manifest_path(root: &Path, id: &str) -> PathBuf {
    entry_dir(root, id).join("recovery.json")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn short_hash(path: &str) -> String {
    hex(&Sha256::digest(path.as_bytes()))[..8].to_owned()
}

/// 读一条回收记录。
pub fn read(root: &Path, id: &str) -> Result<Option<RecoveryEntry>, AppError> {
    let bytes = match std::fs::read(manifest_path(root, id)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(AppError::io(messages::text("ui.recovery.read_failed", &[]))
                .with_detail(e.to_string()));
        }
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|e| {
        AppError::corrupted(messages::text("ui.recovery.corrupt", &[])).with_detail(e.to_string())
    })
}

/// 列出所有回收条目（最新删除的在前）。
pub fn list(root: &Path) -> Vec<RecoveryEntry> {
    let dir = recovery_dir(root);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<RecoveryEntry> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            read(root, &id).ok().flatten()
        })
        .collect();
    out.sort_by(|a, b| {
        b.deleted_at
            .cmp(&a.deleted_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// 删除前采集管理记录与草稿快照（纯读取，不改任何状态）。
pub fn snapshot_of(
    root: &Path,
    user_root: &Path,
    path: &str,
    content_id: Option<&str>,
    identity: Option<&super::identity::PresetIdentity>,
) -> RecoverySnapshot {
    let mut keys = BTreeSet::new();
    keys.insert(path.to_owned());
    if let Some(cid) = content_id.map(str::trim).filter(|s| !s.is_empty()) {
        keys.insert(cid.to_owned());
    }
    if let Some(id) = identity {
        keys.insert(id.id.clone());
        for cid in &id.aliases.content_ids {
            keys.insert(cid.clone());
        }
        for p in &id.aliases.paths {
            keys.insert(p.clone());
        }
    }

    let mut snapshot = RecoverySnapshot::default();
    for key in &keys {
        if let Some(remark) = super::remarks::get(user_root, key) {
            snapshot.remarks.insert(key.clone(), remark);
        }
        if let Ok(decisions) = super::app_state::param_decisions(root, key) {
            if !decisions.is_empty() {
                snapshot.param_decisions.insert(key.clone(), decisions);
            }
        }
        if let Ok(origins) = super::app_state::param_origins(root, key) {
            if !origins.is_empty() {
                snapshot.param_origins.insert(key.clone(), origins);
            }
        }
        let hkey = super::history::key_of("local", key);
        if let Ok(file) = super::history::read(root, &hkey) {
            if !file.entries.is_empty() || file.batches > 0 || !file.prev_saved.is_empty() {
                snapshot.history.entry(hkey).or_insert(file);
            }
        }
    }
    if let Ok(Some(draft)) = super::app_state::draft(root) {
        if draft.origin == ActiveOrigin::Local
            && (draft.path.as_deref() == Some(path)
                || content_id.is_some() && draft.content_id.as_deref() == content_id)
        {
            snapshot.preset_draft = Some(draft);
        }
    }
    if let Ok(Some(text_draft)) = super::app_state::text_draft(root) {
        if text_draft.path == path {
            snapshot.text_draft = Some(text_draft);
        }
    }
    snapshot
}

/// **把一份用户文件收进回收站**（附带管理记录快照）。
pub fn create(
    root: &Path,
    user_root: &Path,
    path: &str,
    provenance: Option<LocalProvenance>,
) -> Result<RecoveryEntry, AppError> {
    create_with_snapshot(
        root,
        user_root,
        path,
        provenance,
        RecoverySnapshot::default(),
    )
}

/// **把一份用户文件连同管理记录快照收进回收站**。
///
/// 顺序：先写回收副本与清单，成功之后再删原文件。任何一步写失败都保留原文件；
/// 删原文件失败时把刚建的回收目录清掉，不留下"两边都有"的半成品。
pub fn create_with_snapshot(
    root: &Path,
    user_root: &Path,
    path: &str,
    provenance: Option<LocalProvenance>,
    snapshot: RecoverySnapshot,
) -> Result<RecoveryEntry, AppError> {
    super::local::check_local_prefix(path)?;
    let source = crate::fsx::paths::resolve_in(user_root, path)?;
    let bytes = std::fs::read(&source).map_err(|e| {
        AppError::io(messages::text("ui.recovery.source_read_failed", &[]))
            .with_detail(e.to_string())
    })?;

    let origin = super::baseline::read_origin_bytes(root, path)
        .ok()
        .flatten();

    let deleted_at = now_secs();
    let mut id = format!("{deleted_at}-{}", short_hash(path));
    let mut n = 1;
    while entry_dir(root, &id).exists() {
        id = format!("{deleted_at}-{}-{n}", short_hash(path));
        n += 1;
    }
    let dir = entry_dir(root, &id);
    std::fs::create_dir_all(&dir).map_err(|e| {
        AppError::io(messages::text("ui.recovery.dir_create_failed", &[]))
            .with_detail(e.to_string())
    })?;

    let file_name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.rsplit('/').next().unwrap_or("preset.toml").to_owned());
    let file_dst = dir.join(&file_name);
    crate::fsx::atomic::atomic_write(&file_dst, &bytes)?;
    if let Some(origin_bytes) = &origin {
        crate::fsx::atomic::atomic_write(
            &dir.join(format!("{file_name}.origin.toml")),
            origin_bytes,
        )?;
    }

    let entry = RecoveryEntry {
        id: id.clone(),
        path: path.to_owned(),
        file_name,
        deleted_at,
        provenance,
        has_origin: origin.is_some(),
        preset_identity: None,
        snapshot,
    };
    let manifest = serde_json::to_vec_pretty(&entry).map_err(|e| {
        AppError::io(messages::text("ui.recovery.manifest_write_failed", &[]))
            .with_detail(e.to_string())
    })?;
    crate::fsx::atomic::atomic_write(&manifest_path(root, &id), &manifest)?;

    /* 清单落好之后才动原文件；失败就把刚建的目录撤掉 */
    if let Err(e) = std::fs::remove_file(&source) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(
            AppError::io(messages::text("ui.recovery.delete_failed", &[]))
                .with_detail(e.to_string()),
        );
    }
    let _ = super::baseline::remove_origin_copy(root, path);
    Ok(entry)
}

/// **从回收站恢复**：文件回到原路径、镜像回去、来源账写回，**不自动设为使用中**。
/// 把删除那一刻的身份快照随回收条目存下（恢复时原样放回）。
pub fn attach_identity(
    root: &Path,
    id: &str,
    identity: &crate::runtime::identity::PresetIdentity,
) -> Result<(), AppError> {
    let Some(mut entry) = read(root, id)? else {
        return Ok(());
    };
    entry.preset_identity = serde_json::to_value(identity).ok();
    let manifest = serde_json::to_vec_pretty(&entry)
        .map_err(|e| AppError::io(format!("回收身份快照写不出来：{e}")))?;
    crate::fsx::atomic::atomic_write(&manifest_path(root, id), &manifest)
}

pub fn restore(root: &Path, user_root: &Path, id: &str) -> Result<RecoveryEntry, AppError> {
    let entry = read(root, id)?
        .ok_or_else(|| AppError::not_found(messages::text("ui.recovery.not_found", &[])))?;
    super::local::check_local_prefix(&entry.path)?;
    let target = crate::fsx::paths::resolve_in(user_root, &entry.path)?;
    if target.exists() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.recovery.name_taken",
            &[],
        )));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::io(messages::text("ui.recovery.restore_dir_failed", &[]))
                .with_detail(e.to_string())
        })?;
    }
    let src = entry_dir(root, id).join(&entry.file_name);
    let bytes = std::fs::read(&src).map_err(|e| {
        AppError::io(messages::text("ui.recovery.copy_read_failed", &[])).with_detail(e.to_string())
    })?;
    crate::fsx::atomic::atomic_write(&target, &bytes)?;

    if entry.has_origin {
        if let Ok(Some(origin_bytes)) =
            std::fs::read(entry_dir(root, id).join(format!("{}.origin.toml", entry.file_name)))
                .map(Some)
        {
            if let Ok(dst) = super::baseline::origin_path(root, &entry.path) {
                if let Some(parent) = dst.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = crate::fsx::atomic::atomic_write(&dst, &origin_bytes);
            }
        }
    }

    if let Some(provenance) = &entry.provenance {
        super::source_ledger::restore(root, provenance)?;
    }
    restore_snapshot(root, user_root, &entry.snapshot)?;
    std::fs::remove_dir_all(entry_dir(root, id)).map_err(|e| {
        AppError::io(messages::text("ui.recovery.dir_remove_failed", &[]))
            .with_detail(e.to_string())
    })?;
    Ok(entry)
}

fn restore_snapshot(
    root: &Path,
    user_root: &Path,
    snapshot: &RecoverySnapshot,
) -> Result<(), AppError> {
    for (key, remark) in &snapshot.remarks {
        super::remarks::set(user_root, key, Some(remark))?;
    }
    for (key, book) in &snapshot.param_decisions {
        let entries: Vec<(String, ParamDecision)> =
            book.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        super::app_state::record_param_decisions(root, key, &entries)?;
    }
    for (key, book) in &snapshot.param_origins {
        let entries: Vec<(String, ParamOrigin)> =
            book.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        super::app_state::record_param_origins(root, key, &entries)?;
    }
    for (key, file) in &snapshot.history {
        super::history::write(root, key, file)?;
    }
    if let Some(draft) = &snapshot.preset_draft {
        let subject = DraftSubject {
            origin: draft.origin,
            file_name: draft.source_file_name.clone(),
            path: draft.path.clone(),
            content_id: draft.content_id.clone(),
        };
        super::app_state::set_draft(root, &subject, &draft.source_sha256, &draft.text)?;
    }
    if let Some(text_draft) = &snapshot.text_draft {
        super::app_state::set_text_draft(
            root,
            &text_draft.file_name,
            &text_draft.path,
            &text_draft.text,
        )?;
    }
    Ok(())
}

/// 永久删掉一条（先写墓碑记录，再删回收目录）。
pub fn purge(root: &Path, id: &str) -> Result<(), AppError> {
    let dir = entry_dir(root, id);
    if !dir.exists() {
        return Ok(());
    }
    let entry = match read(root, id)? {
        Some(e) => e,
        None => {
            return std::fs::remove_dir_all(&dir).map_err(|e| AppError::io(e.to_string()));
        }
    };
    let file = dir.join(&entry.file_name);
    let sha = std::fs::read(&file).ok().map(|b| hex(&Sha256::digest(&b)));
    super::deleted_presets::record_purged(root, &entry, sha.as_deref())?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(
            AppError::io(messages::text("ui.recovery.entry_remove_failed", &[]))
                .with_detail(e.to_string()),
        ),
    }
}

/// 清空回收站（用户明确点的动作）。
pub fn empty(root: &Path) -> Result<usize, AppError> {
    let mut n = 0;
    for entry in list(root) {
        purge(root, &entry.id)?;
        n += 1;
    }
    Ok(n)
}

/// 兼容旧调用：新生命周期不自动清理回收站；只由用户手动永久删除 / 清空。
pub fn cleanup(_root: &Path) -> usize {
    0
}

/// 回收条目带来的内容引用（`content::gc` 用）。
pub fn referenced_shas(root: &Path) -> std::collections::HashSet<String> {
    list(root)
        .into_iter()
        .filter_map(|e| e.provenance.and_then(|p| p.source_sha256))
        .map(|s| s.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::atomic::atomic_write;

    fn put(user: &Path, rel: &str, text: &str) {
        let path = crate::fsx::paths::resolve_in(user, rel).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        atomic_write(&path, text.as_bytes()).unwrap();
    }

    #[test]
    fn delete_moves_the_file_and_restore_brings_it_back() {
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let rel = "presets-local/A1.toml";
        put(user.path(), rel, "# mine\n");
        super::super::baseline::refresh_origin_copy(internal.path(), user.path(), rel).unwrap();

        let entry = create(internal.path(), user.path(), rel, None).unwrap();
        assert!(!crate::fsx::paths::resolve_in(user.path(), rel)
            .unwrap()
            .exists());
        assert_eq!(list(internal.path()).len(), 1);

        restore(internal.path(), user.path(), &entry.id).unwrap();
        assert_eq!(
            std::fs::read_to_string(crate::fsx::paths::resolve_in(user.path(), rel).unwrap())
                .unwrap(),
            "# mine\n"
        );
        assert!(list(internal.path()).is_empty());
        assert!(
            super::super::baseline::read_origin_copy(internal.path(), rel)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn restore_refuses_to_overwrite_an_existing_file() {
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let rel = "presets-local/A1.toml";
        put(user.path(), rel, "# mine\n");
        let entry = create(internal.path(), user.path(), rel, None).unwrap();
        put(user.path(), rel, "# new\n");
        assert!(restore(internal.path(), user.path(), &entry.id).is_err());
    }

    #[test]
    fn snapshot_keeps_management_records_and_drafts_across_delete_and_restore() {
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let rel = "presets-local/A1.toml";
        put(user.path(), rel, "# mine\n");
        super::super::baseline::refresh_origin_copy(internal.path(), user.path(), rel).unwrap();
        super::super::remarks::set(user.path(), rel, Some("我的备注")).unwrap();
        super::super::app_state::record_param_decisions(
            internal.path(),
            rel,
            &[(
                "toolhead.offset.x".to_owned(),
                ParamDecision {
                    sha256: "abc".to_owned(),
                    kind: super::super::app_state::ParamDecisionKind::Adopt,
                },
            )],
        )
        .unwrap();
        super::super::app_state::record_param_origins(
            internal.path(),
            rel,
            &[(
                "toolhead.offset.x".to_owned(),
                ParamOrigin {
                    sha256: Some("abc".to_owned()),
                    value: "1.0".to_owned(),
                },
            )],
        )
        .unwrap();
        let hkey = super::super::history::key_of("local", rel);
        let mut hist = HistoryFile {
            batches: 2,
            ..Default::default()
        };
        hist.prev_saved
            .insert("toolhead.offset.x".to_owned(), "0.5".to_owned());
        super::super::history::write(internal.path(), &hkey, &hist).unwrap();
        let subject = DraftSubject::local("A1.toml", rel);
        super::super::app_state::set_draft(internal.path(), &subject, "sha", "draft").unwrap();
        super::super::app_state::set_text_draft(internal.path(), "A1.toml", rel, "text draft")
            .unwrap();

        let snapshot = snapshot_of(internal.path(), user.path(), rel, None, None);
        assert_eq!(
            snapshot.remarks.get(rel).map(String::as_str),
            Some("我的备注")
        );
        assert!(snapshot.param_decisions.contains_key(rel));
        assert!(snapshot.param_origins.contains_key(rel));
        assert!(snapshot.history.contains_key(&hkey));
        assert!(snapshot.preset_draft.is_some());
        assert!(snapshot.text_draft.is_some());

        let entry =
            create_with_snapshot(internal.path(), user.path(), rel, None, snapshot).unwrap();
        super::super::remarks::set(user.path(), rel, Some("临时")).unwrap();
        super::super::app_state::clear_draft(internal.path()).unwrap();
        super::super::app_state::clear_text_draft(internal.path()).unwrap();
        super::super::history::clear(internal.path(), &hkey).unwrap();

        restore(internal.path(), user.path(), &entry.id).unwrap();
        assert_eq!(
            super::super::remarks::get(user.path(), rel).as_deref(),
            Some("我的备注")
        );
        assert_eq!(
            super::super::app_state::param_decisions(internal.path(), rel)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            super::super::app_state::param_origins(internal.path(), rel)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            super::super::history::read(internal.path(), &hkey)
                .unwrap()
                .batches,
            2
        );
        assert_eq!(
            super::super::app_state::draft(internal.path())
                .unwrap()
                .unwrap()
                .text,
            "draft"
        );
        assert_eq!(
            super::super::app_state::text_draft(internal.path())
                .unwrap()
                .unwrap()
                .text,
            "text draft"
        );
    }
}
