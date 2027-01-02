//! 个人参数排序覆盖的命令：只操作本机 `run/param-layout-personal.json`，不改默认布局/参数值。
//! 导出 / 导入只落用户挑的那一份文件（与日志导出同一条「更改位置」交互）。

use std::path::PathBuf;

use postprocess::diag::messages;
use tauri::AppHandle;

use crate::error::AppError;
use crate::runtime::param_layout::{self, PersonalParamLayout};

#[tauri::command]
pub fn get_personal_param_layout(app: AppHandle) -> Result<PersonalParamLayout, AppError> {
    crate::ipc::traced("getPersonalParamLayout", |_| {
        let root = crate::fsx::paths::internal_root(&app)?;
        Ok(param_layout::load(&root))
    })
}

#[tauri::command]
pub fn save_personal_param_layout(
    app: AppHandle,
    layout: PersonalParamLayout,
) -> Result<PersonalParamLayout, AppError> {
    crate::ipc::traced("savePersonalParamLayout", |_| {
        let root = crate::fsx::paths::internal_root(&app)?;
        param_layout::save(&root, layout)
    })
}

#[tauri::command]
pub fn reset_personal_param_layout(app: AppHandle) -> Result<(), AppError> {
    crate::ipc::traced("resetPersonalParamLayout", |_| {
        let root = crate::fsx::paths::internal_root(&app)?;
        param_layout::reset(&root)
    })
}

/// **导出排序 JSON**：界面给当前草稿的 JSON 与用户挑的目录，落一份带时刻的文件。
///
/// 落点校验与日志导出同一条：目录必须在、写得进（`ui.ipc.log.003`）；内容不是
/// 本程序导出的格式由 [`param_layout::export_json`] 当场报错。
#[tauri::command]
pub fn export_personal_layout(dest_dir: String, json: String) -> Result<String, AppError> {
    crate::ipc::traced("exportPersonalLayout", |_| {
        let dir = PathBuf::from(dest_dir.trim());
        let shown = dir.display().to_string();
        if dest_dir.trim().is_empty() || !dir.is_dir() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.log.003",
                &[("v1", shown.as_str())],
            )));
        }
        let path = param_layout::export_json(&dir, &json)?;
        tracing::info!(path = %path.display(), "排序 JSON 已导出");
        Ok(path.display().to_string())
    })
}

/// **导入排序 JSON**：读用户挑的那份文件，校验后存成本机个人排序，返回生效的那份。
#[tauri::command]
pub fn import_personal_layout(
    app: AppHandle,
    path: String,
) -> Result<PersonalParamLayout, AppError> {
    crate::ipc::traced("importPersonalLayout", |_| {
        let at = PathBuf::from(path.trim());
        if !is_layout_path(&at) {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.layout.001",
                &[],
            )));
        }
        if !at.is_file() {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.layout.002",
                &[("v1", &at.display().to_string())],
            )));
        }
        let root = crate::fsx::paths::internal_root(&app)?;
        param_layout::import_from_file(&at, &root)
    })
}

/// **打开刚导出的那份排序 JSON**（文件管理器里选中它）。
///
/// 闸门与日志那条一致：绝对路径 + `.json` + 盘上真有，别的一律拒。
#[tauri::command]
pub fn reveal_personal_layout_export(app: AppHandle, path: String) -> Result<(), AppError> {
    crate::ipc::traced("revealPersonalLayoutExport", |_| {
        let at = PathBuf::from(path.trim());
        if !is_layout_path(&at) {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.layout.001",
                &[],
            )));
        }
        if !at.is_file() {
            return Err(AppError::not_found(messages::text(
                "ui.ipc.layout.002",
                &[("v1", &at.display().to_string())],
            )));
        }
        crate::ipc::reveal::reveal_file(&app, &at)
    })
}

/// 导入 / 定位那两步共用的路径闸：绝对路径 + `.json`（大小写不敏感）。
fn is_layout_path(at: &std::path::Path) -> bool {
    at.is_absolute()
        && at
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}
