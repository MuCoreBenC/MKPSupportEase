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

#[tauri::command]
pub async fn purge_recovery(app: AppHandle, id: String) -> Result<(), AppError> {
    traced("purgeRecovery", |_| {
        let root = internal_root(&app)?;
        recovery::purge(&root, &id)
    })
}

#[tauri::command]
pub async fn empty_recovery(app: AppHandle) -> Result<usize, AppError> {
    traced("emptyRecovery", |_| {
        let root = internal_root(&app)?;
        recovery::empty(&root)
    })
}

/// 只读：读取回收站条目的 TOML 正文（用于参数对比 / 只读预览）。
#[tauri::command]
pub async fn read_recovery_text(app: AppHandle, id: String) -> Result<String, AppError> {
    traced("readRecoveryText", |_| {
        let root = internal_root(&app)?;
        let entry = recovery::read(&root, &id)?.ok_or_else(|| {
            AppError::not_found(messages::text("ui.recovery.not_found", &[]))
        })?;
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
    let entry = recovery::read(&root, &id)?.ok_or_else(|| {
        AppError::not_found(messages::text("ui.recovery.not_found", &[]))
    })?;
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
pub async fn list_deleted_presets(
    app: AppHandle,
) -> Result<Vec<DeletedPresetRecord>, AppError> {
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
