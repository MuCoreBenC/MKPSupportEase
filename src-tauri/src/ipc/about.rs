//! 「关于 SupportEase」。
//!
//! 原生菜单那颗「关于」只推一条事件给主窗口，由前端在软件内部弹模态框：
//! 不另开 WebView 窗，也不弹系统消息框 —— 两者都不是「软件里面的模态框」。

use serde::Serialize;
use tauri::AppHandle;

use crate::archive::KernelStamp;
use crate::error::AppError;

/// 与前端 `ABOUT_EVENT` 同名。菜单 → 界面只走这一条事件。
pub const ABOUT_EVENT: &str = "about-requested";

/// 关于框要显示的事实。文案在前端文案表，这里只给值。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AboutInfo {
    pub version: String,
    pub build_kind: String,
    pub build_tier: String,
    pub commit: String,
    pub built_at: String,
    pub os: String,
    pub arch: String,
}

/// 菜单「关于」：告诉界面把关于模态框弹出来。
#[tauri::command]
pub fn show_about(app: AppHandle) -> Result<(), AppError> {
    use tauri::Emitter as _;
    let _ = app.emit(ABOUT_EVENT, ());
    Ok(())
}

/// 关于框的数据源：版本 / 构建 / 提交 / 编译时刻 / 平台，全部现取，不缓存。
#[tauri::command]
pub fn get_about_info() -> Result<AboutInfo, AppError> {
    let stamp = KernelStamp::current();
    Ok(AboutInfo {
        version: stamp.version,
        build_kind: crate::BUILD_KIND.to_owned(),
        build_tier: crate::BUILD_TIER.to_owned(),
        commit: stamp.commit,
        built_at: stamp.built_at,
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
    })
}
