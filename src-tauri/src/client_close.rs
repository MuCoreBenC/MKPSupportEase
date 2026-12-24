//! **客户端关窗守卫**：用 Tauri 原生 `CloseRequested` / `ExitRequested` 替代浏览器的
//! `beforeunload` —— 后者弹的是 Chromium 原生的「重新加载站点？」网页对话框，长得像网页，
//! 不是本程序的界面（与 [`crate::workbench::guard_close`] 同构，判据换客户端草稿）。
//!
//! 有未保存草稿 ⇒ 拦住关闭，emit [`CLOSE_REQUEST_EVENT`] 让前端弹自绘确认框；
//! 前端问完（留着 / 仍要关闭）后调 [`close_now`] 立牌放行，紧跟着的那次 `ExitRequested`
//! 不会再问一遍。

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter as _};

/// 「有草稿没保存，要不要先处理」的请求事件 —— 与前端 `src/app/App.tsx` 的 `CLOSE_EVENT` 逐字一致。
pub const CLOSE_REQUEST_EVENT: &str = "mkp://close-requested";

/// 前端已经把这件事问完了 —— 再来的关闭请求直接放行（进程级，一扇窗只有一个客户端）。
static CLOSE_OK: AtomicBool = AtomicBool::new(false);

/// 关窗那一刻前端可能正在被关，不能再问它要状态，所以同步读后端那唯一一份草稿摘要。
/// `true` = 拦下（前端会收到 [`CLOSE_REQUEST_EVENT`]）；`false` = 放行。
fn guard_close(app: &AppHandle) -> bool {
    if CLOSE_OK.load(Ordering::SeqCst) {
        return false;
    }
    let dirty = crate::ipc::local::draft_summary_of(app)
        .ok()
        .flatten()
        .is_some_and(|d| {
            d.state == crate::runtime::state::DraftEditState::Changed
                || d.state == crate::runtime::state::DraftEditState::Unverifiable
        });
    if !dirty {
        return false;
    }
    /* 先拦后发，发不出去就别拦 —— 界面问不到人时把窗锁死比留着草稿更糟 */
    match app.emit(CLOSE_REQUEST_EVENT, ()) {
        Ok(()) => {
            tracing::info!("客户端有未保存草稿：这次关闭先拦下，等界面回答");
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "客户端关闭确认发不出去，按放行处理");
            false
        }
    }
}

/// run 循环里那一条：macOS 的 `Cmd+Q` / Dock 退出走 `ExitRequested`，不经过窗口的
/// `CloseRequested` —— 两条路都要问一次。
pub fn on_run_event(app: &AppHandle, event: &tauri::RunEvent) {
    if let tauri::RunEvent::ExitRequested { api, .. } = event {
        if guard_close(app) {
            api.prevent_exit();
        }
    }
}

/// 窗口 `CloseRequested` 那一条（见 `lib.rs` 的 setup）。
pub fn on_window_event(app: &AppHandle, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if guard_close(app) {
            api.prevent_close();
        }
    }
}

/// 前端问完（留着 / 仍要关闭）之后的收尾：**先立牌再退**，这样紧跟着的一次
/// `ExitRequested` 不会再问一遍。
#[tauri::command]
pub fn close_now(app: AppHandle) {
    CLOSE_OK.store(true, Ordering::SeqCst);
    app.exit(0);
}
