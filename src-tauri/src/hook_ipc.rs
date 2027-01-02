//! 钩子 ↔ 界面 的那条通道（一行一个 JSON，走 127.0.0.1）。
//!
//! # 为什么要有它
//!
//! 切片器调我们的方式是「起一个子进程，**等它退出**，看退出码」。所以窗口**不能住在钩子
//! 进程里**：那样"跑完不自动关"就等于"切片器一直卡着"，"下次复用同一扇窗"更是做不到
//! （下一次是**新的**子进程）。把窗口搬进界面那个常驻进程之后三件事同时成立：
//!
//! ```text
//! 钩子进程（跑完就退，切片器继续）              界面进程（常驻：留着、下次复用）
//!   connect(127.0.0.1:<port>) ────────────►  LoopbackListener::bind（bind 即单实例）
//!   写 {"kind":"hello",…}\n
//!   写 {"kind":"progress",…}\n
//!   写 {"kind":"finished",…}\n
//!   ◄──────────────────────────────────────  写 {"kind":"cancel"}\n
//!   ◄──────────────────────────────────────  写 {"kind":"answer","keep":true}\n
//!   退出（带退出码）                            窗口留着显示结果，等下一次切片
//! ```
//!
//! 窗口留着、下次复用 —— **只有两个进程才同时做得到**这两件与"钩子跑完立刻退"。
//!
//! # 传输层**刻意换掉**了（与原口径唯一不同的地方）
//!
//! 原口径用 Unix domain socket，但它自己的 Windows 分支是**占位实现**（`connect` / `bind`
//! 恒返回 `Unsupported`，边界登记在它仓库的 `docs/handoff-windows-round.md`）。Windows 是
//! 我们的主场，所以这里用 `std::net` 的 **TCP + 一行一个 JSON**：同样零新依赖，同样四条纪律：
//!
//! 1. **`bind` 成功就是唯一那扇窗**（单实例不用锁文件）；已经有人在做显示时，钩子只 connect；
//! 2. **连不上就自己起一个**（无参数的界面进程），每 25ms 重试、最多等 [`SPAWN_WAIT`]；
//!    等不到就**当作这次没有界面**，照旧立刻开工；
//! 3. **写不出去就放弃这条通道**：本模块**没有任何 `?` 会传播到钩子的主流程**（产物优先于界面）；
//! 4. **`kind` 是稳定串**（`hello` / `progress` / `question` / `finished` / `cancel` / `answer`）
//!    —— 与内核 `Step::id()` 同一个理由：改个枚举名就静默失配，而失配的表现是"界面不动了"。
//!
//! 端点文件：`<内部根>/run/hook.port`（一行端口号）。钩子侧没有 `AppHandle`，根由
//! [`crate::fsx::paths::internal_root_headless`] 算出来（与界面侧同一个标识符，判据钉着）。
//!
//! # 一条连接 = 一次任务，一条连接只许一个读者
//!
//! 界面侧来一条连接就换一次"当前那一趟"（见 [`crate::hook_ui`]），连接断开 = 钩子退出了。
//! 钩子侧只有**一个读线程**：它把 `cancel` 直接接到取消线上（这样"按停止"能打断
//! "等你回答"那个等待），把 `answer` 转给等在 [`Client::ask`] 上的那个人。

use std::io::{BufRead, BufReader, Write};
// loopback 通道住在 `runtime::net::loopback`（判据 ①：网络字节只许住那一处）——
// 这里只拿两个包装类型，不直接碰 `std::net`。
use crate::runtime::net::loopback::{LoopbackListener, LoopbackStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use postprocess::diag::CancelToken;

/// 端点文件（相对内部根）。
pub const PORT_FILE: &str = "run/hook.port";

/// 连不上界面时，自己起一个并等它把端点挂出来 —— 上限。
///
/// ★★ 2026-11-18 真机（作者截图 + 钩子日志 `W_CALIB_MODE_001`，2026-11-18T12:18）：
/// 原来是 **1500ms**（原口径同值），而绿色版**冷启动实测要 1.05s** —— 空载时刚够，
/// Bambu 正在切片、机器一忙就超一两百毫秒。于是"界面正在启动"被判成"没有界面"，
/// 校准件那一问**永远问不到人**，最后只看到 Bambu 那句 `Error code: 1`。
/// 用户的期望是"软件没开也要自己起来"，那就得真的等它起来 —— 15 秒足够冷启动
/// （实测 1.05s，留一个数量级的余量）。
///
/// 代价只在"界面真的起不来"时才付：已经开着的那扇窗，第一次探测就连上了（毫秒级）。
pub const SPAWN_WAIT: Duration = Duration::from_secs(15);

/// 等用户答一句的上限（原口径 180s；我们问的只有"机型不匹配还跑不跑"）。
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);
/// 等界面露面的宽限期（见 [`Client::ask`] 里那段两段倒计时）。
/// 起间：钩子第一次连不上就会把界面拉起来（[`SPAWN_WAIT`]），而那扇窗要冷启动 webview
/// 再去订阅事件 —— 这一段时间里"没人答"是正常的，不该算进取用时限。
pub const ANSWER_GRACE: Duration = Duration::from_secs(8);
/// 宽限期过后，等用户真正作答的上限（8 + 112 = 整 120 秒，与界面倒计时的「两分钟」一致）
pub const ANSWER_STAKE: Duration = Duration::from_secs(112);

/// 每次 connect 的短超时：只是"探一探有没有人在听"，不该卡住。
const CONNECT_PROBE: Duration = Duration::from_millis(200);

/// 连上新拉起的界面之后，**等它把前端挂上**再发消息的静默期。
///
/// 2026-11-18 实测（作者截图那次）：钩子 0.49s 就连上了端口，界面那侧直到 **32.0s**
/// 才读第一份快照 —— 中间发出去的 `Hello` / 问句全落在"端点已挂、事件还没订阅"那条缝里，
/// 表现就是"窗口拉起来了，里面是首页，什么也没问"。1.6 秒覆盖冷启动那一段（实测 1.0~1.2s）。
const UI_SETTLE: Duration = Duration::from_millis(1600);

/// 问句**重推**的间隔（见 [`Client::ask_answer`] 里那段）。
///
/// 界面那侧把问句存进状态是幂等的（同一问再收到一遍 = 还是这一问），所以重推只是保险：
/// 冷启动的窗在第一问落进缝里之后，2 秒内一定能看见第二问。
const QUESTION_REPUSH: Duration = Duration::from_secs(2);

/* ---------- 消息 ---------- */

/// 一条进度（推给界面，也留在界面那份快照里）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressPayload {
    /// 阶段 id（内核的稳定标识：`input` / `pass1` …）—— 中文名归界面
    pub step: String,
    /// 步内比例 `0.0..=1.0`；`None` = 这一步此刻给不出比例
    pub fraction_in_step: Option<f32>,
    pub message: String,
}

/// 要用户回答的一个问题（目前只有"机型不匹配还跑不跑"）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionPayload {
    /// 问题种类（界面按它决定给什么按钮）：`machine-mismatch` = 继续 / 停下
    ///
    /// ★★ **字段名不许叫 `kind`**（2026-10-17 真机事故）：`FromHook` 的枚举标签就是
    /// `kind`（`#[serde(tag = "kind")]`），payload 再来一个同名字段，线上就成了
    /// `{"kind":"question","kind":"machine-mismatch",…}` —— 解析直接报
    /// `duplicate field 'kind'`，读循环按"认不出的行"把它丢掉，钩子那边却一直在等答复
    /// （界面上什么都没有，两分钟后被判成"不跑"）。判据见
    /// `tests::every_message_survives_the_wire`。
    pub question_kind: String,
    pub text: String,
    /// **没人作答时，什么时候自动按"不跑"收场**（unix 毫秒；`0` = 这一问不会自己超时）。
    ///
    /// 界面拿它显示倒计时（「1 分 52 秒后自动终止」）—— 作者 2026-10-17：
    /// 「文案里面出现自动停止的倒计时」。给的是**绝对时刻**而不是"还剩多少秒"：
    /// 界面是后来才画出来的（甚至补推过一次），按剩余秒数会在补推时重新从头数。
    pub deadline_unix_ms: u64,
    /// **可选答项**（2026-10-17 泛化：一问多答，不再只有"继续 / 停下"）。
    ///
    /// 空表 = 这一问只有默认那两颗按钮（机型那一问就是）；非空 = 界面照这张表画按钮，
    /// 点哪一颗就回哪个 `id`。文案由这里给（而不是界面按 id 猜），钩子才知道每个选项
    /// 对管线意味着什么。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<QuestionChoice>,
    /// **挪塔那一问附带的画布几何**（2026-10-18）：界面照它画俯视图
    /// （原塔位置 / 自动摆放位置 / 坐标），别的问没有 ⇒ `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geo: Option<RelocateGeoPayload>,
    /// **要用户现场填的一组数值**（2026-11-11，调试模式那一问）。
    ///
    /// 空表 = 这一问只有按钮；非空 = 界面上除了按钮还要画这些输入框，
    /// 答复时把改后的值一并带回来（见 `ToHook::Answer::values`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<QuestionField>,
    /// **无稀疏层碰撞那一问的图示几何**（独立于旧 `geo`；别的问没有 ⇒ `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<CompactTowerQuestionPayload>,
}

/// 无稀疏层碰撞问句的几何（与原版 `RelocateGeoPayload` 分开，不共享语义）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTowerQuestionPayload {
    pub collision: postprocess::postproc::compact_tower::CompactTowerCollisionFacts,
    pub candidate: Option<[f64; 2]>,
    pub current: [f64; 2],
}

/// 一问里的一个数值输入框（见 [`QuestionPayload::fields`]）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionField {
    /// 钩子按它读回填好的值
    pub key: String,
    pub label: String,
    /// `mm` / `mm/min` / 空
    #[serde(default)]
    pub unit: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub step: f64,
}

/// 一问的答复（2026-11-11）：选中的选项 + 现场填的那组数值。
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// 答的是哪一问（界面上那一屏可能已经过期）
    pub kind: String,
    pub id: String,
    /// 只有带 `fields` 的那几问才有内容
    pub values: std::collections::HashMap<String, f64>,
}

/// 挪塔那一问的**画布几何 + 坐标**（机器坐标，mm；坐标不取整 —— 作者原话
/// 「可以显示坐标，不用整数也可以的」）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelocateGeoPayload {
    /// 碰撞那一整套事实（模型框 / 塔框 / 可打印区 / 冲突点 / 建议箭头）——
    /// 与报告页俯视图**同一份**结构，界面复用同一个画布。
    pub collision: Option<postprocess::postproc::disk::collision::CollisionFacts>,
    /// 自动摆塔算出来的塔**左下角**；`None` = 板子摆不下（那就没有这一问）
    pub candidate: Option<[f64; 2]>,
    /// 现在塔的左下角（`wiper_x` / `wiper_y`）
    pub current: [f64; 2],
    /// 统一擦料塔事务记录（压缩/非压缩单一记录，界面按它画图与说明）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub txn: Option<postprocess::postproc::tower_txn::TowerTxnRecord>,
}

/* ---------- 问句的稳定串（钩子与界面两边都认这几个字面量） ---------- */

/// 机型与预设对不上（两个默认选项：继续 / 终止）
pub const QKIND_MACHINE_MISMATCH: &str = "machine-mismatch";
/// 这是一份校准件：先打印再校准 / 直接校准
pub const QKIND_CALIBRATION_MODE: &str = "calibration-mode";
/// 校准 3MF 里这一盘不是校准模型：按普通模型继续 / 停下
pub const QKIND_CALIBRATION_NOT_A_MODEL: &str = "calibration-not-a-model";
/// 模型与擦料塔相撞：自动把塔挪到不撞的位置 / 自己去挪模型（2026-10-18）
pub const QKIND_TOWER_RELOCATION: &str = "tower-relocation";
/// 无稀疏层压缩后的擦料塔撞了：自动挪塔 / 自己去挪模型（独立问句类型）。
pub const QKIND_NO_SPARSE_TOWER: &str = "no-sparse-tower";
/// 耗材情形提醒（2026-12-09）：多槽或筏层界面材料与主体不同，停下 / 强制继续。
pub const QKIND_MATERIAL_NOTICE: &str = "material-notice";
/// 支撑设置提醒（2027-01-02）：切片头里的支撑设置和当前涂胶模式对不上，停下 / 强制继续。
pub const QKIND_SUPPORT_NOTICE: &str = "support-notice";
/// 多耗材塔样式提醒（2027-01-02）：用了多种不同耗材且当前是十字塔，建议改切片器式塔。
pub const QKIND_TOWER_STYLE_NOTICE: &str = "tower-style-notice";
/// 调试那一问（2026-11-11）：开跑前选「这一趟测哪些动作」。
pub const QKIND_DEBUG_PLAN: &str = "debug-plan";
/// V6 粗略校准板：是否顺便做一次 Z 偏移校准（二选一）。
pub const QKIND_V6_Z_CALIBRATION: &str = "v6-z-calibration";
/// 调试：只测落笔
pub const CHOICE_DEBUG_MOUNT: &str = "debug-mount";
/// 调试：只测收笔
pub const CHOICE_DEBUG_UNMOUNT: &str = "debug-unmount";
/// 调试：两个都测
pub const CHOICE_DEBUG_BOTH: &str = "debug-both";

/// 机型那一问：继续（`keep = true`）
pub const CHOICE_KEEP: &str = "keep";
/// 任一问：停下 / 终止（**超时也回这个**）
pub const CHOICE_STOP: &str = "stop";
/// 挪塔那一问：自动把塔挪到算出来的那个位置（**只改这一趟**）
pub const CHOICE_RELOCATE: &str = "relocate";
/// 挪塔那一问：塔不动，用户自己回切片器挪模型 ⇒ 这一趟停下（与超时同一条）
pub const CHOICE_MODEL: &str = "model";
/// 校准那一问：先打印，再校准（模型原样跑）
pub const CHOICE_CALIB_PRINT: &str = "print";
/// 校准那一问：直接校准（去掉打印件，只留校准路径）
pub const CHOICE_CALIB_DIRECT: &str = "direct";
/// V6 粗略校准二选一：顺便测 Z 偏移 / 仅粗略 XY 校准（不测 Z）。
pub const CHOICE_V6_Z_WITH: &str = "with-z";
pub const CHOICE_V6_Z_XY_ONLY: &str = "xy-only";
/// 非校准模型那一问：按普通模型继续这一趟（只改本趟，不改偏好）
pub const CHOICE_FORCE_PRINT: &str = "force-print";

/// 问句里的一颗按钮。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionChoice {
    /// 回写给钩子的那个 id（`stop` / `keep` / `print` / `direct` …）—— 钩子按它分派
    pub id: String,
    /// 按钮上的字
    pub label: String,
    /// 一行补充说明（后果 / 何时选它）；`None` = 不写
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// 视觉强调：`true` = 主按钮（accent）
    #[serde(default)]
    pub accent: bool,
}

/// **开场那几个事实**（界面左栏那张表：这份 G-code 是哪台机、什么耗材、多大、喷嘴多粗）。
///
/// 只给界面看 —— 内核不知道有这张表，它是 [`crate::hook`] 从 IR 与输入正文里取的。
/// 一开场就报一条：不然用户对着一个光秃秃的进度条等十几秒，连"它在处理哪一份"都看不出来。
///
/// ★ 只报**开跑那一刻就确定**的那几格。总层数（pass1 才刮出来）与擦料塔类型
///   （support 步的判据才定）不在这一条里 —— 编一个出来比空着糟。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactsPayload {
    /// G-code 自报的机型（`; printer_model` 那一档 —— 与预设那份比过的那一个）
    pub gcode_machine: String,
    /// 预设那份的机型（维度与打印边界都按它算）
    pub preset_machine: String,
    /// 生效耗材类型（实际用槽的那一份，`PLA` / `PETG` …）
    pub filament_type: String,
    /// 耗材事实（每槽材料 / 实际用槽 / 界面槽 / 提醒档位），与归档同源。
    #[serde(default)]
    pub material_facts: postprocess::postproc::material_facts::MaterialFacts,
    /// 支撑设置事实（顶部接触面层数 / 顶部 Z 距离 / 顶部接触面线距 / 提醒档位）。
    #[serde(default)]
    pub support_settings: postprocess::postproc::support_facts::SupportSettingsFacts,
    /// 输入 G-code 的字节数
    pub file_size_bytes: u64,
    /// 喷嘴直径（mm）
    pub nozzle_diameter: f64,
    /// 层高（mm）—— 取常规层高那一档（原口径那张表摆的就是「喷嘴直径 / 层高」）
    pub layer_height: f64,
    /// 涂胶速度（mm/s）——「切片与预估」那一格（跑着的时候就摆）。
    ///
    /// 换算（`toolhead.max_speed` 是 mm/min）与归档 `glueSpeed` 同一条：
    /// [`crate::archive::glue_speed_of`]。旧版钩子没报这一格 ⇒ `None`（界面不摆）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glue_speed: Option<f64>,
    /// 切片软件（预设里那个名字，如 `"BambuStudio"`）——
    /// **带版本号的完整串**要等跑完（`stats.slicer_version`，见 [`ResultFacts::slicer`]）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slicer: Option<String>,
    /// **切片器自报的预估总时长**（秒）—— G-code 头 `; total estimated time: 3h 22m 55s`
    /// 那一行（`postprocess::postproc::printtime::slicer_estimated_seconds`）。
    ///
    /// 「切片与预估」栏的「预估打印时间」用它（跑着的时候就摆）；跑完之后那一格换成
    /// 内核自己重算的（[`ResultFacts::print_time_seconds`]，含后增设）—— 两个数不一样正常。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slicer_print_time_seconds: Option<f64>,
    /// **点位测试那一趟的动作参数**（正常那一趟是 `None`）。
    ///
    /// 开跑前那一屏的「说明」页要摆的就是它（驻点 / 落笔 / 收笔 / 速度 / 测哪些）；
    /// 从前这份只在跑完的 [`ResultFacts::debug`] 里，开跑前只能看问句那一行概要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug: Option<postprocess::ir::types::DebugIr>,
    /// 这一趟 `--Toml` 指的预设落点（给界面「长按结果 hero 满格 → 打开这一份预设的修改参数」）：
    /// 落在用户根下时是相对用户根的路径（`presets-local/…`，与本地预设表同一个键）；
    /// 否则是绝对路径。旧钩子 / 开发台预览没有这一格。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_path: Option<String>,
}

/// 那一趟的结论（成功 / 失败 / 取消都走这一条）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishedPayload {
    pub ok: bool,
    /// 用户按了停止（或 Ctrl-C）—— 不是"失败"，界面说法不一样
    pub cancelled: bool,
    /// **原因**（人话）。稳定错误码已经剥到 [`Self::code`] 里（见 `hook::describe`）
    pub message: String,
    /// 稳定错误码（`E_*_NNN`，报问题时带上它）；取消与没有码的几句是 `None`
    pub code: Option<String>,
    /// 失败/停止原因的文案键与参数 —— 让界面进程按自己当前语言重说这一句
    /// （钩子进程可能是切片器拉起来的，语言/进程状态可能与常驻界面不同）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_key: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reason_params: Vec<(String, String)>,
    /// 停在哪一阶段（内核的阶段 id）；还没出过进度时是 `None`
    pub stage: Option<String>,
    /// 给切片器的退出码
    pub exit_code: u8,
    pub elapsed_ms: u64,
    /// 产物落点（成功时就是输入那一份 —— 原地覆盖）
    pub output: Option<String>,
    /// 警告的**句子**（这一趟的语言）—— 模态框当场就摆，跨进程不传键。
    ///
    /// 归档那一面存的是键 + 参数（`archive::Meta::warning_refs`）：记录要活过语言
    /// 切换，这条消息不用 —— 它就是"眼前这一趟"。
    pub warnings: Vec<String>,
    /// **结果读数**（界面上「结果」几扇要摆的那几格：指标条 + 擦料与胶水消耗）。
    ///
    /// 只有 `ok: true` 那一趟才带：失败 / 取消时内核还没把这几格算出来
    /// （它们住在 `ProcessResult` 里，见 `hook::result_facts`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<ResultFacts>,
    /// 校准件那一趟选了哪种跑法：`print` = 先打印再校准（模型原样）/ `direct` = 直接校准
    /// （去掉打印件）。不是校准件 = `None`。
    ///
    /// 两种**都是成功**，界面同一个成功屏，只有那一句结论按它分文案；报告用同一个键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calib_choice: Option<String>,
    /// **这一趟挪过塔的记录**（2026-11-04）。
    ///
    /// 界面「后处理屏」拿它摆「现在 / 挪后」两幅俯视图 + 挪动距离 —— 从前只有
    /// `Ask` 档那张问句卡带几何，`Auto` 档（"开"）不弹问句，于是**用户看不到塔被挪了**。
    /// 作者 2026-11-04：「如果我开了自动的话，它也得把那个塔的移动的显示出来呀」。
    ///
    /// ★ 与归档那份 `Meta.relocation` **同一个结构体**（[`crate::archive::RelocationRecord`]）：
    ///   界面与报告页说的是同一笔账，不许两边各造一份。没挪过塔 = `null` ⇒ 那一块不摆。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relocation: Option<crate::archive::RelocationRecord>,
    /// **碰撞那一趟的画布几何**（2026-11-04）。
    ///
    /// 失败那屏的「说明」页要把上面那张红卡换成"现在 / 挪后"两幅俯视图 ——
    /// 画那两幅图要的是塔框、模型框、可打印区这一整套，与问句那张卡**同一份结构**
    /// （`RelocateGeoPayload`）。从前只有问句带它，撞停那一趟界面手上什么都没有。
    ///
    /// ★ 不是撞塔的失败 / 成功的趟 ⇒ `null`，与从前一字不差。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geo: Option<RelocateGeoPayload>,
    /// **越界那一趟的俯视几何**（2026-11-19）：允许范围 + 每块模型的轮廓与建议位移。
    ///
    /// 结果屏新增的「说明」页拿它画"超出范围那块标红 + 每块一支箭头"那张图 ——
    /// 与归档那份 [`crate::archive::BoundaryRecord`] **同一个结构**（同一份事实，
    /// 不各算一份）。别的失败 / 成功 = `null` ⇒ 那一页不摆。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary: Option<crate::archive::BoundaryRecord>,
    /// **无稀疏层这一趟的记录**（成功 / 失败都带；开关关着 / 没走到 = `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_sparse_tower: Option<postprocess::postproc::compact_tower::CompactTowerRecord>,
    /// **统一擦料塔事务记录**（压缩/非压缩碰撞、挪塔、复检）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tower_txn: Option<postprocess::postproc::tower_txn::TowerTxnRecord>,
    /// **校准档表命中提示**（2026-12-24）：本次认档命中的是哪一份档表、是不是最新。
    /// 命中历史档表（旧 3MF）时前端在后处理模态框提示「校准件较旧、建议重新从云端获取」；
    /// 普通模型 / 命中最新档表 = `None`（旧行为一字不差）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calib_table_notice: Option<CalibTableNotice>,
}

/// 校准档表命中提示（与前端 `contract.ts` 的 `CalibTableNotice` 逐键对齐）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibTableNotice {
    /// 命中那份档表的取回日期时间标签；出厂份为 `None`。
    pub matched_date_label: Option<String>,
    /// 命中那份档表的 sha256。
    pub matched_sha256: String,
    /// 命中的是不是最新 OTA 档表（`false` ⇒ 提示校准件较旧）。
    pub is_latest: bool,
}

/// **结果读数** —— 成功那一趟的几格读数（界面「结果 · 成功」要摆的）。
///
/// 值与报告页那份同源：`_meta.json` 的 `detail.glue` / `detail.slicer` 就住在这里
/// （IR 终态 + pass1 统计 + 打印时间）。**这里只搬，不新算** ——
/// 唯一的变换是涂胶速度那次 mm/min → mm/s（[`crate::archive::glue_speed_of`]）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultFacts {
    /// 笔偏移 X / Y / Z（mm）—— 预设里那一组（`ir.toolhead.x_offset` …）
    pub pen_x: f64,
    pub pen_y: f64,
    pub pen_z: f64,
    /// 涂胶速度（mm/s）
    pub glue_speed: f64,
    /// 预估打印秒数。**延后估算那一趟这里是 `None`** —— 补算完由界面那条事件
    /// （`hook_ui::PRINT_TIME_EVENT`）再补回来，钩子不等它（切片器在等退出码）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print_time_seconds: Option<f64>,
    /// 总耗材（g，切片器头部总耗材 + 本次 MKP 擦料塔挤出）—— 结果屏「预估打印时间 / 耗材」
    /// 那一格斜杠后面的克数，与报告「结论」的「总耗材」同一个数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filament_total_grams: Option<f64>,
    /// 涂胶总长（mm）—— 报告页「涂胶」那一组的头一格（同一口径，不换算成体积）
    pub glue_length_mm: f64,
    /// 切片软件（`"BambuStudio 02.06.01.55"` —— pass1 从输入头行刮到的完整串）
    pub slicer: String,
    /// 层厚的**最小 / 最大**（mm）—— 两个一样 = 固定层高；缺 = 层数太少量不出来，
    /// 界面退回开场事实里切片器标称的那个 `layerHeight`。
    ///
    /// ★ 为什么跑完才知道：可变层高（自适应）在输入头里只写一个标称值（`; layer_height = 0.2`），
    /// 真正的层厚要数 `; Z_HEIGHT:` 才看得出来 —— 那是 pass1 的活。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer_height_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer_height_max: Option<f64>,
    /// **调试那一趟的动作参数**（2026-11-12 作者：「把那些对应的坐标也显示出来」）。
    ///
    /// 结果页要摆的正是问句里那行概要（驻点 / 落笔 / 收笔 / 速度）——
    /// 从前只有问句带它，跑完那一屏就只剩机型与耗材，用户回头看记录时不知道这一趟
    /// 到底跑去了哪几个坐标。正常那一趟是 `null`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug: Option<postprocess::ir::types::DebugIr>,
    /// **这一趟开着热床预涂胶**：产物里插了涂胶块，打印时那支笔会真的在板面上走一圈。
    ///
    /// 界面据此在结果屏上先摆一句"盯住开头涂胶那一段"—— 涂胶那一段没人看着就可能
    /// 划伤打印板，那不归文件管，只能由人当场叫停。
    ///
    /// 判据与内核插块的条件同源：`ir.prefs.bed_glue_enabled` 且这一盘**不是校准件**
    /// （`apply_bed_glue` 对校准件直接返回，什么都不插）。
    #[serde(default)]
    pub bed_glue: bool,
    /// **本次校准的排列/偏移调整说明**（2026-12-27）：矩形涂胶盘（`xoffset-rect`）
    /// 命中后带上「中间对齐、每列偏移多少」，界面在结果模态框里显示按什么步距调整。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calib_adjust: Option<CalibAdjustNotice>,
}

/// 校准排列调整说明（与前端 `contract.ts` 的 `CalibAdjustNotice` 逐键对齐）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibAdjustNotice {
    /// 目前只有 `"rectGlue"`（第 7 盘矩形涂胶）。
    pub kind: String,
    /// 本次所选校准精度 / 每列偏移步距（mm：0.2 / 0.5 / 1.0 / 2.0）。
    pub precision: f64,
    /// 总槽位数（含最右预留格）：2.0→7；0.5/1.0/0.2→9。
    pub slots: usize,
    /// 实际会生成涂胶路径的格数（0.2 预留最右 1 格 → 8）。
    pub active_count: usize,
    /// 最右槽位是否预留。
    pub reserved_right: bool,
    /// 相邻矩形中心距（mm）= 基准间距 pitch + precision。
    pub spacing: f64,
    /// 中间矩形中心（模型局部 mm，0 点）。
    pub center_x: f64,
    pub center_y: f64,
    /// 实际涂胶最左 / 最右格相对 0 点的距离（mm；左右对称，0.2 预留时右侧少一格）。
    pub max_left_offset: f64,
    pub max_right_offset: f64,
    /// 预留槽位相对 0 点的距离（mm）；没有预留为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserved_offset: Option<f64>,
}

/// 钩子 → 界面。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FromHook {
    /// 开场：告诉界面这一趟在处理哪两份文件（界面拿它写标题）—— **连左栏那张表的事实一起**
    /// （机型 / 耗材 / 大小 / 喷嘴 / 层高，见 [`FactsPayload`]）。
    ///
    /// ★ 2026-10-14 作者：「需要一起带过来」。原来事实是**紧跟着的单独一条**
    /// （`Hello` → `Facts`，差几十毫秒）：界面上就是"框先开成一条、数字再一个个蹦出来"——
    /// 作者说的"闪一下"。并成一条之后，框**一出现就是完整形态**，一个数都不会在眼前换。
    ///
    /// `facts: None` 只有一种情况：**还没走到读数那一步就失败了**（预设不在 / G-code 不在 /
    /// 读不动 / 载不动）—— 界面照旧要开窗（它得把失败那句话摆出来），只是表里全是 `—`。
    Hello {
        preset_name: String,
        gcode_name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        ///
        /// ★ `Box`：`FactsPayload` 2026-11-18 多了调试动作参数（点位测试那一屏要摆），
        /// 不装箱这个枚举就撑过 200 字节阈值（clippy `large_enum_variant`，
        /// 与 `Question` 同一个原因）。线上形状不变 —— `Box` 不参与序列化。
        facts: Option<Box<FactsPayload>>,
    },
    Progress(ProgressPayload),
    /// 问句（带倒计时与可选答项）。
    ///
    /// ★ `Box`：挪塔那一问（2026-10-18）把整份碰撞几何塞进来了 —— 不装箱会把这个
    /// 枚举撑大（clippy `large_enum_variant`，与内核 `PostprocError::Collision` 同一个原因）。
    Question(Box<QuestionPayload>),
    /// 打印时间估算**交给你了**：钩子写完盘就退，界面按 id 补全那条记录。
    ///
    /// 为什么钩子不能自己留后台任务：它必须**立刻退出**（切片器在等退出码）。
    /// 界面本来就常驻，是唯一合适的承接方。
    DeferPrintTime {
        record_id: String,
        output: String,
    },
    /// 结论。之后钩子就退了（界面把它留在屏上，等下一次）
    Finished(Box<FinishedPayload>),
    /// **开发台的演出指令**：让界面把某一屏"演"出来（进度 / 成功 / 失败 / 那一问…）。
    ///
    /// 它**不是钩子发的** —— 是工作台「开发台」发来的（跨进程，走同一条 loopback 口）。
    /// 收消息那一侧（`hook_ui`）会把 `scene` 交给 `devsim` 演一遍，演出走的是与真钩子
    /// **同一个落点**（`HookView::apply`），但会置一个 `preview` 标记 —— 界面据此把
    /// 那几颗真业务按钮禁掉、标上「预览模式」（作者 2026-10-14 裁定）。
    ///
    /// `scene` = `devsim::Mode::id()`（`success` / `fail` / `cancel` / `question`）
    /// 之外的稳定串；认不出的串**什么都不做**（如实，不编一屏出来）。
    DevScene {
        scene: String,
    },
    /// **开发台的故障注入**（2026-10-19）：让客户端把某一档错**装到某个 API 方法上**。
    ///
    /// 它**不是钩子发的** —— 是工作台「开发台」发来的（跨进程，走同一条 loopback 口），
    /// 与 [`FromHook::DevScene`] 同一族。
    ///
    /// ★★ **只过 `id`，不过那条 `AppError`**：错由**客户端进程**按 id 自己造
    /// （`workbench::app::devfault::fault_error`），于是演示出来的那条错与真机那条
    /// 走的是同一份代码、同一个码 —— 这正是作者要的"真实的 mock 触发"。
    ///
    /// `None` = **卸下**（客户端恢复正常）。
    DevFault {
        fault: Option<String>,
    },
}

/// 界面 → 钩子。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ToHook {
    /// 界面那颗「停止」
    Cancel,
    /// 回答某一问：`id` 就是 [`QuestionChoice::id`] 里的那一个。
    ///
    /// ★ 2026-10-17 从 `Answer { keep: bool }` 泛化而来（校准件那一问有两个以上选项，
    /// 布尔表达不了）。`question_kind` 一并带回：钩子要能判"你答的是不是我现在问的那一问"
    /// （界面上那一屏可能已经过期，见 [`replay_post_process_question`]）。
    Answer {
        question_kind: String,
        id: String,
        /// 带 `fields` 的那一问：用户在现场改好的数值（`key` → 值）。
        /// 没这一项的老问不写这个键（`default` ⇒ 空表）。
        #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
        values: std::collections::HashMap<String, f64>,
    },
}

/* ---------- 钩子那一侧 ---------- */

/// 钩子那一侧的线。**写不出去不是错误** —— 只是这次没有界面在看（产物照旧）。
///
/// 里面全是内部可变：进度出口（`&self`）与问句（`&self`）会**同时**被拿去用
/// （管线的 `sink` 与 `Asker` 是两个参数），所以不能要求 `&mut self`。
pub struct Client {
    conn: Mutex<Option<LoopbackStream>>,
    /// 答复从读线程转过来（只有 [`Client::ask`] 一个人消费）：`(question_kind, id)`
    answers: Mutex<Option<Receiver<Answer>>>,
    /// 取消线（读线程收到 `cancel` 直接置位 —— 这样它能**打断**等答复那个等待）
    cancel: CancelToken,
    /// 内部根（**只在"到时候可能要把界面叫起来"时才存**，见 [`Client::ensure_ui`]）：
    /// 静默档下这里也有值 —— 进度不弹窗，但"要人答的问题"还得有地方问。
    /// `None` = 这条线不许自己起进程（假钩子 / 判据）。
    root: Option<PathBuf>,
    /// **补课用**：开场那条 `Hello` 与最近一条 `Progress`（见 [`Client::install`]）。
    ///
    /// 静默档里界面是**跑到一半**才被叫起来的（[`Self::ensure_ui`]），而它一接上就只
    /// 看见一条"问句"—— 于是停在首页、问句画不出来（2026-11-18 作者截图：窗口拉起来了，
    /// 里面是首页，什么也没问）。新接上的窗必须先知道"这一趟在跑什么、跑到哪儿了"。
    replay: Mutex<Replay>,
}

/// `install` 时补发给新接上的界面的那两条（顺序：开场 → 最近一条进度）。
#[derive(Default)]
struct Replay {
    hello: Option<FromHook>,
    progress: Option<FromHook>,
}

/// **「这一问在等谁答」的落盘版**（2026-11-18）。
///
/// # 为什么要落到盘上
///
/// 界面是钩子**自己拉起来**的时候，端点（Rust 侧）一挂出来钩子就连上了，可前端那侧
/// 还要一秒多才把事件订阅挂上 —— 这一秒里发的 `Hello` 与问句全掉进缝里：真机表现是
/// **窗口起来了、里面是首页、什么也不问**（作者截图）。socket 那条线不解决"界面还没
/// 准备好"这件事，所以问句再落一份盘：
///
/// - 钩子问之前写 `run/pending-question.json`（含开场那几条事实，界面据此能进"后处理"那一屏）；
/// - 界面**读快照**时若内存里没有这一趟，就读这份盘（`HookView::snapshot`）；
/// - 答完 / 超时 / 取消，钩子把文件删掉（[`PendingGuard`] 的 Drop）。
///
/// 只写**问句在等的那一刻**，不写进度 —— 进度掉几条没人看得出来，问句掉一条就是卡住。
pub const PENDING_FILE: &str = "run/pending-question.json";

/// **终态凭据**：钩子发 `Finished` 之前先原子落到同一份内部根 —— 通道写失败 /
/// 反序列化丢行 / 前端订阅缝时，界面靠它把这一趟收敛到终态（不许卡在 95%「写回文件」）。
pub const FINISHED_FILE: &str = "run/hook-finished.json";

/// 超过这个岁数就当过期（钩子被强杀时留下的残档，不许下次开窗再问一遍）。
const PENDING_TTL_MS: u64 = 10 * 60 * 1000;

/// 终态凭据的落盘形状：结论 + 落盘时刻（用于过期判定）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishedReceipt {
    pub finished: FinishedPayload,
    pub at_unix_ms: u64,
}

/// 落一份终态凭据（失败只告警，不挡钩子退出码）。
pub fn write_finished_receipt(root: &Path, finished: &FinishedPayload) {
    let receipt = FinishedReceipt {
        finished: finished.clone(),
        at_unix_ms: now_ms(),
    };
    let Ok(bytes) = serde_json::to_vec(&receipt) else {
        return;
    };
    if let Err(e) = crate::fsx::atomic::atomic_write(&root.join(FINISHED_FILE), &bytes) {
        tracing::warn!(error = %e, "终态凭据没落盘");
    }
}

/// 读一份没过期的终态凭据；没有 / 读不动 / 过期 ⇒ `None`。
pub fn load_finished_receipt(root: &Path) -> Option<FinishedPayload> {
    let text = std::fs::read_to_string(root.join(FINISHED_FILE)).ok()?;
    let receipt: FinishedReceipt = serde_json::from_str(&text).ok()?;
    (now_ms().saturating_sub(receipt.at_unix_ms) < PENDING_TTL_MS).then_some(receipt.finished)
}

/// 结论已由通道送达时清掉凭据，免得下一趟断连误读上一趟的结论。
pub fn clear_finished_receipt(root: &Path) {
    let _ = std::fs::remove_file(root.join(FINISHED_FILE));
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuestion {
    /// 开场那几条（界面拿它进"后处理"那一屏；空串 = 还没说 hello 就问上了，极少）
    pub preset_name: String,
    pub gcode_name: String,
    pub facts: Option<FactsPayload>,
    pub question: QuestionPayload,
    /// 写它的进程（排查用；不强求校验存活 —— 端口那套也没有）
    pub pid: u32,
    pub at_unix_ms: u64,
}

impl PendingQuestion {
    /// 读 `<root>/run/pending-question.json`：没有 / 读不动 / 过期 ⇒ `None`。
    pub fn load(root: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(root.join(PENDING_FILE)).ok()?;
        let pending: Self = serde_json::from_str(&text).ok()?;
        (now_ms().saturating_sub(pending.at_unix_ms) < PENDING_TTL_MS).then_some(pending)
    }
}

/// 问完就把那份盘删掉（任何出口：答了、超时、取消、panic 展开都会 Drop）。
struct PendingGuard(Option<PathBuf>);

impl Drop for PendingGuard {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Client {
    /// 连界面；连不上就自己起一个（无参数的界面进程），最多等 [`SPAWN_WAIT`]。
    ///
    /// 起不来 / 等不到 ⇒ 返回一条"没有界面"的线：钩子照常干活，只是没人看进度
    /// （原口径同一条取舍：头几步可能没人看见，产物不会少一个字节）。
    pub fn connect_or_spawn(internal_root: &Path, cancel: &CancelToken) -> Self {
        let started = Instant::now();

        /* ★ 静默档（设置页「静默 / GUI 界面」选静默）**不为进度拉窗**：既不起进程也不等。
        2026-10-17 那一刀只做到"不起窗"，但循环还在空等 1500ms —— 静默用户白等一趟。
        ★★ 但**不是整趟都无头**：静默只挡"看进度"那件事；校准件怎么跑、塔挡着了要不要挪
        这类**必须有人答**的问题不能静默（2026-11-18 作者：「就算我设置静默也要弹出来让我
        选择」）。所以这里返回一条 `armed` 的线：不拉窗，但记住根，等真要问的时候由
        [`Client::ensure_ui`] 把界面叫起来。 */
        if !wants_display(internal_root) {
            return Self::armed_but_silent(internal_root, cancel);
        }

        let deadline = started + SPAWN_WAIT;
        let mut spawned = false;

        loop {
            if let Some(conn) = connect(internal_root) {
                return Self::with_conn(conn, cancel, Some(internal_root));
            }
            /* 先把界面拉起来，再每 25ms 试一次（总预算 SPAWN_WAIT —— 冷启动要一两秒，
            见那条常量的注释）。 */
            if !spawned {
                spawn_display();
                spawned = true;
            }
            if Instant::now() >= deadline {
                /* 说清楚"等过、等不到"，别让下一次只剩 Bambu 那句 `Error code: 1` */
                tracing::warn!(
                    waited_ms = started.elapsed().as_millis() as u64,
                    "界面没挂出端点（这一趟没有界面，产物照旧）"
                );
                return Self::headless(cancel);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// 连界面，**连不上就算了**（一个进程也不拉起）。
    ///
    /// 给开发用的假钩子（`src/bin/hook-sim.rs`）走的这一条：它要的只是"把消息发给**已经在跑**
    /// 的那扇窗"，**不能**走 [`Self::connect_or_spawn`] —— 那个拉起的是 `current_exe()`，
    /// 对假钩子来说就是它自己（一跑就套娃）。
    pub fn connect_or_headless(internal_root: &Path, cancel: &CancelToken) -> Self {
        match connect(internal_root) {
            Some(conn) => Self::with_conn(conn, cancel, None),
            None => Self::headless(cancel),
        }
    }

    /// 一条没有界面的线（无头场景 / 判据用）—— **不会自己起进程**。
    pub fn headless(cancel: &CancelToken) -> Self {
        Self::empty(cancel, None)
    }

    /// 静默档的线：现在没有界面，但**要问的时候可以把界面叫起来**（见 [`Self::ensure_ui`]）。
    pub fn armed_but_silent(internal_root: &Path, cancel: &CancelToken) -> Self {
        Self::empty(cancel, Some(internal_root.to_path_buf()))
    }

    fn empty(cancel: &CancelToken, root: Option<PathBuf>) -> Self {
        Self {
            conn: Mutex::new(None),
            answers: Mutex::new(None),
            cancel: cancel.clone(),
            root,
            replay: Mutex::new(Replay::default()),
        }
    }

    fn with_conn(conn: LoopbackStream, cancel: &CancelToken, root: Option<&Path>) -> Self {
        let client = Self::empty(cancel, root.map(Path::to_path_buf));
        client.install(conn);
        client
    }

    /// 把一条已连上的线装进来（读线程也在这一处起 —— 装线只有这一个入口）。
    ///
    /// 只装线，**不补课** —— 补课在 [`Self::replay_open`]，由调用方决定时机（新拉起的
    /// 那扇窗要先等它把前端挂上，见 [`Self::ensure_ui`]）。
    fn install(&self, conn: LoopbackStream) {
        let cancel = self.cancel.clone();
        let answers = conn.try_clone().ok().map(|read_side| {
            let (tx, rx) = mpsc::channel::<Answer>();
            let cancel = cancel.clone();
            std::thread::spawn(move || read_loop(read_side, tx, cancel));
            rx
        });
        *self.conn.lock().expect("锁没坏") = Some(conn);
        *self.answers.lock().expect("锁没坏") = answers;
    }

    /// 把问句落一份盘（见 [`PendingQuestion`]）：返回的守卫一 Drop 就把文件删掉。
    ///
    /// 算不出根 / 写不进去 ⇒ 空守卫（只在 socket 上问，与以前一样）。
    fn write_pending(&self, payload: &QuestionPayload) -> PendingGuard {
        let Some(root) = self.root.as_deref() else {
            return PendingGuard(None);
        };
        let (preset_name, gcode_name, facts) = {
            let g = self.replay.lock().expect("锁没坏");
            match g.hello.clone() {
                Some(FromHook::Hello {
                    preset_name,
                    gcode_name,
                    facts,
                }) => (preset_name, gcode_name, facts.map(|f| *f)),
                _ => (String::new(), String::new(), None),
            }
        };
        let pending = PendingQuestion {
            preset_name,
            gcode_name,
            facts,
            question: payload.clone(),
            pid: std::process::id(),
            at_unix_ms: now_ms(),
        };
        let Ok(bytes) = serde_json::to_vec(&pending) else {
            return PendingGuard(None);
        };
        let path = root.join(PENDING_FILE);
        match crate::fsx::atomic::atomic_write(&path, &bytes) {
            Ok(()) => PendingGuard(Some(path)),
            Err(_) => PendingGuard(None),
        }
    }

    /// 把"这一趟在跑什么、跑到哪儿了"补发给刚接上的那扇窗（开场 + 最近一条进度）。
    fn replay_open(&self) {
        let (hello, progress) = {
            let g = self.replay.lock().expect("锁没坏");
            (g.hello.clone(), g.progress.clone())
        };
        if let Some(hello) = hello {
            self.send(&hello);
        }
        if let Some(progress) = progress {
            self.send(&progress);
        }
    }

    /// **有问句时把界面叫起来**（哪怕设置里选了静默）。
    ///
    /// 静默只该管"别为了看进度弹窗"；「这一盘是不是校准件、怎么跑」「塔挡着了要不要挪」
    /// 这些**必须有人答**的问题不能静默 —— 静默掉的结果是钩子停在半路、原文件不动，
    /// 而 Bambu 那边只会显示一句 `Error code: 1`（2026-11-18 作者真机）。
    ///
    /// 已经在听 ⇒ 什么都不做；这条线是"不许起进程"的那种（假钩子 / 判据）⇒ 也不做。
    /// 起不来就留一条 WARN，让调用方按"没人答"收场。
    fn ensure_ui(&self) {
        if self.connected() {
            return;
        }
        let Some(root) = self.root.as_deref() else {
            return;
        };
        /* ★ **接上 ≠ 能看见**：界面那一侧的端点是一起来就挂好的（Rust 侧），但**前端
        还要一秒左右**才把事件挂上（2026-11-18 实测：钩子 0.49s 就连上了，界面那侧
        32.0s 才读第一份快照 —— 这中间发的问句全落进了缝里，于是"窗口起来了、什么也没问"）。
        所以接上之后先等它把前端挂好，再补课、再问。 */
        if let Some(conn) = connect(root) {
            self.install(conn);
            std::thread::sleep(UI_SETTLE);
            self.replay_open();
            return;
        }
        spawn_display();
        let deadline = Instant::now() + SPAWN_WAIT;
        while Instant::now() < deadline {
            if let Some(conn) = connect(root) {
                self.install(conn);
                std::thread::sleep(UI_SETTLE);
                self.replay_open();
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        tracing::warn!(
            waited_s = SPAWN_WAIT.as_secs(),
            "这一问要人答，但界面没能起来（按没人答处理）"
        );
    }

    /// 有没有界面在听（决定要不要推消息、交不交打印时间）。
    pub fn connected(&self) -> bool {
        self.conn.lock().expect("锁没坏").is_some()
    }

    /// **这一趟能不能问到人**（决定"要问的那条路"是走问句还是走硬错）。
    ///
    /// 与 [`Self::connected`] 的差别就是静默档：现在没人听，但**根在**（[`Self::root`]），
    /// 真到要问的时候 [`Self::ensure_ui`] 还能把界面叫起来。判"能不能问"必须用它 ——
    /// 用 `connected()` 的话，静默用户一撞上机型不匹配就直接吃 `E_CFG_MISMATCH_001`
    /// （2026-11-18 真机：钩子 30ms 就退出，用户看到的是 Bambu 那句 `Error code: 1`）。
    pub fn can_ask(&self) -> bool {
        self.connected() || self.root.is_some()
    }

    /// 往界面写一行。**永不返回错误**：超时 / 对端关闭都只是"这条线到此为止"。
    pub fn send(&self, msg: &FromHook) {
        /* 先记下"补课"要用的两条（**不管有没有界面**：静默档这一刻没人接，正是要补课的
        那种情况）。只留开场与最近一条进度，其余不留内存。 */
        {
            let mut g = self.replay.lock().expect("锁没坏");
            match msg {
                FromHook::Hello { .. } => g.hello = Some(msg.clone()),
                FromHook::Progress(_) => g.progress = Some(msg.clone()),
                _ => {}
            }
        }

        let mut guard = self.conn.lock().expect("锁没坏");
        let Some(conn) = guard.as_mut() else {
            return;
        };
        let wrote = serde_json::to_string(msg).ok().and_then(|mut line| {
            line.push('\n');
            conn.set_write_timeout(Some(CONNECT_PROBE)).ok()?;
            conn.write_all(line.as_bytes()).ok()?;
            conn.flush().ok()
        });
        if wrote.is_none() {
            /* 对端卡住 / 关了：放弃这条通道（原口径同一条：写超时即弃） */
            *guard = None;
            *self.answers.lock().expect("锁没坏") = None;
        }
    }

    /// 问一句并等答复；**返回被选中的 `id`**。
    ///
    /// 没有界面 / 等超时 / 用户按了停止 ⇒ `None`（**不替用户决定**，由调用方决定怎么收场）。
    ///
    /// - `question_kind`：这一问的类别（`machine-mismatch` / `calibration-mode` …）——
    ///   答复回来时要对得上，不然是界面上过期那一屏的答案；
    /// - `choices`：可选答项（空表 = 界面用默认那两颗按钮，回 `keep` / `stop`）；
    /// - `on_timeout`：倒计时走完**没有答复**时返回的那个 id（机型与校准两问都给 `stop`，
    ///   作者 2026-10-17：「超时就停止」）。**只有这一处声明**，界面不许另写一份"几秒后干嘛"。
    pub fn ask(
        &self,
        question_kind: &str,
        question: &str,
        choices: Vec<QuestionChoice>,
        on_timeout: &str,
    ) -> Option<String> {
        self.ask_with_geo(question_kind, question, choices, on_timeout, None)
    }

    /// 同 [`Self::ask`]，但**带画布几何**（2026-10-18 挪塔那一问：界面要画俯视图
    /// 与坐标，光有一句话答不明白）。
    pub fn ask_with_geo(
        &self,
        question_kind: &str,
        question: &str,
        choices: Vec<QuestionChoice>,
        on_timeout: &str,
        geo: Option<RelocateGeoPayload>,
    ) -> Option<String> {
        self.ask_answer(
            question_kind,
            question,
            choices,
            on_timeout,
            geo,
            Vec::new(),
            None,
        )
        .map(|a| a.id)
    }

    /// 同 [`Self::ask`]，带无稀疏层碰撞的图示几何（独立载荷，不混旧 `geo`）。
    pub fn ask_with_compact(
        &self,
        question_kind: &str,
        question: &str,
        choices: Vec<QuestionChoice>,
        on_timeout: &str,
        compact: Option<CompactTowerQuestionPayload>,
    ) -> Option<String> {
        self.ask_answer(
            question_kind,
            question,
            choices,
            on_timeout,
            None,
            Vec::new(),
            compact,
        )
        .map(|a| a.id)
    }

    /// 同一问，但**带一组输入框**，并把用户现场填好的值一并带回来（2026-11-11 调试模式）。
    ///
    /// 与 [`Self::ask`] 的区别只有两点：`QuestionPayload.fields` 非空（界面据此画输入框），
    /// 以及返回的是完整的 [`Answer`]（含 `values`）而不是一个 id。
    pub fn ask_form(
        &self,
        question_kind: &str,
        question: &str,
        choices: Vec<QuestionChoice>,
        on_timeout: &str,
        fields: Vec<QuestionField>,
    ) -> Option<Answer> {
        self.ask_answer(
            question_kind,
            question,
            choices,
            on_timeout,
            None,
            fields,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_answer(
        &self,
        question_kind: &str,
        question: &str,
        choices: Vec<QuestionChoice>,
        on_timeout: &str,
        geo: Option<RelocateGeoPayload>,
        fields: Vec<QuestionField>,
        compact: Option<CompactTowerQuestionPayload>,
    ) -> Option<Answer> {
        /* ★ 要问了：静默档也得把界面叫起来（进度可以没人看，问题不能没人答）。
        已经在听的话这一句什么都不做。 */
        self.ensure_ui();
        if !self.connected() {
            return None;
        }
        /* 界面上那个倒计时读的就是它：**两段都算进去**（界面露面那 8 秒也等） */
        let deadline_unix_ms = unix_ms_now() + (ANSWER_GRACE + ANSWER_STAKE).as_millis() as u64;
        let payload = QuestionPayload {
            question_kind: question_kind.to_owned(),
            text: question.to_owned(),
            deadline_unix_ms,
            choices,
            geo,
            fields,
            compact,
        };
        /* 落盘 + socket 双写：socket 正常时界面照样即时弹；socket 那一秒的缝里，
        界面读快照时会从这份盘把问句捞回来（见 `PendingQuestion`）。 */
        let _pending = self.write_pending(&payload);
        self.send(&FromHook::Question(Box::new(payload.clone())));

        /*
         * ★★ 两段倒计时（2026-10-17，作者真机踩到的那一版）：
         *
         * 原来的写法是"问出去就开始 120 秒"，但**问句到界面、界面画出来**之间有个真实的
         * 时间差（最坏是这扇窗正被这次钩子拉起：webview 冷启动 + 订阅，秒级）。那段时间
         * 用户在屏上看到的是"准备中 6%"—— 没有任何"要你回答"的提示，两分钟后被静默终止。
         *
         * 现在：
         *   · `ANSWER_GRACE`（8 秒）—— **等界面露面**。这段时间没人答是正常的；
         *   · 之后 `ANSWER_STAKE`（110 秒）—— 等用户真正作答。
         * 两段加起来整 120 秒（两分钟），与界面倒计时同源。**按停止随时生效**（取消线最优先）。
         */
        let appeared = Instant::now() + ANSWER_GRACE;
        let deadline = appeared + ANSWER_STAKE;
        let mut warned = false;
        /* ★ 重推：界面那侧的事件订阅是**晚一步**挂上的（冷启动一两秒），第一问很容易落在
        "端点已挂、界面还没订阅"那条缝里 —— 于是窗口拉起来了却什么也不问（2026-11-18）。
        每 [`QUESTION_REPUSH`] 重推一次，直到有人答或超时。界面那侧是幂等状态机
        （同一个 `question_kind` 再收到一遍就是"还是这一问"），不会画两屏。 */
        let mut repushed = Instant::now();
        loop {
            /* 按停止 = 不跑：取消要能打断"等你决定"那个等待（读线程直接置位取消线） */
            if self.cancel.is_cancelled() {
                return None;
            }
            let guard = self.answers.lock().expect("锁没坏");
            let rx = guard.as_ref()?;
            match rx.recv_timeout(Duration::from_millis(100)) {
                /* 答案到了：**只要是对这一问的**。界面上过期那一屏的答复不算（丢掉继续等） */
                Ok(answer) => {
                    if answer.kind == question_kind {
                        return Some(answer);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    /* 重推（见上面 `repushed` 那条注释）：答案还没来就一直重推 */
                    if repushed.elapsed() >= QUESTION_REPUSH {
                        repushed = now;
                        self.send(&FromHook::Question(Box::new(payload.clone())));
                    }
                    if now >= appeared && !warned {
                        warned = true;
                        /*
                         * 只是**留痕**（不吓人）：有人正在看那一屏、一时没点，也会走到这一行 ——
                         * 所以它说的是"还在等"，不是"界面坏了"。真出问题（问句没画出来）时，
                         * 这条正好是第一个线索：界面上本该有一个问句框。
                         */
                        eprintln!(
                            "[mkp] 还在等这一问的答复（{question_kind}；界面上应当有一个选择框）—— 再等 {} 秒就按\"{on_timeout}\"处理",
                            ANSWER_STAKE.as_secs()
                        );
                    }
                    if now >= deadline {
                        /* 超时按声明的那一项收场：这一趟没有用户填的值 */
                        return Some(Answer {
                            kind: question_kind.to_owned(),
                            id: on_timeout.to_owned(),
                            values: std::collections::HashMap::new(),
                        });
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

/// 钩子侧唯一的读循环：`cancel` 直接置取消线，`answer` 转给等答复的人。
fn read_loop(read_side: LoopbackStream, answers: Sender<Answer>, cancel: CancelToken) {
    let mut lines = BufReader::new(read_side);
    let mut line = String::new();
    loop {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) => return, // 界面走了 / 读不动了：这条线到此为止
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<ToHook>(trimmed) {
                    Ok(ToHook::Cancel) => {
                        cancel.cancel();
                        return;
                    }
                    Ok(ToHook::Answer {
                        question_kind,
                        id,
                        values,
                    }) => {
                        if answers
                            .send(Answer {
                                kind: question_kind,
                                id,
                                values,
                            })
                            .is_err()
                        {
                            return; // 没人等了
                        }
                    }
                    // 认不出的行**丢掉**，不改语义（界面比我们新时，老钩子不该因此停下）
                    Err(_) => continue,
                }
            }
        }
    }
}

/// 读端点文件 → 连上去（**只探一下**，探不到就是 `None`）。
pub fn connect(internal_root: &Path) -> Option<LoopbackStream> {
    let port = read_port(internal_root)?;
    LoopbackStream::connect_local(port, CONNECT_PROBE).ok()
}

fn read_port(internal_root: &Path) -> Option<u16> {
    let text = std::fs::read_to_string(internal_root.join(PORT_FILE)).ok()?;
    text.trim().parse::<u16>().ok()
}

/// 自己起一个界面进程（**分离**：stdin/out/err 全接 null）。
///
/// 为什么必须把所有管道接 null：钩子的 stdout/stderr 是**切片器的管道**，
/// 子进程若继承了它们，钩子退出后切片器还在等管道关闭 —— 那就成了"看起来还卡着"。
/// 这一趟**该不该起窗**（设置页「静默 / GUI 界面」那一档，2026-10-17）。
///
/// `true` = 起（GUI 档，也是出厂档）；`false` = 静默 —— 钩子照常跑、照常写盘，
/// 只是不拉那扇窗出来看。
///
/// ★ 读不出来（状态文件坏了 / 目录不在）**按 GUI 起窗**：静默是用户主动选的
///   "我这次不想看"，而不是默认；读不到偏好时退回"看得见"这一侧，
///   免得用户以为程序没动静。这与 `notify_on_finish` 那条兜底同一个取向。
///
/// ★★ 只影响"**新起**一扇窗"：已经开着的界面不受影响（用户自己开的窗当然留着）。
fn wants_display(internal_root: &Path) -> bool {
    crate::runtime::app_state::resolved_postproc_prefs(internal_root)
        .map(|p| p.ui_mode == crate::runtime::app_state::PostprocUiMode::Gui)
        .unwrap_or(true)
}

fn spawn_display() {
    use crate::quiet::Quiet as _;

    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = std::process::Command::new(exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        /* 拉起来的这扇窗是 GUI，本身没有控制台；这一位是兜底（见 `crate::quiet`） */
        .quiet()
        .spawn();
}

/* ---------- 界面那一侧 ---------- */

/// 界面那一侧的监听器（**bind 成功就是唯一那扇窗**）。
pub struct Listener {
    listener: LoopbackListener,
    /// 当前那条连接的写端（界面回写"取消 / 答复"用它），带单调连接 id ——
    /// 旧连接 EOF 时不许清掉后来者的写端
    current: Arc<Mutex<Option<(u64, LoopbackStream)>>>,
}

/// 界面能不能当"那扇窗"：已经有人在做显示时给 `None`。
///
/// 判据与原口径的 `bind_single_instance` 同形：**先连一下**，连得上 = 已经有一扇窗，
/// 那就不抢（`None`）；连不上 = 端点文件过期或没人在听，自己 bind 一个并把端口写下。
pub fn bind_for_display(internal_root: &Path) -> Option<Listener> {
    if connect(internal_root).is_some() {
        return None;
    }
    let listener = LoopbackListener::bind_any_local().ok()?;
    let port = listener.port().ok()?;
    write_port(internal_root, port);
    Some(Listener {
        listener,
        current: Arc::new(Mutex::new(None)),
    })
}

impl Listener {
    /// 开一条接受循环：每条连接一个线程，逐行解析后交给 `on_message`。
    ///
    /// 返回的 [`Handle`] 用来回写（取消 / 答复）—— 它指向**当前那条连接**。
    pub fn serve<F>(self, on_message: F) -> Handle
    where
        F: Fn(FromHook) + Send + Sync + 'static,
    {
        self.serve_with_disconnect(on_message, || {})
    }

    /// 同 [`Self::serve`]，另在每条连接 EOF 时调一次 `on_disconnect`，
    /// 让界面能收敛「钩子退了但结论没送达」的终态。
    pub fn serve_with_disconnect<F, G>(self, on_message: F, on_disconnect: G) -> Handle
    where
        F: Fn(FromHook) + Send + Sync + 'static,
        G: Fn() + Send + Sync + 'static,
    {
        let current = self.current.clone();
        let handle = Handle {
            current: current.clone(),
        };
        let on_message = Arc::new(on_message);
        let on_disconnect = Arc::new(on_disconnect);
        let next_id = std::sync::atomic::AtomicU64::new(1);
        std::thread::spawn(move || {
            for stream in self.listener.incoming().flatten() {
                let id = next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let writer = stream.try_clone().ok().map(|s| (id, s));
                *current.lock().expect("锁没坏") = writer;

                let on_message = on_message.clone();
                let on_disconnect = on_disconnect.clone();
                let current = current.clone();
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(stream);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match lines.read_line(&mut line) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                let trimmed = line.trim();
                                if trimmed.is_empty() {
                                    continue;
                                }
                                match serde_json::from_str::<FromHook>(trimmed) {
                                    Ok(msg) => on_message(msg),
                                    /*
                                     * 认不出的行丢掉：钩子比界面新时，界面不该因此崩。
                                     *
                                     * ★★ 但**不许悄无声息**（2026-10-17）：问句那条消息的
                                     * payload 字段与枚举标签同名（`duplicate field 'kind'`），
                                     * 就是在这里被吞掉的 —— 界面上"什么都没有"，钩子那边一直
                                     * 在等答复，日志里一条线索都没有。
                                     */
                                    Err(err) => {
                                        tracing::warn!(
                                            error = %err,
                                            line = %head_of(trimmed, 160),
                                            "钩子发来的这一行认不出，丢掉"
                                        );
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                    /* 钩子退出了：只收掉属于本次连接的写端，旧连接不许清掉后来者 */
                    {
                        let mut guard = current.lock().expect("锁没坏");
                        if guard.as_ref().is_some_and(|(cur, _)| *cur == id) {
                            *guard = None;
                        }
                    }
                    on_disconnect();
                });
            }
        });
        handle
    }
}

/// 回写那一头（界面 → 钩子）。
pub struct Handle {
    current: Arc<Mutex<Option<(u64, LoopbackStream)>>>,
}

impl Handle {
    /// 有没有钩子连着（没有的话按钮点了也没对象，界面据此变灰）。
    pub fn connected(&self) -> bool {
        self.current.lock().expect("锁没坏").is_some()
    }

    /// 写一行回去。写不出去就算了（钩子可能已经退出了）。
    pub fn send(&self, msg: ToHook) {
        let mut guard = self.current.lock().expect("锁没坏");
        let Some((_, conn)) = guard.as_mut() else {
            return;
        };
        let wrote = serde_json::to_string(&msg).ok().and_then(|mut line| {
            line.push('\n');
            conn.write_all(line.as_bytes()).ok()?;
            conn.flush().ok()
        });
        if wrote.is_none() {
            *guard = None;
        }
    }
}

/// 现在（unix 毫秒）。给问句那个"自动终止"的绝对时刻用。
pub(crate) fn unix_ms_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 日志里露出来的那一截正文（一行可能很长：hello 里带着整张事实表）
fn head_of(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn write_port(internal_root: &Path, port: u16) {
    let at = internal_root.join(PORT_FILE);
    if let Some(dir) = at.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // 走唯一的写盘出口（`fsx::atomic`）：端点文件也是本程序的数据，
    // 崩溃中途留半个端口号会让下一次钩子连到一个不存在的端口。
    let _ = crate::fsx::atomic::atomic_write(&at, format!("{port}\n").as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_until(mut ok: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// 每一档消息都必须**穿得过线**：序列化 → 反序列化还认得。
    ///
    /// ★ 2026-10-17 事故（作者真机）：`FromHook` 用 `tag = "kind"`，而 `QuestionPayload`
    /// 里**又有一个 `kind` 字段** —— 线上就成了
    /// `{"kind":"question","kind":"machine-mismatch","text":…}`。界面解析时按 tag 找变体，
    /// 读到的却是后面那个值，于是这条消息被当成"认不出的行"**静默丢掉**
    /// （读循环那条 `Err(_) => continue`），而钩子那边一直在等答复 —— 用户看到的是
    /// "没有选择框、卡在 6%"，两分钟后被当成"不跑"。
    ///
    /// 原来那条走真连接的测试只发了 hello / progress / finished，**唯一没有发的就是问句**，
    /// 所以这个 bug 一路穿到了真机。
    #[test]
    fn every_message_survives_the_wire() {
        let msgs = vec![
            FromHook::Hello {
                preset_name: "A1_MINI-fast.toml".to_owned(),
                gcode_name: "45600.0.gcode".to_owned(),
                facts: None,
            },
            FromHook::Progress(ProgressPayload {
                step: "pass1".to_owned(),
                fraction_in_step: Some(0.25),
                message: "第一遍处理中".to_owned(),
            }),
            FromHook::Question(Box::new(QuestionPayload {
                question_kind: "machine-mismatch".to_owned(),
                text: "G-code 是 A1，预设是 A1_MINI —— 机型对不上，结果可能出错。还继续吗？"
                    .to_owned(),
                deadline_unix_ms: 1_763_000_000_000,
                choices: Vec::new(),
                geo: None,
                fields: Vec::new(),
                compact: None,
            })),
            /* 带选项表的那一问（2026-10-17 新增的校准件那一问就是这种） */
            FromHook::Question(Box::new(QuestionPayload {
                question_kind: "calibration-mode".to_owned(),
                text: "这是 Z 偏移校准件 —— 怎么跑？".to_owned(),
                deadline_unix_ms: 1_763_000_000_000,
                choices: vec![
                    QuestionChoice {
                        id: "print".to_owned(),
                        label: "先打印，再校准".to_owned(),
                        hint: Some("打印件保留".to_owned()),
                        accent: true,
                    },
                    QuestionChoice {
                        id: "direct".to_owned(),
                        label: "直接校准".to_owned(),
                        hint: Some("去掉打印件，只走校准路径".to_owned()),
                        accent: false,
                    },
                ],
                geo: None,
                fields: Vec::new(),
                compact: None,
            })),
            FromHook::DeferPrintTime {
                record_id: "r1".to_owned(),
                output: "/tmp/o.gcode".to_owned(),
            },
            FromHook::Finished(Box::new(FinishedPayload {
                ok: true,
                cancelled: false,
                message: "处理完成".to_owned(),
                code: None,
                reason_key: None,
                reason_params: Vec::new(),
                stage: Some("printtime".to_owned()),
                exit_code: 0,
                elapsed_ms: 123,
                output: None,
                warnings: Vec::new(),
                result: None,
                calib_choice: None,
                relocation: None,
                no_sparse_tower: None,
                tower_txn: None,
                calib_table_notice: None,
                geo: None,
                boundary: None,
            })),
            /* 越界那一条：几何要能过线（报告页与弹窗读的是同一份） */
            FromHook::Finished(Box::new(FinishedPayload {
                ok: false,
                cancelled: false,
                message: "处理失败".to_owned(),
                code: Some("E_GCODE_BOUNDARY_001".to_owned()),
                reason_key: None,
                reason_params: Vec::new(),
                stage: Some("pass1".to_owned()),
                exit_code: 1,
                elapsed_ms: 12,
                output: None,
                warnings: Vec::new(),
                result: None,
                calib_choice: None,
                relocation: None,
                no_sparse_tower: None,
                tower_txn: None,
                calib_table_notice: None,
                geo: None,
                boundary: Some(crate::archive::BoundaryRecord {
                    limit: postprocess::postproc::disk::collision::Box4 {
                        x_min: -10.0,
                        x_max: 180.0,
                        y_min: 0.0,
                        y_max: 180.0,
                    },
                    /* 笔尖比喷嘴偏 +6mm：界面据此另画一层、并把范围换到喷嘴坐标 */
                    pen: Some([0.0, 6.0]),
                    offender: Some([0.0, 6.0]),
                    tower_bbox: None,
                    tower_shape: None,
                    pieces: vec![postprocess::postproc::disk::collision::BoundaryPiece {
                        has_glue: true,
                        polygon: vec![[10.0, 10.0], [20.0, 10.0], [20.0, 20.0]],
                        bbox: postprocess::postproc::disk::collision::Box4 {
                            x_min: 10.0,
                            x_max: 20.0,
                            y_min: 10.0,
                            y_max: 186.0,
                        },
                        shift: [0.0, -6.0],
                    }],
                }),
            })),
            FromHook::DevScene {
                scene: "question".to_owned(),
            },
        ];
        for msg in msgs {
            let line = serde_json::to_string(&msg).expect("序列化");
            let back: FromHook = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("这一条过不了线：{line} —— {e}"));
            assert_eq!(back, msg, "往返之后要一字不差：{line}");
        }
    }

    /// **反方向**（界面 → 钩子）每一档也要过线：`cancel` 与带 id 的答句。
    ///
    /// 2026-10-17 泛化答句（`Answer{keep}` → `Answer{questionKind,id}`）时补的 ——
    /// 上一轮 `QuestionPayload.kind` 与枚举标签撞名那个事故，就是因为只测了从钩子出发的方向。
    #[test]
    fn every_inbound_message_survives_the_wire() {
        let msgs = vec![
            ToHook::Cancel,
            ToHook::Answer {
                question_kind: "machine-mismatch".to_owned(),
                id: "keep".to_owned(),
                values: Default::default(),
            },
            ToHook::Answer {
                question_kind: "calibration-mode".to_owned(),
                id: "direct".to_owned(),
                values: Default::default(),
            },
        ];
        for msg in msgs {
            let line = serde_json::to_string(&msg).expect("序列化");
            let back: ToHook = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("这一条过不了线：{line} —— {e}"));
            assert_eq!(back, msg, "往返之后要一字不差：{line}");
        }
    }

    /// 一条真连接走一遍：钩子发 hello/progress/finished，界面回 cancel —— 两边都读得到。
    #[test]
    fn the_wire_carries_both_ways() {
        let d = tempfile::tempdir().expect("临时根");
        let listener = bind_for_display(d.path()).expect("第一个界面进程该能当显示");
        let got = Arc::new(Mutex::new(Vec::<FromHook>::new()));
        let seen = got.clone();
        let handle = listener.serve(move |msg| seen.lock().expect("锁没坏").push(msg));

        let cancel = CancelToken::new();
        let client = Client::connect_or_spawn(d.path(), &cancel);
        assert!(client.connected(), "端点文件刚写出来，该连得上");
        client.send(&FromHook::Hello {
            preset_name: "A1_MINI-fast.toml".to_owned(),
            gcode_name: "45600.0.gcode".to_owned(),
            /* 线上那条只验"载得动"：事实那一包并进开场了，给 None 就够 */
            facts: None,
        });
        client.send(&FromHook::Progress(ProgressPayload {
            step: "pass1".to_owned(),
            fraction_in_step: Some(0.25),
            message: "第一遍处理中".to_owned(),
        }));
        client.send(&FromHook::Finished(Box::new(FinishedPayload {
            ok: true,
            cancelled: false,
            message: "处理完成".to_owned(),
            code: None,
            reason_key: None,
            reason_params: Vec::new(),
            stage: Some("printtime".to_owned()),
            exit_code: 0,
            elapsed_ms: 123,
            output: None,
            warnings: Vec::new(),
            /* 线上那条只验"载得动"：读数那一包不是这一条测的东西 */
            result: None,
            calib_choice: None,
            relocation: None,
            no_sparse_tower: None,
            tower_txn: None,
            calib_table_notice: None,
            geo: None,
            boundary: None,
        })));

        assert!(
            wait_until(|| got.lock().expect("锁没坏").len() >= 3),
            "三条都该到：{:?}",
            got.lock().expect("锁没坏")
        );
        let messages = got.lock().expect("锁没坏").clone();
        assert!(matches!(messages[0], FromHook::Hello { .. }));
        assert!(matches!(messages[1], FromHook::Progress(_)));
        assert!(matches!(messages[2], FromHook::Finished(_)));

        /* 回写：界面 → 钩子（取消）。读线程直接把它接到取消线上 */
        assert!(handle.connected(), "钩子还连着");
        handle.send(ToHook::Cancel);
        assert!(
            wait_until(|| cancel.is_cancelled()),
            "取消该传到钩子的取消线上"
        );
    }

    /// 已经有界面在做显示时，第二个界面**不抢**（`None`）；没人听时能重新当显示（自愈）。
    #[test]
    fn only_one_display_wins() {
        let d = tempfile::tempdir().expect("临时根");
        let cancel = CancelToken::new();
        assert!(!Client::headless(&cancel).connected(), "无头线不该有连接");

        let first = bind_for_display(d.path()).expect("第一个该成");
        assert!(
            bind_for_display(d.path()).is_none(),
            "第二个界面不该抢显示（它连得上第一个）"
        );
        drop(first);
        /* 第一个走了之后：端点文件还在，但没人听 ⇒ 可以重新 bind */
        assert!(
            bind_for_display(d.path()).is_some(),
            "没人听了就该能重新当显示"
        );
    }

    /// **静默档只是"不为进度拉窗"**：真要问的时候，界面还是会被叫起来。
    ///
    /// 作者 2026-11-18：「就算我设置静默也要弹出来让我选择」—— 校准件怎么跑、塔挡着了
    /// 要不要挪，这些没人答就只能停在半路，而 Bambu 那边只显示一句 `Error code: 1`。
    #[test]
    fn a_silent_client_still_wakes_the_display_for_a_question() {
        let d = tempfile::tempdir().expect("临时根");
        let cancel = CancelToken::new();

        let client = Client::armed_but_silent(d.path(), &cancel);
        assert!(!client.connected(), "静默档一开始不该有界面");

        /* 界面对着端点文件在听（用户自己开的 / 上一趟留下的那扇） */
        let listener = bind_for_display(d.path()).expect("假界面该能当显示");
        let _handle = listener.serve(|_msg| {});

        client.ensure_ui();
        assert!(client.connected(), "要问的时候必须把界面接上");

        /* 反过来：无头线（假钩子 / 判据）**不许**自己起进程，ensure_ui 必须什么都不做 */
        let deaf = Client::headless(&cancel);
        deaf.ensure_ui();
        assert!(!deaf.connected(), "无头线不许被叫醒");
    }

    /// 开发台那条演出指令也走这条线：`dev-scene` 一行 JSON 载得动、认得回。
    #[test]
    fn the_wire_carries_a_dev_scene() {
        let d = tempfile::tempdir().expect("临时根");
        let listener = bind_for_display(d.path()).expect("第一个界面进程该能当显示");
        let got = Arc::new(Mutex::new(Vec::<FromHook>::new()));
        let seen = got.clone();
        let _handle = listener.serve(move |msg| seen.lock().expect("锁没坏").push(msg));

        let cancel = CancelToken::new();
        let client = Client::connect_or_headless(d.path(), &cancel);
        assert!(client.connected(), "端点文件刚写出来，该连得上");
        /* 工作台发的那一条：只带一个稳定场景串（`devsim::Mode::id()`） */
        client.send(&FromHook::DevScene {
            scene: "fail".to_owned(),
        });

        assert!(
            wait_until(|| !got.lock().expect("锁没坏").is_empty()),
            "这一条该到"
        );
        let messages = got.lock().expect("锁没坏").clone();
        assert_eq!(
            messages[0],
            FromHook::DevScene {
                scene: "fail".to_owned()
            }
        );
    }

    /// **没有界面也照旧干活**：连不上 = 一条无头线，`send` / `ask` 都不炸，`ask` 给"不跑"。
    #[test]
    fn without_a_display_the_hook_still_works() {
        let cancel = CancelToken::new();
        /* 把 SPAWN_WAIT 花在"起不来的界面"上太慢，这里直接造一条无头线 ——
        语义与 connect_or_spawn 的超时分支同一条（`headless`） */
        let client = Client::headless(&cancel);
        client.send(&FromHook::Hello {
            preset_name: "a.toml".to_owned(),
            gcode_name: "b.gcode".to_owned(),
            facts: None,
        });
        assert!(
            client
                .ask(QKIND_MACHINE_MISMATCH, "继续吗？", Vec::new(), CHOICE_STOP)
                .is_none(),
            "没有界面看的时候不许替你决定"
        );
    }
}
