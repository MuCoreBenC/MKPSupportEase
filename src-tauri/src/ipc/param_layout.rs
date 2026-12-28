//! 个人参数排序覆盖的命令：只操作本机 `run/param-layout-personal.json`，不改默认布局/参数值。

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
