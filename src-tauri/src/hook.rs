//! 后处理钩子 —— 切片器导出 G-code 时调的**那一次**（`--Toml` + `--Gcode`，认法见 [`crate::args`]）。
//!
//! # 一个 exe 两种角色
//!
//! 本程序既是界面，也是切片器里注册的"后处理脚本"：**带 `--Toml/--Gcode` 时不开第二个进程，
//! 而是把那一趟挂到界面上跑**（进度模态框 + 一颗"停止"，见 [`crate::hook_ui`]），跑完带
//! 退出码退 —— 切片器按退出码决定这一盘能不能继续（弹窗里那句 `Error code: N` 就是这个 N）。
//! 可执行物**就是主程序自己**（首页「复制后处理脚本」那一整条命令由
//! [`crate::ipc::get_post_process_command`] 现拼 —— 可执行物与预设两段都是本机真值）。
//!
//! # 这一层管什么（**钩子进程里没有窗口**）
//!
//! 参数以外的**全部行为**都在这里：前置检查 → 预设 → IR → 机型不匹配那一问 → 12 步管线
//! （原地覆盖，`.part` + rename 原子替换）→ 结论 + 退出码。窗口住在**界面那个常驻进程**里，
//! 这一侧只往通道里写事件（[`crate::hook_ipc`]）：跑完**立刻退**（切片器一秒都不多等），
//! 结果留在界面那扇窗上等下一次切片。
//!
//! 本模块只认两个抽象 —— [`ProgressSink`]（进度往哪推）与 [`Asker`]（问题问谁）：
//! 有界面时是 [`ChannelSink`] / [`ChannelAsker`]，没有界面时是 [`NoProgress`] /
//! [`MismatchPolicy::Refuse`]（**不替用户决定**）。
//!
//! # 执行记录与备份（2026-10-09 起）
//!
//! 每跑一次落三件套：`<用户根>/gcode_history/<日期>/<名>_{_original.gcode, .gcode, _meta.json}`
//! （形状与成熟版一致，落点住本应用自己的数据根 —— 见 [`crate::archive`]）。
//! **原件在处理前先备份**：原地覆盖之后原文件就变样了，这一笔是它唯一的副本；
//! 失败与取消也留记录（`error` / `cancelled`），报告页扫 `*_meta.json`。
//!
//! # 还没做的（按成熟版的形状接着做，别当成"以后再说"）
//!
//! - **看门狗**：成熟版有 30 分钟上限、心跳丢失、10 分钟无进展就取消、卡死快照。
//!   我们这一版只有"用户在界面上按停止"与 Ctrl-C。
//!
//! # 退出码与 stderr 是对外契约
//!
//! 切片器只看得见**退出码**与 **stderr**：成功 `0`、处理失败或用户取消 `1`、
//! 输入/预设错 `2`。stderr **只写结论**：切片器把整段塞进它的错误对话框，
//! 多写一行就是把唯一有用的那行往下推（原口径实测过 30 行 INFO 埋掉真正原因）。
//!
//! ★ **切片器那一框到底吃什么**（2026-10-11 查了它的源码，见
//! `docs/HOOK-ERRORS-AND-MESSAGES.md`）：macOS 上它把钩子的 **stderr 整段**摆在
//! `Output:` 那一段里（所以"少写一行"是真的看得见的差别）；**Windows 上它根本不接管道**
//! （`bInheritHandles=false`，那个 `std_err` 形参压根没用），只显示命令 + `Error code: N`。
//! 于是"让切片器多显示 / 少显示"这件事，在 macOS 上靠我们写什么、在 Windows 上**做不到**。
//!
//! # 文案住哪
//!
//! **不在这里**。所有用户可见的句子都在 `postprocess/messages.toml`
//! （[`Reason`] + [`keys`]），这一层只决定"给谁看哪一面"：
//! 切片器看 `slicer` 那一面、界面与执行记录看 `text` 那一面。
//!
//! # 日志
//!
//! 这一趟的日志**单开一条流**：`<内部根>/logs/hook.log.<日期>`
//! （[`crate::obs::hook_log`]）——与界面那条 `supportease.log.<日期>` 分家，
//! 理由见那个模块头。失败时的结论行后面会跟一行**日志路径**（表里 `hook.log_path`）。

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use postprocess::diag::{messages, CancelToken, PostprocError};
use postprocess::ir::TowerRelocateModeIr;
use postprocess::pipeline::{self, IrProcessRequest, NoProgress, ProgressEvent, ProgressSink};
use postprocess::postproc::calibration;
use postprocess::postproc::disk::CollisionFacts;
use postprocess::postproc::tower_txn::{
    record_for_legacy_facts, TowerTxnAsk, TowerTxnAskOutcome, TowerTxnRecord, TowerTxnRelocation,
};

use crate::runtime::app_state::TowerRelocateMode;

use crate::archive::{ArchivePaths, Detail, FileFact, Meta, PipelineStatus, PipelineStep};
use crate::args::HookJob;

/// 成功。
pub const EXIT_OK: u8 = 0;
/// 跑到一半失败，或**用户按了停止**（成熟版把"取消"也归 1，我们跟它）。
pub const EXIT_FAILED: u8 = 1;
/// 输入或预设本身不可用（文件不在、预设读不出来、机型不匹配而没人回答）。
pub const EXIT_BAD_INPUT: u8 = 2;

/// 本层用到的**文案键**。句子本体住 `postprocess/messages.toml`，这里只引用名字。
///
/// ★ 为什么不就地写字符串常量：判据要把它们挨个拿去表里问"这条在不在"
/// （见 [`ALL_KEYS`]）。敲错一个键的表现是**用户眼前的框里**出现
/// `［未登记的文案 hook.xxx］`，那种错不该靠眼睛在 2000 行里找。
pub(crate) mod keys {
    pub const PRESET_MISSING: &str = "hook.preset_missing";
    pub const GCODE_MISSING: &str = "hook.gcode_missing";
    pub const GCODE_UNREADABLE: &str = "hook.gcode_unreadable";
    pub const MISMATCH_QUESTION: &str = "hook.mismatch_question";
    pub const MISMATCH_STOPPED: &str = "hook.mismatch_stopped";
    pub const MISMATCH_REFUSE: &str = "hook.mismatch_refuse";
    /// 这台机型已经停用（目录里没有它）⇒ 这一趟不跑
    pub const MACHINE_DISABLED: &str = "hook.machine_disabled";
    pub const CALIB_MODE_QUESTION: &str = "hook.calib_mode_question";
    pub const CALIB_STOPPED: &str = "hook.calib_stopped";
    /// 强制校准模式开着、但外形对不上任何一块校准板 ⇒ 停下（原文件不动）
    pub const CALIB_NOT_RECOGNIZED: &str = "hook.calib_not_recognized";
    /// 校准 3MF 里这一盘不是校准模型 ⇒ 问一句按不按普通模型继续
    pub const CALIB_NOT_MODEL_QUESTION: &str = "hook.calib_not_model_question";
    /// 上面的问句选了停下 / 超时 ⇒ 停下（原文件不动）
    pub const CALIB_NOT_MODEL_STOPPED: &str = "hook.calib_not_model_stopped";
    /// 没有界面可答复时的硬错出口
    pub const CALIB_NOT_MODEL: &str = "hook.calib_not_model";
    /* 挪塔那一问（2026-10-18）：设置页「智能塔位置」开着且真撞了才问；
    按真实碰撞原因分档，避免「压边缘带」也显示成「撞模型」 */
    pub const TOWER_RELOCATION_QUESTION: &str = "hook.tower_relocation_question";
    pub const TOWER_RELOCATION_QUESTION_FORBIDDEN: &str =
        "hook.tower_relocation_question_forbidden";
    pub const TOWER_RELOCATION_QUESTION_PRIME: &str = "hook.tower_relocation_question_prime";
    pub const TOWER_RELOCATION_QUESTION_BOTH: &str = "hook.tower_relocation_question_both";
    pub const TOWER_RELOCATION_QUESTION_NEEDED: &str = "hook.tower_relocation_question_needed";
    /// 挪完了、复检通过（成功句）
    pub const TOWER_RELOCATED_OK: &str = "hook.tower_relocated_ok";
    /// 挪完了、复检**仍然撞** ⇒ 停下（第二道闸）
    pub const TOWER_RELOCATED_STILL: &str = "hook.tower_relocated_still";
    /// 用户选了自己挪模型 / 那一问超时 ⇒ 停下
    pub const TOWER_RELOCATE_DECLINED: &str = "hook.tower_relocate_declined";
    /* 提问模态框上的按钮（2026-10-26）：按钮上的字同样是「用户读到的一句话」，
    英文界面下曾经整颗按钮是中文 —— 所以它们也进文案表，不写字面量 */
    pub const CHOICE_TOWER_RELOCATE: &str = "hook.choice_tower_relocate";
    pub const CHOICE_TOWER_RELOCATE_HINT: &str = "hook.choice_tower_relocate_hint";
    pub const CHOICE_TOWER_MODEL: &str = "hook.choice_tower_model";
    pub const CHOICE_TOWER_MODEL_HINT: &str = "hook.choice_tower_model_hint";
    pub const DEBUG_PLAN_STOPPED: &str = "hook.debug_plan_stopped";
    /// 调试那一问的坐标概要（两段「等待位 → 目标位」）
    pub const DEBUG_PLAN_SUMMARY: &str = "hook.debug_plan_summary";
    /// 同上，末尾多一句「测 N 遍」（`repeat > 1` 时才用这条）
    pub const DEBUG_PLAN_SUMMARY_REPEAT: &str = "hook.debug_plan_summary_repeat";
    pub const CHOICE_CALIB_PRINT: &str = "hook.choice_calib_print";
    pub const CHOICE_CALIB_PRINT_HINT: &str = "hook.choice_calib_print_hint";
    pub const CHOICE_CALIB_DIRECT: &str = "hook.choice_calib_direct";
    pub const CHOICE_CALIB_DIRECT_HINT: &str = "hook.choice_calib_direct_hint";
    /// V6 粗略校准板是否顺便测 Z 偏移的二选一问句与两个选项
    pub const V6_Z_CALIBRATION_QUESTION: &str = "hook.v6_z_calibration_question";
    pub const V6_Z_CALIBRATION_STOPPED: &str = "hook.v6_z_calibration_stopped";
    pub const CHOICE_V6_Z_WITH: &str = "hook.choice_v6_z_with";
    pub const CHOICE_V6_Z_WITH_HINT: &str = "hook.choice_v6_z_with_hint";
    pub const CHOICE_V6_Z_XY_ONLY: &str = "hook.choice_v6_z_xy_only";
    pub const CHOICE_V6_Z_XY_ONLY_HINT: &str = "hook.choice_v6_z_xy_only_hint";
    pub const CHOICE_CALIB_FORCE_PRINT: &str = "hook.choice_calib_force_print";
    pub const CHOICE_CALIB_FORCE_PRINT_HINT: &str = "hook.choice_calib_force_print_hint";
    pub const CHOICE_CALIB_NOT_MODEL_STOP: &str = "hook.choice_calib_not_model_stop";
    /* 耗材情形提醒（2026-12-09）：问句两档 + 两颗按钮，全是用户可见文案 */
    pub const TOWER_STYLE_QUESTION: &str = "hook.tower_style_question";
    pub const TOWER_STYLE_STOPPED: &str = "hook.tower_style_stopped";
    pub const MATERIAL_QUESTION_MIXED: &str = "hook.material_question_mixed";
    pub const MATERIAL_STOPPED: &str = "hook.material_stopped";
    pub const CHOICE_MATERIAL_STOP: &str = "hook.choice_material_stop";
    pub const CHOICE_MATERIAL_FORCE: &str = "hook.choice_material_force";
    /* 支撑设置预检（2027-01-02）：问句只说"要调整"，细节在说明页 */
    pub const SUPPORT_QUESTION: &str = "hook.support_question";
    pub const SUPPORT_STOPPED: &str = "hook.support_stopped";
    /// 板上根本没有不撞的塔位 ⇒ 停下
    pub const TOWER_RELOCATE_UNAVAILABLE: &str = "hook.tower_relocate_unavailable";
    /* 无稀疏层（2026-12-21）：压缩塔撞了之后的问句 / 成功 / 停下，全部独立于旧碰撞 */
    pub const NO_SPARSE_QUESTION: &str = "hook.no_sparse_question";
    pub const NO_SPARSE_DONE: &str = "hook.no_sparse_done";
    pub const NO_SPARSE_RELOCATED_OK: &str = "hook.no_sparse_relocated_ok";
    pub const NO_SPARSE_STOPPED: &str = "hook.no_sparse_stopped";
    pub const NO_SPARSE_TIMEOUT: &str = "hook.no_sparse_timeout";
    pub const NO_SPARSE_UNAVAILABLE: &str = "hook.no_sparse_unavailable";
    pub const NO_SPARSE_STILL: &str = "hook.no_sparse_still";
    /* 校准件那一趟的两种成功结论（`print` = 打印件保留 / `direct` = 去掉打印件）——
     * 界面与报告读同一组键，见 `hook::calib_done_line` */
    pub const CALIB_DONE_PRINT: &str = "hook.calib_done_print";
    pub const CALIB_DONE_DIRECT: &str = "hook.calib_done_direct";
    pub const CANCELLED: &str = "hook.cancelled";
    pub const STALLED: &str = "hook.stalled";
    pub const OVERRUN: &str = "hook.overrun";
    pub const OK: &str = "hook.ok";
    pub const WARNING: &str = "hook.warning";
    pub const ARCHIVE_UNAVAILABLE: &str = "hook.archive_unavailable";
    pub const ARCHIVE_BACKUP_FAILED: &str = "hook.archive_backup_failed";
    pub const ARCHIVE_OUTPUT_FAILED: &str = "hook.archive_output_failed";
    pub const ARCHIVE_FACT_FAILED: &str = "hook.archive_fact_failed";
    pub const ARCHIVE_SHA_FAILED: &str = "hook.archive_sha_failed";
    pub const ARCHIVE_META_FAILED: &str = "hook.archive_meta_failed";
    pub const ARCHIVE_SNAPSHOT_FAILED: &str = "hook.archive_snapshot_failed";
    pub const ARCHIVE_DIAG_FAILED: &str = "hook.archive_diag_failed";
    pub const LINE_FAILED: &str = "hook.line.failed";
    pub const LINE_FAILED_NOCODE: &str = "hook.line.failed_nocode";
    pub const LINE_STOPPED: &str = "hook.line.stopped";
    pub const LINE_CANCELLED: &str = "hook.line.cancelled";
    pub const LOG_PATH: &str = "hook.log_path";
}

/// 本层用到的**全部**键（判据遍历它）。
///
/// 加新键时**这里也要加** —— 这是本文件唯一一处"两处都改"的地方，判据
/// `every_key_the_hook_uses_exists_in_the_table` 负责咬住"表里有没有这条"，
/// 而"这个数组有没有漏"由 reviewer 看 diff（漏了只是那条键少一层保护，不会撒谎）。
#[cfg(test)]
const ALL_KEYS: &[&str] = &[
    keys::PRESET_MISSING,
    keys::GCODE_MISSING,
    keys::GCODE_UNREADABLE,
    keys::MISMATCH_QUESTION,
    keys::MISMATCH_STOPPED,
    keys::MISMATCH_REFUSE,
    keys::MACHINE_DISABLED,
    keys::CALIB_MODE_QUESTION,
    keys::CALIB_STOPPED,
    keys::CALIB_NOT_RECOGNIZED,
    keys::CALIB_NOT_MODEL_QUESTION,
    keys::CALIB_NOT_MODEL_STOPPED,
    keys::CALIB_NOT_MODEL,
    keys::CHOICE_CALIB_FORCE_PRINT,
    keys::CHOICE_CALIB_FORCE_PRINT_HINT,
    keys::CHOICE_CALIB_NOT_MODEL_STOP,
    keys::V6_Z_CALIBRATION_QUESTION,
    keys::V6_Z_CALIBRATION_STOPPED,
    keys::CHOICE_V6_Z_WITH,
    keys::CHOICE_V6_Z_WITH_HINT,
    keys::CHOICE_V6_Z_XY_ONLY,
    keys::CHOICE_V6_Z_XY_ONLY_HINT,
    keys::MATERIAL_QUESTION_MIXED,
    keys::MATERIAL_STOPPED,
    keys::CHOICE_MATERIAL_STOP,
    keys::CHOICE_MATERIAL_FORCE,
    keys::SUPPORT_QUESTION,
    keys::SUPPORT_STOPPED,
    keys::CALIB_DONE_PRINT,
    keys::CALIB_DONE_DIRECT,
    keys::CANCELLED,
    keys::STALLED,
    keys::OVERRUN,
    keys::OK,
    keys::WARNING,
    keys::ARCHIVE_UNAVAILABLE,
    keys::ARCHIVE_BACKUP_FAILED,
    keys::ARCHIVE_OUTPUT_FAILED,
    keys::ARCHIVE_FACT_FAILED,
    keys::ARCHIVE_SHA_FAILED,
    keys::ARCHIVE_META_FAILED,
    keys::ARCHIVE_SNAPSHOT_FAILED,
    keys::ARCHIVE_DIAG_FAILED,
    keys::LINE_FAILED,
    keys::LINE_FAILED_NOCODE,
    keys::LINE_STOPPED,
    keys::LINE_CANCELLED,
    keys::LOG_PATH,
    keys::DEBUG_PLAN_SUMMARY,
    keys::DEBUG_PLAN_SUMMARY_REPEAT,
];

/// 一条「原因」：**文案键 + 具名参数**，句子按面现场渲染（界面 / 切片器 / 记录 / 日志）。
///
/// # 为什么不是一个拼好的 `String`（旧形态）
///
/// 同一条错误要在几个面上说不同的话（表里的 `text` 与 `slicer`）。拼成字符串之后就只剩
/// **反着拆**这一条路 —— 旧版 `split_code` 就是干这个的：扫全文取"最后一个像 `E_*_NNN`
/// 的 token"当码、再裁掉前缀当原因。它是 2026-10-09 那个 bug（界面只显示错误码、不显示
/// 原因）的补丁，而它自己又带来了新噪音（两层码糊在一句里，`处理失败 [E_CFG_INVALID_001]：
/// 配置无效: E_GCODE_BOUNDARY_001: …` —— 外层是变体名、里层才是真因，用户两边都读不懂）。
///
/// 现在：**码与参数一路是结构化的**，句子只在要给人看的那一刻从表里渲出来。
#[derive(Debug, Clone, PartialEq)]
pub struct Reason {
    key: &'static str,
    params: Vec<(&'static str, String)>,
}

impl Reason {
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            params: Vec::new(),
        }
    }

    /// 带上一个占位符的值（表里 `{名字}`）。
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.params.push((name, value.into()));
        self
    }

    pub fn key(&self) -> &'static str {
        self.key
    }

    /// 对外稳定错误码 —— **由表里那条自己说了算**：条目写了 `code` 就用它，
    /// 键本身就是码（`E_*`）就按键算，零件条目（`boundary.*`）没有码。
    ///
    /// ★ 于是"这一档给不给码"是**数据**，不是散在各处的 if：
    /// 用户自己按的停止（`hook.cancelled`）没写 `code` ⇒ 界面不摆码；
    /// 看门狗那两条写了 ⇒ 摆（那种停不是用户按的，报问题要能对上号）。
    pub fn code(&self) -> Option<String> {
        messages::code_of(self.key)
    }

    /// 本程序里给用户看的那一句（界面模态框、执行记录、日志）。
    pub fn text(&self) -> String {
        messages::text(self.key, &self.as_refs())
    }

    /// 给**切片器**那一行的口径（表里的 `slicer`，缺省 = [`Self::text`]）。
    pub fn slicer(&self) -> String {
        messages::slicer(self.key, &self.as_refs())
    }

    /// 这条原因的**具名参数**（原始事实，不是词）。
    ///
    /// 归档那一侧要把它们原样记进 `_meta.json` 的 `errorArgs`：报告页读记录时
    /// 按**当时**的参数与**当前**语言重说一遍（2026-10-31）。存句子 = 把那一刻的
    /// 语言冻进账里，切到日语/英语也只会看到写记录时的中文。
    pub fn params(&self) -> &[(&'static str, String)] {
        &self.params
    }

    fn as_refs(&self) -> Vec<(&str, &str)> {
        self.params.iter().map(|(k, v)| (*k, v.as_str())).collect()
    }
}

/// 三档：谁的责任（退出码与界面说法都按它分，见模块头）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookErrorKind {
    /// 输入/预设不可用 —— 还没碰过用户的文件，原文件一字未动。
    BadInput,
    /// 处理失败 —— 内核的 `.part` 已经丢掉，原文件没被覆盖（write 步之前就返回了）。
    Failed,
    /// 用户（或 Ctrl-C / 看门狗）在半路叫停 —— 同上，原文件没被覆盖。
    Cancelled,
}

/// 一次钩子作业为什么没成。**文案不属于这里** —— 它只带 [`Reason`]（键 + 参数）。
#[derive(Debug, Clone)]
pub struct HookError {
    kind: HookErrorKind,
    reason: Reason,
    /// **碰撞那一份事实**（2026-10-18；只有 `E_GCODE_COLLISION_001` 那一趟有）。
    ///
    /// 它不进文案、不进码 —— 是给执行记录那一格用的（报告页据此给建议 + 画俯视图）。
    /// 别的失败一律 `None`（于是"这条失败记录有没有俯视图"是数据说了算）。
    ///
    /// ★ `Box`：这一份带几百个冲突点，内联会把 `HookError` 撑到几百字节 ——
    /// 于是每个 `Result<Outcome, HookError>` 都跟着变大（clippy `result_large_err`
    /// 当场红，内核那个 `PostprocError::Collision` 也是同一个原因装箱）。
    collision: Option<Box<postprocess::postproc::disk::collision::CollisionFacts>>,
    /// **撞塔那一趟的挪塔记录**（2026-11-04）—— 与 `collision` 同一档：只有走到
    /// 撞塔那一步才有，别的失败一律 `None`。
    ///
    /// ★ 为什么挂在错误上而不是另开一条旁路：失败出口（`run` → `run_with_channel`）
    ///   之间只传这个 `Result`，`relocation` 是**失败的原因之一**（"摆不下 / 挪了还撞"），
    ///   它本来就该跟原因一起走。`Box` 的理由同 `collision`：撑大 `HookError` 会让
    ///   每个 `Result<Outcome, HookError>` 一起变大（clippy `result_large_err`）。
    relocation: Option<Box<crate::archive::RelocationRecord>>,
    /// **无稀疏层这一趟的记录**（开/关档与归档都读它）。
    no_sparse: Option<Box<postprocess::postproc::compact_tower::CompactTowerRecord>>,
    /// **越界那一趟的俯视几何**（2026-11-19；只有 `E_GCODE_BOUNDARY_00x` 有）。
    ///
    /// 与 `collision` / `relocation` 同一档、同一条理由：它是"为什么没成"的一部分，
    /// 失败出口只传这个 `Result`，报告页与弹窗那两处都从它取（不是各算一遍）。
    boundary: Option<Box<crate::archive::BoundaryRecord>>,
    /// 越界判的是原文模型还是生成的涂胶路径（`PostprocError::Boundary` 带上来的事实）。
    boundary_subject: Option<postprocess::diag::BoundarySubject>,
    /// 越界判据用的是哪一份允许范围，内核带出来的事实。
    boundary_limit: Option<postprocess::diag::BoundaryLimit>,
    /// 真正越界的那一点（判据坐标系）；界面只标它所在的那一块模型。
    boundary_point: Option<[f64; 2]>,
}

impl HookError {
    pub fn bad_input(reason: Reason) -> Self {
        Self {
            kind: HookErrorKind::BadInput,
            reason,
            collision: None,
            relocation: None,
            no_sparse: None,
            boundary: None,
            boundary_subject: None,
            boundary_limit: None,
            boundary_point: None,
        }
    }

    pub fn failed(reason: Reason) -> Self {
        Self {
            kind: HookErrorKind::Failed,
            reason,
            collision: None,
            relocation: None,
            no_sparse: None,
            boundary: None,
            boundary_subject: None,
            boundary_limit: None,
            boundary_point: None,
        }
    }

    /// 「停下」这一档：用户按的停止 / Ctrl-C / 看门狗叫停 —— 界面说「已停止」，
    /// 不是「失败」（名字不叫 `cancelled` 是因为它和下面的判定 [`Self::cancelled`]
    /// 会撞名：Rust 的同名方法不允许两个签名）。
    pub fn stopped(reason: Reason) -> Self {
        Self {
            kind: HookErrorKind::Cancelled,
            reason,
            collision: None,
            relocation: None,
            no_sparse: None,
            boundary: None,
            boundary_subject: None,
            boundary_limit: None,
            boundary_point: None,
        }
    }

    /// 碰撞那一趟的事实（**只有** `E_GCODE_COLLISION_001` 会带）——
    /// 报告页据此给"往哪挪多少"的建议并画俯视图。
    pub fn collision(&self) -> Option<&postprocess::postproc::disk::collision::CollisionFacts> {
        self.collision.as_ref().map(|b| b.as_ref())
    }

    /// 把撞塔那一趟的挪塔记录挂上来（2026-11-04，链式构造：`e.with_relocation(r)`）。
    ///
    /// 失败出口要把"本来想挪到哪 / 挪了还撞"带给界面 —— 那条结算消息里
    /// `FinishedPayload.relocation` 读的就是它。
    pub fn with_relocation(mut self, record: crate::archive::RelocationRecord) -> Self {
        self.relocation = Some(Box::new(record));
        self
    }

    /// 撞塔那一趟的挪塔记录（没走到那一步 ⇒ `None`）。
    pub fn relocation(&self) -> Option<&crate::archive::RelocationRecord> {
        self.relocation.as_ref().map(|b| b.as_ref())
    }

    /// 无稀疏层这一趟的记录（没走到/开关关着 ⇒ `None`）。
    pub fn no_sparse(&self) -> Option<&postprocess::postproc::compact_tower::CompactTowerRecord> {
        self.no_sparse.as_ref().map(|b| b.as_ref())
    }

    pub fn with_no_sparse(
        mut self,
        record: postprocess::postproc::compact_tower::CompactTowerRecord,
    ) -> Self {
        self.no_sparse = Some(Box::new(record));
        self
    }

    /// 把越界那一趟的几何挂上来（链式构造；`None` 原样返回）。
    pub fn with_boundary_opt(mut self, record: Option<crate::archive::BoundaryRecord>) -> Self {
        self.boundary = record.map(Box::new);
        self
    }

    /// 越界那一趟的几何（不是越界 ⇒ `None`）。
    pub fn boundary(&self) -> Option<&crate::archive::BoundaryRecord> {
        self.boundary.as_ref().map(|b| b.as_ref())
    }

    pub fn exit_code(&self) -> u8 {
        match self.kind {
            HookErrorKind::BadInput => EXIT_BAD_INPUT,
            HookErrorKind::Failed | HookErrorKind::Cancelled => EXIT_FAILED,
        }
    }

    /// 界面据此决定那一屏说什么：取消不是"失败"。
    pub fn cancelled(&self) -> bool {
        self.kind == HookErrorKind::Cancelled
    }

    pub fn reason(&self) -> &Reason {
        &self.reason
    }

    /// 「用户自己按的停止」那一条：Ctrl-C 与界面上的停止按钮都归它。
    ///
    /// ★ 2026-10-17 改口径：以前它是**无码**的（"那是他的选择，不是错误"），于是日志里
    /// 那一行是 `code=""` —— 恰恰是最常出现的那一行搜不到东西。现在给
    /// `W_SYS_CANCELLED_001`：仍然是"停下"不是"故障"（`W_` 打头、退出码与原来一样），
    /// 但照着码能查到它是什么。见 `messages.toml` 表头那三档前缀。
    pub fn user_cancelled() -> Self {
        Self::stopped(Reason::new(keys::CANCELLED))
    }

    /// 把"哪一档"改成**输入/预设错**（退出码 2）。
    ///
    /// 为什么需要它：同一个内核错误会出现在两个位置 —— 预设加载那一步失败是
    /// **输入不可用**（`E_TOML_PARSE_001` / `E_CFG_PARSE_001` 都从那儿出），
    /// 而管线里跑出来的失败是**处理失败**。退出码按**发生的位置**分、不按错误类型分
    /// （与内核 `main.rs` 模块头同一条口径：按变体分会把"模型超出打印边界"报成"配置错"）。
    pub fn as_bad_input(mut self) -> Self {
        self.kind = HookErrorKind::BadInput;
        self
    }

    /// 界面那一屏要的两件：**原因**（人话）与**稳定错误码**。
    ///
    /// 旧版在这里做字符串拆解（[`Reason`] 的文档里登记了那段历史）。现在两件都是现成的：
    /// 原因按面渲一遍，码问表要 —— 于是"人话里夹着码"这种形态**构造不出来**。
    pub fn describe(&self) -> (String, Option<String>) {
        (self.reason.text(), self.reason.code())
    }
}

/// 内核错误 → 钩子错误：**码与参数原样搭过来**（换面重渲时用的是同一份事实）。
///
/// 内核那个 `Cancelled` 例外：它只说"有人叫停了"，而这一层知道那是用户按的还是 Ctrl-C ——
/// 统一说 [`keys::CANCELLED`] 那句（两边本来就是同一件事：这一盘没做，文件没动）。
impl From<PostprocError> for HookError {
    fn from(e: PostprocError) -> Self {
        match e {
            PostprocError::Cancelled { .. } => HookError::user_cancelled(),
            other => {
                /* 碰撞那一份事实**原样搭过来**（它不在文案里，只能在转换这一层接住） */
                let collision = other.collision_facts().cloned().map(Box::new);
                let no_sparse = other.no_sparse_record().cloned().map(Box::new);
                /* 越界判的是模型还是涂胶路径：决定俯视图要不要画笔尖那一层 */
                let boundary_subject = match &other {
                    PostprocError::Boundary { subject, .. } => Some(*subject),
                    _ => None,
                };
                let boundary_limit = match &other {
                    PostprocError::Boundary { limit, .. } => Some(*limit),
                    _ => None,
                };
                let boundary_point = match &other {
                    PostprocError::Boundary {
                        point: Some((x, y)),
                        ..
                    } => Some([*x, *y]),
                    _ => None,
                };
                let key = other.code();
                let reason = other
                    .params()
                    .into_iter()
                    .fold(Reason::new(key), |r, (name, value)| r.with(name, value));
                let mut e = HookError::failed(reason);
                e.collision = collision;
                e.no_sparse = no_sparse;
                e.boundary_subject = boundary_subject;
                e.boundary_limit = boundary_limit;
                e.boundary_point = boundary_point;
                e
            }
        }
    }
}

impl std::fmt::Display for HookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason.text())
    }
}

/* ---------- 模型俯视几何（2026-10-27）---------- */

/// **成功那一趟**：IR 终态在手，床按 gcode 的 `; printable_area` 认（与碰撞检测同一口径）。
fn model_map_of(
    content: &[String],
    ir: &postprocess::ir::Ir,
) -> Option<postprocess::postproc::disk::collision::ModelMapFacts> {
    postprocess::postproc::disk::model_map_facts(content, ir)
}

/// **失败 / 取消那一趟**：没有 IR 终态，只能借用"当时那份 IR"的机器维度（机型维度 +
/// 禁区）；`; printable_area` 由内核那一侧自己认（`model_map_facts` 第一步就是它）。
///
/// 用 borrowed IR 而不是重跑一遍 IR 构建：这一层要的只有 `Machine` 那几格，
/// 而 IR 构建是"读预设 + 两层校验 + 1,130 行映射"——为画一张图去重跑它不值得。
fn model_map_from(
    content: &[String],
    ir: Option<&postprocess::ir::Ir>,
) -> Option<postprocess::postproc::disk::collision::ModelMapFacts> {
    ir.and_then(|ir| model_map_of(content, ir))
}

/* ---------- 越界那一趟的俯视几何（2026-11-19）---------- */

/// 越界失败的几何：**判据用的允许范围** + **每块模型的轮廓与建议位移**。
///
/// 只有带 `BoundaryLimit` 事实的失败会带这一格；别的失败一律 `None`。
/// 允许范围直接消费内核给的事实，不按错误码在这里另立一套。
fn boundary_record(
    err: &HookError,
    ir: Option<&postprocess::ir::Ir>,
    content: &[String],
) -> Option<crate::archive::BoundaryRecord> {
    use postprocess::postproc::disk::collision::Box4;

    let ir = ir?;
    let machine = &ir.machine;
    use postprocess::diag::BoundaryLimit;
    let limit = match err.boundary_limit? {
        BoundaryLimit::Machine => Box4 {
            x_min: machine.min_x,
            x_max: machine.max_x,
            y_min: machine.min_y,
            y_max: machine.max_y,
        },
        BoundaryLimit::Glue => Box4 {
            x_min: machine.glue_min_x,
            x_max: machine.glue_max_x,
            y_min: machine.glue_min_y,
            y_max: machine.glue_max_y,
        },
    };
    /* 只有逐行闸在涂胶路径上判的那一趟才带笔偏移；早检判原文模型时没有涂胶路径 */
    use postprocess::diag::BoundarySubject;
    let pen = match err.boundary_subject {
        Some(BoundarySubject::Glue) => Some((ir.toolhead.x_offset, ir.toolhead.y_offset)),
        _ => None,
    };
    /* 一块模型一条轮廓 + 一个建议位移（越界那块才挪得动 —— 见内核） */
    let pieces = postprocess::postproc::disk::model_pieces_beyond(
        content,
        ir,
        &limit,
        pen,
        err.boundary_point.map(|[x, y]| (x, y)),
    );
    /* 塔的位置也是内核事实：按碰撞口径的保守框算（tower_height=0）。
    即使这一趟没用塔，预设里的落笔位也要画出来 —— 报告页那一栏本来就这么显示。 */
    let local = postprocess::postproc::tower::calculate_tower_bbox(
        &ir.wiping.outer_structure,
        ir.sheath.base_expand,
        ir.rib.extra_length,
        ir.rib.width,
        0.0,
        ir.machine.nozzle_diameter,
        ir.machine.first_layer_height,
    );
    let tower_bbox = Some(Box4 {
        x_min: ir.wiping.wiper_x,
        x_max: ir.wiping.wiper_x + local.width(),
        y_min: ir.wiping.wiper_y,
        y_max: ir.wiping.wiper_y + local.height(),
    });
    Some(crate::archive::BoundaryRecord {
        limit,
        /* `None` ⇒ 界面不画笔尖轮廓，也不按笔偏移裁红区 */
        pen: pen.map(|(x, y)| [x, y]),
        /* 真正越界的那一点，界面只标它所在的那一块 */
        offender: err.boundary_point,
        tower_bbox,
        tower_shape: Some(crate::archive::BoundaryTower {
            outer_structure: ir.wiping.outer_structure.clone(),
            body_mm: 19.58,
            rib_width: ir.rib.width,
            rib_extra_length: ir.rib.extra_length,
            rib_fillet_wall: ir.rib.fillet_wall,
            sheath_base_expand: ir.sheath.base_expand,
        }),
        pieces,
    })
}

impl std::error::Error for HookError {}

/// 成功产物。
#[derive(Debug, Clone)]
pub struct Outcome {
    /// 处理后的 G-code 落点（原地覆盖时就是输入那一份）。
    pub output: PathBuf,
    pub elapsed_ms: u128,
    /// 内核给的警告：**逐条给用户看**（不是日志）—— 比如"这一盘没有支撑"。
    ///
    /// 存的是**指代**（键 + 参数）而不是句子：归档要活过语言切换（见
    /// [`messages::MessageRef`]）。要显示时调 `.text()`，按这一趟的语言渲。
    pub warnings: Vec<messages::MessageRef>,
    /// 打印时间估算**交出去**了（这一趟没算）：交给常驻进程补全。
    /// `None` = 这一趟已经自己算完（或压根不需要）。
    pub deferred_print_time: Option<DeferredPrintTime>,
    /// 结果读数（界面「结果 · 成功」那几格）—— 见 [`result_facts`]。
    pub result: crate::hook_ipc::ResultFacts,
    /// 校准件那一趟选了哪种跑法（`print` / `direct`）；不是校准件 = `None`。
    /// 结论里带上它，界面与报告才能把两种成功分开说。
    pub calib_choice: Option<String>,
    /// **挪塔记录**（2026-10-18）：这一趟挪过塔就是 `Some`（`verified` 一定是 `true` ——
    /// 挪完仍撞那一趟走的是错误出口）。结论句与归档都读它。
    pub relocation: Option<crate::archive::RelocationRecord>,
    /// 无稀疏层这一趟的记录（开关关着 / 没走这条路 = `None`）。
    pub no_sparse_tower: Option<postprocess::postproc::compact_tower::CompactTowerRecord>,
    /// 统一擦料塔事务记录。
    pub tower_txn: Option<TowerTxnRecord>,
}

/// 一条"待补全的打印时间"。
#[derive(Debug, Clone)]
pub struct DeferredPrintTime {
    /// 记录 id（= `_meta.json` 文件名去掉后缀，全树唯一）。
    pub record_id: String,
    /// 输出 G-code 的落点（估算要读它）。
    pub output: PathBuf,
}

/// 问用户一件事（目前只有"机型不匹配怎么办"）。
///
/// 有没有界面由调用方给：界面那一半住 [`crate::hook_ui`]（弹一屏、等答复、超时算"不跑"），
/// 没有界面时用 [`MismatchPolicy::Refuse`] —— **不猜**。
pub trait Asker {
    /// 返回 `true` = 继续跑，`false` = 不跑。
    fn confirm(&mut self, question: &str) -> bool;

    /// 耗材情形那一问：返回 `false` = 用户停下 / 超时。
    ///
    /// 默认实现给没有界面的路径：不替用户决定，按继续处理（那一路本来就没有问句）。
    fn ask_material(&mut self, _question: &str, _danger: bool) -> bool {
        true
    }

    /// 多耗材塔样式提醒（十字塔 → 建议切片器式）：返回 `false` = 用户停下 / 超时。
    /// 没有界面的路径默认按继续处理。
    fn ask_tower_style(&mut self, _question: &str) -> bool {
        true
    }

    /// 支撑设置预检那一问：返回 `false` = 用户停下 / 超时。
    ///
    /// 默认实现给没有界面的路径：不替用户决定，按继续处理（那一路本来就没有问句）。
    fn ask_support(&mut self, _question: &str, _danger: bool) -> bool {
        true
    }

    /// 校准件那一问：选「先打印，再校准」/「直接校准」。
    ///
    /// 返回被选中的 id（`print` / `direct`）；`None` = 没有界面 / 超时 / 用户按了停止 ——
    /// 由调用方决定收场（**停下**，与机型那一问同一条）。
    ///
    /// 默认实现给"没有界面"那一档用：不会替用户决定，一律 `None`。
    fn ask_calibration(&mut self, _question: &str) -> Option<String> {
        None
    }

    /// 调试那一问（2026-11-11）：这一趟测落笔 / 收笔 / 两个都测。
    ///
    /// 返回被选中的 id；`None` = 没有界面 / 超时 —— 那时**不拦**，
    /// 按偏好里存的那一组跑（调试本来就是自己人用）。
    fn ask_debug_plan(&mut self, _question: &str) -> Option<String> {
        None
    }
}

/// 失败出口的统一事务记录（压缩记录直接转换；非压缩由碰撞事实 + 挪塔记录合成）。
fn failure_tower_txn(
    err: &HookError,
    collision: Option<&CollisionFacts>,
    relocation: Option<&crate::archive::RelocationRecord>,
) -> Option<TowerTxnRecord> {
    if let Some(rec) = err.no_sparse() {
        return Some(TowerTxnRecord::from_compact(rec));
    }
    let facts = collision?;
    let mut rec = record_for_legacy_facts(
        facts.clone(),
        relocation.and_then(|r| r.to),
        relocation.map(|r| r.from).unwrap_or([0.0, 0.0]),
        0.0,
    );
    if let Some(r) = relocation {
        let before = rec.collision.clone();
        rec.relocation = Some(TowerTxnRelocation {
            choice: r.choice.clone(),
            from: r.from,
            to: r.to,
            moved_mm: r.moved_mm.unwrap_or(0.0),
            verified: r.verified,
            before,
        });
    }
    Some(rec)
}

/// 内核那三档 → 交互侧那三档（2026-11-04）。
///
/// ★ 逐档列出、**不许** `_ => Off`：内核与客户端各有一份枚举（内核不许反向依赖
///   客户端），所以这种转换函数是唯一的对账点，糊一个兜底臂就等于给"新档位"留了个
///   静默变"关"的后门。
fn tower_mode_of(mode: TowerRelocateModeIr) -> TowerRelocateMode {
    match mode {
        TowerRelocateModeIr::Off => TowerRelocateMode::Off,
        TowerRelocateModeIr::Auto => TowerRelocateMode::Auto,
        TowerRelocateModeIr::Ask => TowerRelocateMode::Ask,
    }
}

/// **把内核那条"撞了"换成这一问的三句话之一**（2026-10-18 方案 B）。
///
/// 内核只回 `Collision`，它不知道用户答了什么 —— 而"自己挪 / 摆不下 / 挪了还撞"
/// 这三句的分派依据正是**这一趟落下的记录**（交互侧知识），所以留在这里。
/// ★ 句子与参数与改造前一字不差（码在 `messages.toml`，这里只挑键）。
fn tower_failure_error(
    record: &crate::archive::RelocationRecord,
    facts: CollisionFacts,
) -> HookError {
    let reason = if record.verified == Some(false) {
        /* 挪了还撞：把这趟的四个数如实说出来（与改造前同一串参数） */
        let to = record.to.unwrap_or(record.from);
        Reason::new(keys::TOWER_RELOCATED_STILL)
            .with("fromX", format!("{:.1}", record.from[0]))
            .with("fromY", format!("{:.1}", record.from[1]))
            .with("toX", format!("{:.1}", to[0]))
            .with("toY", format!("{:.1}", to[1]))
            .with("moved", format!("{:.1}", record.moved_mm.unwrap_or(0.0)))
            .with("count", facts.conflict_count.to_string())
    } else if record.choice == "unavailable" {
        Reason::new(keys::TOWER_RELOCATE_UNAVAILABLE)
            .with("count", facts.conflict_count.to_string())
    } else {
        Reason::new(keys::TOWER_RELOCATE_DECLINED).with("count", facts.conflict_count.to_string())
    };
    let mut err = HookError::failed(reason);
    err.collision = Some(Box::new(facts));
    err
}

/// **无稀疏层碰撞的三句停下文案**（与旧撞塔同构：按这一趟的记录挑键）。
fn compact_failure_error(
    record: &postprocess::postproc::compact_tower::CompactTowerRecord,
) -> HookError {
    let reason = match record.relocation.as_ref() {
        Some(rel) if rel.verified == Some(false) => {
            let to = rel.to.unwrap_or(rel.from);
            Reason::new(keys::NO_SPARSE_STILL)
                .with("fromX", format!("{:.1}", rel.from[0]))
                .with("fromY", format!("{:.1}", rel.from[1]))
                .with("toX", format!("{:.1}", to[0]))
                .with("toY", format!("{:.1}", to[1]))
                .with("moved", format!("{:.1}", rel.moved_mm))
        }
        Some(rel) if rel.choice == "unavailable" => Reason::new(keys::NO_SPARSE_UNAVAILABLE),
        /* 超时那一问其实搜到了安全塔位（候选在 `relocation.candidate` 里），只是用户没选 ——
        不能说成"板上没有安全位置" */
        Some(rel) if rel.choice == "timeout" => Reason::new(keys::NO_SPARSE_TIMEOUT),
        _ => Reason::new(keys::NO_SPARSE_STOPPED),
    };
    HookError::failed(reason).with_no_sparse(record.clone())
}

/// 机型不匹配时怎么处置。
pub enum MismatchPolicy<'a> {
    /// 有界面：问一句（超时 / 不答 = 不跑）。
    Ask(&'a mut dyn Asker),
    /// 没界面：**不替用户决定**，直接报错说清两边机型（退出码 2）。
    Refuse,
}

/// 「只给界面看」的那几条消息往哪儿去（与 [`MismatchPolicy`] 同一个形状：有没有界面在这儿分）。
///
/// 为什么不并进 `sink`：`sink` 是**内核的**进度出口（`ProgressSink`，回答"现在在做什么"），
/// 而"这台机型 / 这种耗材 / 这份多大"是界面左栏那张表要摆的东西 —— 内核不该知道有那张表。
pub enum UiLine<'a> {
    /// 有界面：推过去（`run_with_channel` 给的就是它）
    Send(&'a crate::hook_ipc::Client),
    /// 没有界面：什么都不做（判据 / 极端情况那条路）
    Silent,
}

impl<'a> UiLine<'a> {
    fn send(&self, msg: crate::hook_ipc::FromHook) {
        match self {
            Self::Send(client) => client.send(&msg),
            Self::Silent => {}
        }
    }

    /// 那条通道（`Silent` 时没有）。给"机型那一问之后还要再问一句"用 ——
    /// `MismatchPolicy` 里那次 `&mut` 借用到不了下面。
    fn client(&self) -> Option<&'a crate::hook_ipc::Client> {
        match self {
            Self::Send(client) => Some(client),
            Self::Silent => None,
        }
    }
}

/// 开场那几个事实（界面左栏那张表）。**从 IR 与输入正文里取，不重新解析任何东西**。
fn facts_from(
    ir: &postprocess::ir::Ir,
    raw: &str,
    file_size_bytes: u64,
) -> crate::hook_ipc::FactsPayload {
    /* 输入头里那几格**读文件那一刻就认**（2026-10-14 作者：「它怎么就不显示那一个喷嘴层高…
    肯定获取得到」）—— 喷嘴 / 层高 / 切片软件版本都写在头的 `;` 注释里，不必等 pass1。
    原来它们只在 pass1 的逐行循环里认，而这张表**开场就推给界面**（pass1 还没跑），
    于是真机上一直是 `—`，跑完也不补。
    取值口径（谁优先）：**这份文件自报的**（头行）> IR（预设里的；真预设的 `[toolhead]`
    段本来就不含这两项，所以通常是 0）> `0`（界面摆 `—`，见 `baseGroup`）。 */
    let head = postprocess::postproc::head_facts::read_head_facts(raw);
    let material_facts = material_facts_for(ir, raw.lines());
    let filament_type = if material_facts.effective_material.is_empty() {
        ir.filament.filament_type.clone()
    } else {
        material_facts.effective_material.clone()
    };
    crate::hook_ipc::FactsPayload {
        gcode_machine: ir.machine.gcode_machine_type.clone(),
        preset_machine: ir.machine.machine_type.clone(),
        filament_type,
        material_facts,
        support_settings: support_settings_for(ir, raw),
        file_size_bytes,
        nozzle_diameter: head.nozzle_diameter.unwrap_or(ir.machine.nozzle_diameter),
        layer_height: head.layer_height.unwrap_or(ir.machine.typical_layer_height),
        /* 这两格给「切片与预估」那一栏（跑着的时候就摆）：都来自预设这份 IR ——
         * 涂胶速度的换算与归档同一条（`archive::glue_speed_of`） */
        glue_speed: Some(crate::archive::glue_speed_of(ir)),
        /* 切片软件：**带版本号的完整串**头里就有（`; BambuStudio 02.08.02.60`）——
        跑着的时候那格就摆它，与跑完 `result.slicer` 同形同源（作者 2026-10-14 问的那句）。
        头里没有（别的切片器 / 被裁过）⇒ 退回预设里那个名字，比空着强 */
        slicer: Some(
            head.slicer_version
                .unwrap_or_else(|| ir.filament.slicer.clone()),
        ),
        /* 切片器自报的预估总时长（输入头里 `; total estimated time` 那一行）：
         * 跑着的时候那一格摆它；跑完换成内核重算的（`result.printTimeSeconds`） */
        slicer_print_time_seconds: postprocess::postproc::printtime::slicer_estimated_seconds(raw),
        /* 点位测试那一趟：动作参数一开场就带给界面（开跑前的「说明」页要摆全）。
         * 正常那一趟 IR 里没有这一格 ⇒ `None`，界面照旧只摆机型与切片两栏 */
        debug: ir.debug.clone(),
        /* 落点在 `run()` 里按 `--Toml` 补（`facts_from` 手里没有 job） */
        preset_path: None,
    }
}

/// 耗材事实的唯一出口：读 G-code 头 + 按「仅涂模型接触区域」开关清零提醒
/// （开场表与成功 / 失败两笔归档都走这一条，结果屏与回放同口径）。
fn material_facts_for<'a>(
    ir: &postprocess::ir::Ir,
    lines: impl IntoIterator<Item = &'a str>,
) -> postprocess::postproc::material_facts::MaterialFacts {
    let mut facts = postprocess::postproc::material_facts::read_material_facts_lines(lines);
    facts.clear_material_notice(ir.glue.contact_region_only);
    facts
}

/// 支撑设置事实的唯一出口：读 G-code 头 + 按开关写入提醒档位。
fn support_settings_for(
    ir: &postprocess::ir::Ir,
    raw: &str,
) -> postprocess::postproc::support_facts::SupportSettingsFacts {
    let mut facts = postprocess::postproc::support_facts::read_support_settings(raw);
    facts.contact_region_only = ir.glue.contact_region_only;
    let issues =
        postprocess::postproc::support_facts::support_issues(&facts, ir.glue.contact_region_only);
    facts.notice = postprocess::postproc::support_facts::notice_of(&issues);
    facts
}

/// 这一趟 `--Toml` 指的预设落点（界面长按结果 hero → 打开该预设「修改参数」时要认这份）：
/// 落在用户根下给相对路径（`presets-local/…`，与本地预设表同键），否则给绝对路径。
///
/// ★ 用只读探测（`internal_root_existing`）而不是 `user_root_headless()`：后者会顺手建目录，
///   钩子这一侧不该为了报一个路径去动盘；tests 里没配数据根时也不碰真实用户目录。
fn preset_display_path(toml: &std::path::Path) -> String {
    if let Some(internal) = crate::fsx::paths::internal_root_existing() {
        let user = internal.join(crate::fsx::paths::USER_ROOT_DIR);
        if let Ok(rel) = toml.strip_prefix(&user) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    toml.display().to_string()
}

/// 结果读数（界面「结果 · 成功」那几格）—— **从内核的产物里搬，不新算**：
/// IR 终态（笔偏移 / 涂胶速度）+ pass1 统计（涂胶总长 / 切片软件）+ 打印时间。
///
/// 打印时间只有"这一趟自己算完"时才有值；**延后那一趟是 `None`**
/// （钩子必须立刻退出，切片器在等退出码）—— 界面等 `hook_ui` 那条
/// `postprocess-print-time` 事件把它补回来。
fn result_facts(done: &postprocess::pipeline::ProcessResult) -> crate::hook_ipc::ResultFacts {
    let ir = &done.detail_facts.ir;
    crate::hook_ipc::ResultFacts {
        pen_x: ir.toolhead.x_offset,
        pen_y: ir.toolhead.y_offset,
        pen_z: ir.toolhead.z_offset,
        glue_speed: crate::archive::glue_speed_of(ir),
        print_time_seconds: done.print_time.as_ref().map(|pt| pt.total_seconds),
        filament_total_grams: done.filament.as_ref().map(|f| f.total_grams),
        glue_length_mm: done.stats.pass1.glue_total_length,
        slicer: done.stats.pass1.slicer_version.clone(),
        /* 层高范围：`0` 是"量不出来"的哨兵（层数太少），到这一层换成 `None` —— 界面据此
        退回开场事实里切片器标称的那个数，不把 0 当成 `0.00 mm` 摆出去 */
        layer_height_min: (done.stats.pass1.layer_height_max > 0.0)
            .then_some(done.stats.pass1.layer_height_min),
        layer_height_max: (done.stats.pass1.layer_height_max > 0.0)
            .then_some(done.stats.pass1.layer_height_max),
        /* 调试那一趟的坐标概要：结果页要摆，正常那一趟是 `None`（那一行不出现） */
        debug: done.debug.clone(),
        /* 热床预涂胶：结果屏要拿它提醒"盯住首层"。校准件那一趟内核不插涂胶块
        （`bed_glue::apply_bed_glue` 直接返回），所以这里也不报 —— 报了就是假警报 */
        bed_glue: ir.prefs.bed_glue_enabled && !ir.safety.is_calibration_mode,
        calib_adjust: calibration_adjust_notice(done),
    }
}

/// 从命中档位里搬出本次校准的排列调整（目前只有矩形涂胶 `rectGlue`）。
fn calibration_adjust_notice(
    done: &postprocess::pipeline::ProcessResult,
) -> Option<crate::hook_ipc::CalibAdjustNotice> {
    let profiles = postprocess::postproc::machine_dims::tables().calibration_models()?;
    for receipt in &done.calibration_receipt {
        let Some(pid) = receipt.profile_id.as_deref() else {
            continue;
        };
        let Some(profile) = profiles.iter().find(|p| p.id == pid) else {
            continue;
        };
        let Some(rg) = profile
            .pattern
            .as_ref()
            .and_then(|pat| pat.rect_glue.as_ref())
        else {
            continue;
        };
        return Some(rect_glue_adjust_notice(
            rg,
            done.detail_facts.ir.safety.x_calibration_precision,
        ));
    }
    None
}

/// 矩形涂胶档 + 用户所选精度 → 说明页显示的调整摘要（中间 0 点、槽位/预留、左右偏移）。
fn rect_glue_adjust_notice(
    rg: &postprocess::postproc::calib_models::RectGlue,
    precision: Option<f64>,
) -> crate::hook_ipc::CalibAdjustNotice {
    let effective = rg.effective_for_precision(precision);
    let layout = postprocess::postproc::calib_models::x_calibration_layout(effective.offset_step)
        .filter(|l| l.slots == effective.count && l.reserve_right == effective.reserve_right)
        .unwrap_or(postprocess::postproc::calib_models::XCalibrationLayout {
            precision: effective.offset_step,
            slots: effective.count,
            reserve_right: effective.reserve_right,
        });
    crate::hook_ipc::CalibAdjustNotice {
        kind: "rectGlue".to_owned(),
        precision: layout.precision,
        slots: layout.slots,
        active_count: layout.active_count(),
        reserved_right: layout.reserve_right,
        spacing: effective.pitch + layout.precision,
        center_x: effective.center_x,
        center_y: effective.center_y,
        max_left_offset: layout.max_left_offset(),
        max_right_offset: layout.max_right_offset(),
        reserved_offset: layout.reserved_offset(),
    }
}

/// 跑一次：前置检查 → 预设 → IR → 机型核对 → 12 步管线（**原地覆盖**）。
///
/// `sink` 是进度出口（界面推事件 / 无界面时 [`NoProgress`]）；
/// `cancel` 是协作取消线（内核每个步骤入口都查它，长 pass 内也按固定间隔查）——
/// 取消落在 write 步**之前**，所以原文件不会被写坏（这一条是内核的判据，不是这里的承诺）。
///
/// `defer_print_time`：**必须确认有界面接手才传 `true`** —— 打印时间是纯报告数据，
/// 延后能省几百毫秒；但没人接手时传 `true` 会让那条记录永远停在"正在估算"。
///
/// `ui`：只给界面看的那一条（开场那条 `Hello`，事实跟着它一起走），没有界面时传 [`UiLine::Silent`]。
/// 调试那一问的正文：非高级模式报两段「等待位 → 目标位」与速度，
/// 高级模式只报行数（代码本身太长，塞进提示卡会把那一屏撑爆，想看就在设置窗里看）。
fn debug_plan_summary(d: &postprocess::ir::types::DebugIr) -> String {
    if let Some(code) = &d.custom_gcode {
        /* 高级模式：把那段代码原样摆出来（前端按 `\n` 拆行，卡里滚动）。
        只报"共 N 行"的话，作者没法在动手前确认自己写的那几行对不对。 */
        let body: Vec<&str> = code.lines().filter(|l| !l.trim().is_empty()).collect();
        if !body.is_empty() {
            return body.join("\n");
        }
    }
    /*
     * 两段各报「等待位 → 目标位」：等待位没单独定过（`None` = 跟随驻点位）时
     * 就写驻点位那个数 —— 这一句说的是**这一趟会走到哪**，不是设置窗里的勾选状态。
     */
    let wait = if d.move_y {
        format!("{} Y{}", num_or_int(d.wait_x), num_or_int(d.wait_y))
    } else {
        num_or_int(d.wait_x)
    };
    let mount_wait = num_or_int(d.mount_wait_x.unwrap_or(d.wait_x));
    let mount = num_or_int(d.mount_x);
    let unmount_wait = num_or_int(d.unmount_wait_x.unwrap_or(d.wait_x));
    let unmount = num_or_int(d.unmount_x);
    let speed = num_or_int(d.speed);
    let args = [
        ("wait", wait.as_str()),
        ("mw", mount_wait.as_str()),
        ("mx", mount.as_str()),
        ("uw", unmount_wait.as_str()),
        ("ux", unmount.as_str()),
        ("speed", speed.as_str()),
    ];
    if d.repeat > 1 {
        let repeat = d.repeat.to_string();
        let mut with_repeat = args.to_vec();
        with_repeat.push(("repeat", repeat.as_str()));
        messages::text(keys::DEBUG_PLAN_SUMMARY_REPEAT, &with_repeat)
    } else {
        messages::text(keys::DEBUG_PLAN_SUMMARY, &args)
    }
}

/// 整数不带小数点（与内核 `num()` 同一口径）
fn num_or_int(v: f64) -> String {
    if v.fract().abs() < 1e-9 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

pub fn run(
    job: &HookJob,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
    mut mismatch: MismatchPolicy<'_>,
    defer_print_time: bool,
    ui: UiLine<'_>,
) -> Result<Outcome, HookError> {
    let started = Instant::now();
    /* 记账起点（本地时刻）：归档记录里的 `startedAt` 与显示名短尾号用同一个时刻，
    这样 Hello（窗口右上角）、归档 meta、报告列表说的是同一个名字。 */
    let started_at = crate::archive::now_local();
    let run_tag = crate::archive::run_tag_at(started_at);
    let gcode_display_name = crate::archive::display_gcode_name(&job.gcode, &run_tag);
    tracing::info!(
        gcode = %gcode_display_name,
        tag = %run_tag,
        "这一趟的显示名（报告列表 / 后处理窗口右上角 / 归档 meta 同一串）"
    );
    /* 挪塔这一趟的记录（2026-10-18）：走到那一问才填；成功 / 失败都随归档落盘。
    声明放最前面 —— 早退的那几处（预设错 / 机型不匹配 / 校准超时）也要能传它。 */
    let mut relocation: Option<crate::archive::RelocationRecord> = None;

    /* ★ **开场那一条 `Hello` 连事实一起发**（作者 2026-10-14：「需要一起带过来」）——
    所以它不能像原来那样在 [`run_with_channel`] 一进门就发（那时还没读文件、没有事实），
    而是搬到这里：在"事实算得出来 / 算不出来"的**第一个分岔点**上发**唯一一条**
    （`hello_sent` 兜底：几个早期出口谁先到谁发，后面的不再重复）。

    四个早期出口（预设不在 / G-code 不在 / 读不动 / 载不动）**都要喊一声** ——
    不然界面根本不开窗，用户只能对着切片器那句退出码发呆。
    那一刻表里全是 `—`（`facts: None`），但"这一趟失败了"那句人话摆得出来。 */
    let mut hello_sent = false;
    let mut say_hello = |facts: Option<Box<crate::hook_ipc::FactsPayload>>| {
        if hello_sent {
            return;
        }
        hello_sent = true;
        ui.send(crate::hook_ipc::FromHook::Hello {
            preset_name: file_name_of(&job.toml),
            gcode_name: gcode_display_name.clone(),
            facts,
        });
    };

    // 前置检查（廉价）先做，且要说人话：这两句会出现在切片器的错误对话框里
    if !job.toml.is_file() {
        say_hello(None);
        return Err(HookError::bad_input(
            Reason::new(keys::PRESET_MISSING).with("path", job.toml.display().to_string()),
        ));
    }
    if !job.gcode.is_file() {
        say_hello(None);
        return Err(HookError::bad_input(
            Reason::new(keys::GCODE_MISSING).with("path", job.gcode.display().to_string()),
        ));
    }

    // 输入正文要读进内存：预设 → IR 的最后一步（机型 + 禁区）要拿它比 G-code 自报的机型
    let raw = match std::fs::read_to_string(&job.gcode) {
        Ok(raw) => raw,
        Err(e) => {
            say_hello(None);
            return Err(HookError::bad_input(
                Reason::new(keys::GCODE_UNREADABLE)
                    .with("path", job.gcode.display().to_string())
                    .with("detail", e.to_string()),
            ));
        }
    };

    // 归档第一笔：**原件先备份**。原地覆盖模式下原文件会被处理后的内容盖掉，
    // 这一笔是它唯一的副本。失败只降级成警告：产物优先（见 `crate::archive` 模块头）。
    let mut archive_warnings: Vec<messages::MessageRef> = Vec::new();
    let archived = archive_begin(&job.gcode, &raw, &mut archive_warnings);

    /*
     * **正文按行切好，留一份给归档**（2026-10-27）：报告页擦料塔那一栏的俯视图要画
     * "模型在板上占哪一块"，那是从正文里那批挤出点扫出来的（与碰撞检测同一批点）。
     * 内核对正文的切法是 `lines()` + 去尾部 `\r`（见 `pipeline::run` 第 1 步），
     * 这里跟它逐字一致 —— 两处切法不同会让图上那块与判据那块差一行。
     */
    let content: Vec<String> = raw
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();

    // 预设 → IR：唯一入口（`crates/preset`）。预设里的参数错、机型不认识都在这一步报出来
    let mut ir = match preset::load_ir(&job.toml, Some(&raw)) {
        Ok(ir) => ir,
        Err(e) => {
            /* 界面得开窗把这次失败摆出来（真实原因多半就在下面那句话里）—— 表里全是 `—` */
            say_hello(None);
            /* 码与参数**原样搭过来**（`From<PostprocError>`）：句子由表渲染，
            这一层不再有 `预设不可用 [码]：…` 那种自己拼的前缀（那正是两层码的来路）。
            档位改成"输入不可用"：这一步失败原文件一字未动，退出码该是 2 */
            let err = HookError::from(e).as_bad_input();
            archive_failure(
                &archived,
                job,
                "",
                &err,
                false,
                raw.len() as u64,
                started_at,
                started,
                Vec::new(),
                None,
                /* 预设都没读出来 ⇒ 没有 IR，也就没有可搬的事实（如实空着） */
                None,
                relocation.as_ref(),
                // 预设都读不出来 ⇒ 没有 IR ⇒ 画不出模型几何（不编）
                None,
                // 这一笔在身份探测之前（预设都读不出来）⇒ 空探测："没有身份"是事实，
                // 不是"没去查"。
                &postprocess::gcode::IdentityProbe::default(),
                None,
            );
            return Err(err);
        }
    };

    /*
     * 把用户在设置页里点出来的那几档**覆盖**到 IR 上（2026-10-17）。
     *
     * ★ 位置在这里、不能挪：`preset::load_ir` 刚把预设里的值铺满整个 IR，
     *   早一步写会被它盖掉；晚一步写（进管线之后）就没用了。
     *
     * ★ 读不出来（状态文件坏了 / 目录不在）**不阻断这一趟**：偏好只是"额外怎么做"，
     *   缺了它按出厂档跑仍然是对的 —— 与 `usage` 那个账同一个口径（提示而非用户资产）。
     *   记录也照落，只是那几档是出厂值。
     */
    /* ★ 读一次、留着：后面「强制校准模式」那一档也要它（原来它只活在 `if let` 里，
     *   判定点拿不到）。读不出来不阻断这一趟 —— 缺了它按出厂档跑仍然是对的。 */
    let postproc_prefs = crate::fsx::paths::internal_root_headless()
        .and_then(|root| crate::runtime::app_state::resolved_postproc_prefs(&root).ok());
    if let Some(prefs) = &postproc_prefs {
        crate::runtime::postproc_prefs::apply_to_ir(&mut ir, prefs);
    }

    /*
     * 一开场把左栏那张表要的事实（机型 / 耗材 / 大小 / 喷嘴 / 层高）**连开场那一条一起**报过去
     * （2026-10-14 起并成一条：界面上框一出现就是完整形态，值不会在眼前换一轮）。
     *
     * ★ 位置就在**机型核对之前**：这一刻两个机型都在手上，而下面那一问正是拿它俩比 ——
     *   用户看着表上那两行答"要不要继续"才答得明白（原口径那屏也是这么摆的）。
     */
    let mut opening = facts_from(&ir, &raw, raw.len() as u64);
    /* 这一趟用的预设落点：结果屏长按 hero 满格后打开它的「修改参数」靠这一格认 */
    opening.preset_path = Some(preset_display_path(&job.toml));
    /*
     * 归档那两笔（成功 / 失败）也要这几格，且必须与这张表**同一个值** ——
     * 回放屏摆的就是"当时那一屏显示过的数"，两处各取各的迟早对不上：
     *   · `slicer`       切片软件（失败那趟没有 pass1，只能从这儿来）
     *   · `layerHeight`  层高（原来只有成功那条能从 `stats` / 快照里拿到）
     *   · `nozzleDiameter` 喷嘴（2026-11-04：真机 0.40mm 是**输入头自报**的，
     *     pass1 才认进 IR；失败那趟没跑到 pass1，归档只读 IR 就成了 0 ⇒ 回放
     *     显示 `PETG · —`，作者：「怎么那个喷嘴的尺寸还是没有啊」）
     *
     * ★ 三个都是「头部自报优先、其次预设 IR」这同一条链上的结果，别在归档里另写一份。
     */
    let opening_slicer = opening.slicer.clone().unwrap_or_default();
    let opening_layer_height = opening.layer_height;
    let opening_nozzle = opening.nozzle_diameter;
    let opening_material = opening.material_facts.clone();
    let opening_support = opening.support_settings.clone();
    say_hello(Some(Box::new(opening)));

    /*
     * 校准件身份探测（2026-10-18）：**必须在这里跑，且只跑这一次**。
     *
     * 证据（`origin.txt` / 原始 3MF）全在切片器的临时目录里，G-code 一被搬走就够不着。
     * 所以刚拿到路径时读一次，结果一直带到执行记录里 —— 以后复盘按记录看，
     * 不重新读盘（用户把原始 3MF 删了也解释得清当时发生了什么）。
     *
     * **身份只有一处真值**：原始 3MF 的 `MKPSE:Calibration`（真机实测：Bambu Studio
     * 另存后仍在）。G-code 里那行 `;MKPCalibration …` 整条链已删除 —— 某些版本的
     * Bambu Studio 存一次就把 `custom_gcode_per_layer.xml` 丢掉，拿它当判据会
     * "模型带身份、程序却按普通模型跑"。**G-code 里即便还留着旧注释，也一律忽略。**
     */
    let identity_probe = postprocess::gcode::probe_model_identity(&job.gcode);

    /* 开场那两问（耗材 / 支撑设置）选停下时的共同收尾：写失败归档再返回 stopped。 */
    let stop_on_precheck = |err: HookError| -> HookError {
        let ff = FailureFacts::capture(
            &ir,
            &content,
            &raw,
            job,
            "",
            &opening_slicer,
            opening_layer_height,
            opening_nozzle,
        );
        archive_failure(
            &archived,
            job,
            &ir.machine.machine_type,
            &err,
            true,
            raw.len() as u64,
            started_at,
            started,
            Vec::new(),
            None,
            Some(&ff),
            relocation.as_ref(),
            model_map_from(&content, Some(&ir)),
            &identity_probe,
            None,
        );
        err
    };

    /*
     * 多耗材擦料塔样式提醒（2027-01-02）：真正用到的耗材里有多种不同材料，且当前预设
     * 还是十字塔时，单独弹一问建议切换为切片器式塔（与耗材提醒解耦，不受「仅涂模型
     * 接触区域」清零耗材提醒影响）。界面里的开关直接改当前本地预设，答 force-print
     * 继续；没有界面时按继续处理。
     */
    let mut used_material_types: Vec<String> = opening_material
        .slots
        .iter()
        .map(|s| s.material_type.trim().to_ascii_uppercase())
        .filter(|t| !t.is_empty())
        .collect();
    used_material_types.sort();
    used_material_types.dedup();
    let tower_style_is_slicer = ir
        .tower
        .tower_style
        .trim()
        .eq_ignore_ascii_case("slicer");
    if used_material_types.len() > 1 && !tower_style_is_slicer {
        let materials_text = used_material_types.join(" / ");
        let question = Reason::new(keys::TOWER_STYLE_QUESTION)
            .with("materials", materials_text)
            .text();
        let keep = match &mut mismatch {
            MismatchPolicy::Ask(asker) => asker.ask_tower_style(&question),
            MismatchPolicy::Refuse => true,
        };
        if !keep {
            return Err(stop_on_precheck(HookError::stopped(Reason::new(
                keys::TOWER_STYLE_STOPPED,
            ))));
        }
    }

    /*
     * 耗材情形那一问（2026-12-09）：多槽就提醒，筏层界面槽与主体不同升红。
     * 开启「仅涂模型接触区域」时提醒已在事实层清零，这里不弹。
     * 这是选择、不是失败：停下 / 强制继续，120 秒超时默认停下；
     * 没有界面（CLI / 判据）时不替用户决定，按继续处理。
     */
    if opening_material.notice.is_warning() {
        let materials_text = opening_material
            .slots
            .iter()
            .map(|s| format!("耗材 {} {}", s.slot, s.material_type))
            .collect::<Vec<_>>()
            .join("、");
        let danger = opening_material.notice.is_danger();
        /* 多槽项目里没有唯一"主体槽"：槽 2 / 5 / 7 都可能各有模型在用。
        问句只报事实（用了哪几槽）+ 要核对的事，不替用户指认哪一槽是主体。 */
        let question = Reason::new(keys::MATERIAL_QUESTION_MIXED)
            .with("count", opening_material.slots.len().to_string())
            .with("materials", materials_text)
            .text();
        let keep = match &mut mismatch {
            MismatchPolicy::Ask(asker) => asker.ask_material(&question, danger),
            MismatchPolicy::Refuse => true,
        };
        if !keep {
            return Err(stop_on_precheck(HookError::stopped(Reason::new(
                keys::MATERIAL_STOPPED,
            ))));
        }
    }

    /*
     * 支撑设置预检（2027-01-02）：切片头里的支撑设置和当前涂胶模式对不上就提醒。
     * 问句只说"要调整"，具体哪项不对由说明页按事实列出（不在这张卡里重复细节）；
     * 和耗材那一问同一条路：停下 / 强制继续，120 秒超时默认停下；
     * 没有界面（CLI / 判据）时不替用户决定，按继续处理。
     */
    let support_issues = postprocess::postproc::support_facts::support_issues(
        &opening_support,
        ir.glue.contact_region_only,
    );
    if !support_issues.is_empty() {
        let question = Reason::new(keys::SUPPORT_QUESTION).text();
        let danger = opening_support.notice.is_danger();
        let keep = match &mut mismatch {
            MismatchPolicy::Ask(asker) => asker.ask_support(&question, danger),
            MismatchPolicy::Refuse => true,
        };
        if !keep {
            return Err(stop_on_precheck(HookError::stopped(Reason::new(
                keys::SUPPORT_STOPPED,
            ))));
        }
    }

    // 机型核对：预设说一台、切片器那份自报另一台 —— 维度与边界全按预设算，
    // 闷头跑出来的是垃圾（原口径那次实测：A1 的图 + A1 mini 的预设，
    // 报的是"模型超出打印边界 X：185.9mm"，把真正的原因埋在了一句听不懂的话里）。
    let preset_machine = ir.machine.machine_type.clone();
    let gcode_machine = ir.machine.gcode_machine_type.clone();

    /*
     * **停用的机型这一趟不跑**（2026-10-30 作者：「禁用了之后，后处理也不行」）。
     *
     * 判据不新造标记：停用 = `runtime::catalog::collect` 不把它放进目录 ⇒
     * **本程序现在的目录里没有这台机型**。所以这里问的就是目录 ——
     * 不读源 TOML（用户机器上根本没有 `presets/machines` 那份源）。
     *
     * 读不出目录（首启还没释放、坏档、被外部直接调起）**一律不阻断**：
     * 与偏好那一格同口径，读不到就不加戏 —— 不能因为目录读不出来把所有人的
     * 后处理停掉。目录里一台机型都没有时同理（那本来就是一份读不出来的目录）。
     */
    if let Some(root) = crate::fsx::paths::internal_root_headless() {
        if let Ok(catalog) = crate::runtime::load_released_catalog(&root) {
            if !catalog.machines.is_empty() && catalog.machine(&preset_machine).is_none() {
                let err = HookError::stopped(
                    Reason::new(keys::MACHINE_DISABLED).with("machine", preset_machine.clone()),
                );
                /* 停用也是"读到了、只是没跑"：耗材 / 层高 / 切片软件照样摆得出来 */
                let ff = FailureFacts::capture(
                    &ir,
                    &content,
                    &raw,
                    job,
                    "",
                    &opening_slicer,
                    opening_layer_height,
                    opening_nozzle,
                );
                archive_failure(
                    &archived,
                    job,
                    &preset_machine,
                    &err,
                    true,
                    raw.len() as u64,
                    started_at,
                    started,
                    /* 管线还没进（机型停用），没有步骤账 */
                    Vec::new(),
                    None,
                    Some(&ff),
                    relocation.as_ref(),
                    model_map_from(&content, Some(&ir)),
                    &identity_probe,
                    None,
                );
                return Err(err);
            }
        }
    }
    /* 学习账要用：机型不符的那一趟**不算**（见下面成功出口那段） */
    let machine_mismatch = is_machine_mismatch(&preset_machine, &gcode_machine);
    if machine_mismatch {
        /* 三句（问句 / 停下 / 拒绝）共用同一份事实：两个机型名 */
        let with_machines = |key: &'static str| {
            Reason::new(key)
                .with("gcode", gcode_machine.clone())
                .with("preset", preset_machine.clone())
        };
        let question = with_machines(keys::MISMATCH_QUESTION).text();
        match mismatch {
            MismatchPolicy::Ask(asker) => {
                if !asker.confirm(&question) {
                    let err = HookError::stopped(with_machines(keys::MISMATCH_STOPPED));
                    let ff = FailureFacts::capture(
                        &ir,
                        &content,
                        &raw,
                        job,
                        "",
                        &opening_slicer,
                        opening_layer_height,
                        opening_nozzle,
                    );
                    archive_failure(
                        &archived,
                        job,
                        &preset_machine,
                        &err,
                        true,
                        raw.len() as u64,
                        started_at,
                        started,
                        /* 管线还没进（预设错 / 停在问句），没有步骤账 */
                        Vec::new(),
                        None,
                        Some(&ff),
                        relocation.as_ref(),
                        model_map_from(&content, Some(&ir)),
                        &identity_probe,
                        None,
                    );
                    return Err(err);
                }
            }
            MismatchPolicy::Refuse => {
                let err = HookError::bad_input(with_machines(keys::MISMATCH_REFUSE));
                let ff = FailureFacts::capture(
                    &ir,
                    &content,
                    &raw,
                    job,
                    "",
                    &opening_slicer,
                    opening_layer_height,
                    opening_nozzle,
                );
                archive_failure(
                    &archived,
                    job,
                    &preset_machine,
                    &err,
                    false,
                    raw.len() as u64,
                    started_at,
                    started,
                    /* 管线还没进（停在机型那一问），没有步骤账 */
                    Vec::new(),
                    None,
                    Some(&ff),
                    relocation.as_ref(),
                    model_map_from(&content, Some(&ir)),
                    &identity_probe,
                    None,
                );
                return Err(err);
            }
        }
    }

    /*
     * 校准件那一问（2026-10-17）：**排在机型那一问之后**（识别先后，作者定的）——
     * 机型那问答"停"就已经 return 了，走不到这里。
     *
     * 两个选项对**模型**的后果不同：
     *   · `print`  =「先打印，再校准」→ 什么都不改，就按预设里写的那套跑（打印件保留）；
     *   · `direct` =「直接校准」→ 去掉打印件，只留校准路径（内核按
     *     `calibration_execution_mode == "direct_calibrate"` 分派，见 `postproc::calibration`）。
     *
     * 所以这个选择必须**写回 IR**再进管线 —— 界面只是把它问出来，真正的差别在内核里。
     * 超时不答 = 停下（与机型那一问同一条口径）。
     */
    let mut calib_choice: Option<String> = None;
    /*
     * `mismatch` 在机型那一段已经被 `match` 用掉了（`MismatchPolicy::Ask(&mut asker)` 是一次
     * 独占借用）。所以这里**再问一次那条线有没有界面** —— 与 `MismatchPolicy` 同一个判据
     * （`ui.connected()`），不需要把借用续命到下面。
     */
    /*
     * 身份定案：**只有一处来源** —— 3MF 里那条 `MKPSE:Calibration`。
     *
     * `None`（模型没标记 / 读不到）⇒ `Mode::None`，整盘按普通模型跑、不弹校准问句。
     * **不猜**：不看正文里的旧注释、不看尺寸、不看文件名（2026-10-18 删掉的那条
     * G-code 标记链就是"看了会给出错答案"的例子）。
     */
    /* 身份定案：调试、强制开关、3MF 身份与实测外形各管一段。
     *
     *   · 调试在跑 ⇒ 一律普通模型（`Mode::None`）：这一趟只跑动作，跟校准无关，
     *     否则会先弹校准那一问、再弹调试那一问；
     *   · 强制校准模式开着 ⇒ 不看 3MF 身份，只按外形认；对不上就停下（原文件不动），
     *     提示去关掉开关；
     *   · 3MF 说这是校准文件、但这一盘外形不是任何一块校准板 ⇒ 问用户要不要强制打印，
     *     没有通道可问就停下；
     *   · 其余按 3MF 身份跑，并用外形纠正合并文件里读错的那一盘（见 `decide_calibration`）。
     */
    let mut preflight_err: Option<HookError> = None;
    /* 这一趟命中的档是不是「打印中途插校准」（`insertBeforeZ` 有值）：是就跳过
     * 先打印/直接校准那一问 —— `direct` 会把要校准的模型路径删光，这一档不适用。 */
    let mut midprint_calibration = false;
    /* 这一趟是否命中 V6 粗略校准板（v6-rough 档）：命中时弹「是否顺便测 Z」二选一。 */
    let mut v6_rough_hit = false;
    let mut calib_modes: Vec<calibration::Mode> = if ir.debug.is_some() {
        Vec::new()
    } else {
        let force = postproc_prefs
            .as_ref()
            .is_some_and(|p| p.force_calibration_mode);
        let profiles = postprocess::postproc::machine_dims::tables().calibration_models();
        /* 按对象分段认板：一盘里两块校准板时，整盘合并盒子对不上任何一档。 */
        let plates: Vec<postprocess::postproc::calib_models::PlateMatch> = profiles
            .map(|ps| postprocess::postproc::calib_models::detect_plates(&content, ps))
            .unwrap_or_default();
        let size = calibration_size(&content);
        /* 认档命中带的档表来源（2026-12-24）：记下本次用的是哪一版档表，
        命中历史/出厂旧件时后处理模态框提示「校准件较旧」并给跳转校准页按钮。
        优先从对象分段命中的 plate 取；单块盘没有 `start printing object` 分段时，
        认档走整盘外形（与 decide_calibrations 的 by_overall 同一判据），
        这时也要从命中档取 table_tag，否则报告里 matched 恒为 null、只显示最新那份 OTA。 */
        let tag = plates
            .iter()
            .find_map(|p| p.table_tag.as_ref())
            .or_else(|| {
                profiles.and_then(|ps| {
                    size.and_then(|(w, h)| {
                        postprocess::postproc::calib_models::find_profile_by_size(ps, w, h)
                            .and_then(|p| p.table_tag.as_ref())
                    })
                })
            });
        if let Some(tag) = tag {
            let m = crate::runtime::calib_table::matched_of(tag);
            tracing::info!(
                source = m.source,
                sha256 = %m.sha256,
                date_label = ?m.date_label,
                is_latest = m.is_latest,
                "校准件命中的档表来源"
            );
            crate::runtime::calib_table::record_matched(m);
        }
        let verdict = match profiles {
            Some(profiles) => postprocess::postproc::calib_models::decide_calibrations(
                force,
                mode_of(&identity_probe),
                &plates,
                size,
                profiles,
            ),
            /* 档表没装载（预设目录缺）：强制模式下无从判断 ⇒ 与「对不上」同一条路；
             * 否则保持 3MF 那条原判。 */
            None if force => postprocess::postproc::calib_models::CalibVerdicts::Unrecognized,
            None => postprocess::postproc::calib_models::decide_calibrations(
                false,
                mode_of(&identity_probe),
                &[],
                None,
                &[],
            ),
        };
        let list = match verdict {
            postprocess::postproc::calib_models::CalibVerdicts::Calibrations(list) => list,
            postprocess::postproc::calib_models::CalibVerdicts::NotCalibration => Vec::new(),
            /* 强制模式下认不出 ⇒ 停下：静默降级成普通模型会把校准板当模型打出来。 */
            postprocess::postproc::calib_models::CalibVerdicts::Unrecognized => {
                preflight_err = Some(HookError::bad_input(Reason::new(
                    keys::CALIB_NOT_RECOGNIZED,
                )));
                Vec::new()
            }
            /* 校准 3MF 里的非校准模型：由用户点「强制打印」才降级，答复只改这一趟。 */
            postprocess::postproc::calib_models::CalibVerdicts::NotCalibrationModel => {
                match ui.client() {
                    Some(client) => {
                        let question = Reason::new(keys::CALIB_NOT_MODEL_QUESTION).text();
                        let mut asker = ChannelAsker { client };
                        match asker.ask_calibration_not_a_model(&question) {
                            Some(id) if id == crate::hook_ipc::CHOICE_FORCE_PRINT => Vec::new(),
                            _ => {
                                preflight_err = Some(HookError::stopped(Reason::new(
                                    keys::CALIB_NOT_MODEL_STOPPED,
                                )));
                                Vec::new()
                            }
                        }
                    }
                    None => {
                        preflight_err =
                            Some(HookError::bad_input(Reason::new(keys::CALIB_NOT_MODEL)));
                        Vec::new()
                    }
                }
            }
        };
        if let Some(profiles) = profiles {
            midprint_calibration = list.iter().any(|m| {
                let matched = plates
                    .iter()
                    .find(|p| p.mode == *m)
                    .and_then(|p| profiles.iter().find(|q| q.id == p.profile_id))
                    .or_else(|| {
                        let (w, h) = size?;
                        postprocess::postproc::calib_models::find_profile_by_size(profiles, w, h)
                    });
                matched.is_some_and(|p| p.inserts_midprint())
            });
            v6_rough_hit = plates.iter().any(|p| p.profile_id == "v6-rough")
                || size.is_some_and(|(w, h)| {
                    postprocess::postproc::calib_models::find_profile_by_size(profiles, w, h)
                        .is_some_and(|p| p.id == "v6-rough")
                });
        }
        list
    };
    if let Some(err) = preflight_err {
        let ff = FailureFacts::capture(
            &ir,
            &content,
            &raw,
            job,
            "",
            &opening_slicer,
            opening_layer_height,
            opening_nozzle,
        );
        archive_failure(
            &archived,
            job,
            &preset_machine,
            &err,
            true,
            raw.len() as u64,
            started_at,
            started,
            /* 管线还没进（判在读身份这一步），没有步骤账 */
            Vec::new(),
            None,
            Some(&ff),
            relocation.as_ref(),
            model_map_from(&content, Some(&ir)),
            &identity_probe,
            None,
        );
        return Err(err);
    }
    if !calib_modes.is_empty() && midprint_calibration {
        /* 途中插校准的档（`insertBeforeZ`）：不问 print/direct，固定按「先打印再校准」走
         * （实际是打印中途原地插入）；`calib_choice` 与先打印那一档一致。 */
        ir.safety.calibration_execution_mode =
            postprocess::ir::CALIBRATION_EXEC_PRINT_THEN_CALIBRATE.to_owned();
        calib_choice = Some("print".to_owned());
    } else if let (false, Some(client)) = (calib_modes.is_empty(), ui.client()) {
        let mut calib_asker = ChannelAsker { client };
        let kind = calib_modes
            .iter()
            .copied()
            .map(postprocess::postproc::calibration::mode_display_name)
            .collect::<Vec<_>>()
            .join(" + ");
        {
            let asker = &mut calib_asker;
            let question = Reason::new(keys::CALIB_MODE_QUESTION)
                .with("kind", kind.as_str())
                .text();
            let answer = asker.ask_calibration(&question);
            /*
             * ★★★ 这里比的是**选项 id**（界面上那颗按钮回给钩子的 `id`），不是管线常量。
             *
             * 选项 id 与管线常量是**两套不同的字**：
             *   · 选项 id（`hook_ipc::CHOICE_CALIB_*`）= `"print"` / `"direct"` —— 界面回的是这个；
             *   · 管线常量（`ir::CALIBRATION_EXEC_*`）  = `"print_then_calibrate"` / `"direct_calibrate"`
             *     —— 写进 IR 给内核分派的是这个。
             *
             * 第一版拿 `answer` 直接跟 `CALIBRATION_EXEC_DIRECT_CALIBRATE` 比，`"direct"` 永远
             * 不等于 `"direct_calibrate"` ⇒ 无论选哪颗都掉进下面那个兜底臂，"直接校准"被当成
             * "先打印，再校准"跑（作者真机：选了直接校准，切出来还是有打印件）。
             * 判据见 `tests::a_direct_choice_really_writes_direct_into_the_ir`。
             */
            match answer.as_deref() {
                Some(id) => {
                    ir.safety.calibration_execution_mode = calib_exec_mode_of(id).to_owned();
                    calib_choice = Some(calib_choice_of(id).to_owned());
                }
                /* 超时 / 没有界面 / 按了停止：停下，原文件一字不动 */
                None => {
                    let err = HookError::stopped(
                        Reason::new(keys::CALIB_STOPPED).with("kind", kind.as_str()),
                    );
                    let ff = FailureFacts::capture(
                        &ir,
                        &content,
                        &raw,
                        job,
                        "",
                        &opening_slicer,
                        opening_layer_height,
                        opening_nozzle,
                    );
                    archive_failure(
                        &archived,
                        job,
                        &preset_machine,
                        &err,
                        true,
                        raw.len() as u64,
                        started_at,
                        started,
                        /* 管线还没进（预设错 / 停在问句），没有步骤账 */
                        Vec::new(),
                        None,
                        Some(&ff),
                        relocation.as_ref(),
                        model_map_from(&content, Some(&ir)),
                        &identity_probe,
                        None,
                    );
                    return Err(err);
                }
            }
        }
    }

    /* V6 粗略校准板：有界面时先问「是否顺便测 Z 偏移」二选一；
     * 无界面（纯 CLI / 脚本）默认不测 Z（打到 0.6mm 截断），不把无人值守路径卡死。
     * 选择写入 IR.safety.v6_z_calibration，管线据此走「截断」或「完整层 + Z 格子 + 塔」。 */
    if v6_rough_hit && calib_modes.contains(&postprocess::postproc::calibration::Mode::ZOffset) {
        let with_z = if let Some(client) = ui.client() {
            let mut asker = ChannelAsker { client };
            let question = Reason::new(keys::V6_Z_CALIBRATION_QUESTION).text();
            match asker.ask_v6_z_calibration(&question) {
                Some(id) if id == crate::hook_ipc::CHOICE_V6_Z_WITH => true,
                Some(_) => false,
                None => {
                    let err = HookError::stopped(Reason::new(keys::V6_Z_CALIBRATION_STOPPED));
                    let ff = FailureFacts::capture(
                        &ir,
                        &content,
                        &raw,
                        job,
                        "",
                        &opening_slicer,
                        opening_layer_height,
                        opening_nozzle,
                    );
                    archive_failure(
                        &archived,
                        job,
                        &preset_machine,
                        &err,
                        true,
                        raw.len() as u64,
                        started_at,
                        started,
                        Vec::new(),
                        None,
                        Some(&ff),
                        relocation.as_ref(),
                        model_map_from(&content, Some(&ir)),
                        &identity_probe,
                        None,
                    );
                    return Err(err);
                }
            }
        } else {
            false
        };
        ir.safety.v6_z_calibration = Some(with_z);
        if !with_z {
            /* 不测 Z：清掉校准身份，管线按普通模型走（不插 Z 格子、不开擦料塔），
             * 只由 ir.safety.v6_z_calibration = Some(false) 触发 0.6mm 层高截断。 */
            calib_modes.clear();
            calib_choice = None;
            ir.safety.calibration_execution_mode.clear();
        }
    }

    /*
     * **第 6 步撞塔的钩子侧**（2026-10-18 方案 B；2026-11-04 改成三档）：内核在
     * `Step::Collision` 撞了会回调它 —— 界面交互、选择记账都留在这边，内核只认
     * `TowerAsk` 那条缝。
     *
     * 三档各递什么（判据在 `ChannelTowerAsk::ask`，这里只决定"递不递"）：
     *   · `off`：`None` ⇒ 内核走"没人问"那条短路，行为与引入这一格之前一字不差；
     *   · `auto`（**开**）：有界面也递 —— 内核在 `Auto` 档不问话，但复检结果要回告，
     *     "塔被挪过、挪到哪"那笔账才能落进归档（没界面就不记账，照样挪）；
     *   · `ask`：与 `auto` 一样递，内核在 `Ask` 档真的停下来问。
     *
     * 递进去之后，等不到答复由这边收成 `Declined`（超时）或 `Cancelled`（按了停止）。
     *
     * ★ 这里**不再**预检：擦料决策 / 碰撞扫描都只由管线各跑一次。
     */
    let mut tower_ask = if ir.prefs.auto_tower_position != TowerRelocateModeIr::Off {
        ui.client().map(|client| ChannelTowerAsk {
            client,
            cancel,
            record: None,
            mode: tower_mode_of(ir.prefs.auto_tower_position),
        })
    } else {
        None
    };

    // 12 步管线。`output_path: None` = 原地覆盖（`.part` + rename，见内核 pipeline 文档）
    /* 步骤记账包在真正的进度出口外面：失败 / 取消时把"跑到哪一步"写进记录
    （成功路径用内核自己那份 step_timings，这份记账用不上） */
    let mut steps = StepRecorder {
        inner: sink,
        current: None,
        done: Vec::new(),
    };
    let progress_trace = ProgressTrace::new();
    let mut tracked_steps = TrackingSink {
        inner: &mut steps,
        trace: Arc::clone(&progress_trace),
    };
    /*
     * 调试那一问（2026-11-11）：开跑前问「这一趟测哪些动作」。
     *
     * 答案**直接改 IR 上那两个开关** —— 用户当场说的，比偏好文件里存的优先。
     * 没界面 / 超时（`None`）就不拦，按偏好跑：调试是自己人用，不该卡住。
     * 位置必须在 `ir` 被搬进管线**之前**（下面那段 `pipeline::process_with_ir…` 按值搬）。
     */
    if let Some(dbg) = ir.debug.as_ref() {
        if let Some(client) = ui.client() {
            let mut asker = ChannelAsker { client };
            match asker.ask_debug_plan(&debug_plan_summary(dbg)) {
                /* 继续：**原样按 IR 跑**（动作用户自己定，界面不替他挑） */
                Some(id) if id == crate::hook_ipc::CHOICE_KEEP => {}
                /* 停止 / 超时 / 认不出的答复：这一趟不跑 */
                _ => {
                    return Err(HookError::stopped(Reason::new(keys::DEBUG_PLAN_STOPPED)));
                }
            }
        }
    }

    let ask: Option<&mut dyn TowerTxnAsk> = tower_ask.as_mut().map(|a| a as &mut dyn TowerTxnAsk);
    /*
     * 模型俯视几何**在 IR 被搬进管线之前**算好（2026-10-27）：管线按值收 IR，
     * 搬走之后就再也借不到了。成功那趟另有一份（取自 IR 终态），这里这份只给
     * 失败 / 取消那几条出口用 —— 那时手里只剩下"进管线之前"的这一份。
     */
    let model_map = model_map_from(&content, Some(&ir));
    /* 界面上的「切换塔样式」会直接改当前预设文件；在预检问答之后、IR 被搬进管线之前
     * 只重读 tower_style 这一格，让这一趟就用新样式（其余仍用启动时载入的 IR）。 */
    if let Ok(fresh) = preset::load_ir(&job.toml, None) {
        let style = fresh.tower.tower_style.trim();
        if !style.is_empty() {
            ir.tower.tower_style = style.to_string();
        }
        ir.tower.cross_random_start = fresh.tower.cross_random_start;
        ir.tower.tower_wipe_disabled = fresh.tower.tower_wipe_disabled;
        ir.tower.tower_speed_ramp = fresh.tower.tower_speed_ramp;
    }
    /*
     * **同一份"进管线之前"的 IR 再抄一遍**（2026-11-04）：失败 / 取消那一条记录也要
     * 每一步的小字与切片那一组（见 [`FailureFacts`]）—— 而 `ir` 下一行就被按值搬走了。
     * 抄的是一份克隆，**不重读预设**：这一趟跑的确实是这一份。
     */
    let ir_before = ir.clone();
    /*
     * 边缘带调试转储（`MKP_EDGE_DEBUG=1`）：钩子是**原地处理**、手里没有产物路径，
     * 所以开跑前把落点设成这一天的存档目录 —— 跑完打开那个文件夹就在那儿，
     * 不用去别处翻。没设这个变量时一个字节都不写。
     */
    /*
     * ★ 钩子这个进程是**切片器拉起来的**（BBS → SupportEase），终端里 export 的 env
     *   根本传不进来。所以除了环境变量，还认数据根下的一个哨兵文件：
     *   `<user>/edge-debug.on` —— `touch` 一下就开，删掉就关，与谁拉起进程无关。
     */
    let dump_wanted = std::env::var_os("MKP_EDGE_DEBUG").is_some()
        || crate::fsx::paths::user_root_headless()
            .map(|r| r.join("edge-debug.on").exists())
            .unwrap_or(false);
    let dump_dir = if dump_wanted {
        crate::archive::history_root()
            .map(|root| root.join(crate::archive::day_dir(crate::archive::now_local())))
    } else {
        None
    };
    postprocess::postproc::pass1::set_edge_dump_root(dump_dir);
    /* 诊断采集 + G-code 内嵌注释（2026-12-20）：只在有归档记录时开启，身份随请求带进管线。 */
    let trace_config = archived.as_ref().map(|paths| {
        let preset_text = std::fs::read_to_string(&job.toml).unwrap_or_default();
        postprocess::postproc::pass1::glue_trace::TraceOptions {
            record_id: record_id_of(paths),
            kernel_version: crate::runtime::structure::APP_VERSION.to_owned(),
            kernel_commit: crate::GIT_COMMIT.to_owned(),
            kernel_snapshot_id: crate::kernel_snapshot::SNAPSHOT_ID.to_owned(),
            param_snapshot_id: (!preset_text.is_empty())
                .then(|| crate::archive::preset_text_sha256(&preset_text)),
            embed_diag: true,
        }
    });
    let outcome = if defer_print_time {
        pipeline::process_with_ir_deferred_print_time_with_tower_txn(
            IrProcessRequest {
                gcode_path: job.gcode.clone(),
                ir,
                output_path: None,
                // 身份从钩子带进管线：**管线不许自己再认一遍**（认也认不出来，G-code 里没有）
                calibration: calib_modes
                    .first()
                    .copied()
                    .unwrap_or(calibration::Mode::None),
                calibrations: calib_modes.clone(),
                trace: trace_config.clone(),
            },
            ask,
            &mut steps,
            cancel,
        )
    } else {
        pipeline::process_with_ir_with_tower_txn(
            IrProcessRequest {
                gcode_path: job.gcode.clone(),
                ir,
                output_path: None,
                // 身份从钩子带进管线：**管线不许自己再认一遍**（认也认不出来，G-code 里没有）
                calibration: calib_modes
                    .first()
                    .copied()
                    .unwrap_or(calibration::Mode::None),
                calibrations: calib_modes.clone(),
                trace: trace_config.clone(),
            },
            ask,
            &mut tracked_steps,
            cancel,
        )
    };
    /* 进度事件间隔摘要（成功 / 失败两条路都写进记录；不打断、不改变退出码）。 */
    let progress_timing = Some(progress_trace.summary());
    /* 问句那一侧的记账**先取出来**：下面失败 / 成功两条路都要用它（挑句子、写归档） */
    relocation = tower_ask.as_mut().and_then(ChannelTowerAsk::take_record);
    let done = match outcome {
        Ok(done) => done,
        Err(err) => {
            let mut e = HookError::from(err);
            /*
             * **撞塔那一问落下的三种收场**（2026-10-18 方案 B）：内核统一回 `Collision`，
             * 但它不知道用户答了什么 —— "自己挪 / 板上摆不下 / 挪了还撞"这三句的挑法
             * 只能看这一趟落下的记录。事实（撞在哪、建议）仍用错误里那份。
             */
            if let Some(record) = relocation.as_ref() {
                if let Some(facts) = e.collision().cloned() {
                    /* 记录同时挂到错误上：结算消息与归档都要它（挑句子只用得着 `record`，
                    但界面要画"本来想挪到哪"） */
                    e = tower_failure_error(record, facts).with_relocation(record.clone());
                }
            }
            /* 无稀疏层碰撞：挑 W_ 文案（记录从内核错误里带出来；图示在报告/失败屏） */
            if let Some(record) = e.no_sparse().cloned() {
                e = compact_failure_error(&record).with_no_sparse(record);
            }
            /* 越界那一趟：把几何挂到错误上 —— 归档与结算消息**读同一份**，
            不在这里各算一遍（`model_pieces_beyond` 要扫全文） */
            let boundary = boundary_record(&e, Some(&ir_before), &content);
            e = e.with_boundary_opt(boundary);
            let failed_pipeline = steps.finish(if e.cancelled() {
                PipelineStatus::Cancelled
            } else {
                PipelineStatus::Error
            });
            /* 碰撞那一趟把"撞在哪 + 建议"一起归档（报告页据此给建议、画俯视图）；
            别的失败 `None` —— 那一格照旧是 `null` */
            let collision = e.collision().cloned();
            /*
             * 这一条记录也要把**已经读到的东西**摆出来（2026-11-04）：撞停在第 6 步，
             * 前五步的账（读了几行 / 认得哪台机 / 耗材 / 层高 / 切片软件）一样不少。
             */
            let ff = FailureFacts::capture(
                &ir_before,
                &content,
                &raw,
                job,
                &calib_modes
                    .iter()
                    .copied()
                    .map(postprocess::postproc::calibration::mode_to_calibration_string)
                    .collect::<Vec<_>>()
                    .join("+"),
                &opening_slicer,
                opening_layer_height,
                opening_nozzle,
            );
            archive_failure(
                &archived,
                job,
                &preset_machine,
                &e,
                e.cancelled(),
                raw.len() as u64,
                started_at,
                started,
                failed_pipeline,
                collision,
                Some(&ff),
                relocation.as_ref(),
                model_map,
                &identity_probe,
                progress_timing,
            );
            return Err(e);
        }
    };

    // 归档第二笔：复制输出 + 写成功记录（失败只降级成警告）
    if let Some(paths) = &archived {
        archive_success(
            paths,
            job,
            &preset_machine,
            &done,
            raw.len() as u64, // 输入大小 = 原文字节数（盘上那份此刻已经是输出了）
            raw.lines().count() as u64,
            /* 模型俯视几何要扫 G-code 正文（板上那批挤出点）—— 正文在这里才在手上 */
            &content,
            &opening_slicer,
            opening_layer_height,
            opening_nozzle,
            started_at,
            started,
            &mut archive_warnings,
            relocation.as_ref(),
            &identity_probe,
            postproc_prefs
                .as_ref()
                .is_some_and(|p| p.force_calibration_mode),
            progress_timing,
        );
    }

    /* 结果读数先摘下来（下面 `done` 被逐格搬走：warnings / output_path 都是 move）——
     * 它就是界面「结果 · 成功」那几格，值全取自内核产物，见 `result_facts` */
    let result = result_facts(&done);
    let no_sparse_tower = done.no_sparse_tower.clone();
    let tower_txn = done.tower_txn.clone();

    let mut warnings = done.warnings;
    warnings.extend(archive_warnings);

    // 延后的打印时间：把"该补谁"交给界面（记录 id + 输出路径，都很小）。
    let deferred_print_time = if let Some(paths) = &archived {
        (done.print_time.is_none()).then(|| DeferredPrintTime {
            record_id: record_id_of(paths),
            output: done.output_path.clone(),
        })
    } else {
        None
    };

    /*
     * **学习账记一次**（2026-10-17 晚定口径，作者：「不是使用就增加，是后处理才加」
     * 「机型不符、后面失败不算」）。
     *
     * 位置就在成功出口：走到这儿说明这一趟**真的跑成了**。机型不符的那一趟跳过
     * （哪怕用户选择"继续"，它用的也是一份对不上机型的预设，不该给那份加分）。
     *
     * 钥匙 = 切片器给的绝对路径 → `local:` / `cloud:` 前缀（[`runtime::usage::key_of_path`]）；
     * 落在两个根之外的 TOML（用户放桌面）就不记。写不进去只记日志 ——
     * 这一趟后处理绝不能因为学习账失败而失败。
     */
    if !machine_mismatch {
        if let (Some(internal), Some(user)) = (
            crate::fsx::paths::internal_root_headless(),
            crate::fsx::paths::user_root_headless(),
        ) {
            if let Some(key) =
                crate::runtime::usage::key_of_path_with_content(&internal, &user, &job.toml)
            {
                if let Err(err) = crate::runtime::usage::bump(&internal, &key) {
                    eprintln!("[usage] 记一次后处理失败（不影响这一趟）：{err}");
                }
            }
        }
    }

    Ok(Outcome {
        output: done.output_path,
        elapsed_ms: started.elapsed().as_millis(),
        warnings,
        deferred_print_time,
        result,
        calib_choice,
        relocation,
        no_sparse_tower,
        tower_txn,
    })
}

/// 记录 id = 文件名去掉 **`_meta.json`**（与报告页读口的口径一致）。
///
/// ★ 不能图省事用 `file_stem()`：它剥的是最后一个点之后的部分，
/// 对 `63288.1_20261009_234259_meta.json` 会给出 `…_meta`，于是
/// `find_meta` 去找 `…_meta_meta.json` —— 永远找不到，记录就卡在"正在估算"。
fn record_id_of(paths: &ArchivePaths) -> String {
    paths
        .meta
        .file_name()
        .and_then(|n| {
            n.to_string_lossy()
                .strip_suffix("_meta.json")
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// 归档第一笔：原件备份。返回 `None` = 这次没有归档（没有数据根 / 写失败），
/// 原因作为警告记进 `warnings` —— **调用点照常往下跑**（产物优先，见 `crate::archive`）。
fn archive_begin(
    gcode: &std::path::Path,
    raw: &str,
    warnings: &mut Vec<messages::MessageRef>,
) -> Option<ArchivePaths> {
    let Some(root) = crate::archive::history_root() else {
        warnings.push(messages::MessageRef::new(keys::ARCHIVE_UNAVAILABLE, &[]));
        return None;
    };
    match crate::archive::begin(&root, gcode, raw, crate::archive::now_local()) {
        Ok(paths) => Some(paths),
        Err(e) => {
            warnings.push(messages::MessageRef::new(
                keys::ARCHIVE_BACKUP_FAILED,
                &[("detail", &e.to_string())],
            ));
            None
        }
    }
}

/// 归档第二笔（成功）：复制输出 + 写成功记录。每一步失败都只降级成警告。
#[allow(clippy::too_many_arguments)]
fn archive_success(
    paths: &ArchivePaths,
    job: &HookJob,
    machine: &str,
    done: &postprocess::pipeline::ProcessResult,
    input_size_bytes: u64,
    input_lines: u64,
    // 输入正文（已按行切好）—— 模型俯视几何要扫它（板上那批挤出点）
    content: &[String],
    /*
     * 开场那张表里的三格（切片软件 / 层高 / 喷嘴），**与失败那趟同一份来源**
     * （`run` 里的 `opening_slicer` / `opening_layer_height` / `opening_nozzle`，
     * 取自输入头 + 预设 IR）：回放屏摆的必须是"当时那一屏显示过的数"，
     * 两处各取各的迟早对不上。
     */
    opening_slicer: &str,
    opening_layer_height: f64,
    opening_nozzle: f64,
    started_at: time::OffsetDateTime,
    started: std::time::Instant,
    warnings: &mut Vec<messages::MessageRef>,
    relocation: Option<&crate::archive::RelocationRecord>,
    // 校准件身份探测结果（在机型核对之前那一次读盘拿到的，见 `probe_model_identity`）
    identity: &postprocess::gcode::IdentityProbe,
    // 强制校准模式是宿主偏好、内核 IR 里没有，归档这一层补进报告事实
    force_calibration_mode: bool,
    progress_timing: Option<crate::archive::ProgressTimingRecord>,
) {
    // 延后模式下：输出的复制与 sha 都交给界面进程 —— 这条路上只写记录，不碰那 26MB。
    let deferred = done.print_time.is_none();
    /* 五件套：内核源码快照 + 涂胶高度诊断（2026-12-20）。失败只降级为警告，不改变退出码。 */
    let kernel_snapshot = match crate::kernel_snapshot::write_to(&paths.kernel_src) {
        Ok(()) => crate::archive::KernelSnapshotRecord::from_current(Some(file_name_of(
            &paths.kernel_src,
        ))),
        Err(e) => {
            warnings.push(messages::MessageRef::new(
                keys::ARCHIVE_SNAPSHOT_FAILED,
                &[("detail", &e.to_string())],
            ));
            crate::archive::KernelSnapshotRecord::unavailable(e.to_string())
        }
    };
    let diagnostics = match done.glue_diag.as_ref() {
        Some(doc) => match serde_json::to_string(doc) {
            Ok(json) => {
                let sha = postprocess::pipeline::sha256_hex(json.as_bytes());
                match crate::archive::write_diagnostics(paths, &json) {
                    Ok(()) => crate::archive::DiagnosticsRecord {
                        schema_version: doc.schema_version,
                        status: "ok".into(),
                        file: Some(file_name_of(&paths.diag)),
                        sha256: Some(sha),
                        blocks: Some(doc.totals.blocks),
                        moves: Some(doc.totals.moves),
                        detail: None,
                    },
                    Err(e) => {
                        warnings.push(messages::MessageRef::new(
                            keys::ARCHIVE_DIAG_FAILED,
                            &[("detail", &e.to_string())],
                        ));
                        crate::archive::DiagnosticsRecord {
                            schema_version: doc.schema_version,
                            status: "failed".into(),
                            file: None,
                            sha256: None,
                            blocks: Some(doc.totals.blocks),
                            moves: Some(doc.totals.moves),
                            detail: Some(e.to_string()),
                        }
                    }
                }
            }
            Err(e) => {
                warnings.push(messages::MessageRef::new(
                    keys::ARCHIVE_DIAG_FAILED,
                    &[("detail", &e.to_string())],
                ));
                crate::archive::DiagnosticsRecord {
                    schema_version: doc.schema_version,
                    status: "failed".into(),
                    file: None,
                    sha256: None,
                    blocks: Some(doc.totals.blocks),
                    moves: Some(doc.totals.moves),
                    detail: Some(e.to_string()),
                }
            }
        },
        None => crate::archive::DiagnosticsRecord {
            schema_version: 1,
            status: "unavailable".into(),
            file: None,
            sha256: None,
            blocks: None,
            moves: None,
            detail: Some("diagnostic trace was not enabled".into()),
        },
    };
    let output_file = if deferred {
        None
    } else {
        if let Err(e) = crate::archive::archive_output(paths, &done.output_path) {
            warnings.push(messages::MessageRef::new(
                keys::ARCHIVE_OUTPUT_FAILED,
                &[("detail", &e.to_string())],
            ));
        }
        match crate::archive::sha256_of(&done.output_path) {
            Ok(sha) => match crate::archive::file_fact(&done.output_path, None, sha) {
                Ok(fact) => Some(fact),
                Err(e) => {
                    warnings.push(messages::MessageRef::new(
                        keys::ARCHIVE_FACT_FAILED,
                        &[("detail", &e.to_string())],
                    ));
                    None
                }
            },
            Err(e) => {
                warnings.push(messages::MessageRef::new(
                    keys::ARCHIVE_SHA_FAILED,
                    &[("detail", &e.to_string())],
                ));
                None
            }
        }
    };

    /*
     * **参数快照**（2026-10-21）：把"这一刻预设 TOML 里写着什么"读出来存进记录。
     *
     * 为什么不留着"回头再读"：用户切完往往接着改预设（真机就是这样把擦料塔从 20 改到
     * 101 的），过了这一刻，那份 TOML 已经不在了 —— 报告里显示的就会是"现在的值"，
     * 而用户问的恰恰是"当时那一盘用的是哪个值"。
     *
     * 读不出来不算错：快照整组不摆，记录其余部分照写（与 `detail.glue/tower` 同一口径）。
     */
    let preset_text = std::fs::read_to_string(&job.toml).ok();
    let preset_catalog = crate::fsx::paths::internal_root_headless()
        .and_then(|root| crate::runtime::load_released_catalog(&root).ok());
    let preset_params = preset_text
        .as_deref()
        .zip(preset_catalog.as_ref())
        .and_then(|(text, catalog)| {
            crate::presetdata::params::read_param_values(text, &catalog.registry.params).ok()
        });

    /*
     * **这一份预设里读不出来的参数**（2026-10-21 作者：「报告页面能看到这些对应的错误」）：
     * 与它最初的原文镜像比，缺的项列出来 —— 缺项不报错，但那一项会退回默认值，
     * 结果一定不是用户想的那样。读不到镜像 / 不在用户根 ⇒ 空（不编）。
     */
    let preset_missing: Vec<String> = (|| {
        let root = crate::fsx::paths::internal_root_headless()?;
        let user = crate::fsx::paths::user_root_headless()?;
        let rel = crate::runtime::usage::key_of_path(&root, &user, &job.toml)?
            .strip_prefix("local:")
            .map(str::to_owned)?;
        let origin = crate::runtime::baseline::read_origin_copy(&root, &rel).ok()??;
        let catalog = preset_catalog.as_ref()?;
        let text = preset_text.as_deref()?;
        let lost =
            crate::presetdata::params::missing_param_keys(&origin, text, &catalog.registry.params)
                .ok()?;
        Some(lost.into_iter().map(|(_, label)| label).collect())
    })()
    .unwrap_or_default();

    // 报告字段面（`detail.glue/tower/slicer` + `pipeline[].detail`）的素材 ——
    // 全部是已经在手的事实，报告组装只做搬运（见 `archive::ReportFacts`）。
    let preset_name = file_name_of(&job.toml);
    let output_bytes = std::fs::metadata(&done.output_path).map(|m| m.len()).ok();
    let facts = crate::archive::ReportFacts {
        preset_params: preset_params.as_ref(),
        preset_missing: &preset_missing,
        preset_name: &preset_name,
        input_lines,
        input_bytes: input_size_bytes,
        input_sha256: &done.input_sha256,
        output_bytes,
        in_place: done.output_path == job.gcode,
        ir: &done.detail_facts.ir,
        stats: Some(&done.stats.pass1),
        tower_height: done.stats.tower_height,
        /* 这三格与开场那张表同源（失败那趟也吃同一份），见 `run` 里的 `opening_*`。
        ★ 喷嘴尤其不能读 `done.detail_facts.ir`：成功那趟 pass1 认过头部（值一样），
          但改成读它就是给两条出口埋下两条判据 —— 统一用开场表那一份。 */
        slicer_version: opening_slicer.to_string(),
        layer_height: opening_layer_height,
        nozzle_diameter: opening_nozzle,
        material_facts: material_facts_for(
            &done.detail_facts.ir,
            content.iter().map(String::as_str),
        ),
        header: &done.header_facts,
        calibration_mode: &done.detail_facts.calibration_mode,
        calibration_receipt: done.calibration_receipt.as_slice(),
        /* 这一趟挪过塔 ⇒ 「避让检查」多一行"已挪塔 A → B"（与 `Meta.relocation` 同一份）。
        ★ `archive_success` 的入参本来就是 `Option<&RelocationRecord>`，别再 `as_ref()` */
        relocation,
    };
    let pipeline: Vec<PipelineStep> = done
        .step_timings
        .iter()
        .map(|t| {
            PipelineStep::from_timing(
                t,
                PipelineStatus::Complete,
                None,
                facts.step_detail_lines(t.step),
            )
        })
        .collect();
    let detail = Detail {
        input_file: input_fact(
            &job.gcode,
            input_size_bytes,
            Some(input_lines),
            &done.input_sha256,
        ),
        output_file,
        stats: serde_json::to_value(&done.stats.pass1).ok(),
        print_time: done
            .print_time
            .as_ref()
            .and_then(|pt| serde_json::to_value(pt).ok()),
        // 打印时间是空的 ⇒ 这一趟把它延后了（交给常驻进程）⇒ 先标 `computing`。
        print_time_status: if done.print_time.is_none() {
            Some(crate::archive::PRINT_TIME_COMPUTING.to_string())
        } else {
            None
        },
        estimated_print_seconds: done.print_time.as_ref().map(|pt| pt.total_seconds),
        glue: Some(facts.glue(&done.stats.pass1)),
        ironing: Some(facts.ironing(&done.stats.pass1)),
        tower: Some(facts.tower()),
        slicer: Some(facts.slicer()),
        filament: done.filament.map(|u| crate::archive::FilamentFacts {
            slicer_grams: u.slicer_grams,
            tower_grams: u.tower_grams,
            total_grams: u.total_grams,
        }),
        // 证据链：**成功那一趟也写**（原来这些值在 `resolve_profile` 之后就被消费掉了，
        // 成功时一个字都不留 —— "为什么这次用了加长版的基准"永远无法解释）。
        calibration: calibration_facts(identity, done),
        /* 本次后处理的动作事实（报告「本次后处理」分组）。
         * 强制校准模式是宿主偏好、内核 IR 里没有 ⇒ 在这一层补上。 */
        actions: {
            let mut a = done.actions.clone();
            a.force_calibration_mode = Some(force_calibration_mode);
            Some(a)
        },
        /* 参数快照：预设 TOML 那一刻的值 + IR 终态（见 `archive::ParamSnapshot`） */
        snapshot: facts
            .snapshot()
            .map(|s| s.with_preset_sha256(preset_text.as_deref())),
        z_clamp: Some(done.z_clamp.clone()),
        calibration_table: crate::runtime::calib_table::calibration_table_facts(),
        /* 调试那一趟的参数 —— 普通那趟是 `None`，这一格就缺键 */
        debug: done.debug.as_ref().map(|d| crate::archive::DebugFacts {
            wait_x: d.wait_x,
            wait_y: d.wait_y,
            /* 两组等待位：`None` = 跟随驻点位，报告里写 `null`，写回据此跳过 */
            mount_wait_x: d.mount_wait_x,
            unmount_wait_x: d.unmount_wait_x,
            mount_x: d.mount_x,
            unmount_x: d.unmount_x,
            speed: d.speed,
            test_mount: d.test_mount,
            test_unmount: d.test_unmount,
        }),
    };
    let meta = Meta {
        schema_version: Meta::SCHEMA_VERSION,
        started_at: crate::archive::display_stamp(started_at),
        finished_at: crate::archive::display_stamp(crate::archive::now_local()),
        elapsed_ms: started.elapsed().as_millis() as u64,
        preset_name,
        machine_type: machine.to_string(),
        preset_path: job.toml.display().to_string(),
        gcode_path: job.gcode.display().to_string(),
        gcode_display_name: Some(crate::archive::display_gcode_name(
            &job.gcode,
            &crate::archive::run_tag_at(started_at),
        )),
        // 3MF 模型名：内核在 parse 步取的那一格（G-code 还在临时目录里时读的）。
        // 失败了也有 —— 见 `archive_failure`。
        model_name: done.header_facts.model_name.clone(),
        /* 拉起这一趟的那个切片器进程（父进程）—— 引导层靠它认"我刚才切的那一份" */
        slicer_pid: crate::parent::pid(),
        // 这份产物是哪一次编译写的（与启动日志同一串）："明明修了还在"时先看这一格
        build: Some(crate::build_fingerprint()),
        // 同一件事的结构化三格：报告页标题下显示「内核 v… · 编译于 …」
        kernel: Some(crate::archive::KernelStamp::current()),
        invocation: crate::archive::invocation(),
        /* 句子与指代都写：`warnings` 是这一刻的语言（人肉排查 / 老读者），
        `warningRefs` 才是真值 —— 报告页按**打开时**的语言重说（见 `ipc::report`） */
        warnings: done.warnings.iter().map(|w| w.text()).collect(),
        warning_refs: Some(done.warnings.clone()),
        error: None,
        error_key: None,
        error_args: None,
        cancelled: false,
        pipeline,
        /* 成功那一趟没有碰撞事实（撞了就走不到这里）—— 这一格恒 `null` */
        collision: None,
        /* **模型在板上占哪一块**（2026-10-27 作者：「把它模型的包围盒也显示出来，就是后处理
        的时候碰撞检测的那个显示的一样的，复用的」）：报告页擦料塔那一栏的俯视图用它
        画模型。几何与碰撞检测同一套切法（内核 `model_map_facts`），这里只调用、不新算。 */
        model_map: match done.model_footprint.as_ref() {
            Some(foot) => postprocess::postproc::disk::model_map_from_footprint(
                foot,
                content,
                &done.detail_facts.ir,
            ),
            None => model_map_of(content, &done.detail_facts.ir),
        },
        /* 成功那趟没有越界几何（越界了就走不到这里）—— 这一格恒 `null` */
        boundary: None,
        /* 挪过塔就记一笔（成功那趟也可能挪过 —— 那正是"挪完复检通过"） */
        relocation: relocation.cloned(),
        no_sparse_tower: done.no_sparse_tower.clone(),
        tower_txn: done.tower_txn.clone(),
        kernel_snapshot: Some(kernel_snapshot),
        diagnostics: Some(diagnostics),
        progress_timing,
        detail,
    };
    if let Err(e) = crate::archive::write_meta(paths, &meta) {
        warnings.push(messages::MessageRef::new(
            keys::ARCHIVE_META_FAILED,
            &[("detail", &e.to_string())],
        ));
    }
}

/// **失败 / 取消那几条出口**也要的那几格报告事实（2026-11-04）。
///
/// 作者：「失败的管线也要写清楚呀，这些都需要呀，不然他回放的时候，这些内容都还是
/// 一条横杠」「像这些信息，就算是失败的，也能显示出来呀，因为你读取进去了，知道了呀」。
///
/// 那些格子里的值（耗材 / 喷嘴 / 层高 / 切片软件 / 机型维度 / 禁区数 / 读了几行…）
/// **开跑之前就已经读到了** —— 失败只说明后面没走完，不说明前面没读。
///
/// # 为什么是「进管线之前」那一份 IR
///
/// 内核按值收 IR（`IrProcessRequest.ir`），搬走之后钩子这边再也借不到 ——
/// 与 `model_map` 同一条理由。抄的是**同一份**（`ir.clone()`），不是重读预设：
/// 重读会跟着盘上的新内容走，而这一趟跑的确实是旧的那份。
///
/// # 只写"确凿的"那几步
///
/// 每步明细走的还是 [`crate::archive::ReportFacts::step_detail_lines`]（成功 / 失败
/// **同一个出口**）：pass1 之后那几步要靠跑完才有的统计，这里 `stats: None` 让它们
/// 返回 `None` —— 记录里不会冒出"层索引 0"这种拿默认值凑出来的假数。
struct FailureFacts {
    ir: postprocess::ir::Ir,
    preset_name: String,
    input_lines: u64,
    input_bytes: u64,
    input_sha256: String,
    calibration_mode: String,
    header: postprocess::pipeline::HeaderFacts,
    slicer_version: String,
    layer_height: f64,
    /// 开场表里那个「头部自报优先」的喷嘴（**不是** `ir.machine.nozzle_diameter`）——
    /// 失败那趟没跑到 pass1，IR 里这一格还是 0，见 `archive::ReportFacts` 的头注。
    nozzle_diameter: f64,
    /// 失败归档也带耗材事实：报告回放要能显示当时那一盘用的是什么料。
    material_facts: postprocess::postproc::material_facts::MaterialFacts,
}

impl FailureFacts {
    /// 抄一份"进管线之前"的事实。**只在那几条失败出口调用** —— 里面要算一次输入 sha。
    ///
    /// 参数多是这一层的性质（同一时刻的七八格事实要一次抄齐），不是拆得不够：
    /// 与 `archive_success` / `archive_failure` 同一条理由，就地放行（这两处已有）。
    #[allow(clippy::too_many_arguments)]
    fn capture(
        ir: &postprocess::ir::Ir,
        content: &[String],
        raw: &str,
        job: &HookJob,
        calibration_mode: &str,
        slicer_version: &str,
        layer_height: f64,
        nozzle_diameter: f64,
    ) -> Self {
        Self {
            ir: ir.clone(),
            preset_name: file_name_of(&job.toml),
            input_lines: raw.lines().count() as u64,
            input_bytes: raw.len() as u64,
            /* sha 只在这几条出口现算：成功那趟由内核算过、也写进记录了，别为存档再跑一遍 */
            input_sha256: postprocess::pipeline::sha256_hex(raw.as_bytes()),
            calibration_mode: calibration_mode.to_string(),
            /* 头部那 5 个事实（机型预设名 / 工艺预设名 / 熨烫开关）——
            与内核 parse 步**同一个函数**，不是另写一份解析 */
            header: postprocess::pipeline::header_facts(content, &job.gcode.display().to_string()),
            slicer_version: slicer_version.to_string(),
            layer_height,
            nozzle_diameter,
            material_facts: material_facts_for(ir, content.iter().map(String::as_str)),
        }
    }

    /// 拼成归档那一层要的形状（`stats: None` = 这一趟没跑到 pass1）。
    fn report<'a>(
        &'a self,
        relocation: Option<&'a crate::archive::RelocationRecord>,
    ) -> crate::archive::ReportFacts<'a> {
        crate::archive::ReportFacts {
            preset_name: &self.preset_name,
            input_lines: self.input_lines,
            input_bytes: self.input_bytes,
            input_sha256: &self.input_sha256,
            /* 这一趟没写出文件 ⇒ `Write` 那一步的明细整行不写（见 `step_detail_lines`） */
            output_bytes: None,
            in_place: false,
            ir: &self.ir,
            stats: None,
            tower_height: 0.0,
            slicer_version: self.slicer_version.clone(),
            layer_height: self.layer_height,
            nozzle_diameter: self.nozzle_diameter,
            material_facts: self.material_facts.clone(),
            header: &self.header,
            calibration_mode: &self.calibration_mode,
            preset_params: None,
            preset_missing: &[],
            calibration_receipt: &[],
            relocation,
        }
    }
}

/// 归档第三笔（失败 / 取消）：写 error 记录（没有输出件）。
///
/// 这里的失败只进日志（`tracing::warn`）—— 调用点马上就要把 `Err` 返回给切片器，
/// 没有一条能把警告带给用户的通道；但归档失败必须留下痕迹（排查用）。
#[allow(clippy::too_many_arguments)]
fn archive_failure(
    archived: &Option<ArchivePaths>,
    job: &HookJob,
    machine: &str,
    err: &HookError,
    cancelled: bool,
    input_size_bytes: u64,
    started_at: time::OffsetDateTime,
    started: std::time::Instant,
    // 已经跑到的那几步（`StepRecorder` 记的账）。管线还没进（预设错 / 停在问句）就给空。
    pipeline: Vec<PipelineStep>,
    // 碰撞那一趟的事实（`HookError::collision()`）—— 不是碰撞就是 `None`。
    collision: Option<postprocess::postproc::disk::collision::CollisionFacts>,
    // 报告页那几格事实（切片组 + 每步明细）。**读输入都读不成的那条出口给 `None`**
    // （那时手里确实什么都没有）—— 见 [`FailureFacts`]。
    facts: Option<&FailureFacts>,
    // 挪塔那一趟的记录（2026-10-18）—— 没走到那一问就是 `None`。
    relocation: Option<&crate::archive::RelocationRecord>,
    // **模型俯视几何**（2026-10-27）：失败那趟没有 IR 终态，由调用方拿"当时那份 IR 的
    // 机器维度 + 正文"算好递进来（`model_map_from`）。给不出就是 `None`。
    model_map: Option<postprocess::postproc::disk::collision::ModelMapFacts>,
    // 校准件身份探测结果。**失败也要留**（作者："不能只在成功时产生"）——
    // 身份冲突就把两边的原值留在记录里，那正是复盘要看的东西。
    identity: &postprocess::gcode::IdentityProbe,
    // 进度事件间隔 / 长等待摘要（管线还没开跑就失败的出口给 None）。
    progress_timing: Option<crate::archive::ProgressTimingRecord>,
) {
    let Some(paths) = archived else { return };
    let error = conclusion_line(err);
    /* 失败 / 取消也留下五件套里的快照与最小诊断（没有跑出涂胶块 ⇒ blocks 为空）。 */
    let kernel_snapshot = match crate::kernel_snapshot::write_to(&paths.kernel_src) {
        Ok(()) => crate::archive::KernelSnapshotRecord::from_current(Some(file_name_of(
            &paths.kernel_src,
        ))),
        Err(e) => {
            tracing::warn!(error = %e, "内核源码快照写入失败（失败/取消那一条）");
            crate::archive::KernelSnapshotRecord::unavailable(e.to_string())
        }
    };
    let diagnostics = {
        let preset_text = std::fs::read_to_string(&job.toml).unwrap_or_default();
        let opts = postprocess::postproc::pass1::glue_trace::TraceOptions {
            record_id: record_id_of(paths),
            kernel_version: crate::runtime::structure::APP_VERSION.to_owned(),
            kernel_commit: crate::GIT_COMMIT.to_owned(),
            kernel_snapshot_id: crate::kernel_snapshot::SNAPSHOT_ID.to_owned(),
            param_snapshot_id: (!preset_text.is_empty())
                .then(|| crate::archive::preset_text_sha256(&preset_text)),
            embed_diag: false,
        };
        let input_sha = facts.map(|f| f.input_sha256.as_str()).unwrap_or("");
        let status = if cancelled { "cancelled" } else { "failed" };
        let doc = postprocess::postproc::pass1::glue_trace::failure_doc(
            &opts,
            input_sha,
            status,
            Some(&error),
        );
        match serde_json::to_string(&doc) {
            Ok(json) => {
                let sha = postprocess::pipeline::sha256_hex(json.as_bytes());
                match crate::archive::write_diagnostics(paths, &json) {
                    Ok(()) => crate::archive::DiagnosticsRecord {
                        schema_version: doc.schema_version,
                        status: "ok".into(),
                        file: Some(file_name_of(&paths.diag)),
                        sha256: Some(sha),
                        blocks: Some(0),
                        moves: Some(0),
                        detail: None,
                    },
                    Err(e) => {
                        tracing::warn!(error = %e, "涂胶诊断写入失败（失败/取消那一条）");
                        crate::archive::DiagnosticsRecord {
                            schema_version: doc.schema_version,
                            status: "failed".into(),
                            file: None,
                            sha256: None,
                            blocks: Some(0),
                            moves: Some(0),
                            detail: Some(e.to_string()),
                        }
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "涂胶诊断序列化失败（失败/取消那一条）");
                crate::archive::DiagnosticsRecord {
                    schema_version: doc.schema_version,
                    status: "failed".into(),
                    file: None,
                    sha256: None,
                    blocks: Some(0),
                    moves: Some(0),
                    detail: Some(e.to_string()),
                }
            }
        }
    };
    /*
     * **每一步的小字**（2026-11-04）：跑完的那几步从同一份事实里摊出来
     * （`step_detail_lines` 与成功那趟同一个出口）。停在这一步的不摊 —— 那一步的
     * 结论在结论组/红卡里，硬摊会摊出"没撞到"这种与事实相反的句子。
     */
    let report = facts.map(|f| f.report(relocation));
    let mut pipeline = pipeline;
    if let Some(r) = report.as_ref() {
        for step in pipeline
            .iter_mut()
            .filter(|s| s.status == PipelineStatus::Complete)
        {
            if let Some(id) = postprocess::pipeline::Step::from_id(step.id) {
                step.detail_lines = r.step_detail_lines(id);
            }
        }
    }
    let tower_txn = failure_tower_txn(err, collision.as_ref(), relocation);
    let meta = Meta {
        schema_version: Meta::SCHEMA_VERSION,
        started_at: crate::archive::display_stamp(started_at),
        finished_at: crate::archive::display_stamp(crate::archive::now_local()),
        elapsed_ms: started.elapsed().as_millis() as u64,
        preset_name: file_name_of(&job.toml),
        machine_type: machine.to_string(),
        preset_path: job.toml.display().to_string(),
        gcode_path: job.gcode.display().to_string(),
        gcode_display_name: Some(crate::archive::display_gcode_name(
            &job.gcode,
            &crate::archive::run_tag_at(started_at),
        )),
        // 失败 / 取消没有 IR 终态（没有 `HeaderFacts`），模型名**单独取一次** ——
        // G-code 还在切片器临时目录里，这一格照样拿得到（列表里那条失败记录也该有它）。
        model_name: postprocess::gcode::model_name(&job.gcode),
        /* 失败 / 取消也记：这一趟同样是**那个**切片器拉起来的（见成功那一处） */
        slicer_pid: crate::parent::pid(),
        // 这份产物是哪一次编译写的（与启动日志同一串）："明明修了还在"时先看这一格
        build: Some(crate::build_fingerprint()),
        // 同一件事的结构化三格：报告页标题下显示「内核 v… · 编译于 …」
        kernel: Some(crate::archive::KernelStamp::current()),
        invocation: crate::archive::invocation(),
        /* 失败 / 取消那几条出口没有内核警告；空数组 = "这一格是新的、确实没有"，
        与"旧记录没这一格"（`null`）分得开 */
        warnings: Vec::new(),
        warning_refs: Some(Vec::new()),
        error: Some(error),
        /*
         * ★ 存**原因键 + 参数**，不是"拿整句去反查"（2026-10-31 修）。
         *
         * 原来这里是 `key_of_exact_text(&error)` —— 比的是表里 `text` 的整句相等，
         * 而 `error` 是 `conclusion_line` 渲染出来的结论行（`已停止：{原因}［{码}］`），
         * 永远对不上 ⇒ `errorKey` 恒 `None` ⇒ 报告页只能原地摆写入那一刻的句子。
         * 钩子是由切片器拉起来的，默认语言是简体，于是日语/英语界面上那句永远是中文
         * （作者 2026-10-31 截图：`已停止：这一盘没有做后处理，原文件没有被改动［W_SYS_CANCELLED_001］`）。
         *
         * 现在把"是哪一条原因、参数各是什么"原样记下；读的时候由
         * `ipc::report` 按当前语言重新拼结论行（框子 + 码与写入侧同一套判定）。
         * 老记录没有这一格 ⇒ 照旧原样摆，不猜。
         */
        error_key: Some(err.reason().key().to_owned()),
        error_args: {
            let params = err.reason().params();
            (!params.is_empty()).then(|| {
                params
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect::<std::collections::BTreeMap<_, _>>()
            })
        },
        cancelled,
        pipeline,
        collision,
        /* 模型俯视几何：失败那趟也画（碰撞那一屏的模型框就靠它，report 页的擦料塔
        那一栏同样读它）—— 调用方算好递进来，见 `model_map_from`。 */
        model_map,
        /* 越界那一趟的几何挂在错误上（`HookError::boundary`）—— 与结算消息同一份 */
        boundary: err.boundary().cloned(),
        relocation: relocation.cloned(),
        no_sparse_tower: err.no_sparse().cloned(),
        tower_txn,
        kernel_snapshot: Some(kernel_snapshot),
        diagnostics: Some(diagnostics),
        progress_timing,
        detail: Detail {
            /* 失败 / 取消那趟没有后处理动作可记；报告页这 10 行用 `—` 占位 */
            actions: None,
            /* 失败那趟不记调试参数：没写产物，记下来也解释不了什么 */
            debug: None,
            input_file: input_fact(&job.gcode, input_size_bytes, None, ""),
            output_file: None,
            stats: None,
            print_time: None,
            print_time_status: None, // 失败/取消不算估算，不写状态
            estimated_print_seconds: None,
            // 失败 / 取消没有 IR 终态 ⇒ 这两组整组不写（页面口径：没给就不摆）。
            // ★ 它们要的是**跑完才有的数**（涂胶总长 / 塔层数），失败那趟本来就没有。
            glue: None,
            ironing: None,
            tower: None,
            /*
             * 切片这一组**照写**（2026-11-04）：耗材 / 喷嘴 / 层高 / 切片软件 / 熨烫 /
             * 支撑类型全是开跑之前就读到的 —— 回放屏不再是一排横杠
             * （作者：「像这些信息，就算是失败的，也能显示出来呀」）。
             */
            slicer: report.as_ref().map(|r| r.slicer()),
            filament: None,
            calibration: calibration_facts_failed(identity),
            /* 失败 / 取消没有 IR 终态 ⇒ 快照整组不摆（不编） */
            snapshot: None,
            z_clamp: None,
            calibration_table: crate::runtime::calib_table::calibration_table_facts(),
        },
    };
    if let Err(e) = crate::archive::write_meta(paths, &meta) {
        tracing::warn!(error = %e, "执行记录写入失败（失败/取消那一条）");
    }
}

/// 3MF 里那条身份 → `Mode`。**全仓唯一把身份字变成 `Mode` 的地方**（钩子这一侧）。
///
/// 解析器只有 `calibration::parse_mode_id` 一个；`gcode::model_identity` 那层是叶子模块
/// （不许引用本 crate 其他模块，见 `tests/boundaries.rs`），所以它只交出原值，由这里解析。
/// 认不出（没写、写错、写成旧口径 `XY`）一律 `Mode::None` —— **不猜**。
fn mode_of(identity: &postprocess::gcode::IdentityProbe) -> calibration::Mode {
    identity
        .identity_3mf
        .as_deref()
        .and_then(calibration::parse_mode_id)
        .unwrap_or(calibration::Mode::None)
}

/// 实测外形（宽, 高）：**模型包围盒**（排除 `FEATURE: Support*` 特征挤出）的宽高；
/// 算不出来 = `None`。
///
/// 认档与图案基准都用这一口径：校准件可能带支撑（支撑随切片生成会变，模型不变），
/// 量整盘挤出会把支撑外扩算进去、认档就串了；旧校准板没有支撑特征 ⇒ 与整盘同值。
/// 强制校准模式下 `None` 与「对不上任何一块板」同一条路 —— 没有外形就没有依据，不猜。
fn calibration_size(content: &[String]) -> Option<(f64, f64)> {
    postprocess::postproc::disk::compute_model_bbox(content)
        .ok()
        .map(|b| (b.x_max - b.x_min, b.y_max - b.y_min))
}

/// 校准件验收那一组（`detail.calibration`）—— **只搬运，不判定**。
///
/// 两边素材都在手上：`identity` 是机型核对之前那一次探测（3MF 身份 + G-code 标记 + 判定），
/// `done.calibration_receipt` 是第 7 步 dry-run 认档的结果（实测尺寸 / 命中档 / 容差）。
///
/// 普通模型那一趟：探测是 `Absent`、回执是 `None` ⇒ 整组**不写**（返回 `None`），
/// 报告页自然不摆这一块。旧记录也一样（读到 `null`）。
fn calibration_facts(
    identity: &postprocess::gcode::IdentityProbe,
    done: &postprocess::pipeline::ProcessResult,
) -> Option<crate::archive::CalibrationFacts> {
    let receipts = done.calibration_receipt.as_slice();
    // 既没身份、又没回执 ⇒ 这就是一盘普通模型，别给报告页添一块空表。
    if identity.verdict == postprocess::gcode::IdentityVerdict::Absent && receipts.is_empty() {
        return None;
    }
    /* 「最终用的身份」取**内核实际跑的那个**（`detail_facts.calibration_mode`），
    不是 3MF 里那个原值 —— 两者理应相同（钩子把 `calib_mode` 传进管线），
    但记录要回答的是"实际执行了什么"，所以记内核那一份。 */
    let ran = done.detail_facts.calibration_mode.as_str();
    Some(build_calibration_facts(
        identity,
        receipts,
        (!ran.is_empty()).then_some(ran),
    ))
}

/// 失败 / 取消那一趟：尺寸与档位拿不到（管线可能没跑到第 7 步），
/// 但**身份那一半照写** —— 冲突、标记缺失、原始模型被移走，恰恰都是失败时最该看的。
fn calibration_facts_failed(
    identity: &postprocess::gcode::IdentityProbe,
) -> Option<crate::archive::CalibrationFacts> {
    if identity.verdict == postprocess::gcode::IdentityVerdict::Absent {
        return None;
    }
    Some(build_calibration_facts(identity, &[], None))
}

fn build_calibration_facts(
    identity: &postprocess::gcode::IdentityProbe,
    receipts: &[postprocess::postproc::calibration::CalibrationReceipt],
    modes: Option<&str>,
) -> crate::archive::CalibrationFacts {
    let modes = modes.filter(|m| !m.is_empty());
    /* 身份串按 `+` 拆开，与回执一一对应（两边都是执行顺序）。 */
    let labels: Vec<&str> = modes.map(|m| m.split('+').collect()).unwrap_or_default();
    let first = receipts.first();
    crate::archive::CalibrationFacts {
        origin: identity.origin.clone(),
        identity_3mf: identity.identity_3mf.clone(),
        verdict: identity.verdict.as_str().to_string(),
        note: identity.note.clone(),
        measured: first
            .and_then(|r| r.measured)
            .map(|b| [b.x_min, b.x_max, b.y_min, b.y_max]),
        profile_id: first.and_then(|r| r.profile_id.clone()),
        tolerance: first.and_then(|r| r.tolerance),
        footprint: first.and_then(|r| r.footprint).map(|(w, h)| [w, h]),
        mode: modes.map(str::to_string),
        plates: (!receipts.is_empty()).then(|| {
            receipts
                .iter()
                .enumerate()
                .map(|(i, r)| crate::archive::CalibrationPlateFacts {
                    mode: labels.get(i).copied().unwrap_or_default().to_string(),
                    measured: r.measured.map(|b| [b.x_min, b.x_max, b.y_min, b.y_max]),
                    profile_id: r.profile_id.clone(),
                    tolerance: r.tolerance,
                    footprint: r.footprint.map(|(w, h)| [w, h]),
                })
                .collect()
        }),
    }
}

/// 输入侧的文件事实：**大小由调用方给**（原文字节数），不从盘上读 ——
/// 原地覆盖之后 `job.gcode` 里已经是输出了，从盘上量出来的是输出大小
/// （踩过一次的坑，判据见 `archive::input_file_fact` 那一条回归测试）。
fn input_fact(
    gcode: &std::path::Path,
    size_bytes: u64,
    lines: Option<u64>,
    sha256: &str,
) -> FileFact {
    crate::archive::input_file_fact(gcode, size_bytes, lines, sha256.to_string())
}

/// 两边机型对不上吗。
///
/// 判据只有三条，别加码：
/// 1. G-code 那边**认得出**（`UNKNOWN` / 空串 = 认不出，那不算不匹配 —— 老 G-code 里
///    经常没有机型标记，为此拦人是另一种错）；
/// 2. 两边都非空；
/// 3. 归一后不相等（大小写与别名差异不算不匹配）。
pub fn is_machine_mismatch(preset_machine: &str, gcode_machine: &str) -> bool {
    use postprocess::postproc::machine_dims::normalize_to_canonical;
    let g = gcode_machine.trim();
    if g.is_empty() || g.eq_ignore_ascii_case("UNKNOWN") {
        return false;
    }
    let p = normalize_to_canonical(preset_machine.trim());
    let g = normalize_to_canonical(g);
    !p.is_empty() && !g.is_empty() && p != g
}

/// **结论那一行**：切片器的 stderr、执行记录的 `error` 字段共用这一处。
///
/// 三档分得开：失败且**有码** ⇒ `处理失败：<原因>［<码>］`；失败但没码（理论分支，表里
/// 也留了一条）⇒ `处理失败：<原因>`；取消/看门狗 ⇒ `已取消：…` / `已停止：…［码］`。
///
/// ★ 这里**一个字都不写死**：四个框子都在 `messages.toml`（`hook.line.*`）。
/// 曾经这一行是 `处理失败 [外层码]：外层变体名: 里层码: 真原因` ——
/// 用户在一句话里读到两个码，谁也看不出哪个才是原因（2026-10-09 作者点名的那条）。
pub fn conclusion_line(err: &HookError) -> String {
    let reason = err.reason();
    let params = |reason_text: &str, code: &str| {
        vec![
            ("reason", reason_text.to_string()),
            ("code", code.to_string()),
        ]
    };
    match (err.cancelled(), reason.code()) {
        (false, Some(code)) => {
            let p = params(&reason.slicer(), &code);
            messages::text(keys::LINE_FAILED, &refs(&p))
        }
        (false, None) => {
            let p = params(&reason.slicer(), "");
            messages::text(keys::LINE_FAILED_NOCODE, &refs(&p))
        }
        (true, Some(code)) => {
            let p = params(&reason.slicer(), &code);
            messages::text(keys::LINE_STOPPED, &refs(&p))
        }
        (true, None) => {
            /* 这一档以前不带码，日志里是 `code=""`。现在每一句都带码（作者 2026-10-17：
            「就算信息不全，也能通过错误码找到对应的」）——
            `hook.line.cancelled` 自己就声明了 `W_LINE_CANCELLED_001`。 */
            let code = messages::code_of(keys::LINE_CANCELLED).unwrap_or_default();
            let p = params(&reason.slicer(), &code);
            messages::text(keys::LINE_CANCELLED, &refs(&p))
        }
    }
}

/// 成功那一行（界面结论与 stderr 同一句）。**公开**是给假钩子
/// （`bin/hook-sim.rs`）用的：演示屏上的字因此与真跑一次一模一样，不再是手抄一份。
pub fn success_line(output: &Path, elapsed_ms: u128) -> String {
    messages::text(
        keys::OK,
        &[
            ("output", &output.display().to_string()),
            ("ms", &elapsed_ms.to_string()),
        ],
    )
}

/// 界面回的那个**选项 id** → 写进 IR 的**管线常量**。
///
/// ★★★ 这两套字**不一样**，别把它们当同一个（2026-10-17 真机事故）：
///
/// | 谁 | `print` 那一支 | `direct` 那一支 |
/// | --- | --- | --- |
/// | 选项 id（`hook_ipc::CHOICE_CALIB_*`，界面回给钩子的） | `"print"` | `"direct"` |
/// | 管线常量（`postprocess::ir::CALIBRATION_EXEC_*`，写进 IR 的） | `"print_then_calibrate"` | `"direct_calibrate"` |
///
/// 拿 `"direct"` 去跟 `"direct_calibrate"` 比永远是 false —— 那样写出来的结果是**两颗按钮
/// 都按"先打印，再校准"跑**（作者选的"直接校准"，切出来还是有打印件）。
///
/// 认不出的 id 一律按 `print`：那是"什么都不改"的那一支，也是预设原本就写着的那种。
pub fn calib_exec_mode_of(choice_id: &str) -> &'static str {
    if choice_id == crate::hook_ipc::CHOICE_CALIB_DIRECT {
        postprocess::ir::CALIBRATION_EXEC_DIRECT_CALIBRATE
    } else {
        postprocess::ir::CALIBRATION_EXEC_PRINT_THEN_CALIBRATE
    }
}

/// 选项 id → 结论里那个 `calib_choice`（`"print"` / `"direct"`，界面与报告按它分文案）。
pub fn calib_choice_of(choice_id: &str) -> &'static str {
    if choice_id == crate::hook_ipc::CHOICE_CALIB_DIRECT {
        "direct"
    } else {
        "print"
    }
}

/// 校准件那一趟的**那一句结论**（两种跑法都是成功，只有这句不同）。
///
/// `None` = 不是校准件这一趟 ⇒ 调用方走 [`success_line`]。键住 `messages.toml`
/// （`hook.calib_done_print` / `hook.calib_done_direct`）—— 界面与报告读的是同一组，
/// **不许在 JSX 里另写一份**。
pub fn calib_done_line(choice: Option<&str>) -> Option<String> {
    let key = match choice? {
        "print" => keys::CALIB_DONE_PRINT,
        "direct" => keys::CALIB_DONE_DIRECT,
        _ => return None,
    };
    Some(messages::text(key, &[]))
}

/// 失败/取消时往 stderr 写的**那几行**（**纯函数**，判据咬得住"日志路径那一行在不在"）。
///
/// 第一行是结论（切片器框里就它）；第二行（可选）是这一趟的日志落点。
pub fn failure_lines(err: &HookError, log: Option<&Path>) -> Vec<String> {
    let mut lines = vec![conclusion_line(err)];
    if let Some(path) = log {
        lines.push(messages::text(
            keys::LOG_PATH,
            &[("path", &path.display().to_string())],
        ));
    }
    lines
}

/// `Vec<(&str, String)>` → 渲染要的 `&[(&str, &str)]`（两条渲染路径都过这里，不各写一遍）。
fn refs<'a>(params: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    params.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

/// **钩子进程的入口**：接上通道 → 干活 → 把结论写进通道 → 立刻退。
///
/// 参数 [`crate::boot::Runtime`] 是「运行时数据已经装好」的凭据 —— 这一趟要查机型表，
/// 拿不到凭据就进不来（见 [`crate::boot`]）。`hook::run` 与判据那条无通道的路不走它。
///
/// 退出码与那一行 stderr 是切片器看得见的全部；进度与结论是**给界面那扇窗看的**，
/// 写不出去也不影响成败（产物优先于界面，见 [`crate::hook_ipc`]）。
pub fn run_with_channel(_boot: &crate::boot::Runtime, job: &HookJob) -> ExitCode {
    let cancel = CancelToken::new();
    /* Ctrl-C → 协作取消（不是硬杀）：内核在步骤边界停下，`.part` 丢掉、原文件不动。
    装不上处理器**不阻断**这一趟 —— 用户按 Ctrl-C 时最坏退回默认硬杀。 */
    if let Err(e) = ctrlc::set_handler({
        let token = cancel.clone();
        move || token.cancel()
    }) {
        eprintln!("Ctrl-C 处理器装配失败（{e}），继续但不支持协作取消");
    }

    /* 内部根（钩子这侧没有 AppHandle，靠标识符自己算）：两处要用 —— 端点文件与日志目录。
    算不出来 ⇒ 一条"没有界面、也没有日志"的线：照旧干活（见 `obs::hook_log` 模块头） */
    let root = crate::fsx::paths::internal_root_headless();
    /* 钩子语言再按盘上界面语言落一次（main.rs 已经落过一次；这里与连接/日志用同一
     * 个根再确认，避免外部切片器拉起时早期步骤已按默认中文渲染文案）。 */
    if let Some(root) = &root {
        crate::runtime::app_state::apply_lang(
            crate::runtime::app_state::locale(root).ok().flatten(),
        );
    }
    let log = root
        .as_ref()
        .and_then(|root| crate::obs::hook_log::init(&root.join("logs")));
    tracing::info!(
        input = %job.gcode.display(),
        preset = %job.toml.display(),
        "后处理开始"
    );
    /* 校准档表来源（裁决发生在 Runtime::initialize，早于日志初始化）——
    这里补一条落进 hook.log，OTA 生效 / 回落出厂份及原因都看得见。 */
    if let Some(f) = crate::runtime::calib_table::calibration_table_facts() {
        match &f.fallback_reason {
            None => tracing::info!(
                source = f.source,
                sha256 = %f.sha256,
                "校准档表：用云端档表"
            ),
            Some(reason) => tracing::warn!(
                source = f.source,
                sha256 = %f.sha256,
                reason = %reason,
                "校准档表：用本地内置档表"
            ),
        }
    }

    let client = match &root {
        Some(root) => crate::hook_ipc::Client::connect_or_spawn(root, &cancel),
        None => crate::hook_ipc::Client::headless(&cancel),
    };
    /* ★ 开场那一条 `Hello` **不在这里发**（2026-10-14）：它现在**连事实一起**走一条，
    而事实要等输入读进来、预设载完才算得出来 —— 发点搬进了 [`run`]，见那儿
    "开场那一条"那段注释。 */

    /* 看门狗：偶尔抬头看一次"还在动吗"，到点就**请求取消**并把理由写进结论 */
    let watch = Watch::new();
    spawn_watchdog(watch.clone(), cancel.clone());

    let started = Instant::now();
    let mut sink = ChannelSink {
        client: &client,
        watch: watch.clone(),
        last_step: None,
    };
    let mut asker = ChannelAsker { client: &client };
    /* ★ 判据是 `can_ask()`，**不是 `connected()`**（2026-11-18 作者：「就算我设置静默也要
    弹出来让我选择」）：静默档此刻没人听，但问句那一侧会把界面叫起来，所以这条路照样
    走"问"，而不是直接吃一个 `E_CFG_MISMATCH_001` 硬错。 */
    let mismatch = if client.can_ask() {
        MismatchPolicy::Ask(&mut asker)
    } else {
        MismatchPolicy::Refuse
    };

    // 打印时间**只在真的有界面接手时**才交出去 —— 没人接手就自己算完，记录才完整。
    let done = run(
        job,
        &mut sink,
        &cancel,
        mismatch,
        client.connected(),
        UiLine::Send(&client),
    );
    if let Ok(done) = &done {
        if let Some(d) = &done.deferred_print_time {
            client.send(&crate::hook_ipc::FromHook::DeferPrintTime {
                record_id: d.record_id.clone(),
                output: d.output.display().to_string(),
            });
        }
    }
    let payload = finished_payload(
        &done,
        started.elapsed().as_millis(),
        sink.last_step(),
        watch.reason(),
        /* 失败出口那份记录挂在错误上（成功出口读 `Outcome.relocation`） */
        done.as_ref().err().and_then(HookError::relocation),
    );
    /* 先落终态凭据、再走通道：通道写失败 / 丢行 / 前端订阅缝时，界面仍能从盘上收敛 */
    if let Some(root) = &root {
        crate::hook_ipc::write_finished_receipt(root, &payload);
    }
    client.send(&crate::hook_ipc::FromHook::Finished(Box::new(payload)));

    /*
     * 归档之后顺手清一遍旧记录（2026-10-13「自动清理」那一刀）：开关开着才动，
     * **全程静默** —— 不进结论、不改退出码、失败只写日志（见 [`crate::retention`] 模块头）。
     *
     * 摆在**结论已经送出去之后**：界面先拿到结果，清理这几十毫秒不该让用户多等。
     * 也不指望界面进程来做这件事 —— 切片器拉起的这一趟**就是**"跑完了"那一刻，
     * 而界面可能开在别的页面、甚至根本没开。
     */
    crate::retention::prune_if_enabled_headless();

    /* stderr 那一行（切片器会把 stderr 给用户看）与退出码走同一条路 —— 两处口径不许各写一份。
    日志路径只在**真有那份日志**时给（装不上就别指一个不存在的地方） */
    ExitCode::from(report(done, log.as_deref()))
}

/// 没有通道的那条路（判据 / 极端情况）：跑一次，结论只写 stderr。
pub fn run_and_report(job: &HookJob) -> ExitCode {
    let cancel = CancelToken::new();
    let mut sink = NoProgress;
    /* 这条路同样单开一条日志流（判据走它，也能顺手验"日志装得上"） */
    let log = crate::fsx::paths::internal_root_headless()
        .and_then(|root| crate::obs::hook_log::init(&root.join("logs")));
    tracing::info!(
        input = %job.gcode.display(),
        preset = %job.toml.display(),
        "后处理开始（无界面那条路）"
    );
    // 没有界面 ⇒ 打印时间必须自己算完（`defer = false`），否则记录永远停在"正在估算"
    let done = run(
        job,
        &mut sink,
        &cancel,
        MismatchPolicy::Refuse,
        false,
        UiLine::Silent,
    );
    ExitCode::from(report(done, log.as_deref()))
}

fn file_name_of(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

/// 通道那一侧的进度出口：每条进度推给界面，同时给看门狗"报个平安"。
struct ChannelSink<'a> {
    client: &'a crate::hook_ipc::Client,
    watch: Arc<Watch>,
    last_step: Option<String>,
}

impl ChannelSink<'_> {
    fn last_step(&self) -> Option<String> {
        self.last_step.clone()
    }
}

impl ProgressSink for ChannelSink<'_> {
    fn emit(&mut self, event: postprocess::pipeline::ProgressEvent) {
        let payload = crate::hook_ipc::ProgressPayload {
            step: event.step.id().to_owned(),
            fraction_in_step: event.fraction_in_step,
            message: event.message,
        };
        self.last_step = Some(payload.step.clone());
        self.watch
            .note(payload.step.as_str(), payload.fraction_in_step);
        self.client
            .send(&crate::hook_ipc::FromHook::Progress(payload));
    }
}

/// **管线步骤记账**（2026-10-18）：包住真正的进度出口，每一步"开始了"就记一笔，
/// 下一步开始（或这一趟收场）时结算耗时 —— 于是**失败 / 取消的那一趟也有
/// 「管线计时」**：跑到哪一步、前面几步各花了多久（作者：「失败的管线也要写出来，
/// 第一步干嘛了，比如检测机型之类的」）。
///
/// 内核成功时自己带 `step_timings`（`ProcessResult`），记账只服务失败路径；
/// 成功路径的逐字账仍以内核那份为准（含 `detail` 多行事实），这里记的不用。
struct StepRecorder<'a> {
    inner: &'a mut dyn ProgressSink,
    /// 正在跑的那一步：步骤 / 入口那句话 / 开始时刻。`None` = 还没进任何步。
    current: Option<(postprocess::pipeline::Step, String, std::time::Instant)>,
    /// 已经跑完的步骤（按执行顺序）。
    done: Vec<PipelineStep>,
}

impl StepRecorder<'_> {
    fn settle(&mut self, status: PipelineStatus) {
        if let Some((step, message, started_at)) = self.current.take() {
            self.done.push(PipelineStep {
                id: step.id(),
                message,
                elapsed_ms: started_at.elapsed().as_millis() as u64,
                status,
                phases: Vec::new(),
                wait_ms: None,
                /* 失败路径没有 `DetailFacts`（那要等整链成功），小字整组不写
                —— 页面口径「没给就不摆」 */
                detail: None,
                detail_lines: None,
            });
        }
    }

    /// 收场：最后停在的那一步按 `status` 结算（前面的都是跑完的）。
    fn finish(mut self, last_status: PipelineStatus) -> Vec<PipelineStep> {
        self.settle(last_status);
        self.done
    }
}

impl ProgressSink for StepRecorder<'_> {
    fn emit(&mut self, event: ProgressEvent) {
        /* 新一步的入口事件 = `fraction_in_step: None`（步内进度是 `Some`，且步号不变）。
        内核的 `StepTimer` 就是这个语义，这里沿用同一份判据 —— 不认它就会把
        pass1 的 0% / 2% / … 进度帧错当成一步一个。 */
        if event.fraction_in_step.is_none()
            && self
                .current
                .as_ref()
                .map_or(true, |(step, _, _)| *step != event.step)
        {
            self.settle(PipelineStatus::Complete);
            self.current = Some((event.step, event.message.clone(), std::time::Instant::now()));
        }
        self.inner.emit(event);
    }
}

/// 进度事件间隔统计（内存态，归档时变成 `_meta.json` 的 `progressTiming`）。
struct ProgressTrace {
    state: Mutex<ProgressTraceState>,
}

#[derive(Default)]
struct ProgressTraceState {
    events: u64,
    last: Option<(Instant, String, Option<f32>)>,
    longest_gap_ms: u64,
    longest_gap_step: Option<String>,
    longest_gap_fraction: Option<f32>,
    stalls: Vec<crate::archive::ProgressStallFact>,
}

impl ProgressTrace {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(ProgressTraceState::default()),
        })
    }

    fn note(&self, step: &str, fraction: Option<f32>) {
        self.note_at(Instant::now(), step, fraction);
    }

    fn note_at(&self, now: Instant, step: &str, fraction: Option<f32>) {
        let mut s = self.state.lock().expect("锁没坏");
        if let Some((prev_at, prev_step, prev_fraction)) = s.last.clone() {
            let gap_ms = now.duration_since(prev_at).as_millis() as u64;
            if gap_ms > s.longest_gap_ms {
                s.longest_gap_ms = gap_ms;
                s.longest_gap_step = Some(prev_step.clone());
                s.longest_gap_fraction = prev_fraction;
            }
            if gap_ms >= WATCHDOG_WARN.as_millis() as u64 {
                s.stalls.push(crate::archive::ProgressStallFact {
                    step: prev_step,
                    waited_ms: gap_ms,
                    fraction: prev_fraction,
                });
            }
        }
        s.events += 1;
        s.last = Some((now, step.to_owned(), fraction));
    }

    fn summary(&self) -> crate::archive::ProgressTimingRecord {
        self.summary_at(Instant::now())
    }

    fn summary_at(&self, now: Instant) -> crate::archive::ProgressTimingRecord {
        let mut s = self.state.lock().expect("锁没坏");
        /* 收尾时把「最后一条事件之后一直没动」的尾巴也算进最长空窗（用户按停止/看门狗
        取消时就卡在这段空白里）。 */
        if let Some((prev_at, prev_step, prev_fraction)) = s.last.clone() {
            let gap_ms = now.duration_since(prev_at).as_millis() as u64;
            if gap_ms > s.longest_gap_ms {
                s.longest_gap_ms = gap_ms;
                s.longest_gap_step = Some(prev_step.clone());
                s.longest_gap_fraction = prev_fraction;
            }
            if gap_ms >= WATCHDOG_WARN.as_millis() as u64 {
                s.stalls.push(crate::archive::ProgressStallFact {
                    step: prev_step,
                    waited_ms: gap_ms,
                    fraction: prev_fraction,
                });
            }
        }
        crate::archive::ProgressTimingRecord {
            events: s.events,
            longest_gap_ms: s.longest_gap_ms,
            longest_gap_step: s.longest_gap_step.clone(),
            longest_gap_fraction: s.longest_gap_fraction,
            stalls: s.stalls.clone(),
        }
    }
}

/// 把内核进度出口包一层：先记时间戳/步骤/比例，再转发给原有 sink。
struct TrackingSink<'a> {
    inner: &'a mut dyn ProgressSink,
    trace: Arc<ProgressTrace>,
}

impl ProgressSink for TrackingSink<'_> {
    fn emit(&mut self, event: ProgressEvent) {
        self.trace.note(event.step.id(), event.fraction_in_step);
        self.inner.emit(event);
    }
}

/// 通道那一侧的问句：推给界面，等它答（见 [`crate::hook_ipc::Client::ask`]）。
struct ChannelAsker<'a> {
    client: &'a crate::hook_ipc::Client,
}
impl ChannelAsker<'_> {
    /// 校准 3MF 里这一盘不是校准模型那一问：停下 / 按普通模型继续。
    fn ask_calibration_not_a_model(&mut self, question: &str) -> Option<String> {
        use crate::hook_ipc::{
            QuestionChoice, CHOICE_FORCE_PRINT, CHOICE_STOP, QKIND_CALIBRATION_NOT_A_MODEL,
        };
        let choices = vec![
            QuestionChoice {
                id: CHOICE_STOP.to_owned(),
                label: Reason::new(keys::CHOICE_CALIB_NOT_MODEL_STOP).text(),
                hint: None,
                accent: false,
            },
            QuestionChoice {
                id: CHOICE_FORCE_PRINT.to_owned(),
                label: Reason::new(keys::CHOICE_CALIB_FORCE_PRINT).text(),
                hint: Some(Reason::new(keys::CHOICE_CALIB_FORCE_PRINT_HINT).text()),
                accent: true,
            },
        ];
        let answer = self.client.ask(
            QKIND_CALIBRATION_NOT_A_MODEL,
            question,
            choices,
            CHOICE_STOP,
        )?;
        /* 超时 / 停下 ⇒ 当成"没答"，由调用方走停下那一路 */
        (answer != CHOICE_STOP).then_some(answer)
    }

    /// V6 粗略校准板二选一问句：是否顺便测 Z 偏移，默认「仅粗略 XY 校准」。超时/停止当没答。
    fn ask_v6_z_calibration(&mut self, question: &str) -> Option<String> {
        use crate::hook_ipc::{
            QuestionChoice, CHOICE_STOP, CHOICE_V6_Z_WITH, CHOICE_V6_Z_XY_ONLY,
            QKIND_V6_Z_CALIBRATION,
        };
        let choices = vec![
            QuestionChoice {
                id: CHOICE_V6_Z_XY_ONLY.to_owned(),
                label: Reason::new(keys::CHOICE_V6_Z_XY_ONLY).text(),
                hint: Some(Reason::new(keys::CHOICE_V6_Z_XY_ONLY_HINT).text()),
                accent: true,
            },
            QuestionChoice {
                id: CHOICE_V6_Z_WITH.to_owned(),
                label: Reason::new(keys::CHOICE_V6_Z_WITH).text(),
                hint: Some(Reason::new(keys::CHOICE_V6_Z_WITH_HINT).text()),
                accent: false,
            },
        ];
        let answer = self.client.ask(
            QKIND_V6_Z_CALIBRATION,
            question,
            choices,
            CHOICE_V6_Z_XY_ONLY,
        )?;
        (answer != CHOICE_STOP).then_some(answer)
    }
}
/// 「停止处理 / 强制继续」两颗按钮（耗材提醒与支撑设置预检共用同一组 id 和文案）。
fn stop_or_force_choices() -> Vec<crate::hook_ipc::QuestionChoice> {
    use crate::hook_ipc::{QuestionChoice, CHOICE_FORCE_PRINT, CHOICE_STOP};
    vec![
        QuestionChoice {
            id: CHOICE_STOP.to_owned(),
            label: Reason::new(keys::CHOICE_MATERIAL_STOP).text(),
            hint: None,
            accent: false,
        },
        QuestionChoice {
            id: CHOICE_FORCE_PRINT.to_owned(),
            label: Reason::new(keys::CHOICE_MATERIAL_FORCE).text(),
            hint: None,
            accent: true,
        },
    ]
}

impl Asker for ChannelAsker<'_> {
    fn confirm(&mut self, question: &str) -> bool {
        /* 机型那一问：不摆选项表（界面用默认那两颗），超时 = 停下（`stop`） */
        matches!(
            self.client.ask(
                crate::hook_ipc::QKIND_MACHINE_MISMATCH,
                question,
                Vec::new(),
                crate::hook_ipc::CHOICE_STOP
            ),
            Some(id) if id == crate::hook_ipc::CHOICE_KEEP
        )
    }

    fn ask_material(&mut self, question: &str, _danger: bool) -> bool {
        use crate::hook_ipc::{CHOICE_FORCE_PRINT, CHOICE_STOP, QKIND_MATERIAL_NOTICE};
        matches!(
            self.client.ask(
                QKIND_MATERIAL_NOTICE,
                question,
                stop_or_force_choices(),
                CHOICE_STOP
            ),
            Some(id) if id == CHOICE_FORCE_PRINT
        )
    }

    fn ask_tower_style(&mut self, question: &str) -> bool {
        use crate::hook_ipc::{CHOICE_FORCE_PRINT, CHOICE_STOP, QKIND_TOWER_STYLE_NOTICE};
        matches!(
            self.client.ask(
                QKIND_TOWER_STYLE_NOTICE,
                question,
                stop_or_force_choices(),
                CHOICE_STOP
            ),
            Some(id) if id == CHOICE_FORCE_PRINT
        )
    }

    fn ask_support(&mut self, question: &str, _danger: bool) -> bool {
        use crate::hook_ipc::{CHOICE_FORCE_PRINT, CHOICE_STOP, QKIND_SUPPORT_NOTICE};
        matches!(
            self.client.ask(
                QKIND_SUPPORT_NOTICE,
                question,
                stop_or_force_choices(),
                CHOICE_STOP
            ),
            Some(id) if id == CHOICE_FORCE_PRINT
        )
    }

    /// 调试那一问：**只展示、不选择**（2026-11-11 作者第二版）。
    ///
    /// 作者：「不需要这 3 个按钮了，它就是按照我输入的代码去测试的，没必要，
    /// 但还是要弹出这个窗口让用户看一下」—— 于是问题正文里带上这一趟要跑的
    /// 坐标 / 动作概要，按钮回到默认那两颗（继续 / 停下）。
    fn ask_debug_plan(&mut self, question: &str) -> Option<String> {
        self.client.ask(
            crate::hook_ipc::QKIND_DEBUG_PLAN,
            question,
            Vec::new(),
            crate::hook_ipc::CHOICE_STOP,
        )
    }

    /// 校准件那一问：两个选项摆给界面（`print` 主、`direct` 次），超时 = `stop`。
    fn ask_calibration(&mut self, question: &str) -> Option<String> {
        use crate::hook_ipc::{
            QuestionChoice, CHOICE_CALIB_DIRECT, CHOICE_CALIB_PRINT, CHOICE_STOP,
        };
        let choices = vec![
            QuestionChoice {
                id: CHOICE_CALIB_PRINT.to_owned(),
                label: Reason::new(keys::CHOICE_CALIB_PRINT).text(),
                hint: Some(Reason::new(keys::CHOICE_CALIB_PRINT_HINT).text()),
                accent: true,
            },
            QuestionChoice {
                id: CHOICE_CALIB_DIRECT.to_owned(),
                label: Reason::new(keys::CHOICE_CALIB_DIRECT).text(),
                hint: Some(Reason::new(keys::CHOICE_CALIB_DIRECT_HINT).text()),
                accent: false,
            },
        ];
        let answer = self.client.ask(
            crate::hook_ipc::QKIND_CALIBRATION_MODE,
            question,
            choices,
            CHOICE_STOP,
        )?;
        /* 超时回的是 `stop`（不是选项之一）⇒ 当成"没答" */
        (answer != CHOICE_STOP).then_some(answer)
    }
}

/// 按碰撞事实挑问句文案键：`facts.kind` 是内核事实，不是文案。
fn tower_relocation_question_key(facts: &CollisionFacts) -> &'static str {
    match facts.kind.as_str() {
        "forbidden" => keys::TOWER_RELOCATION_QUESTION_FORBIDDEN,
        "prime-tower" => keys::TOWER_RELOCATION_QUESTION_PRIME,
        "both" => keys::TOWER_RELOCATION_QUESTION_BOTH,
        "wipe-tower-needed" => keys::TOWER_RELOCATION_QUESTION_NEEDED,
        _ => keys::TOWER_RELOCATION_QUESTION,
    }
}

/// **第 6 步那一问的钩子侧实现**（2026-10-18 方案 B）。
///
/// 内核在 `Step::Collision` 撞了会调 [`TowerAsk::ask`]；这一份负责把问句推给界面、
/// 等答复、并把**这一趟的选择记成 `RelocationRecord`**（内核不认识归档类型）。
///
/// 为什么记账在这边而不是内核：`relocation.before` 是"调整前的位置与事实"，
/// 它属于"用户做了什么选择"这件事 —— 那是交互侧的知识，内核手上只有几何。
struct ChannelTowerAsk<'a> {
    client: &'a crate::hook_ipc::Client,
    /// 取消线：按了停止就别再把问句推上去；等待期间它是唯一的打断手段。
    cancel: &'a CancelToken,
    /// 这一趟的选择与几何 —— `run` 在管线返回后 `take_record()` 走归档。
    record: Option<crate::archive::RelocationRecord>,
    /// 这一趟的档（2026-11-04）：`auto` 时不问话，**直接**把候选位置当成答复。
    mode: TowerRelocateMode,
}

impl ChannelTowerAsk<'_> {
    /// 把这一趟的记录取走（归档只认一份）
    fn take_record(&mut self) -> Option<crate::archive::RelocationRecord> {
        self.record.take()
    }
}

impl TowerTxnAsk for ChannelTowerAsk<'_> {
    fn ask(
        &mut self,
        record: &TowerTxnRecord,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
        tower_height_mm: f64,
    ) -> TowerTxnAskOutcome {
        use crate::hook_ipc::{
            QuestionChoice, CHOICE_MODEL, CHOICE_RELOCATE, CHOICE_STOP, QKIND_TOWER_RELOCATION,
        };
        use TowerTxnAskOutcome as Out;
        let legacy_facts = record.collision.as_ref().and_then(|c| c.legacy.clone());
        let conflict_count = legacy_facts
            .as_ref()
            .map(|f| f.conflict_count)
            .unwrap_or(record.collision.as_ref().map_or(0, |c| c.conflict_count));
        if self.mode == TowerRelocateMode::Auto {
            let relocated = candidate;
            self.record = Some(crate::archive::RelocationRecord {
                choice: if relocated.is_some() {
                    "relocate"
                } else {
                    "unavailable"
                }
                .to_owned(),
                from: current,
                to: relocated,
                moved_mm: relocated
                    .map(|p| ((p[0] - current[0]).powi(2) + (p[1] - current[1]).powi(2)).sqrt()),
                before_conflict_count: conflict_count,
                after_conflict_count: None,
                verified: None,
                tower_height_mm,
                before: legacy_facts.clone(),
            });
            return match relocated {
                Some(pos) => Out::Moved(pos),
                None => Out::Declined,
            };
        }
        let compression = record.compression
            || record
                .collision
                .as_ref()
                .is_some_and(|c| c.mode == "compact");
        let mut choices = Vec::new();
        if candidate.is_some() {
            choices.push(QuestionChoice {
                id: CHOICE_RELOCATE.to_owned(),
                label: Reason::new(keys::CHOICE_TOWER_RELOCATE).text(),
                hint: Some(Reason::new(keys::CHOICE_TOWER_RELOCATE_HINT).text()),
                accent: true,
            });
        }
        choices.push(QuestionChoice {
            id: CHOICE_MODEL.to_owned(),
            label: Reason::new(keys::CHOICE_TOWER_MODEL).text(),
            hint: Some(Reason::new(keys::CHOICE_TOWER_MODEL_HINT).text()),
            accent: false,
        });
        let question = if compression {
            Reason::new(keys::NO_SPARSE_QUESTION).text()
        } else {
            Reason::new(
                legacy_facts
                    .as_ref()
                    .map(tower_relocation_question_key)
                    .unwrap_or(keys::TOWER_RELOCATION_QUESTION),
            )
            .text()
        };
        let geo = crate::hook_ipc::RelocateGeoPayload {
            collision: legacy_facts.clone(),
            candidate,
            current,
            txn: Some(record.clone()),
        };
        let answer = self.client.ask_with_geo(
            QKIND_TOWER_RELOCATION,
            &question,
            choices,
            CHOICE_STOP,
            Some(geo),
        );
        if self.cancel.is_cancelled() {
            return Out::Cancelled;
        }
        let unavailable = candidate.is_none();
        let relocated = answer.as_deref() == Some(CHOICE_RELOCATE) && candidate.is_some();
        let choice = if unavailable {
            "unavailable"
        } else if relocated {
            "relocate"
        } else if answer.is_some() {
            "model"
        } else {
            "timeout"
        };
        let to = if relocated { candidate } else { None };
        self.record = Some(crate::archive::RelocationRecord {
            choice: choice.to_owned(),
            from: current,
            to,
            moved_mm: to
                .map(|p| ((p[0] - current[0]).powi(2) + (p[1] - current[1]).powi(2)).sqrt()),
            before_conflict_count: conflict_count,
            after_conflict_count: None,
            verified: None,
            tower_height_mm,
            before: legacy_facts,
        });
        match (answer, to) {
            (None, _) => Out::TimedOut,
            (Some(_), Some(pos)) => Out::Moved(pos),
            (Some(_), None) => Out::Declined,
        }
    }

    fn verified(&mut self, after: Option<&TowerTxnRecord>) {
        if let Some(record) = self.record.as_mut() {
            record.verified = Some(after.is_none());
            record.after_conflict_count = Some(
                after
                    .and_then(|r| r.collision.as_ref())
                    .map_or(0, |c| c.conflict_count),
            );
        }
    }
}

/// 看门狗：整趟最多跑多久；多久没有任何进展就当卡住（照成熟版：30 分钟 / 10 分钟）。
const WATCHDOG_TOTAL: Duration = Duration::from_secs(30 * 60);
const WATCHDOG_IDLE: Duration = Duration::from_secs(10 * 60);
/// 连续多久没有任何新进度就先**提醒/记录**（不取消；2 分钟；用户确认口径）。
const WATCHDOG_WARN: Duration = Duration::from_secs(2 * 60);
/// 看门狗多久看一次（它只是"偶尔抬头看一眼" —— 真正的取消仍走内核那条协作线）。
const WATCHDOG_TICK: Duration = Duration::from_secs(5);

/// 看门狗的判据。**纯函数**：真跑一次 30 分钟才能验的东西不算判据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogVerdict {
    /// 正常（还在动，也没超时）
    Fine,
    /// 太久没有任何进展
    Idle,
    /// 整趟超时
    Overrun,
}

/// 现在该不该收手。先判**整趟超时**：走完 30 分钟这件事比"最后 10 分钟没动"更硬。
pub fn watchdog_verdict(
    now: Instant,
    started: Instant,
    last_progress: Instant,
    idle_limit: Duration,
    total_limit: Duration,
) -> WatchdogVerdict {
    if now.duration_since(started) >= total_limit {
        return WatchdogVerdict::Overrun;
    }
    if now.duration_since(last_progress) >= idle_limit {
        return WatchdogVerdict::Idle;
    }
    WatchdogVerdict::Fine
}

/// 这一趟"还在动吗"的那点状态（进度出口报平安，看门狗读它）。
pub struct Watch {
    last: Mutex<Instant>,
    /// 最后一条进度的步骤 / 步内比例（早警日志要说明停在哪一步）。
    current: Mutex<Option<(String, Option<f32>)>>,
    /// 看门狗叫停的理由（**键 + 参数**，与作业失败共用那张表）。
    reason: Mutex<Option<Reason>>,
}

impl Watch {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            last: Mutex::new(Instant::now()),
            current: Mutex::new(None),
            reason: Mutex::new(None),
        })
    }

    fn note(&self, step: &str, fraction: Option<f32>) {
        *self.last.lock().expect("锁没坏") = Instant::now();
        *self.current.lock().expect("锁没坏") = Some((step.to_owned(), fraction));
    }

    fn current(&self) -> Option<(String, Option<f32>)> {
        self.current.lock().expect("锁没坏").clone()
    }

    fn last(&self) -> Instant {
        *self.last.lock().expect("锁没坏")
    }

    fn reason(&self) -> Option<Reason> {
        self.reason.lock().expect("锁没坏").clone()
    }

    fn stop_with(&self, why: Reason) {
        let mut g = self.reason.lock().expect("锁没坏");
        if g.is_none() {
            *g = Some(why);
        }
    }
}

/// 看门狗是否需要为此轮「无进度」记录早警日志（同一段无进度只提醒一次）。
fn should_warn_stall(
    idle: Duration,
    last_progress: Instant,
    warned_for_last: Option<Instant>,
) -> bool {
    idle >= WATCHDOG_WARN && warned_for_last != Some(last_progress)
}

/// 看门狗那一圈：到点就**请求取消**并留下理由（界面据此说清是哪一种停）。
///
/// 两种叫停各自**有自己的码**（`E_SYS_STALLED_001` / `E_SYS_TIMEOUT_001`）：
/// 与用户自己按的停止分开 —— 那一种没码（用户的选择不用报错码），
/// 这一种是**系统替用户停的**，日志与报告里要能搜到（作者 2026-10-11 点名要的
/// "处理过程中的中断"）。
fn spawn_watchdog(watch: Arc<Watch>, cancel: CancelToken) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut warned_for_last: Option<Instant> = None;
        loop {
            std::thread::sleep(WATCHDOG_TICK);
            if cancel.is_cancelled() {
                return; // 已经有人叫停了（用户按的 / Ctrl-C），不用再看
            }
            let last = watch.last();
            let idle = Instant::now().duration_since(last);
            /* 早警：连续 2 分钟无新进度只记日志，不取消（用户 2026-12-20 确认口径）。 */
            if should_warn_stall(idle, last, warned_for_last) {
                let (step, fraction) = match watch.current() {
                    Some((step, fraction)) => (step, fraction),
                    None => ("unknown".to_owned(), None),
                };
                tracing::warn!(
                    step = %step,
                    fraction = ?fraction,
                    idle_secs = idle.as_secs(),
                    "后处理已连续 {} 秒没有新进度，仍在继续运行",
                    idle.as_secs()
                );
                warned_for_last = Some(last);
            }
            let verdict =
                watchdog_verdict(Instant::now(), started, last, WATCHDOG_IDLE, WATCHDOG_TOTAL);
            let reason = match verdict {
                WatchdogVerdict::Fine => continue,
                WatchdogVerdict::Idle => Reason::new(keys::STALLED)
                    .with("minutes", (WATCHDOG_IDLE.as_secs() / 60).to_string()),
                WatchdogVerdict::Overrun => Reason::new(keys::OVERRUN)
                    .with("minutes", (WATCHDOG_TOTAL.as_secs() / 60).to_string()),
            };
            /* 日志那一面：叫停这件事**当场**记下来（结论行要等管线收手才出来，
            中间隔着内核的检查间隔；卡死那一档尤其要看得出"是看门狗先动的"） */
            tracing::warn!(
                /* 兜底不给空串：见 `failure_lines` 那一段的同一条理由 ——
                日志里 `code=""` 等于这一行查不到 */
                code = reason
                    .code()
                    .unwrap_or_else(|| "W_UNCLASSIFIED_001".to_owned()),
                "{}",
                reason.text()
            );
            watch.stop_with(reason);
            cancel.cancel();
            return;
        }
    });
}

/// 结论 → 通道里那条 [`crate::hook_ipc::FinishedPayload`]。
fn finished_payload(
    done: &Result<Outcome, HookError>,
    elapsed_ms: u128,
    stage: Option<String>,
    stop_reason: Option<Reason>,
    /* 撞塔那一趟落下的记录 —— 上面两个出口一个读 `Outcome.relocation`（成功），
    一个用这份（失败 / 取消）。两条路都**只写这一处**，不许各拼一遍 */
    stop_relocation: Option<&crate::archive::RelocationRecord>,
) -> crate::hook_ipc::FinishedPayload {
    match done {
        Ok(out) => crate::hook_ipc::FinishedPayload {
            ok: true,
            cancelled: false,
            /*
             * 成功那一句：**挪过塔就说挪塔**（2026-10-18 作者：「怎么移动，多少距离」）——
             * 用户读到的结论必须提到"塔被挪了"，否则他只会记得自己点过一颗按钮。
             * 挪完仍撞那一趟走的是错误出口（另一个码），到不了这里。
             */
            message: match out.no_sparse_tower.as_ref() {
                Some(rec) if rec.applied => {
                    match rec.relocation.as_ref().filter(|r| r.verified == Some(true)) {
                        Some(r) => messages::text(
                            keys::NO_SPARSE_RELOCATED_OK,
                            &[
                                ("fromX", &format!("{:.1}", r.from[0])),
                                ("fromY", &format!("{:.1}", r.from[1])),
                                (
                                    "toX",
                                    &format!("{:.1}", r.to.map(|t| t[0]).unwrap_or(r.from[0])),
                                ),
                                (
                                    "toY",
                                    &format!("{:.1}", r.to.map(|t| t[1]).unwrap_or(r.from[1])),
                                ),
                                ("moved", &format!("{:.1}", r.moved_mm)),
                            ],
                        ),
                        None => messages::text(
                            keys::NO_SPARSE_DONE,
                            &[
                                ("retained", &rec.layers_retained.to_string()),
                                ("skipped", &rec.layers_skipped.to_string()),
                                ("top", &format!("{:.2}", rec.compacted_top_z)),
                            ],
                        ),
                    }
                }
                _ => match out.relocation.as_ref().filter(|r| r.verified == Some(true)) {
                    Some(r) => messages::text(
                        keys::TOWER_RELOCATED_OK,
                        &[
                            ("fromX", &format!("{:.1}", r.from[0])),
                            ("fromY", &format!("{:.1}", r.from[1])),
                            (
                                "toX",
                                &format!("{:.1}", r.to.map(|t| t[0]).unwrap_or(r.from[0])),
                            ),
                            (
                                "toY",
                                &format!("{:.1}", r.to.map(|t| t[1]).unwrap_or(r.from[1])),
                            ),
                            ("moved", &format!("{:.1}", r.moved_mm.unwrap_or(0.0))),
                        ],
                    ),
                    None => success_line(&out.output, out.elapsed_ms),
                },
            },
            code: None,
            reason_key: None,
            reason_params: Vec::new(),
            stage,
            exit_code: EXIT_OK,
            elapsed_ms: out.elapsed_ms as u64,
            output: Some(out.output.display().to_string()),
            /* 界面那一面要**句子**（模态框当场就摆）；记录那一面存了指代，语言到打开时再定 */
            warnings: out.warnings.iter().map(|w| w.text()).collect(),
            /* 结果读数：成功才有（失败 / 取消时内核没把这几个数算出来 —— 空着） */
            result: Some(out.result.clone()),
            /* 校准件那一趟选了哪种跑法 —— 界面与报告据此分开说"两种成功" */
            calib_choice: out.calib_choice.clone(),
            /* **挪过塔就把记录带上**（2026-11-04）：Auto 档不弹问句，界面唯一的
            "塔从哪挪到哪"就在这一份里 —— 没有它，那两幅俯视图永远出不来 */
            relocation: out.relocation.clone(),
            /* 成功的趟一律不带画布几何（它走 `relocation` 那条路摆图） */
            geo: None,
            /* 越界几何只有失败那两条边界码才有 —— 这一格恒 `null` */
            boundary: None,
            no_sparse_tower: out.no_sparse_tower.clone(),
            tower_txn: out.tower_txn.clone(),
            calib_table_notice: crate::runtime::calib_table::matched().map(|m| {
                crate::hook_ipc::CalibTableNotice {
                    matched_date_label: m.date_label.clone(),
                    matched_sha256: m.sha256.clone(),
                    is_latest: m.is_latest,
                }
            }),
        },
        Err(err) => {
            /* 原因与码分家：界面把原因摆正中、码摆小字。
            取消那一档优先用**停止的理由**（用户按的？看门狗收的？）——
            只说"已停止"会把"为什么停"藏起来。
            ★ 码由表决定（看门狗那两条有码，用户自己按的没有），不是这里 if 出来的 */
            let reason = match (err.cancelled(), stop_reason) {
                (true, Some(stop)) => stop,
                _ => err.reason().clone(),
            };
            crate::hook_ipc::FinishedPayload {
                ok: false,
                cancelled: err.cancelled(),
                message: reason.text(),
                code: reason.code(),
                reason_key: Some(reason.key().to_owned()),
                reason_params: reason
                    .params()
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
                stage,
                exit_code: err.exit_code(),
                elapsed_ms: elapsed_ms as u64,
                output: None,
                warnings: Vec::new(),
                result: None,
                calib_choice: None,
                /*
                 * **失败也要带**（2026-11-04）：`Auto` 档在板上摆不下、或挪了复检仍撞，
                 * 界面要能说清"本来想挪到哪儿、为什么没成"—— 那份几何只有这里带着。
                 * 记录为空（没走到撞塔那一步）⇒ `null`，与从前一字不差。
                 */
                relocation: stop_relocation.cloned(),
                /*
                 * **撞塔那两幅俯视图要的几何**（2026-11-04）：失败那屏的「说明」页
                 * 把上面那张红卡换成"现在 / 挪后"—— 画它要塔框 / 模型框 / 可打印区，
                 * 与问句那张卡同一份结构。
                 *
                 * ★ `candidate` 取**当时算出来的那个**（`RelocationRecord.to`）：
                 *   撞停那趟"本该挪到哪"正是用户要看的；没有记录（比如板上摆不下、
                 *   或压根没走到撞塔）⇒ `None`，两幅图退化成"只有现在"。
                 */
                /* 越界那一趟：界面「说明」页那张图要的几何（挂在错误上，见 `HookError`） */
                boundary: err.boundary().cloned(),
                geo: err
                    .collision()
                    .map(|facts| crate::hook_ipc::RelocateGeoPayload {
                        collision: Some(facts.clone()),
                        candidate: stop_relocation.and_then(|r| r.to),
                        /* 「现在」= 记录里的起点；没有记录就退回塔框左下角（同一处定义） */
                        current: [
                            stop_relocation
                                .map(|r| r.from[0])
                                .unwrap_or(facts.tower_bbox.x_min),
                            stop_relocation
                                .map(|r| r.from[1])
                                .unwrap_or(facts.tower_bbox.y_min),
                        ],
                        txn: failure_tower_txn(err, err.collision(), stop_relocation),
                    }),
                no_sparse_tower: err.no_sparse().cloned(),
                tower_txn: failure_tower_txn(err, err.collision(), stop_relocation),
                calib_table_notice: None,
            }
        }
    }
}

/// 结论 → **stderr 那一行** + 退出码。**有界面与没界面两条路共用这一处**：
/// 两处各写一份的话，迟早有一处少一行（原口径就是这么丢过失败原因的）。
///
/// `log`：这一趟的后处理日志落点（装不上时是 `None`）。失败/取消时在结论后面补一行
/// 「完整日志：<路径>」—— 用户报问题时把那一段发给我们，比复述症状有用得多。
/// **成功不补**：那一行会挤掉产物路径，而成功时切片器根本不弹框。
pub fn report(done: Result<Outcome, HookError>, log: Option<&Path>) -> u8 {
    match done {
        Ok(out) => {
            let line = success_line(&out.output, out.elapsed_ms);
            tracing::info!(output = %out.output.display(), ms = out.elapsed_ms, "{line}");
            eprintln!("{line}");
            // 警告各占一行：那是**用户要看的东西**，不是日志
            for w in &out.warnings {
                let said = w.text();
                let line = messages::text(keys::WARNING, &[("text", &said)]);
                tracing::warn!("{line}");
                eprintln!("{line}");
            }
            EXIT_OK
        }
        Err(err) => {
            let lines = failure_lines(&err, log);
            /* 日志那一面：码单独成字段（能按码检索），停/失败用不同级别 ——
            "中断"与"失败"在翻日志时是第一眼要分开的 */
            /* ★ 码**不许是空串**（作者 2026-10-17：「就算信息不全，也能通过错误码找到
            对应的」）：日志里 `code=""` 等于这一行在码表里查不到。
            兜底顺序：这条 reason 自己的码 → 结论框子那个码（`hook.line.*` 各有一个）
            → 再不行才写 `W_UNCLASSIFIED_001`（判据 `every_hook_line_carries_a_code…`
            会先咬住"哪条 hook.* 没码"，所以这个兜底正常永远用不到）。 */
            let code = err
                .reason()
                .code()
                .or_else(|| {
                    let key = if err.cancelled() {
                        keys::LINE_CANCELLED
                    } else {
                        keys::LINE_FAILED
                    };
                    messages::code_of(key)
                })
                .unwrap_or_else(|| "W_UNCLASSIFIED_001".to_owned());
            if err.cancelled() {
                tracing::warn!(code, exit_code = err.exit_code(), "{}", lines[0]);
            } else {
                tracing::error!(code, exit_code = err.exit_code(), "{}", lines[0]);
            }
            // 失败原因**一定**要出去：切片器只会把 stderr 的文字给用户看
            for line in &lines {
                eprintln!("{line}");
            }
            err.exit_code()
        }
    }
}

#[cfg(test)]
mod tests {
    // 判据要造真实文件（预设、G-code、归档）—— 生产代码的写盘走 `fsx::atomic`。
    #![allow(clippy::disallowed_methods)]

    use super::*;
    use postprocess::pipeline::{ProgressEvent, Step};
    use postprocess::postproc::material_facts::MaterialNotice;
    use postprocess::postproc::support_facts::SupportSettingsNotice;

    /// 第 7 盘矩形涂胶的调整摘要（按参照 STL 四档统一 9 槽位）：
    /// 0.2 → 9 槽位全画、左右最外 ±0.8；1.0/2.0 → 最右 1 格预留（实际 8 格）。
    #[test]
    fn rect_glue_adjust_notice_reports_precision_and_layout() {
        let rg = postprocess::postproc::calib_models::RectGlue {
            rect_w: 10.679,
            rect_h: 21.674,
            count: 9,
            center_x: 71.75,
            center_y: 13.5306,
            pitch: 15.0,
            offset_step: 0.2,
            reserve_right: false,
            loop_inset: 0.457,
            fill_inset: 0.846,
            fill_step: 0.656,
        };
        let n = rect_glue_adjust_notice(&rg, None);
        assert_eq!(n.kind, "rectGlue");
        assert_eq!(n.precision, 0.2);
        assert_eq!(n.slots, 9);
        assert_eq!(n.active_count, 9);
        assert!(!n.reserved_right);
        assert!((n.spacing - 15.2).abs() < 1e-9);
        assert!((n.max_left_offset - 0.8).abs() < 1e-9);
        assert!((n.max_right_offset - 0.8).abs() < 1e-9);
        assert!(n.reserved_offset.is_none());
        assert_eq!(n.center_x, 71.75);
        assert_eq!(n.center_y, 13.5306);

        let n2 = rect_glue_adjust_notice(&rg, Some(2.0));
        assert_eq!(n2.precision, 2.0);
        assert_eq!(n2.slots, 9);
        assert_eq!(n2.active_count, 8);
        assert!(n2.reserved_right);
        assert!((n2.reserved_offset.unwrap_or(0.0) - 8.0).abs() < 1e-9);
        assert!((n2.spacing - 17.0).abs() < 1e-9);
        assert!((n2.max_left_offset - 8.0).abs() < 1e-9);
        assert!((n2.max_right_offset - 6.0).abs() < 1e-9);
    }

    /// **存档里那一格必须说真话**（2026-10-19）。
    ///
    /// `detail.calibration` 是用户唯一能查的凭据：`mode` 写的是"实际跑了什么"、
    /// `profileId` 写的是"用了哪一档"。这条咬住三件事：
    /// 1. 内核给了 `ZOffset` ⇒ 存档 `mode` 就是 `ZOffset`（不是 3MF 原值，也不是空）；
    /// 2. 回执里的档位 / 容差 / 实测尺寸原样带进存档；
    /// 3. 给了空串（普通模型那一趟）⇒ `mode` 是 `null`，不是 `""`。
    ///
    /// 第 3 条防的是"把空串当身份写进记录" —— 那是另一种假数据。
    #[test]
    fn the_archive_records_the_mode_that_actually_ran() {
        use postprocess::postproc::calibration::CalibrationReceipt;
        use postprocess::postproc::disk::BBox;

        let identity = postprocess::gcode::IdentityProbe {
            identity_3mf: Some("ZOffset".to_string()),
            verdict: postprocess::gcode::IdentityVerdict::From3mf,
            ..Default::default()
        };
        let receipt = CalibrationReceipt {
            measured: Some(BBox {
                x_min: 67.921,
                x_max: 187.4321,
                y_min: 121.408,
                y_max: 137.471,
            }),
            profile_id: Some("zoffset-ext".to_string()),
            tolerance: Some(0.5),
            footprint: Some((119.58, 16.063)),
        };

        let facts =
            build_calibration_facts(&identity, std::slice::from_ref(&receipt), Some("ZOffset"));
        assert_eq!(facts.mode.as_deref(), Some("ZOffset"), "实际跑的就是它");
        assert_eq!(facts.identity_3mf.as_deref(), Some("ZOffset"));
        assert_eq!(facts.profile_id.as_deref(), Some("zoffset-ext"));
        assert_eq!(facts.tolerance, Some(0.5));
        assert_eq!(facts.footprint, Some([119.58, 16.063]));
        assert_eq!(facts.measured, Some([67.921, 187.4321, 121.408, 137.471]));
        assert_eq!(facts.verdict, "from_3mf");

        /* 普通模型那一趟：内核给的是 `""` ⇒ 存档 `mode` 必须是 null，不能是空串 */
        let plain = build_calibration_facts(&identity, &[], Some(""));
        assert_eq!(plain.mode, None, "空串不是身份，别原样写进记录");
        assert!(plain.profile_id.is_none());
    }

    /// **身份只从 3MF 来**（2026-10-18 用户定的硬口径）：
    /// 3MF 有身份 ⇒ 就是那个身份；没有 ⇒ `Mode::None`，**正文里写什么都不算**。
    ///
    /// 这条同时钉住"钩子交给管线的身份"这个出口（`identity_probe.mode()`），
    /// 是 `IrProcessRequest::calibration` 的唯一来源。
    #[test]
    fn identity_comes_only_from_the_3mf() {
        let with = |m: Option<&str>| postprocess::gcode::IdentityProbe {
            identity_3mf: m.map(str::to_string),
            verdict: if m.is_some() {
                postprocess::gcode::IdentityVerdict::From3mf
            } else {
                postprocess::gcode::IdentityVerdict::Absent
            },
            ..Default::default()
        };

        /* 3MF 说 ZOffset ⇒ ZOffset */
        assert_eq!(
            calibration::mode_to_calibration_string(mode_of(&with(Some("ZOffset")))),
            "ZOffset"
        );
        /* 4 个身份都认 */
        for (raw, want) in [
            ("ZOffset", "ZOffset"),
            ("Precise", "Precise"),
            ("Rough", "Rough"),
            ("Repetition", "Repetition"),
        ] {
            assert_eq!(
                calibration::mode_to_calibration_string(mode_of(&with(Some(raw)))),
                want
            );
        }

        /* 没有身份 ⇒ `None`；值乱写也 ⇒ `None`（不猜、不按尺寸凑） */
        assert!(!calibration::is_any(mode_of(&with(None))));
        assert!(!calibration::is_any(mode_of(&with(Some("随便写的")))));
        /* 旧口径 `XY` 不认 —— 身份层面从来没有这个模式 */
        assert!(!calibration::is_any(mode_of(&with(Some("XY")))));
    }

    /// **失败也有管线账**（2026-10-18，作者：「失败的管线也要写出来，第一步干嘛了」）：
    /// 记账器把"进了哪些步、各花多久、停在哪一步"记全 —— 前面的步是跑完的，
    /// 最后停在的那一步带 `error` / `cancelled` 状态。
    #[test]
    fn the_step_recorder_setstles_started_steps_and_marks_the_last_one() {
        struct Sink;
        impl ProgressSink for Sink {
            fn emit(&mut self, _: ProgressEvent) {}
        }
        let mut inner = Sink;
        let mut rec = StepRecorder {
            inner: &mut inner,
            current: None,
            done: Vec::new(),
        };

        /* 三步：input（完成）→ machine-detect（完成）→ parse（在这步失败）。
        步内进度帧（fraction Some）不许被当成新一步 —— pass1 的 0%/2%/… 帧就长这样 */
        rec.emit(ProgressEvent {
            step: Step::Input,
            fraction_in_step: None,
            message: "正在读取文件...".into(),
        });
        rec.emit(ProgressEvent {
            step: Step::MachineDetect,
            fraction_in_step: None,
            message: "识别机型...".into(),
        });
        rec.emit(ProgressEvent {
            step: Step::Parse,
            fraction_in_step: None,
            message: "解析 G-code...".into(),
        });
        rec.emit(ProgressEvent {
            step: Step::Parse,
            fraction_in_step: Some(0.4),
            message: "解析 G-code... 40%".into(),
        });

        let steps = rec.finish(PipelineStatus::Error);
        assert_eq!(steps.len(), 3, "三步都该有账：{steps:?}");
        assert_eq!(steps[0].id, "input");
        assert_eq!(steps[0].status, PipelineStatus::Complete);
        assert_eq!(steps[1].id, "machine-detect");
        assert_eq!(steps[1].status, PipelineStatus::Complete);
        assert_eq!(steps[2].id, "parse");
        assert_eq!(
            steps[2].status,
            PipelineStatus::Error,
            "最后停在的那一步要标记"
        );
        for s in &steps {
            assert!(s.elapsed_ms < 5_000, "测试里不该跑出真耗时：{s:?}");
            assert_eq!(s.detail, None, "失败路径没有 DetailFacts，小字整组不写");
        }
        assert_eq!(steps[2].message, "解析 G-code...");
    }

    /// 取消那一条：最后一步的状态是 `cancelled`（作者口径：停下不是故障）。
    #[test]
    fn a_cancelled_run_marks_the_last_step_cancelled() {
        struct Sink;
        impl ProgressSink for Sink {
            fn emit(&mut self, _: ProgressEvent) {}
        }
        let mut inner = Sink;
        let mut rec = StepRecorder {
            inner: &mut inner,
            current: None,
            done: Vec::new(),
        };
        rec.emit(ProgressEvent {
            step: Step::Input,
            fraction_in_step: None,
            message: "正在读取文件...".into(),
        });
        let steps = rec.finish(PipelineStatus::Cancelled);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].status, PipelineStatus::Cancelled);
    }
    use crate::args::HookJob;

    /// ★★★ 校准那一问：**界面回的是选项 id**（`print` / `direct`），写进 IR 的却是管线常量
    /// （`print_then_calibrate` / `direct_calibrate`）—— 两套字不一样。
    ///
    /// 2026-10-17 真机的表现：选了「直接校准」，切出来还有打印件。原因就是把 `"direct"`
    /// 直接跟 `"direct_calibrate"` 比，两边永远不等 ⇒ 掉进兜底臂，按"先打印"跑了。
    /// 这条判据钉住**映射本身**（纯函数，不需要真跑一趟管线）。
    #[test]
    fn a_direct_choice_really_writes_direct_into_the_ir() {
        /* 界面回的那颗「直接校准」 */
        assert_eq!(
            calib_exec_mode_of(crate::hook_ipc::CHOICE_CALIB_DIRECT),
            postprocess::ir::CALIBRATION_EXEC_DIRECT_CALIBRATE,
            "选「直接校准」必须把 direct_calibrate 写进 IR —— 否则内核照旧保留打印件"
        );
        assert_eq!(
            calib_choice_of(crate::hook_ipc::CHOICE_CALIB_DIRECT),
            "direct"
        );

        /* 另一颗「先打印，再校准」 */
        assert_eq!(
            calib_exec_mode_of(crate::hook_ipc::CHOICE_CALIB_PRINT),
            postprocess::ir::CALIBRATION_EXEC_PRINT_THEN_CALIBRATE
        );
        assert_eq!(
            calib_choice_of(crate::hook_ipc::CHOICE_CALIB_PRINT),
            "print"
        );

        /* ★ 两种 id 的**字面量本来就不一样** —— 这条断言是把"为什么会有那个 bug"钉在代码里，
        谁要是哪天想拿 id 直接跟常量比，读到这里就停下了 */
        assert_ne!(
            crate::hook_ipc::CHOICE_CALIB_DIRECT,
            postprocess::ir::CALIBRATION_EXEC_DIRECT_CALIBRATE,
            "选项 id 与管线常量是两套字，不许直接相等比较"
        );

        /* 认不出的 id（老界面 / 手滑）按"什么都不改"那一支，绝不当成 direct */
        assert_eq!(
            calib_exec_mode_of("keep"),
            postprocess::ir::CALIBRATION_EXEC_PRINT_THEN_CALIBRATE
        );
        assert_eq!(calib_choice_of("keep"), "print");
    }

    /// 「强制打印」那一问的线格式：问句种类与答复 id 是前后端约定。
    #[test]
    fn force_print_question_wire_names_are_stable() {
        assert_eq!(
            crate::hook_ipc::QKIND_CALIBRATION_NOT_A_MODEL,
            "calibration-not-a-model"
        );
        assert_eq!(crate::hook_ipc::CHOICE_FORCE_PRINT, "force-print");
        assert_ne!(
            crate::hook_ipc::CHOICE_FORCE_PRINT,
            crate::hook_ipc::CHOICE_CALIB_PRINT
        );
        assert_ne!(
            crate::hook_ipc::CHOICE_FORCE_PRINT,
            crate::hook_ipc::CHOICE_CALIB_DIRECT
        );
    }

    /// 耗材情形那一问的种类与答复 id 是前后端约定，不许跟别的问句串台。
    #[test]
    fn material_notice_wire_names_are_stable() {
        assert_eq!(crate::hook_ipc::QKIND_MATERIAL_NOTICE, "material-notice");
        assert_eq!(crate::hook_ipc::CHOICE_STOP, "stop");
        assert_eq!(crate::hook_ipc::CHOICE_FORCE_PRINT, "force-print");
        assert_eq!(crate::hook_ipc::QKIND_SUPPORT_NOTICE, "support-notice");
    }

    /// 强制模式开启与校准 3MF 里的非校准模型各有自己的码，报告与探针据此分开数。
    #[test]
    fn not_a_model_and_force_mode_failures_carry_distinct_codes() {
        assert_eq!(
            messages::code_of(keys::CALIB_NOT_RECOGNIZED).as_deref(),
            Some("E_CALIB_UNRECOGNIZED_001")
        );
        assert_eq!(
            messages::code_of(keys::CALIB_NOT_MODEL).as_deref(),
            Some("E_CALIB_NOT_MODEL_001")
        );
    }

    fn job(toml: &std::path::Path, gcode: &std::path::Path) -> HookJob {
        crate::boot::install_machine_tables_for_tests();
        HookJob {
            toml: to_path_buf(toml),
            gcode: to_path_buf(gcode),
        }
    }

    fn to_path_buf(p: &std::path::Path) -> PathBuf {
        p.to_path_buf()
    }

    /// 开场那条事实：机型 / 耗材 / 大小取 IR，**「这份文件自报的」那几格优先于 IR**，
    /// 一格都不许错位（两个机型最容易反：`preset` 是维度与边界按它算的那一份，
    /// `gcode` 是切片器自报的）。
    #[test]
    fn the_opening_facts_prefer_this_file_over_the_ir() {
        let mut ir = postprocess::ir::Ir::default();
        ir.machine.machine_type = "A1_MINI".to_owned();
        ir.machine.gcode_machine_type = "A1".to_owned();
        ir.filament.filament_type = "PETG".to_owned();
        ir.machine.nozzle_diameter = 0.4;
        ir.machine.first_layer_height = 0.25;
        ir.machine.typical_layer_height = 0.2;
        ir.toolhead.max_speed = 4_200.0; // 70 mm/s × 60（内核这一格是 mm/min）
        ir.filament.slicer = "BambuStudio".to_owned();

        /* 输入头（真 G-code 的样子）：版本串 + 自报的预估总时长 + 喷嘴 / 层高 */
        let raw = "; BambuStudio 02.06.01.55\n\
                   ; model printing time: 3h 16m 52s; total estimated time: 3h 22m 55s\n\
                   ; nozzle_diameter = 0.6\n\
                   ; layer_height = 0.12\n\
                   G1 X1\n";
        let f = facts_from(&ir, raw, 3_355_443);
        assert_eq!(f.preset_machine, "A1_MINI");
        assert_eq!(f.gcode_machine, "A1");
        assert_eq!(f.filament_type, "PETG");
        assert_eq!(f.file_size_bytes, 3_355_443);
        /* ★ 喷嘴 / 层高 / 切片软件：**这份文件自报的优先**（2026-10-14）——
        头里的 0.6 / 0.12 / 完整版本串盖过 IR 里的 0.4 / 0.2 / 名字。
        那张表**开场就要摆**（等 pass1 来不及：真机上一直是 `—`）。
        层高认的是**常规**那一档（`; layer_height`），不是首层那条 */
        assert_eq!(f.nozzle_diameter, 0.6, "头行自报的喷嘴优先于 IR");
        assert_eq!(f.layer_height, 0.12, "头行自报的层高优先于 IR");
        /* 「切片与预估」那一栏的三格（跑着的时候就摆）：
        涂胶速度 = mm/min ÷ 60（与归档 `glueSpeed` 同一处换算）；
        切片软件 = 头里的完整串；预估打印时间 = **切片器自报的**那一行 */
        assert_eq!(
            f.glue_speed,
            Some(70.0),
            "换算必须与归档同一处：{:?}",
            f.glue_speed
        );
        assert_eq!(f.slicer.as_deref(), Some("BambuStudio 02.06.01.55"));
        assert_eq!(
            f.slicer_print_time_seconds,
            Some(12_175.0),
            "3h 22m 55s 该被读成 12175 秒"
        );
        /* 头里那几行缺席（别的切片器 / 被裁过）⇒ 退回 IR；预估时长那格不摆（`None`，不是 0） */
        let bare = facts_from(&ir, "G1 X1\n", 1);
        assert_eq!(bare.nozzle_diameter, 0.4, "头行缺席 ⇒ 退回 IR");
        assert_eq!(bare.layer_height, 0.2);
        assert_eq!(bare.slicer.as_deref(), Some("BambuStudio"));
        assert_eq!(bare.slicer_print_time_seconds, None);

        /* Orca 头写成 `; generated by OrcaSlicer <ver> on …` ⇒ 取名字 + 版本，不带日期 */
        let orca = facts_from(
            &ir,
            "; generated by OrcaSlicer 2.6.0-dev on 2026-12-09 at 01:31:04\nG1 X1\n",
            1,
        );
        assert_eq!(orca.slicer.as_deref(), Some("OrcaSlicer 2.6.0-dev"));
    }

    const MIXED_MATERIAL_HEAD: &str = "\
; filament: 1,2
; filament_type = PETG;PETG
; filament_settings_id = \"Bambu PETG Basic @BBL A1M 0.4 nozzle\";\"Bambu PETG Basic @BBL A1M 0.4 nozzle\"
; support_interface_filament = 0
; config_block_end
";

    /// 开启「仅涂模型接触区域」⇒ 开场事实里的耗材提醒清零，槽位事实原样保留。
    #[test]
    fn contact_region_only_clears_material_notice_in_opening_facts() {
        let mut ir = postprocess::ir::Ir::default();
        ir.glue.contact_region_only = false;
        let off = facts_from(&ir, MIXED_MATERIAL_HEAD, 1);
        assert_eq!(off.material_facts.notice, MaterialNotice::Mixed);
        assert_eq!(off.material_facts.slots.len(), 2);

        ir.glue.contact_region_only = true;
        let on = facts_from(&ir, MIXED_MATERIAL_HEAD, 1);
        assert_eq!(on.material_facts.notice, MaterialNotice::None);
        assert_eq!(on.material_facts.slots.len(), 2);
        assert_eq!(on.material_facts.effective_material, "PETG");
    }

    /// 支撑设置预检：开关开着时顶部接触面层数 ≤1 是红档（0 层也算），2 是黄档；Z 距离 / 线距非 0 与开关无关。
    #[test]
    fn support_settings_facts_are_computed_at_opening() {
        let mut ir = postprocess::ir::Ir::default();
        ir.glue.contact_region_only = true;
        for layers in [0, 1] {
            let one = facts_from(
                &ir,
                &format!(
                    "; enable_support = 1\n; support_interface_top_layers = {layers}\n; support_top_z_distance = 0\n; support_interface_spacing = 0\n"
                ),
                1,
            );
            assert_eq!(one.support_settings.notice, SupportSettingsNotice::Danger);
            assert_eq!(one.support_settings.interface_top_layers, Some(layers));
            assert!(one.support_settings.contact_region_only);
        }

        let two = facts_from(
            &ir,
            "; enable_support = 1\n; support_interface_top_layers = 2\n",
            1,
        );
        assert_eq!(two.support_settings.notice, SupportSettingsNotice::Warn);

        let spacing = facts_from(
            &ir,
            "; enable_support = 1\n; support_interface_top_layers = 4\n; support_top_z_distance = 0.2\n",
            1,
        );
        assert_eq!(spacing.support_settings.notice, SupportSettingsNotice::Warn);

        let clean = facts_from(
            &ir,
            "; enable_support = 1\n; support_interface_top_layers = 4\n; support_top_z_distance = 0\n; support_interface_spacing = 0\n",
            1,
        );
        assert_eq!(clean.support_settings.notice, SupportSettingsNotice::None);

        ir.glue.contact_region_only = false;
        let off = facts_from(
            &ir,
            "; enable_support = 1\n; support_interface_top_layers = 1\n",
            1,
        );
        assert_eq!(off.support_settings.notice, SupportSettingsNotice::None);
    }

    /// 支撑设置预检命中时走 ask_support：问句只说要调整（细节在说明页）、危险标记随档位；答停下就停在这一步。
    #[test]
    fn support_precheck_asks_a_short_question_and_honours_stop() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("A1-fast.toml");
        fixture_preset(&toml);
        let text = std::fs::read_to_string(&toml).expect("读夹具预设");
        std::fs::write(
            &toml,
            text.replace("[wiping]\n", "[wiping]\nglue_contact_region_only = true\n"),
        )
        .expect("写开关后的预设");
        let gcode = d.path().join("support.gcode");
        std::fs::write(
            &gcode,
            "; printer_model = Bambu Lab A1\n\
             ; enable_support = 1\n\
             ; support_interface_top_layers = 1\n\
             ; support_top_z_distance = 0.2\n\
             ; support_interface_spacing = 0\n\
             ; config_block_end\n\
             G28\n",
        )
        .expect("写输入");

        struct Refuser {
            asked: Vec<(String, bool)>,
        }
        impl Asker for Refuser {
            fn confirm(&mut self, _q: &str) -> bool {
                panic!("不该走到机型那一问");
            }
            fn ask_support(&mut self, question: &str, danger: bool) -> bool {
                self.asked.push((question.to_owned(), danger));
                false
            }
        }
        isolate_data_root();
        let mut asker = Refuser { asked: Vec::new() };
        let mut sink = NoProgress;
        let err = run(
            &job(&toml, &gcode),
            &mut sink,
            &CancelToken::new(),
            MismatchPolicy::Ask(&mut asker),
            false,
            UiLine::Silent,
        )
        .expect_err("答了停下就该停");
        assert_eq!(asker.asked.len(), 1);
        let (question, danger) = &asker.asked[0];
        assert!(danger, "顶部接触面层数 1 层是红档");
        assert_eq!(
            question,
            &Reason::new(keys::SUPPORT_QUESTION).text(),
            "卡上只摆那一句，细节在说明页"
        );
        assert!(!question.contains('\n'));
        let (_, code) = err.describe();
        assert_eq!(code.as_deref(), Some("W_SUPPORT_STOPPED_001"));
    }

    /// 开着「仅涂模型接触区域」时，多槽 / 界面槽不同的耗材提醒不再发问。
    #[test]
    fn contact_region_only_on_never_asks_the_material_question() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("A1-fast.toml");
        fixture_preset(&toml);
        let text = std::fs::read_to_string(&toml).expect("读夹具预设");
        std::fs::write(
            &toml,
            text.replace("[wiping]\n", "[wiping]\nglue_contact_region_only = true\n"),
        )
        .expect("写开关后的预设");
        let gcode = d.path().join("mixed.gcode");
        std::fs::write(
            &gcode,
            format!(
                "; printer_model = Bambu Lab A1\n{MIXED_MATERIAL_HEAD}; enable_support = 0\nG28\n"
            ),
        )
        .expect("写输入");

        struct Watcher {
            material_asked: bool,
        }
        impl Asker for Watcher {
            fn confirm(&mut self, _q: &str) -> bool {
                true
            }
            fn ask_material(&mut self, _q: &str, _danger: bool) -> bool {
                self.material_asked = true;
                true
            }
        }
        isolate_data_root();
        let mut asker = Watcher {
            material_asked: false,
        };
        let mut sink = NoProgress;
        let _ = run(
            &job(&toml, &gcode),
            &mut sink,
            &CancelToken::new(),
            MismatchPolicy::Ask(&mut asker),
            false,
            UiLine::Silent,
        );
        assert!(!asker.material_asked, "开关开着不该再问耗材");
    }

    /// 仓库里那份**冻结的夹具预设**（与内置产物同构）—— 机型 A1 / 变体 fast。
    ///
    /// 2026-11-12：从 `fixtures/ir/presets/` 取，不再从 `crates/preset/assets/presets/`
    /// 取。后者是随包产物，会随版本 id 改名而增删；夹具是判据资产，不该被生成动作搬走。
    fn fixture_preset(dest: &std::path::Path) {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/postprocess/tests/fixtures/ir/presets/A1-fast.toml");
        std::fs::copy(&src, dest).expect("拷一份夹具预设");
    }

    /// **测试不许往真数据根写执行记录**（2026-10-18：报告页冒出 tmp 路径的假"失败"记录，
    /// `调用` 那格是测试二进制 —— 就是这批测试写的）。
    ///
    /// 这一层进程内的 `run` 会归档（失败 / 取消**也留记录**，不许瞒 —— 见 `archive`
    /// 模块头），归档根 = `internal_root_headless()`。于是每个要跑管线的测试先过这里，
    /// 把数据根整个盖到本进程私有的临时目录（`MKP_SUPPORT_EASE_DATA`，探针同一把钥匙）。
    /// 进程级只设一次（测试多线程，`Once` 保不竞态）；临时目录故意 `forget` ——
    /// drop 会在别的测试还在用时删根，进程退出时由 OS 收拾。
    fn isolate_data_root() {
        /*
         * 每次调用都把它**按回去**，不只第一次。
         *
         * 环境变量是整个测试进程共用的，而 `fsx::paths` 那条用例会设完再 `remove_var`。
         * 两条测试并发时，这里设好的值可能被删掉 ⇒ `run` 读到别处的根 ⇒ 产物只剩
         * 一小截（实测 561363 → 43702，报的就是"后处理只能让文件变长"那条）。
         * 原来用 `Once` 只设一次，被删掉之后再也补不回来。
         */
        static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        let dir = ROOT.get_or_init(|| {
            let d = tempfile::tempdir().expect("测试数据根临时目录");
            let p = d.path().to_path_buf();
            std::mem::forget(d);
            p
        });
        unsafe { std::env::set_var(crate::fsx::paths::DATA_ROOT_ENV, dir) };
    }

    fn run_headless(toml: &std::path::Path, gcode: &std::path::Path) -> Result<Outcome, HookError> {
        crate::boot::install_machine_tables_for_tests();
        isolate_data_root();
        let mut sink = NoProgress;
        run(
            &job(toml, gcode),
            &mut sink,
            &CancelToken::new(),
            MismatchPolicy::Refuse,
            false, // 判据路径没有界面接手 ⇒ 打印时间必须自己算完
            UiLine::Silent,
        )
    }

    /// 预设不在 ⇒ 退出码 2，且**还没碰过 G-code**（这条是"宁可不做也不乱写"的钉子）
    #[test]
    fn a_missing_preset_is_bad_input() {
        let d = tempfile::tempdir().expect("临时目录");
        let gcode = d.path().join("a.gcode");
        std::fs::write(&gcode, "G28\n").expect("写输入");
        let err = run_headless(&d.path().join("nope.toml"), &gcode).expect_err("预设不在必须报错");
        assert_eq!(err.exit_code(), EXIT_BAD_INPUT);
        assert!(
            err.to_string().contains("预设文件不存在"),
            "要说人话：{err}"
        );
        assert_eq!(
            std::fs::read_to_string(&gcode).expect("读回输入"),
            "G28\n",
            "输入一个字节都不许动"
        );
    }

    /// 输入不在 ⇒ 也是 2（切片器把 G-code 路径追加错了时看到的就是这条）
    #[test]
    fn a_missing_gcode_is_bad_input() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("A1-fast.toml");
        fixture_preset(&toml);
        let err = run_headless(&toml, &d.path().join("nope.gcode")).expect_err("输入不在必须报错");
        assert_eq!(err.exit_code(), EXIT_BAD_INPUT);
        assert!(err.to_string().contains("输入 G-code 不存在"), "{err}");
    }

    /// 预设读不出来（不是一份预设）⇒ 2，且报的是**内核那个稳定码**
    #[test]
    fn an_unreadable_preset_is_bad_input_with_a_code() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("bad.toml");
        std::fs::write(&toml, "[toolhead]\n不是 TOML\n").expect("写坏预设");
        let gcode = d.path().join("a.gcode");
        std::fs::write(&gcode, "G28\n").expect("写输入");
        let err = run_headless(&toml, &gcode).expect_err("坏预设必须报错");
        assert_eq!(err.exit_code(), EXIT_BAD_INPUT);
        /* 码是**结构化的**（`Reason::code`），不再靠正文里夹一串 `[E_XXX_001]` ——
        所以这条判据改成问 `describe()` 要码，顺带钉住"人话里没有码" */
        let (reason, code) = err.describe();
        assert_eq!(code.as_deref(), Some("E_TOML_PARSE_001"), "{reason}");
        assert!(
            !reason.contains("E_TOML_PARSE_001"),
            "人话里不许夹码：{reason}"
        );
        assert!(reason.contains("预设解析失败"), "{reason}");
    }

    /// **机型不匹配**：预设是 A1、G-code 自报 A1 mini ⇒ 没界面时**不猜**，
    /// 报错要同时点名两边（原口径那句"模型超出打印边界"就是这条缺位的代价）
    #[test]
    fn a_machine_mismatch_refuses_and_names_both_sides() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("A1-fast.toml");
        fixture_preset(&toml);
        let gcode = d.path().join("a1mini.gcode");
        std::fs::write(&gcode, "; printer_model = Bambu Lab A1 mini\nG28\n").expect("写输入");
        let err = run_headless(&toml, &gcode).expect_err("机型不匹配必须拦下");
        assert_eq!(err.exit_code(), EXIT_BAD_INPUT);
        let why = err.to_string();
        assert!(
            why.contains("A1_MINI") && why.contains("A1"),
            "两边都要点名：{why}"
        );
        assert_eq!(
            std::fs::read_to_string(&gcode).expect("读回输入"),
            "; printer_model = Bambu Lab A1 mini\nG28\n",
            "拦下时输入一个字节都不许动"
        );
    }

    /// 有界面时问一句：答"继续"就照跑（这里用坏输入当靶子 —— 只要越过了那一问，
    /// 报的就不再是"机型不匹配"）
    #[test]
    fn an_answered_question_lets_the_run_continue_past_the_mismatch_gate() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("A1-fast.toml");
        fixture_preset(&toml);
        let gcode = d.path().join("a1mini.gcode");
        std::fs::write(&gcode, "; printer_model = Bambu Lab A1 mini\nG28\n").expect("写输入");

        struct Yes;
        impl Asker for Yes {
            fn confirm(&mut self, q: &str) -> bool {
                /* 问句要把**两边**都说清（用的是规范机型名，与预设头里那个同一个写法） */
                assert!(
                    q.contains("A1_MINI") && q.contains("A1"),
                    "两边都要点名：{q}"
                );
                true
            }
        }
        isolate_data_root();
        let mut sink = NoProgress;
        let out = run(
            &job(&toml, &gcode),
            &mut sink,
            &CancelToken::new(),
            MismatchPolicy::Ask(&mut Yes),
            false,
            UiLine::Silent,
        )
        .expect("答了「继续」就该照跑（那一问只是拦一句，不改管线）");
        assert_eq!(out.output, gcode, "落点仍是输入那一份（原地覆盖）");
    }

    /// 取消：置位之后跑，落到"取消"那一档（1）
    #[test]
    fn a_cancelled_run_is_reported_as_cancelled() {
        let d = tempfile::tempdir().expect("临时目录");
        let toml = d.path().join("A1-fast.toml");
        fixture_preset(&toml);
        let gcode = d.path().join("a.gcode");
        std::fs::write(&gcode, "G28\n").expect("写输入");

        let cancel = CancelToken::new();
        cancel.cancel(); // 先置位：管线第一步就该吐出来
        isolate_data_root();
        let mut sink = NoProgress;
        let err = run(
            &job(&toml, &gcode),
            &mut sink,
            &cancel,
            MismatchPolicy::Refuse,
            false,
            UiLine::Silent,
        )
        .expect_err("取消必须报错");
        assert_eq!(err.exit_code(), EXIT_FAILED);
        assert!(err.cancelled(), "要能被界面认成取消，而不是失败：{err}");
        assert_eq!(
            std::fs::read_to_string(&gcode).expect("读回输入"),
            "G28\n",
            "取消后输入一个字节都不许动"
        );
    }

    /// 端到端：整链参考 G-code（A1 mini）+ 对应机型那份预设 ⇒ 跑通、**原地更新**、不留中间文件。
    ///
    /// 产物**对不对**归内核那几条判据管（这里是"这一层有没有把两件事接对"）；
    /// 钉的是三件本层的事：预设与 G-code 真的喂进了管线、落点是输入那一份、收尾干净。
    #[test]
    fn the_reference_gcode_runs_through_and_updates_the_input_in_place() {
        let d = tempfile::tempdir().expect("临时目录");
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let toml = d.path().join("A1_MINI-fast.toml");
        std::fs::copy(
            manifest.join("../crates/postprocess/tests/fixtures/ir/presets/A1_MINI-fast.toml"),
            &toml,
        )
        .expect("拷一份 A1 mini 预设");
        let gcode = d.path().join("ref.gcode");
        std::fs::copy(
            manifest.join("../crates/postprocess/tests/golden/42274.2.gcode"),
            &gcode,
        )
        .expect("拷一份整链参考 G-code");
        let before = std::fs::read(&gcode).expect("读原份");

        let out = run_headless(&toml, &gcode).expect("整链参考物必须跑通");
        assert_eq!(out.output, gcode, "原地覆盖：落点就是输入那一份");
        /* 结果读数那一包必须搭车到 `Outcome` 上（界面「结果 · 成功」的指标条 +
        擦料与胶水消耗那几格）—— 值对不对归内核那几条判据管，这里钉的是
        **它们真的从 `ProcessResult` 搬到了这一层**（搬丢一格界面就少一格） */
        assert!(
            out.result.glue_speed > 0.0,
            "涂胶速度该从预设里来：{:?}",
            out.result
        );
        assert!(
            out.result.glue_length_mm > 0.0,
            "涂胶总长该从 pass1 统计里来：{:?}",
            out.result
        );
        assert!(
            !out.result.slicer.is_empty(),
            "切片软件那串该从输入头行刮到：{:?}",
            out.result
        );
        assert!(
            out.result.print_time_seconds.is_some(),
            "这一条没延后（headless），打印时间该在车上：{:?}",
            out.result
        );
        /* 热床预涂胶出厂是关的 ⇒ 这趟**不许**报"开了"（报了就是假警报，
        界面会拿它让用户盯着首层）。开了那一趟由 `result_facts` 的判据另一支管。 */
        assert!(
            !out.result.bed_glue,
            "出厂档没开热床预涂胶：{:?}",
            out.result
        );
        let after = std::fs::read(&gcode).expect("读产物");
        assert_ne!(before, after, "跑完之后那份字节必须变了");
        assert!(
            after.len() > before.len(),
            "后处理是往里加涂胶 / 支撑代码，产物只会更长（{} → {}）",
            before.len(),
            after.len()
        );
        let leftovers: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != "ref.gcode" && n != "A1_MINI-fast.toml")
            .collect();
        assert!(leftovers.is_empty(), "中间文件残留：{leftovers:?}");
    }

    /// **越界那一趟的两块几何**（2026-11-19）：允许范围按码取，模型框带笔偏移。
    ///
    /// 报告页那张图靠这两格：范围错了会把板外的点画成"允许"，框错了红区就不在实处。
    #[test]
    fn a_boundary_failure_carries_its_limit_and_model_box() {
        let mut ir = postprocess::ir::Ir::default();
        ir.machine.min_x = 0.0;
        ir.machine.max_x = 256.0;
        ir.machine.min_y = 0.0;
        ir.machine.max_y = 180.0;
        ir.machine.glue_min_x = 20.0;
        ir.machine.glue_max_x = 240.0;
        ir.machine.glue_min_y = 0.0;
        ir.machine.glue_max_y = 170.0;
        ir.toolhead.y_offset = 2.0;
        ir.tower.use_towers = true;
        ir.wiping.wiper_x = 160.0;
        ir.wiping.wiper_y = 20.0;
        /* 带 ` E`：模型点只认挤出移动（与切片器产物一致） */
        let content: Vec<String> = ["G1 X10.0 Y100.0 E0.5", "G1 X20.0 Y179.5 E0.5"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();

        let boundary = |code: &'static str, subject, limit, point| {
            HookError::from(postprocess::diag::PostprocError::Boundary {
                code,
                sides: "x".into(),
                subject,
                limit,
                point,
            })
        };
        use postprocess::diag::BoundarySubject;

        /* 早检判原文模型：没有涂胶路径 ⇒ 不带 pen，也不给笔尖推算的箭头 */
        let rec = boundary_record(
            &boundary(
                "E_GCODE_BOUNDARY_001",
                BoundarySubject::Model,
                postprocess::diag::BoundaryLimit::Machine,
                None,
            ),
            Some(&ir),
            &content,
        )
        .expect("打印边界要有几何");
        assert_eq!(rec.limit.y_max, 180.0, "允许范围 = 机型打印范围");
        assert_eq!(rec.pieces.len(), 2, "两块模型各自一条");
        assert_eq!(rec.pen, None, "没有涂胶路径就不画笔尖那一层");
        assert!(
            rec.tower_bbox
                .is_some_and(|b| b.x_min == 160.0 && b.y_min == 20.0),
            "有塔就把塔的位置带出来"
        );

        let high = rec
            .pieces
            .iter()
            .max_by(|a, b| a.bbox.y_max.total_cmp(&b.bbox.y_max))
            .expect("两块里必有一块最高");
        assert!(
            high.bbox.y_max <= 180.0,
            "几何是喷嘴坐标（模型自己没出板）：{:?}",
            high.bbox
        );
        assert_eq!(high.shift, [0.0, 0.0], "模型没出板就不给箭头");
        assert_eq!(high.shift[0], 0.0, "X 没越界");

        /* 线上 / 盘上那份形状就是界面读的那几个键（`limit` / `pen` / `pieces[].*`） */
        let json = serde_json::to_value(&rec).expect("序列化");
        assert!(json["limit"]["yMax"].is_number(), "{json}");
        assert!(json["pen"].is_null(), "{json}");
        assert!(json["pieces"][0]["polygon"].is_array(), "{json}");
        assert!(json["pieces"][0]["bbox"]["xMin"].is_number(), "{json}");
        assert!(json["pieces"][0]["shift"][1].is_number(), "{json}");

        /* 逐行闸在涂胶路径上判：笔尖那一层照旧带出来 */
        let glue = boundary_record(
            &boundary(
                "E_GCODE_BOUNDARY_002",
                BoundarySubject::Glue,
                postprocess::diag::BoundaryLimit::Glue,
                Some((20.0, 181.5)),
            ),
            Some(&ir),
            &content,
        )
        .expect("涂胶范围也要有");
        assert_eq!(glue.limit.x_min, 20.0, "允许范围 = 涂胶范围");
        assert_eq!(glue.pen, Some([0.0, 2.0]), "涂胶路径要画笔尖层");
        assert_eq!(glue.offender, Some([20.0, 181.5]), "真正越界那点要带出来");

        /* 别的失败、没有 IR：都不许编几何 */
        let other = HookError::failed(Reason::new(keys::PRESET_MISSING));
        assert!(boundary_record(&other, Some(&ir), &content).is_none());
        assert!(boundary_record(
            &boundary(
                "E_GCODE_BOUNDARY_001",
                BoundarySubject::Model,
                postprocess::diag::BoundaryLimit::Machine,
                None,
            ),
            None,
            &content
        )
        .is_none());
    }

    /// 本层用到的每个文案键都**真在表里**（敲错键的表现是用户那边的框里出现
    /// `［未登记的文案 hook.xxx］`）。
    #[test]
    fn every_key_the_hook_uses_exists_in_the_table() {
        for key in ALL_KEYS {
            assert!(
                messages::has(key),
                "{key} 在 messages.toml 里没有条目 —— 新增说法必须同时补表"
            );
        }
    }

    /// **人话里不许夹码**，且每个面说自己的那份（这条钉的是 2026-10-09 作者点名的那个
    /// bug：「停只显示了个什么错误码而已，根本就没显示正确的错误原因」）。
    ///
    /// ★ 形态变了：以前这条判据喂一个**字符串**给 `HookError`，再验"拆得对不对"；
    /// 现在没有"拆"这一步（码与原因本来就是结构化进来的），所以改成喂**真的内核错误**，
    /// 验三面各自长什么样。
    #[test]
    fn each_surface_says_its_own_thing_without_gluing_codes_into_the_sentence() {
        // 内核那条边界错误：旧形态是 `InvalidConfig` 里塞一句带码的正文（于是两层码）
        let err = HookError::from(PostprocError::Boundary {
            code: "E_GCODE_BOUNDARY_001",
            sides: "当前X：185.9mm，允许范围：≤180.0mm".to_owned(),
            subject: postprocess::diag::BoundarySubject::Model,
            limit: postprocess::diag::BoundaryLimit::Machine,
            point: None,
        });

        let (reason, code) = err.describe();
        assert_eq!(
            code.as_deref(),
            Some("E_GCODE_BOUNDARY_001"),
            "码要跟最具体的那个走"
        );
        assert!(reason.starts_with("模型超出打印边界"), "{reason}");
        assert!(!reason.contains("E_"), "人话里不许夹码：{reason}");
        assert!(
            !reason.contains("配置无效"),
            "外层那句假话（变体名）不许露头：{reason}"
        );

        // 切片器那一面 = 结论框子 + 人话 + 码
        let line = conclusion_line(&err);
        assert!(line.starts_with("处理失败："), "{line}");
        assert!(line.contains(&reason), "{line} 里该有原因");
        assert!(line.contains("［E_GCODE_BOUNDARY_001］"), "{line}");
        assert!(
            !line.contains("E_CFG_INVALID_001"),
            "外层码不该出现：{line}"
        );

        /* 表里给切片器**单独写了说法**的那一条：两面必须不一样 ——
        校准形变那串机器判据留给界面/记录/日志，切片器只看"别转本地模型" */
        let rotated = HookError::from(PostprocError::CalibrationMismatch {
            code: "E_CAL_MISMATCH_001",
            message: "expected=1x2 actual=2x1".to_owned(),
        });
        let (ui, _) = rotated.describe();
        let slicer_line = conclusion_line(&rotated);
        assert!(ui.contains("expected=1x2"), "记录/界面那一面留着判据：{ui}");
        assert!(
            !slicer_line.contains("expected=1x2"),
            "切片器那一面不该看机器判据：{slicer_line}"
        );
        assert!(slicer_line.contains("请勿旋转校准模型"), "{slicer_line}");
    }

    /// 结论行分三档：**失败**（有码）、**取消/用户按的**（无码）、**停止/系统收的**（有码）。
    ///
    /// 「用户自己按的停不给码」是刻意的（那是他的选择，不是错误）；而看门狗那两种是
    /// **系统替用户停的** —— 报问题时得能对上号，所以表里给它们写了码。
    #[test]
    fn the_conclusion_line_frames_the_three_kinds() {
        let failed =
            HookError::failed(Reason::new(keys::PRESET_MISSING).with("path", "C:\\x\\A1.toml"));
        let line = conclusion_line(&failed);
        assert!(line.starts_with("处理失败："), "{line}");
        assert!(line.contains("C:\\x\\A1.toml"), "{line}");
        assert!(line.contains("［E_FS_NOT_FOUND_001］"), "{line}");

        let by_user = HookError::stopped(Reason::new(keys::CANCELLED));
        let line = conclusion_line(&by_user);
        /* 「停下」这一档统一说"已停止"（`hook.line.stopped`），**不是**"已取消"——
        后者是"失败但没有码"那条理论分支用的框子。 */
        assert!(line.starts_with("已停止："), "{line}");
        /* 2026-10-17 改口径：用户按的停**也给码**，方便照着码查（作者要的就是这个）。
        它不许是 `E_`（那不是故障），而是 `W_` 打头的"停下"类。 */
        assert!(
            line.contains("［W_SYS_CANCELLED_001］"),
            "用户按的停要给 W_ 码：{line}"
        );
        assert!(
            !line.contains("［E_"),
            "用户按的停不是故障，不该出现 E_ 码：{line}"
        );
        assert!(line.contains("原文件没有被改动"), "{line}");

        let by_watchdog = HookError::stopped(
            Reason::new(keys::STALLED).with("minutes", (WATCHDOG_IDLE.as_secs() / 60).to_string()),
        );
        let line = conclusion_line(&by_watchdog);
        assert!(line.starts_with("已停止："), "{line}");
        assert!(line.contains("［E_SYS_STALLED_001］"), "{line}");
    }

    /// 失败 / 取消写账：记的是**原因键 + 参数**，不是渲染好的整句（2026-10-31）。
    ///
    /// 报告页那句「为什么没成」要按**读的那一刻的语言**重说 —— 存句子等于把钩子进程
    /// 的语言冻进账里。钩子由切片器拉起、默认简体，于是日语/英语界面永远看到中文
    /// （作者 2026-10-31 截图那条）。
    #[test]
    fn a_failed_archive_records_the_reason_key_and_args() {
        let dir = tempfile::tempdir().expect("临时目录");
        let toml = dir.path().join("A1-fast.toml");
        let gcode = dir.path().join("a.gcode");
        std::fs::write(&toml, "").expect("写预设");
        std::fs::write(&gcode, "").expect("写 G-code");
        let paths = ArchivePaths {
            original: dir.path().join("a_original.gcode"),
            output: dir.path().join("a_out.gcode"),
            meta: dir.path().join("a_meta.json"),
            kernel_src: dir.path().join("a_kernel-src.tar.gz"),
            diag: dir.path().join("a_diag.json"),
        };
        let err = HookError::stopped(
            Reason::new(keys::MISMATCH_STOPPED)
                .with("gcode", "A1_MINI")
                .with("preset", "A1"),
        );
        archive_failure(
            &Some(paths.clone()),
            &HookJob { toml, gcode },
            "A1",
            &err,
            true,
            0,
            time::OffsetDateTime::now_utc(),
            std::time::Instant::now(),
            Vec::new(),
            None,
            None,
            None,
            None,
            &postprocess::gcode::IdentityProbe::default(),
            None,
        );

        let raw = std::fs::read_to_string(&paths.meta).expect("读回记录");
        let meta: serde_json::Value = serde_json::from_str(&raw).expect("记录是 JSON");
        assert_eq!(
            meta["errorKey"], "hook.mismatch_stopped",
            "存原因键，不是拿整句反查：{raw}"
        );
        assert_eq!(meta["errorArgs"]["gcode"], "A1_MINI");
        assert_eq!(meta["errorArgs"]["preset"], "A1");
        assert!(
            meta["error"]
                .as_str()
                .unwrap_or_default()
                .contains("W_CFG_MISMATCH_001"),
            "原句照旧留着（老读者 / 日志还要看）：{raw}"
        );
        /* 五件套：失败/取消也留下内核源码快照与最小诊断 JSON */
        assert_eq!(
            meta["kernelSnapshot"]["available"], true,
            "失败也写内核快照: {raw}"
        );
        assert!(paths.kernel_src.is_file(), "内核源码快照文件应已写出");
        assert_eq!(meta["diagnostics"]["status"], "ok");
        assert!(paths.diag.is_file(), "失败诊断 JSON 应已写出");
        let diag: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.diag).expect("读诊断"))
                .expect("诊断是 JSON");
        assert_eq!(diag["status"], "cancelled");
        assert_eq!(diag["blocks"].as_array().map(Vec::len), Some(0));
    }

    /// **失败那一条也要把"已经读到的东西"写进记录**（2026-11-04）。
    ///
    /// 作者：「失败的管线也要写清楚呀……不然他回放的时候，这些内容都还是一条横杠」
    /// 「像这些信息，就算是失败的，也能显示出来呀，因为你读取进去了，知道了呀」。
    ///
    /// 判据看的是**落盘的那份 JSON**（不是内存里的中间量）：
    ///   · `detail.slicer` 有耗材 / 层高 / 切片软件（撞停在第 6 步，这三格早读到了）；
    ///   · 跑完的那几步有 `detailLines`（读输入那三行在）；
    ///   · **停在这一步的那一步不摊小字** —— 那一步的结论在结论组里，
    ///     硬摊会摊出"没撞到"这种与事实相反的句子。
    #[test]
    fn a_failed_archive_still_carries_what_was_already_read() {
        let dir = tempfile::tempdir().expect("临时目录");
        let toml = dir.path().join("A1-fast.toml");
        let gcode = dir.path().join("a.gcode");
        std::fs::write(&toml, "").expect("写预设");
        /* ★ 这一份头里自报 0.4，而**预设 IR 里还是 0**（真机就是这样：喷嘴是 pass1
        才从头行认进 IR 的，撞停那趟根本没跑到 pass1）。作者 2026-11-04 截图里
        回放显示 `PETG · —`，就是归档去读 IR 那一格读出来的 0。 */
        let raw = "; printer_model = A1\n; filament_type = PETG\n; nozzle_diameter = 0.4\n; BambuStudio 02.08.02.60\nG1 X1\n";
        std::fs::write(&gcode, raw).expect("写 G-code");
        let paths = ArchivePaths {
            original: dir.path().join("a_original.gcode"),
            output: dir.path().join("a_out.gcode"),
            meta: dir.path().join("a_meta.json"),
            kernel_src: dir.path().join("a_kernel-src.tar.gz"),
            diag: dir.path().join("a_diag.json"),
        };

        let mut ir = postprocess::ir::Ir::default();
        ir.filament.filament_type = "PETG".into();
        ir.machine.machine_type = "A1".into();
        /* 故意**不**设 nozzle_diameter：进管线之前的 IR 里它就是 0 */
        let content: Vec<String> = raw.lines().map(str::to_string).collect();
        let job = HookJob {
            toml: toml.clone(),
            gcode: gcode.clone(),
        };
        /* 与真机 `run()` 同一条：开场表「头部自报优先」 */
        let opening = facts_from(&ir, raw, raw.len() as u64);
        assert_eq!(opening.nozzle_diameter, 0.4, "头行自报的喷嘴优先于 IR");
        let ff = FailureFacts::capture(
            &ir,
            &content,
            raw,
            &job,
            "",
            "BambuStudio 02.08.02.60",
            0.2,
            opening.nozzle_diameter,
        );

        /* 跑到第 6 步撞停：前 5 步跑完、避让检查那一步是 Error */
        let pipeline: Vec<PipelineStep> = [
            ("input", PipelineStatus::Complete),
            ("config", PipelineStatus::Complete),
            ("machine-detect", PipelineStatus::Complete),
            ("parse", PipelineStatus::Complete),
            ("support", PipelineStatus::Complete),
            ("collision", PipelineStatus::Error),
        ]
        .into_iter()
        .map(|(id, status)| PipelineStep {
            id,
            message: String::new(),
            elapsed_ms: 1,
            status,
            phases: Vec::new(),
            wait_ms: None,
            detail: None,
            detail_lines: None,
        })
        .collect();

        let started_at = time::OffsetDateTime::now_utc();
        let err = HookError::stopped(Reason::new(keys::MISMATCH_STOPPED));
        archive_failure(
            &Some(paths.clone()),
            &job,
            "A1",
            &err,
            false,
            raw.len() as u64,
            started_at,
            std::time::Instant::now(),
            pipeline,
            None,
            Some(&ff),
            None,
            None,
            &postprocess::gcode::IdentityProbe::default(),
            None,
        );

        let text = std::fs::read_to_string(&paths.meta).expect("读回记录");
        let meta: serde_json::Value = serde_json::from_str(&text).expect("记录是 JSON");
        let want_display =
            crate::archive::display_gcode_name(&job.gcode, &crate::archive::run_tag_at(started_at));
        assert_eq!(
            meta["gcodeDisplayName"].as_str(),
            Some(want_display.as_str()),
            "归档里的显示名要与开场 Hello 用同一条尾号规则：{text}"
        );
        assert!(
            want_display.ends_with(".gcode") && want_display.contains('-'),
            "显示名保留扩展名并带短尾号：{want_display}"
        );

        /* ① 切片那一组：开着跑之前就认定的四格 */
        assert_eq!(meta["detail"]["slicer"]["filamentType"], "PETG", "{text}");
        assert_eq!(meta["detail"]["slicer"]["layerHeight"], 0.2, "{text}");
        assert_eq!(
            meta["detail"]["slicer"]["slicerVersion"], "BambuStudio 02.08.02.60",
            "{text}"
        );
        /* ★ 2026-11-04 回归：喷嘴 = 头行自报的 0.4，**不是** IR 里那个 0。
        回放屏读这一格，`0` 会被当成"没有值"显示成 `PETG · —`。 */
        assert_eq!(meta["detail"]["slicer"]["nozzleDiameter"], 0.4, "{text}");
        /* ② 涂胶 / 擦料塔这两组要跑完才有数 —— 失败那趟**不许**凭空出现 */
        assert!(meta["detail"]["glue"].is_null(), "{text}");
        assert!(meta["detail"]["tower"].is_null(), "{text}");

        /* ③ 跑完的那几步有小字；停下来的那一步没有 */
        let steps = meta["pipeline"].as_array().expect("pipeline 是数组");
        let lines_of = |i: usize| {
            steps[i]["detailLines"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        };
        assert!(
            lines_of(0)
                .iter()
                .any(|l| l["key"] == "report.line.readLines"),
            "读输入那一步该有「读取 N 行」：{text}"
        );
        assert!(
            lines_of(3)
                .iter()
                .any(|l| l["key"] == "report.line.filament"),
            "解析那一步该有耗材：{text}"
        );
        assert!(
            steps[5]["detailLines"].is_null(),
            "停在这一步的不摊小字（会摊出与事实相反的结论）：{text}"
        );
    }

    /// 失败时**多给一行日志落点**（用户报问题时把它整段发给我们）；
    /// 装不上日志（`None`）时那一行不出现 —— 不指一个不存在的文件。
    #[test]
    fn a_failure_points_at_the_hook_log() {
        let err =
            HookError::failed(Reason::new(keys::PRESET_MISSING).with("path", "C:\\x\\A1.toml"));
        let with = failure_lines(
            &err,
            Some(std::path::Path::new("C:\\data\\logs\\hook.log.2026-10-11")),
        );
        assert_eq!(with.len(), 2, "{with:?}");
        assert!(with[1].starts_with("完整日志："), "{:?}", with[1]);
        assert!(with[1].contains("hook.log.2026-10-11"), "{:?}", with[1]);

        let without = failure_lines(&err, None);
        assert_eq!(without.len(), 1, "没有日志就不摆那一行：{without:?}");
    }

    /// **「点了停止就该立刻停」**：跑到一半置位取消，管线必须马上收手。
    ///
    /// 内核每个步骤边界查一次、长 pass 内每 100ms 查一次（`DEFAULT_CANCEL_CHECK_INTERVAL`），
    /// 所以判据给 **1 秒**是留线程调度的余量 —— 不是放宽（作者原话：
    /// 「他应该立刻，马上，一秒钟都不耽误的就停止」）。
    #[test]
    fn a_mid_run_cancel_stops_within_a_tick() {
        use std::sync::Arc;
        use std::time::Duration;

        let d = tempfile::tempdir().expect("临时目录");
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let toml = d.path().join("A1_MINI-fast.toml");
        std::fs::copy(
            manifest.join("../crates/postprocess/tests/fixtures/ir/presets/A1_MINI-fast.toml"),
            &toml,
        )
        .expect("拷一份预设");
        let gcode = d.path().join("ref.gcode");
        std::fs::copy(
            manifest.join("../crates/postprocess/tests/golden/42274.2.gcode"),
            &gcode,
        )
        .expect("拷一份整链参考 G-code");

        let cancel = CancelToken::new();
        let trigger = cancel.clone();
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag2 = flag.clone();
        let stopper = std::thread::spawn(move || {
            // 等管线真的跑起来（第一条进度）再取消 —— 否则测的是"起点就取消"
            while !flag2.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            trigger.cancel();
        });

        let mut sink = move |_e: postprocess::pipeline::ProgressEvent| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        };
        let started = Instant::now();
        isolate_data_root();
        let done = run(
            &job(&toml, &gcode),
            &mut sink,
            &cancel,
            MismatchPolicy::Refuse,
            false,
            UiLine::Silent,
        );
        let took = started.elapsed();
        stopper.join().expect("停手那个线程不该炸");

        let err = done.expect_err("取消必须报错");
        assert!(err.cancelled(), "要落在取消那一档：{err}");
        assert!(
            took < Duration::from_secs(1),
            "取消用了 {took:?} —— 太慢（内核该在一个检查间隔内收手）"
        );
    }

    /// 看门狗判据：正常 / 没进展 / 整趟超时三档，且**整趟超时优先**
    /// （真跑 30 分钟才能验的东西不算判据，所以这里比的是时间点）
    #[test]
    fn the_watchdog_speaks_up_only_when_it_should() {
        let idle = Duration::from_secs(600);
        let total = Duration::from_secs(1800);
        let started = Instant::now();

        assert_eq!(
            watchdog_verdict(started, started, started, idle, total),
            WatchdogVerdict::Fine,
            "刚起步：什么都不说"
        );
        assert_eq!(
            watchdog_verdict(
                started + Duration::from_secs(300),
                started,
                started + Duration::from_secs(300),
                idle,
                total
            ),
            WatchdogVerdict::Fine,
            "5 分钟前还有进度：正常"
        );
        assert_eq!(
            watchdog_verdict(
                started + Duration::from_secs(700),
                started,
                started + Duration::from_secs(100),
                idle,
                total
            ),
            WatchdogVerdict::Idle,
            "最后 10 分钟一动不动：卡住"
        );
        assert_eq!(
            watchdog_verdict(
                started + Duration::from_secs(1801),
                started,
                started + Duration::from_secs(1800),
                idle,
                total
            ),
            WatchdogVerdict::Overrun,
            "超过整趟上限：哪怕刚刚还有进度也收手"
        );
    }

    #[test]
    fn early_stall_warning_fires_once_per_gap_without_cancelling() {
        let t0 = Instant::now();
        let last = t0 + Duration::from_secs(10);
        assert!(!should_warn_stall(Duration::from_secs(119), last, None));
        assert!(should_warn_stall(WATCHDOG_WARN, last, None));
        assert!(!should_warn_stall(
            WATCHDOG_WARN + Duration::from_secs(30),
            last,
            Some(last)
        ));
        /* 看门狗判据本身没变：2 分钟早警不触发取消，10 分钟无进度才 Idle */
        assert_eq!(
            watchdog_verdict(
                t0 + Duration::from_secs(130),
                t0,
                last,
                WATCHDOG_IDLE,
                WATCHDOG_TOTAL
            ),
            WatchdogVerdict::Fine
        );
    }

    #[test]
    fn progress_trace_records_longest_gap_and_stall_windows() {
        let trace = ProgressTrace::new();
        let t0 = Instant::now();
        trace.note_at(t0, "pass1", Some(0.5));
        trace.note_at(t0 + Duration::from_secs(10), "pass1", Some(0.55));
        trace.note_at(t0 + Duration::from_secs(130), "pass1", Some(0.6));
        let summary = trace.summary_at(t0 + Duration::from_secs(140));
        assert_eq!(summary.events, 3);
        assert_eq!(summary.longest_gap_ms, 120_000);
        assert_eq!(summary.longest_gap_step.as_deref(), Some("pass1"));
        assert_eq!(summary.longest_gap_fraction, Some(0.55));
        assert_eq!(summary.stalls.len(), 1, "120 秒空窗应记一条早警现场");
        assert_eq!(summary.stalls[0].step, "pass1");
        assert_eq!(summary.stalls[0].waited_ms, 120_000);
    }

    /// 造一条挪塔记录（只给这三句的判据用）
    fn relocation_record(choice: &str, verified: Option<bool>) -> crate::archive::RelocationRecord {
        crate::archive::RelocationRecord {
            choice: choice.to_owned(),
            from: [78.0, 91.0],
            to: verified.map(|_| [16.4, 90.0]),
            moved_mm: verified.map(|_| 61.6),
            before_conflict_count: 97,
            after_conflict_count: verified.map(|v| if v { 12 } else { 0 }),
            verified,
            tower_height_mm: 245.6,
            before: None,
        }
    }

    /// **撞塔那三种收场各挑各的句子**（2026-10-18 方案 B）。
    ///
    /// 内核统一回 `Collision`（它不知道用户答了什么），"自己挪 / 板上摆不下 / 挪了还撞"
    /// 这三句只能看这一趟落下的记录 —— 码与改造前逐字一致。
    #[test]
    fn tower_failures_keep_their_three_sentences() {
        let facts = CollisionFacts {
            conflict_count: 97,
            ..CollisionFacts::default()
        };
        assert_eq!(
            tower_failure_error(&relocation_record("model", None), facts.clone())
                .reason()
                .code(),
            Some("W_COLLISION_RELOCATE_002".to_string()),
            "答「自己挪模型」/ 超时那一句"
        );
        assert_eq!(
            tower_failure_error(&relocation_record("unavailable", None), facts.clone())
                .reason()
                .code(),
            Some("W_COLLISION_RELOCATE_003".to_string()),
            "板上摆不下那一句"
        );
        let still = tower_failure_error(&relocation_record("relocate", Some(false)), facts);
        assert_eq!(
            still.reason().code(),
            Some("W_COLLISION_RELOCATE_001".to_string()),
            "挪了还撞那一句"
        );
        assert!(
            still.collision().is_some(),
            "事实要跟着错误一起出门（报告页据此画图）"
        );
    }

    /// 调试那一问的正文：两段各报「等待位 → 目标位」，跟随时取驻点位。
    #[test]
    fn debug_plan_summary_reports_both_wait_points() {
        let mut d = postprocess::ir::types::DebugIr {
            wait_x: 20.0,
            mount_x: 267.0,
            unmount_x: 276.0,
            speed: 10_000.0,
            ..Default::default()
        };
        assert_eq!(
            debug_plan_summary(&d),
            "驻点 X20 · 落笔 20 → 267 · 收笔 20 → 276 · 10000 mm/min"
        );

        /* P 系列：两个等待位与驻点位都不同，各走各的 */
        d.mount_wait_x = Some(20.0);
        d.unmount_wait_x = Some(246.0);
        d.mount_x = 1.0;
        d.unmount_x = 256.0;
        assert_eq!(
            debug_plan_summary(&d),
            "驻点 X20 · 落笔 20 → 1 · 收笔 246 → 256 · 10000 mm/min"
        );

        /* 测两遍：换第二条模板，末尾多一句（四语各有自己的说法） */
        d.repeat = 2;
        assert!(
            debug_plan_summary(&d).ends_with("测 2 遍"),
            "repeat > 1 要走带遍数的那条文案"
        );
    }

    /// 挪塔问句必须按真实原因分档，不能把「压边缘带」说成「撞模型」。
    #[test]
    fn relocation_question_key_follows_the_real_reason() {
        let facts = |kind: &str| CollisionFacts {
            kind: kind.to_string(),
            ..Default::default()
        };
        assert_eq!(
            tower_relocation_question_key(&facts("model")),
            keys::TOWER_RELOCATION_QUESTION
        );
        assert_eq!(
            tower_relocation_question_key(&facts("forbidden")),
            keys::TOWER_RELOCATION_QUESTION_FORBIDDEN
        );
        assert_eq!(
            tower_relocation_question_key(&facts("prime-tower")),
            keys::TOWER_RELOCATION_QUESTION_PRIME
        );
        assert_eq!(
            tower_relocation_question_key(&facts("both")),
            keys::TOWER_RELOCATION_QUESTION_BOTH
        );
        assert_eq!(
            tower_relocation_question_key(&facts("wipe-tower-needed")),
            keys::TOWER_RELOCATION_QUESTION_NEEDED
        );
    }

    /// 机型判据本身：认不出（UNKNOWN / 空）**不算**不匹配；大小写差异也不算
    #[test]
    fn the_mismatch_rule_does_not_cry_wolf() {
        crate::boot::install_machine_tables_for_tests();
        assert!(!is_machine_mismatch("A1", "A1"));
        assert!(!is_machine_mismatch("A1", "a1"));
        assert!(!is_machine_mismatch("A1", "UNKNOWN"));
        assert!(!is_machine_mismatch("A1", ""));
        assert!(is_machine_mismatch("A1", "A1_MINI"));
    }
}
