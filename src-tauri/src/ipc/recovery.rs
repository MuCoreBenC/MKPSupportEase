//! 回收站的 IPC：列表 / 恢复 / 永久删 / 清空 / 只读读取 / 删除记录。
//!
//! 恢复**不自动设为使用中** —— 用户要的是"找回来"，不是"替我切过去"。

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use tauri::AppHandle;

use postprocess::diag::messages;

use crate::error::AppError;
use crate::fsx::paths::{internal_root, user_root};
use crate::ipc::traced;
use crate::presetdata::params as param_alg;
use crate::runtime;
use crate::runtime::deleted_presets::DeletedPresetRecord;
use crate::runtime::identity::PresetIdentity;
use crate::runtime::recovery::{self, RecoveryEntry};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryEntryDto {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub deleted_at: u64,
    pub has_origin: bool,
    /// 删除时对应的云端文件名（没有记录就是 `null`）
    pub cloud_file: Option<String>,
    /// 稳定身份 / 逻辑键 / 来源平台 / 更新绑定 / 机型版本（供展示与对比选择）
    pub pid: Option<String>,
    pub logical_key: Option<String>,
    pub platform: Option<String>,
    pub update_binding: Option<String>,
    pub machine: Option<String>,
    pub version: Option<String>,
    /// 删除时随快照保存的草稿 / 历史摘要
    pub has_draft: bool,
    pub has_text_draft: bool,
    pub history_entries: usize,
    /// 回收站里的真实文件仍在，可以读取参数并参与对比
    pub can_compare: bool,
}

fn identity_of(entry: &RecoveryEntry) -> Option<PresetIdentity> {
    entry
        .preset_identity
        .as_ref()
        .and_then(|v| serde_json::from_value::<PresetIdentity>(v.clone()).ok())
}

fn recovery_file_path(root: &Path, entry: &RecoveryEntry) -> std::path::PathBuf {
    recovery::recovery_dir(root)
        .join(&entry.id)
        .join(&entry.file_name)
}

fn dto(root: &Path, entry: RecoveryEntry) -> RecoveryEntryDto {
    let identity = identity_of(&entry);
    let cloud_file = entry.provenance.as_ref().and_then(|p| p.cloud_file.clone());
    let platform = entry
        .provenance
        .as_ref()
        .and_then(|p| p.identity.as_ref().map(|i| i.platform.clone()));
    let asset_key = identity.as_ref().and_then(|i| {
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
        if let Ok(text) = std::fs::read_to_string(recovery_file_path(root, &entry)) {
            if machine.is_none() {
                machine = runtime::provenance::parse_machine_from_content(&text);
            }
            if version.is_none() {
                version = runtime::provenance::parse_variant_from_content(&text);
            }
        }
    }
    let history_entries: usize = entry
        .snapshot
        .history
        .values()
        .map(|h| h.entries.len())
        .sum();
    RecoveryEntryDto {
        id: entry.id.clone(),
        path: entry.path.clone(),
        file_name: entry.file_name.clone(),
        deleted_at: entry.deleted_at,
        has_origin: entry.has_origin,
        cloud_file,
        pid: identity.as_ref().map(|i| i.id.clone()),
        logical_key: identity.as_ref().and_then(|i| i.logical_key.clone()),
        platform,
        update_binding: identity
            .as_ref()
            .map(|i| i.effective_binding().as_str().to_owned()),
        machine,
        version,
        has_draft: entry.snapshot.preset_draft.is_some(),
        has_text_draft: entry.snapshot.text_draft.is_some(),
        history_entries,
        can_compare: recovery_file_path(root, &entry).is_file(),
    }
}

#[tauri::command]
pub async fn list_recovery(app: AppHandle) -> Result<Vec<RecoveryEntryDto>, AppError> {
    traced("listRecovery", |_| {
        let root = internal_root(&app)?;
        Ok(recovery::list(&root)
            .into_iter()
            .map(|e| dto(&root, e))
            .collect())
    })
}

/// 恢复一条，返回恢复后的相对路径（界面据此定位/提示）。
#[tauri::command]
pub async fn restore_local_preset(app: AppHandle, id: String) -> Result<String, AppError> {
    traced("restoreLocalPreset", |_| {
        let root = internal_root(&app)?;
        let user = user_root(&app)?;
        let entry = recovery::restore(&root, &user, &id)?;
        if let Some(value) = entry.preset_identity.clone() {
            if let Ok(mut ident) =
                serde_json::from_value::<runtime::identity::PresetIdentity>(value)
            {
                ident.path = entry.path.clone();
                ident.file_name = entry.file_name.clone();
                if let Err(e) = runtime::identity::upsert_identity(&root, ident) {
                    tracing::warn!(error = %e.message, "恢复时身份没写回去（下次读取会按文件重新登记）");
                }
            }
        }
        Ok(entry.path)
    })
}

/// 这份回收文件尾部来源记录指向的云端文件名（`[mkp_source]` 的 file 尾巴）。
fn tail_cloud_file(root: &Path, entry: &RecoveryEntry) -> Option<String> {
    let text = std::fs::read_to_string(recovery_file_path(root, entry)).ok()?;
    let tail = runtime::provenance::parse(&text)?;
    tail.latest_version()
        .or(tail.origin.as_ref())
        .and_then(|r| r.file.as_deref())
        .and_then(|f| f.rsplit('/').next())
        .map(str::to_owned)
}

/// 回收条目对应的云端文件名（来源账优先，身份与文件尾兜底）。
fn recovery_cloud_file(root: &Path, entry: &RecoveryEntry) -> Option<String> {
    entry
        .provenance
        .as_ref()
        .and_then(|p| p.cloud_file.clone())
        .or_else(|| identity_of(entry).and_then(|i| i.fixed.cloud_file.clone()))
        .or_else(|| tail_cloud_file(root, entry))
}

/// 本地现存的预设文件是否仍引用这个云端文件（来源记录尾部 file 名）。
fn provenance_mentions_cloud_file(p: &preset::model::SourceProvenance, cloud_file: &str) -> bool {
    let same_file = |r: &preset::model::SourceRef| {
        r.file
            .as_deref()
            .and_then(|f| f.rsplit('/').next())
            .is_some_and(|name| name == cloud_file)
    };
    p.latest_version().is_some_and(same_file)
        || p.origin.as_ref().is_some_and(same_file)
        || p.history.iter().any(same_file)
}

/// 永久删除一条回收记录后，回收它独占的交付区缓存引用：
/// - 本地仍有文件引用同一云端文件 → 保留；
/// - 回收站里仍有条目引用 → 保留；
/// - 都没有 → 从 `delivery-index.json` 移除该 path，并让 `content::gc` 按引用清理内容；
///
/// 交付缓存与本地预设、回收站三条生命周期独立；只有最后一个引用消失才清。
fn cleanup_delivery_cache_for(
    root: &Path,
    user: &Path,
    entry: &RecoveryEntry,
    known_cloud_file: Option<&str>,
) {
    let Some(cloud_file) = known_cloud_file
        .map(str::to_owned)
        .or_else(|| recovery_cloud_file(root, entry))
    else {
        return;
    };
    let sha = entry
        .provenance
        .as_ref()
        .and_then(|p| p.source_sha256.clone());
    let index = runtime::delivery_index::load(root);
    let candidates: Vec<String> = index
        .files
        .iter()
        .filter(|(path, e)| {
            path.rsplit('/').next() == Some(cloud_file.as_str())
                && sha
                    .as_deref()
                    .map_or(true, |s| s.eq_ignore_ascii_case(&e.sha256))
        })
        .map(|(path, _)| path.clone())
        .collect();
    if candidates.is_empty() {
        return;
    }
    let other_recovery = recovery::list(root).iter().any(|e| {
        e.id != entry.id && recovery_cloud_file(root, e).as_deref() == Some(cloud_file.as_str())
    });
    let local_ref = runtime::local::local_files(user).iter().any(|f| {
        runtime::local::read_text(user, &f.path)
            .ok()
            .and_then(|text| runtime::provenance::parse(&text))
            .is_some_and(|tail| provenance_mentions_cloud_file(&tail, &cloud_file))
    });
    if other_recovery || local_ref {
        return;
    }
    for path in candidates {
        if let Err(e) = runtime::delivery_index::remove(root, &path) {
            tracing::warn!(error = %e.message, path = %path, "清回收站时移除交付缓存索引失败");
        }
    }
    if let Err(e) = runtime::content::gc(root) {
        tracing::warn!(error = %e.message, "清回收站时清理内容仓库失败（不影响回收站本身）");
    }
}

#[tauri::command]
pub async fn purge_recovery(app: AppHandle, id: String) -> Result<(), AppError> {
    traced("purgeRecovery", |_| {
        let root = internal_root(&app)?;
        let user = user_root(&app)?;
        let entry = recovery::read(&root, &id)?;
        /* 回收目录删掉后就读不到文件尾了：云文件名必须在 purge 之前算好。 */
        let cloud_file = entry.as_ref().and_then(|e| recovery_cloud_file(&root, e));
        recovery::purge(&root, &id)?;
        if let Some(entry) = entry.as_ref() {
            cleanup_delivery_cache_for(&root, &user, entry, cloud_file.as_deref());
        }
        Ok(())
    })
}

#[tauri::command]
pub async fn empty_recovery(app: AppHandle) -> Result<usize, AppError> {
    traced("emptyRecovery", |_| {
        let root = internal_root(&app)?;
        let user = user_root(&app)?;
        let entries = recovery::list(&root);
        for entry in &entries {
            let cloud_file = recovery_cloud_file(&root, entry);
            recovery::purge(&root, &entry.id)?;
            cleanup_delivery_cache_for(&root, &user, entry, cloud_file.as_deref());
        }
        Ok(entries.len())
    })
}

/// 只读：读取回收站条目的 TOML 正文（用于参数对比 / 只读预览）。
#[tauri::command]
pub async fn read_recovery_text(app: AppHandle, id: String) -> Result<String, AppError> {
    traced("readRecoveryText", |_| {
        let root = internal_root(&app)?;
        let entry = recovery::read(&root, &id)?
            .ok_or_else(|| AppError::not_found(messages::text("ui.recovery.not_found", &[])))?;
        let path = recovery_file_path(&root, &entry);
        std::fs::read_to_string(&path).map_err(|e| {
            AppError::io(messages::text("ui.recovery.copy_read_failed", &[]))
                .with_detail(e.to_string())
        })
    })
}

/// 只读：读取回收站条目的参数值（对比台回收站列使用，不写任何文件）。
#[tauri::command]
pub async fn read_recovery_params(
    app: AppHandle,
    id: String,
) -> Result<crate::ipc::preset_params::PresetParamValuesDto, AppError> {
    let root = internal_root(&app)?;
    let catalog = runtime::load_released_catalog(&root)?;
    let entry = recovery::read(&root, &id)?
        .ok_or_else(|| AppError::not_found(messages::text("ui.recovery.not_found", &[])))?;
    let key = format!("recovery:{id}");
    let file_name = entry.file_name.clone();
    traced("readRecoveryParams", |_| {
        let text = match std::fs::read_to_string(recovery_file_path(&root, &entry)) {
            Ok(t) => t,
            Err(e) => {
                return Ok(crate::ipc::preset_params::PresetParamValuesDto {
                    path: key,
                    file_name,
                    values: BTreeMap::new(),
                    problem: Some(
                        AppError::io(messages::text("ui.recovery.copy_read_failed", &[]))
                            .with_detail(e.to_string())
                            .message,
                    ),
                })
            }
        };
        match param_alg::read_param_values(&text, &catalog.registry.params) {
            Ok(values) => Ok(crate::ipc::preset_params::PresetParamValuesDto {
                path: key,
                file_name,
                values,
                problem: None,
            }),
            Err(e) => Ok(crate::ipc::preset_params::PresetParamValuesDto {
                path: key,
                file_name,
                values: BTreeMap::new(),
                problem: Some(e.message),
            }),
        }
    })
}

/// 删除记录（墓碑）列表：只含元数据，不可读取参数。
#[tauri::command]
pub async fn list_deleted_presets(app: AppHandle) -> Result<Vec<DeletedPresetRecord>, AppError> {
    traced("listDeletedPresets", |_| {
        let root = internal_root(&app)?;
        runtime::deleted_presets::list(&root)
    })
}

/// 清除全部删除记录（用户主动清理账本）。
#[tauri::command]
pub async fn clear_deleted_presets(app: AppHandle) -> Result<usize, AppError> {
    traced("clearDeletedPresets", |_| {
        let root = internal_root(&app)?;
        runtime::deleted_presets::clear(&root)
    })
}

/// 清除单条删除记录。
#[tauri::command]
pub async fn remove_deleted_preset(app: AppHandle, id: String) -> Result<bool, AppError> {
    traced("removeDeletedPreset", |_| {
        let root = internal_root(&app)?;
        runtime::deleted_presets::remove(&root, &id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::source_ledger::LocalProvenance;

    fn seed_delivery_cache(root: &Path, text: &str) -> String {
        let sha = runtime::download_tx::hex_sha256(text.as_bytes());
        runtime::content::ensure(root, &sha, text.as_bytes()).unwrap();
        runtime::delivery_index::record_content(
            root,
            "mkp_preset",
            "delivery/mkp/presets/A1-fast.toml",
            &sha,
            Some(text.len() as u64),
        )
        .unwrap();
        sha
    }

    fn entry(sha: &str) -> RecoveryEntry {
        let provenance: LocalProvenance = serde_json::from_value(serde_json::json!({
            "path": "presets-local/A1-fast.toml",
            "kind": "download",
            "cloudFile": "A1-fast.toml",
            "sourceSha256": sha,
            "at": 1
        }))
        .unwrap();
        RecoveryEntry {
            id: "r-test".to_owned(),
            path: "presets-local/A1-fast.toml".to_owned(),
            file_name: "A1-fast.toml".to_owned(),
            deleted_at: 1,
            provenance: Some(provenance),
            has_origin: false,
            preset_identity: None,
            snapshot: Default::default(),
        }
    }

    #[test]
    fn purge_removes_unreferenced_delivery_cache_but_keeps_live_reference() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let user = root.join("user");
        std::fs::create_dir_all(user.join("presets-local")).unwrap();
        let sha = seed_delivery_cache(root, "body");
        let e = entry(&sha);

        /* 本地仍有同名来源文件引用 ⇒ 缓存不动 */
        let version = preset::model::SourceRef {
            file: Some("delivery/mkp/presets/A1-fast.toml".to_owned()),
            ..Default::default()
        };
        let text = runtime::provenance::copy_from_cloud("body", version.clone(), version);
        crate::fsx::atomic::atomic_write(&user.join("presets-local/B.toml"), text.as_bytes())
            .unwrap();
        cleanup_delivery_cache_for(root, &user, &e, None);
        assert!(
            runtime::delivery_index::entry(root, "delivery/mkp/presets/A1-fast.toml").is_some(),
            "还有本地文件引用同一云端文件时保留缓存"
        );

        /* 本地引用消失 ⇒ 索引条目移除、内容按引用清理 */
        std::fs::remove_file(user.join("presets-local/B.toml")).unwrap();
        cleanup_delivery_cache_for(root, &user, &e, None);
        assert!(
            runtime::delivery_index::entry(root, "delivery/mkp/presets/A1-fast.toml").is_none(),
            "回收站永久删除后，无任何引用的交付缓存应被清理"
        );
        /*
         * 内容仓库里的字节由 content::gc 按保留期 / 份数阈值异步回收（刚写入的新字节
         * 不立刻删）；这里不把「没立刻消失」当成失败。
         */
        let _ = sha;
    }
}
