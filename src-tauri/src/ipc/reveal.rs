//! 打开系统文件管理器（访达 / 资源管理器）—— 全仓唯一出口。
//!
//! 两件事：
//!   · [`reveal_file`]：打开文件管理器并**选中**这一份；
//!   · [`open_dir`]：把那个目录本身打开（没有"选中"这回事）。
//!
//! # 为什么收成一处
//!
//! 这两件事原来在应用本体 / 用户文件 / 交付文件 / 切片器目录 / 备份 / 报告 / 日志导出
//! 七处各写一遍（`app.opener()` 直调），失败时各报各的话。收成一处之后只剩一个说法：
//! 「打不开文件管理器」。调用点各写各的**判据**，但"开窗"这一下只有一种写法。
//!
//! # 路径
//!
//! 传进来的路径**必须由后端自己算**（调用点先过自己的闸：用户根 / 目录登记 /
//! 绝对路径 + 后缀）。这一层**不做任何校验** —— 它只负责让系统开那一扇窗；
//! 校验留在调用点，因为每处的判据不一样，混进来就会长成一堆开关。

use std::path::Path;

use postprocess::diag::messages;

use tauri::AppHandle;

use crate::error::AppError;

/// 在文件管理器里打开这一份所在的目录，并**选中**它。
pub fn reveal_file(app: &AppHandle, target: &Path) -> Result<(), AppError> {
    use tauri_plugin_opener::OpenerExt as _;
    app.opener()
        .reveal_item_in_dir(target)
        .map_err(|e| fail(&e))
}

/// 打开这个目录本身。
pub fn open_dir(app: &AppHandle, dir: &Path) -> Result<(), AppError> {
    use tauri_plugin_opener::OpenerExt as _;
    app.opener()
        .open_path(dir.display().to_string(), None::<&str>)
        .map_err(|e| fail(&e))
}

/// 两种开法失败时对用户是同一件事（窗口没出来），所以只有一句话。
fn fail(e: &dyn std::fmt::Display) -> AppError {
    AppError::io(messages::text("ui.ipc.reveal.001", &[])).with_detail(e.to_string())
}
