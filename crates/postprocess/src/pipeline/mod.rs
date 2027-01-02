//! 12 步编排 —— 只回答「现在做哪一步、成功后去哪一步」，算法一行都不放这里。
//!
//! 12 步：input / config / machine-detect / parse / support / collision /
//! calib-check / pass1 / pass2 / calibration / write / printtime。
//!
//! 来源：`mkp-sr` 的 `crates/engine/src/lib.rs`（498 行）。**只有第 2 步换了**，
//! 其余 11 步逐行照搬（路径前缀 `mkp_postproc::` → `crate::postproc::` 等）。
//!
//! 与来源的差异，逐条登记（不写在提交信息里就会被忘掉，所以钉在代码里）：
//!
//! 1. **第 2 步整段换成 `config::load_with_overrides`**。来源那 6 个动作
//!    （`read_preset` / `validate_config` / `load_param_registry` /
//!    `validate_against_registry` / `ir::build` / 两行 `ir.meta`·`ir.machine` 赋值）
//!    连同它们背后 1,130 行 TOML→Ir 映射一起不再存在 —— 配置文件的结构**就是** `Ir`。
//! 2. **`ProcessRequest.exec_mode` 删除**。来源用 `CalibrationExecMode::from_cli`
//!    把 CLI 的三值串归一后交给 `ir::build`；现在 `Safety.CalibrationExecutionMode`
//!    是配置里的一个普通字段，要改就 `--set Safety.CalibrationExecutionMode=...`。
//!    它在全仓**只有一个消费点**（`calibration.rs:135` 与常量比较），所以少一层归一
//!    不会产生分叉。
//! 3. **`ir.meta.preset_name` 不再被覆写**。来源用 `preset_path.file_name()`
//!    （带扩展名，是实测事实）盖掉它；现在这个字段由用户自己在配置里写，
//!    编排层没有资格改用户写下的值。
//! 4. **机型未命中从「静默继续」改成「报错」**（这是收紧，不是照搬）。
//!    `normalize_to_canonical` 对未知别名返回 `""`（`machine_dims.rs:148-153`），
//!    来源只检查预设里那个串非空 ⇒ 写错机型名会一路走到底、维度全 0、
//!    输出是垃圾但退出码是 0。这里改成 `MissingMachine` 并点名那个写错的值。
//! 5. **`progress_file` 不搬**（跨进程进度状态文件只服务 GUI attach），
//!    `DetailFacts` 精简到 4 个字段（见该结构体的文档，逐个写明搬去哪了）。
//! 6. **多出一张公开脸 `process_with_ir`**（供钩子路径使用）。
//!    钩子路径的 IR 来自预设映射（`mkp-preset`）而不是 TOML 配置文件，所以第 2 步
//!    需要一个「IR 已经在手上」的入口。**12 步实现只有一份**（私有 `run`），
//!    两张脸的差别仅在 [`IrSource`] 这一个枚举上 —— 复制一条管线出来就等于
//!    有两条会各自漂移的产品路径。判据：拆之前拆之后 G2 与整链参考仍字节相等。

/// 热床预涂胶（`bed_glue.go` 那 607 行的移植，2026-10-17）。挂在 `hooks` 那个空壳上。
pub mod bed_glue;
pub mod debug;
pub mod hooks;
pub(crate) mod origin;
pub mod progress;
pub mod zclamp;

pub use progress::{
    NoProgress, ProgressEvent, ProgressSink, STEPS, Step, StepPhaseTiming, StepTiming,
};

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::config;
use crate::diag::messages::MessageRef;
use crate::diag::{CancelToken, PostprocError};
use crate::gcode::postprocess::{is_motion_command, parse_g_code};
use crate::ir::Ir;
use crate::postproc::calibration::Mode;
use crate::postproc::disk::{TowerAsk, TowerAskOutcome};
use origin::{LineMeta, OutLines};

/// write hooks 的偏好默认值（Go preferences/service.go:165-180；CLI 无偏好通道）。
pub const DEFAULT_SKIP_VIBRATION: bool = true;
pub const DEFAULT_BEGIN_STAGE_RETRACT: bool = true;
pub const DEFAULT_BEGIN_STAGE_RETRACT_Z_LIFT_MM: i64 = 5;
/// Z/XY 校准停留秒数（application_defaults [calibration] SSOT：Z=2, XY=3）。
pub const DEFAULT_Z_DWELL_SEC: i64 = 2;
pub const DEFAULT_XY_DWELL_SEC: i64 = 3;

/// mm/min → mm/s 的**逆**换算分母。
///
/// 为什么会有一次逆换算：`Toolhead.MaxSpeed` 在 IR 里是 **mm/min**，而展示面要的
/// 涂胶速度是 **mm/s**。本仓库「IR 之后不再读 TOML」⇒ 只能从 mm/min 折回去。
/// 全仓唯一逆换算点就是 [`header_facts`] 之外的 `glue_speed_mm_per_s()`。
pub const MM_PER_MINUTE: f64 = 60.0;

/// pass 循环内协作取消检查的**产品默认间隔**。再导出 postproc 的唯一定义，
/// 刻意不在这里重写 `from_millis(100)`（那会变成第二处字面量）。
pub use crate::postproc::cancel::DEFAULT_CANCEL_CHECK_INTERVAL;

/// 处理请求。
pub struct ProcessRequest {
    pub gcode_path: PathBuf,
    /// TOML 配置文件；其结构**就是** `Ir`（见 [`crate::config`]）。
    pub config_path: PathBuf,
    /// `--set A.B=value` 覆盖项，按给出顺序应用（后写覆盖先写）。
    pub overrides: Vec<String>,
    /// None / 等于输入路径 → 原地覆盖（.part + rename）。
    pub output_path: Option<PathBuf>,
}

/// 处理请求的另一张脸：**IR 已经在调用方手里**。
///
/// 存在理由（钩子路径）：用户的预设 TOML 是 snake_case 的用户参数
/// （`[toolhead]` / `[wiping]`），不是 IR；它先经 `mkp-preset` 的映射变成 `Ir`，
/// 再进这条管线。让调用方把 IR 序列化成临时 TOML 再喂 [`ProcessRequest`] 是**错的**：
/// 那等于让同一个换算在两处发生（AGENTS.md §1.1），还平白多一次 IR→TOML→IR 往返。
///
/// **第 3 步（机型维度 + 禁区 + G-code 自报机型）仍然会跑**，即便调用方已经填过 ——
/// [`fill_machine_facts`] 对同一份机型表与同一份输入是幂等的，重跑一次换来
/// 「进管线的 IR 一定与这份输入匹配」，比省一次查表值。
pub struct IrProcessRequest {
    pub gcode_path: PathBuf,
    /// 已经过配置解析（或预设映射）的 IR。
    pub ir: Ir,
    /// None / 等于输入路径 → 原地覆盖（.part + rename）。
    pub output_path: Option<PathBuf>,
    /// **这一盘是什么校准件** —— 由调用方定案，管线**只消费、不判定**。
    ///
    /// 2026-10-18 起身份的唯一来源是原始 3MF 的 `MKPSE:Calibration`（钩子顺着
    /// `origin.txt` 读出来）。那件事只有钩子能做：管线手里只有 G-code，而 G-code 里
    /// 没有任何身份信息 —— 早先那行 `;MKPCalibration …` 会被某些版本的 Bambu Studio
    /// 在保存时吃掉，留着它做判据就是"模型明明带身份、管线却按普通模型跑"。
    ///
    /// 所以这条链是单向的：**钩子定案 → 传进来 → 管线照办**。管线不再自己扫、也不许
    /// 拿尺寸去猜（`calib_models::find_profile` 只收 `Mode`，几何只决定用哪一档）。
    ///
    /// 缺省 `Mode::None`（普通模型）：`Default` 就取它，免得每个构造点都得写一遍。
    pub calibration: crate::postproc::calibration::Mode,
    /// **一盘里有多块校准板时**用这个（顺序即执行顺序，调用方已排好 Z → XY）。
    ///
    /// 空 = 退回上面那格单值。单块场景两者等价，保留单值是让旧调用点一个字都不用改。
    pub calibrations: Vec<crate::postproc::calibration::Mode>,
    /// 涂胶高度判定诊断采集（2026-12-20）。`None` = 不采集、不写注释（库调用与判据默认）。
    pub trace: Option<crate::postproc::pass1::glue_trace::TraceOptions>,
}

impl Default for IrProcessRequest {
    fn default() -> Self {
        Self {
            gcode_path: PathBuf::new(),
            ir: Ir::default(),
            output_path: None,
            calibration: crate::postproc::calibration::Mode::None,
            calibrations: Vec::new(),
            trace: None,
        }
    }
}

impl IrProcessRequest {
    /// 这一趟要跑的校准模式列表：`calibrations` 优先，空则退回单值。
    fn calibration_modes(&self) -> Vec<Mode> {
        if self.calibrations.is_empty() {
            vec![self.calibration]
        } else {
            self.calibrations.clone()
        }
    }
}

/// 第 2 步的 IR 从哪来 —— 私有，两张公开脸各自对应一个变体。
///
/// 用枚举而不是「先算 IR 再调统一入口」的理由是**顺序**：12 步里读输入是第 1 步、
/// 配置是第 2 步，先把配置解析提到管线之外会让 `Config` 事件早于 `Input` 发出，
/// 于是 [`assert_step_order`] 与进度展示都会看到一条乱序的步骤流。
enum IrSource {
    /// TOML 配置文件（结构 = IR）+ `--set` 覆盖项。CLI 走这条。
    Config {
        path: PathBuf,
        overrides: Vec<String>,
    },
    /// 调用方给的 IR。装箱是因为 `Ir` 很大，不装箱会让整个枚举按最大变体对齐。
    Prebuilt(Box<Ir>),
}

/// 管线的内部作业单：几张公开脸都归一到这里。
struct Job<'a> {
    gcode_path: PathBuf,
    output_path: Option<PathBuf>,
    ir_source: IrSource,
    /// 打印时间估算要不要在这趟里算。
    ///
    /// **只有"延后"这一条路会传 `false`**（[`process_with_ir_deferred_print_time`]）：
    /// 打印时间是纯报告数据，内核零读取，所以可以让常驻进程接手，钩子先退。
    /// 输出 G-code 与算了的那一版**逐字节相同** —— 延后的只是"填字段"。
    compute_print_time: bool,
    /// 统一擦料塔事务撞了之后问谁（`None` = 没人问，按碰撞失败收场）。
    tower_txn_ask: Option<&'a mut dyn crate::postproc::tower_txn::TowerTxnAsk>,
    /// 这一盘要跑哪几块校准 —— **调用方定案**，管线只消费（见 [`IrProcessRequest::calibration`]）。
    /// 顺序即执行顺序；空 = 不比。单块盘长度为 1。
    calibration: Vec<Mode>,
    /// 诊断采集选项（`None` = 关闭）。
    trace: Option<crate::postproc::pass1::glue_trace::TraceOptions>,
}

/// 处理产物（printtime 只填字段，不作为 transform）。
pub struct ProcessResult {
    pub output_path: PathBuf,
    pub stats: Stats,
    pub print_time: Option<crate::postproc::printtime::Result>,
    /// 警告的**指代**（键 + 参数）—— 谁显示谁按自己的语言渲（见 [`MessageRef`]）。
    pub warnings: Vec<MessageRef>,
    /// 实际执行到的步骤，供顺序断言与展示。
    pub executed_steps: Vec<Step>,
    /// 逐步骤耗时（与 `executed_steps` 同序、同集合）。报告页「管线计时」区与 CLI
    /// 的逐阶段打印都读它 —— 在此之前只有整跑总耗时。
    pub step_timings: Vec<StepTiming>,
    pub input_sha256: String,
    /// 调试那一趟的参数；普通那趟是 `None`。归档要写它，所以随结果带出来。
    pub debug: Option<crate::ir::types::DebugIr>,
    /// 耗材用量（切片器头部总耗材 + MKP 擦料塔挤出）；普通成功趟才有值，
    /// 头部没有总耗材行 / 调试 / 校准 ⇒ `None`。
    pub filament: Option<crate::postproc::filament_usage::FilamentUsage>,
    pub detail_facts: DetailFacts,
    /// 本次后处理的 10 条动作事实（报告「本次后处理」分组专用）。
    pub actions: PostprocActions,
    /// 输入 G-code 头部刮出来的 5 个事实（机型预设名 / 工艺预设名 / 支撑面熨烫开关 / 3mf 名 /
    /// 3MF 模型名）。
    ///
    /// 管线自己不消费它（见 [`HeaderFacts`]），但**执行记录要**：`_meta.json` 的
    /// `detail.slicer` 里那几个键就住在这里 —— 搭车出门，调用方不用为它再扫一遍输入。
    pub header_facts: HeaderFacts,
    /// 校准这一趟**用了什么**（认到哪一档、实测多大、容差多少）。一块一条。
    ///
    /// 非校准件那一趟恒为空。管线自己不消费它 —— 它是给执行记录的证据：
    /// 原来这些值在 `resolve_profile` 之后就被消费掉了，成功那趟一个字都不出门。
    pub calibration_receipt: Vec<crate::postproc::calibration::CalibrationReceipt>,
    /// 涂胶 Z 下限（0.1mm）钳制统计（2026-12-24）。
    pub z_clamp: zclamp::ZClampFacts,
    /// 涂胶高度判定诊断（请求带 `trace` 时才有；`None` = 本次未采集）。
    pub glue_diag: Option<crate::postproc::pass1::glue_trace::GlueDiagDoc>,
    /// 无稀疏层这一趟的记录（开关关着为 `None`；旧字段兼容保留）。
    pub no_sparse_tower: Option<crate::postproc::compact_tower::CompactTowerRecord>,
    /// 统一擦料塔事务记录（压缩/非压缩碰撞、跳过无塔运动层、挪塔与复检）。
    pub tower_txn: Option<crate::postproc::tower_txn::TowerTxnRecord>,
    /// 压缩事务这一趟算好的模型俯视几何；报告页 `modelMap` 复用它，不再二次扫描。
    pub model_footprint: Option<crate::postproc::disk::collision::ModelFootprint>,
}

/// 出口事实集 —— **只搬运，不新算**。
///
/// 来源仓库这里有 11 个字段，其中 7 个是 GUI 详情面板专用。本项目没有那个面板，
/// **逐个写明搬去哪了**（删掉不写等于让下一个人以为它从来不存在）：
///
/// | 来源字段 | 现在在哪 |
/// |---|---|
/// | `glue_speed_mm_per_s` | 删。它是 `Toolhead.MaxSpeed / 60` 的纯派生值，`dump-ir` 的输出里有 `MaxSpeed`，除一下就是 |
/// | `machine_preset_name` | 移到 [`header_facts`]（`dump-ir --gcode <in>` 用它） |
/// | `process_preset_name` | 同上 |
/// | `slicer_ironing_enabled` | 同上 |
/// | `three_mf_file_name` | 同上 |
/// | `layer_index_len` | **删，且 `dump-ir` 也给不出**：它需要 pass1 的产物，而 `dump-ir` 不跑 pass1。它唯一的消费者是 GUI 的 `totalLayers` 在 `TotalLayerNumber == 0` 时的回退分支，CLI 没有这个展示面 |
///
/// 剩下这 4 个留着，因为它们是**这条链上才有的事实**，别处无法重算。
/// 本次后处理的 10 条动作事实 —— 报告里「本次后处理」那一组固定按这个顺序摆。
///
/// 每一项都可能是 `None`：表示这一趟没有这件事。报告端**字段不消失**，值用 `—` 占位。
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostprocActions {
    /// 0 本次是不是校准模式（报告里第一行，决定下面校准那些行有没有意义）
    pub is_calibration_mode: Option<bool>,
    /// 强制校准模式开没开（宿主偏好，内核不读；由归档那层补上）
    pub force_calibration_mode: Option<bool>,
    /// 屏蔽 AMS 退料（本次是否真的屏蔽了）
    pub suppress_ams_unload: Option<bool>,
    /// 2 收尾横移前抬到的高度（mm）
    pub end_stage_lift_mm: Option<f64>,
    /// 3 末尾收笔（`M18` 之前）
    pub end_stage_retract: Option<bool>,
    /// 4 开头收笔
    pub begin_stage_retract: Option<bool>,
    /// 5 跳过震动检测
    pub skip_vibration: Option<bool>,
    /// 6 直接校准不装料（仅 direct）
    pub direct_skip_load: Option<bool>,
    /// 7 直接校准跳过调平（仅 direct）
    pub direct_skip_bed_leveling: Option<bool>,
    /// 8 直接校准跳过退料（仅 direct，固定例外）
    pub direct_skip_unload: Option<bool>,
    /// 9 直接校准移除模型（仅 direct）
    pub direct_drop_model: Option<bool>,
    /// 校准块（`ZOffset+Precise`；无校准 = `None`）
    pub calibration_blocks: Option<String>,
    /// Z 轴校准停留时间（秒）
    pub z_calibration_dwell_sec: Option<i64>,
    /// XY 轴校准停留时间（秒）
    pub xy_calibration_dwell_sec: Option<i64>,
}

pub struct DetailFacts {
    /// 全量 IR 的**最终态**（12 步里被就地修改过）。
    pub ir: crate::ir::Ir,
    /// `WipingApplyResult.support_fallback`。
    pub support_fallback: bool,
    /// 同上：`WipingApplyResult.fallback_objects`。
    pub fallback_objects: Vec<String>,
    /// `ModeToCalibrationString(calibMode)`——**无条件**取一次（非动态模式下也有值）。
    pub calibration_mode: String,
}

/// 输入 G-code 头部刮取出来的 5 个事实（后 1 个要读盘，见 [`header_facts`]）。
///
/// 这些**只读输入、不碰 IR**，所以从管线里提出来单独成函数：`dump-ir --gcode <in>`
/// 复用它；管线在 parse 步取一次、搭 [`ProcessResult`] 出门（执行记录要），
/// 但不进 IR、不参与任何变换（来源仓库把它们塞进 `DetailFacts` 是因为 GUI 要）。
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderFacts {
    pub machine_preset_name: String,
    pub process_preset_name: String,
    pub slicer_ironing_enabled: bool,
    pub three_mf_file_name: String,
    /// **3MF 模型名**（`帕姆.3mf` → `帕姆`）—— `origin.txt` → `slice_info.config` →
    /// `_temp_1.config` 三级兜底，三级都没有 ⇒ `None`（执行记录里落 `null`，
    /// 报告页就只显示 G-code 名）。链路与形态见 [`crate::gcode::model_name`]。
    pub model_name: Option<String>,
    /// **切片器自己的擦料塔**（`; FEATURE: Prime tower`）—— 开关 / 层数 / 高度 /
    /// 耗材 / 俯视包围盒。
    ///
    /// 与上面几格不同，它不是"头部一行"刮出来的，要顺着全文找塔块；
    /// 但同在**开跑之前就能定**的那一类里，所以搭同一趟车出门。
    /// 见 [`crate::postproc::prime_tower`]。
    pub slicer_tower: crate::postproc::prime_tower::SlicerTowerFacts,
}

/// 头部刮取。`path` 有两处用途：`; filename_format` 推 3MF 名时的兜底，以及
/// [`crate::gcode::model_name`] 的三级兜底链。
///
/// ★ 这是本组里**唯一读盘的一格**（其余四格只读 `content`）：模型名躺在 G-code 旁边的
/// 三处旁证里，而它们只存在于切片器的临时目录 —— **必须在 G-code 还在那儿时取一次**，
/// 搬走之后就永远拿不到了（那时它是 `None`，不编名字）。判据里的 golden 输入不在
/// 临时目录里，所以那几条上这一格恒为 `None` —— 真实值由 `model_name.rs` 自己的判据咬。
pub fn header_facts(content: &[String], path: &str) -> HeaderFacts {
    HeaderFacts {
        machine_preset_name: crate::gcode::machine_preset_name(content),
        process_preset_name: crate::gcode::process_preset_name(content),
        slicer_ironing_enabled: crate::gcode::slicer_ironing_enabled(content),
        three_mf_file_name: crate::gcode::three_mf_file_name(content, path),
        model_name: crate::gcode::model_name(std::path::Path::new(path)),
        slicer_tower: crate::postproc::prime_tower::scan(content),
    }
}

/// 第 2 步的本体：读配置 + 机型名归一 + 未命中即报错。
///
/// **提成公开函数的唯一理由**：`dump-ir` / `check` 两个子命令必须看到与 `run`
/// **完全同一条**配置解析路径。让 CLI 自己再拼一遍 `load + normalize + 检查`
/// 就是造第二个真相源 —— 那种漂移的表现是「check 说没问题、run 却报错」。
pub fn config_ir(config_path: &Path, overrides: &[String]) -> Result<Ir, PostprocError> {
    let mut ir = config::load_with_overrides(config_path, overrides)?;
    let raw_machine = ir.machine.machine_type.clone();
    ir.machine.machine_type = crate::postproc::machine_dims::normalize_to_canonical(&raw_machine);
    if ir.machine.machine_type.is_empty() {
        // 收紧点（见模块文档差异 4）：来源在这里会带着空机型继续跑完。
        return Err(PostprocError::MissingMachine {
            path: format!(
                "{}（Machine.MachineType = {raw_machine:?} 不是已知机型）",
                config_path.display()
            ),
        });
    }
    // 第二道：别名认识 ≠ 尺寸表里有。两张表由同一批清单装出来、收录条件却不同
    // （别名无条件进，尺寸要 `[dimensions]` 那段），实测曾差出一台 `A2L`；
    // 而尺寸表未命中会安静地留下 0×0 的运动范围 ——
    // `check` 曾因此对一台 0×0 的机器说「配置可用」，真跑才在边界检查处失败、报错点离真因很远。
    if !crate::postproc::machine_dims::has_machine_dimensions(&ir.machine.machine_type) {
        return Err(PostprocError::MissingMachine {
            path: format!(
                "{}（Machine.MachineType = {raw_machine:?} 归一为 {:?}，但内置机型尺寸表里没有它 —— \
                 别名表认识这个名字、尺寸表却没有对应条目，属于内置数据不一致，请换一个机型）",
                config_path.display(),
                ir.machine.machine_type
            ),
        });
    }
    Ok(ir)
}

/// 第 3 步的本体：机型维度 + 禁区 + G-code 里自报的机型。
///
/// `raw_gcode = None`（`dump-ir` 不带输入时）⇒ `gcode_machine_type` 填 `"UNKNOWN"`，
/// 与「输入里检测不到机型」走**同一条**兜底，不新造第三种取值。
pub fn fill_machine_facts(ir: &mut Ir, raw_gcode: Option<&str>) {
    let machine_type = ir.machine.machine_type.clone();
    crate::postproc::machine_dims::fill_machine_dims_from_toml(&machine_type, ir);
    crate::postproc::machine_dims::populate_forbidden_zones(ir, &machine_type);
    ir.machine.gcode_machine_type = match raw_gcode {
        Some(raw) => crate::postproc::machine_dims::detect_machine_from_gcode(raw),
        None => String::new(),
    };
    if ir.machine.gcode_machine_type.is_empty() {
        ir.machine.gcode_machine_type = "UNKNOWN".to_string();
    }
}

/// 第 2 + 第 3 步 = `dump-ir` / `check` 眼里的「完整 IR」。
///
/// 到这一步为止的 IR 是**纯配置侧事实**（配置 + 默认值兜底 + 机型表）；
/// 再往后（校准检测 / 擦拭决策 / pass1 / pass2）就要吃输入 G-code 并改 IR，
/// 那些是 `run` 的事，`dump-ir` 刻意**不做** —— 否则它就等于跑一遍后处理。
pub fn resolve_ir(
    config_path: &Path,
    overrides: &[String],
    raw_gcode: Option<&str>,
) -> Result<Ir, PostprocError> {
    let mut ir = config_ir(config_path, overrides)?;
    fill_machine_facts(&mut ir, raw_gcode);
    Ok(ir)
}

/// 两遍扫描统计的合并视图（pass2 的塔警告并入 pass1 统计）。
pub struct Stats {
    pub pass1: crate::postproc::pass1::ProcessStats,
    pub tower_height: f64,
}

/// 12 步管线主体。每步失败立即返回（不允许 Warn 后继续）。
///
/// `cancel` 协作取消：**每步入口**一道 checkpoint（11 处）；**最后一道在 write 步入口**
/// ——开始落盘就写完，落盘后（含 printtime）不再响应取消。
pub fn process(
    request: ProcessRequest,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    process_with_cancel_interval(request, sink, cancel, DEFAULT_CANCEL_CHECK_INTERVAL)
}

/// 同 [`process`]，但 IR 由调用方给出（**钩子走这条**）、且擦料塔撞了可以停下来问人。
///
/// 漏斗只有一条：统一事务（`postproc::tower_txn`）在 pass1 之后一次完成
/// 调度 → 碰撞判定 → 询问/自动挪塔 → 同判据复检 → 应用。
pub fn process_with_ir(
    request: IrProcessRequest,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    process_with_ir_with_tower_txn(request, None, sink, cancel)
}

/// 统一擦料塔事务问句入口（单回调）。
pub fn process_with_ir_with_tower_txn(
    request: IrProcessRequest,
    ask: Option<&mut dyn crate::postproc::tower_txn::TowerTxnAsk>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    let calibration = request.calibration_modes();
    run(
        Job {
            gcode_path: request.gcode_path,
            output_path: request.output_path,
            ir_source: IrSource::Prebuilt(Box::new(request.ir)),
            compute_print_time: true,
            tower_txn_ask: ask,
            calibration,
            trace: request.trace,
        },
        sink,
        cancel,
        DEFAULT_CANCEL_CHECK_INTERVAL,
    )
}

/// 旧入口兼容：把原版 `TowerAsk` 适配到统一事务回调。
pub fn process_with_ir_with_tower_ask(
    request: IrProcessRequest,
    ask: Option<&mut dyn TowerAsk>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    process_with_ir_with_tower_asks(request, ask, None, sink, cancel)
}

/// 旧入口兼容：原版 `TowerAsk` 与无稀疏层 `CompactTowerAsk` 适配到统一事务单回调。
pub fn process_with_ir_with_tower_asks<'a>(
    request: IrProcessRequest,
    ask: Option<&'a mut dyn TowerAsk>,
    compact_ask: Option<&'a mut dyn crate::postproc::compact_tower::CompactTowerAsk>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    let mut adapter = DualLegacyAsk {
        tower: ask,
        compact: compact_ask,
        last_compact: false,
    };
    process_with_ir_with_tower_txn(request, Some(&mut adapter), sink, cancel)
}

/// 同 [`process_with_ir`]，但打印时间估算延后（这一趟不算）。
pub fn process_with_ir_deferred_print_time_with_tower_txn(
    request: IrProcessRequest,
    ask: Option<&mut dyn crate::postproc::tower_txn::TowerTxnAsk>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    let calibration = request.calibration_modes();
    run(
        Job {
            gcode_path: request.gcode_path,
            output_path: request.output_path,
            ir_source: IrSource::Prebuilt(Box::new(request.ir)),
            compute_print_time: false,
            tower_txn_ask: ask,
            calibration,
            trace: request.trace,
        },
        sink,
        cancel,
        DEFAULT_CANCEL_CHECK_INTERVAL,
    )
}

/// 旧入口兼容（延后打印时间 + 原版问句）。
pub fn process_with_ir_deferred_print_time_with_tower_ask(
    request: IrProcessRequest,
    ask: Option<&mut dyn TowerAsk>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    process_with_ir_deferred_print_time_with_tower_asks(request, ask, None, sink, cancel)
}

/// 旧入口兼容（延后打印时间 + 双问句）。
pub fn process_with_ir_deferred_print_time_with_tower_asks<'a>(
    request: IrProcessRequest,
    ask: Option<&'a mut dyn TowerAsk>,
    compact_ask: Option<&'a mut dyn crate::postproc::compact_tower::CompactTowerAsk>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<ProcessResult, PostprocError> {
    let mut adapter = DualLegacyAsk {
        tower: ask,
        compact: compact_ask,
        last_compact: false,
    };
    process_with_ir_deferred_print_time_with_tower_txn(request, Some(&mut adapter), sink, cancel)
}

/// 旧双问句回调 → 统一 `TowerTxnAsk` 适配器（只在旧入口使用）。
struct DualLegacyAsk<'a> {
    tower: Option<&'a mut dyn TowerAsk>,
    compact: Option<&'a mut dyn crate::postproc::compact_tower::CompactTowerAsk>,
    last_compact: bool,
}

fn map_tower_outcome(o: TowerAskOutcome) -> crate::postproc::tower_txn::TowerTxnAskOutcome {
    use crate::postproc::tower_txn::TowerTxnAskOutcome;
    match o {
        TowerAskOutcome::Moved(p) => TowerTxnAskOutcome::Moved(p),
        TowerAskOutcome::Declined => TowerTxnAskOutcome::Declined,
        TowerAskOutcome::Cancelled => TowerTxnAskOutcome::Cancelled,
        TowerAskOutcome::Failed { message } => TowerTxnAskOutcome::Failed { message },
    }
}

fn map_compact_outcome(
    o: crate::postproc::compact_tower::CompactTowerAskOutcome,
) -> crate::postproc::tower_txn::TowerTxnAskOutcome {
    use crate::postproc::compact_tower::CompactTowerAskOutcome as C;
    use crate::postproc::tower_txn::TowerTxnAskOutcome as T;
    match o {
        C::Moved(p) => T::Moved(p),
        C::Declined => T::Declined,
        C::TimedOut => T::TimedOut,
        C::Cancelled => T::Cancelled,
        C::Failed { message } => T::Failed { message },
    }
}

impl crate::postproc::tower_txn::TowerTxnAsk for DualLegacyAsk<'_> {
    fn ask(
        &mut self,
        record: &crate::postproc::tower_txn::TowerTxnRecord,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
        tower_height: f64,
    ) -> crate::postproc::tower_txn::TowerTxnAskOutcome {
        use crate::postproc::tower_txn::TowerTxnAskOutcome;
        let compression = record
            .collision
            .as_ref()
            .is_some_and(|c| c.mode == "compact");
        self.last_compact = compression;
        if compression {
            let Some(inner) = self.compact.as_deref_mut() else {
                return TowerTxnAskOutcome::Declined;
            };
            let facts = record
                .collision
                .as_ref()
                .and_then(|c| c.compact.clone())
                .unwrap_or_default();
            return map_compact_outcome(inner.ask(&facts, candidate, current));
        }
        let Some(inner) = self.tower.as_deref_mut() else {
            return TowerTxnAskOutcome::Declined;
        };
        let facts = record
            .collision
            .as_ref()
            .and_then(|c| c.legacy.clone())
            .unwrap_or_default();
        map_tower_outcome(inner.ask(&facts, candidate, current, tower_height))
    }

    fn verified(&mut self, after: Option<&crate::postproc::tower_txn::TowerTxnRecord>) {
        if self.last_compact {
            if let Some(inner) = self.compact.as_deref_mut() {
                let facts = after
                    .and_then(|r| r.collision.as_ref())
                    .and_then(|c| c.compact.as_ref());
                inner.verified(facts);
            }
        } else if let Some(inner) = self.tower.as_deref_mut() {
            let facts = after
                .and_then(|r| r.collision.as_ref())
                .and_then(|c| c.legacy.as_ref());
            inner.verified(facts);
        }
    }
}

/// 判据缝：显式指定 pass 循环内协作检查的节流间隔。
///
/// 存在理由（照搬来源的教训，不许删）：「取消停在循环内、而不是跑完在下一个步骤边界
/// 被截住」这条判据，用 100ms 时间窗去测一条墙钟可能只有几十毫秒的 pass，结果由
/// **机器速度**决定 ⇒ 判据确定性假红。判据传 `Duration::ZERO` ⇒ 每轮都真查 ⇒
/// 断言恢复成机器无关的确定性事实，且阈值一个字不用放宽。
///
/// **产品调用方（CLI）不得使用本函数**，走 [`process`] 即可。
pub fn process_with_cancel_interval(
    request: ProcessRequest,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
    cancel_check_interval: std::time::Duration,
) -> Result<ProcessResult, PostprocError> {
    run(
        Job {
            gcode_path: request.gcode_path,
            output_path: request.output_path,
            ir_source: IrSource::Config {
                path: request.config_path,
                overrides: request.overrides,
            },
            compute_print_time: true,
            tower_txn_ask: None,
            calibration: Vec::new(),
            trace: None,
        },
        sink,
        cancel,
        cancel_check_interval,
    )
}

/// 12 步管线的**唯一实现**。两张公开脸（[`process`] / [`process_with_ir`]）都归到这里，
/// 差别只在第 2 步的 IR 从哪来；其余 11 步一个字都不分叉 ——
/// 分叉了就等于有两条会各自漂移的产品路径。
fn run(
    job: Job<'_>,
    sink: &mut dyn ProgressSink,
    cancel: &CancelToken,
    cancel_check_interval: std::time::Duration,
) -> Result<ProcessResult, PostprocError> {
    let Job {
        gcode_path,
        output_path,
        ir_source,
        compute_print_time,
        tower_txn_ask,
        calibration: calib_modes,
        trace,
    } = job;

    /* 单值消费点（碰撞检测、涂胶边界、报告标题）用第一块校准；多块的真跑在
     * step 7 / step 10 里循环。列表为空 = 普通模型。 */
    let calib_mode = calib_modes
        .iter()
        .copied()
        .find(|m| *m != Mode::None)
        .unwrap_or(Mode::None);

    /*
     * 边缘带调试转储的落点（2026-11-16）：`MKP_EDGE_DEBUG=1` 时写到**这一趟产物旁边** ——
     * 转储属于某一次运行，跟 `_meta.json` 住同一个目录才是"顺手就能找到"，
     * 不该让人去桌面翻。`MKP_EDGE_DEBUG=<目录>` 仍然可以显式指定。
     */
    if std::env::var_os("MKP_EDGE_DEBUG").is_some() {
        crate::postproc::pass1::set_edge_dump_root(
            output_path
                .as_ref()
                .and_then(|p| p.parent())
                .map(std::path::Path::to_path_buf),
        );
    }
    /// 步骤边界检查点：命中即中止，只返回、不写部分输出
    /// （原地模式的原文件因此保证不动）。
    fn checkpoint(cancel: &CancelToken) -> Result<(), PostprocError> {
        if cancel.is_cancelled() {
            return Err(PostprocError::Cancelled {
                message: "用户已取消后处理".to_string(),
            });
        }
        Ok(())
    }

    let mut executed: Vec<Step> = Vec::new();
    let mut timer = StepTimer::new(sink);

    // ---- step 1: input —— 唯一一次读输入文件 + sha256 ----
    checkpoint(cancel)?;
    timer.begin(Step::Input, "正在读取文件...");
    executed.push(Step::Input);
    let raw = std::fs::read_to_string(&gcode_path).map_err(|e| PostprocError::Io {
        op: "read_gcode",
        source: e,
    })?;
    let input_sha256 = sha256_hex(raw.as_bytes());
    let mut content: Vec<String> = raw
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    /* 涂胶高度诊断采集：只在调用方明确带 `trace` 时开启（默认关闭，输出逐字节不变）。 */
    let trace_opts = trace;
    let _trace_guard = trace_opts
        .as_ref()
        .map(|opts| crate::postproc::pass1::glue_trace::start_capture(opts.clone(), &content));

    // ---- step 2: config —— 读 TOML（结构 = Ir）+ 覆盖项 + 机型归一 ----
    // 与来源的唯一结构性差异：这里**没有**预设读取、两层校验与 1,130 行映射。
    // 「缺键即错」由 serde（无 `#[serde(default)]`）承担，判据在 `config.rs`。
    checkpoint(cancel)?;
    executed.push(Step::Config);
    let mut ir = match ir_source {
        IrSource::Config { path, overrides } => {
            timer.begin(Step::Config, "正在加载配置...");
            config_ir(&path, &overrides)?
        }
        // 文案与 Config 分支**刻意不同**：这一步在这条路径上确实没有读任何文件，
        // 写成一样的「正在加载配置...」等于让进度条撒谎。
        IrSource::Prebuilt(ir) => {
            timer.begin(Step::Config, "配置已就绪（IR 由调用方给出）");
            *ir
        }
    };

    /* V6 粗略校准板「仅粗略 XY 校准（不测 Z）」：按 0.6mm 层高截断，
     * 删掉第 4~6 层模型/支撑运动，直接接回切片器原有结束段。
     * 放在 parse / support / pass1 之前，让后续所有步骤都只看到截断后的内容；
     * 切不出边界时报错，绝不静默把完整模型打出来。 */
    if ir.safety.v6_z_calibration == Some(false) {
        content = crate::postproc::calibration::truncate_v6_rough_after_z(
            &content,
            crate::postproc::calibration::V6_ROUGH_XY_ONLY_Z,
        )
        .ok_or_else(|| PostprocError::Calibration {
            message: "粗略校准（不测 Z）：找不到 0.6mm 之后的层边界或结束段，无法按层高截断"
                .to_string(),
        })?;
    }

    // ---- step 3: machine-detect —— 维度填充 + 禁区 ----
    checkpoint(cancel)?;
    timer.begin(Step::MachineDetect, "识别机型...");
    executed.push(Step::MachineDetect);
    let machine_type = ir.machine.machine_type.clone();
    fill_machine_facts(&mut ir, Some(&raw));

    // ---- step 4: parse —— 校准模式检测（与 step 5 的只读扫描并行）----
    checkpoint(cancel)?;
    timer.begin(Step::Parse, "解析 G-code...");
    executed.push(Step::Parse);

    // 头部 5 个事实：只读输入（其中模型名读 G-code 旁边的临时文件）、不碰 IR。登记完
    // 这一步就取，搭产物出门写进执行记录（`detail.slicer` 的三个键与顶层的 `modelName`）。
    let header = header_facts(&content, &gcode_path.display().to_string());

    // ---- step 4 ∥ step 5 的只读半段 —— 两个全文件扫描并行 ----
    // `decide_wiping`（support 步的只读半段）是一次全文件扫描；它和 parse 步的
    // 头部事实读取串行跑是白等。事件仍按编排顺序发（进度条顺序不变），
    // 并行的墙钟时间记在 parse 步上 —— support 步只剩 ApplyWipingDecision 那一笔，
    // 两步相加仍等于真实总耗时。
    //
    // preferred 的来源：来源仓库取 `preset.config.wiping.have_wiping_components`，
    // 而 `ir::build.rs:74` 是 `ir.wiping.preferred_mode = cfg.…have_wiping_components`
    // 的**纯恒等拷贝**（无归一化，Task 8 实测确认）⇒ 从 IR 取同一个值，
    // 而不是把 TOML 结构重新拉进来。钉住这条恒等的判据在
    // `tests/pipeline_wiping_source.rs`。
    let preferred = ir.wiping.preferred_mode.clone();
    /* 校准身份**不从 G-code 认**（2026-10-18）：`calib_mode` 是调用方传进来的。
    早先这里自己 `detect_mode(&content)` 扫 `;MKPCalibration …`，那条链已整条删除 ——
    G-code 里再不会有身份，扫也只会得到 `None`，那正是"钩子认对了、管线却当普通模型跑"
    的来路。擦料决策仍要扫正文，所以这一步照样和它并行。 */
    let decision = crate::postproc::support::decide_wiping(&preferred, calib_mode, &content);
    ir.safety.is_calibration_mode = calib_modes
        .iter()
        .any(|m| crate::postproc::calibration::is_any(*m));
    /* 无条件取一次校准模式串（只在 is_dynamic 分支里算 ⇒ 非动态模式下出口没有
     * 这个事实）。多块时按执行顺序拼成 `ZOffset+Precise`，报告那边直接当字符串用。 */
    let calibration_mode = calib_modes
        .iter()
        .copied()
        .filter(|m| crate::postproc::calibration::is_any(*m))
        .map(crate::postproc::calibration::mode_to_calibration_string)
        .collect::<Vec<_>>()
        .join("+");
    /* 第 7 步与第 10 步认档的回执（非校准件恒为空）。只承载事实，不参与任何判定。 */
    let mut calib_receipts: Vec<crate::postproc::calibration::CalibrationReceipt> = Vec::new();
    /* 多块盘才按对象分段取每块自己的盒子；单块保持整盘口径，输出与改动前逐字节一致。 */
    let plate_matches: Vec<crate::postproc::calib_models::PlateMatch> = if calib_modes.len() > 1 {
        crate::postproc::machine_dims::tables()
            .calibration_models()
            .map(|ps| crate::postproc::calib_models::detect_plates(&content, ps))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // ---- step 5: support —— ApplyWipingDecision ----
    checkpoint(cancel)?;
    timer.begin(Step::Support, "支撑面检测...");
    executed.push(Step::Support);
    let wiping_applied = crate::postproc::support::apply_wiping_decision(&mut ir, &decision);

    // ---- 明显越界先拦（碰撞判定等到 pass1 后与压缩塔调度一起做） ----
    checkpoint(cancel)?;
    crate::postproc::offset::check_xy_bounds_early(
        &content,
        &ir,
        crate::postproc::offset::EARLY_BOUNDARY_MARGIN_MM,
        crate::postproc::path_role::PathFact::model_stroke(),
    )?;

    // ---- step 7: calib-check —— 仅动态校准：BBox + 质心 + dry-run ----
    //
    // 这一步的 dry-run 结果会**带出去**（`CalibrationReceipt`）：认到哪一档、实测多大、
    // 容差多少。原来这些全在内核里被消费掉，执行记录只能记"校准模式: ZOffset"，
    // 于是"为什么这次用了加长版的基准"永远无法解释（2026-10-18 补的证据链）。
    checkpoint(cancel)?;
    /* 这一趟命中的校准档里有没有「中途插入」档（`insertBeforeZ` 非空：zoffset-ease /
     * zoffset-ease2 / xy-ease / xy-ring）—— 校准件擦料塔只对这一类生效。 */
    let mut mid_insert_calibration = false;
    if calib_modes
        .iter()
        .any(|m| crate::postproc::calibration::is_dynamic(*m, &ir))
    {
        timer.begin(Step::CalibCheck, "校准模型检测...");
        executed.push(Step::CalibCheck);
        for mode in calib_modes
            .iter()
            .copied()
            .filter(|m| crate::postproc::calibration::is_dynamic(*m, &ir))
        {
            let (bbox, centroid) = target_geometry(mode, &plate_matches, &content)?;
            let mode_str = crate::postproc::calibration::mode_to_calibration_string(mode);
            if crate::postproc::disk::calibration::insert_before_z_of(mode_str, bbox.as_ref())
                .is_some()
            {
                mid_insert_calibration = true;
            }
            let mut receipt = crate::postproc::calibration::CalibrationReceipt::default();
            crate::postproc::disk::generate_calibration_gcode_with_centroid_rec(
                mode_str,
                &machine_type,
                &ir,
                bbox.as_ref(),
                centroid,
                DEFAULT_Z_DWELL_SEC,
                DEFAULT_XY_DWELL_SEC,
                /* dry-run 只拿回执，装饰与落盘无关 */
                crate::postproc::disk::BlockOrnaments::FULL,
                Some(&mut receipt),
            )?;
            calib_receipts.push(receipt);
        }
    }
    /* 校准件擦料塔：中途插入的一次性校准档且开关开着时，这一趟按普通模型生成擦料塔
     * —— 置 `safety.calibration_tower`（pass2 据此走正常塔生成链路），并确保
     * `use_towers` 为真（统一擦料塔事务只在 `use_towers` 为真时跑碰撞判定 / 询问挪塔 /
     * 复检 / 应用；关着开关时不强行开塔）。 */
    if mid_insert_calibration && ir.prefs.calibration_tower_wipe_enabled {
        ir.tower.use_towers = true;
        ir.safety.calibration_tower = true;
    }

    // ---- step 8: pass1 ----
    checkpoint(cancel)?;
    timer.begin(Step::Pass1, "第一遍扫描：收集信息...");
    executed.push(Step::Pass1);
    let toml_machine = machine_type.clone();
    let mut p1_fwd = |pct: f64, msg: String| {
        timer.emit(ProgressEvent {
            step: Step::Pass1,
            fraction_in_step: Some((pct / 100.0).clamp(0.0, 1.0) as f32),
            message: msg,
        });
    };
    let mut p1 = crate::postproc::pass1::first_pass(
        &content,
        &mut ir,
        &toml_machine,
        &mut p1_fwd,
        cancel,
        cancel_check_interval,
    )?;
    let final_tower_height = p1.stats.max_z_height;
    let mut pass1_stats = p1.stats.clone();
    timer.set_phases(Step::Pass1, p1.phase_timings.clone());

    /* ---- 统一擦料塔事务：pass1 之后一次完成调度、碰撞判定、询问/挪塔与复检 ---- */
    checkpoint(cancel)?;
    timer.begin(Step::Collision, "碰撞检测...");
    executed.push(Step::Collision);
    let txn_ask = tower_txn_ask;
    let (compact_schedule, tower_txn, model_footprint) = if ir.debug.is_none() {
        let txn =
            crate::postproc::tower_txn::execute(&content, &mut p1.lines, &mut ir, txn_ask, cancel)?;
        timer.set_wait(Step::Collision, txn.wait_ms);
        (txn.schedule, txn.record, txn.model_footprint)
    } else {
        (None, None, None)
    };
    let no_sparse_tower = tower_txn.as_ref().and_then(|r| r.to_compact_record());

    // ---- step 9: pass2（消耗式吃 Pass1Output）----
    checkpoint(cancel)?;
    timer.begin(Step::Pass2, "第二遍扫描：应用修改...");
    executed.push(Step::Pass2);
    let mut p2_fwd = |pct: f64, msg: String| {
        timer.emit(ProgressEvent {
            step: Step::Pass2,
            fraction_in_step: Some((pct / 100.0).clamp(0.0, 1.0) as f32),
            message: msg,
        });
    };
    let mut pass2_stats = crate::postproc::pass1::ProcessStats::default();
    /* 无稀疏层：斜肋/护套外扩与塔框都按压缩塔顶算；关闭开关 / 门控跳过时仍用原始高度。 */
    let effective_tower_height = compact_schedule
        .as_ref()
        .map(|s| s.final_top_z)
        .unwrap_or(final_tower_height);
    let p2 = crate::postproc::pass2::second_pass_with_schedule(
        p1,
        &mut ir,
        effective_tower_height,
        &toml_machine,
        &mut p2_fwd,
        &mut pass2_stats,
        cancel,
        cancel_check_interval,
        compact_schedule.as_ref(),
    )?;
    let tower_height = p2.tower_height;
    /* 带塔校准件（EASE 一次性）收笔后的塔上擦嘴段与塔片同一套定位偏移：塔框按 pass2
     * 同一口径算（无稀疏层时按压缩塔顶；校准模式不走压缩，等价最终件高）。 */
    let tower_bbox = crate::postproc::tower::calculate_tower_bbox(
        &ir.wiping.outer_structure,
        ir.sheath.base_expand,
        ir.rib.extra_length,
        ir.rib.width,
        effective_tower_height,
        ir.machine.nozzle_diameter,
        ir.machine.first_layer_height,
    );
    let mut out_lines = OutLines::from_slicer(p2.lines);

    /* 塔片比喷嘴允许的层高还厚：塔片按本层 Z 增量打，正常切片不会出现
    （模型层本身就比上限厚才会），所以这条是**兜底闸**，报的是一件事：
    那几层之间会留缝。只在真有这回事时才出门。 */
    if !pass2_stats.tower_layer_height_warnings.is_empty() {
        let count = pass2_stats.tower_layer_height_warnings.len().to_string();
        let worst = pass2_stats
            .tower_layer_height_warnings
            .iter()
            .fold(0.0_f64, |acc, w| acc.max(w.layer_height));
        let max_lh = pass2_stats.tower_layer_height_warnings[0].max_lh;
        ir.warnings.push(MessageRef::new(
            "postproc.tower_layer_height",
            &[
                ("count", &count),
                ("max", &format!("{max_lh:.2}")),
                ("worst", &format!("{worst:.2}")),
            ],
        ));
    }

    // ---- step 10: calibration —— 校准插入（内存行序列）----
    checkpoint(cancel)?;
    if calib_modes
        .iter()
        .any(|m| crate::postproc::calibration::is_any(*m))
    {
        timer.begin(Step::Calibration, "校准 G-code 插入...");
        executed.push(Step::Calibration);
        let mut targets: Vec<crate::postproc::calibration::CalibrationTarget> = Vec::new();
        for mode in calib_modes
            .iter()
            .copied()
            .filter(|m| crate::postproc::calibration::is_any(*m))
        {
            let (bbox, centroid) = if crate::postproc::calibration::is_dynamic(mode, &ir) {
                target_geometry(mode, &plate_matches, &content)?
            } else {
                (None, crate::postproc::disk::CentroidResult::default())
            };
            targets.push(crate::postproc::calibration::CalibrationTarget {
                mode,
                bbox,
                centroid,
            });
        }
        /* 停留秒数读**用户设置**（2026-10-17 之前这里是写死的两个常量，
        于是设置页那两格"改了也不生效"）。量程已在 `PrefsIr` 那层夹过。
        先取出来再传：`&mut ir` 已经借出去了，表达式里不能再读它的字段。 */
        let (z_dwell, xy_dwell) = (
            ir.prefs.z_calibration_dwell_sec,
            ir.prefs.xy_calibration_dwell_sec,
        );
        let (lines, receipts) = crate::postproc::calibration::insert_calibration_blocks_tracked(
            out_lines,
            &targets,
            &mut ir,
            z_dwell,
            xy_dwell,
            Some(tower_bbox),
        )?;
        out_lines = lines;
        /* 第 7 步没跑（静态校准）时这里才拿得到回执；两边都有就以后者为准（同一次认档）。 */
        if !receipts.is_empty() {
            calib_receipts = receipts;
        }
    }

    /* 调试模式：把前面那套结果整段换成「只跑动作」的骨架。
     *
     * 动作块不依赖 pass1/pass2 的任何产出（它只用等待位/动作位/速度），所以这里
     * 直接替换 `out_lines`；写盘、MKP 标记收尾、sha 与正常那一趟共用同一条路。
     * 代价是白跑了一遍后处理 —— 换来的是零分叉，不会出现两套写盘逻辑。 */
    if let Some(dbg) = ir.debug.clone() {
        /* 驻点必须落在可打印区里（两端各留 10 mm）：那条虚拟挤出在它外面 0.1 mm，
         * 贴着边缘就会落到床外，整盘又被切片器判「路径在床外」。 */
        debug::check_anchor(&content, &ir, &dbg)?;
        tracing::info!(
            machine = machine_type.as_str(),
            wait = dbg.wait_x,
            wait_y = dbg.wait_y,
            mount = dbg.mount_x,
            unmount = dbg.unmount_x,
            speed = dbg.speed,
            test_mount = dbg.test_mount,
            test_unmount = dbg.test_unmount,
            "调试模式：生成动作测试产物"
        );
        out_lines = OutLines::from_slicer(debug::build_debug_gcode(&content, &dbg));
    }

    /* 本次是不是「直接校准」—— 报告事实与退料段的固定例外都读它。 */
    let is_direct_calibrate =
        ir.safety.calibration_execution_mode == crate::ir::CALIBRATION_EXEC_DIRECT_CALIBRATE;

    // ---- step 11: write —— 三个 hooks + .part + rename ----
    // 最后一道取消检查点：此后开始落盘，写就写完。
    checkpoint(cancel)?;
    timer.begin(Step::Write, "正在写入文件...");
    executed.push(Step::Write);
    /* 这三处以前各读一个 `DEFAULT_*` 常量 —— 也就是"设置页那几档从来没被读过"。
    现在全部走 `ir.prefs`（`runtime::postproc_prefs::apply_to_ir` 是唯一写入点）。 */

    /* 调试产物自带归零与动作，这三个钩子一律不跑：
     * 再插一次收笔块 / 涂胶 / 跳过震动，都会往调试产物里塞它不需要的东西。 */
    if ir.debug.is_none() {
        out_lines = hooks::apply_begin_stage_retract_tracked(
            out_lines,
            &ir,
            ir.prefs.begin_stage_retract_enabled,
            ir.prefs.begin_stage_retract_z_lift_mm,
        );
        out_lines = hooks::apply_skip_vibration_calibration_tracked(
            out_lines,
            ir.prefs.skip_vibration_calibration,
        );
        /* 热床预涂胶：钩子那个空壳换成真实现（`bed_glue.rs`，2026-10-17 从原口径移植） */
        out_lines = bed_glue::apply_bed_glue_tracked(out_lines, &ir, calib_mode);
        /* 收尾再收一次笔：复用开头那张机型表，只横向走到笔架，不归零也不碰 Z。
         * 抬 Z 在收尾第一条横移之前；收笔块在最后一条 `M18` 之前。 */
        out_lines = hooks::apply_end_stage_retract_tracked(
            out_lines,
            &ir,
            ir.prefs.end_stage_retract_enabled,
        );
        /* 屏蔽 AMS 收尾退料：放在最后 —— 校准块（step 10 已插）与涂胶块都可能落在它前面，
         * 这一步只按标记删收尾那一段，与前面几位互不影响。
         *
         * ★ 直接校准是固定例外：那一趟不打模型，校准块挪到退料段之后，退料段就落到了
         *   开头，里面的 `X181` 切料位还会碰笔。所以无论开关怎么设都整段不写；
         *   正常打印完全按 `SuppressAmsUnload` 走，一个字节都不多动。 */
        out_lines = hooks::apply_ams_end_unload_tracked(
            out_lines,
            ir.prefs.suppress_ams_unload || is_direct_calibrate,
            hooks::retract_machine_type(&ir),
        );
    }

    // 涂胶 Z 下限保护（2026-12-24）：只处理 Generated（校准块/预涂胶等）与
    // `;MKP_BEGIN paint` 普通涂胶块里的 Z；切片器模型打印行一律不碰。
    // 放在 finalize 之前：收尾统计与落盘行一致，钳制日志/事实随结果出门。
    let (mut out_lines, z_clamp) = crate::pipeline::zclamp::apply_z_floor(out_lines);

    // MKP 标记协议 v1 收尾：ev 按落盘行序重编号 + 文件头 ;MKP_INFO + 文件尾 ;MKP_STATS，
    // 同时把层数声明改成与成品内容一致。
    // 必须是最后一道行变换 —— STATS 数的就是落盘的那份，STATS_MATCH 靠这个成立。
    let (finalized_out, finalized) =
        crate::postproc::marks::finalize_tracked(out_lines, &machine_type)?;
    if finalized.header_added {
        ir.warnings.push(MessageRef::new(
            "postproc.header_layer_declared",
            &[("layers", &finalized.layers.to_string())],
        ));
    }
    /*
     * **只在会踩到缺陷的那一侧才提醒**（2026-11-08 作者：「如果他能识别到的话，你就智能一点，
     * 它没有这个错误，你就不用显示警告……如果不能识别到，你就只能按版本分」）。
     *
     * 判据 = 切片器版本：**2.7.1 起**那一侧后处理完只回填 `moves` / `lines_ends`，
     * 漏了 `spiral_vase_layers` ⇒ 预览 / 打印沿用旧层表；2.6.0 及更早**没有这段刷新逻辑**，
     * 按切片时那份层表画本来就自洽 ⇒ 不打扰用户。
     *
     * 文件本身照旧一律压平 `; has_scarf_joint_seam = 0`（`marks::finalize` 那一步）：
     * 那是"以后任何版本重新打开都正确"的修法，与这一句提示是两件事。
     */
    if finalized.scarf_flattened && scarf_viewer_is_affected(&pass1_stats.slicer_version) {
        ir.warnings
            .push(MessageRef::new("postproc.scarf_joint_seam", &[]));
    }
    // 报告与文件必须说同一个层数：采集侧改过声明，统计也跟着实测值走。
    pass1_stats.total_layer_number = finalized.layers;
    out_lines = finalized_out;

    // 写盘前硬闸：成品一旦在收尾下潜就整批失败，原文件与 .part 都不碰。
    check_final_tail_no_dive(&out_lines)?;

    /* 诊断：结尾把文件头 `;SupportEase` 注释插到最前面（纯注释，独立命名空间），
     * 然后按移动注释回填最终输出行号。开关关闭时这里什么都不动。 */
    let mut glue_diag = None;
    if let Some(opts) = trace_opts.as_ref() {
        if opts.embed_diag {
            let header2 = format!(
                ";SupportEase record={} input_sha256={} param_snapshot={} schema={}",
                opts.record_id,
                input_sha256,
                opts.param_snapshot_id.as_deref().unwrap_or("-"),
                crate::postproc::pass1::glue_trace::SCHEMA_VERSION
            );
            let header1 = format!(
                ";SupportEase kernel={} commit={} snapshot={}",
                opts.kernel_version, opts.kernel_commit, opts.kernel_snapshot_id
            );
            out_lines.insert_generated(0, header2);
            out_lines.insert_generated(0, header1);
        }
        if let Some(mut doc) = crate::postproc::pass1::glue_trace::finish_capture(&input_sha256) {
            crate::postproc::pass1::glue_trace::map_output_lines(&mut doc, out_lines.lines());
            glue_diag = Some(doc);
        }
    }

    let final_output_path = match &output_path {
        Some(p) if p != &gcode_path => p.clone(),
        _ => gcode_path.clone(),
    };
    /* 耗材用量要在落盘行上统计（塔区段是新写进去的）：调试 / 校准那一趟不记，
       普通成功趟头部没有总耗材行时也是 `None`。 */
    let filament = if ir.debug.is_none() && !ir.safety.is_calibration_mode {
        crate::postproc::filament_usage::compute(&content, out_lines.lines())
    } else {
        None
    };
    // **一次 join，两处共用**（写盘 + printtime）：旧实现写盘 join 一次、
    // printtime 又 `out_lines.join("\n")` 一次 —— 26MB 的拼接做了两遍。
    // 先 join 再放掉行序列，峰值内存也低一档。
    let mut out_text = out_lines.lines().join("\n");
    out_text.push('\n');
    drop(out_lines);

    // ---- step 12: printtime —— 不是 transform，只填字段；**与写盘并行** ----
    // 两者都只读同一份成品文本：写盘是 IO/内存、估算吃 CPU，重叠省下 min(两者)。
    // 事件仍按编排顺序发（执行过的步骤必须发事件：来源这一步以前只 push 不 emit
    // ⇒ 最后一帧永远停在「写入文件」，完成后看起来像卡死）。写盘失败照旧返回错误
    // —— 代价只是这次估算白算了一遍（没有落盘副作用）。
    let print_time = if compute_print_time {
        timer.begin(Step::PrintTime, "打印时间估算...");
        executed.push(Step::PrintTime);
        let print_opts = crate::postproc::printtime::Options {
            compute_delta: true,
            startup_overhead_seconds: 240.0,
        };
        let (write_result, estimated) = std::thread::scope(|s| {
            let estimating =
                s.spawn(|| crate::postproc::printtime::estimate(&out_text, &print_opts));
            let writing = write_text_atomic(&final_output_path, &out_text);
            (writing, estimating.join().expect("printtime 不 panic"))
        });
        write_result?;
        Some(estimated)
    } else {
        // 延后：这一趟只写盘（估算交给常驻进程）。**输出与上面那条分支逐字节相同**，
        // 差别只是账本里没有 `PrintTime` 这一步。
        write_text_atomic(&final_output_path, &out_text)?;
        None
    };

    let step_timings = timer.finish();
    /* 10 条动作事实：只记「本次生效的设置 + 条件」，不另开通道统计行数。
     * 收尾抬升只在收笔开关开着时真的写进 G-code，所以同源取这一档。 */
    let actions = PostprocActions {
        is_calibration_mode: Some(ir.safety.is_calibration_mode),
        force_calibration_mode: None,
        suppress_ams_unload: Some(ir.prefs.suppress_ams_unload || is_direct_calibrate),
        end_stage_lift_mm: ir
            .prefs
            .end_stage_retract_enabled
            .then(|| crate::postproc::disk::calibration::calibration_safe_z(&ir)),
        end_stage_retract: Some(ir.prefs.end_stage_retract_enabled),
        begin_stage_retract: Some(ir.prefs.begin_stage_retract_enabled),
        skip_vibration: Some(ir.prefs.skip_vibration_calibration),
        direct_skip_load: is_direct_calibrate.then_some(ir.prefs.direct_skip_load),
        direct_skip_bed_leveling: is_direct_calibrate.then_some(ir.prefs.direct_skip_bed_leveling),
        direct_skip_unload: is_direct_calibrate.then_some(true),
        direct_drop_model: is_direct_calibrate.then_some(true),
        calibration_blocks: (!calibration_mode.is_empty()).then(|| calibration_mode.clone()),
        z_calibration_dwell_sec: ir
            .safety
            .is_calibration_mode
            .then_some(ir.prefs.z_calibration_dwell_sec),
        xy_calibration_dwell_sec: ir
            .safety
            .is_calibration_mode
            .then_some(ir.prefs.xy_calibration_dwell_sec),
    };
    Ok(ProcessResult {
        output_path: final_output_path,
        stats: Stats {
            pass1: merge_stats(pass1_stats, pass2_stats),
            tower_height,
        },
        print_time,
        warnings: ir.warnings.clone(),
        debug: ir.debug.clone(),
        filament,
        executed_steps: executed,
        step_timings,
        input_sha256,
        detail_facts: DetailFacts {
            ir,
            support_fallback: wiping_applied.support_fallback,
            fallback_objects: wiping_applied.fallback_objects,
            calibration_mode: calibration_mode.to_string(),
        },
        actions,
        header_facts: header,
        calibration_receipt: calib_receipts,
        z_clamp,
        glue_diag,
        no_sparse_tower,
        tower_txn,
        model_footprint,
    })
}

/// 一块校准用哪份几何：多块盘优先用它自己的分段盒子，认不出来才退回整盘口径。
///
/// 整盘合并盒子喂给两块中的任何一块都会让形变检测（`E_CAL_MISMATCH_002`）误报 ——
/// 两块板叠在一起的外形对不上任何一档。
///
/// 退回口径量的是**模型包围盒/质心**（排除 `FEATURE: Support*` 的挤出）：校准图案
/// 要跟着模型走，不能随切片器生成的支撑漂移（旧校准板没有支撑特征，结果与整盘同值）。
fn target_geometry(
    mode: Mode,
    plates: &[crate::postproc::calib_models::PlateMatch],
    content: &[String],
) -> Result<
    (
        Option<crate::postproc::disk::BBox>,
        crate::postproc::disk::CentroidResult,
    ),
    PostprocError,
> {
    if let Some(p) = plates.iter().find(|p| p.mode == mode) {
        return Ok((Some(p.bbox), p.centroid));
    }
    Ok((
        Some(crate::postproc::disk::compute_model_bbox(content)?),
        centroid_of(content),
    ))
}

fn centroid_of(content: &[String]) -> crate::postproc::disk::CentroidResult {
    match crate::postproc::disk::compute_model_extrusion_centroid(content) {
        Ok((cx, cy)) => crate::postproc::disk::CentroidResult {
            centroid_x: cx,
            centroid_y: cy,
            valid: true,
        },
        Err(_) => crate::postproc::disk::CentroidResult::default(),
    }
}

/// 逐步计时的收集器：包住调用方给的 sink，记录每步入点时刻与该步最后一条消息。
///
/// 为什么不手写「一对 `Instant::now()` + 一个 push」：12 步里有 3 步是条件执行的
/// （calib-check / calibration / calibration 的分支），手写的结算点早晚会在某个
/// 分支上漏一笔；包一层之后，结算点只有两处 —— 下一次 [`Self::begin`] 与出口的
/// [`Self::finish`]。
///
/// 事件语义**一个字不改**：`begin` 发的事件与旧 `emit` 逐字段相同，步内进度事件
/// 原样转发（只是顺手记下消息），`ProgressEvent` 依旧不带全局百分比。
struct StepTimer<'a> {
    sink: &'a mut dyn ProgressSink,
    timings: Vec<StepTiming>,
    /// 当前步：`(步骤, 入点时刻, 该步最后一条消息)`。
    current: Option<(Step, std::time::Instant, String)>,
    /// 各步由内核上报的子阶段耗时（如 pass1 的接触区索引/主扫描）。
    phases: std::collections::HashMap<Step, Vec<StepPhaseTiming>>,
    /// 各步等待用户作答的耗时（避让检查的挪塔提问等）。
    waits: std::collections::HashMap<Step, u64>,
}

impl<'a> StepTimer<'a> {
    fn new(sink: &'a mut dyn ProgressSink) -> Self {
        Self {
            sink,
            // 步骤数上界 = STEPS.len()，账本一次分配到位
            timings: Vec::with_capacity(STEPS.len()),
            current: None,
            phases: std::collections::HashMap::new(),
            waits: std::collections::HashMap::new(),
        }
    }

    /// 进入一步：结算上一步 → 发入口事件 → 开始计时。
    fn begin(&mut self, step: Step, message: &str) {
        self.settle();
        self.sink.emit(ProgressEvent {
            step,
            fraction_in_step: None,
            message: message.to_string(),
        });
        self.current = Some((step, std::time::Instant::now(), message.to_string()));
    }

    /// 给当前步挂上子阶段耗时（在内核子步骤完成、下一步 `begin` 之前调用）。
    fn set_phases(&mut self, step: Step, phases: Vec<StepPhaseTiming>) {
        if !phases.is_empty() {
            self.phases.insert(step, phases);
        }
    }

    /// 记录当前步里等用户作答的时长（毫秒）；0 也记，表示这一步问过但没等。
    fn set_wait(&mut self, step: Step, wait_ms: u64) {
        self.waits.insert(step, wait_ms);
    }

    /// 结算当前步。幂等：`current` 取走之后再调不会重复记账。
    fn settle(&mut self) {
        if let Some((step, started, message)) = self.current.take() {
            self.timings.push(StepTiming {
                step,
                elapsed_ms: started.elapsed().as_millis() as u64,
                message,
                phases: self.phases.remove(&step).unwrap_or_default(),
                wait_ms: self.waits.remove(&step),
            });
        }
    }

    /// 收尾：结算最后一步，交出账本。
    fn finish(mut self) -> Vec<StepTiming> {
        self.settle();
        self.timings
    }
}

impl ProgressSink for StepTimer<'_> {
    fn emit(&mut self, event: ProgressEvent) {
        if let Some((step, _, message)) = self.current.as_mut()
            && *step == event.step
        {
            // 覆盖而不是拼接：口径 = 「该步最后一条消息」（原口径 meta 同款）
            message.clear();
            message.push_str(&event.message);
        }
        self.sink.emit(event);
    }
}

/// 写盘前硬闸：两道检测，命中都在写 `.part` 之前拒绝整批。
///
/// 闸 A（`E_GCODE_FINAL_DIVE_001`）：只在**切片器原始行**里找收尾锚点（收尾段
/// 第一条纯 Z 抬升），锚点之后任何切片器原始行低于锚点即失败；后处理插入的
/// 校准块 / 收笔块 / 抬 Z 行不参与锚点与 Z 比较（校准块内部本来就有低位动作）。
///
/// 闸 B（`E_GCODE_FINAL_DIVE_002`）：以成品里**最后一条** `TailRaise`（校准块
/// 收尾抬到 Z100、低模型收尾补的抬 Z）为锚，其后到文件末尾（不限来源）任何一行
/// 低于该高度即失败。校准块内部低位动作位于锚点之前，不参与判定。
///
/// 两道都报成品里的 1-based 行号。
fn check_final_tail_no_dive(out: &OutLines) -> Result<(), PostprocError> {
    check_slicer_tail_no_dive(out.lines(), out.meta())?;
    check_owned_tail_no_dive(out.lines(), out.meta())
}

/// 闸 A：切片器原始收尾里不许抬 Z 之后再下潜。
///
/// 锚点查找与 Z 推进都只看 `LineMeta::Slicer` 行；命中行号仍是成品里那一行的
/// 1-based 下标（成品里夹着的生成行把行号顶开也照实报）。
fn check_slicer_tail_no_dive(lines: &[String], meta: &[LineMeta]) -> Result<(), PostprocError> {
    let mut start_idx: Option<usize> = None;
    for (idx, line) in lines.iter().enumerate() {
        if !meta[idx].is_slicer() {
            continue;
        }
        if line.contains("MACHINE_END_GCODE_START") {
            start_idx = Some(idx);
            break;
        }
        if start_idx.is_none()
            && line.contains(crate::gcode::MARKER_FILAMENT_END)
            && !line.contains('=')
        {
            start_idx = Some(idx);
        }
    }
    let Some(start_idx) = start_idx else {
        return Ok(());
    };

    let mut anchor_idx: Option<usize> = None;
    let mut anchor_z: Option<f64> = None;
    for idx in start_idx..lines.len() {
        if !meta[idx].is_slicer() {
            continue;
        }
        if hooks::is_pure_z_lift(&lines[idx])
            && let Some(z) = hooks::pure_z_lift_z(&lines[idx])
        {
            anchor_idx = Some(idx);
            anchor_z = Some(z);
            break;
        }
    }
    let (Some(anchor_idx), Some(anchor_z)) = (anchor_idx, anchor_z) else {
        return Ok(());
    };

    let mut absolute = lines[..anchor_idx]
        .iter()
        .zip(meta[..anchor_idx].iter())
        .fold(true, |mut abs, (line, tag)| {
            if !tag.is_slicer() {
                return abs;
            }
            match parse_g_code(line).0.as_str() {
                "G90" => abs = true,
                "G91" => abs = false,
                _ => {}
            }
            abs
        });
    let mut current_z = anchor_z;
    for idx in anchor_idx + 1..lines.len() {
        if !meta[idx].is_slicer() {
            continue;
        }
        let (code, params) = parse_g_code(&lines[idx]);
        match code.as_str() {
            "G90" => {
                absolute = true;
                continue;
            }
            "G91" => {
                absolute = false;
                continue;
            }
            _ => {}
        }
        if !is_motion_command(&code) {
            continue;
        }
        let Some(z) = params.get("Z") else {
            continue;
        };
        current_z = if absolute { *z } else { current_z + *z };
        if current_z < anchor_z - 1e-6 {
            return Err(PostprocError::FinalDive {
                anchor_z,
                actual_z: current_z,
                line_no: idx + 1,
            });
        }
    }
    Ok(())
}

/// 闸 B：我们自己的收尾安全抬高之后到文件末尾不许再下潜。
///
/// 锚点 = 最后一条 `TailRaise`；之后扫描全部行（含切片器行与生成行），相对模式
/// 按 `G91` 累加。没有 `TailRaise` 时闸 B 不生效（高模型切片器抬升已够高、收尾
/// hook 不补抬，走各自的原始收尾）。
fn check_owned_tail_no_dive(lines: &[String], meta: &[LineMeta]) -> Result<(), PostprocError> {
    let Some((anchor_idx, anchor_z)) =
        meta.iter()
            .enumerate()
            .rev()
            .find_map(|(idx, tag)| match tag {
                LineMeta::TailRaise { z } => Some((idx, *z)),
                _ => None,
            })
    else {
        return Ok(());
    };
    let mut absolute = lines[..anchor_idx].iter().fold(true, |mut abs, line| {
        match parse_g_code(line).0.as_str() {
            "G90" => abs = true,
            "G91" => abs = false,
            _ => {}
        }
        abs
    });
    let mut current_z = anchor_z;
    for (offset, line) in lines[anchor_idx + 1..].iter().enumerate() {
        let (code, params) = parse_g_code(line);
        match code.as_str() {
            "G90" => {
                absolute = true;
                continue;
            }
            "G91" => {
                absolute = false;
                continue;
            }
            _ => {}
        }
        if !is_motion_command(&code) {
            continue;
        }
        let Some(z) = params.get("Z") else {
            continue;
        };
        current_z = if absolute { *z } else { current_z + *z };
        if current_z < anchor_z - 1e-6 {
            return Err(PostprocError::FinalDiveAfterOwnTail {
                anchor_z,
                actual_z: current_z,
                line_no: anchor_idx + 2 + offset,
            });
        }
    }
    Ok(())
}

/// `<out>.part` → rename 原子替换；rename 失败回退复制。
///
/// 接**成品文本**而不是行序列：`join` 由调用方做一次（write 与 printtime 共用
/// 同一份），这里不再自己拼 —— 旧签名每调一次就多一次 26MB 的拷贝。
///
/// **写盘豁免**（`clippy::disallowed_methods`）：禁列禁 `fs::write` 的理由是
/// "会截断目标文件、崩溃时留半个文件"。这里写的是 **`.part` 临时文件**，
/// 目标文件直到 rename 那一刻都没被碰过 —— 正是禁列想要的那个模式，
/// 只是它自己就是实现，没法再转调别人。
///
/// **退役条件**：Task 19 统一写盘入口落地、且内核能用上那个入口时，改成转调它。
#[allow(clippy::disallowed_methods)]
fn write_text_atomic(path: &Path, text: &str) -> Result<(), PostprocError> {
    let part_path = {
        let mut p = path.as_os_str().to_os_string();
        p.push(".part");
        PathBuf::from(p)
    };
    std::fs::write(&part_path, text).map_err(|e| PostprocError::Io {
        op: "write_part",
        source: e,
    })?;
    if std::fs::rename(&part_path, path).is_err() {
        std::fs::copy(&part_path, path).map_err(|e| PostprocError::Io {
            op: "rename_fallback_copy",
            source: e,
        })?;
        let _ = std::fs::remove_file(&part_path);
    }
    Ok(())
}

/// pass2 统计并入（塔层高警告是 pass2 产物）。
fn merge_stats(
    mut p1: crate::postproc::pass1::ProcessStats,
    p2: crate::postproc::pass1::ProcessStats,
) -> crate::postproc::pass1::ProcessStats {
    p1.tower_layer_height_warnings = p2.tower_layer_height_warnings;
    p1
}

/// 十六进制小写。
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 内容的 sha256（小写十六进制）。
///
/// **公开的理由**：`ProcessResult.input_sha256` 就是这么算的，而应用层要给
/// 历史档案里的产物算同一种指纹（`gcode_history/*_meta.json` 的 `outputSha256`）。
/// 让应用层自己引一遍 `sha2` + 自己写一遍 hex，就是同一个算法在两处实现 ——
/// 而"两处算出来不一样"这种漂移是静默的（两个 64 位十六进制串谁也不会去比）。
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// 步骤有序子序列断言（钉顺序与必含，不绑总长度）。
pub fn assert_step_order(executed: &[Step]) {
    let mut expected_idx = 0;
    for step in executed {
        while expected_idx < STEPS.len() && STEPS[expected_idx] != *step {
            expected_idx += 1;
        }
        assert!(
            expected_idx < STEPS.len(),
            "步骤 {step:?} 不在 12 步序中或顺序违规（executed={executed:?}）"
        );
    }
    // 必含（非条件步）
    for required in [
        Step::Input,
        Step::Config,
        Step::Pass1,
        Step::Pass2,
        Step::Write,
    ] {
        assert!(
            executed.contains(&required),
            "必含步骤 {required:?} 缺失（executed={executed:?}）"
        );
    }
}
/// 斜拼接缝那个缺陷从哪一版开始（Bambu Studio）：**2.7.1 起**那一侧的后处理回填
/// （`BackgroundSlicingProcess.cpp`）只搬 `moves` / `lines_ends`，漏了 `spiral_vase_layers`。
const SCARF_STALE_LAYER_SINCE: (u32, u32, u32) = (2, 7, 1);

/// 这个切片器版本会不会踩到「后处理完不刷新层表」（斜拼接缝那一条）。
///
/// 缺陷不在我们改的文件里，在读文件的那一侧 —— 我们看不见对方的代码，但**看得见它自报的
/// 版本**（头里 `; BambuStudio 02.08.02.60`，pass1 已摘成 `stats.slicer_version`）。
///
/// - 认得出且 `< 2.7.1` ⇒ 那一侧没有这段刷新逻辑，预览按切片时那份层表画本来就自洽 ⇒ 不提醒；
/// - 认得出且 `>= 2.7.1` ⇒ 会错层 / 被切半截 ⇒ 提醒；
/// - **认不出**（老文件没写版本 / 写法不认得）⇒ 仍然提醒：宁可多一句话，
///   也不要让人把可能残缺的件打到机器上。
fn scarf_viewer_is_affected(slicer_version: &str) -> bool {
    match version_triple(slicer_version) {
        Some(v) => v >= SCARF_STALE_LAYER_SINCE,
        None => true,
    }
}

/// 从 `"BambuStudio 02.08.02.60"` 取 `(2, 8, 2)`；认不出就是 `None`（兜不兜由调用方定）。
fn version_triple(raw: &str) -> Option<(u32, u32, u32)> {
    let token = raw.split_whitespace().last()?;
    let mut parts = token.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    /* 第三段缺省按 0（`2.7` 这种写法）：只会让判据更保守地"算旧" */
    let patch: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 版本分界：2.7.1 起才提醒 —— 2.6.0 的用户不该看见这句话（作者 2026-11-08：
    /// 「它能识别到的话就智能一点，没有这个错误就不用显示警告」）。
    #[test]
    fn scarf_warning_follows_the_slicer_version() {
        assert!(!scarf_viewer_is_affected("BambuStudio 02.05.03.61"));
        assert!(!scarf_viewer_is_affected("BambuStudio 02.06.00.51"));
        assert!(scarf_viewer_is_affected("BambuStudio 02.07.01.62"));
        assert!(scarf_viewer_is_affected("BambuStudio 02.08.02.60"));
        assert!(scarf_viewer_is_affected("BambuStudio 02.09.01.70"));
        /* 版本认不出 ⇒ 宁可提醒，也别放过去 */
        assert!(scarf_viewer_is_affected(""));
        assert!(scarf_viewer_is_affected("BambuStudio"));
        /* 两段式版本号：第三段按 0 算 */
        assert!(!scarf_viewer_is_affected("BambuStudio 02.07"));
    }

    fn tail_lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// 成品里锚点之后降到锚点以下 ⇒ 拒绝提交，并报出成品行号。
    #[test]
    fn final_dive_is_rejected_with_line_number() {
        let lines = tail_lines(&[
            "; MACHINE_END_GCODE_START",
            "G1 Z141.4 F900 ; lower z a little",
            "G1 Z14.2 F1200",
            "G1 X0 Y86 F18000",
        ]);
        let out = OutLines::from_slicer(lines);
        let err = check_final_tail_no_dive(&out).expect_err("下潜必须被拦住");
        assert_eq!(err.code(), "E_GCODE_FINAL_DIVE_001");
        match err {
            PostprocError::FinalDive {
                anchor_z,
                actual_z,
                line_no,
            } => {
                assert_eq!(anchor_z, 141.4);
                assert_eq!(actual_z, 14.2);
                assert_eq!(line_no, 3);
            }
            other => panic!("不该走到别的错误支：{other:?}"),
        }
    }

    /// 低模型抬到安全高度、末尾相对下降 1mm 都不算下潜。
    #[test]
    fn final_tail_lift_and_relative_drop_are_allowed() {
        let lines = tail_lines(&[
            "; MACHINE_END_GCODE_START",
            "G1 Z0.8 F900 ; lower z a little",
            "G1 Z14.2 F1200",
            "G1 X0 Y86 F18000",
            "G1 Z180 F600",
            "G91",
            "G1 Z-1 F600",
            "G90",
        ]);
        let out = OutLines::from_slicer(lines);
        check_final_tail_no_dive(&out).expect("低模型抬升与 Z180 之后的 -1 都应放行");
    }

    /// 校准块（生成行）里的低位动作不参与闸 A，哪怕它落在收尾段里。
    #[test]
    fn generated_calibration_low_z_is_not_a_tail_dive() {
        let mut out = OutLines::from_slicer(tail_lines(&[
            "; MACHINE_END_GCODE_START",
            "; filament end gcode",
            "G1 X0 Y86 F18000",
        ]));
        // 校准块插在收尾段前面：抬到 14.3 后降到 3.4（浮动 Z）
        let inserted = out.splice_generated(
            3,
            tail_lines(&[
                "G1 Z14.3 F1200",
                "G1 X100.1 Y100 Z14.3 E0.001",
                "G1 Z3.4",
                "G1 Z5",
                "G1 X100 Y100 Z100",
            ]),
        );
        out.register_tail_raise(inserted.start + 4, 100.0);
        check_final_tail_no_dive(&out).expect("校准块内部低位动作不算收尾下潜");
    }

    /// 闸 B：自有收尾抬高（TailRaise）之后又降到锚点以下 ⇒ 002。
    #[test]
    fn own_tail_raise_dive_is_rejected_with_002() {
        let mut out = OutLines::from_slicer(tail_lines(&[
            "; MACHINE_END_GCODE_START",
            "; filament end gcode",
            "G1 Z0.8 F900 ; lower z a little",
        ]));
        let inserted = out.splice_generated(3, tail_lines(&["G1 Z100", "G1 Z5"]));
        out.register_tail_raise(inserted.start, 100.0);
        let err = check_final_tail_no_dive(&out).expect_err("自有收尾之后下潜必须被拦住");
        assert_eq!(err.code(), "E_GCODE_FINAL_DIVE_002");
        match err {
            PostprocError::FinalDiveAfterOwnTail {
                anchor_z,
                actual_z,
                line_no,
            } => {
                assert_eq!(anchor_z, 100.0);
                assert_eq!(actual_z, 5.0);
                assert_eq!(line_no, 5);
            }
            other => panic!("不该走到别的错误支：{other:?}"),
        }
    }

    /// 闸 B：切片器高抬（Z{max+100} 一类的相对下降）高于自有抬高锚点时不误报。
    #[test]
    fn own_tail_raise_allows_higher_tail_moves() {
        let mut out = OutLines::from_slicer(tail_lines(&[
            "; MACHINE_END_GCODE_START",
            "; filament end gcode",
            "G1 Z0.8 F900 ; lower z a little",
            "G1 Z100.4 F600",
            "G91",
            "G1 Z1 F600",
            "G90",
        ]));
        let inserted = out.splice_generated(3, tail_lines(&["G1 X100 Y100 Z100"]));
        out.register_tail_raise(inserted.start, 100.0);
        check_final_tail_no_dive(&out).expect("高于锚点的尾部动作应放行");
    }
    /// 默认屏蔽 AMS 退料时，Z 偏移校准块插在收尾段前面；块内浮动 Z 降到 3.4
    /// 不能再被两道硬闸误判（旧版 E_GCODE_FINAL_DIVE_001 就是栽在这）。
    #[test]
    fn zoffset_calibration_tail_passes_both_gates() {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        let raw = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/ir/golden_42274_2.json"),
        )
        .expect("读不到 IR 夹具");
        let mut ir: Ir = serde_json::from_str(&raw).expect("IR 反序列化失败");
        ir.safety.calibration_execution_mode = "print_then_calibrate".to_string();
        let content = tail_lines(&[
            "; FEATURE: Outer wall",
            "G1 X80.0 Y80.0 E0.5",
            "; MACHINE_END_GCODE_START",
            "; filament end gcode",
            "G1 Z0.8 F900 ; lower z a little",
            "G1 X0 Y86 F18000",
            "M104 S0",
        ]);
        let bbox = Some(crate::postproc::disk::BBox {
            x_min: 50.0,
            x_max: 150.0,
            y_min: 50.0,
            y_max: 150.0,
        });
        let centroid = crate::postproc::disk::CentroidResult {
            centroid_x: 100.0,
            centroid_y: 100.0,
            valid: true,
        };
        let out = crate::postproc::calibration::insert_calibration_gcode_with_receipt_tracked(
            OutLines::from_slicer(content),
            crate::postproc::calibration::Mode::ZOffset,
            &mut ir,
            bbox,
            centroid,
            2,
            3,
            None,
            None,
        )
        .expect("校准插入失败");
        assert!(
            out.lines().iter().any(|l| l.trim() == "G1 Z3.4"),
            "A1_MINI 的浮动 Z 段应在成品里"
        );
        assert!(
            out.meta()
                .iter()
                .any(|m| matches!(m, LineMeta::TailRaise { .. })),
            "校准块收尾抬高应登记 TailRaise"
        );
        check_final_tail_no_dive(&out).expect("Z 偏移校准成品不该被判收尾下潜");
    }

    /// 保留 AMS 退料时，校准块挪到 M621 之后，两道闸同样都要放行。
    #[test]
    fn zoffset_calibration_with_ams_unload_passes_both_gates() {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        let raw = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/ir/golden_42274_2.json"),
        )
        .expect("读不到 IR 夹具");
        let mut ir: Ir = serde_json::from_str(&raw).expect("IR 反序列化失败");
        ir.safety.calibration_execution_mode = "print_then_calibrate".to_string();
        ir.prefs.suppress_ams_unload = false;
        let content = tail_lines(&[
            "; MACHINE_END_GCODE_START",
            "; filament end gcode",
            "G1 Z0.8 F900 ; lower z a little",
            "G1 X0 Y86 F18000",
            "; pull back filament to AMS",
            "M620 S255",
            "T255",
            "M621 S255",
            "M104 S0",
            "G1 Z100.4 F600",
            "G1 Z98.4",
        ]);
        let bbox = Some(crate::postproc::disk::BBox {
            x_min: 50.0,
            x_max: 150.0,
            y_min: 50.0,
            y_max: 150.0,
        });
        let centroid = crate::postproc::disk::CentroidResult {
            centroid_x: 100.0,
            centroid_y: 100.0,
            valid: true,
        };
        let out = crate::postproc::calibration::insert_calibration_gcode_with_receipt_tracked(
            OutLines::from_slicer(content),
            crate::postproc::calibration::Mode::ZOffset,
            &mut ir,
            bbox,
            centroid,
            2,
            3,
            None,
            None,
        )
        .expect("校准插入失败");
        let m621 = out
            .lines()
            .iter()
            .position(|l| l.contains("M621 S255"))
            .expect("退料段应保留");
        let runtime = out
            .lines()
            .iter()
            .position(|l| l == "; Calibration Runtime: retract and cool down")
            .expect("应插校准块");
        assert!(runtime > m621, "校准块必须在退料段之后");
        assert!(
            out.lines().iter().any(|l| l == "G28 X Y"),
            "退料后先归 XY 再挂笔"
        );
        check_final_tail_no_dive(&out).expect("保留退料时校准成品同样不该被判下潜");
    }
}
