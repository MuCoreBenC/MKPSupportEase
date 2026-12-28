/*
 * Windows 前台焦点增强（2026-12-27）。
 *
 * 背景：`always_on_top` 只保证 Z 序，不等于前台焦点；用户报「窗口置顶跳出来，
 * 但聚焦的不是这一个，按 Tab 还是在后面的切片器」。Tauri/tao 的 `set_focus`
 * 只调一次 `SetForegroundWindow`（撞前台锁时靠一次 Alt 脉冲解锁），且
 * `raise_main_window` 的调用方在后台 IPC 线程 —— 那条线程不是窗口所属线程，
 * 前台锁绕过基本失效。
 *
 * 这里在主窗口线程上做一次有界、有顺序的尝试（同一条连接仍只抬一次，不循环、不轮询）：
 *   1. 直接 `SetForegroundWindow`；
 *   2. 撞前台锁时 `AttachThreadInput` 临时挂到前台线程，再
 *      `BringWindowToTop` + `SetForegroundWindow` + `SetActiveWindow` + `SetFocus`，
 *      最后 detach；
 *   3. 仍失败才用一次 Alt 键脉冲解锁前台锁（与 tao `force_window_active` 同源），
 *      最后再试一次。
 *
 * 全程无重试循环、无常驻置顶（置顶由 `ipc/window_layout::pin_window` 单独管），
 * 只在 `raise_main_window` 被调用的那一下执行，符合「不反复抢焦点」。
 */
#![cfg(target_os = "windows")]

use std::ptr;
use windows_sys::Win32::Foundation::{BOOL, HWND, TRUE};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, SetActiveWindow, SetFocus, INPUT, INPUT_KEYBOARD,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_LMENU, VK_MENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
};

/// 把主窗口抢到 Windows 前台；返回是否成为前台窗口（仅用于日志，失败不 panic）。
pub(crate) fn force_foreground(hwnd: HWND) -> bool {
    // 已经是前台就不用打扰
    if unsafe { GetForegroundWindow() } == hwnd {
        return true;
    }
    if unsafe { SetForegroundWindow(hwnd) } != 0 {
        return true;
    }

    /* 前台锁下，把本线程输入队列临时挂到前台线程，绕开「非前台进程不许设前台」。
    `AllowSetForegroundWindow` 是前台进程用来授权别人的，自己调没有意义，不调用。 */
    let fg = unsafe { GetForegroundWindow() };
    let cur_tid = unsafe { GetCurrentThreadId() };
    let fg_tid = unsafe { GetWindowThreadProcessId(fg, ptr::null_mut()) };
    let attached = fg_tid != 0
        && fg_tid != cur_tid
        && unsafe { AttachThreadInput(cur_tid, fg_tid, TRUE) } != 0;
    unsafe {
        BringWindowToTop(hwnd);
        if SetForegroundWindow(hwnd) != 0 {
            /* 激活 + 键盘焦点也一并落到这扇窗，避免仅 Z 序上来了、焦点还在别处 */
            SetActiveWindow(hwnd);
            SetFocus(hwnd);
        }
    }
    if attached {
        unsafe {
            AttachThreadInput(cur_tid, fg_tid, 0 as BOOL);
        }
    }
    if unsafe { GetForegroundWindow() } == hwnd {
        return true;
    }

    /* 最后一招：一次 Alt 键脉冲解锁前台锁（与 tao force_window_active 同源） */
    alt_pulse();
    let ok = unsafe { SetForegroundWindow(hwnd) } != 0;
    ok || unsafe { GetForegroundWindow() } == hwnd
}

fn alt_pulse() {
    let sc = unsafe { MapVirtualKeyW(u32::from(VK_MENU), MAPVK_VK_TO_VSC) };
    let mut inputs: [INPUT; 2] = unsafe { std::mem::zeroed() };
    for (i, flags) in [
        KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
    ]
    .iter()
    .enumerate()
    {
        inputs[i].r#type = INPUT_KEYBOARD;
        inputs[i].Anonymous.ki.wVk = VK_LMENU;
        inputs[i].Anonymous.ki.wScan = sc as u16;
        inputs[i].Anonymous.ki.dwFlags = *flags;
    }
    unsafe {
        SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}
