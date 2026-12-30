//! IPC 边界：前端能调的全部命令。
//!
//! 每个命令都走 [`traced`] 包一层：生成 trace id → 开 span → 调业务 → 给错误盖上同一个 id。
//! 于是界面上显示的 traceId 与日志里的 span 是同一个值，按 id 能把一次调用的全过程捞出来。
//!
//! **这一份只剩三条锚在"应用本身"上的命令**：校准板清单（[`get_calib_models`]）、
//! 打开模型文件（[`open_model`]）与首页「复制后处理脚本」的**整条命令**
//! （[`get_post_process_command`]）。三件都读**真实的事实**：
//! 模型是 catalog 登记的三个交付文件（`assets/models/*.3mf`），本机有没有以盘为准；
//! 打开走**系统默认程序**（`.3mf` 关联的切片器），也可以点名交给 Bambu Studio /
//! OrcaSlicer（2026-10-13 加的那一档，见 [`slicer`]）；后处理那一条由两段真值现拼 ——
//! 可执行物 = 本程序自己（`current_exe()`），预设 = 本机真实的绝对落点。
//! 命令**两个平台同一形状、没有任何写死的路径**：macOS 用 macOS 的 exe 与落点，
//! Windows 用 Windows 的（2026-10-10 作者裁定：按钮常驻、命令动态生成）。
//! 旧实现里"只记日志"的空壳与恒 `ready` 的假状态都已删掉。
//! 业务数据（预设 / 参数 / 下载区 / 使用中…）全在 [`presets`] / [`local`] / [`catalog`]
//! 那几个模块里，读的是 catalog 与数据根 —— 与 `src/api/contract.ts` 一一对应。
//!
//! **2026-10-02 清扫**：首圈的 `get_preset`（一张 v023 时代的硬编码表，`preset_of`）删除 ——
//! 首页与校准页早已改走文件体系（`getVersionFiles` + `getMachineParams`），
//! 它只剩测试与注册清单在引用，是"平行真相"的残留。
//!
//! **2026-10-08 校准改判**：`save_offsets`（三轴落 `index/offsets.json`，只写不读的孤岛）
//! 退役 —— 校准值随**用户工作副本**走（`ipc::local::save_preset_calibration` 写进那份
//! TOML 的 `offset_x/y/z`），落点与读写口都在用户线那一族里。

pub mod about;
/// **备份的两条命令**（2026-10-17）：打一份 zip / 从一份 zip 全量恢复 —— 入口在设置页
/// 应用本体这一层（2026-10-17）：打开预设目录、卸载。
pub mod app;
/// 引导图的哈希缓存读取口（不进预设下载体系）。
pub mod assets;
pub mod backup;
pub mod catalog;
/// **交互记录 + 导出日志**（2026-11-12）：界面动作进 `ui.log`；设置页那一行把三条日志流
/// 脱敏后打成一个 zip（附 `summary.txt`）交给开发者排查。见模块头。
pub mod diagnostics;
/// **修改历史的两条命令**（2026-10-17）：一份文件一本账，盘上留着 ——
/// 重开软件还在（读 `get_preset_history` / 写 `put_preset_history` / 清 `clear_preset_history`）
pub mod history;
/// **通用导入入口**（第十二层）：看落点（`stage_import`）与提交（`commit_import`）
pub mod import;
pub mod local;
/// **导出日志时附带的最近几条后处理记录**（2026-12-17）：最近 3 条的三件套。
pub mod log_reports;
/// **逐参数「云端更新」的两条命令**（2026-10-09）：读三方账（我 / 云端旧值 / 云端新值）
/// 与落采用·保持的决定。云端那一版默认值住在隐藏 baseline 里，用户看不见它。
pub mod param_layout;
pub mod param_sync;
pub mod param_usage;
/// **钩子模式那三条命令**（2026-10-09）：看那一趟 / 停那一趟 / 答那一问 ——
/// 那一趟本身住 [`crate::hook_ui`]（切片器导出 G-code 时起的那一次）。
pub mod postprocess;
/// **界面偏好**（2026-10-12）：主题（浅 / 深 / 跟随系统）—— 落 AppState 的 `theme` 格
pub mod prefs;
/// **baseline 的两条命令**（2026-10-08）：云端版本列表（已下载 / 新版本，**不是过时判定**）
/// 与「恢复默认」的基准值。baseline 是隐藏内部存储，用户看不见它。
pub mod preset_baseline;
/// **对比台的两条命令**（2026-10-08）：读一份用户预设的参数 / 把改过的几项写回它自己。
/// **只在用户自己的预设之间对比** —— 云端基线不进对比台。
pub mod preset_params;
pub mod presets;
pub mod recovery;
/// **报告页**：后处理执行报告与历史（读 `gcode_history/*_meta.json`）+
/// 「导出执行报告」那个**唯一的写口**（复制三件套到用户点名的目录）
pub mod report;
pub mod report_calib_strokes;
/// **打开系统文件管理器**：全仓唯一出口（选中一份 / 打开一个目录两件事），
/// 各命令只负责算出"要开哪个"。
pub mod reveal;
/// **「用哪个切片软件打开模型」那一格的落地**（2026-10-13）：三档 id（`system` /
/// `bambu` / `orca`）的解析，与那两个应用在本机的落脚。
pub mod slicer;
/// **应用内更新 + 打开外链**（2026-10-05 第五刀）。`open_url` 是修「查看更新点了没反应」
/// 那个 bug 的：webview 没 opener 权限，外链一律过命令
pub mod update;
/// **「哪份预设用得最多」**（2026-10-17）：一条读命令；写入口在"应用预设"那一步
/// （[`catalog::apply_active_preset`]），见 [`crate::runtime::usage`]
pub mod usage;
pub mod vision;
/// **主窗怎么摆**（2026-10-17）：置顶三档 + 窄窗（600 宽、贴右缘、高占屏 90%），
/// 以及"上一次手动摆放"的记账。窗口几何的副作用**只有这一处**，见模块头。
pub mod window_layout;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::error::AppError;
use crate::obs::tracing::new_trace_id;

/// **AppState 变更事件**（`docs/APP-STATE.md` §7）：任何写命令成功改了
/// `run/app-state.json` 之后广播。前端唯一的 AppState 客户端接住它重读整份状态、
/// 再通知订阅的页面 —— 这是"改了就推"的唯一通道，页面自己不持有状态副本。
pub const APP_STATE_EVENT: &str = "app-state-changed";

/// 广播一次 AppState 变更（尽力而为：界面不在也不影响写本身的成功）
pub fn notify_app_state(app: &AppHandle) {
    use tauri::Emitter as _;
    let _ = app.emit(APP_STATE_EVENT, ());
}

/// 预设目录换了一代（`apply_remote_update` / 换源 / 换分支 / 下载前自动补齐）之后广播。
///
/// 与 `APP_STATE_EVENT` 分开：目录换代要让 `useCatalog()`（教程 / 资产 / 机型）与
/// 「打开模型」弹窗里的缓存对照都实时重读，不必让用户关掉弹窗或重启。
pub const PRESET_CATALOG_EVENT: &str = "preset-catalog-changed";

/// 广播一次「预设目录已换」（尽力而为）。
pub fn notify_preset_catalog(app: &AppHandle) {
    use tauri::Emitter as _;
    let _ = app.emit(PRESET_CATALOG_EVENT, ());
}

/// 三轴偏移，单位 mm
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Axes {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibModel {
    pub id: String,
    pub name: String,
    pub desc: String,
    /// 交付文件名（catalog 登记的那个）。**取回 / 打开都认它** —— 与下载管道同一个口径
    pub file_name: String,
    /// 本机那份的真实大小。`None` = 本机还没有这份文件 —— **不编一个假大小**（旧实现
    /// 写死 "284 KB" 那种，界面看着像有文件，其实一个字节都不在盘上）
    pub size: Option<String>,
    /// 本机有没有这份文件（下载区或旧缓存里找得到就算有），以磁盘为唯一权威
    pub ready: bool,
    /// 本机缓存的字节数（没有缓存 = `None`）
    pub cached_size: Option<u64>,
    /// 本机缓存的 sha256 十六进制（没有缓存 / 读不到 = `None`）
    pub cached_sha256: Option<String>,
    /// 云端目录登记的字节数（目录没登记 = `None`）
    pub cloud_size: Option<u64>,
    /// 云端目录登记的 sha256（目录没登记 = `None`）
    pub cloud_sha256: Option<String>,
    /// 缓存 ↔ 云端对比结论：`missing` 无缓存 / `same` 一致 / `stale` 云端有新的 / `unknown` 无法比较。
    /// 主判据是 **sha256**（逐字节一致才算同一版）；目录没登记 sha 时退回按大小比，都拿不到就是 `unknown`。
    pub cache_state: String,
}

/// 命令包装：trace id 贯穿 span 与错误。
///
/// 写成高阶函数而不是宏：宏能少写一点字，但报错信息会指向宏展开后的位置，
/// 调试时要多绕一道。这里的重复只有一行。
///
/// `pub(crate)` 是为了让 `workbench` 模块也走同一层 —— 工作台出错时同样要能按
/// traceId 去日志里捞，不该为它再造一套包装。
///
/// 成功与失败**都带一个请求号**进日志与会话层（见 `workbench/app/reqed.rs` 头注）——
/// 一次点击打出来的七八行靠这个号串起来。返回值的形状不动。
pub(crate) fn traced<T>(
    name: &'static str,
    f: impl FnOnce(&str) -> Result<T, AppError>,
) -> Result<T, AppError> {
    /* 非工作台档：整条链路一个字节都不变 —— 请求号是工作台的诊断工具，
    客户端那 130 条命令的返回形状是 `src/api/contract.ts` 的契约，不该被搅动。 */
    #[cfg(not(feature = "workbench"))]
    {
        traced_bare(name, f)
    }
    #[cfg(feature = "workbench")]
    {
        traced_with_req(name, f)
    }
}

/// 工作台**重只读命令**的异步包装：把同步计算内核丢进 `spawn_blocking` 后台线程池，
/// 不占 tokio async worker，更不占主线程（2026-12-30 生成页卡死根治）。
///
/// 与 [`traced`] 的分工：请求号 / 回执 / 日志这些 thread_local 状态留在**命令线程**
/// 设置与还原，只有纯计算 `f` 在 blocking 线程上跑。因此 `f` 里不能依赖
/// `CURRENT_COMMAND` / `current_req()` —— 只读命令（不记编辑事务）满足这一条，
/// 写命令仍走 [`traced`]。
#[cfg(feature = "workbench")]
pub(crate) async fn traced_blocking<T>(
    name: &'static str,
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError>
where
    T: Send + 'static,
{
    let trace_id = new_trace_id();
    let previous = crate::workbench::app::enter_command(name);
    let req = crate::workbench::app::current_req().unwrap_or_default();
    let out = tauri::async_runtime::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| {
            Err(AppError::internal("后台任务被取消").with_detail(format!("{name}：{e}")))
        });
    match &out {
        Ok(_) => tracing::debug!("ok"),
        Err(e) => {
            tracing::warn!(
                req = %req,
                code = ?e.code,
                message_code = ?e.message_code,
                detail = ?e.detail,
                "{}",
                e.text()
            );
            emit_receipt(name, &req, false);
        }
    }
    crate::workbench::app::remember_req(&req);
    crate::workbench::app::leave_command(previous);
    out.map_err(|e| e.text_err().with_trace(&trace_id))
}

#[cfg(not(feature = "workbench"))]
fn traced_bare<T>(
    name: &'static str,
    f: impl FnOnce(&str) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let trace_id = new_trace_id();
    let span = tracing::debug_span!("ipc", command = name, trace_id = %trace_id);
    let _guard = span.enter();
    let out = match f(&trace_id) {
        Ok(v) => {
            tracing::debug!("ok");
            Ok(v)
        }
        Err(e) => {
            tracing::warn!(
                code = ?e.code,
                message_code = ?e.message_code,
                detail = ?e.detail,
                "{}",
                e.text()
            );
            Err(e.text_err().with_trace(&trace_id))
        }
    };
    out
}

/* ---------- 主链路命令的 op 包装（带 op_id） ---------- */

/// 与 [`traced`] 同一条包装，但额外拿一个前端生成的 `op_id`：
///
/// - span 多带一个 `op_id` 字段（翻日志时能按同一次操作把几条命令串起来）；
/// - 构造一个 [`crate::obs::op::OpTrace`] 显式传给业务闭包，业务自己记阶段；
/// - 失败时统一补一条 `stage = "command", result = "failed"` 的行（原因取稳定错误码）；
/// - **`trace_id` 逻辑一个字没改**：每条命令仍各自生成一个。
///
/// 缺 `op_id` 时 `OpTrace` 是空操作 —— 老调用点与测试的行为不变。
pub(crate) fn traced_op<T>(
    name: &'static str,
    op_id: Option<String>,
    action: &'static str,
    target: impl Into<String>,
    f: impl FnOnce(&str, &crate::obs::op::OpTrace) -> Result<T, AppError>,
) -> Result<T, AppError> {
    #[cfg(not(feature = "workbench"))]
    {
        traced_bare_op(name, op_id, action, target, f)
    }
    #[cfg(feature = "workbench")]
    {
        traced_with_req_op(name, op_id, action, target, f)
    }
}

#[cfg(not(feature = "workbench"))]
fn traced_bare_op<T>(
    name: &'static str,
    op_id: Option<String>,
    action: &'static str,
    target: impl Into<String>,
    f: impl FnOnce(&str, &crate::obs::op::OpTrace) -> Result<T, AppError>,
) -> Result<T, AppError> {
    use crate::obs::op::OpTrace;
    let op = OpTrace::new(op_id, action, target);
    let trace_id = new_trace_id();
    let span = tracing::debug_span!(
        "ipc",
        command = name,
        trace_id = %trace_id,
        op_id = op.op_id().unwrap_or("-")
    );
    let _guard = span.enter();
    match f(&trace_id, &op) {
        Ok(v) => {
            tracing::debug!("ok");
            Ok(v)
        }
        Err(e) => {
            op.fail_with("command", &e);
            tracing::warn!(
                op_id = op.op_id().unwrap_or("-"),
                code = ?e.code,
                message_code = ?e.message_code,
                detail = ?e.detail,
                "{}",
                e.text()
            );
            Err(e.text_err().with_trace(&trace_id))
        }
    }
}

#[cfg(feature = "workbench")]
fn traced_with_req_op<T>(
    name: &'static str,
    op_id: Option<String>,
    action: &'static str,
    target: impl Into<String>,
    f: impl FnOnce(&str, &crate::obs::op::OpTrace) -> Result<T, AppError>,
) -> Result<T, AppError> {
    use crate::obs::op::OpTrace;
    let op = OpTrace::new(op_id, action, target);
    let trace_id = new_trace_id();
    let span = tracing::debug_span!(
        "ipc",
        command = name,
        trace_id = %trace_id,
        op_id = op.op_id().unwrap_or("-")
    );
    let _guard = span.enter();
    let previous = crate::workbench::app::enter_command(name);
    let req = crate::workbench::app::current_req().unwrap_or_default();
    let out = match f(&trace_id, &op) {
        Ok(v) => {
            tracing::debug!("ok");
            Ok(v)
        }
        Err(e) => {
            op.fail_with("command", &e);
            tracing::warn!(
                req = %req,
                op_id = op.op_id().unwrap_or("-"),
                code = ?e.code,
                message_code = ?e.message_code,
                detail = ?e.detail,
                "{}",
                e.text()
            );
            emit_receipt(name, &req, false);
            let e = AppError {
                detail: Some(match e.detail {
                    Some(d) if !d.is_empty() => format!("{d}\n(req={req})"),
                    _ => format!("req={req}"),
                }),
                ..e
            };
            Err(e.text_err().with_trace(&trace_id))
        }
    };
    crate::workbench::app::remember_req(&req);
    crate::workbench::app::leave_command(previous);
    out
}

/// 把"刚跑完的这一笔"记进会话层（工作台档）。
///
/// 不 emit：`traced` 手上没有 `AppHandle`。写进会话层由前端**已经有的**轮询取走
/// （`wb_txn_state` 每 800ms 一次）—— 反正作者要的就是"界面上那个号"，多等半秒无感。
#[cfg(feature = "workbench")]
fn emit_receipt(name: &'static str, req: &str, ok: bool) {
    if req.is_empty() {
        return;
    }
    crate::workbench::app::note_command(req, name, ok);
}

#[cfg(feature = "workbench")]
fn traced_with_req<T>(
    name: &'static str,
    f: impl FnOnce(&str) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let trace_id = new_trace_id();
    let span = tracing::debug_span!("ipc", command = name, trace_id = %trace_id);
    let _guard = span.enter();
    /* 2026-10-31：把"现在跑的是哪条命令"告诉会话层 —— 写命令要自动记一条编辑事务。
    只在这一处设置，不在每条命令里各写一遍（漏一条就漏一条撤销）。
    2026-11-02：同一个口子顺手发一个**请求号**（`r0000002a`），成功与失败都带回给前端
    —— 一次手势会打七八行日志，没有共同的号就串不起来。 */
    #[cfg(feature = "workbench")]
    let previous = crate::workbench::app::enter_command(name);

    /* 成功路径也把请求号带回去：`{"req": "...", "value": <原来的返回值>}`。
    前端只在 `api.ts` 一处拆 —— 一次手势打出来的七八行日志靠这个号串起来。 */
    #[cfg(feature = "workbench")]
    let req = crate::workbench::app::current_req().unwrap_or_default();

    let out = match f(&trace_id) {
        Ok(v) => {
            /* `debug!` 而不是 `info!`（2026-11-01 作者：「终端一直在滚动，
            我没有任何操作，都一直有新内容」）—— 800ms 的 `wb_txn_state` 轮询是高频只读
            命令，成功不是新闻，失败才是。 */
            tracing::debug!("ok");
            Ok(v)
        }
        Err(e) => {
            /* ★ 2026-11-02：日志行与错误体都带**请求号** —— 失败的这一笔也能按同一个号
            去捞前面的 `值已写进影子树` / `参数定义已改`。
            `message` 里带着稳定码（`（E_*_NNN）`，见 `AppError::text`）：前端每个调用点
            都走 `errorText()`，只能靠这一句自己带着（作者 2026-10-19：不用错误码吗）。 */
            tracing::warn!(
                req = %req,
                code = ?e.code,
                message_code = ?e.message_code,
                detail = ?e.detail,
                "{}",
                e.text()
            );
            emit_receipt(name, &req, false);
            /* 请求号**不塞进 AppError**（`AppError` 是几乎所有返回值的 `Err` 侧，
            多一格就会跨过 clippy 的 `result_large_err` 门槛，把整个仓点红）。
            它进 `detail` 的末尾：用户/作者贴错误文本时能直接看到号，
            服务端日志里那一串也用同一个号。 */
            let e = AppError {
                detail: Some(match e.detail {
                    Some(d) if !d.is_empty() => format!("{d}\n(req={req})"),
                    _ => format!("req={req}"),
                }),
                ..e
            };
            Err(e.text_err().with_trace(&trace_id))
        }
    };

    /* 把号留给外层信封（`workbench::app::reqed`）。写在这里而不是命令里：
    只有 `traced` 知道这次是哪一笔。 */
    crate::workbench::app::remember_req(&req);
    crate::workbench::app::leave_command(previous);
    out
}

/* ---------- 校准模型（四份 3mf） ---------- */

/// 界面里的模型 id → 交付文件名。**id 是契约**（首页 / 校准页发的就是这几个），
/// 文件名是 catalog 的口径（「取回」走下载管道、「打开」找盘上那份，都认它）。
///
/// 映射只有这一处。id 对不上就报"没这个模型"，不猜、不静默少一项。
///
/// 2026-10-18：Z 板多了一版（作者把校准模型打印区加长了 3mm ⇒ 深 13.063 → 16.063），
/// 于是 `z-ext` 与 `z` 并列 —— 校准页「打开模型」那个模态框里选版本。后处理侧认这两版
/// 靠 `presets/calibration_models.toml`（`zoffset` / `zoffset-ext` 两档）。
///
/// 2026-10-19：XY 板同样多了一版（打印区右侧 / 上侧各加 5mm 留白 ⇒ 50.5 → 55.5），
/// `xy-ext` 与 `xy` 并列；后处理侧认这两版靠同一份表里的 `xy-square-50` / `xy-square-55`。
/// 校准模型清单：`(id, 名称键, 说明键, 文件名)` —— 名称与说明是 `messages.toml` 的键，
/// 因为这两句直接显示在校准页（切片器那一框里也是人话）。
const MODEL_DEFS: [(&str, &str, &str, &str); 6] = [
    /* 2026-11-12：**整体版** —— Z 板与 XY 板合在同一个 3MF 里（两盘各一块）。
     * 校准页那个「模型版本」下拉默认选它：一块文件覆盖两种校准。 */
    (
        "combined",
        "ui.ipc.calib_models.combined.name",
        "ui.ipc.calib_models.combined.desc",
        "Calibration_Combined.3mf",
    ),
    (
        "z",
        "ui.ipc.calib_models.z.name",
        "ui.ipc.calib_models.z.desc",
        "ZOffset_Calibration.3mf",
    ),
    (
        "z-ext",
        "ui.ipc.calib_models.z_ext.name",
        "ui.ipc.calib_models.z_ext.desc",
        "ZOffset_Calibration_ext.3mf",
    ),
    (
        "xy",
        "ui.ipc.calib_models.xy.name",
        "ui.ipc.calib_models.xy.desc",
        "Precise_Calibration.3mf",
    ),
    (
        "xy-ext",
        "ui.ipc.calib_models.xy_ext.name",
        "ui.ipc.calib_models.xy_ext.desc",
        "Precise_Calibration_ext.3mf",
    ),
    (
        "test-models",
        "ui.ipc.calib_models.test.name",
        "ui.ipc.calib_models.test.desc",
        "MKP_support_test_models.3mf",
    ),
];

/// 本机那份模型文件在哪：**下载区**（catalog `path` 的落点）优先 —— 那是交付管道的
/// 口径；没有就退**原口径缓存**（`<MKPSupportSSR>/models/`，用户机器上早就有的那三个，
/// 见 [`crate::legacy`]）。两处都没有 → `None`（"还没取回"，不是错误）。
///
/// catalog 里没有这个文件的登记时**不猜落点**：下载区那一半直接没有，只剩旧缓存可查。
fn locate_model_file(
    app: &AppHandle,
    file_name: &str,
) -> Result<Option<std::path::PathBuf>, AppError> {
    let internal = crate::fsx::paths::internal_root(app)?;
    let in_delivery = crate::runtime::load_released_catalog(&internal)
        .ok()
        .and_then(|catalog| {
            catalog
                .files
                .iter()
                .find(|f| f.kind == "model" && f.file_name == file_name)
                .and_then(|f| {
                    crate::runtime::resolver::local_path(&internal, f)
                        .ok()
                        .filter(|p| p.is_file())
                })
        })
        .filter(|p| p.is_file());
    if in_delivery.is_some() {
        return Ok(in_delivery);
    }
    let legacy = crate::legacy::data_root(app)
        .map(|root| crate::legacy::models_dir(&root).join(file_name))
        .filter(|p| p.is_file());
    Ok(legacy)
}

/// 字节数 → 界面上的大小。只在**盘上真有那份文件**时给 —— 没有就 `None`，不编数。
fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/* ---------- 三条命令（锚在应用本身上的） ---------- */

#[tauri::command]
pub fn get_calib_models(app: AppHandle) -> Result<Vec<CalibModel>, AppError> {
    traced("getCalibModels", |_| {
        use sha2::Digest as _;
        let internal = crate::fsx::paths::internal_root(&app)?;
        let catalog = crate::runtime::load_released_catalog(&internal).ok();
        let mut out = Vec::with_capacity(MODEL_DEFS.len());
        for (id, name, desc, file_name) in MODEL_DEFS {
            let path = locate_model_file(&app, file_name)?;
            /* 云端口径 = 目录登记的那一份（sha256 主判据 + 大小） */
            let cloud_entry = catalog.as_ref().and_then(|c| {
                c.files
                    .iter()
                    .find(|f| f.kind == "model" && f.file_name == file_name)
            });
            let cloud_sha256 = cloud_entry
                .and_then(|f| f.expected_sha())
                .map(str::to_owned);
            let cloud_size = cloud_entry.and_then(|f| f.expected_size());
            let cached_size = match &path {
                Some(p) => std::fs::metadata(p).ok().map(|m| m.len()),
                None => None,
            };
            let cached_sha256 = match &path {
                Some(p) => std::fs::read(p)
                    .ok()
                    .map(|b| crate::runtime::catalog::hex(&sha2::Sha256::digest(&b))),
                None => None,
            };
            let cache_state = match (&path, &cached_sha256, &cloud_sha256) {
                (None, _, _) => "missing",
                (Some(_), Some(have), Some(want)) if have.eq_ignore_ascii_case(want) => "same",
                (Some(_), Some(_), Some(_)) => "stale",
                /* 目录没登记 sha：退回按大小比（都拿不到/对不上但缺一边 ⇒ unknown） */
                (Some(_), _, _) => match (cached_size, cloud_size) {
                    (Some(a), Some(b)) if a == b => "same",
                    (Some(a), Some(b)) if a != b => "stale",
                    _ => "unknown",
                },
            }
            .to_owned();
            let size = cached_size.map(size_text);
            out.push(CalibModel {
                id: id.to_owned(),
                name: ::postprocess::diag::messages::text(name, &[]),
                desc: ::postprocess::diag::messages::text(desc, &[]),
                file_name: file_name.to_owned(),
                size,
                ready: path.is_some(),
                cached_size,
                cached_sha256,
                cloud_size,
                cloud_sha256,
                cache_state,
            });
        }
        Ok(out)
    })
}

/// 打开一份模型文件：**交给哪个切片软件由 `slicer` 说了算**（2026-10-13 起）。
///
/// - 不传 / `"system"`：**系统默认程序**（`.3mf` 关联的那个）。2026-10-20 起这一档
///   **先自己起**（按注册表解析出那个 exe，用脱离控制台的参数起它 —— 终端一关不会把
///   别人的窗口带走），只有 Shell 唤得起来的那类关联（AppX / DDE）才退回 opener
///   （见 [`slicer::launch_system`]）。
/// - `"bambu"` / `"orca"`：**指定的那个应用**（见 [`slicer::launch`]）。用户明确点了
///   哪一档才走这里，所以"没装那个应用"照实报 `NOT_FOUND`，**不静默回落**成系统关联；
/// - `"custom"`（2026-10-13 第二刀）：**用户从磁盘指定的那个** —— 路径随 `slicer_app`
///   一起给（壳读不到 webview 的 localStorage）。没给路径 / 路径不在盘上 = `NOT_FOUND`
///   照实报（让人回设置页重挑），**不静默回落**成系统关联；
/// - 本机还没有这份文件 → `NOT_FOUND`，原话告诉用户先「取回」—— **不静默、不假装打开**；
/// - 每次打开都把**本次这份文件**交给切片器；切片器已经开着也不再"只把那个窗口拉到前台"
///   （那会让人对着一份别的文件看，而不是刚点的这份）；
/// - 系统打不开（没有关联程序那种）→ `IO` 原样冒上来，界面照实显示。
///
/// （下载是另一件事：「取回」走 `download_catalog_file`，一个动作一个命令。）
#[tauri::command]
pub fn open_model(
    app: AppHandle,
    model_id: String,
    slicer: Option<String>,
    slicer_app: Option<String>,
) -> Result<(), AppError> {
    traced("openModel", |_| {
        let id = model_id.trim();
        let Some((_, _, _, file_name)) = MODEL_DEFS.iter().find(|(mid, ..)| *mid == id) else {
            return Err(AppError::invalid_argument(
                ::postprocess::diag::messages::text(
                    "ui.ipc.mod.101",
                    &[("model_id", &model_id.to_string())],
                ),
            ));
        };
        let Some(path) = locate_model_file(&app, file_name)? else {
            return Err(AppError::not_found(::postprocess::diag::messages::text(
                "ui.ipc.mod.102",
                &[("file_name", file_name)],
            )));
        };
        let kind = slicer::SlicerKind::parse(slicer.as_deref())?;
        if kind == slicer::SlicerKind::System {
            /* ★ 2026-10-20：这一档原来**只**走 opener（Windows 上就是 ShellExecute），
            起出来的进程挂在我们的控制台上 —— 终端一关就把别人的窗口带走了。
            现在先问注册表：关联写的是"exe + 参数模板"就自己起（脱离控制台），
            只有 Shell 唤得起来的（AppX / DDE）才落到下面那条老路（见 `launch_system`）。 */
            if let Some(launched) = slicer::launch_system(&path) {
                launched?;
            } else {
                use tauri_plugin_opener::OpenerExt as _;
                app.opener()
                    .open_path(path.to_string_lossy().into_owned(), None::<&str>)
                    .map_err(|e| {
                        AppError::io(::postprocess::diag::messages::text("ui.ipc.mod.103", &[]))
                            .with_detail(e.to_string())
                    })?;
            }
        } else if kind == slicer::SlicerKind::Custom {
            /* 「从磁盘指定的那个」：路径由前端给，盘上没有就照实说（不静默回落） */
            let raw = slicer_app.as_deref().map(str::trim).unwrap_or_default();
            if raw.is_empty() {
                return Err(AppError::not_found(::postprocess::diag::messages::text(
                    "ui.ipc.mod.104",
                    &[],
                )));
            }
            let target = std::path::Path::new(raw);
            if !target.exists() {
                return Err(AppError::not_found(::postprocess::diag::messages::text(
                    "ui.ipc.mod.105",
                    &[("raw", raw)],
                )));
            }
            slicer::launch_with(target, &kind.label(), &path)?;
        } else {
            slicer::launch(kind, &path)?;
        }
        tracing::info!(
            model_id = id,
            path = %path.display(),
            slicer = kind.id(),
            "模型已交出去打开"
        );
        Ok(())
    })
}

/// 打开这份模型**所在的文件夹**，并在里面选中它（「打开模型」框里那颗）。
///
/// 与 [`open_model`] 同一个落点判据（[`locate_model_file`]：下载区优先、退旧缓存），
/// 所以界面上"已有缓存"与"能打开文件夹"永远是同一件事 —— 不会出现状态说有、
/// 按钮点开是一个空目录。盘上没有这份 → `NOT_FOUND` 原话，不打开空文件夹。
///
/// 只开窗、不读不写：模型文件的内容一个字节都不碰。
#[tauri::command]
pub fn reveal_model_file(app: AppHandle, model_id: String) -> Result<(), AppError> {
    traced("revealModelFile", |_| {
        let id = model_id.trim();
        let Some((_, _, _, file_name)) = MODEL_DEFS.iter().find(|(mid, ..)| *mid == id) else {
            return Err(AppError::invalid_argument(
                ::postprocess::diag::messages::text(
                    "ui.ipc.mod.106",
                    &[("model_id", &model_id.to_string())],
                ),
            ));
        };
        let Some(path) = locate_model_file(&app, file_name)? else {
            return Err(AppError::not_found(::postprocess::diag::messages::text(
                "ui.ipc.mod.107",
                &[("file_name", file_name)],
            )));
        };
        reveal::reveal_file(&app, &path)
    })
}

/// 清掉这份模型**在本机的那一份**（下载区那份 + 旧口径缓存那份），回到「没有缓存」。
///
/// 与 [`reveal_model_file`] 同一个落点判据，所以清完的状态与界面上那三件事永远一致：
/// 「从缓存打开」变灰、状态说「没有缓存」、右边那颗变成「下载并在访达中显示」。
///
/// 删的是**可再取回的交付文件**（字节有目录 SHA 锚定），不是用户数据 ——
/// 走与「删除已下载的交付预设」同一条管道（[`crate::runtime::delivery::delete_downloaded`]，
/// 幂等：本来就不在也算成功）。
#[tauri::command]
pub fn clear_model_cache(app: AppHandle, model_id: String) -> Result<(), AppError> {
    traced("clearModelCache", |_| {
        let id = model_id.trim();
        let Some((_, _, _, file_name)) = MODEL_DEFS.iter().find(|(mid, ..)| *mid == id) else {
            return Err(AppError::invalid_argument(
                ::postprocess::diag::messages::text(
                    "ui.ipc.mod.106",
                    &[("model_id", &model_id.to_string())],
                ),
            ));
        };
        let internal = crate::fsx::paths::internal_root(&app)?;
        /* 下载区那份：目录里登记过才归那条管道删（没登记 = 本机本来就没下过它） */
        if let Ok(catalog) = crate::runtime::load_released_catalog(&internal) {
            if catalog
                .files
                .iter()
                .any(|f| f.kind == "model" && f.file_name == *file_name)
            {
                crate::runtime::delivery::delete_downloaded(&internal, &catalog, file_name)?;
            }
        }
        /* 旧口径缓存（`<MKPSupportSSR>/models/`）—— 老用户机器上那三个就在这儿 */
        if let Some(root) = crate::legacy::data_root(&app) {
            let stale = crate::legacy::models_dir(&root).join(file_name);
            if stale.is_file() {
                std::fs::remove_file(&stale).map_err(|e| {
                    AppError::io(::postprocess::diag::messages::text(
                        "ui.ipc.mod.108",
                        &[("file_name", file_name)],
                    ))
                    .with_detail(e.to_string())
                })?;
            }
        }
        tracing::info!(model_id = id, file_name, "模型缓存已清掉");
        Ok(())
    })
}

/// **这台机器上 `.3mf` 现在关联的程序**（2026-10-16）——
/// 设置页「切片」那格与「打开模型」框里那句「跟随系统默认」到底指谁。
///
/// 读的是**系统真值**（macOS 问 LaunchServices、Windows 问注册表，
/// 见 [`slicer::system_default_app`]），问不出来（没关联 / 查不了）给 `null`：
/// 界面按原来那句话显示，**不编一个应用名顶上**。
///
/// 异步那一档：问系统要走一遍 LaunchServices / 注册表，不该压在事件循环上。
#[tauri::command(async)]
pub fn get_system_slicer_app() -> Result<Option<slicer::SlicerApp>, AppError> {
    traced("getSystemSlicerApp", |_| Ok(slicer::system_default_app()))
}

/// **把用户送到"改 .3mf 默认应用"那一处**（2026-10-16 作者口径：我们不替他改，
/// 只把他送到系统里能改的地方）。
///
/// 回来的那句是**下一步提示**（界面照原样弹一条）—— 平台差异在 [`slicer::open_default_app_settings`]
/// 那一侧说清（macOS 在访达里定位那份示例 + 把方法交给用户；Windows 开「打开方式」框）。
#[tauri::command(async)]
pub fn open_default_app_settings(app: AppHandle) -> Result<String, AppError> {
    traced("openDefaultAppSettings", |_| {
        let sample = app_settings_sample(&crate::fsx::paths::internal_root(&app)?)?;
        slicer::open_default_app_settings(&sample)
    })
}

/// 「自动化」授权被拒后的**反悔入口**：把用户送到系统设置 → 隐私与安全性 → 自动化
/// 那一页（macOS 拒过一次就永远不会再弹框，见 [`slicer::open_automation_settings`]）。
///
/// ★ 前端**只在 `PERMISSION_DENIED` 那条错之后**摆这颗按钮 —— 授权没被拒过，
///   这一页本来就不需要去（去了也是空的，反而让人迷糊）。
#[tauri::command(async)]
pub fn open_automation_settings() -> Result<(), AppError> {
    traced("openAutomationSettings", |_| {
        slicer::open_automation_settings()
    })
}

/// 那份示例 `.3mf` 的文件名。它会被用户看见（访达里选中、Windows 那个框里点名的就是它），
/// 所以名字得说得出自己是干嘛的。
const APP_SETTINGS_SAMPLE: &str = "打开方式示例.3mf";

/// 「改关联」用的把手文件：`<内部根>/open-with/打开方式示例.3mf`。
///
/// # 为什么是**一份空的假文件**，而不是用户下载过的那个模型
///
/// 作者 2026-10-16 拍：「能不能做一个假的 3MF 就是空的文件，**不要依赖那个有没有下载文件**」。
/// 两个平台的 UI 都只是"对一份文件发问"（判据是**扩展名**，内容一个字都不看），
/// 所以本机有没有下载过模型，跟这件事本来就不该有关系。
///
/// **留着不删**：访达里选中之后，用户可能过一会儿才按 ⌘I —— 那份文件得还在盘上。
///
/// 写盘走 [`crate::fsx::atomic::atomic_write`]（全仓唯一写口）。
fn app_settings_sample(internal_root: &std::path::Path) -> Result<std::path::PathBuf, AppError> {
    let file = internal_root.join("open-with").join(APP_SETTINGS_SAMPLE);
    if !file.is_file() {
        crate::fsx::atomic::atomic_write(&file, b"")?;
    }
    Ok(file)
}

/* ---------- 「复制后处理脚本」那一整条命令（前端不拼路径） ---------- */

/// 首页那颗「复制后处理脚本」现在能不能给、给了是什么（**那一条命令的唯一数据面**）。
///
/// # 两个概念分开（2026-10-10 作者裁定）
///
/// - **按钮常驻**：界面规则 —— 前端**不拿** `ready` 决定摆不摆按钮，只拿它显示
///   "现在能不能抄"（不能抄时把 `reason` 说出来，点了也不抄假的）；
/// - **命令能不能给**：两条**真实事实**说了算 —— 本程序自己的路径（`current_exe()`）
///   与预设真在本机。给不出来只报原因，**绝不编一条指不到东西的命令**。
///
/// # 为什么 exe 是本程序自己
///
/// 后处理不是别人的事：内核就在本仓库（`crates/postprocess`），这条命令由**本程序自己**
/// 跑 —— 一个可执行物两种角色：**带 `--Toml/--Gcode` 时是切片器的后处理钩子，不带参数就是
/// 界面**。这段路径没有第二种真值：开发态是
/// `target/debug/…`、装好了就是安装位置，只有 `current_exe()` 知道。前端**不许再写死一串**：
/// 写死一条 exe 路径拼出来的命令贴进切片器必然报 `Error code: 2`（实测）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostProcessCommandDto {
    /// 两个事实都成立才有命令
    pub ready: bool,
    /// `ready` 时 = 整条命令（**当前平台、当前实例、真实落点**现拼）；否则没有
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// `ready` 时 = `--Toml` 指的那份预设的**本机绝对路径**（给人看 / 给判据）；否则没有
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toml: Option<String>,
    /// 不能给时的一句人话（为什么 + 下一步做什么）；能给时没有
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 一段路径包成命令行参数：双引号是**两个平台的公共分母**（`cmd` 与 sh 都认它），
/// 空格 / 中文 / 括号在引号里原样活着。
///
/// 路径里的 `"` 本身要转义成 `\"` —— Windows 的文件名根本不许有它，
/// 所以那一支只可能在 macOS / Linux 上遇到（按 sh 的写法转义即可）。
fn quote_arg(raw: &str) -> String {
    format!("\"{}\"", raw.replace('"', "\\\""))
}

/// 整条后处理命令：`"<exe>" --Toml "<toml>" --Gcode`。
///
/// 形状与钩子那一侧的约定对齐（[`crate::args`]）：`--Toml` 后面必须是**本机绝对路径**
/// —— 切片器起钩子时的工作目录不是我们的数据根，相对落点在那里找不到文件。
/// 两段都从入参来，**没有写死的路径、没有平台分支**：macOS 用得就是 macOS 上那个
/// `current_exe()` 与 macOS 的落点，Windows 同理（同一份代码、各自的真值）。
fn post_process_command(exe: &std::path::Path, toml: &std::path::Path) -> String {
    format!(
        "{} --Toml {} --Gcode",
        quote_arg(&exe.display().to_string()),
        quote_arg(&toml.display().to_string())
    )
}

fn post_process_refused(reason: impl Into<String>) -> PostProcessCommandDto {
    PostProcessCommandDto {
        ready: false,
        command: None,
        toml: None,
        reason: Some(reason.into()),
    }
}

/// 组装那一条命令（**纯函数**：喂假 exe 与临时根就能判 —— 见下面的判据）。
///
/// 预设那一份的先后：
///
/// 1. `local_path` = 界面**点名**的那一份（相对用户根，右键某一行的「复制后处理脚本」）——
///    只认它；不在盘上就报原因，**不悄悄换成同机型版本的另一份**；
/// 2. 没点名时（首页 / 标题栏字标那一侧）：**本地那份**（用户工作副本，匹配口径在
///    [`local::local_copy_for`]）> 交付预设那份。
///
/// 两条路都**必须真在盘上**（相对落点 / 不存在的文件贴进切片器都是同一种事故）。
fn post_process_dto(
    exe: Option<&std::path::Path>,
    catalog: &crate::runtime::Catalog,
    internal_root: &std::path::Path,
    user_root: &std::path::Path,
    machine_id: &str,
    version_id: &str,
    local_path: Option<&str>,
) -> Result<PostProcessCommandDto, AppError> {
    let Some(exe) = exe else {
        return Ok(post_process_refused(
            "取不到本程序自己的路径（current_exe 失败），这一台上暂时拼不出命令",
        ));
    };

    /*
     * **点名的那一份优先**（2026-10-19）：右键某一行的意思是"把**我点的这一份**抄给我"。
     *
     * 从前这里只拿 (机型, 版本) 去反查 —— 同一组合下有几份副本时，
     * `local_copy_for` 会优先挑「正在使用」的那份 ⇒ 右键 `A1-fast.toml`，
     * 命令里的 `--Toml` 却是 `A1-fastv3.3 copy.toml`（作者实测）。
     * 一行本来就有自己的 `path`（相对用户根）⇒ 拿到它就**不猜**。
     *
     * 越界写法（绝对路径 / `..` / 指向根外的符号链接）由 [`crate::fsx::paths::resolve_in`]
     * 那三道闸拦下 —— 与读正文、编辑、应用同一道。
     */
    if let Some(rel) = local_path {
        let at = crate::fsx::paths::resolve_in(user_root, rel)?;
        if !at.is_file() {
            return Ok(post_process_refused(format!(
                "「{}」不在盘上了 —— 刷新一下列表再试",
                rel.rsplit('/').next().unwrap_or(rel)
            )));
        }
        return Ok(PostProcessCommandDto {
            ready: true,
            command: Some(post_process_command(exe, &at)),
            toml: Some(at.display().to_string()),
            reason: None,
        });
    }

    let at = match local::local_copy_for(internal_root, user_root, catalog, machine_id, version_id)?
    {
        /* 本地那份：扫出来时状态就已经是 Ok（能读 + TOML 语法过），绝对路径不是猜的 */
        Some(f) => user_root.join(&f.path),
        None => match catalog.file_of(machine_id, version_id) {
            None => {
                return Ok(post_process_refused(format!(
                    "目录里没有 {machine_id} / {version_id} 的预设文件 —— 这条命令没有可指的预设"
                )));
            }
            Some(f) => {
                let at = internal_root.join(&f.path);
                if !at.is_file() {
                    return Ok(post_process_refused(format!(
                        "「{}」还没下载到本机 —— 先点「下载并应用」，再复制这条命令",
                        f.file_name
                    )));
                }
                at
            }
        },
    };

    Ok(PostProcessCommandDto {
        ready: true,
        command: Some(post_process_command(exe, &at)),
        toml: Some(at.display().to_string()),
        reason: None,
    })
}

/// 「复制后处理脚本」要的**那一整条命令**（当前平台现拼）。
///
/// 前端点一下要一次、状态一变再要一次（投递面 / AppState 广播）—— **不缓存路径**：
/// 下载、应用、换份都可能把 `--Toml` 指的落点换掉。
///
/// `path`（可选）是**被点名的那一份**在用户根里的相对落点（`presets-local/…`）：
/// 预设页右键某一行时传它 —— 抄到的必须是**这一行**，不是同机型版本的另一份。
/// 首页 / 标题栏字标不传（它们指的是"当前使用的那一套"，由后端按归属挑）。
#[tauri::command]
pub async fn get_post_process_command(
    app: AppHandle,
    machine_id: String,
    version_id: String,
    path: Option<String>,
) -> Result<PostProcessCommandDto, AppError> {
    traced("getPostProcessCommand", |_| {
        let internal = crate::fsx::paths::internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let catalog = crate::runtime::load_released_catalog(&internal)?;
        let exe = std::env::current_exe().ok();
        post_process_dto(
            exe.as_deref(),
            &catalog,
            &internal,
            &user_root,
            &machine_id,
            &version_id,
            path.as_deref(),
        )
    })
}

/// **把一段文本写进系统剪贴板** —— 前端所有「复制」的唯一落地。
///
/// # 为什么不让前端自己写
///
/// macOS 的 WebView 只在**用户手势还活着**的上下文里放行 `navigator.clipboard`：
/// 「使用之后自动复制后处理脚本」那条链是从 AppState 广播里起的，手里没有手势
/// ⇒ 必被拒，而拒的时候抛的是 WebKit 那串英文原话（"The request is not allowed by
/// the user agent or the platform in the current context…"）—— 一句会给用户看的英文。
/// 写剪贴板本来就是系统的事，交给系统那一侧就没有这一层判定。
///
/// **同步命令**：Tauri 把同步命令放在主线程跑 —— macOS 那侧是 AppKit 的 NSPasteboard，
/// 不去别的线程试。写一段文本是微秒级，卡不住界面。
///
/// 失败时给的是**给日志看**的一句（界面照自己的文案表说「没写进剪贴板」，
/// 不把这句摆上去 —— 那是四个语言各说一遍的事，不归 Rust）。
#[tauri::command]
pub fn copy_text(text: String) -> Result<(), AppError> {
    traced("copyText", |_| {
        let mut board = arboard::Clipboard::new()
            .map_err(|e| AppError::internal("剪贴板用不了").with_detail(e.to_string()))?;
        board
            .set_text(text)
            .map_err(|e| AppError::internal("剪贴板没写进去").with_detail(e.to_string()))
    })
}

/// 原生窗口「真正从别处切回来」的事件名（前端 `src/api/index.ts` 的 `WINDOW_FOCUS_EVENT`）。
///
/// 拖动窗口时 WebView2 会给内容区发一串 `focus` 抖动，但原生窗口并没有失焦再获焦；
/// 只有 Tauri `WindowEvent::Focused(true)` 才代表 OS 级的「切走又切回」。
/// 前端据此重读盘，就不会「拖一下窗口又跑一遍检查」。
pub const WINDOW_FOCUS_EVENT: &str = "window://focus-gained";

/// 原生窗口焦点状态机：只有「先真失焦、再重新获焦」才算一次切回。
///
/// 首次拿到焦点（应用刚启动）不算切回，免得开窗就多跑一轮刷新；
/// 拖窗那类内容区 focus 抖动根本到不了这里。
#[derive(Default)]
pub struct WindowFocusGate {
    blurred: bool,
}

impl WindowFocusGate {
    /// 收到 `WindowEvent::Focused(focused)`；返回 `true` 表示这次该 emit 切回事件。
    pub fn on_focus(&mut self, focused: bool) -> bool {
        if !focused {
            self.blurred = true;
            return false;
        }
        if self.blurred {
            self.blurred = false;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_focus_gate_only_fires_after_a_real_blur() {
        let mut gate = WindowFocusGate::default();
        assert!(!gate.on_focus(true), "开窗首次获焦不算切回");
        assert!(!gate.on_focus(true), "重复获焦不算");
        assert!(!gate.on_focus(false), "失焦本身不发");
        assert!(gate.on_focus(true), "真失焦后再获焦才算切回");
        assert!(!gate.on_focus(true), "同一次切回只发一次");
    }

    #[test]
    fn calib_models_have_six_entries() {
        assert_eq!(MODEL_DEFS.len(), 6);
    }

    /// 界面发的五个 id 就是契约 —— 换名字要两处一起改，判据钉在这里
    /// （`z-ext` 是 2026-10-18 起 Z 板的第二版、`xy-ext` 是 2026-10-19 起 XY 板的第二版，
    /// 校准页那个「模型版本」选的就是它们）
    #[test]
    fn model_ids_match_the_pages() {
        let ids: Vec<&str> = MODEL_DEFS.iter().map(|(id, ..)| *id).collect();
        assert_eq!(
            ids,
            ["combined", "z", "z-ext", "xy", "xy-ext", "test-models"]
        );
    }

    #[test]
    fn size_text_only_for_real_bytes() {
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(284 * 1024), "284 KB");
        assert_eq!(size_text(3_250_000), "3.1 MB");
    }

    /// 「改关联」那份示例（2026-10-16 作者口径）：**空的、留着不删、再叫一次还是同一份**
    /// —— 它只是个把手，判据是扩展名，所以内容一个字都不需要有。
    #[test]
    fn the_app_settings_sample_is_an_empty_file_that_stays() {
        let root = tempfile::tempdir().expect("临时目录");
        let file = app_settings_sample(root.path()).expect("该落得下来");
        assert!(file.is_file(), "示例得真落盘：{}", file.display());
        assert_eq!(
            std::fs::metadata(&file).expect("读得到").len(),
            0,
            "它就得是空的"
        );
        assert_eq!(
            file.file_name().map(|s| s.to_string_lossy().into_owned()),
            Some(APP_SETTINGS_SAMPLE.to_string()),
            "名字是用户看得见的那一个"
        );
        /* 再叫一次：还是那一份（不换名、不重写、也不抛） */
        assert_eq!(
            app_settings_sample(root.path()).expect("第二次也该给"),
            file
        );
    }

    /* ---------- 「复制后处理脚本」那一整条命令（2026-10-10） ---------- */

    /// 真仓库的源 + 入库产物 → 真目录（与 `ipc::presets` 判据同一个输入）
    fn catalog() -> crate::runtime::Catalog {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        crate::runtime::Catalog::build_from_repo(&repo).expect("真目录构建不出来")
    }

    /// **命令由两段真值现拼**：形状固定（钩子那一侧的约定），空格 / 中文都包在引号里。
    ///
    /// 这条判据在**两个平台的 CI 上跑同一份期望** —— 命令形状与平台无关，
    /// 两段内容各来自当时的入参（macOS 给 macOS 的、Windows 给 Windows 的）。
    #[test]
    fn the_command_is_built_from_the_two_real_paths_and_survives_spaces() {
        let exe = std::path::Path::new("程序 目录/SupportEase");
        let toml = std::path::Path::new("本地 预设/A1 mini.toml");
        let cmd = post_process_command(exe, toml);
        assert_eq!(
            cmd, "\"程序 目录/SupportEase\" --Toml \"本地 预设/A1 mini.toml\" --Gcode",
            "两段都包双引号（空格 / 中文能扛），参数只有 --Toml / --Gcode"
        );
        assert_eq!(cmd.matches("--Toml").count(), 1, "只有一处 --Toml：{cmd}");
        assert!(cmd.ends_with(" --Gcode"), "收尾固定：{cmd}");
    }

    /// 路径里真出现 `"` 时要**转义留着**，不能截断成半条命令
    /// （Windows 的文件名不许有 `"`，这一支只可能在 macOS / Linux 上遇到）
    #[test]
    fn a_quote_inside_a_path_is_escaped() {
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
    }

    /// 拿不到本程序自己是 **reason**，不是一条编出来的命令
    #[test]
    fn without_an_exe_the_answer_is_a_reason_not_a_fake_command() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let dto = post_process_dto(
            None,
            &catalog,
            internal.path(),
            user.path(),
            "A1_MINI",
            "FASTV3.3",
            None,
        )
        .unwrap();
        assert!(!dto.ready);
        assert!(dto.command.is_none() && dto.toml.is_none(), "不编路径");
        assert!(
            dto.reason.unwrap_or_default().contains("本程序自己"),
            "原因要说清是 exe 拿不到"
        );
    }

    /// **预设不在本机 ⇒ 只报原因**（把是哪一份带出来），还是不给命令 ——
    /// 这正是"按钮常驻、命令不许假"的那一半
    #[test]
    fn a_preset_that_is_not_on_disk_gets_a_reason_not_a_command() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");
        // 取目录里任意一份：这条判据要的是「不在盘上时说得清是哪一份」，与它叫什么无关
        let sample = catalog
            .files
            .iter()
            .find(|f| f.kind == crate::runtime::catalog::kind::PRESET)
            .expect("交付目录里至少一份预设");
        let dto = post_process_dto(
            Some(exe),
            &catalog,
            internal.path(),
            user.path(),
            &sample.machine_id,
            &sample.version_id,
            None,
        )
        .unwrap();
        assert!(!dto.ready, "新数据根里还没有这一份");
        assert!(
            dto.command.is_none() && dto.toml.is_none(),
            "不给命令、不编路径"
        );
        let reason = dto.reason.expect("要有原因");
        assert!(
            reason.contains(&sample.file_name),
            "原因要把是哪一份说出来（{}）：{reason}",
            sample.file_name
        );
    }

    /// 云端那份**真在盘上** ⇒ 命令指它；`toml` 就是 catalog 落点的绝对路径
    /// （内部根 + `path`，前端不拼任何一段）
    #[test]
    fn the_command_points_at_the_real_file_on_the_internal_root() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");

        // 取目录里任意一份：验「命令指的就是 catalog 落点」，不点名某一份
        let f = catalog
            .files
            .iter()
            .find(|f| f.kind == crate::runtime::catalog::kind::PRESET)
            .expect("交付目录里至少一份预设");
        let at = internal.path().join(&f.path);
        crate::fsx::atomic::atomic_write(&at, b"# machine: A1_MINI\n[toolhead]\n").unwrap();

        let dto = post_process_dto(
            Some(exe),
            &catalog,
            internal.path(),
            user.path(),
            &f.machine_id,
            &f.version_id,
            None,
        )
        .unwrap();
        assert!(dto.ready);
        assert!(dto.reason.is_none(), "能给了就不该有拒绝原因");
        let toml = dto.toml.expect("ready 就该有 toml");
        assert_eq!(toml, at.display().to_string());
        let command = dto.command.expect("ready 就该有命令");
        assert!(
            command.contains(&toml),
            "命令里的 --Toml 就是那一份：{command}"
        );
    }

    /// **本地那份优先**：用户副本存在时命令指它 —— 与校准页读的是同一份
    /// （匹配口径共用 `local::local_copy_for`），云端那份在不在盘上都不换
    #[test]
    fn the_users_own_copy_wins_over_the_official_file() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");

        /* 云端那份也在盘上：顺序不影响结果，用户操作的那份优先。
        取目录里任意一份，本地副本按同一把钥匙命名 —— 不写死机型 / 版本。 */
        let f = catalog
            .files
            .iter()
            .find(|f| f.kind == crate::runtime::catalog::kind::PRESET)
            .expect("交付目录里至少一份预设");
        crate::fsx::atomic::atomic_write(&internal.path().join(&f.path), b"[toolhead]\n").unwrap();

        let local = format!(
            "# machine: {}\n# variant: {}\n[toolhead]\noffset_x = -0.9\n",
            f.machine_id,
            f.version_id.to_lowercase()
        );
        let local_at = user.path().join(format!("presets-local/{}", f.file_name));
        crate::fsx::atomic::atomic_write(&local_at, local.as_bytes()).unwrap();

        let dto = post_process_dto(
            Some(exe),
            &catalog,
            internal.path(),
            user.path(),
            &f.machine_id,
            &f.version_id,
            None,
        )
        .unwrap();
        assert!(dto.ready);
        assert_eq!(
            dto.toml.expect("ready 就该有 toml"),
            local_at.display().to_string(),
            "指本地那份（presets-local/…），不是交付预设那份"
        );
    }

    /// 目录里根本没有这个组合 ⇒ 原因说清"没有登记"，同样不给命令
    #[test]
    fn a_combo_the_catalog_does_not_know_says_so() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");
        let dto = post_process_dto(
            Some(exe),
            &catalog,
            internal.path(),
            user.path(),
            "NOPE",
            "NOPE",
            None,
        )
        .unwrap();
        assert!(!dto.ready);
        assert!(dto.command.is_none());
        assert!(
            dto.reason.unwrap_or_default().contains("NOPE"),
            "原因要把是哪个组合带出来"
        );
    }

    /// **点名的那一份就是命令指的那一份**（2026-10-19 作者实测的那个 bug）：
    /// 同一机型 / 版本下有两份副本、底账正用着其中一份 ⇒ 右键**另一份**时，
    /// `--Toml` 必须是**被点的那一份**，不能是"正在使用"的那份。
    #[test]
    fn the_named_file_wins_over_the_one_in_use() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");

        let in_use = "presets-local/A1_MINI-fastv3.3.toml";
        let pointed = "presets-local/A1_MINI-fastv3.3 copy.toml";
        let head = "# machine: A1_MINI\n# variant: fastv3.3\n[toolhead]\n";
        crate::fsx::atomic::atomic_write(&user.path().join(in_use), head.as_bytes()).unwrap();
        let pointed_at = user.path().join(pointed);
        crate::fsx::atomic::atomic_write(&pointed_at, head.as_bytes()).unwrap();
        /* 底账正用着第一份 —— 老实现会跟着底账走 */
        crate::runtime::app_state::set_active_local(internal.path(), in_use, "sha", None).unwrap();

        let dto = post_process_dto(
            Some(exe),
            &catalog,
            internal.path(),
            user.path(),
            "A1_MINI",
            "FASTV3.3",
            Some(pointed),
        )
        .unwrap();
        assert!(dto.ready, "点名的那份在盘上，就该给命令");
        assert_eq!(
            dto.toml.expect("ready 就该有 toml"),
            pointed_at.display().to_string(),
            "抄的是被点的那一行，不是正在使用的那一份"
        );
    }

    /// 点名的那份**不在盘上** ⇒ 报原因，**不悄悄换成同机型版本的另一份**
    #[test]
    fn a_named_file_that_is_gone_is_refused_not_replaced() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");

        let other = "presets-local/A1_MINI-fastv3.3.toml";
        crate::fsx::atomic::atomic_write(
            &user.path().join(other),
            b"# machine: A1_MINI\n# variant: fastv3.3\n",
        )
        .unwrap();

        let dto = post_process_dto(
            Some(exe),
            &catalog,
            internal.path(),
            user.path(),
            "A1_MINI",
            "FASTV3.3",
            Some("presets-local/gone.toml"),
        )
        .unwrap();
        assert!(!dto.ready, "点名的那份不在了就不给命令");
        assert!(dto.command.is_none() && dto.toml.is_none());
        let reason = dto.reason.expect("要有原因");
        assert!(reason.contains("gone.toml"), "原因要说清是哪一份：{reason}");
    }

    /// 越过用户根的写法（`..` / 绝对路径）一律拒 —— 与读正文、编辑同一道闸
    #[test]
    fn a_named_path_escaping_the_user_root_is_an_error() {
        let catalog = catalog();
        let internal = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let exe = std::path::Path::new("dev/mkp-support-ease");

        for bad in ["../../etc/passwd", "/etc/passwd"] {
            let outcome = post_process_dto(
                Some(exe),
                &catalog,
                internal.path(),
                user.path(),
                "A1_MINI",
                "FASTV3.3",
                Some(bad),
            );
            assert!(outcome.is_err(), "越界路径要报错：{bad}");
        }
    }
}
