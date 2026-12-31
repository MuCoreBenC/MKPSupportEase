//! 原生应用菜单（**仅 macOS**）：只留「关于 / 隐藏 / 退出」那几项，且跟随界面语言。
//!
//! Tauri 默认会在 macOS 生成一整排 File / Edit / View / Window / Help —— 那是英文的，
//! 和我们的深色界面也不搭。这里显式建一份精简菜单盖掉它。文案取自后端已落地的
//! `messages::lang()`（与 `apply_lang` 同一处），于是「跟随系统」在菜单这里也成立。
//!
//! Windows / Linux 不装这份菜单（`lib.rs` 按平台门控）：在那边它不是系统菜单栏，
//! 而是贴在窗口左上角的一条「SupportEase」菜单，既碍眼又不顺平台习惯。

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::AppHandle;

use postprocess::diag::messages::{self, Lang};

fn labels(lang: Lang) -> (&'static str, &'static str, &'static str, &'static str) {
    // (关于, 隐藏应用, 隐藏其他, 退出)
    match lang {
        Lang::Zh | Lang::ZhTw => (
            "关于 SupportEase",
            "隐藏 SupportEase",
            "隐藏其他",
            "退出 SupportEase",
        ),
        Lang::Ja => (
            "SupportEase について",
            "SupportEase を隠す",
            "その他を隠す",
            "SupportEase を終了",
        ),
        Lang::En => (
            "About SupportEase",
            "Hide SupportEase",
            "Hide Others",
            "Quit SupportEase",
        ),
    }
}

/// 建好并挂上应用菜单。调用点在 `run()` 的 setup 里、语言落地之后。
pub fn install(app: &AppHandle) -> Result<(), tauri::Error> {
    let (about, hide, hide_others, quit) = labels(messages::current());

    let about_item = MenuItem::with_id(app, "about", about, true, None::<&str>)?;
    let hide_item = PredefinedMenuItem::hide(app, Some(hide))?;
    let hide_others_item = PredefinedMenuItem::hide_others(app, Some(hide_others))?;
    let quit_item = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;

    let app_sub = Submenu::with_items(
        app,
        "SupportEase",
        true,
        &[
            &about_item,
            &sep,
            &hide_item,
            &hide_others_item,
            &sep,
            &quit_item,
        ],
    )?;
    let menu = Menu::with_items(app, &[&app_sub])?;
    app.set_menu(menu)?;
    Ok(())
}

/// 菜单事件：关于 → 开关于窗；退出 → 关掉整个应用。
pub fn on_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    match event.id().as_ref() {
        "about" => {
            let _ = crate::ipc::about::show_about(app.clone());
        }
        "quit" => app.exit(0),
        _ => {}
    }
}
