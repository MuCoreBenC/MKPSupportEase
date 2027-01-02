#![recursion_limit = "256"]

//! SupportEase 的 Rust 侧。
//!
//! 结构就四块：
//! - [`error`] —— 跨 IPC 边界的错误模型（与 `src/api/contract.ts` 对齐）
//! - [`obs`] —— 日志与 trace id
//! - [`fsx`] —— 两层数据根、防穿越、唯一的写盘出口
//! - [`ipc`] —— 前端能调的命令
//!
//! 启动顺序有讲究：**先建数据根，再装日志**（日志要写进 `internal_root/logs`），
//! 而这两步失败都不阻断启动 —— 用户要的是软件能开，不是日志齐全。

/// 原生应用菜单：精简到「关于 / 隐藏 / 退出」，跟随界面语言（2026-12-16）。
pub mod app_menu;
pub mod archive;
/// **参数分流**：切片器（BambuStudio）带 `--Toml/--Gcode` 调我们时走钩子，否则开界面
/// （见 [`args::Mode`]）。它是本程序"一个可执行物两种角色"的那半张脸。
pub mod args;
/// **进程启动的运行时数据初始化**：界面与钩子共用一份，凭据由 [`boot::Runtime`] 表达。
pub mod boot;
pub mod chrome;
/// **开发台的故障档位表**（2026-10-19）：给某一个 API 方法装一条错，客户端里所有走
/// 这个方法的界面从此真的报错。**无条件编译** —— 造错发生在客户端进程里（工作台那条
/// loopback 只过一个 id），而客户端是普通构建；正式包里没有命令发得进来，这张表恒不被问到。
pub mod devfault;
/// **开发台的演出脚本**（`hook-sim` 假钩子与开发台共用一份）。
///
/// ★ 2026-10-14 起**不再门在 workbench 档**：演出发生在**客户端进程**
/// （工作台那档没有客户端窗口，只能发一条 `dev-scene` 让客户端演，见模块头）。
/// 它**不是产品行为**：客户端侧唯一入口是那条通道消息（真钩子从不发它）。
pub mod devsim;
pub mod error;
/// **Windows 前台焦点增强**：`set_focus` 撞前台锁时的有界补救（只 Windows 编译）
#[cfg(target_os = "windows")]
pub mod focus;
pub mod fsx;
/// **后处理钩子**：切片器导出 G-code 时调的那一次 —— 预设 → IR → 12 步管线（原地覆盖），
/// 跑完**立刻退**（切片器一秒都不多等）。窗口不在这里，见 [`hook_ipc`] 与 [`hook_ui`]。
pub mod hook;
/// **钩子 ↔ 界面 的那条通道**（一行一个 JSON，走 127.0.0.1）：跑完就退的那一侧往里写，
/// 留着窗口的那一侧读它。为什么窗口不能住在钩子进程里 —— 见该模块头。
pub mod hook_ipc;
/// **通道的显示那一半**：进度模态框的数据（事件 + 全量快照）、那颗「停止」、机型那一问。
pub mod hook_ui;
pub mod ipc;
/// **编译期内核源码快照**：每次后处理的执行记录旁要随附当时实际参与处理的内核源码；
/// 内容由 `build.rs` 收集并压成确定性 gzip 嵌入，运行时不读仓库。
pub mod kernel_snapshot;
/// 旧版数据根的只读入口 —— 校准模型缓存的回落来源
pub mod legacy;
/// **后处理执行归档**：原文件 / 输出文件 / 执行记录（`_meta.json`）三件套。
/// 落点 `<用户根>/gcode_history/<日期>/` —— 报告页的数据源（见 [`archive`] 模块头）。
/// 写盘日志的字段拼装（两档共用；工作台的值类日志复用它的 `FieldChange`）
pub mod logfmt;
/// 把归档文件交给系统拖出去（Windows OLE / macOS AppKit），报告页底部文件清单用。
mod native_drag;
/// 系统通知（2026-10-17）：设置页「处理完成发送系统通知」那一格的真实现。
pub mod notify;
pub mod obs;
/// 预设数据的**纯读写与解析核心**：机型目录 / 资产 / 套餐 / 字段定义 / 界面布局，
/// 加上三层取值。[`presetdata::Presets::load_from`] 只要一个根。
///
/// **不带 feature gate** —— 客户端与工作台共用同一份代码，但两边读的层不同：
/// 工作台读 `<repo>/presets`（仓库里的开发源数据），客户端只读 catalog
/// （`appDataDir/catalog.json`，definition 由发布构建从同一批源算出）。
///
/// **数据根不在这里决定**，也**不在运行时读仓库** —— 客户端跑在一台没有仓库的机器上。
///
/// 与 [`ipc`] 的关系：`ipc` 是客户端命令面（什么能调），这一层是数据面（怎么读）——
/// 命令面挂在 `ipc` 上，解析逻辑住在这里，工作台也直接用它。
/// **我是被谁拉起来的**（2026-10-20）：后处理钩子是被**那一趟切片的 Bambu Studio**
/// 拉起来的 ⇒ 父进程号 = "最后处理用的是哪个切片器"的唯一不靠猜的答案。
/// 记进执行记录（`archive::Meta::slicer_pid`）。
pub mod parent;
pub mod presetdata;
/// **起子进程时不弹控制台窗口**（Windows）：`powershell` / `cmd` 那几处一律走 `.quiet()`。
///
/// 不加这一位，后处理跑完发系统通知时旁边会冒出一扇黑框（2026-11-18 作者截图）。
pub mod quiet;
/// **执行记录的自动清理**：设置页那个开关打开时，按「条数 + 空间」双限静默清掉
/// `gcode_history` 里最旧的记录（**最新那条永远不删** —— 不按日历天数清，
/// 停用多久都不会把用户最后一次的记录带走）。见 [`retention`] 模块头。
pub mod retention;
/// **新数据世界**：随包 catalog 的释放口 + 说明书 / 交付文件的落点规则
/// （落点 = `catalog.path`，见 [`runtime::paths`]）。
/// 客户端首屏（九条预设读命令）从这里出数 —— 首屏唯一数据源 = catalog
/// （docs/DATA-ARCHITECTURE.md 判据 4；旧世界 `client/` 的 include_str! 铺盘已退役）。
pub mod runtime;
mod vision;
/// **绿色版的第一道门**（Windows）：这台机器有没有 WebView2 运行时。
///
/// 安装包会替用户装它；绿色版（单 exe / zip）没有那一层 —— 缺了就在建窗之前用系统消息框
/// 说清楚、把人送到微软的下载页，而不是"双击了、什么都没发生"。
///
/// ★ 只有 Windows 需要判（macOS 用系统自带的 WKWebView）。
#[cfg(target_os = "windows")]
pub mod webview2;
// 工作台（B03）。**默认构建里下面这一行不成立**，所以 `src/workbench/` 整个子树连编译
// 都不会被碰，给用户的二进制里搜不到任何 `wb_` 命令。
// 设计来源见 git 历史（旧 spec：.comate/specs/b03-backstage-workbench/doc.md §4，2026-10-11 删）
//
// （这里刻意用行注释：块注释在 Rust 里是可嵌套的，正文里出现 `/` 加 `*` 会开一个新注释，
// 而路径通配写法很容易写出那两个字符。）
#[cfg(feature = "workbench")]
pub mod workbench;

/* `Manager` 只被客户端窗口那一段（`get_webview_window`）用到 —— 工作台构建里没有
main 窗口，那段整个不编译，导入留着就是一条 unused import（CI 的 clippy 带
`-D warnings`，警告即失败），所以它跟着同一道闸门走 */
#[cfg(not(feature = "workbench"))]
use tauri::{Emitter, Manager};

/// 界面的入口（也是唯一入口）。
///
/// 参数 [`boot::Runtime`] 是「运行时数据已经装好」的凭据 —— 拿不到它就进不来，
/// 见 [`crate::boot`]。
///
/// **钩子进程不走这里**：切片器带 `--Toml/--Gcode` 拉起来的那一次走
/// [`crate::hook::run_with_channel`]（干活 + 退出码，不开窗、不建 Tauri 应用）；
/// 窗口留在**这个**常驻进程里，靠 [`hook_ipc`] 那条通道喂它（见 [`hook_ui`] 模块头）。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
/* ---------- 构建指纹（2026-11-02） ----------
 *
 * 唯一用途：回答「现在跑的这个进程，是哪一次编译出来的」—— 以前这个问题只能靠猜，
 * 于是反复出现「你是不是没重新编译后端」这种没有证据的互疑。
 *
 * 三格都要一起看，单看一格会骗人：
 * - `编译时刻` 比源码 / 提交都晚 ⇒ 这一次确实重编了（不管 `target` 目录的 mtime 多旧）；
 * - `提交` 带 `-dirty` ⇒ 编的时候工作区有未提交改动（改完没提交也能对上）；
 * - `档位` ⇒ 两档共用可执行文件名，光看进程名分不出是客户端还是工作台。
 *
 * 后两格由 `build.rs` 刻进来；**编译时刻不刻** —— 运行时读 exe 的 mtime（见下），
 * 所以它不可能是"build.rs 那一刻"，也不会因为 build.rs 没重跑而过期。
 */
pub const GIT_COMMIT: &str = env!("MKPSE_GIT_COMMIT");
pub const BUILD_TIER: &str = env!("MKPSE_BUILD_TIER");
/// 客户端构建类型：`dev` / `installed` / `portable`。由构建入口显式注入，
/// 不按版本号 / 路径 / 调试文件推断（见 `docs/PRESET-PROVENANCE-SPEC.md` §2）。
pub const BUILD_KIND: &str = env!("MKPSE_BUILD_KIND");

/// 一行人读的指纹（日志用）。
///
/// # 时间的那一格为什么**运行时**读文件，不用 build.rs 刻的常量
///
/// 以前用 `MKPSE_BUILD_TIME`（build.rs 跑的时刻）当这一格，作者实测到两层误差：
///
/// 1. 指纹印 `11-02T15:59Z`，二进制其实是 `11-03 11:13`（差 11 小时）——
///    cargo 判定"产物已是最新"时根本不跑 build.rs；
/// 2. 给它加了 `rerun-if-changed` 之后还差 1 分钟（`12:58:22` vs `12:59:37`）
///    —— 因为 build script 跑在**链接之前**。
///
/// **`编译于` 想回答的其实是"这个 exe 是何时生成的"**，那就直接问文件：
/// 读 `current_exe()` 的 mtime。它是链接完成那一刻，不会早、也不会过期。
///
/// 而那个 `rustc-env` 还有个贵得多的副作用：它一变，整个 app crate 就失效重编
/// （改一行 Rust 要全量 codegen 一遍，作者：「我感觉我每次编译时间也挺长的」）。
/// 时间既然改读文件，这个常量就**删掉**了 —— 它不提供任何信息，只拖慢编译。
pub fn build_fingerprint() -> String {
    format!(
        "{BUILD_TIER}/{BUILD_KIND} · {GIT_COMMIT} · 编译于 {}",
        exe_modified_local()
    )
}

/// 启动诊断身份的一行文本（日志用，字段固定、顺序固定）。
///
/// 五格分别回答：是什么、哪一版、哪次提交、debug/release、实际连哪个源。
/// 数据源取 `current_identity` 的归一 key；认不出就明确写 `unknown`，不猜。
pub fn startup_identity_line(source: Option<&runtime::source_identity::SourceIdentity>) -> String {
    let profile = if cfg!(debug_assertions) {
        "development"
    } else {
        "release"
    };
    format!(
        "Application: SupportEase | Version: {} | Git Commit: {} | Build Profile: {} | Data Source: {}",
        runtime::structure::APP_VERSION,
        GIT_COMMIT,
        profile,
        source.map(|s| s.key()).unwrap_or_else(|| "unknown".to_owned())
    )
}

/// 当前可执行文件的 mtime，按**中国时间**（`+08:00` 明写）印成人读的形状。
///
/// 读不到就写 `unknown` —— **不许**退回去拿别的时刻充当。一个"看起来像真的"
/// 的时间正是这套指纹反复说谎的来源，比 `unknown` 害处大得多。
///
/// # 为什么不再是系统 `date`（2026-11-05，Windows CI 逼出来的）
///
/// 原先 shell 出去跑 `date -r <epoch>`，理由是"别在仓里抄第二份历法表"。
/// 但 `-r` 是 BSD/GNU 的形状：Windows 上 `date` 是 cmd 内建命令，直接给不出
/// 东西，指纹那格退化成 `unknown` —— 生产包同样受影响，只是 CI 的必经判据
/// `fingerprint_time_comes_from_the_exe_and_is_local` 先把它抓出来了。
///
/// 现在用已在依赖里的 `time` 做 epoch → 固定 `+08:00` 的换算：**只有一套钟**
/// （`UNIX_EPOCH` + 恒定 8 小时），没有历法表、不依赖宿主有没有 `date`，
/// 三个平台同一串字节。
pub(crate) fn exe_modified_local() -> String {
    let Ok(exe) = std::env::current_exe() else {
        return "unknown".to_owned();
    };
    let Ok(meta) = std::fs::metadata(&exe) else {
        return "unknown".to_owned();
    };
    let Ok(modified) = meta.modified() else {
        return "unknown".to_owned();
    };
    let Ok(epoch) = modified.duration_since(std::time::UNIX_EPOCH) else {
        return "unknown".to_owned();
    };
    let Ok(secs) = i64::try_from(epoch.as_secs()) else {
        return "unknown".to_owned();
    };
    east_8_wall(secs).unwrap_or_else(|| "unknown".to_owned())
}

/// epoch 秒 → `YYYY-MM-DD HH:MM:SS +08:00`。纯函数，判据不靠机器上的时区。
fn east_8_wall(secs: i64) -> Option<String> {
    let utc = time::OffsetDateTime::from_unix_timestamp(secs).ok()?;
    let local = utc.to_offset(time::UtcOffset::from_hms(8, 0, 0).ok()?);
    let fmt = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");
    local.format(fmt).ok().map(|s| format!("{s} +08:00"))
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    /// **指纹那一格必须是可读的中国时间**（2026-11-03 作者：
    /// 「如果这个时间是错的话……他总是说我没编译，那我实际上早就编译了」）。
    ///
    /// 这条钉四件事：
    /// 1. 走的是**运行时读 exe mtime**（不是 `build.rs` 那一刻）——
    ///    `build.rs` 跑在链接之前，且 Cargo 判定"无需重建"时根本不跑它；
    /// 2. 格式带 `+08:00`，不是裸 UTC 的 `Z`（不必读者自己换算）；
    /// 3. 不是 `unknown`；
    /// 4. 指纹里带档位（两档共用可执行文件名）。
    #[test]
    fn startup_identity_has_the_five_diagnostic_fields() {
        let identity = runtime::source_identity::SourceIdentity {
            platform: "gitee".to_owned(),
            repo: "mucorebenc/mkpsupportease".to_owned(),
            git_ref: "feat/preset-versioning-rework".to_owned(),
        };
        let line = startup_identity_line(Some(&identity));
        for field in [
            "Application: SupportEase",
            "Version: ",
            "Git Commit: ",
            "Build Profile: ",
            "Data Source: gitee#mucorebenc/mkpsupportease@feat/preset-versioning-rework",
        ] {
            assert!(line.contains(field), "启动身份缺 {field}：{line}");
        }
        assert!(
            startup_identity_line(None).contains("Data Source: unknown"),
            "认不出数据源要如实说 unknown"
        );
    }

    #[test]
    fn fingerprint_time_comes_from_the_exe_and_is_local() {
        let shown = exe_modified_local();
        assert_ne!(shown, "unknown", "读不到 exe mtime：检查 fingerprint 换算");
        assert!(
            shown.contains("+08:00"),
            "编译时刻必须是带偏移的中国时间，实际是 `{shown}`"
        );
        assert!(
            !shown.ends_with('Z'),
            "不许退回 UTC（作者每次都要自己 +8 小时）：`{shown}`"
        );
        /* 形状必须是 `YYYY-MM-DD HH:MM:SS +08:00` —— 26 个字符
        （19 个日期时间 + 空格 + 6 个偏移）。数字写错没有代价：这条只在
        "格式被改宽/改窄"时才红，而那正是要拦的。 */
        assert_eq!(
            shown.len(),
            26,
            "时间是 `YYYY-MM-DD HH:MM:SS +08:00`，实际 `{shown}`"
        );
        assert!(
            build_fingerprint().contains(BUILD_TIER),
            "指纹里必须带档位 —— 两档共用可执行文件名"
        );
        assert!(
            build_fingerprint().contains(&shown),
            "指纹里那格必须就是 exe 的 mtime"
        );
    }

    /// **三个平台同一串字节**：换算不认宿主时区、也不认宿主有没有 `date`。
    /// `1793850332` = 2026-11-05 03:45:32 UTC ⇒ 中国时间 11:45:32。
    #[test]
    fn the_wall_clock_is_a_fixed_offset_not_a_host_timezone() {
        assert_eq!(
            east_8_wall(1_793_850_332).as_deref(),
            Some("2026-11-05 11:45:32 +08:00")
        );
        assert_eq!(
            east_8_wall(0).as_deref(),
            Some("1970-01-01 08:00:00 +08:00")
        );
    }
}

pub fn run(_boot: boot::Runtime) {
    let view = hook_ui::HookView::new();
    let for_setup = view.clone();

    with_commands(tauri::Builder::default())
        /* 系统文件选择器（第十二层：通用导入入口的"选择文件"那一半）。
        权限只开 `dialog:allow-open`（默认 capability），别的一律不给 */
        .plugin(tauri_plugin_dialog::init())
        /* 在文件管理器里显示（第十三层）。**只在 Rust 侧调**（我们自己的命令体里），
        所以不需要给它开任何 capability —— 前端够不着它的命令面 */
        .plugin(tauri_plugin_opener::init())
        /* 那一趟的显示状态（进度 / 问句 / 结论 + 回写线）—— 见 [`hook_ui`] */
        .manage(hook_ui::HookSlot(view))
        .setup(move |app| {
            let handle = app.handle().clone();

            /* dev 诊断（v3 对照，全部默认关闭、只读环境变量）：
            - MKPSE_DRAG_EMBED_TEST=<gcode 路径>：在进程里另开拖拽测试窗；
              MKPSE_DRAG_EMBED_MAIN=1 建主线程，MKPSE_DRAG_EMBED_CHILD=1 建成 Tauri
              主窗口的 WS_CHILD 子窗口（E-child，WM_LBUTTONDOWN 同步走 run_drag）；
            - MKPSE_DRAG_WEBVIEW_ALLOW_EXTERNAL_DROP=0：把主 webview 的
              AllowExternalDrop 临时设为 false（E-webview-odt，只改这一个属性）。 */
            #[cfg(all(target_os = "windows", debug_assertions, not(feature = "workbench")))]
            {
                if let Ok(test_path) = std::env::var("MKPSE_DRAG_EMBED_TEST") {
                    let root = handle
                        .get_webview_window("main")
                        .and_then(|w| w.hwnd().ok())
                        .map(|h| h.0 as isize);
                    native_drag::spawn_embedded_test_window(
                        std::path::PathBuf::from(test_path),
                        root,
                    );
                }
                if let Some(win) = handle.get_webview_window("main") {
                    native_drag::apply_allow_external_drop_experiment(&win);
                }
            }

            /* 数据根：建不出来也继续，日志目录随之退到 stderr。
            把路径打出来是刻意的 —— 出问题时第一句要问的就是"它在找哪个目录" */
            match fsx::paths::internal_root(&handle) {
                Ok(root) => {
                    obs::tracing::init_tracing(&root.join("logs"));
                    tracing::info!(root = %root.display(), "内部数据根就位");
                    /* ★ **工作台的工作区不跟数据根走**（2026-11-02 作者裁定）。
                    开发模式的数据根是仓库（`workbench/`），草稿留在那里就会长期存在
                    一份 `.draft/presets` —— AI 和自己都分不清哪份是正式预设。
                    工作区固定落应用数据目录，仓库里只剩正式预设。 */
                    fsx::paths::set_workspace_root(root.join("workbench").join("workspace"));
                    tracing::info!(
                        "工作台工作区：{}",
                        root.join("workbench/workspace").display()
                    );
                    /* 第一句就说清「这是哪一次编译出来的」——
                    见 `build_fingerprint` 上方那段。以后别再用「你是不是没重编」猜。 */
                    tracing::info!("构建指纹：{}", build_fingerprint());
                    let source = runtime::source::current_identity(&root).ok().flatten();
                    tracing::info!("{}", startup_identity_line(source.as_ref()));
                    /* 界面语言先落地：后端这一侧的话术（`messages::text`）从这一句起
                    才跟界面同一种语言。读不出来就按"跟随系统"（`apply_lang(None)`），
                    不挡启动 —— 一句英文/中文不该让程序起不来 */
                    runtime::app_state::apply_lang(
                        runtime::app_state::locale(&root).ok().flatten(),
                    );
                    /* 原生菜单只有 macOS 需要（关于 / 隐藏 / 隐藏其他 / 退出才是那套习惯）；
                    Windows / Linux 上它会变成窗口左上角一排「SupportEase」菜单栏，界面里
                    没有它的位置 —— 这两个平台不装菜单。 */
                    #[cfg(target_os = "macos")]
                    {
                        if let Err(e) = app_menu::install(&handle) {
                            tracing::warn!("应用菜单没装上：{e}");
                        }
                        handle.on_menu_event(app_menu::on_menu_event);
                    }
                    match fsx::paths::user_root(&handle) {
                        Ok(user) => tracing::info!(root = %user.display(), "用户数据根就位"),
                        Err(e) => tracing::warn!("用户数据根建不出来：{e}"),
                    }
                }
                Err(e) => {
                    eprintln!("[setup] 内部数据根建不出来，日志只写 stderr：{e}");
                    obs::tracing::init_tracing(std::path::Path::new("/tmp/supportease-logs"));
                    tracing::warn!("内部数据根不可用：{e}");
                    tracing::info!("构建指纹：{}", build_fingerprint());
                    tracing::info!("{}", startup_identity_line(None));
                }
            }

            /* 运行时 catalog：随包那份**只铺底**（层② → 层③ 的铺盘）。
            交付面不预建任何目录 —— 落点由 `catalog.path` 定，下载那一刻按需建。
            ★ 必须走 `ensure_released`（盘上没有才写）—— catalog 是 OTA 数据，用升级语义
            铺盘会让每次启动覆盖掉 OTA 拿到的新目录，下载随即 SHA 不匹配（2026-10-04 修）。
            失败只告警不挡启动：界面会显示「读不到说明书」，那是能据以行动的状态。 */
            match fsx::paths::internal_root(&handle)
                .and_then(|root| runtime::release::ensure_released(&root))
            {
                Ok(r) => tracing::info!(report = %r.summary(), "运行时 catalog 已就位"),
                Err(e) => tracing::warn!("运行时 catalog 没就位：{e}"),
            }

            /* 存储迁移（2026-10-29）：旧 delivery 副本 + baseline 摘库 → content + 索引。
            失败保留原状，不挡启动 —— 下次再试。 */
            if let Ok(root) = fsx::paths::internal_root(&handle) {
                match runtime::migrate::run(&root) {
                    Ok(true) => tracing::info!("存储结构已迁到 content + delivery-index"),
                    Ok(false) => {}
                    Err(e) => tracing::warn!("存储迁移没跑完（保留原状）：{e}"),
                }
                /* 目录身份与索引收口：每次启动都对一次当前 catalog */
                if let Ok(catalog) = runtime::load_released_catalog(&root) {
                    if let Err(e) = runtime::delivery_index::sync(&root, &catalog) {
                        tracing::warn!("目录索引没对上当前 catalog：{e}");
                    }
                }
                /*
                 * 旧来源记录 → 下载流水（一次性）：老文件只有文件尾、没有客户端身份。
                 * 拿得到的写 `Derived`，拿不到留空；失败保留原状，不挡启动。
                 */
                if let Ok(user) = fsx::paths::user_root(&handle) {
                    match runtime::migrate_records::run(&root, &user) {
                        Ok(true) => tracing::info!("旧来源记录已回填到下载流水"),
                        Ok(false) => {}
                        Err(e) => tracing::warn!("旧来源记录回填没跑完（保留原状）：{e}"),
                    }
                }
                /* 下载事务崩溃恢复（M7-A）：扫描 run/download-tx 下未完成事务，
                按磁盘真实状态幂等恢复。失败保留日志下次重试，不阻断启动。 */
                match fsx::paths::user_root(app.handle()) {
                    Ok(user) => match runtime::download_tx::recover_all(&root, &user) {
                        Ok(n) if n > 0 => tracing::info!("启动时恢复了 {n} 笔下载事务"),
                        Ok(_) => {}
                        Err(e) => tracing::warn!("下载事务恢复扫描失败：{e}"),
                    },
                    Err(e) => tracing::warn!("事务恢复拿不到用户根：{e}"),
                }
                /* 更新状态收敛（2026-11-22）：装上新版之后把旧结论作废，顺手迁旧账。
                失败只告警 —— 更新状态坏掉不该挡启动。 */
                match runtime::update_check::startup(&root) {
                    Ok(snap) => tracing::info!(
                        version = %snap.current,
                        candidates = snap.candidates.len(),
                        "更新状态已收敛"
                    ),
                    Err(e) => tracing::warn!("更新状态没收敛（按空快照继续）：{e}"),
                }
            }

            /* 窗口外观：原生圆角 + 让 AppKit 按统一工具栏那一档摆红绿灯。
            两件事都只在 macOS 上有意义，失败都只打日志 —— 外观问题不该挡启动。
            ★ 只给客户端窗口做：工作台构建里**没有** main 窗口（见下一段），
            工作台那个用的是原生标题栏，不需要这套装饰 */
            #[cfg(not(feature = "workbench"))]
            if let Some(win) = app.get_webview_window("main") {
                chrome::install_unified_toolbar(&win);
                /* 圆角、以及**圆角外面那一圈的填色**。填色的深浅要按"用户选的那一档"算
                （`resolved_dark`：档位是"跟随系统"时才问原生外观）—— 直接读 webview 的
                `effectiveAppearance` 只会得到系统深浅，作者那台是"档位深色 + 系统浅色"，
                那样读会画错。 */
                let dark = ipc::prefs::resolved_dark(ipc::prefs::theme_pref(app.handle()), &win);
                chrome::apply_native_corners(&win, dark);
                /* 红绿灯：装了统一工具栏之后 AppKit 摆的是 (26,26) 那组默认坐标，
                我们用 Auto Layout 约束钉到作者要的位置（2026-10-17 起 —— 补摆 frame
                的老路在拖窗过程中一帧错一下，约束是布局的一部分，没有这个问题）。 */
                chrome::reposition_traffic_lights(&win);
                /* 上次是窄窗就还摆成窄窗、置顶档也照盘上那一格落（2026-10-17）。
                ★ 摆在装饰装好之后：搬窗会触发 `Resized`，那一下要重钉红绿灯 */
                ipc::window_layout::restore_at_startup(app.handle());
                /* 两个重钉时机：① 档位是"跟随系统"时系统深浅变了；
                ② 尺寸变了（拉窗 / 进出全屏）—— 进出全屏 AppKit 可能整棵标题栏视图树
                重建，按钮换新对象时要在它们身上重新钉约束（平时这些调用都是空转） */
                let watcher = win.clone();
                let focus_gate = std::sync::Mutex::new(crate::ipc::WindowFocusGate::default());
                win.on_window_event(move |event| match event {
                    /* 真失焦后又切回 ⇒ 发原生焦点事件；拖动窗口只抖内容区 focus，不发，
                     * 前端据此重读盘就不会「拖一下又检查一遍」。 */
                    tauri::WindowEvent::Focused(focused) => {
                        if focus_gate
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .on_focus(*focused)
                        {
                            let _ = watcher.emit(crate::ipc::WINDOW_FOCUS_EVENT, ());
                        }
                    }
                    tauri::WindowEvent::ThemeChanged(_) => {
                        let pref = ipc::prefs::theme_pref(watcher.app_handle());
                        chrome::repaint_corner_fill(
                            &watcher,
                            ipc::prefs::resolved_dark(pref, &watcher),
                        );
                        chrome::reposition_traffic_lights(&watcher);
                    }
                    tauri::WindowEvent::Resized(_) => {
                        chrome::reposition_traffic_lights(&watcher);
                        /* 「上一次手动摆放」的记账点（2026-10-17）。事件这侧只补一个代数，
                        判定与落盘在 400ms 之后由后台线程做（见 `ipc::window_layout`） */
                        ipc::window_layout::touch_geometry(watcher.app_handle());
                    }
                    tauri::WindowEvent::Moved(_) => {
                        ipc::window_layout::touch_geometry(watcher.app_handle());
                    }
                    _ => {}
                });
            } else {
                eprintln!("[setup] 找不到 main 窗口，跳过窗口外观");
            }

            /* 工作台窗口。**刻意在运行时建，而不是写进配置**：工作台那份配置把
            `app.windows` 声明成**空数组** —— 于是这个构建里根本不开客户端窗口，
            `npm run tauri:workbench:dev` 起来就只有工作台这一页（客户端本体走
            `npm run tauri dev`，两件事从此是两条独立的路）。
            若改成在配置里声明窗口，windows 数组是整体覆盖的，就得把客户端那份也抄一遍，
            两份声明迟早漂移；写在这里，窗口的存在与 feature 严格同生共死。
            开不出来只警告不中止：工作台开不出来是开发者的事，不该让进程也起不来 */
            #[cfg(feature = "workbench")]
            if let Err(e) = workbench::open_window(&handle) {
                tracing::warn!("工作台窗口开不出来：{e}");
            }

            /* 这条进程当不当"那扇窗"：**bind 成功就是唯一那扇**（已经有人在做显示就不抢，
            见 `hook_ipc::bind_for_display`）。起监听器只是把通道摆好 —— 没有钩子来时
            它什么都不做，界面照旧。失败了只告警：等于"这台机器上没人能显示进度"，
            钩子那边照样把活干完（产物优先于界面）。 */
            match fsx::paths::internal_root(&handle) {
                Ok(root) => match hook_ipc::bind_for_display(&root) {
                    Some(listener) => {
                        let view = for_setup.clone();
                        let to_ui = handle.clone();
                        let view_gone = for_setup.clone();
                        let to_ui_gone = handle.clone();
                        let writer = listener.serve_with_disconnect(
                            move |msg| {
                                /* 开发台的演出指令（工作台发的）与真钩子的消息**分流**：
                                它要在后台线程里按节奏演，不能堵住收消息这一段 */
                                match msg {
                                    hook_ipc::FromHook::DevScene { scene } => {
                                        view.run_preview(&to_ui, &scene);
                                    }
                                    /* 开发台 · 故障注入（2026-10-19）：让后端失一次真 ——
                                    客户端自己按 id 造那条错，emit 给前端的拦截表 */
                                    hook_ipc::FromHook::DevFault { fault } => {
                                        view.run_fault(&to_ui, fault.as_deref());
                                    }
                                    other => view.apply(&to_ui, other),
                                }
                            },
                            move || view_gone.on_hook_disconnected(&to_ui_gone),
                        );
                        for_setup.attach_writer(writer);
                        /* 问句落盘那条路的根（窗口被钩子拉起来时，前端晚一步靠它捞问句） */
                        for_setup.set_root(&root);
                        tracing::info!(root = %root.display(), "后处理通道已就位");

                        /* ★ **盯盘**（2026-11-18）：窗口被钩子拉起来时，前端订阅比钩子发消息晚
                        一秒多，那一问会掉进缝里；钩子那边同时把它写到了
                        `run/pending-question.json`。这里每 [`hook_ui::POLL_EVERY`] 看一次 ——
                        只在"界面还没有这一趟"时才看，正常跑着的那一趟零成本。 */
                        let watcher_view = for_setup.clone();
                        let watcher_app = handle.clone();
                        std::thread::spawn(move || loop {
                            std::thread::sleep(hook_ui::POLL_EVERY);
                            watcher_view.poll_pending(&watcher_app);
                        });
                    }
                    None => tracing::info!("已经有一扇窗在做显示，这一条只当界面"),
                },
                Err(e) => tracing::warn!("后处理通道没摆起来（这一侧不显示进度）：{e}"),
            }

            /*
             * 执行记录的自动清理（2026-10-13「设置里加一个自动清理开关」那一刀）：
             * 这一趟只**起个头** —— 走后台线程，不与首屏抢那一下盘（走一遍目录 + 数
             * 几个文件大小是毫秒级的事，但"启动该快的绝对不慢"这条不给例外）。
             * 开关读不出来 / 清理失败都只写日志，用户侧完全静默（见 `crate::retention`）。
             *
             * ★ 摆在整个 setup 的**末尾**（而不是"用户根就位"那一处）：上面这些步骤
             * 可能动数据根，清理要按**最终的**那一棵树去算 —— 摆早了就会清错树。
             *
             * 每次后处理跑完那一趟不在这一侧：切片器拉起的钩子进程自己清
             * （`hook::run_with_channel` 里那个调用点）—— 界面可能开在别的页面、甚至没开。
             */
            let clean_handle = handle.clone();
            std::thread::spawn(move || crate::retention::prune_if_enabled_app(&clean_handle));

            /* 日志轮转（2026-11-12）：14 天 + 总 20 MiB 双限，见 `obs::rotation`。
             * 与执行记录同一处、同一个后台节奏 —— 都是"启动别等它"的活。 */
            let log_handle = handle.clone();
            std::thread::spawn(move || crate::obs::rotation::prune_app(&log_handle));

            Ok(())
        })
        /*
         * 用显式回调跑 run 循环（而不是 `.run(ctx)` 的简写）：**macOS 的 Cmd+Q / Dock 退出
         * 走 `ExitRequested`，它不经过窗口的 `CloseRequested`** —— 不在这儿接一把，
         * 那条路就把没保存的草稿静默丢了（与关窗那条同一道闸，见 `workbench::guard_close`）。
         *
         * 客户端那一档（没有 `workbench` feature）回调是空的：行为与以前逐字一样。
         */
        .build(tauri::generate_context!())
        .expect("Tauri 启动失败")
        .run(|_app, _event| {
            #[cfg(feature = "workbench")]
            workbench::on_run_event(_app, &_event);
        });
}

/* ---------- 命令清单 ----------

Tauri 只允许调一次 `invoke_handler`，所以"客户端命令 + 可选的工作台命令"没法拼接，
只能按 feature 给出两份完整清单。

**两份里客户端那几个必须一字不差地同时出现。** 新增客户端命令时改两处 —— 这是
Tauri 的 API 形状决定的，不是这里想省事；把它放在相邻的两个函数里，是为了漏改时
一眼能看出来。 */

#[cfg(not(feature = "workbench"))]
fn with_commands(b: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    b.invoke_handler(tauri::generate_handler![
        ipc::get_calib_models,
        ipc::vision::analyze_xy_photo,
        ipc::vision::analyze_xy_photo_tuned,
        ipc::vision::measure_xy,
        ipc::open_model,
        // 打开这份模型所在的文件夹（在访达 / 资源管理器里选中它）/ 清掉本机这一份
        ipc::reveal_model_file,
        ipc::clear_model_cache,
        // 「跟随系统默认」到底是哪个应用：去问系统（macOS LaunchServices / Windows 注册表）
        ipc::get_system_slicer_app,
        // 「去系统里改默认应用」：我们不替用户改，只把他送到系统那一处
        ipc::open_default_app_settings,
        // 「自动化」授权被拒后的反悔入口：把用户送到系统设置那一页（macOS）
        ipc::open_automation_settings,
        // 「复制后处理脚本」那一整条命令：两段真值（本程序自己 + 预设真实落点）现拼
        ipc::get_post_process_command,
        // 写系统剪贴板：前端所有「复制」的落地（webview 那套要看用户手势，状态事件里必被拒）
        ipc::copy_text,
        // 钩子那一趟的三条（切片器导出时）：看进度 / 停 / 答机型不匹配那一问
        ipc::postprocess::get_post_process_run,
        ipc::postprocess::cancel_post_process,
        ipc::postprocess::reset_post_process_state,
        ipc::postprocess::answer_post_process,
        ipc::postprocess::replay_post_process_question,
        ipc::postprocess::replay_post_process_run,
        // 预设页（A41）的真后端。读客户端自己的数据根（`appDataDir/presets`）
        ipc::presets::get_machines,
        ipc::presets::get_version_files,
        ipc::presets::resolve_asset_versions,
        ipc::presets::get_preset_files,
        ipc::presets::get_menu,
        ipc::presets::get_param_meta,
        ipc::presets::get_machine_params,
        ipc::presets::get_local_files,
        // 用户线（用户自己的预设，住 <appDataDir>/user/presets-local）
        ipc::local::get_local_preset_files,
        ipc::local::get_preset_file_history,
        ipc::local::set_preset_update_binding,
        ipc::local::rebind_preset_upstream,
        ipc::local::set_logical_preset_name,
        ipc::local::read_local_preset_text,
        // 备注覆盖账 + 改归属（客户端副标题 / 复制出来的那份标机型版本）
        ipc::local::get_preset_remarks,
        ipc::local::set_preset_remark,
        ipc::local::set_local_preset_machine_version,
        ipc::local::rebind_dev_snapshot,
        // 临时编辑那条链：把云端正文复制进临时文件 → 改 → 另存成用户文件
        ipc::local::begin_preset_edit,
        ipc::local::patch_preset_draft,
        ipc::local::patch_preset_draft_batch,
        ipc::local::check_preset_text,
        ipc::local::put_preset_draft,
        ipc::local::discard_preset_draft,
        ipc::local::commit_preset_draft,
        // 冷启动接回草稿层：后端只存正文，"改了哪几项"要从正文与来源比出来
        ipc::local::read_preset_draft_changes,
        // 「编辑文件」那条链（2026-10-10：与上面参数草稿分开存，两侧互相作废）
        ipc::local::begin_text_edit,
        ipc::local::put_text_draft,
        ipc::local::commit_text_draft,
        ipc::local::discard_text_draft,
        ipc::local::get_preset_draft_summary,
        // 「恢复默认值」（编辑文件那颗）读的原文镜像
        ipc::local::read_local_origin_text,
        // 「恢复默认值」要回到的那一版（参数页与编辑文件读同一份字节）
        ipc::local::read_preset_baseline_values,
        // 身份账本（预设页判「我这边有没有一份跟云端对得上」的唯一依据）
        ipc::local::get_local_preset_index,
        // 第十层：用户文件管理（改名 / 删除 —— 只动名字或删掉，字节一个不动）
        ipc::local::rename_local_preset,
        ipc::local::delete_local_preset,
        // 回收站（2026-10-29）：删掉的预设可以找回
        ipc::recovery::list_recovery,
        ipc::recovery::restore_local_preset,
        ipc::recovery::purge_recovery,
        ipc::recovery::empty_recovery,
        ipc::recovery::read_recovery_text,
        ipc::recovery::read_recovery_params,
        ipc::recovery::list_deleted_presets,
        ipc::recovery::clear_deleted_presets,
        ipc::recovery::remove_deleted_preset,
        // 第十三层：文件外部管理（在 Finder / 资源管理器里选中这一份）
        ipc::local::reveal_in_folder,
        // 第十一层：另存为一份新的（本地文件 → 本地文件，字节复制）
        ipc::local::copy_local_preset,
        // 找「我那一份」+ 把校准值写进它（2026-10-08 资源库改判）
        ipc::local::get_local_copy_for,
        ipc::local::save_preset_calibration,
        // 备份与恢复（2026-10-17）：设置页 —— 打一份 zip / 从一份 zip 全量恢复
        ipc::backup::create_backup,
        ipc::backup::restore_backup,
        ipc::backup::restore_backup_blocks,
        ipc::backup::inspect_backup,
        // 备份 / 恢复的「取消」（协作式：备份不留半截 zip，恢复回滚原样）
        ipc::backup::cancel_backup,
        ipc::about::show_about,
        ipc::about::get_about_info,
        // 备份框的默认落点（桌面）与成功之后那颗「打开位置」（2026-11-09）
        ipc::backup::default_backup_dir,
        ipc::backup::reveal_backup,
        // 修改历史（2026-10-17）：一份文件一本账，盘上留着
        ipc::history::get_preset_history,
        ipc::history::put_preset_history,
        ipc::history::clear_preset_history,
        // 本机参数使用统计（只读本机历史，不上传）与个人排序覆盖
        ipc::param_usage::get_param_usage_stats,
        ipc::param_layout::get_personal_param_layout,
        ipc::param_layout::save_personal_param_layout,
        ipc::param_layout::reset_personal_param_layout,
        ipc::param_layout::export_personal_layout,
        ipc::param_layout::import_personal_layout,
        ipc::param_layout::reveal_personal_layout_export,
        // 「哪份预设用得最多」的本机学习账（2026-10-17）：只读；写入在"应用预设"那一步
        ipc::usage::get_preset_usage,
        // 对比台 + 云端版本账（2026-10-08）：只在**用户自己的预设**之间对比
        ipc::preset_baseline::get_cloud_versions,
        ipc::preset_params::read_preset_params,
        ipc::preset_params::save_preset_params,
        // 逐参数「云端更新」（2026-10-09）：读三方账 / 落采用·保持的决定
        ipc::param_sync::get_preset_param_sync,
        ipc::param_sync::apply_preset_param_decisions,
        // 第十二层：通用导入入口（看落点 / 提交；Preset 只是第一个消费者）
        ipc::import::stage_import,
        ipc::import::commit_import,
        ipc::presets::get_slicer_copied,
        /* 打开两个落点所在的文件夹（2026-10-13）：我们那份（下载区 `assets/bbs/…`）
        + 切片器目录里那份（`user/<账号>/process/…`）—— 这两处不是一个地方，
        界面上要能分别打开 */
        ipc::presets::reveal_delivered_file,
        ipc::presets::reveal_slicer_file,
        // 「这份放进了哪些账号目录」—— 右键菜单那个框按它逐行画
        ipc::presets::get_slicer_placements,
        // 切片器的「生效」= 放进切片器自己的用户配置目录（每个账号目录一份）
        ipc::presets::copy_to_slicer,
        // 删除交付行时「连同切片器目录里那份一起删」（删除确认框里那个勾）
        ipc::presets::remove_slicer_copies,
        // 新数据世界（第一圈）：运行时 catalog，读 `<appDataDir>/catalog.json`
        ipc::catalog::get_runtime_catalog,
        ipc::assets::get_asset_state,
        ipc::assets::load_guide_asset,
        ipc::catalog::get_downloaded_files,
        ipc::catalog::download_runtime_file,
        ipc::catalog::download_runtime_files,
        ipc::catalog::read_downloaded_text,
        // 「复制链接」：与下载管道同一个寻址出口算出来的云端 URL
        ipc::catalog::get_file_url,
        // 报告页：后处理执行报告与历史（读 gcode_history 的真账 + 一处导出写）
        ipc::report::get_report_list,
        ipc::report::get_report_detail,
        // 设置页「清理数据」：执行记录占用统计与清记录（默认清理，不退出程序）
        ipc::report::get_report_history_usage,
        ipc::report::clear_report_history,
        ipc::report::get_report_export_plan,
        ipc::report::export_report_archive,
        // 导出之后那颗「打开位置」：打开系统文件管理器，落在**后端自己算出来的**那个目录
        ipc::report::reveal_report_export,
        // 导出**之前**那颗「打开位置」：落点那层目录还没建出来，开的是保存目录本身
        ipc::report::reveal_report_export_dir,
        // 导出框信息页那颗「定位」：不导出也能在文件管理器里选中归档里的那一份
        ipc::report::reveal_report_source,
        // 「文件与校验」三行那颗「打开位置」：输入 / 输出 / 预设，路径由后端从记录里读
        ipc::report::reveal_report_path,
        // 报告页底部文件清单：把原始 / 处理后那份 gcode 交给系统发起拖拽（只收 id + kind）
        ipc::report::start_report_file_drag,
        ipc::catalog::get_active_preset,
        ipc::catalog::check_active_preset_support,
        ipc::catalog::apply_active_preset,
        // 资源库那一条路（2026-10-08 改判）：交付预设「使用」= 按需取回 + 写成当前使用
        ipc::catalog::fetch_cloud_preset,
        ipc::catalog::clear_active_preset,
        ipc::catalog::get_stale_files,
        // 这一份我们认得出是哪一版吗（第 6 层：SHA 报警）
        ipc::catalog::get_delivery_trust,
        ipc::catalog::get_archived_files,
        ipc::catalog::read_archived_text,
        // 删除（作者裁决 2026-10-06：一切皆可删 —— 删了可重下/代价讲清）
        ipc::catalog::delete_delivery_file,
        ipc::catalog::delete_archived_file,
        // 用回旧版本：只换本机这一版（目录与事件账不动）
        ipc::catalog::restore_archived_file,
        ipc::catalog::check_remote_update,
        ipc::catalog::apply_remote_update,
        // 软件更新（release.json）—— 与预设数据两条链：设置页「软件更新」块的两个口子
        ipc::catalog::get_app_version,
        ipc::catalog::get_client_identity,
        ipc::catalog::get_preset_source,
        ipc::catalog::set_preset_source,
        ipc::catalog::set_preset_branch,
        ipc::catalog::list_preset_branches,
        ipc::catalog::replace_legacy_preset,
        ipc::catalog::clear_preset_source,
        // 界面偏好（2026-10-12 深色模式那一刀）：主题（浅 / 深 / 跟随系统）——
        // 落 AppState 的 theme 格，读一次写一次，不联网
        ipc::prefs::get_theme,
        ipc::prefs::set_theme,
        ipc::prefs::get_locale,
        ipc::prefs::set_locale,
        // 窗口外观（2026-10-22）：原生背景色 = 界面底（`--bg-2` 由前端报上来）——
        // 治 macOS 拖拽 resize 露白边（WebKit#323132，见 `ipc::prefs::set_window_backdrop`）
        ipc::prefs::set_window_backdrop,
        // 界面偏好第二格（2026-10-13）：执行记录的自动清理开关 ——
        // 落 AppState 的 autoCleanHistory 格；真动手清理的是 `retention`，不联网
        ipc::prefs::get_auto_clean_history,
        ipc::prefs::set_auto_clean_history,
        // 自动检查软件更新（设置页「软件更新」那一格；读口在 runtime::update_check）
        ipc::prefs::get_auto_check_update,
        ipc::prefs::set_auto_check_update,
        // 联网功能：关掉之后这个程序一个字节都不出网，闸在 runtime::online
        ipc::prefs::get_online,
        ipc::prefs::set_online,
        // 更新渠道（2026-11-20）：自动检查按这一路挑清单，所以要落盘
        ipc::prefs::get_update_channel,
        ipc::prefs::set_update_channel,
        // 预设页偏好（2026-10-20）：「复制出来的也跟着云端更新」——
        // 落 AppState 的 presets 格；判据在身份账本与逐参数更新账那两个出口，不联网
        ipc::prefs::get_copies_follow_cloud,
        ipc::prefs::set_copies_follow_cloud,
        // 「使用之后自动复制后处理脚本」（2026-11-01）：同一格的第两项。
        // 读者是前端那一条"换完使用中之后顺手抄一遍"，后端不读它
        ipc::prefs::get_auto_copy_script,
        ipc::prefs::set_auto_copy_script,
        // 「下载之后自动设为使用中」（2026-11-18）：同一格的第三项 ——
        // 读者是预设页「云端 → MKP 配置」那颗「下载」，后端不读它
        ipc::prefs::get_auto_use_after_download,
        ipc::prefs::set_auto_use_after_download,
        ipc::prefs::get_client_prefs_view,
        ipc::prefs::reset_client_prefs,
        ipc::prefs::get_debug_anchors,
        ipc::prefs::get_postproc_prefs,
        // 前端自己那两格偏好（切片器 / 重新切片提示）的出厂档 —— 它们住 localStorage，
        // 壳读不到，所以出厂值从 `presets/client-defaults.toml` 的 `[Client]` 段递过去
        ipc::prefs::get_client_defaults,
        ipc::app::open_preset_folder,
        // 清理确认框要显示的数据根与整棵树占用（只读）
        ipc::app::get_data_usage,
        // 清理整个软件的数据（框里的二级入口）/ 卸载（可点名连数据一起清）—— 两条都清完就退
        ipc::app::clear_app_data,
        ipc::app::uninstall,
        ipc::prefs::set_postproc_prefs,
        // 主窗怎么摆（2026-10-17）：置顶三档 + 窄窗。落 AppState 的
        // pin / compact / lastWindowBox 三格；窗口几何的副作用只在 `ipc::window_layout`
        ipc::window_layout::get_window_prefs,
        ipc::window_layout::set_pin,
        ipc::window_layout::apply_pin,
        ipc::window_layout::set_compact,
        // ★ **应用内更新 + 打开外链**（第五刀）—— 2026-10-09 补进客户端清单：
        // 这七条原来只在工作台那份里，正式客户端点「检查更新 / 下载安装」全落到
        // NOT_IMPLEMENTED（X-01）。与下面那份清单一字不差。
        ipc::update::get_update_snapshot,
        ipc::update::check_software_update,
        ipc::update::ignore_update,
        ipc::update::migrate_update_ignored,
        ipc::update::start_update,
        ipc::update::pause_update,
        ipc::update::resume_update,
        ipc::update::cancel_update,
        ipc::update::install_update,
        ipc::update::open_url,
        // 交互记录 + 导出日志（2026-11-12）：点击进 `ui.log`；设置页那一行打 zip
        ipc::diagnostics::log_ui_events,
        ipc::diagnostics::log_export_plan,
        ipc::diagnostics::default_log_dir,
        ipc::diagnostics::export_logs,
        ipc::diagnostics::reveal_log_export,
        ipc::diagnostics::open_log_folder,
    ])
}

#[cfg(feature = "workbench")]
fn with_commands(b: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    use workbench::app;
    b.invoke_handler(tauri::generate_handler![
        ipc::get_calib_models,
        ipc::vision::analyze_xy_photo,
        ipc::vision::analyze_xy_photo_tuned,
        ipc::vision::measure_xy,
        ipc::open_model,
        ipc::reveal_model_file,
        ipc::clear_model_cache,
        // 「跟随系统默认」到底是哪个应用：去问系统（macOS LaunchServices / Windows 注册表）
        ipc::get_system_slicer_app,
        // 「去系统里改默认应用」：我们不替用户改，只把他送到系统那一处
        ipc::open_default_app_settings,
        // 「自动化」授权被拒后的反悔入口：把用户送到系统设置那一页（macOS）
        ipc::open_automation_settings,
        // 「复制后处理脚本」那一整条命令：两段真值（本程序自己 + 预设真实落点）现拼
        ipc::get_post_process_command,
        // 写系统剪贴板：前端所有「复制」的落地（webview 那套要看用户手势，状态事件里必被拒）
        ipc::copy_text,
        // 钩子那一趟的三条（切片器导出时）：看进度 / 停 / 答机型不匹配那一问
        ipc::postprocess::get_post_process_run,
        ipc::postprocess::cancel_post_process,
        ipc::postprocess::reset_post_process_state,
        ipc::postprocess::answer_post_process,
        ipc::postprocess::replay_post_process_question,
        ipc::postprocess::replay_post_process_run,
        // 客户端命令：**两份清单一字不差**（漏一份就是「原生机能用、工作台构建不能用」）
        ipc::presets::get_machines,
        ipc::presets::get_version_files,
        ipc::presets::resolve_asset_versions,
        ipc::presets::get_preset_files,
        ipc::presets::get_menu,
        ipc::presets::get_param_meta,
        ipc::presets::get_machine_params,
        ipc::presets::get_local_files,
        // 用户线（用户自己的预设，住 <appDataDir>/user/presets-local）
        ipc::local::get_local_preset_files,
        ipc::local::get_preset_file_history,
        ipc::local::set_preset_update_binding,
        ipc::local::rebind_preset_upstream,
        ipc::local::set_logical_preset_name,
        ipc::local::read_local_preset_text,
        // 备注覆盖账 + 改归属（与上面那份清单一字不差 —— 2026-10-09 对齐：这三条
        // 原来只在客户端那份里，工作台构建里发它们会落到 NOT_IMPLEMENTED）
        ipc::local::get_preset_remarks,
        ipc::local::set_preset_remark,
        ipc::local::set_local_preset_machine_version,
        ipc::local::rebind_dev_snapshot,
        // 临时编辑那条链：把云端正文复制进临时文件 → 改 → 另存成用户文件
        ipc::local::begin_preset_edit,
        ipc::local::patch_preset_draft,
        ipc::local::patch_preset_draft_batch,
        ipc::local::check_preset_text,
        ipc::local::put_preset_draft,
        ipc::local::discard_preset_draft,
        ipc::local::commit_preset_draft,
        // 冷启动接回草稿层：后端只存正文，"改了哪几项"要从正文与来源比出来
        ipc::local::read_preset_draft_changes,
        // 「编辑文件」那条链（2026-10-10：与上面参数草稿分开存，两侧互相作废）
        ipc::local::begin_text_edit,
        ipc::local::put_text_draft,
        ipc::local::commit_text_draft,
        ipc::local::discard_text_draft,
        ipc::local::get_preset_draft_summary,
        // 「恢复默认值」（编辑文件那颗）读的原文镜像
        ipc::local::read_local_origin_text,
        // 「恢复默认值」要回到的那一版（参数页与编辑文件读同一份字节）
        ipc::local::read_preset_baseline_values,
        // 身份账本（预设页判「我这边有没有一份跟云端对得上」的唯一依据）
        ipc::local::get_local_preset_index,
        // 第十层：用户文件管理（与上面那份清单一字不差）
        ipc::local::rename_local_preset,
        ipc::local::delete_local_preset,
        // 回收站（与上面那份清单一字不差）
        ipc::recovery::list_recovery,
        ipc::recovery::restore_local_preset,
        ipc::recovery::purge_recovery,
        ipc::recovery::empty_recovery,
        ipc::recovery::read_recovery_text,
        ipc::recovery::read_recovery_params,
        ipc::recovery::list_deleted_presets,
        ipc::recovery::clear_deleted_presets,
        ipc::recovery::remove_deleted_preset,
        // 第十三层：文件外部管理（与上面那份清单一字不差）
        ipc::local::reveal_in_folder,
        // 第十一层：另存为一份新的（与上面那份清单一字不差）
        ipc::local::copy_local_preset,
        // 找「本地那份」+ 把校准值写进它（与上面那份清单一字不差）
        ipc::local::get_local_copy_for,
        ipc::local::save_preset_calibration,
        // 备份与恢复（与上面那份清单一字不差）
        ipc::backup::create_backup,
        ipc::backup::restore_backup,
        ipc::backup::restore_backup_blocks,
        ipc::backup::inspect_backup,
        ipc::backup::cancel_backup,
        ipc::about::show_about,
        ipc::about::get_about_info,
        ipc::backup::default_backup_dir,
        ipc::backup::reveal_backup,
        // 修改历史（与上面那份清单一字不差）
        ipc::history::get_preset_history,
        ipc::history::put_preset_history,
        ipc::history::clear_preset_history,
        // 本机参数使用统计与个人排序覆盖（与上面那份清单一字不差）
        ipc::param_usage::get_param_usage_stats,
        ipc::param_layout::get_personal_param_layout,
        ipc::param_layout::save_personal_param_layout,
        ipc::param_layout::reset_personal_param_layout,
        ipc::param_layout::export_personal_layout,
        ipc::param_layout::import_personal_layout,
        ipc::param_layout::reveal_personal_layout_export,
        // 学习账（与上面那份清单一字不差）
        ipc::usage::get_preset_usage,
        // 对比台 + 云端版本账（与上面那份清单一字不差）
        ipc::preset_baseline::get_cloud_versions,
        ipc::preset_params::read_preset_params,
        ipc::preset_params::save_preset_params,
        // 逐参数「云端更新」（与上面那份清单一字不差）
        ipc::param_sync::get_preset_param_sync,
        ipc::param_sync::apply_preset_param_decisions,
        // 第十二层：通用导入入口（与上面那份清单一字不差）
        ipc::import::stage_import,
        ipc::import::commit_import,
        ipc::presets::get_slicer_copied,
        // 打开两个落点所在的文件夹（与上面那份清单一字不差）
        ipc::presets::reveal_delivered_file,
        ipc::presets::reveal_slicer_file,
        ipc::presets::get_slicer_placements,
        // 切片器的「生效」= 放进切片器自己的用户配置目录（与上面那份清单一字不差）
        ipc::presets::copy_to_slicer,
        ipc::presets::remove_slicer_copies,
        // 新数据世界（第一圈）：与上面那份清单保持一字不差
        ipc::catalog::get_runtime_catalog,
        ipc::assets::get_asset_state,
        ipc::assets::load_guide_asset,
        ipc::catalog::get_downloaded_files,
        ipc::catalog::download_runtime_file,
        ipc::catalog::download_runtime_files,
        ipc::catalog::read_downloaded_text,
        // 「复制链接」（与上面那份清单一字不差）
        ipc::catalog::get_file_url,
        // 报告页（与上面那份清单一字不差）
        ipc::report::get_report_list,
        ipc::report::get_report_detail,
        ipc::report::get_report_history_usage,
        ipc::report::clear_report_history,
        ipc::report::get_report_export_plan,
        ipc::report::export_report_archive,
        ipc::report::reveal_report_export,
        ipc::report::reveal_report_export_dir,
        ipc::report::reveal_report_source,
        ipc::report::reveal_report_path,
        ipc::report::start_report_file_drag,
        ipc::catalog::get_active_preset,
        ipc::catalog::check_active_preset_support,
        ipc::catalog::apply_active_preset,
        // 资源库那一条路（2026-10-08 改判）：交付预设「使用」= 按需取回 + 写成当前使用
        ipc::catalog::fetch_cloud_preset,
        ipc::catalog::clear_active_preset,
        ipc::catalog::get_stale_files,
        // 这一份我们认得出是哪一版吗（第 6 层：SHA 报警）
        ipc::catalog::get_delivery_trust,
        ipc::catalog::get_archived_files,
        ipc::catalog::read_archived_text,
        // 删除（作者裁决 2026-10-06：一切皆可删 —— 删了可重下/代价讲清）
        ipc::catalog::delete_delivery_file,
        ipc::catalog::delete_archived_file,
        // 用回旧版本：与上面那份清单一字不差
        ipc::catalog::restore_archived_file,
        ipc::catalog::check_remote_update,
        ipc::catalog::apply_remote_update,
        // 软件更新（release.json）—— 与上面那份清单一字不差
        ipc::catalog::get_app_version,
        ipc::catalog::get_client_identity,
        ipc::catalog::get_preset_source,
        ipc::catalog::set_preset_source,
        ipc::catalog::set_preset_branch,
        ipc::catalog::list_preset_branches,
        ipc::catalog::replace_legacy_preset,
        ipc::catalog::clear_preset_source,
        // 界面偏好（2026-10-12）：主题 —— 与客户端那份清单一字不差
        ipc::prefs::get_theme,
        ipc::prefs::set_theme,
        ipc::prefs::get_locale,
        ipc::prefs::set_locale,
        // 窗口外观（2026-10-22）：与客户端那份清单一字不差
        ipc::prefs::set_window_backdrop,
        // 界面偏好第二格（2026-10-13）：自动清理开关 —— 与上面那份清单一字不差
        ipc::prefs::get_auto_clean_history,
        ipc::prefs::set_auto_clean_history,
        // 自动检查软件更新（设置页「软件更新」那一格；读口在 runtime::update_check）
        ipc::prefs::get_auto_check_update,
        ipc::prefs::set_auto_check_update,
        // 联网功能 —— 与上面那份清单一字不差
        ipc::prefs::get_online,
        ipc::prefs::set_online,
        // 更新渠道（2026-11-20）—— 与上面那份清单一字不差
        ipc::prefs::get_update_channel,
        ipc::prefs::set_update_channel,
        // 预设页偏好（2026-10-20）：与上面那份清单一字不差
        ipc::prefs::get_copies_follow_cloud,
        ipc::prefs::set_copies_follow_cloud,
        // 「使用之后自动复制后处理脚本」（2026-11-01）—— 与上面那份清单一字不差
        ipc::prefs::get_auto_copy_script,
        ipc::prefs::set_auto_copy_script,
        // 「下载之后自动设为使用中」（2026-11-18）—— 与上面那份清单一字不差
        ipc::prefs::get_auto_use_after_download,
        ipc::prefs::set_auto_use_after_download,
        ipc::prefs::get_client_prefs_view,
        ipc::prefs::reset_client_prefs,
        ipc::prefs::get_debug_anchors,
        ipc::prefs::get_postproc_prefs,
        // 前端那两格偏好的出厂档 —— 与上面那份清单一字不差
        ipc::prefs::get_client_defaults,
        ipc::app::open_preset_folder,
        // 清理数据 / 卸载 —— 与上面那份清单一字不差
        ipc::app::get_data_usage,
        ipc::app::clear_app_data,
        ipc::app::uninstall,
        ipc::prefs::set_postproc_prefs,
        // 主窗怎么摆（2026-10-17）：与上面那份清单一字不差
        ipc::window_layout::get_window_prefs,
        ipc::window_layout::set_pin,
        ipc::window_layout::apply_pin,
        ipc::window_layout::set_compact,
        // 工作台（doc §6 的新契约）。**配方内容的写只有 wb_apply_draft 一条** ——
        // 不进制 draft 体系——见 app/mod.rs 那条命令的注释）。
        // 旧那 30 多个命令已全部作废：每个按钮各自写盘的话，撤销、脏计数、
        // 差异列表、状态一致性每一件都要挨个改十几处。
        app::wb_open,
        app::wb_boot,
        app::wb_reload,
        app::wb_presets_changed,
        app::wb_book,
        app::wb_registry,
        // 默认配置（客户端偏好出厂值）：读写 `presets/client-defaults.toml`，
        // 写入走结构编辑那条事务（影子树 + 撤销 + 保存改动）
        app::defaults::wb_defaults_view,
        app::defaults::wb_defaults_apply,
        // 参数定义编辑（2026-10-03 作者：「弃用是谁决定的？我没办法改」）：
        // 名称 / 单位 / 值类型 / 控件 / 范围 / 步进 / 出厂默认 / 属于 / 前置条件 / 弃用，
        // 就地写进 param_registry.toml 的 [[params]] 本体 —— 即时落盘，不走参数草稿
        app::wb_set_param_meta,
        // 组内顺序（2026-11-14）：整组一次重排。与上一条分开 —— 那条改「是什么」，
        // 这条只改「按什么次序摆」，能挪别人的位置而不用重抄别人的定义
        app::wb_set_section_order,
        app::wb_edit_group,
        // 分组本身（名字 / 上下位置，2026-11-01 作者：「这个标题这些能点击吧，
        // 点了就可以改名字……而且没办法去换它那个上下位置」）：
        // 名字写 `[[tabs.sections]].label`，位置 = 数组换位 + `order` 重排，
        // 布局文件那份数组同步换（「所属分组」下拉按它出）
        app::wb_set_section_meta,
        app::wb_remove_section,
        // 页签本身（新建 / 改名 / 上下位置 / 删除）。与分组同一套事务：
        // 两份 TOML 一次写完，删完只是进草稿
        app::wb_add_tab,
        app::wb_set_tab_meta,
        app::wb_remove_tab,
        app::wb_clear_stale_translations,
        // 状态词的唯一出处。开场取一次，前端按枚举值查 ——
        // 不给它的话，同一个词会在 TSX 里再写一遍（doc §13）
        app::words::wb_words,
        // 「机型与版本」那一页：读写 presets/machines/*.toml。
        // **不走 wb_apply_draft** —— 清单与参数值不共用状态机（见 app/machines.rs 头注）
        app::machines::wb_machines,
        // 品牌（2026-10-03 作者：「品牌也要像机型一样能编辑」）：显示名 + 品牌图，
        // 即时落盘（同机型那一套）；品牌图是资产 id，清空回落内置字标
        app::machines::wb_set_brand_field,
        app::machines::wb_add_brand,
        // 移动机型（2026-10-03 作者：「把某一个机型移到其他品牌下，就是那种正常的移动」）：
        // 只改机型文件的 brand 一格（复用 wb_set_machine_field 那条路），
        // 多一道「目标品牌真的存在」的校验 —— 打错一个字会在盘上留下悬空的归属
        app::machines::wb_move_machine_to_brand,
        // 尺寸六组（照旧面板移植）：整张 [dimensions] 一次写回，全零可选组由后端剔除
        app::machines::wb_set_machine_dimensions,
        // 禁区：空数组 = 删掉 forbidden_zones/<id>.toml（清空是删文件，不是留个空文件）
        app::machines::wb_set_machine_zones,
        // 「资产库」：读 `presets/assets.toml`（b05 Task 8），P4 起带三轴派生与筛选；
        // 删除走数据层的反查守卫（有人引用整次拒绝）
        app::assets::wb_assets,
        app::assets::wb_asset_usage,
        // 资产检查面板（第四刀）：选中一条才问 —— 重字段（SHA-256 / 尺寸）要读真实字节
        app::assets::wb_asset_inspect,
        // 「在访达中显示」：前端只传资产 id，路径由后端算（只读、只开窗口、不碰状态）
        app::assets::wb_reveal_asset,
        // 「复制路径」的绝对路径：同上，只传 id；文件不在也照给
        app::assets::wb_asset_abs_path,
        app::assets::wb_remove_asset,
        // 改名（2026-11-19）：一条命令 = 一条撤销 = 保存才落盘。预览只算不写，
        // 与落盘共用 `plan_renames`（预览说能改，落盘就不会被同一件事拒）
        app::assets::wb_rename_assets_preview,
        app::assets::wb_rename_assets,
        app::assets::wb_set_asset_delivery,
        app::assets::wb_frame_preview,
        app::assets::wb_frame_preview_bytes,
        app::assets::wb_frame_measure,
        app::assets::wb_frame_measure_bytes,
        app::assets::wb_frame_apply,
        app::assets::wb_asset_compress,
        app::assets::wb_asset_variant_delete,
        app::assets::wb_asset_family,
        app::assets::wb_asset_compress_preview,
        app::assets::wb_set_asset_variant,
        app::assets::wb_set_calibration_identity,
        // 「分组」（2026-10-16）：哪几张图共用同一份标注源稿 —— 登记在台账 `[[groups]]`，
        // 即时落盘、回一份新清单。作者要的是"像台账那样的管理器"，不是靠文件名算
        app::assets::wb_set_group,
        app::assets::wb_remove_group,
        // 「待使用」：拖入图片进原图档案（原名/原字节，不改台账）、列出待使用、多选设组登记
        app::assets::wb_asset_import,
        app::assets::wb_asset_import_bytes,
        app::assets::wb_pending_images,
        app::assets::wb_pending_adopt_group,
        // 「图片教程」：模态框教程的标题 / 步骤 / 有序图片页（`presets/tutorials.toml`，四语）
        app::tutorials::wb_tutorials_read,
        app::tutorials::wb_tutorials_write,
        // 「校准路径」草稿（`presets/calib-strokes.toml`，按盘存线条与走法参数，不进交付链）
        app::calib_strokes::wb_calib_strokes_read,
        app::calib_strokes::wb_calib_strokes_write,
        // 「校准路径」正式应用与历史（草稿 → 正式档表 → OTA 副本；台账只记元数据，旧版本在 git）
        app::calib_apply::wb_calib_state,
        app::calib_apply::wb_calib_apply_preview,
        app::calib_apply::wb_calib_apply_confirm,
        app::calib_apply::wb_calib_apply_history,
        app::calib_apply::wb_calib_history_version,
        // 「标注台」（2026-10-16）：图上那些框的**源稿** —— 与图同层、随仓库走、不进交付目录。
        // 前端只给资产 id，落点由后端从台账派生（读不到 = 还没拖过，合法，不是错误）
        app::annotation::wb_anno_read,
        app::annotation::wb_anno_write,
        // 「标注池」（2026-12-06）：标注不隶属某张图，一份可被多张引用；改动即新份。
        app::annotation::wb_anno_pool,
        app::annotation::wb_anno_use,
        app::annotation::wb_anno_rename,
        app::annotation::wb_anno_remove,
        // 「生成预览」：按**当前视角**烘一张成品图**只回字节、一个盘都不写** ——
        // 相当于"拍一张照不存相册"（作者 2026-10-16）。确认满意了再 `wb_anno_write` 存进去。
        app::annotation::wb_anno_render,
        // 「套餐管理」：`presets/bundles.toml` 是套餐唯一真源（Task 13.6）。
        // P4 起：读视图带指向关系（一版一套）+ 换文件清单（即时落盘，不走参数草稿）；
        // 2026-10-03 起新建 / 编辑（改 id 连带重指机型文件）/ 复制 / 删除（被指着整次拒绝）
        app::bundles::wb_bundles,
        app::bundles::wb_set_bundle_refs,
        app::bundles::wb_add_bundle,
        app::bundles::wb_rename_bundle,
        app::bundles::wb_copy_bundle,
        app::bundles::wb_assign_bundle_versions,
        app::bundles::wb_remove_bundle,
        // 交付残留（b05 Task 13.4/13.5）：查询清单 + 显式清理（进 .trash 回收）
        app::build::wb_dist_strays,
        app::build::wb_clean_dist_strays,
        // 交付文件清单（2026-10-07）：「交付预设」卡看这次都会写出哪些文件 + 看某一份的原文
        app::build::wb_delivery_files,
        app::build::wb_delivery_file,
        // 交付检查与修复（2026-11-07）：查是只读；「更新发布凭据」只重写 manifest.json
        app::build::wb_finalize_preview,
        app::build::wb_update_publish_credentials,
        // 版本复制与参数正文复制（b05 Task 14.3/14.5）：两步分离，各自单文件写入
        app::machines::wb_copy_version,
        app::wb_copy_recipe,
        // 对照基线（b05 Task 14.9）：diff 只读 + 确认后同步（落点闸在 preset 内部）
        app::build::wb_baseline_diff,
        app::build::wb_sync_baseline,
        app::machines::wb_add_machine,
        app::machines::wb_add_version,
        app::machines::wb_version_orphans,
        app::machines::wb_remove_version,
        app::machines::wb_set_version_id,
        app::machines::wb_set_version_field,
        app::machines::wb_set_machine_field,
        // 默认视角是分组列表（`wb_desk`）；矩阵退成「同时看几台机器的同一项」那个对比工具
        app::wb_desk,
        app::wb_matrix,
        // 参数台 v2 的只读数据面（2026-11-02）：与 `wb_matrix` **并行存在**，旧页照旧用它、
        // 新页只走这一条。返回值里没有「当前值」，前端只能算 `draft ?? saved`
        app::wb_param_sheet,
        app::wb_trash,
        app::wb_ui,
        app::wb_save_ui,
        app::wb_preview_bulk,
        app::wb_preview_attach,
        app::wb_diff_draft,
        // 未保存改动的**逐行** diff（盘上 presets/ ↔ 影子树）。只读
        app::wb_shadow_diff,
        app::wb_apply_draft,
        app::wb_save,
        app::wb_discard,
        app::wb_txn_state,
        // 「关窗前的最后一步」：前端问完（保存 / 放弃 / 取消）之后由它收尾。
        // 立牌再退，紧跟着的那次 `ExitRequested` 才不会又问一遍
        app::wb_close_now,
        app::wb_txn_undo,
        app::wb_txn_redo,
        // 「改了什么」里每行右侧那颗：只退这一格，不弹栈
        app::wb_revert_field,
        // 生成 / 校验 / 恢复 / 发布。**恢复走 wb_revert_preview 只算不写** ——
        // 算出来的 patch 交给 wb_apply_draft，于是恢复也是一条撤销、也进同一份差异清单
        app::build::wb_preflight,
        // 内嵌目录的**修复动作**：检查卡那条「内嵌目录落后」的待办就地重算，不必去终端
        app::build::wb_regen_embedded_catalog,
        // 生成前预演（只算不写）：界面上「点生成 → 先看 diff → 再确认」的那一步
        app::build::wb_generate_preview,
        // 当前安装的版本号（只读）：仅用于「软件版本」展示位，不发版本
        app::wb_app_version,
        // 版本身份四格（只读）：已安装 / 本地已打包 / 最新已发布 / 当前开发
        app::version_id::wb_version_identity,
        // 发布包清单（只读）：本地留了几份、云端各平台攒了多少版
        app::version_id::wb_release_packages,
        // 「打开位置」：只收白名单键（installed / packaged / published），路径由后端重算
        app::version_id::wb_open_version_location,
        // 发布对账（只读）：git tag × 回执 × 开发号，缺哪一边就标出来
        app::release_ledger::wb_release_ledger,
        app::build::wb_generate,
        // 历次生成的回执（应用数据目录，按份数自动清理）
        app::build::wb_receipts,
        app::build::wb_publish_tag,
        app::tag_strip::wb_tag_strip,
        app::tag_strip::wb_cloud_tag,
        app::build::wb_revert_preview,
        // 发布闸（第二刀）：逐项打勾的结果；`can_publish` 是"能不能往下走"的唯一答案
        app::build::wb_publish_audit,
        // **发布事务**（第三刀下半）：唯一对外的发布动作 —— 审计 → 生成 → 定稿 → git → PR
        app::build::wb_publish,
        // 发布账户 / 状态（第三刀下半）：仓库地址 + 用户名（配置）+ Token（凭据文件；写入只进不出、
        // 明文只在设置页点「眼睛」时显式取）+ 手动回读 PR/MR
        app::publish_tx::wb_publish_account,
        app::publish_tx::wb_set_publish_account,
        app::publish_tx::wb_set_publish_token,
        app::publish_tx::wb_get_publish_token,
        app::publish_tx::wb_clear_publish_account,
        app::publish_tx::wb_publish_status,
        // 合并（作者 2026-10-04 拍：squash、不强制等 CI）—— 用户显式点过才走
        app::publish_tx::wb_merge_review,
        // 手动补同步（正常镜像由 GitHub Actions 负责；这条只在人主动点时才写远端）
        app::publish_tx::wb_sync_mirror,
        // 发布收尾（含回执屏）：历史只读一份；「查看 PR」把地址交给系统浏览器
        app::build::wb_publish_history,
        // 发布历史第三栏：本分支最近提交（只读、不联网）
        app::build::wb_recent_commits,
        app::build::wb_open_external,
        // ★ **应用内更新 + 打开外链**（第五刀）：`open_url` 修的是「查看更新点了没反应」
        ipc::update::get_update_snapshot,
        ipc::update::check_software_update,
        ipc::update::ignore_update,
        ipc::update::migrate_update_ignored,
        ipc::update::start_update,
        ipc::update::pause_update,
        ipc::update::resume_update,
        ipc::update::cancel_update,
        ipc::update::install_update,
        ipc::update::open_url,
        // 交互记录 + 导出日志（2026-11-12）：与客户端那份清单一字不差
        ipc::diagnostics::log_ui_events,
        ipc::diagnostics::log_export_plan,
        ipc::diagnostics::default_log_dir,
        ipc::diagnostics::export_logs,
        ipc::diagnostics::reveal_log_export,
        ipc::diagnostics::open_log_folder,
        // ★ **发布软件版本**（发布内核 2.0）：工作台只读状态，真发布走 `npm run ship`
        app::release::wb_release_state,
        app::release::wb_release_preflight,
        app::release::wb_release_software,
        app::release::wb_release_history,
        app::release::wb_release_kill_dev_watcher,
        app::release::wb_release_prompt,
        // 「本地测试源（开发）」：起 / 停 / 查那颗按钮背后的 `npm run dev:test-update`。
        // ★ 三条**只为工作台存在**：它起的是客户端 dev，但源地址由环境变量注入
        // （`MKPSE_PRESET_SOURCE_URL`，只在 debug 构建里认），这一层不写任何配置 ——
        // 客户端自己的「预设数据源」那一格始终归客户端设置页管
        app::dev_source::wb_dev_source_start,
        app::dev_source::wb_dev_source_stop,
        app::dev_source::wb_dev_source_status,
        // 端口被占着时的那一下：起之前就探（谁占着、PID 多少），界面摆出来问一句
        // 「要不要把它停了」—— 停的那一条单独给，先验明正身再动手
        app::dev_source::wb_dev_source_clear_conflict,
        // 「打开交付目录」—— 路径由后端 DTO 给，界面不自己拼（2026-11-06）
        app::dev_source::wb_open_path,
        // 「发布快照」：临时写一份本地新版清单 + 安装包，测完还原（只动覆盖层目录）
        app::publish_snapshot::wb_publish_snapshot_status,
        app::publish_snapshot::wb_publish_snapshot_take,
        app::publish_snapshot::wb_publish_snapshot_apply,
        app::publish_snapshot::wb_publish_snapshot_progress,
        app::publish_snapshot::wb_publish_snapshot_restore,
        app::publish_snapshot::wb_publish_snapshot_discard,
        // 本地预览交付事务：编译 → 清单 → 提交 → 打 tag → 滚到下一轮（不推送）
        app::preview_tx::wb_preview_preflight,
        app::preview_tx::wb_preview_deliver,
        app::preview_tx::wb_preview_recover,
        app::preview_tx::wb_preview_progress,
        // **开发台**：把"看不见的那几屏"按一下按钮显示出来（后处理 + 几个模态框）。
        // ★ 这两条命令**发给客户端进程**（走 hook 那条 loopback）—— 工作台这档没有
        // 客户端窗口，界面显示在**客户端窗口**里（见 `app::devsim` 模块头）。
        app::devsim::wb_dev_devsim_scenes,
        app::devsim::wb_dev_trigger,
        // **开发台 · 故障注入**（2026-10-19）：给某个 API 方法装一条错 ——
        // 客户端里所有走这个方法的界面从此真的报错（真组件 / 真按钮 / 真错误码）。
        // 同一条 loopback、同一个"客户端没开就如实报"的口径（见 `app::devfault` 模块头）。
        app::devfault::wb_dev_faults,
        app::devfault::wb_dev_fault_arm,
        app::devfault::wb_dev_fault_clear,
        // **开发台 · 运行真实后处理**（2026-10-19）：起一个**真的钩子子进程**跑真 G-code
        // （`--Toml` + `--Gcode`，与切片器注册的那一行同形）⇒ 客户端窗口显示的是真进度、
        // 真问句、真结论，那几颗真业务按钮也真的能停。**不加协议变体、不改产品逻辑**
        // （见 `app::devreal` 模块头）。
        app::devreal::wb_dev_run_real,
        // **开发台 · 真实后处理测试矩阵**（2026-10-19）：六档各跑一个独立临时根，
        // 串行、只按真凭据判定。问句档 / 取消档要人在客户端窗口真操作。
        app::devmatrix::wb_dev_matrix_cases,
        app::devmatrix::wb_dev_matrix_state,
        app::devmatrix::wb_dev_matrix_start,
        app::devmatrix::wb_dev_matrix_clear,
    ])
}

#[cfg(test)]
mod command_list_parity {
    //! **两份命令清单的一致性判据**（X-01 / X-08 的钉子）。
    //!
    //! Tauri 只许调一次 `invoke_handler`，「客户端命令 + 可选的工作台命令」没法拼接，
    //! 只能给出两份完整清单 —— **手写的两份一定会漂**，而且已经漂过：
    //!
    //! - `ipc::update::*` 七条只在工作台那份里 ⇒ 正式客户端的「检查更新 / 下载安装」
    //!   全落到 `NOT_IMPLEMENTED`（审计 X-01，2026-10-09 修）；
    //! - `ipc::local::set_local_preset_machine_version` 等三条只在客户端那份里
    //!   （审计 X-08 的同一个病）。
    //!
    //! 所以这里扫**本文件源码**（与 `fsx::paths` 那条"用户根不碰 Documents"同一路数）：
    //! 把两个 `generate_handler![…]` 块里的命令路径抽出来逐个比 ——
    //! 客户端有的工作台必须有；工作台多出来的只许是 `workbench::app` 那一支。

    use std::collections::BTreeSet;

    /// 一个 `generate_handler![…]` 块里的命令路径（`a::b::c` 形状的那些 token）。
    fn commands_in(block: &str) -> BTreeSet<String> {
        block
            .lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .flat_map(|l| l.split(','))
            .map(|t| t.trim().to_string())
            .filter(|t| t.contains("::") && !t.contains(' ') && !t.contains('('))
            .collect()
    }

    fn the_two_lists() -> Vec<BTreeSet<String>> {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
            .expect("读得到 lib.rs");
        let mut lists = Vec::new();
        let mut rest = src.as_str();
        /* 锚 = **调用现场**那一句，现场拼出来：本模块自己的注释与常量里都写着
        片段字面量，整句拼接只在两处真实调用点出现 —— 免得把自己扫成第三份清单。
        收口认 `\n    ])`（两份清单的收尾行）而不是第一个 `]` —— 块里注释带 `]`
        会把清单从中间截断（实测就是这么把 update 七条截丢的） */
        let mark = ["invoke_handler(tauri::", "generate_handler!["].concat();
        let end_mark = "\n    ])";
        while let Some(pos) = rest.find(&mark) {
            let after = &rest[pos + mark.len()..];
            let end = after
                .find(end_mark)
                .expect("generate_handler! 块要以 ]\\n 收尾");
            lists.push(commands_in(&after[..end]));
            rest = &after[end..];
        }
        lists
    }

    #[test]
    fn the_two_command_lists_never_drift() {
        let lists = the_two_lists();
        assert_eq!(lists.len(), 2, "应该正好两份清单（客户端 / 工作台）");
        let client = &lists[0];
        let workbench = &lists[1];

        /* 工作台那份多出来的只许是 workbench 自己的（`workbench::app` / `app::` 一支），
        客户端命令一个都不许少 —— 少了就是「原机能用、工作台构建不能用」（或反过来） */
        let wb_only: BTreeSet<String> = workbench
            .difference(client)
            .filter(|c| !c.starts_with("workbench::") && !c.starts_with("app::"))
            .cloned()
            .collect();
        assert!(
            wb_only.is_empty(),
            "工作台清单里混进了客户端没有的非工作台命令：{wb_only:?}"
        );

        let missing: BTreeSet<String> = client.difference(workbench).cloned().collect();
        assert!(
            missing.is_empty(),
            "这些命令只在客户端清单里，工作台构建发它会落 NOT_IMPLEMENTED：{missing:?}"
        );
    }

    /// 更新那几条**必须在两份清单里都有**（缺一条就是界面点下去 NOT_IMPLEMENTED）
    #[test]
    fn the_update_commands_are_registered_everywhere() {
        let lists = the_two_lists();
        for list in &lists {
            for cmd in [
                "ipc::update::get_update_snapshot",
                "ipc::update::check_software_update",
                "ipc::update::ignore_update",
                "ipc::update::migrate_update_ignored",
                "ipc::update::start_update",
                "ipc::update::pause_update",
                "ipc::update::resume_update",
                "ipc::update::cancel_update",
                "ipc::update::install_update",
                "ipc::update::open_url",
            ] {
                assert!(
                    list.contains(cmd),
                    "{cmd} 不在一份清单里 —— 界面点下去会 NOT_IMPLEMENTED"
                );
            }
        }
    }
}
