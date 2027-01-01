//! **把一份归档文件交到系统手里拖出去**（报告页底部「切片文件」清单用）。
//!
//! BBS（Bambu Studio）是原生窗口，只认系统级文件拖放：
//!
//! - Windows：OLE `DoDragDrop` + Shell PIDL 数据对象（像资源管理器那样带
//!   `CF_HDROP` / `Shell IDList Array`，任务栏才认这是文件拖拽、悬停能激活对应窗口）；
//!   拖拽预览是一张自己画的分层小卡片（直角、无描边、从实心角渐隐到透明 + 小文件
//!   图标 + 种类 + 文件名，参数在 `src-tauri/drag-card-style.json`，dev 调参页
//!   `?pp=drag`），由置顶、点击穿透的弹窗跟着光标走 —— 拖到哪儿（包括拖在自家窗口
//!   上）都看得见；光标分内外：拖在自家窗口里用界面自己的箭头，拖出去（BBS / 任务栏 /
//!   桌面）才换成「白色箭头 + 右下角小虚线方框」；
//! - macOS：WKWebView 所在 `NSView` 的 `dragFile:fromRect:slideBack:event:`，事件按
//!   当前指针位置现造一个；
//! - 其他平台：照实说「不支持」。
//!
//! # 谁说了算
//!
//! 前端只给 `id + kind`（见 `ipc::report::start_report_file_drag`），路径由后端自己
//! 从归档树里算并核对在盘 —— 这条口子不接受任意路径。
//!
//! # 同一时刻只允许一次
//!
//! 拖拽会占住主线程消息循环（Windows 由 OLE 自己泵、macOS 由 AppKit 接管），
//! 叠第二次没有意义也会把两边的状态搅在一起；用 [`DRAGGING`] 当场拒绝。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use postprocess::diag::messages;

use crate::error::AppError;

/// 现在有一次系统拖拽正在走。
static DRAGGING: AtomicBool = AtomicBool::new(false);

/// 平台层失败：区分「这个平台压根不支持」与「这一下没起来」。
enum DragFailure {
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    Unsupported,
    Failed(String),
}

/// 把 `path` 交给系统发起拖拽。
///
/// 路径必须**真的在盘上**（调用方刚核过，这里再核一次免得绕过）。
/// 拖拽被用户取消不算失败；只有拖拽没见过面（COM 初始化失败 / 事件造不出来 /
/// 拿不到主线程等）才返回错误。
pub fn drag_file(
    window: &tauri::WebviewWindow,
    path: &Path,
    label: &str,
    name: &str,
    dark: bool,
) -> Result<(), AppError> {
    if !path.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.ipc.report.147",
            &[("name", &path.display().to_string())],
        )));
    }
    if DRAGGING.swap(true, Ordering::SeqCst) {
        return Err(AppError::invalid_argument(messages::text(
            "ui.ipc.report.drag_busy",
            &[],
        )));
    }
    let out = platform::drag(window, path, label, name, dark);
    DRAGGING.store(false, Ordering::SeqCst);
    match out {
        Ok(()) => Ok(()),
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        Err(DragFailure::Unsupported) => Err(AppError::invalid_argument(messages::text(
            "ui.ipc.report.drag_unsupported",
            &[],
        ))),
        Err(DragFailure::Failed(detail)) => Err(AppError::internal(messages::text(
            "ui.ipc.report.drag_failed",
            &[("v1", detail.as_str())],
        ))
        .with_detail(detail)),
    }
}

/// dev 诊断（对照裸程序）：在 app 进程里另开拖拽测试窗，点击窗口时发起拖拽。
/// `MKPSE_DRAG_EMBED_CHILD=1` 时建 Tauri 主窗口的 WS_CHILD 子窗口（E-child，走 run_drag，
/// 与报告页同一套代码）；`MKPSE_DRAG_EMBED_MAIN=1` 时顶层窗建在主线程；否则独立线程 +
/// 顶层窗 + 最简 OLE 拖拽。用来区分红框是“进程/窗口层级”还是“WebView2 指针环境”的锅。
/// `root` 是主窗口 HWND（裸 isize，来自 tauri 那侧另一个 windows 版本）。
#[cfg(all(target_os = "windows", debug_assertions))]
#[allow(dead_code)]
pub fn spawn_embedded_test_window(path: std::path::PathBuf, root: Option<isize>) {
    platform::spawn_embedded_test_window(path, root);
}

/// dev 诊断（E-webview-odt）：`MKPSE_DRAG_WEBVIEW_ALLOW_EXTERNAL_DROP=0` 时把主 webview 的
/// `ICoreWebView2Controller4::AllowExternalDrop` 设成 false（读原值、设完再读回），只改这
/// 一个属性、不动 wry 的 drag_drop_handler；没设这个环境变量就什么都不碰。仅 debug 生效。
#[cfg(all(target_os = "windows", debug_assertions))]
#[allow(dead_code)]
pub fn apply_allow_external_drop_experiment(window: &tauri::WebviewWindow) {
    if std::env::var("MKPSE_DRAG_WEBVIEW_ALLOW_EXTERNAL_DROP")
        .ok()
        .as_deref()
        != Some("0")
    {
        return;
    }
    let _ = window.with_webview(|webview| {
        platform::set_allow_external_drop_false(webview.controller());
    });
}

#[cfg(target_os = "windows")]
mod platform {
    use std::cell::{Cell, RefCell};
    use std::mem::ManuallyDrop;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::mpsc;
    use std::sync::OnceLock;

    use serde::Deserialize;
    use tauri::WebviewWindow;
    use windows::core::{implement, w, BOOL, HRESULT};
    use windows::Win32::Foundation::{
        GlobalFree, COLORREF, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
        E_FAIL, HWND, LPARAM, LRESULT, POINT, SIZE, S_OK, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DeleteDC,
        DeleteObject, GdiFlush, GetSysColorBrush, GetTextExtentPoint32W, Polygon, Polyline,
        SelectObject, SetBkColor, SetBkMode, SetTextColor, TextOutW, AC_SRC_ALPHA, AC_SRC_OVER,
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, DEFAULT_CHARSET, DEFAULT_PITCH, FW_MEDIUM, HBITMAP,
        HDC, HGDIOBJ, OPAQUE, OUT_DEFAULT_PRECIS, PS_SOLID,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, IBindCtx, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC,
        STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, DROPEFFECT,
        DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
    use windows::Win32::UI::Shell::{
        BHID_DataObject, CLSID_DragDropHelper, IDragSourceHelper2, IShellItem,
        SHCreateItemFromParsingName, SHDRAGIMAGE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
        DispatchMessageW, EnumChildWindows, GetAncestor, GetClassNameW, GetCursorPos,
        GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, IsChild,
        IsIconic, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
        RegisterClassExW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
        TranslateMessage, UpdateLayeredWindow, WindowFromPoint, CS_HREDRAW, CS_VREDRAW, GA_ROOT,
        GA_ROOTOWNER, GUITHREADINFO, HCURSOR, HICON, HWND_TOP, ICONINFO, IDC_ARROW, MSG,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, SW_SHOWNA, ULW_ALPHA, WM_APP, WM_DESTROY,
        WM_LBUTTONDOWN, WM_TIMER, WNDCLASSEXW, WS_BORDER, WS_CHILD, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_OVERLAPPEDWINDOW,
        WS_POPUP, WS_VISIBLE,
    };

    use super::DragFailure;

    /// 卡片左上角落在光标右下方这么多像素（箭头本体自然压住卡片左上角，
    /// 光标热点又在位图窗口之外，不会挡住拖放落点的命中测试）。
    const GHOST_DX: i32 = 2;
    const GHOST_DY: i32 = 2;
    const GHOST_TIMER_ID: usize = 1;

    /// 拖拽时的自定义光标：标准白色箭头 + 箭头右下角一个小虚线方框（热点在箭头尖端）。
    const CURSOR_SIZE: i32 = 32;
    /// 虚线小方框的位置与大小（相对光标热点）。
    const BOX_X: i32 = 5;
    const BOX_Y: i32 = 19;
    const BOX_SIZE: i32 = 12;

    /// 一套主题的配色（浅色 / 深色各一套）；颜色是 `#rrggbb` / `#rrggbbaa`。
    #[derive(Clone, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ThemeStyle {
        background: String,
        icon: String,
        kind: String,
        name: String,
        cursor_dash: String,
        #[serde(default)]
        cursor_shadow: Option<String>,
    }

    /// 拖拽预览卡片的可调参数：唯一真源是 `src-tauri/drag-card-style.json`，
    /// 编译期随包嵌入（改 JSON 重新编译即生效）；前端 dev 调参页 `?pp=drag` 也是
    /// 按这份 JSON 的字段做实时预览与导出。
    #[derive(Clone, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DragCardStyle {
        height: i32,
        pad_left: i32,
        pad_right: i32,
        icon_width: i32,
        icon_height: i32,
        gap: i32,
        text_gap: i32,
        font_size: i32,
        max_name_chars: usize,
        /// 渐隐角度（CSS 约定：0° 向上、90° 向右、135° 左上 → 右下）。
        fade_angle: f32,
        /// 起点（实心角）不透明度与终点（透明角）不透明度。
        max_alpha: f32,
        min_alpha: f32,
        /// 渐隐曲线指数：>1 更早变淡，<1 更晚变淡。
        fade_curve: f32,
        light: ThemeStyle,
        dark: ThemeStyle,
    }

    impl Default for ThemeStyle {
        fn default() -> Self {
            Self {
                background: "#ffffff".to_owned(),
                icon: "#646e7a".to_owned(),
                kind: "#464c56".to_owned(),
                name: "#6e747e".to_owned(),
                cursor_dash: "#3c4046".to_owned(),
                cursor_shadow: None,
            }
        }
    }

    impl Default for DragCardStyle {
        fn default() -> Self {
            Self {
                height: 34,
                pad_left: 18,
                pad_right: 12,
                icon_width: 12,
                icon_height: 15,
                gap: 8,
                text_gap: 6,
                font_size: 15,
                max_name_chars: 38,
                fade_angle: 135.0,
                max_alpha: 1.0,
                min_alpha: 0.0,
                fade_curve: 1.0,
                light: ThemeStyle::default(),
                dark: ThemeStyle {
                    background: "#3c3c3e".to_owned(),
                    icon: "#bec4ce".to_owned(),
                    kind: "#e8ebf0".to_owned(),
                    name: "#aab0ba".to_owned(),
                    cursor_dash: "#ececec".to_owned(),
                    cursor_shadow: Some("#00000096".to_owned()),
                },
            }
        }
    }

    /// 读一次随包嵌入的卡片样式（解析失败退回默认值，不让拖拽因此起不来）。
    fn style() -> &'static DragCardStyle {
        static STYLE: OnceLock<DragCardStyle> = OnceLock::new();
        STYLE.get_or_init(|| {
            serde_json::from_str(include_str!("../drag-card-style.json")).unwrap_or_default()
        })
    }

    /// `#rrggbb` / `#rrggbbaa` → (r, g, b, a)。
    fn parse_color(text: &str) -> Option<(u8, u8, u8, u8)> {
        let hex = text.trim().strip_prefix('#')?;
        let byte = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
        let r = byte(0)?;
        let g = byte(2)?;
        let b = byte(4)?;
        let a = if hex.len() >= 8 { byte(6)? } else { 255 };
        Some((r, g, b, a))
    }

    fn colorref(r: u8, g: u8, b: u8) -> COLORREF {
        COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
    }

    /// 为**这个文件**造一份与资源管理器拖拽一模一样的 Shell 数据对象：
    /// `SHCreateItemFromParsingName` 拿到 Shell 项，再 `BindToHandler(BHID_DataObject)`
    /// 绑出它自带的 `IDataObject`（含 `CF_HDROP` / `Shell IDList Array` /
    /// `FileDescriptor` / `FileContents` 等全套格式）。
    ///
    /// ★ 为什么要做到和资源管理器同款：任务栏按这套格式识别「这是从资源管理器拖出来的
    ///   文件」，才会在悬停图标时把对应窗口激活出来；格式缺了就会被当成「不能接收的
    ///   拖拽」—— 任务栏图标变红、窗口也不出来。
    #[allow(unsafe_code)]
    fn shell_data_object(path: &Path) -> windows::core::Result<IDataObject> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0u16]).collect();
        // SAFETY: wide 是带结尾 0 的 UTF-16 路径；返回的 IShellItem 在本函数内有效。
        let item: IShellItem = unsafe {
            SHCreateItemFromParsingName(windows::core::PCWSTR(wide.as_ptr()), None::<&IBindCtx>)
        }?;
        // SAFETY: item 有效；BHID_DataObject 绑出 Shell 项自带的数据对象。
        let data: IDataObject =
            unsafe { item.BindToHandler::<_, IDataObject>(None::<&IBindCtx>, &BHID_DataObject) }?;
        if !no_preferred_effect_experiment() {
            set_preferred_copy(&data)?;
        }
        Ok(data)
    }

    /// 往数据对象写 `Preferred DropEffect = COPY`（资源管理器拖拽也带这一格）。
    ///
    /// 允许的效果给了 `COPY | MOVE | LINK`（与资源管理器一致，任务栏才不会因为交集为空
    /// 而拒绝），但**优先按复制**处理：拖进资源管理器 / 桌面时是复制一份，不会把归档里
    /// 的源文件搬走。
    #[allow(unsafe_code)]
    fn set_preferred_copy(data: &IDataObject) -> windows::core::Result<()> {
        // SAFETY: 注册一个只读的剪贴板格式名。
        let cf = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
        let fmt = FORMATETC {
            cfFormat: cf as u16,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: 分配 4 字节的全局内存，写一个 u32 后立刻解锁。
        let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, 4)? };
        // SAFETY: hglobal 是刚分配、大小足够的句柄；写完马上 GlobalUnlock。
        unsafe {
            let ptr = GlobalLock(hglobal);
            if ptr.is_null() {
                let _ = GlobalFree(Some(hglobal));
                return Err(E_FAIL.into());
            }
            std::ptr::write(ptr.cast::<u32>(), DROPEFFECT_COPY.0);
            let _ = GlobalUnlock(hglobal);
        }
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hglobal },
            pUnkForRelease: ManuallyDrop::new(None),
        };
        // SAFETY: 格式与 STGMEDIUM 都是刚建好的有效值；fRelease = TRUE 把 hglobal 交给 data 持有。
        unsafe { data.SetData(&fmt, &medium, true) }?;
        Ok(())
    }

    /// 向系统注册一张 **1×1 全透明** 拖影（`IDragSourceHelper2`），让带 `IDropTargetHelper`
    /// 的落点（资源管理器 / 任务栏 / Chromium 窗口）**什么都不画**：可见的拖拽卡片统一由
    /// 自绘分层窗（`Ghost`）画。不注册的话 Windows 会兜底画"白纸文件图标"；注册卡片本身
    /// 则会和自绘卡片叠出描边 / 闪动。不设 `DSH_ALLOWDROPDESCRIPTIONTEXT`（那会给拖影套
    /// 一层描述框描边）。
    #[allow(unsafe_code)]
    fn register_empty_drag_image(data: &IDataObject) -> windows::core::Result<()> {
        // SAFETY: COM 已在本线程 STA 初始化；CLSID_DragDropHelper 是系统内置组件。
        let helper: IDragSourceHelper2 =
            unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }?;
        let Some((bmp, bits)) = create_dib(1, 1) else {
            return Ok(());
        };
        // SAFETY: 1x1 位图像素 4 字节刚分配，清零成全透明；位图交给系统拖影后由它持有。
        unsafe {
            std::ptr::write_bytes(bits, 0, 4);
            let image = SHDRAGIMAGE {
                sizeDragImage: SIZE { cx: 1, cy: 1 },
                ptOffset: POINT { x: 0, y: 0 },
                hbmpDragImage: bmp,
                crColorKey: COLORREF(0),
            };
            helper.InitializeFromBitmap(&image, data)?;
        }
        Ok(())
    }

    /// 建一张 32bpp 顶朝下的 DIB，返回（句柄，像素指针）：像素指针留给 GDI 与透明边后处理。
    #[allow(unsafe_code)]
    fn create_dib(w: i32, h: i32) -> Option<(windows::Win32::Graphics::Gdi::HBITMAP, *mut u8)> {
        use windows::Win32::Graphics::Gdi::{CreateDIBSection, DIB_RGB_COLORS};
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: bmi 是本栈上的合法 BITMAPINFO；bits 是可写输出。
        let hbm =
            unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        if bits.is_null() {
            // SAFETY: 刚建好的句柄，失败即释放。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(hbm.0));
            }
            return None;
        }
        Some((hbm, bits.cast::<u8>()))
    }

    /// 文件名太长时中间省略（保住头尾与扩展名），避免卡片拉得过宽。
    fn elide_middle(name: &str, max_chars: usize) -> String {
        let chars: Vec<char> = name.chars().collect();
        if chars.len() <= max_chars {
            return name.to_owned();
        }
        let tail = 22.min(max_chars.saturating_sub(2));
        let head = max_chars.saturating_sub(2 + tail);
        let mut out: String = chars[..head].iter().collect();
        out.push('…');
        out.extend(chars[chars.len() - tail..].iter());
        out
    }

    /// 画光标位图（32bpp、像素 alpha 已铺好）：白色箭头 + 右下角小虚线方框。
    /// 返回（彩色位图，AND 掩码位图）。
    #[allow(unsafe_code)]
    fn build_drag_cursor_bitmaps(dark: bool) -> Option<(HBITMAP, HBITMAP)> {
        let style = style();
        let theme = if dark { &style.dark } else { &style.light };
        let cursor_dash = parse_color(&theme.cursor_dash).unwrap_or((60, 64, 70, 255));
        let cursor_shadow = theme
            .cursor_shadow
            .as_deref()
            .and_then(parse_color)
            .filter(|(_, _, _, a)| *a > 0);
        let size = CURSOR_SIZE;
        let (color, bits) = create_dib(size, size)?;
        let len = (size as usize) * (size as usize) * 4;
        // SAFETY: bits 是刚分配的 size×size×4 像素区，位图在本函数返回前一直活着。
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        // 洋红铺底当透明键：GDI 画完箭头后把键色像素换成真透明。
        for px in pixels.chunks_exact_mut(4) {
            px[0] = 255;
            px[1] = 0;
            px[2] = 255;
            px[3] = 255;
        }
        // SAFETY: 临时 DC 只用来画箭头，用完立刻释放。
        let hdc = unsafe { CreateCompatibleDC(None) };
        if hdc.0.is_null() {
            // SAFETY: 位图不再需要。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(color.0));
            }
            return None;
        }
        // SAFETY: 把光标位图选进 DC 画箭头。
        let old_bmp = unsafe { SelectObject(hdc, HGDIOBJ(color.0)) };
        let arrow = [
            POINT { x: 0, y: 0 },
            POINT { x: 0, y: 17 },
            POINT { x: 4, y: 13 },
            POINT { x: 7, y: 19 },
            POINT { x: 10, y: 18 },
            POINT { x: 7, y: 12 },
            POINT { x: 12, y: 12 },
        ];
        // SAFETY: 白填充 + 黑描边的标准箭头；收尾换回旧对象并释放。
        let brush = unsafe { CreateSolidBrush(colorref(255, 255, 255)) };
        let pen = unsafe { CreatePen(PS_SOLID, 1, colorref(0, 0, 0)) };
        let old_brush = unsafe { SelectObject(hdc, HGDIOBJ(brush.0)) };
        let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(pen.0)) };
        let _ = unsafe { Polygon(hdc, &arrow) };
        // SAFETY: 换回并释放临时对象与 DC。
        unsafe {
            let _ = SelectObject(hdc, old_pen);
            let _ = SelectObject(hdc, old_brush);
            let _ = SelectObject(hdc, old_bmp);
            let _ = DeleteObject(HGDIOBJ(pen.0));
            let _ = DeleteObject(HGDIOBJ(brush.0));
            let _ = DeleteDC(hdc);
            let _ = GdiFlush();
        }
        // 洋红键色 → 透明；其余不透明。
        for px in pixels.chunks_exact_mut(4) {
            if px[0] == 255 && px[1] == 0 && px[2] == 255 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
                px[3] = 0;
            } else {
                px[3] = 255;
            }
        }
        // 箭头右下角的小虚线方框：1px 短划、2px 实 2px 空，先画深色投影再画亮色虚线。
        let put = |pixels: &mut [u8], x: i32, y: i32, r: u8, g: u8, b: u8, a: u8| {
            if x < 0 || y < 0 || x >= size || y >= size {
                return;
            }
            let i = ((y * size + x) * 4) as usize;
            pixels[i] = b;
            pixels[i + 1] = g;
            pixels[i + 2] = r;
            pixels[i + 3] = a;
        };
        let bx0 = BOX_X;
        let by0 = BOX_Y;
        let bx1 = bx0 + BOX_SIZE - 1;
        let by1 = by0 + BOX_SIZE - 1;
        let mut ring: Vec<(i32, i32)> = Vec::new();
        for x in bx0..=bx1 {
            ring.push((x, by0));
        }
        for y in (by0 + 1)..=by1 {
            ring.push((bx1, y));
        }
        for x in (bx0..bx1).rev() {
            ring.push((x, by1));
        }
        for y in ((by0 + 1)..by1).rev() {
            ring.push((bx0, y));
        }
        for (idx, &(x, y)) in ring.iter().enumerate() {
            if (idx / 2) % 2 != 0 {
                continue;
            }
            if let Some((r, g, b, a)) = cursor_shadow {
                put(pixels, x + 1, y + 1, r, g, b, a);
            }
            put(
                pixels,
                x,
                y,
                cursor_dash.0,
                cursor_dash.1,
                cursor_dash.2,
                255,
            );
        }
        // AND 掩码：透明处为 1（保留屏幕），画了像素处为 0；每行按 16 位对齐。
        let stride = (size as usize).div_ceil(16) * 2;
        let mut mask = vec![0u8; stride * size as usize];
        for y in 0..size {
            for x in 0..size {
                let i = ((y * size + x) * 4) as usize;
                if pixels[i + 3] == 0 {
                    let row = y as usize * stride;
                    mask[row + x as usize / 8] |= 1 << (7 - (x as usize % 8));
                }
            }
        }
        // SAFETY: 1bpp 单色位图，mask 长度与 stride × size 对得上。
        let hbm_mask = unsafe { CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast())) };
        Some((color, hbm_mask))
    }

    /// 拖拽时的鼠标指针：标准白色箭头 + 箭头右下角一个小虚线方框（热点在箭头尖端）。
    ///
    /// 虚线方框是「正在拖动」的鼠标形态标记，不是框住卡片里的图标；浅色模式用深灰虚线、
    /// 深色模式用浅色虚线带投影，两边都看得清。
    #[allow(unsafe_code)]
    fn create_drag_cursor(dark: bool) -> Option<HCURSOR> {
        let (color, hbm_mask) = build_drag_cursor_bitmaps(dark)?;
        let info = ICONINFO {
            fIcon: BOOL(0),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: color,
        };
        // SAFETY: info 与两张位图在调用期间有效；CreateIconIndirect 会拷贝一份。
        let made = unsafe { CreateIconIndirect(&info) };
        // SAFETY: 位图已交给系统创建光标，随即释放。
        unsafe {
            let _ = DeleteObject(HGDIOBJ(color.0));
            let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        }
        made.ok().map(|icon| HCURSOR(icon.0))
    }

    /// 拖拽预览卡片：直角、不描边、无外阴影；透明度按可调角度从「实心角」向「透明角」
    /// 渐隐（默认 135°：左上实心 → 右侧 / 下侧全透明，四周看不出矩形轮廓）+
    /// 小文件图标 + 种类词 + 文件名。参数全部来自 `drag-card-style.json`。
    ///
    /// 返回（位图，宽，高）。位图是 32bpp、像素 alpha 已预乘，直接喂给
    /// `UpdateLayeredWindow`。
    #[allow(unsafe_code)]
    fn build_drag_chip(
        kind: &str,
        name: &str,
        dark: bool,
    ) -> Option<(windows::Win32::Graphics::Gdi::HBITMAP, i32, i32)> {
        let style = style();
        let theme = if dark { &style.dark } else { &style.light };
        let bg = parse_color(&theme.background).unwrap_or((255, 255, 255, 255));
        let icon_color = parse_color(&theme.icon).unwrap_or((100, 110, 122, 255));
        let kind_color = parse_color(&theme.kind).unwrap_or((70, 76, 86, 255));
        let name_color = parse_color(&theme.name).unwrap_or((110, 116, 126, 255));
        let chip_h = style.height.max(12);
        let pad_l = style.pad_left.max(0);
        let pad_r = style.pad_right.max(0);
        let icon_w = style.icon_width.max(2);
        let icon_h = style.icon_height.max(2);
        let gap = style.gap.max(0);
        let text_gap = style.text_gap.max(0);
        let kind_wide: Vec<u16> = kind.encode_utf16().collect();
        let name_text = elide_middle(name, style.max_name_chars.max(4));
        let name_wide: Vec<u16> = name_text.encode_utf16().collect();
        let font_name: Vec<u16> = "Microsoft YaHei\0".encode_utf16().collect();
        // SAFETY: 只是拿一个兼容 DC 量文字宽度、随后在里面画卡片，用完立刻释放。
        let hdc = unsafe { CreateCompatibleDC(None) };
        if hdc.0.is_null() {
            return None;
        }
        // SAFETY: 字体名是带结尾 0 的 UTF-16 字面量，在调用期间有效。
        let font = unsafe {
            CreateFontW(
                -style.font_size.max(6),
                0,
                0,
                0,
                FW_MEDIUM.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH.0 as u32,
                windows::core::PCWSTR(font_name.as_ptr()),
            )
        };
        // SAFETY: font 刚创建，hdc 有效；换下来的旧字体在收尾时换回。
        let old_font = unsafe { SelectObject(hdc, HGDIOBJ(font.0)) };
        let mut kind_size = SIZE { cx: 0, cy: 0 };
        let mut name_size = SIZE { cx: 0, cy: 0 };
        // SAFETY: wide / text_size 都是本栈上的有效值。
        let _ = unsafe { GetTextExtentPoint32W(hdc, &kind_wide, &mut kind_size) };
        let _ = unsafe { GetTextExtentPoint32W(hdc, &name_wide, &mut name_size) };
        let card_w = pad_l + icon_w + gap + kind_size.cx + text_gap + name_size.cx + pad_r;
        let card_w = card_w.max(8);

        let Some((bmp, bits)) = create_dib(card_w, chip_h) else {
            // SAFETY: 收尾释放刚创建的字体与 DC。
            unsafe {
                let _ = SelectObject(hdc, old_font);
                let _ = DeleteObject(HGDIOBJ(font.0));
                let _ = DeleteDC(hdc);
            }
            return None;
        };
        let total = (card_w as usize) * (chip_h as usize) * 4;
        // SAFETY: bits 指向刚分配的 card_w × chip_h × 4 字节 DIB 像素区，返回前一直活着。
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, total) };
        for px in pixels.chunks_exact_mut(4) {
            px[0] = bg.2;
            px[1] = bg.1;
            px[2] = bg.0;
            px[3] = 255;
        }
        // SAFETY: 把位图选进 hdc 画内容，画完换回旧位图再释放 DC。
        let old_bmp = unsafe { SelectObject(hdc, HGDIOBJ(bmp.0)) };

        // 纯文件图标（尺寸可调，按宽高的比例画折角，不带任何框）。
        let ix = pad_l;
        let iy = (chip_h - icon_h) / 2;
        let fold_w = (icon_w / 3).max(1).min(icon_h / 2).min(icon_w / 2);
        // SAFETY: 纸图标用一支 1px 实线笔画轮廓与折角，收尾换回旧笔并删除。
        let icon_pen = unsafe {
            CreatePen(
                PS_SOLID,
                1,
                colorref(icon_color.0, icon_color.1, icon_color.2),
            )
        };
        // SAFETY: 同上。
        let old_pen = unsafe { SelectObject(hdc, HGDIOBJ(icon_pen.0)) };
        let outline = [
            POINT { x: ix, y: iy },
            POINT {
                x: ix + icon_w - fold_w,
                y: iy,
            },
            POINT {
                x: ix + icon_w,
                y: iy + fold_w,
            },
            POINT {
                x: ix + icon_w,
                y: iy + icon_h,
            },
            POINT {
                x: ix,
                y: iy + icon_h,
            },
            POINT { x: ix, y: iy },
        ];
        let fold = [
            POINT {
                x: ix + icon_w - fold_w,
                y: iy,
            },
            POINT {
                x: ix + icon_w - fold_w,
                y: iy + fold_w,
            },
            POINT {
                x: ix + icon_w,
                y: iy + fold_w,
            },
        ];
        // SAFETY: 点表都在本栈上，hdc 与笔有效。
        unsafe {
            let _ = Polyline(hdc, &outline);
            let _ = Polyline(hdc, &fold);
            let _ = SelectObject(hdc, old_pen);
            let _ = DeleteObject(HGDIOBJ(icon_pen.0));
        }

        // 文字：种类词（亮）+ 文件名（暗一点）；底色先用卡片底色铺，抗锯齿字才不带杂边。
        // SAFETY: hdc 与字体有效；TextOutW 只读 wide。
        unsafe {
            let _ = SetBkMode(hdc, OPAQUE);
            let _ = SetBkColor(hdc, colorref(bg.0, bg.1, bg.2));
            let tx = pad_l + icon_w + gap;
            let ty = (chip_h - kind_size.cy) / 2;
            let _ = SetTextColor(hdc, colorref(kind_color.0, kind_color.1, kind_color.2));
            let _ = TextOutW(hdc, tx, ty, &kind_wide);
            let _ = SetTextColor(hdc, colorref(name_color.0, name_color.1, name_color.2));
            let _ = TextOutW(hdc, tx + kind_size.cx + text_gap, ty, &name_wide);
            let _ = SelectObject(hdc, old_bmp);
            let _ = SelectObject(hdc, old_font);
            let _ = DeleteObject(HGDIOBJ(font.0));
            let _ = DeleteDC(hdc);
            let _ = GdiFlush();
        }

        // 直角、无描边；透明度按角度渐隐：方向取 CSS 约定（0° 向上、90° 向右、135° 左上→右下），
        // 两个轴的淡化因子相乘（默认 135° 即 (1-u)·(1-v)）—— 起点角实心，远端两缘淡到透明，
        // 四周看不出矩形边界；maxAlpha / minAlpha / fadeCurve 调透明度深浅与曲线。
        let angle = style.fade_angle.to_radians();
        let dx = angle.sin();
        let dy = -angle.cos();
        let ax = dx.abs() / (dx.abs() + dy.abs()).max(1e-6);
        let ay = dy.abs() / (dx.abs() + dy.abs()).max(1e-6);
        let exp_x = 2.0 * ax;
        let exp_y = 2.0 * ay;
        let max_alpha = style.max_alpha.clamp(0.0, 1.0);
        let min_alpha = style.min_alpha.clamp(0.0, max_alpha);
        let curve = style.fade_curve.max(0.05);
        let wf = (card_w - 1).max(1) as f32;
        let hf = (chip_h - 1).max(1) as f32;
        for y in 0..chip_h {
            for x in 0..card_w {
                let u = (x as f32 / wf).clamp(0.0, 1.0);
                let v = (y as f32 / hf).clamp(0.0, 1.0);
                let fx = if dx >= 0.0 { 1.0 - u } else { u };
                let fy = if dy >= 0.0 { 1.0 - v } else { v };
                let base = fx.powf(exp_x) * fy.powf(exp_y);
                let a = (min_alpha + (max_alpha - min_alpha) * base.powf(curve)).clamp(0.0, 1.0);
                let i = ((y * card_w + x) * 4) as usize;
                pixels[i] = (pixels[i] as f32 * a).round() as u8;
                pixels[i + 1] = (pixels[i + 1] as f32 * a).round() as u8;
                pixels[i + 2] = (pixels[i + 2] as f32 * a).round() as u8;
                pixels[i + 3] = (a * 255.0).round() as u8;
            }
        }
        Some((bmp, card_w, chip_h))
    }

    /// 跟着光标走的分层弹窗：置顶、不抢焦点、鼠标事件穿透。
    ///
    /// ★ 为什么自己画：系统拖影（`IDragSourceHelper` 的 `DragImageBits`）只由带
    ///   `IDropTargetHelper` 的落点画出来；拖在自家窗口上（webview 的拖放目标）时
    ///   什么都没有，看起来就像拖不动。自己起一层窗口跟着光标，拖到哪儿都看得见。
    struct Ghost {
        hwnd: HWND,
        mem_dc: HDC,
        old_bmp: HGDIOBJ,
        cursor: Option<HCURSOR>,
        w: i32,
        h: i32,
    }

    thread_local! {
        static GHOST: RefCell<Option<Ghost>> = const { RefCell::new(None) };
        /* 拖影铺内容失败计数（诊断日志用） */
        static ULW_FAILS: Cell<u32> = const { Cell::new(0) };
    }

    /// 拖拽期间用的虚线方框光标（还没起预览窗或建光标失败时返回 `None`）。
    fn ghost_cursor() -> Option<HCURSOR> {
        GHOST.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|borrow| borrow.as_ref().and_then(|g| g.cursor))
        })
    }

    impl Ghost {
        /// 按当前光标位置把卡片挪过去并铺上内容。
        #[allow(unsafe_code)]
        fn update(&self) {
            let mut cursor = POINT::default();
            // SAFETY: cursor 是本栈上的可写输出。
            if unsafe { GetCursorPos(&mut cursor) }.is_err() {
                return;
            }
            let dst = POINT {
                x: cursor.x + GHOST_DX,
                y: cursor.y + GHOST_DY,
            };
            let size = SIZE {
                cx: self.w,
                cy: self.h,
            };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            // SAFETY: hwnd 是刚创建的分层窗口，mem_dc 里选着已画好的 32bpp 位图；
            // 其余结构体都在本栈上有效。
            let drawn = unsafe {
                UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&dst),
                    Some(&size),
                    Some(self.mem_dc),
                    Some(&src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )
            };
            /* 诊断：铺内容失败说明位图句柄出了问题（比如被 IDragSourceHelper 接管走），
            只在第 1 次 / 之后每 100 次失败时打一条，避免刷屏 */
            if let Err(e) = drawn {
                ULW_FAILS.with(|cell| {
                    let n = cell.get() + 1;
                    cell.set(n);
                    if n == 1 || n % 100 == 0 {
                        eprintln!("[drag] 拖影铺内容失败（第 {n} 次）：{e} —— 位图句柄可能已失效");
                    }
                });
            }
        }
    }

    /// 光标现在是否悬在**自家窗口**上（主窗口本身或它的任何子窗口，含 WebView2 子窗口）。
    ///
    /// 三重判定（相等 / 顶层祖先 / 父子关系）任一成立即算在自家；拿不到主窗口句柄时
    /// 按「不在自家」处理 —— 拖到哪儿都用自定义光标，不比现在更差。
    #[allow(unsafe_code)]
    fn over_own_window(pt: POINT) -> bool {
        ROOT_HWND.with(|cell| {
            let Some(root) = *cell.borrow() else {
                return false;
            };
            // SAFETY: 只读查询给定屏幕点上的窗口、顶层祖先与父子关系。
            let hit = unsafe { WindowFromPoint(pt) };
            hit == root
                || unsafe { GetAncestor(hit, GA_ROOT) } == root
                || unsafe { IsChild(root, hit) }.as_bool()
        })
    }

    /* 光标诊断日志的状态：上一次内外判定 / 光标模式 / GiveFeedback 效果 / 上次输出时刻 */
    struct DragTraceState {
        inside: bool,
        mode: &'static str,
        effect: i32,
        last: Option<std::time::Instant>,
    }

    thread_local! {
        static DRAG_TRACE: RefCell<DragTraceState> = const {
            RefCell::new(DragTraceState { inside: false, mode: "", effect: -1, last: None })
        };
    }

    /// 诊断输出（GPT 第二轮要求）：命中窗口 / 类名 / 顶层祖先 / 是否属于自家 / 光标模式。
    /// 只在「内外切换 / 模式切换」或距上次输出 ≥1s 时打印，避免刷屏。
    #[allow(unsafe_code)]
    fn trace_now(pt: POINT, hit: HWND, inside: bool, mode: &'static str) {
        DRAG_TRACE.with(|cell| {
            let mut st = cell.borrow_mut();
            let now = std::time::Instant::now();
            let due = st
                .last
                .map_or(true, |t| now.duration_since(t).as_millis() >= 1000);
            if st.inside == inside && st.mode == mode && !due {
                return;
            }
            st.inside = inside;
            st.mode = mode;
            st.last = Some(now);
            let main = ROOT_HWND.with(|c| c.borrow().map(|h| h.0 as usize).unwrap_or(0));
            // SAFETY: 只读查询窗口的顶层祖先 / 属主链 / 类名。
            let root_of_hit = unsafe { GetAncestor(hit, GA_ROOT) };
            let owner_of_hit = unsafe { GetAncestor(hit, GA_ROOTOWNER) };
            let mut buf = [0u16; 64];
            let n = unsafe { GetClassNameW(hit, &mut buf) };
            let class = String::from_utf16_lossy(&buf[..n.clamp(0, buf.len() as i32) as usize]);
            eprintln!(
                "[drag] pt=({},{}) hit=0x{:X} class={class} root(hit)=0x{:X} \
                 owner(hit)=0x{:X} main=0x{main:X} inside={inside} cursor={mode}",
                pt.x, pt.y, hit.0 as usize, root_of_hit.0 as usize, owner_of_hit.0 as usize,
            );
        });
    }

    /// 诊断输出：GiveFeedback 收到的效果（任务栏红框排查 —— 看进入任务栏前后 effect 变化）。
    fn trace_effect(effect: DROPEFFECT) {
        DRAG_TRACE.with(|cell| {
            let mut st = cell.borrow_mut();
            let value = effect.0 as i32;
            if st.effect == value {
                return;
            }
            let prev = st.effect;
            st.effect = value;
            eprintln!("[drag] effect: 0x{prev:X} -> 0x{value:X}");
        });
    }

    /// 窗口类名（诊断用）。
    fn window_class(hwnd: HWND) -> String {
        let mut buf = [0u16; 64];
        // SAFETY: 只读查类名。
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        String::from_utf16_lossy(&buf[..n.clamp(0, buf.len() as i32) as usize])
    }

    struct FindChrome {
        found: HWND,
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn find_chrome_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam 是调用方传进来的 &mut FindChrome。
        let ctx = unsafe { &mut *(lparam.0 as *mut FindChrome) };
        if window_class(hwnd) == "Chrome_RenderWidgetHostHWND" {
            ctx.found = hwnd;
            return BOOL(0);
        }
        BOOL(1)
    }

    struct GuiTraceState {
        sig: String,
        last: Option<std::time::Instant>,
    }

    thread_local! {
        static GUI_TRACE: RefCell<GuiTraceState> = const {
            RefCell::new(GuiTraceState {
                sig: String::new(),
                last: None,
            })
        };
    }

    /// 实验 P3 诊断：每 ~500ms 打一次各 GUI 线程的捕获/焦点/激活窗口：本线程
    /// `GetCapture()`、主线程 `GetGUIThreadInfo`、WebView 的 Chrome_RenderWidgetHostHWND
    /// 所在线程的 `GetGUIThreadInfo`（判断捕获是否被 Chromium 抢走/记在另一个 GUI 线程上）。
    #[allow(unsafe_code)]
    fn trace_gui_state() {
        if !cfg!(debug_assertions) {
            return;
        }
        GUI_TRACE.with(|cell| {
            let mut st = cell.borrow_mut();
            let now = std::time::Instant::now();
            if st.last.is_some_and(|t| now.duration_since(t).as_millis() < 500) {
                return;
            }
            let root = ROOT_HWND.with(|c| *c.borrow());
            let mut chrome = FindChrome {
                found: HWND(std::ptr::null_mut()),
            };
            if let Some(root) = root {
                // SAFETY: 枚举子窗口找 WebView 渲染宿主窗；回调只读类名。
                let _ = unsafe {
                    EnumChildWindows(
                        Some(root),
                        Some(find_chrome_proc),
                        LPARAM(&mut chrome as *mut _ as isize),
                    )
                };
            }
            let main_tid = unsafe { GetCurrentThreadId() };
            let chrome_tid = if chrome.found.0.is_null() {
                0
            } else {
                // SAFETY: 只读查窗口线程。
                unsafe { GetWindowThreadProcessId(chrome.found, None) }
            };
            let gti = |tid: u32| -> GUITHREADINFO {
                let mut g = GUITHREADINFO {
                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                // SAFETY: g 归调用方所有，大小已填。
                let _ = unsafe { GetGUIThreadInfo(tid, &mut g) };
                g
            };
            let main_g = gti(main_tid);
            let chrome_g = if chrome_tid != 0 && chrome_tid != main_tid {
                gti(chrome_tid)
            } else {
                GUITHREADINFO::default()
            };
            // SAFETY: GetCapture 只读当前线程的捕获窗口。
            let cap_self = unsafe { GetCapture() };
            let sig = format!(
                "cap_self=0x{:X}({}) main_gti.cap=0x{:X}({}) focus=0x{:X} chrome=0x{:X} tid={} chrome_gti.cap=0x{:X}({}) focus=0x{:X}",
                cap_self.0 as usize,
                window_class(cap_self),
                main_g.hwndCapture.0 as usize,
                window_class(main_g.hwndCapture),
                main_g.hwndFocus.0 as usize,
                chrome.found.0 as usize,
                chrome_tid,
                chrome_g.hwndCapture.0 as usize,
                window_class(chrome_g.hwndCapture),
                chrome_g.hwndFocus.0 as usize,
            );
            if sig == st.sig {
                return;
            }
            st.sig = sig.clone();
            st.last = Some(now);
            eprintln!("[drag] gui: {sig}");
        });
    }

    /* 实验 P4：把 DoDragDrop 推迟到 PostMessage 之后的独立消息派发里执行 */
    struct DeferDrag {
        data: IDataObject,
        source: IDropSource,
        allowed: DROPEFFECT,
        hr: HRESULT,
        effect: DROPEFFECT,
        done: bool,
    }

    thread_local! {
        static DEFER_DRAG: RefCell<Option<DeferDrag>> = const { RefCell::new(None) };
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn defer_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        if msg == WM_APP + 1 {
            let taken = DEFER_DRAG.with(|c| c.borrow_mut().take());
            if let Some(mut pending) = taken {
                // SAFETY: 数据对象与拖拽源在本函数返回前一直活着；DoDragDrop 自己泵消息到拖完。
                pending.hr = unsafe {
                    DoDragDrop(
                        &pending.data,
                        &pending.source,
                        pending.allowed,
                        &mut pending.effect,
                    )
                };
                pending.done = true;
                DEFER_DRAG.with(|c| *c.borrow_mut() = Some(pending));
            }
            LRESULT(0)
        } else {
            // SAFETY: 其余消息交默认过程。
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
    }

    #[allow(unsafe_code)]
    fn defer_drag(
        data: &IDataObject,
        source: &IDropSource,
        allowed: DROPEFFECT,
    ) -> (HRESULT, DROPEFFECT) {
        DEFER_DRAG.with(|c| {
            *c.borrow_mut() = Some(DeferDrag {
                data: data.clone(),
                source: source.clone(),
                allowed,
                hr: E_FAIL,
                effect: DROPEFFECT(0),
                done: false,
            });
        });
        let hinstance = unsafe { GetModuleHandleW(None) }
            .map(|m| windows::Win32::Foundation::HINSTANCE(m.0))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(defer_wndproc),
            hInstance: hinstance,
            lpszClassName: w!("MkpDragDeferWnd"),
            ..Default::default()
        };
        // SAFETY: 注册隐藏窗类 → 建隐藏窗口 → PostMessage → 在本线程局部泵里派发。
        let hwnd = unsafe {
            let _ = RegisterClassExW(&wc);
            CreateWindowExW(
                Default::default(),
                w!("MkpDragDeferWnd"),
                w!(""),
                Default::default(),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinstance),
                None,
            )
            .unwrap_or_default()
        };
        if hwnd.0.is_null() {
            DEFER_DRAG.with(|c| *c.borrow_mut() = None);
            return (E_FAIL, DROPEFFECT(0));
        }
        // SAFETY: 投递消息后自己泵，直到 defer_wndproc 把 done 写回。
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP + 1, WPARAM(0), LPARAM(0));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
                let done = DEFER_DRAG.with(|c| c.borrow().as_ref().map_or(true, |d| d.done));
                if done {
                    break;
                }
            }
            let _ = DestroyWindow(hwnd);
        }
        DEFER_DRAG
            .with(|c| c.borrow_mut().take())
            .map(|d| (d.hr, d.effect))
            .unwrap_or((E_FAIL, DROPEFFECT(0)))
    }

    /// 光标控制的**唯一入口**：软件内设普通箭头，软件外设「箭头 + 虚线小方框」。
    ///
    /// GiveFeedback 与拖影定时器都只走这一个函数，不会互相覆盖。★ 软件内也要**显式**
    /// 设回箭头：OLE 拖拽期间鼠标被捕获，光标重新进入自家窗口时不一定收到
    /// `WM_SETCURSOR`，不主动设回去的话会一直停留在自定义光标上（正是「软件内还看到
    /// 虚线方框」的嫌疑点）。
    #[allow(unsafe_code)]
    fn apply_drag_cursor() {
        let mut pt = POINT::default();
        // SAFETY: pt 是本栈上的可写输出。
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let inside = over_own_window(pt);
        // SAFETY: 只读查询命中窗口（诊断日志用）。
        let hit = unsafe { WindowFromPoint(pt) };
        let custom = ghost_cursor();
        let mode = if inside || custom.is_none() {
            "arrow"
        } else {
            "drag"
        };
        // SAFETY: IDC_ARROW 是系统内置光标；custom 在拖拽期间有效。
        unsafe {
            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let target = if mode == "drag" { custom } else { Some(arrow) };
            let _ = SetCursor(target);
        }
        trace_now(pt, hit, inside, mode);
    }

    /// 临时诊断开关（对照实验 A）：以 `MKPSE_DRAG_DEFAULT_CURSORS=1` 启动 dev 时，
    /// GiveFeedback 返回 `DRAGDROP_S_USEDEFAULTCURSORS`，光标全交 OLE 默认反馈，
    /// 用来观察任务栏红框是否只与源端光标反馈有关。仅 debug 构建生效，正式包行为不变。
    fn default_cursors_experiment() -> bool {
        cfg!(debug_assertions)
            && std::env::var("MKPSE_DRAG_DEFAULT_CURSORS").ok().as_deref() == Some("1")
    }

    /// 临时诊断开关（对照实验 D）：`MKPSE_DRAG_NO_GHOST=1` 时不发自绘拖影，
    /// 排查任务栏红框是否与自绘置顶分层窗口干扰任务栏判定有关。仅 debug 生效。
    fn no_ghost_experiment() -> bool {
        cfg!(debug_assertions) && std::env::var("MKPSE_DRAG_NO_GHOST").ok().as_deref() == Some("1")
    }

    /// 临时诊断开关（对照裸程序）：`MKPSE_DRAG_NO_RELEASE_CAPTURE=1` 时不调
    /// `ReleaseCapture()`（裸程序不调它）。仅 debug 生效。
    fn no_release_capture_experiment() -> bool {
        cfg!(debug_assertions)
            && std::env::var("MKPSE_DRAG_NO_RELEASE_CAPTURE")
                .ok()
                .as_deref()
                == Some("1")
    }

    /// 临时诊断开关（对照裸程序）：`MKPSE_DRAG_NO_RELEASE_CAPTURE` 之外的 preferred
    /// effect 开关见 `no_preferred_effect_experiment` 调用处。
    fn no_preferred_effect_experiment() -> bool {
        cfg!(debug_assertions)
            && std::env::var("MKPSE_DRAG_NO_PREFERRED_EFFECT")
                .ok()
                .as_deref()
                == Some("1")
    }

    /// 临时诊断开关（对照裸程序）：`MKPSE_DRAG_COPY_ONLY=1` 时允许效果只给
    /// `DROPEFFECT_COPY`（裸程序同款）。仅 debug 生效。
    fn copy_only_experiment() -> bool {
        cfg!(debug_assertions) && std::env::var("MKPSE_DRAG_COPY_ONLY").ok().as_deref() == Some("1")
    }

    /// 拖影定时器：每 10ms 挪卡片，并顺手按当前位置重设光标（光标唯一入口
    /// [`apply_drag_cursor`]；只靠 GiveFeedback 的话 effect 不变时它不被调用，
    /// 光标被系统改回默认后就不会再变成自定义光标）。
    fn ghost_tick() {
        apply_drag_cursor();
        GHOST.with(|cell| {
            if let Ok(borrow) = cell.try_borrow() {
                if let Some(g) = borrow.as_ref() {
                    g.update();
                }
            }
        });
    }

    /* 拖拽期间的主窗口句柄：用来判断光标在自家窗口里还是外面 */
    thread_local! {
        static ROOT_HWND: RefCell<Option<HWND>> = const { RefCell::new(None) };
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn ghost_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        if msg == WM_TIMER {
            ghost_tick();
            return LRESULT(0);
        }
        // SAFETY: 其余消息交还系统默认窗口过程处理。
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// 注册一次分层弹窗的窗口类（进程内只注册一次）。
    #[allow(unsafe_code)]
    fn ensure_ghost_class() -> bool {
        static CLASS: OnceLock<bool> = OnceLock::new();
        *CLASS.get_or_init(|| {
            // SAFETY: 拿本模块的实例句柄注册窗口类。
            let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
                return false;
            };
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(ghost_wndproc),
                hInstance: windows::Win32::Foundation::HINSTANCE(hinstance.0),
                lpszClassName: w!("MkpSupportEaseDragGhost"),
                ..Default::default()
            };
            // SAFETY: wc 在调用期间有效；类名是静态 UTF-16 字面量。
            unsafe { RegisterClassExW(&wc) != 0 }
        })
    }

    /// 起拖拽预览窗口（失败就退化成没有自绘拖影，不挡拖拽本身）。
    #[allow(unsafe_code)]
    fn start_ghost(
        bmp: windows::Win32::Graphics::Gdi::HBITMAP,
        w: i32,
        h: i32,
        dark: bool,
    ) -> bool {
        if !ensure_ghost_class() {
            return false;
        }
        // SAFETY: 拿实例句柄创建弹窗。
        let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
            return false;
        };
        // SAFETY: 建一个兼容 DC 用来承载位图，收尾时换回旧位图并删除。
        let mem_dc = unsafe { CreateCompatibleDC(None) };
        if mem_dc.0.is_null() {
            return false;
        }
        // SAFETY: bmp 是刚画好的有效位图。
        let old_bmp = unsafe { SelectObject(mem_dc, HGDIOBJ(bmp.0)) };
        /* 诊断：选入失败说明句柄已被别处接管/释放（实验 C 的共享位图回归就是这个形状） */
        if old_bmp.0.is_null() {
            eprintln!("[drag] 拖影位图选入 mem_dc 失败 —— 位图句柄无效");
        }
        let mut cursor = POINT::default();
        // SAFETY: cursor 是本栈上的可写输出。
        if unsafe { GetCursorPos(&mut cursor) }.is_err() {
            // SAFETY: 收尾换回旧位图并释放 DC。
            unsafe {
                let _ = SelectObject(mem_dc, old_bmp);
                let _ = DeleteDC(mem_dc);
            }
            return false;
        }
        // SAFETY: 各参数都是有效值；窗口不抢焦点、置顶、点击穿透。
        let hwnd = match unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                w!("MkpSupportEaseDragGhost"),
                w!(""),
                WS_POPUP,
                cursor.x + GHOST_DX,
                cursor.y + GHOST_DY,
                w,
                h,
                None,
                None,
                Some(windows::Win32::Foundation::HINSTANCE(hinstance.0)),
                None,
            )
        } {
            Ok(hwnd) => hwnd,
            Err(_) => {
                // SAFETY: 收尾换回旧位图并释放 DC。
                unsafe {
                    let _ = SelectObject(mem_dc, old_bmp);
                    let _ = DeleteDC(mem_dc);
                }
                return false;
            }
        };
        let drag_cursor = create_drag_cursor(dark);
        let ghost = Ghost {
            hwnd,
            mem_dc,
            old_bmp,
            cursor: drag_cursor,
            w,
            h,
        };
        ghost.update();
        GHOST.with(|cell| *cell.borrow_mut() = Some(ghost));
        // SAFETY: hwnd 刚创建；先铺内容再露窗，避免在 (0,0) 闪一下。
        // 光标不在创建时设：统一走 apply_drag_cursor（唯一入口）。
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            SetTimer(Some(hwnd), GHOST_TIMER_ID, 10, None);
        }
        true
    }

    /// 拖拽结束：拆掉预览窗口、释放承载位图的 DC 与虚线光标（位图本体由调用方释放）。
    #[allow(unsafe_code)]
    fn stop_ghost() {
        let ghost = GHOST.with(|cell| cell.borrow_mut().take());
        if let Some(g) = ghost {
            // SAFETY: hwnd / mem_dc / cursor 都是 start_ghost 建出来的，这里成对收尾。
            unsafe {
                let _ = KillTimer(Some(g.hwnd), GHOST_TIMER_ID);
                let _ = DestroyWindow(g.hwnd);
                let _ = SelectObject(g.mem_dc, g.old_bmp);
                let _ = DeleteDC(g.mem_dc);
                if let Some(cursor) = g.cursor {
                    let _ = DestroyIcon(HICON(cursor.0));
                }
            }
        }
    }

    /// 拖拽源：左键一直按着就继续，松开/按 Esc 结束；光标保持系统箭头（不带复制加号）。
    #[implement(IDropSource)]
    struct FileDropSource;

    impl IDropSource_Impl for FileDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            fescapepressed: BOOL,
            grfkeystate: MODIFIERKEYS_FLAGS,
        ) -> HRESULT {
            if fescapepressed.as_bool() {
                return DRAGDROP_S_CANCEL;
            }
            if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
                return DRAGDROP_S_DROP;
            }
            S_OK
        }

        /// 光标：软件内普通箭头 / 软件外「箭头+虚线方框」（统一走 apply_drag_cursor）；
        /// 传入的 effect 记进诊断日志（任务栏红框排查）。预览卡片由 `Ghost` 单独画。
        #[allow(unsafe_code)]
        fn GiveFeedback(&self, dweffect: DROPEFFECT) -> HRESULT {
            trace_effect(dweffect);
            trace_gui_state();
            if default_cursors_experiment() {
                /* 对照实验 A：光标全部交给 OLE 默认反馈（拖影仍由定时器挪动） */
                return DRAGDROP_S_USEDEFAULTCURSORS;
            }
            /* 鼠标移动时 OLE 会反复回调这里：先按内外切换光标，再把预览卡片挪到新位置 */
            apply_drag_cursor();
            ghost_tick();
            S_OK
        }
    }

    /// 真正发起拖拽（必须在 UI 主线程、STA 上跑；`DoDragDrop` 自己泵消息直到拖完）。
    #[allow(unsafe_code)]
    fn run_drag(
        path: &Path,
        label: &str,
        name: &str,
        dark: bool,
        root: Option<HWND>,
    ) -> Result<(), String> {
        /* ★ 微软规定执行 OLE 拖放要 OleInitialize（不是 CoInitializeEx）：它在 STA 之外
        还初始化拖放/剪贴板等 OLE 专用设施。同线程已初始化过时返回 S_FALSE，一样算成功，
        也必须配对 OleUninitialize。 */
        // SAFETY: 在拉拽所在的 UI 主线程初始化 OLE；配对 OleUninitialize 在下面。
        let init = unsafe { OleInitialize(None) };
        eprintln!("[drag] OleInitialize -> {:?}", init);
        /* 诊断：拖拽线程 / 主窗口线程 / 当前前台窗口（对照裸程序用） */
        {
            let cur = unsafe { GetCurrentThreadId() };
            let main_pid = root.map(|h| {
                let mut pid = 0u32;
                let th = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
                (th, pid)
            });
            let fg = unsafe { GetForegroundWindow() };
            let mut fbuf = [0u16; 64];
            let n = unsafe { GetClassNameW(fg, &mut fbuf) };
            let fg_class =
                String::from_utf16_lossy(&fbuf[..n.clamp(0, fbuf.len() as i32) as usize]);
            let mut fg_pid = 0u32;
            let fg_th = unsafe { GetWindowThreadProcessId(fg, Some(&mut fg_pid)) };
            eprintln!(
                "[drag] thread={cur} main_thread={:?} fg=0x{:X} class={fg_class} fg_pid={fg_pid} fg_thread={fg_th}",
                main_pid,
                fg.0 as usize
            );
        }
        // 先放掉 webview 子窗口抓着的那一下鼠标捕获，让 OLE 自己接管拖拽循环。
        // SAFETY: ReleaseCapture 只影响当前线程的捕获，没有前置条件。
        if !no_release_capture_experiment() {
            let _ = unsafe { ReleaseCapture() };
        }
        let data = match shell_data_object(path) {
            Ok(data) => data,
            Err(e) => {
                if init.is_ok() {
                    // SAFETY: 与上面的 OleInitialize 配对。
                    unsafe { OleUninitialize() };
                }
                return Err(e.message().to_string());
            }
        };
        let source: IDropSource = FileDropSource {}.into();

        /* 自绘拖拽预览卡片 + 虚线方框光标：卡片整个拖拽期间跟着光标走（含自家窗口上），
        虚线方框光标只在拖出自家窗口后接管（见 apply_drag_cursor） */
        let chip = build_drag_chip(label, name, dark);
        if let Some((bmp, w, h)) = chip {
            /* 系统拖影注册成 1×1 全透明：带 IDropTargetHelper 的落点不再自己画一份
            （默认白纸图标 / 带描边的系统拖影），可见卡片只由自绘分层窗画 */
            if let Err(e) = register_empty_drag_image(&data) {
                eprintln!("[drag] 注册空拖影失败：{e}");
            }
            if no_ghost_experiment() {
                /* 实验 D：不发自绘拖影 —— 排查任务栏红框是否与自绘置顶分层窗口有关。
                位图沿用调用方既有的释放路径（拖拽结束统一 DeleteObject）。 */
                eprintln!("[drag] 实验 D：跳过自绘拖影");
            } else {
                start_ghost(bmp, w, h, dark);
            }
        }
        ROOT_HWND.with(|cell| *cell.borrow_mut() = root);

        /* ★ 任务栏红色高亮的规避（实测规律，别删）：同一进程/同一线程/同一 DoDragDrop，
        唯一差异是**拖拽瞬间的前台窗口**——前台是 Tauri 主窗口（WebView2 宿主）时任务栏
        悬停必红；拖前把前台切到这个 1x1 辅助窗（WS_EX_TOOLWINDOW 不占任务栏/Alt-Tab）
        再拖，任务栏就不再变红、也能把目标窗口拉到最前。
        辅助窗是**应用级持久资源**（[`ensure_fg_helper`]：首次拖拽建一次、跟进程同生命周期，
        不反复建/毁）；它只是原生拖拽宿主，不承担任何 UI 职责（拖影是独立的 `Ghost` 窗）。
        逃生阀：MKPSE_DRAG_NO_FG_HELPER=1（debug）可关掉。 */
        let fg_helper = if cfg!(debug_assertions)
            && std::env::var("MKPSE_DRAG_NO_FG_HELPER").ok().as_deref() == Some("1")
        {
            None
        } else {
            ensure_fg_helper()
        };
        if let Some(h) = fg_helper {
            // SAFETY: 当前进程是前台进程，可切前台到辅助窗。
            let ok = unsafe { SetForegroundWindow(h) };
            if cfg!(debug_assertions) {
                let fg = unsafe { GetForegroundWindow() };
                eprintln!(
                    "[drag] 前台切辅助窗 -> ok={} fg_class={}",
                    ok.as_bool(),
                    window_class(fg)
                );
            }
        }

        // SAFETY: 两个接口对象都活着直到 DoDragDrop 返回；DoDragDrop 在拖拽期间泵消息。
        /* 允许 COPY|MOVE|LINK（与资源管理器一致），Preferred DropEffect 已标成 COPY；
        诊断开关 copy_only 时退回裸程序同款（只允许 COPY） */
        let allowed = if copy_only_experiment() {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
        };
        eprintln!(
            "[drag] 开关：no_preferred_effect={} copy_only={}",
            no_preferred_effect_experiment(),
            copy_only_experiment()
        );
        let defer = cfg!(debug_assertions)
            && std::env::var("MKPSE_DRAG_DEFER_MESSAGE").ok().as_deref() == Some("1");
        let (hr, _final_effect) = if defer {
            eprintln!("[drag] 实验 P4：PostMessage 推迟到独立消息派发再 DoDragDrop");
            defer_drag(&data, &source, allowed)
        } else {
            let mut e = DROPEFFECT(0);
            let hr = unsafe { DoDragDrop(&data, &source, allowed, &mut e) };
            (hr, e)
        };
        if let Some(h) = fg_helper {
            // SAFETY: 读当前前台；只在“前台仍在辅助窗”且主窗口还在、可见、未最小化时
            // 才切回主窗口 —— 落点应用已激活、或主窗口被最小化/关闭时绝不抢焦点。
            let fg = unsafe { GetForegroundWindow() };
            if fg == h || fg.0.is_null() {
                if let Some(root) = root {
                    // SAFETY: 只读查主窗口可见性/最小化状态。
                    let usable =
                        unsafe { IsWindowVisible(root).as_bool() && !IsIconic(root).as_bool() };
                    if usable {
                        // SAFETY: 把前台还给主窗口（避免和落点抢焦点）。
                        let ok = unsafe { SetForegroundWindow(root) };
                        if cfg!(debug_assertions) {
                            eprintln!("[drag] 前台还回主窗口 -> ok={}", ok.as_bool());
                        }
                    }
                }
            }
        }
        ROOT_HWND.with(|cell| *cell.borrow_mut() = None);
        stop_ghost();
        if let Some((bmp, _, _)) = chip {
            // SAFETY: 预览窗口已拆、位图不再被任何 DC 选中，释放。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
        }
        if init.is_ok() {
            // SAFETY: 与上面的 OleInitialize 配对（含返回 S_FALSE 的情况）。
            unsafe { OleUninitialize() };
        }
        if hr == DRAGDROP_S_DROP || hr == DRAGDROP_S_CANCEL {
            Ok(())
        } else if hr.is_ok() {
            /* 其他成功码（例如没落到任何目标）不算错误，用户只是白拖了一下 */
            Ok(())
        } else {
            Err(format!("0x{:08X}", hr.0))
        }
    }

    pub(super) fn drag(
        window: &WebviewWindow,
        path: &Path,
        label: &str,
        name: &str,
        dark: bool,
    ) -> Result<(), DragFailure> {
        let target = path.to_path_buf();
        let label = label.to_owned();
        let name = name.to_owned();
        let win = window.clone();
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        window
            .run_on_main_thread(move || {
                /* tauri 侧 HWND 来自另一个 windows 版本，取裸指针装回本 crate 的 HWND */
                let root = win.hwnd().ok().map(|h| HWND(h.0));
                let _ = tx.send(run_drag(&target, &label, &name, dark, root));
            })
            .map_err(|e| DragFailure::Failed(e.to_string()))?;
        rx.recv()
            .map_err(|e| DragFailure::Failed(e.to_string()))?
            .map_err(DragFailure::Failed)
    }

    /// 诊断（对照裸程序）：建一个纯 Win32 小窗，点击窗口按最简 OLE 拖拽发起，
    /// 不经过 webview / ghost。`MKPSE_DRAG_EMBED_MAIN=1` 时建在主线程（tao 消息循环驱动），
    /// 否则建在独立线程（自带消息循环）。用来区分"主线程环境"与"WebView2 指针流程"。
    #[allow(unsafe_code, dead_code)]
    fn create_embed_test_window(path: std::path::PathBuf) {
        EMBED_TEST_FILE.with(|c| *c.borrow_mut() = Some(path));
        let hinstance = unsafe { GetModuleHandleW(None) }
            .map(|m| windows::Win32::Foundation::HINSTANCE(m.0))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(embed_test_wndproc),
            hInstance: hinstance,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: w!("MkpEmbedDragTest"),
            ..Default::default()
        };
        // SAFETY: 注册窗口类并建一个普通小窗。
        let hwnd = unsafe {
            let _ = RegisterClassExW(&wc);
            CreateWindowExW(
                Default::default(),
                w!("MkpEmbedDragTest"),
                w!("Embedded Drag Test - press and drag"),
                WS_OVERLAPPEDWINDOW,
                200,
                200,
                420,
                180,
                None,
                None,
                Some(hinstance),
                None,
            )
        };
        match hwnd {
            Ok(hwnd) => unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
            },
            Err(_) => eprintln!("[embed-drag] 建窗失败"),
        }
    }

    /// 拖前切前台用的辅助窗过程：默认过程即可。
    #[allow(unsafe_code)]
    unsafe extern "system" fn fg_helper_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        // SAFETY: 默认窗口过程。
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    thread_local! {
        /* 拖拽宿主辅助窗：应用级持久资源（首次拖拽建一次，随进程生命周期，不反复建/毁） */
        static FG_HELPER: Cell<Option<HWND>> = const { Cell::new(None) };
    }

    /// 取（必要时首次创建）拖拽宿主辅助窗：1x1 顶层弹出窗 + `WS_EX_TOOLWINDOW`，
    /// 不占任务栏按钮、不进 Alt-Tab、不参与任何 UI。返回 `None` 表示建不出来（拖拽照常走）。
    #[allow(unsafe_code)]
    fn ensure_fg_helper() -> Option<HWND> {
        FG_HELPER.with(|cell| {
            if let Some(h) = cell.get() {
                return Some(h);
            }
            let hinstance = unsafe { GetModuleHandleW(None) }
                .map(|m| windows::Win32::Foundation::HINSTANCE(m.0))
                .unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(fg_helper_wndproc),
                hInstance: hinstance,
                lpszClassName: w!("MkpDragFgHelper"),
                ..Default::default()
            };
            // SAFETY: 注册窗口类（重复注册返回已存在，无害）并建 1x1 顶层弹出窗。
            let h = unsafe {
                let _ = RegisterClassExW(&wc);
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    w!("MkpDragFgHelper"),
                    w!(""),
                    WS_POPUP | WS_VISIBLE,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    Some(hinstance),
                    None,
                )
            };
            match h {
                Ok(h) => {
                    cell.set(Some(h));
                    Some(h)
                }
                Err(_) => None,
            }
        })
    }

    thread_local! {
        /* 主窗口 HWND（内嵌测试窗对照"拖前把前台切回主窗口"用） */
        static EMBED_ROOT_HWND: Cell<Option<HWND>> = const { Cell::new(None) };
    }

    #[allow(unsafe_code, dead_code)]
    pub(super) fn spawn_embedded_test_window(path: std::path::PathBuf, root: Option<isize>) {
        if let Some(raw) = root {
            EMBED_ROOT_HWND.with(|c| c.set(Some(HWND(raw as *mut core::ffi::c_void))));
        }
        if std::env::var("MKPSE_DRAG_EMBED_CHILD").ok().as_deref() == Some("1") {
            let Some(root_raw) = root else {
                eprintln!("[embed-drag] E-child 缺主窗口 HWND");
                return;
            };
            create_embed_child_window(path, HWND(root_raw as *mut core::ffi::c_void));
            return;
        }
        if std::env::var("MKPSE_DRAG_EMBED_MAIN").ok().as_deref() == Some("1") {
            eprintln!("[embed-drag] 主线程建窗（tao 消息循环驱动）");
            create_embed_test_window(path);
            return;
        }
        std::thread::spawn(move || {
            // SAFETY: 独立线程自己初始化 OLE，循环退出时配对释放。
            let init = unsafe { OleInitialize(None) };
            eprintln!("[embed-drag] 独立线程建窗 OleInitialize -> {init:?}");
            create_embed_test_window(path);
            // SAFETY: 标准消息循环；退出时配对 OleUninitialize。
            unsafe {
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                OleUninitialize();
            }
        });
    }

    thread_local! {
        static EMBED_CHILD_FILE: RefCell<Option<std::path::PathBuf>> =
            const { RefCell::new(None) };
    }

    /// 实验 E-child：在 Tauri 主窗口里建一个真正的 `WS_CHILD` 普通子窗口（主线程），
    /// 点它时 `WM_LBUTTONDOWN` 同步走与报告页完全相同的 [`run_drag`]（同一数据对象、
    /// 同一拖拽源、同一拖影配置），只是发起路径不经过 WebView2 指针事件。
    #[allow(unsafe_code, dead_code)]
    fn create_embed_child_window(path: std::path::PathBuf, root: HWND) {
        EMBED_CHILD_FILE.with(|c| *c.borrow_mut() = Some(path));
        let hinstance = unsafe { GetModuleHandleW(None) }
            .map(|m| windows::Win32::Foundation::HINSTANCE(m.0))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(embed_child_wndproc),
            hInstance: hinstance,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: unsafe { GetSysColorBrush(COLOR_BTNFACE) },
            lpszClassName: w!("MkpEmbedDragChild"),
            ..Default::default()
        };
        // SAFETY: 注册窗口类，并在主窗口客户区左上角建一个可见的子窗口。
        let hwnd = unsafe {
            let _ = RegisterClassExW(&wc);
            CreateWindowExW(
                Default::default(),
                w!("MkpEmbedDragChild"),
                w!("E-child: press and drag (run_drag)"),
                WS_CHILD | WS_VISIBLE | WS_BORDER,
                24,
                24,
                280,
                110,
                Some(root),
                None,
                Some(hinstance),
                None,
            )
        };
        match hwnd {
            Ok(h) => {
                // SAFETY: 把子窗口提到同级子窗口之上，别被 WebView2 盖住；再挂个定时器
                // 每 300ms 重新置顶（WebView2 自己的子窗口会在布局/激活时抢 z-order）。
                unsafe {
                    let _ = SetWindowPos(
                        h,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    SetTimer(Some(h), 0xE1, 300, None);
                }
                eprintln!("[embed-drag] E-child 子窗口已创建（WS_CHILD, 走 run_drag）");
            }
            Err(_) => eprintln!("[embed-drag] E-child 建窗失败"),
        }
    }

    #[allow(unsafe_code, dead_code)]
    unsafe extern "system" fn embed_child_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_LBUTTONDOWN => {
                let file = EMBED_CHILD_FILE.with(|c| c.borrow().clone());
                if let Some(path) = file {
                    let minimal =
                        std::env::var("MKPSE_DRAG_CHILD_MINIMAL").ok().as_deref() == Some("1");
                    if minimal {
                        eprintln!("[embed-drag] E-child(minimal) 发起最简拖拽（同顶层测试窗代码）");
                        embed_minimal_drag(&path);
                    } else {
                        // SAFETY: 只读查顶层祖先（= Tauri 主窗口）。
                        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        eprintln!("[embed-drag] E-child 发起 run_drag（与报告页同一套代码）");
                        if let Err(e) = run_drag(&path, "测试", &name, false, Some(root)) {
                            eprintln!("[embed-drag] E-child run_drag 失败：{e}");
                        }
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                // SAFETY: 定时把子窗口钉到同级最上层，避免被 WebView2 盖住。
                unsafe {
                    let _ = SetWindowPos(hwnd, Some(HWND_TOP), 24, 24, 280, 110, SWP_NOACTIVATE);
                }
                LRESULT(0)
            }
            // SAFETY: 其余消息交默认过程（背景刷由窗口类提供）。
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    /// 实验 E-webview-odt：把 WebView2 的 `AllowExternalDrop` 读原值 → 设 false → 再读回。
    /// 只动这一个属性（不动 wry drag_drop_handler），日志前缀 `[drag-odt]`。
    #[allow(unsafe_code, dead_code)]
    pub(super) fn set_allow_external_drop_false(
        controller: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    ) {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller4;
        use windows_core_062::Interface;
        // SAFETY: controller 有效；cast 查 Controller4 接口（旧运行时可能没有）。
        let c4: windows_core_062::Result<ICoreWebView2Controller4> =
            controller.cast::<ICoreWebView2Controller4>();
        match c4 {
            Ok(c4) => {
                let mut before = windows_core_062::BOOL(0);
                // SAFETY: before 是本栈上的可写输出。
                let r0 = unsafe { c4.AllowExternalDrop(&mut before) };
                // SAFETY: 只设这一个属性。
                let r1 = unsafe { c4.SetAllowExternalDrop(false) };
                let mut after = windows_core_062::BOOL(0);
                // SAFETY: after 是本栈上的可写输出。
                let r2 = unsafe { c4.AllowExternalDrop(&mut after) };
                eprintln!(
                    "[drag-odt] AllowExternalDrop 原值={:?} 设false={:?} 设后={:?}（r0={r0:?} r1={r1:?} r2={r2:?}）",
                    before.as_bool(),
                    r1.is_ok(),
                    after.as_bool(),
                );
            }
            Err(e) => eprintln!("[drag-odt] 取 ICoreWebView2Controller4 失败：{e}"),
        }
    }

    thread_local! {
        static EMBED_TEST_FILE: RefCell<Option<std::path::PathBuf>> = const { RefCell::new(None) };
    }

    #[allow(unsafe_code, dead_code)]
    unsafe extern "system" fn embed_test_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_LBUTTONDOWN => {
                let file = EMBED_TEST_FILE.with(|c| c.borrow().clone());
                if let Some(path) = file {
                    if std::env::var("MKPSE_DRAG_EMBED_FG_ROOT").ok().as_deref() == Some("1") {
                        if let Some(root) = EMBED_ROOT_HWND.with(|c| c.get()) {
                            // SAFETY: 把前台窗口切回主窗口再开拖（对照"前台=Tauri 主窗口"假设）。
                            let ok = unsafe { SetForegroundWindow(root) };
                            eprintln!(
                                "[embed-drag] 拖前 SetForegroundWindow(root) -> ok={}",
                                ok.as_bool()
                            );
                        }
                    }
                    embed_minimal_drag(&path);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: 退出线程消息循环。
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            // SAFETY: 其余消息交默认过程。
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    /// 内嵌测试窗用的最简拖拽（与独立裸程序同款）：BHID_DataObject + DoDragDrop(COPY)，
    /// GiveFeedback 交系统默认光标，不写 Preferred DropEffect、不碰 ghost/拖影注册。
    #[allow(unsafe_code, dead_code)]
    fn embed_minimal_drag(path: &std::path::Path) {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0u16]).collect();
        let item: windows::core::Result<IShellItem> = unsafe {
            SHCreateItemFromParsingName(windows::core::PCWSTR(wide.as_ptr()), None::<&IBindCtx>)
        };
        match item.and_then(|it| unsafe {
            it.BindToHandler::<_, IDataObject>(None::<&IBindCtx>, &BHID_DataObject)
        }) {
            Ok(data) => {
                let source: IDropSource = EmbedDropSource {}.into();
                let mut effect = DROPEFFECT(0);
                // SAFETY: 数据对象与拖拽源在 DoDragDrop 返回前有效。
                let hr = unsafe { DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) };
                eprintln!(
                    "[embed-drag] DoDragDrop hr=0x{:08X} effect=0x{:X}",
                    hr.0, effect.0
                );
            }
            Err(e) => eprintln!("[embed-drag] 数据对象失败：{e}"),
        }
    }

    /// 最简拖拽源：光标全部交系统，左键松开才落放（同裸程序）。
    #[implement(IDropSource)]
    struct EmbedDropSource;

    impl IDropSource_Impl for EmbedDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            fescapepressed: BOOL,
            grfkeystate: MODIFIERKEYS_FLAGS,
        ) -> HRESULT {
            if fescapepressed.as_bool() {
                return DRAGDROP_S_CANCEL;
            }
            if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
                return DRAGDROP_S_DROP;
            }
            S_OK
        }

        fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 拖拽卡片本体要矮一点，位图就是卡片本体（没有外圈阴影留白）。
        #[test]
        #[allow(unsafe_code)]
        fn drag_chip_is_slim_with_fade() {
            for dark in [false, true] {
                let (bmp, w, h) = build_drag_chip(
                    "处理后文件",
                    "Calibration_Combined_20270101171725.gcode",
                    dark,
                )
                .unwrap();
                assert_eq!(h, style().height, "位图就是卡片本体，没有外圈留白");
                assert!(w >= 100, "卡片宽度至少 100px，实际 {w}");
                // SAFETY: 位图刚建出来，测试用完释放。
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                }
            }
        }

        /// 任务栏的拖放判定走的是「从数据对象取 Shell 条目」这条链，哪一环断了它就不认
        /// （红框 / 不激活）。这里把链路全测一遍：GetData(CF_HDROP) 真能读出路径、
        /// GetData(Shell IDList) 真能取到数据、SHCreateShellItemArrayFromDataObject 能拿到
        /// 1 个条目；顺手枚举全部格式打印（与资源管理器 / Chromium 拖拽比对用）。
        #[test]
        #[allow(unsafe_code)]
        fn shell_data_object_formats_and_item_array() {
            use windows::Win32::System::Com::{
                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, DATADIR_GET,
                DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
            };
            use windows::Win32::System::DataExchange::{
                GetClipboardFormatNameW, RegisterClipboardFormatW,
            };
            use windows::Win32::System::Ole::{ReleaseStgMedium, CF_HDROP};
            use windows::Win32::UI::Shell::{
                IShellItemArray, SHCreateShellItemArrayFromDataObject, DROPFILES,
            };
            let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let path = std::env::temp_dir().join("mkp_drag_format_probe.gcode");
            crate::fsx::atomic::atomic_write(&path, b"; probe\n").unwrap();
            let data = shell_data_object(&path).unwrap();

            /* 1. 全量格式枚举（诊断：比对 Explorer / Chromium 拖拽还差哪些格式） */
            let enum_fmt = unsafe { data.EnumFormatEtc(DATADIR_GET.0 as u32) }.unwrap();
            loop {
                let mut buf = [FORMATETC::default(); 16];
                let mut fetched: u32 = 0;
                let hr = unsafe { enum_fmt.Next(&mut buf, Some(&mut fetched)) };
                if fetched == 0 {
                    break;
                }
                for fmt in &buf[..fetched as usize] {
                    let name = if fmt.cfFormat < 0xC000 {
                        match fmt.cfFormat {
                            15 => "CF_HDROP".to_owned(),
                            other => format!("CF_{other}"),
                        }
                    } else {
                        let mut b = [0u16; 80];
                        // SAFETY: 只读查询注册格式名。
                        let n = unsafe { GetClipboardFormatNameW(fmt.cfFormat as u32, &mut b) };
                        String::from_utf16_lossy(&b[..n.clamp(0, b.len() as i32) as usize])
                    };
                    eprintln!("[drag-test] format: {name} (cf=0x{:04X})", fmt.cfFormat);
                }
                if hr != S_OK {
                    break;
                }
            }

            let fmt = |cf: u16| FORMATETC {
                cfFormat: cf,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };

            /* 2. GetData(CF_HDROP) 真取数据并解析出路径 */
            let hdrop = fmt(CF_HDROP.0);
            let mut medium = unsafe { data.GetData(&hdrop) }.expect("GetData(CF_HDROP)");
            // SAFETY: hGlobal 来自 GetData，锁住读到路径后立刻解锁。
            let ptr = unsafe { GlobalLock(medium.u.hGlobal) };
            assert!(!ptr.is_null(), "CF_HDROP 全局内存锁不住");
            let df = unsafe { ptr.cast::<DROPFILES>().read() };
            assert!(df.fWide.as_bool(), "CF_HDROP 应是宽字符");
            let mut name: Vec<u16> = Vec::new();
            // SAFETY: pFiles 之后的宽字符串以 0 结尾，读第一个文件名。
            unsafe {
                let base = ptr.cast::<u8>().add(df.pFiles as usize).cast::<u16>();
                let mut i = 0usize;
                loop {
                    let c = *base.add(i);
                    if c == 0 {
                        break;
                    }
                    name.push(c);
                    i += 1;
                }
            }
            let dropped = String::from_utf16_lossy(&name);
            // SAFETY: 与上面的 GlobalLock 配对。
            unsafe {
                let _ = GlobalUnlock(medium.u.hGlobal);
                ReleaseStgMedium(&mut medium);
            }
            assert!(
                dropped.contains("mkp_drag_format_probe.gcode"),
                "CF_HDROP 路径不对：{dropped}"
            );

            /* 3. GetData(Shell IDList) 真取数据 */
            // SAFETY: 注册一个只读的剪贴板格式名。
            let cf_idlist = unsafe { RegisterClipboardFormatW(w!("Shell IDList Array")) } as u16;
            let idlist = fmt(cf_idlist);
            let mut medium2 = unsafe { data.GetData(&idlist) }.expect("GetData(Shell IDList)");
            // SAFETY: 取到的 medium 用完释放。
            unsafe {
                ReleaseStgMedium(&mut medium2);
            }

            /* 4. 任务栏判定的那条链：从数据对象取 Shell 条目数组 */
            let array: IShellItemArray = unsafe { SHCreateShellItemArrayFromDataObject(&data) }
                .expect("SHCreateShellItemArrayFromDataObject");
            // SAFETY: array 刚从数据对象绑出来，GetCount 只读。
            let count = unsafe { array.GetCount() }.unwrap();
            assert_eq!(count, 1, "Shell 条目数应为 1");

            let _ = std::fs::remove_file(&path);
            if init.is_ok() {
                // SAFETY: 与上面的 CoInitializeEx 配对。
                unsafe { CoUninitialize() };
            }
        }

        /// 超长文件名走中间省略，保住扩展名。
        #[test]
        fn long_name_is_middle_elided() {
            let long = "Calibration_Combined_Very_Long_Name_20270101171725.gcode";
            let cut = elide_middle(long, 38);
            assert!(cut.chars().count() <= 38);
            assert!(cut.contains('…'));
            assert!(cut.ends_with(".gcode"));
        }

        /// 拖拽光标是「白色箭头 + 右下角小虚线方框」（能建出来就够，形状靠真机看）。
        #[test]
        #[allow(unsafe_code)]
        fn drag_cursor_is_arrow_with_dashed_box() {
            for dark in [false, true] {
                let cursor = create_drag_cursor(dark);
                assert!(
                    cursor.is_some(),
                    "箭头 + 虚线方框光标必须能创建（dark={dark}）"
                );
                if let Some(cursor) = cursor {
                    // SAFETY: 刚建出来的光标，测试用完销毁。
                    unsafe {
                        let _ = DestroyIcon(HICON(cursor.0));
                    }
                }
            }
        }

        /// 分层预览窗口能创建、铺内容并拆掉（不弹消息循环，只验证创建与清理这条链）；
        /// 同时确认它对命中测试是穿透的（光标落在卡片上时 `WindowFromPoint` 不返回它），
        /// 不然拖拽落点的命中会被自己的预览窗挡住。
        #[test]
        #[allow(unsafe_code)]
        fn ghost_window_starts_and_stops() {
            let (bmp, w, h) = build_drag_chip(
                "原始文件",
                "Calibration_Combined_20270101171725_original.gcode",
                false,
            )
            .unwrap();
            assert!(start_ghost(bmp, w, h, false), "拖拽预览窗口必须能创建");
            let hwnd = GHOST
                .with(|cell| cell.borrow().as_ref().map(|g| g.hwnd))
                .expect("预览窗口句柄");
            let mut cursor = POINT::default();
            // SAFETY: cursor 是本栈上的可写输出。
            unsafe {
                let _ = GetCursorPos(&mut cursor);
            }
            let inside = POINT {
                x: cursor.x + GHOST_DX + 12,
                y: cursor.y + GHOST_DY + 12,
            };
            // SAFETY: 只读查询给定屏幕点上的窗口。
            let hit = unsafe { windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(inside) };
            assert_ne!(hit, hwnd, "预览窗必须点击穿透，WindowFromPoint 不能命中它");
            stop_ghost();
            // SAFETY: 预览窗口已拆，位图不再被选中，测试用完释放。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::path::Path;
    use std::sync::mpsc;

    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use tauri::WebviewWindow;

    use super::DragFailure;

    /// 在 webview 的 NSView 上发起一次文件拖拽。
    #[allow(unsafe_code, deprecated)]
    fn start_drag(ptr: *mut core::ffi::c_void, filename: &str) -> Result<(), String> {
        // SAFETY: macOS 上 Tauri 给的是这扇窗的 WKWebView（NSView 子类），
        // 指针在窗口存活期间有效；调用点已保证在主线程。
        let view: &NSView = unsafe { &*ptr.cast::<NSView>() };
        let Some(ns_window) = view.window() else {
            return Err("webview has no window".to_owned());
        };
        // 当前指针位置（屏幕坐标）→ 窗口坐标，再换算到视图坐标给拖拽矩形用。
        let screen_point = NSEvent::mouseLocation();
        let window_point = ns_window.convertPointFromScreen(screen_point);
        let view_point = view.convertPoint_fromView(window_point, None);
        let rect = NSRect::new(
            NSPoint::new(view_point.x - 16.0, view_point.y - 16.0),
            NSSize::new(32.0, 32.0),
        );
        let Some(event) = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDown,
            window_point,
            NSEventModifierFlags::empty(),
            0.0,
            ns_window.windowNumber(),
            None,
            0,
            1,
            1.0,
        ) else {
            return Err("cannot synthesize drag event".to_owned());
        };
        let ns_filename = NSString::from_str(filename);
        // SAFETY: 视图与事件都活在这一帧；AppKit 会在返回前接走会话，之后按自己的节奏跑。
        let started = view.dragFile_fromRect_slideBack_event(&ns_filename, rect, true, &event);
        if started {
            Ok(())
        } else {
            Err("AppKit refused to start the drag".to_owned())
        }
    }

    pub(super) fn drag(
        window: &WebviewWindow,
        path: &Path,
        _label: &str,
        _name: &str,
        _dark: bool,
    ) -> Result<(), DragFailure> {
        let filename = path.to_string_lossy().into_owned();
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        window
            .with_webview(move |webview| {
                let ptr = webview.inner();
                if ptr.is_null() {
                    let _ = tx.send(Err("webview pointer is null".to_owned()));
                    return;
                }
                let _ = tx.send(start_drag(ptr, &filename));
            })
            .map_err(|e| DragFailure::Failed(e.to_string()))?;
        rx.recv()
            .map_err(|e| DragFailure::Failed(e.to_string()))?
            .map_err(DragFailure::Failed)
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use std::path::Path;

    use tauri::WebviewWindow;

    use super::DragFailure;

    pub(super) fn drag(
        _window: &WebviewWindow,
        _path: &Path,
        _label: &str,
        _name: &str,
        _dark: bool,
    ) -> Result<(), DragFailure> {
        Err(DragFailure::Unsupported)
    }
}
