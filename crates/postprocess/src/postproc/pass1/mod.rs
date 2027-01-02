//! `postproc::pass1` —— 第一遍扫描（对照 processor/pass1.go 逐行移植）。
//!
//! 设计偏离（design.md §3.2 已拍板）：Go 把输出写 temp 文件再由 pass2 读回；
//! Rust 端 pass1 把行序列留在内存（`Pass1Output::lines`）按值交给 pass2，
//! 不落 temp。Go 已写好但生产未接线的 passIR 零拷贝路径即此意。
//!
//! 行为规格：pass1.go 的单循环状态机（熨平移除 / 支撑面收集 / 涂胶块发射 /
//! 元数据提取 / 风扇状态跟踪）。字节判据 G1（21,837 行）。

// 状态机逐字对照 pass1.go：嵌套 if 与手工索引保持与 同形，便于逐段核对。
#![allow(
    clippy::collapsible_if,
    clippy::needless_range_loop,
    clippy::too_many_lines,
    clippy::if_same_then_else
)]

pub(crate) mod arc_geom;
mod classifier;
mod contact_region;
mod delete_wipe;
mod edge_band;
mod glue_block;
mod glue_group;
mod glue_height;
mod glue_pacing;
pub mod glue_trace;
mod ironing_facts;
pub(crate) mod metadata;
mod model_iface;
mod path_source;
mod scan;
mod stages;
mod support_face;
mod validity;

pub use ironing_facts::IroningFacts;
use ironing_facts::IroningLayerPath;

/// 边缘带调试转储的落点（`MKP_EDGE_DEBUG=1` 时用）。
///
/// 管线自己会在每次运行开始时把它设成**产物所在目录**；钩子那条路是原地处理、
/// 手里没有产物路径，所以在开跑前自己设成这一天的存档目录（见 `hook.rs`）。
pub fn set_edge_dump_root(dir: Option<std::path::PathBuf>) {
    edge_band::set_dump_root(dir);
}

pub(crate) use glue_block::{
    RetractAt, calc_glue_z, custom_unmount_gcode_has_extrude, mount_toolhead, restore_fan_state,
    retract_at, swap_retract, unmount_toolhead,
};

use std::collections::HashMap;

use crate::diag::PostprocError;
use crate::gcode::{format_e, has_slicer_comment_prefix, match_slicer_comment, math_round};
use crate::ir::{Ir, num_strip};
use crate::postproc::path_role::{PathFact, PathOrigin};

use classifier::{LineClass, classify_line};
use glue_block::emit_glue_block;
use path_source::{PathSource, uniform_sources};
use scan::{
    detect_variable_layer_height, find_prev_position_cmd, layer_height_range, strip_e_from_g1,
    trim_end_idx_before_wipe, trim_end_idx_before_wipe_with_arcs,
};
use validity::check_validity_interface_set;

/// 速度发射点的 mm/s→mm/min 换算（offset.rs MM_PER_MINUTE 同一登记）。
pub(crate) const MM_PER_MINUTE: f64 = crate::postproc::offset::MM_PER_MINUTE;

/// pendingLines 刷新阈值（pass1.go:106）。
const PENDING_FLUSH_THRESHOLD: usize = 32;

/// 行收集器：Go 的 bufio.Writer + '\n' 在此等价为按行累积。
/// 直接写（涂胶块 / 回抽）与 flushPending 的相对顺序即输出顺序，逐调用保持。
#[derive(Default)]
pub(crate) struct LineSink {
    pub lines: Vec<String>,
}

impl LineSink {
    pub(crate) fn push_str(&mut self, line: &str) {
        self.lines.push(line.to_string());
    }
    pub(crate) fn push_owned(&mut self, line: String) {
        self.lines.push(line);
    }
}

/// f64 键的哈希包装（原口径是 map[float64]；Rust 的 f64 无 Eq 不能直接作键）。
/// -0.0 归一为 0.0，保证 Hash 与 Eq 一致；层高域不出现 NaN。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZKey(pub f64);

impl Eq for ZKey {}

impl std::hash::Hash for ZKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let bits = if self.0 == 0.0 {
            0.0f64.to_bits()
        } else {
            self.0.to_bits()
        };
        bits.hash(state);
    }
}

impl PartialOrd for ZKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.0.partial_cmp(&other.0)
    }
}

/// `LayerHeightIndex`（state.go）：每层涂胶上下文（pass2 消费）。
#[derive(Debug, Clone, PartialEq)]
pub struct LayerHeightIndex {
    pub last_layer_height: f64,
    pub pre_glue_xy: String,
    pub pre_glue_xy_no_offset: String,
    pub layer_thickness: f64,
}

/// 塔层高警告（state.go TowerLayerHeightWarning）。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TowerLayerHeightWarning {
    pub z: f64,
    #[serde(rename = "layerHeight")]
    pub layer_height: f64,
    #[serde(rename = "maxLH")]
    pub max_lh: f64,
}

/// `ProcessStats`（state.go）。
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProcessStats {
    #[serde(rename = "interfacesFound")]
    pub interfaces_found: i64,
    #[serde(rename = "glueLinesAdded")]
    pub glue_lines_added: i64,
    #[serde(rename = "towerLayers")]
    pub tower_layers: i64,
    #[serde(rename = "glueTotalLength")]
    pub glue_total_length: f64,
    #[serde(rename = "primeTotalLength")]
    pub prime_total_length: f64,
    #[serde(rename = "glueCutterChanges")]
    pub glue_cutter_changes: i64,
    #[serde(rename = "glueLayerCount")]
    pub glue_layer_count: i64,
    #[serde(rename = "ironingFallbackLayers")]
    pub ironing_fallback_layers: i64,
    #[serde(rename = "towerHeight")]
    pub tower_height: f64,
    #[serde(rename = "totalZHeightLayers")]
    pub total_z_height_layers: i64,
    #[serde(rename = "variableLayerHeight")]
    pub variable_layer_height: bool,
    /// 层厚的**最小 / 最大**（mm）—— 可变层高时两头不一样，界面「层高」那一格摆 `min – max`。
    ///
    /// `0` = 量不出来（层数太少），界面退回切片器标称那个数。取法见
    /// [`crate::postproc::pass1::scan::layer_height_range`]。
    #[serde(rename = "layerHeightMin", default)]
    pub layer_height_min: f64,
    #[serde(rename = "layerHeightMax", default)]
    pub layer_height_max: f64,
    #[serde(rename = "originalPrintTime")]
    pub original_print_time: String,
    #[serde(rename = "totalLayerNumber")]
    pub total_layer_number: i64,
    #[serde(rename = "maxZHeight")]
    pub max_z_height: f64,
    #[serde(rename = "slicerVersion")]
    pub slicer_version: String,
    #[serde(rename = "towerLayerHeightWarnings")]
    pub tower_layer_height_warnings: Vec<TowerLayerHeightWarning>,
    /// **熨烫判据的事后事实**（2026-11-15）：判据本身不读它，只随记录出门给报告页看。
    ///
    /// 为什么要有：一张看着远超上限的熨烫面没被删掉，追查才发现判据按**切片器打的
    /// 一小块**各自的挤出合计算（见 [`IroningFacts`] 的文件头）。`default` 是给
    /// 老记录留的：那时序列化出来的 `stats` 里没有这一格。
    #[serde(rename = "ironingFacts", default)]
    pub ironing: IroningFacts,
}

/// pass1 产物：行序列 + 统计 + 层索引（11.6：不落 temp，按值交给 pass2）。
pub struct Pass1Output {
    pub lines: Vec<String>,
    pub stats: ProcessStats,
    pub layer_index: HashMap<ZKey, LayerHeightIndex>,
    /// 塔上润笔触发事件表（按触发顺序）：交给 pass2 提前打准备垫与换笔后按蹭。
    pub tower_prime_events: Vec<crate::postproc::prime_plan::TowerPrimeEvent>,
    /// pass1 内部子阶段耗时（接触区索引 / 主扫描 / 涂胶裁剪 / 涂胶发射）。
    pub phase_timings: Vec<crate::pipeline::StepPhaseTiming>,
}

/// 笔从 `pen` 走到一条 `G0/G1` 的落点，返回（起点, 终点）。
///
/// 起点是**笔当场所在的位置**，空走也算 —— 空走不落料，但它确实把笔挪过去了。
/// 拿上一条挤出移动的终点当起点，会在覆盖图上连出一条并不存在的线，把两块
/// 相隔很远的支撑焊成一片（2026-11-17 实测：6.68 层 29 条，最长 27.30mm）。
///
/// 层首没有笔位时起点取终点本身（零长度）：不编造「从床原点走来」的那一段。
/// 两个轴都给不出坐标时返回 `None`（这条移动不参与覆盖）。
/// 生产路径 2026-12-19 起由 [`arc_geom::parse_motion`] 统一推进（含圆弧）；
/// 这里只保留给单测验证直线笔位口径。
#[cfg(test)]
fn step_pen(
    pen: Option<(f64, f64)>,
    x: Option<f64>,
    y: Option<f64>,
) -> Option<((f64, f64), (f64, f64))> {
    if x.is_none() && y.is_none() {
        return None;
    }
    let from = pen.unwrap_or((x.unwrap_or(0.0), y.unwrap_or(0.0)));
    let to = (x.unwrap_or(from.0), y.unwrap_or(from.1));
    Some((from, to))
}

/// 边缘带支撑免抬的有效判据：`Some` 由新开关 + 新阈值决定（`0` 是真实值）；
/// `None` 是老预设缺开关，按旧设置推导。余量 `0` 时所有边缘段都满足「离支撑边界 ≥ 0」⇒
/// 全部免抬（整层不抬），余量越大被抬范围从外沿往内扩。
fn edge_skip_params(
    switch: Option<bool>,
    new_margin: f64,
    old_enabled: bool,
    old_margin: f64,
) -> (bool, f64) {
    match switch {
        Some(on) => (on, new_margin),
        None => (old_enabled, old_margin),
    }
}

/// `FirstPass`：第一遍扫描（pass1.go:41）。
///
/// `ir_data` 会被就地修改（机型维度填充 / 元数据提取 / State 运行态 /
/// FillDefaults）——与既有口径 共享单个 `*ir.IR` 的语义一致。
/// `progress` 收到 (0..100 百分比, 消息)，Go 每 500 行且整数百分比变化时触发。
/// `cancel` 协作取消：主循环顶部时间基检查（Task 17.2，对照
/// pass1.go:167-180 每轮调 cancelChecker.Check），未取消路径零行为变化。
/// `cancel_check_interval` 由调用方注入：产品默认 100ms（engine 的
/// `DEFAULT_CANCEL_CHECK_INTERVAL`），判据注入极小值以摆脱墙钟依赖。
#[allow(clippy::too_many_lines)]
pub fn first_pass(
    content: &[String],
    ir_data: &mut Ir,
    toml_machine: &str,
    progress: &mut dyn FnMut(f64, String),
    cancel: &crate::diag::CancelToken,
    cancel_check_interval: std::time::Duration,
) -> Result<Pass1Output, PostprocError> {
    /* 材料事实一次解析、整盘生效：内核所有材料分支只读 `effective_material`。
    缺事实时保留调用方给的 IR 值（老输入 / 直接构造 IR 的测试）。 */
    let material = crate::postproc::material_facts::read_material_facts_lines(
        content.iter().map(String::as_str),
    );
    if !material.effective_material.is_empty() {
        ir_data.filament.filament_type = material.effective_material;
    }

    /* 仅接触区涂胶：涂胶写在层开头，此刻上层模型挤出还没扫到，
     * 所以主扫描之前先看一遍全文，按层建挤出索引。开关关着则一行都不扫。
     * 这一遍在 150 万行/30 万圆弧的大文件上会花数秒~数十秒，必须回报进度并支持取消。 */
    let contact_region_only = ir_data.glue.contact_region_only;
    let contact_index_started = std::time::Instant::now();
    let contact_index = if contact_region_only {
        let mut index_progress = |fraction: f64, message: String| {
            /* 接触区索引占 pass1 步内进度的前半段（0..50%），主扫描占后半段。 */
            progress(fraction.clamp(0.0, 1.0) * 50.0, message);
        };
        Some(contact_region::build_index_with_progress(
            content,
            ir_data.machine.nozzle_diameter,
            &mut index_progress,
            cancel,
            cancel_check_interval,
        )?)
    } else {
        None
    };
    let contact_index_ms = contact_index_started.elapsed().as_millis() as u64;

    let mut layer_height_index: HashMap<ZKey, LayerHeightIndex> = HashMap::new();
    let mut layer_feature_map: HashMap<ZKey, bool> = HashMap::new();
    let mut stats = ProcessStats::default();
    /* 熨烫判据的事后事实：只累加，判据一个字节都不看它（见 `ironing_facts` 文件头） */
    let mut ironing_facts = IroningFacts::default();
    /* 这一张面判过了没有（`None` = 还没起段）：同一段里后面的 `M1031` 块沿用同一个结论，
    不再各自合计（切片器会把一张面拆成几十块，见 `sum_ironing_run_e_sum`） */
    let mut ironing_run_decided: Option<bool> = None;
    let mut sink = LineSink::default();
    let mut cancel_checker = crate::postproc::cancel::CancelChecker::with_interval(
        std::time::Instant::now(),
        cancel_check_interval,
    );

    let mut copy_flag = false;
    let mut copy_flag_moisture = false;
    let mut copy_flag_fallback = false;
    let mut copy_flag_ironing = false;
    let mut has_fallback_data = false;
    let mut act_flag = false;
    /* 校准件不发射普通支撑面涂胶块：校准模式自带校准动作，模型里的 `Support interface`
     * / `Support ironing` 只是被校准的几何（例如 EASE 板的下半截支撑），
     * 走普通涂胶会在这里插 `;MKP_BEGIN paint` 块（外加擦料塔）；把 `act_flag`
     * 锁成不置位即可 —— 现有校准板没有支撑特征，行为与改前逐字节一致。 */
    let glue_enabled = !ir_data.safety.is_calibration_mode;
    let mut current_layer_height = 0.0f64;
    let mut last_layer_height = 0.0f64;
    let mut layer_thickness = 0.0f64;
    /*
     * 边缘带支撑免抬：开关由新参数决定；老预设没写开关时用旧设置推导。
     * 这一格同时控制支撑移动的采集与消费，避免"开关开了却没攒数据"。
     */
    let (edge_skip_enabled, edge_skip_margin) = edge_skip_params(
        ir_data.glue.edge_skip_enabled,
        ir_data.glue.edge_skip_margin,
        ir_data.prefs.under_support_enabled,
        ir_data.prefs.under_support_mm,
    );
    /* 边缘抬笔有效高度（mm）：圈数与有效高度都 > 0 才启用边缘带与下方支撑采集。 */
    let edge_lift = ir_data.glue.edge_lift;
    let edge_active = ir_data.glue.edge_lines > 0 && edge_lift > 0.0;
    /*
     * 攒每一层支撑材料的挤出移动。
     * 涂胶块写在层的开头，笔落下去时托着它的是**上一层** —— Z_HEIGHT 切换时
     * 把刚攒的收进 `prev_support`，本层重新攒。
     */
    /* 第五个数：这一条是不是支撑材料（真 = 支撑，假 = 零件本体）。
     * 零件本体不铺覆盖区，只用来回答「孔里有没有料」。 */
    let mut layer_moves: Vec<(f64, f64, f64, f64, bool)> = Vec::new();
    let mut prev_moves: Vec<(f64, f64, f64, f64, bool)> = Vec::new();
    let mut in_support = false;
    /* 笔当前所在的位置：空走也推进（见 [`step_pen`]），层切时清空 */
    let mut pen_xy: Option<(f64, f64)> = None;
    let mut last_xy_command = String::new();
    let mut last_xy_command_fe_flag = true;
    let mut start_idx = 0usize;
    let mut start_idx_moisture = 0usize;
    let mut start_idx_fallback = 0usize;
    let mut start_idx_ironing = 0usize;
    let mut start_pos_cmd = String::new();
    let mut start_pos_cmd_moisture = String::new();
    let mut start_pos_cmd_fallback = String::new();
    let mut start_pos_cmd_ironing = String::new();
    let mut iface: Vec<String> = Vec::new();
    let mut iface_source: Vec<PathSource> = Vec::new();
    let mut iface_moisture: Vec<String> = Vec::new();
    let mut iface_fallback: Vec<String> = Vec::new();
    let mut iface_ironing: Vec<String> = Vec::new();
    let mut xy_moisture_command = String::new();
    let mut find_last_xy_flag = true;
    let mut ironing_removal_flag = false;
    let mut has_ironing_feature = false;
    let mut has_ironing_data = false;
    let mut in_support_ironing_section = false;
    let mut this_layer_too_low = false;
    let mut valid_count = 0i64;
    let mut invalid_count = 0i64;
    let mut param_count = 0i64;
    let mut last_progress: i64 = -1;
    let mut z_height_values: Vec<f64> = Vec::new();
    let mut prime_plan = crate::postproc::prime_plan::PrimePlan::new(
        crate::postproc::prime_plan::content_seed(content),
    );
    let mut pending_lines: Vec<String> = Vec::new();
    let mut glue_prepare_ms: u64 = 0;
    let mut glue_emit_ms: u64 = 0;
    let main_loop_started = std::time::Instant::now();

    let content_len = content.len();

    ir_data.filament.slicer = "BambuStudio".to_string();

    // toml 机型校验 + 维度填充（pass1.go:150）：未命中 zero-value 跳过（M017）
    if toml_machine.is_empty() || toml_machine == "UNKNOWN" {
        tracing::warn!(
            machine = toml_machine,
            "FirstPass toml 机型缺失或未知，跳过维度填充"
        );
    } else {
        let dims = crate::postproc::machine_dims::get_machine_dimensions(toml_machine);
        if dims == crate::postproc::machine_dims::MachineDimensions::default() {
            tracing::warn!(
                machine = toml_machine,
                "FirstPass toml 机型未在 catalog 中注册，跳过维度填充"
            );
        } else {
            ir_data.machine.max_x = dims.movement_range.max_x;
            ir_data.machine.min_x = dims.movement_range.min_x;
            ir_data.machine.max_y = dims.movement_range.max_y;
            ir_data.machine.min_y = dims.movement_range.min_y;
            ir_data.machine.glue_max_y = dims.glue_area.glue_max_y;
            tracing::info!(machine = toml_machine, "机型维度填充（toml）");
        }
    }

    /// 段末截断：接触区开启时把圆弧挤出也算作最后一条挤出移动。
    fn trim_end_idx(content: &[String], start: usize, end: usize, include_arcs: bool) -> usize {
        if include_arcs {
            trim_end_idx_before_wipe_with_arcs(content, start, end)
        } else {
            trim_end_idx_before_wipe(content, start, end)
        }
    }

    // flushPending：把 pendingLines 前 len-keep 行写入 sink。
    fn flush_pending(pending: &mut Vec<String>, sink: &mut LineSink, keep: usize) {
        let flush_count = pending.len().saturating_sub(keep);
        if flush_count == 0 {
            return;
        }
        for pl in pending.drain(..flush_count) {
            sink.push_owned(pl);
        }
    }

    // dropPendingAfterLastWipeEnd：删掉最后一个 "; WIPE_END" 之后的 pending 行。
    fn drop_pending_after_last_wipe_end(pending: &mut Vec<String>) -> usize {
        for k in (0..pending.len()).rev() {
            if pending[k].trim() == "; WIPE_END" {
                let dropped = pending.len() - 1 - k;
                pending.truncate(k + 1);
                return dropped;
            }
        }
        0
    }

    /// 一段熨烫的挤出总量：从 `start` 之后扫到 `IRONING_EXTRUSIONS_END`（或下一处
    /// 非 Support ironing 的 `FEATURE:`），累加带 XY 的 `G1` 行的 |E|。
    ///
    /// 与 `FEATURE: Support ironing` 分支里的同口径扫描共用，避免两处算法漂移。
    fn sum_ironing_segment_e_sum(content: &[String], start: usize) -> f64 {
        let mut e_sum = 0.0;
        for temp_line in content.iter().skip(start + 1) {
            let temp_line = temp_line.trim();
            if temp_line.contains("IRONING_EXTRUSIONS_END") {
                break;
            }
            if has_slicer_comment_prefix(temp_line, "FEATURE:")
                && !has_slicer_comment_prefix(temp_line, "FEATURE: Support ironing")
            {
                break;
            }
            if (temp_line.contains("G1 X") || temp_line.contains("G1 Y")) && temp_line.contains('E')
            {
                if let Some(e_idx) = temp_line.find('E') {
                    if e_idx + 1 < temp_line.len() {
                        let e_char = temp_line.as_bytes()[e_idx + 1];
                        let e_num_str = if e_char.is_ascii_digit() {
                            temp_line[e_idx + 1..].to_string()
                        } else if e_char == b'.' {
                            format!("0{}", &temp_line[e_idx + 1..])
                        } else {
                            String::new()
                        };
                        if !e_num_str.is_empty() {
                            let nums = num_strip(&e_num_str);
                            if let Some(&n) = nums.first() {
                                e_sum += n.abs();
                            }
                        }
                    }
                }
            }
        }
        math_round(e_sum, 3)
    }

    /// **一整段熨烫（作者口径：一张面）**的挤出总量。
    ///
    /// # 为什么不按 `M1031` 块判（2026-11-15 作者实测）
    ///
    /// 切片器会把**同一张面**拆成几十个 `M1031` 块 —— 每块之间只隔一条空走和一句 `M204`
    /// （打印时必须抬笔跳过去）。作者原话：「打印的时候它得跳起来，那个算拆分，
    /// 但是判断的时候又不需要」。按块判的话，一张 11mm 的面会被拆成 38 个 0.5mm 的小块，
    /// 任何阈值都比不出来（实测中位 0.05mm）。
    ///
    /// 所以这里**从第一块起把相邻的块连起来累加**，直到出现别的特征（`FEATURE:` 不是
    /// 熨烫族）或换层 —— 那才是"一张面"。
    fn sum_ironing_run_e_sum(content: &[String], start: usize) -> f64 {
        let mut e_sum = 0.0;
        let mut in_block = false;
        for line in content.iter().skip(start) {
            let t = line.trim();
            if t.starts_with("M1031 S1") && t.contains("IRONING_EXTRUSIONS_START") {
                in_block = true;
                continue;
            }
            if t.contains("IRONING_EXTRUSIONS_END") {
                in_block = false;
                continue;
            }
            /* 换了别的特征 / 换层 ⇒ 这一段到此为止（与 `ironing_run_decided` 的复位同一判据） */
            if has_slicer_comment_prefix(t, "FEATURE:")
                && !has_slicer_comment_prefix(t, "FEATURE: Support ironing")
                && !has_slicer_comment_prefix(t, "FEATURE: Ironing")
            {
                break;
            }
            if t.contains("; layer num/total_layer_count") {
                break;
            }
            if in_block && (t.contains("G1 X") || t.contains("G1 Y")) && t.contains('E') {
                if let Some(e_idx) = t.find('E') {
                    if e_idx + 1 < t.len() {
                        let e_char = t.as_bytes()[e_idx + 1];
                        let e_num_str = if e_char.is_ascii_digit() {
                            t[e_idx + 1..].to_string()
                        } else if e_char == b'.' {
                            format!("0{}", &t[e_idx + 1..])
                        } else {
                            String::new()
                        };
                        if !e_num_str.is_empty() {
                            let nums = num_strip(&e_num_str);
                            if let Some(&n) = nums.first() {
                                e_sum += n.abs();
                            }
                        }
                    }
                }
            }
        }
        math_round(e_sum, 3)
    }

    /// 这一张面要不要移除：`off` 恒移除；`auto` 按**整张面**的挤出总量判；
    /// `on` 恒保留。
    ///
    /// `e_sum` 由调用方**先算好**再传进来：判定与事后统计用同一个数，
    /// 不为"记录"多扫一遍（见 `ironing_facts`）。
    fn should_remove_ironing_segment(ir: &Ir, e_sum: f64) -> bool {
        match ir.ironing.mode.as_str() {
            "off" => true,
            "auto" => e_sum > ir.ironing.e_sum_threshold,
            _ => false,
        }
    }

    for i in 0..content_len {
        // 协作取消（Task 17.2）：100ms 时间基节流，未取消时是一次时间比较
        cancel_checker.check(cancel, std::time::Instant::now())?;
        let line = &content[i];
        // 借用而不是 `to_string()`：一份 90 万行的输入，每行一次堆分配只为 trim ——
        // 而绝大多数行本来就没有前导/尾随空白。`trimmed` 只读，不参与任何改写。
        let trimmed = line.trim();
        let class = classify_line(line);

        if i % 500 == 0 {
            let progress_pct = i as f64 / content_len as f64 * 100.0;
            if progress_pct as i64 != last_progress {
                /* 主扫描占 pass1 步内进度的后半段（50..100%），前 50% 留给接触区预扫描。 */
                progress(
                    50.0 + progress_pct * 0.5,
                    format!("第一遍扫描: {:.0}%", progress_pct),
                );
                last_progress = progress_pct as i64;
            }
        }

        if trimmed.starts_with("; BambuStudio") && !has_ironing_feature && !ir_data.ironing.use_path
        {
            ir_data.filament.slicer = "BambuStudio".to_string();
        }

        if (trimmed.contains("G1 X") || trimmed.contains("G1 Y"))
            && !trimmed.contains('E')
            && last_xy_command_fe_flag
        {
            last_xy_command = trimmed.to_string();
        }

        if (trimmed.contains("G1 X") || trimmed.contains("G1 Y"))
            && trimmed.contains('E')
            && !last_xy_command_fe_flag
            && copy_flag
        {
            if let Some(e_idx) = trimmed.find(" E") {
                last_xy_command = trimmed[..e_idx].trim().to_string();
            } else {
                last_xy_command = trimmed.to_string();
            }
        }

        if match_slicer_comment(trimmed, "Z_HEIGHT: ") {
            last_layer_height = current_layer_height;
            /* 上一层的支撑收口：它才是这一层涂胶笔下的承托面 */
            prev_moves = std::mem::take(&mut layer_moves);
            pen_xy = None;
            let nums = num_strip(trimmed);
            if let Some(&n) = nums.first() {
                current_layer_height = n;
                z_height_values.push(current_layer_height);
            }
            layer_thickness = current_layer_height - last_layer_height;
            if ir_data.prime.mode != "off" && layer_thickness > 0.0 {
                ir_data.state.prime_height_acc += layer_thickness;
            }
            ir_data.state.prime_layer_seq = z_height_values.len().saturating_sub(1);
            ir_data.state.inconsistent_count += 1;
            stats.total_z_height_layers += 1;
        }

        /* ---- 下方支撑：按层攒「支撑 + 零件本体」的挤出移动（实验判据的数据源） ----
         * 开关关着就一行不攒：产物与旧版逐字节一致，也不付这份内存。
         * 支撑铺覆盖区；零件本体只用于判「孔里有没有料」（填内孔的条件）。 */
        if edge_active && edge_skip_enabled && class == LineClass::Feature {
            in_support = crate::gcode::is_support_material_feature(trimmed);
        }
        if edge_active
            && edge_skip_enabled
            && class == LineClass::Motion
            && !trimmed.contains("G1 F")
        {
            /*
             * 笔位每一条 G1/G2/G3 平面移动都推进（含空走）；只有挤出（E>0）才铺覆盖。
             * 圆弧按真实弧线等弧长采样成若干小段写进覆盖（不再拿起终点当直线），
             * 否则下方支撑覆盖会把圆弧下面算错。
             */
            if let Some(pm) = arc_geom::parse_motion(pen_xy, trimmed) {
                pen_xy = Some(pm.to);
                if pm.e.is_some_and(|v| v > 0.0) {
                    if pm.curve.is_arc() && !pm.arc_parse_failed {
                        let pts = pm.curve.sample_points(0.25, 4000);
                        for w in pts.windows(2) {
                            layer_moves.push((w[0].0, w[0].1, w[1].0, w[1].1, in_support));
                        }
                    } else if (pm.to.0 - pm.from.0).abs() > 1e-9
                        || (pm.to.1 - pm.from.1).abs() > 1e-9
                    {
                        layer_moves.push((pm.from.0, pm.from.1, pm.to.0, pm.to.1, in_support));
                    }
                }
            }
        }

        if trimmed.contains("; model printing time:") {
            for part in trimmed.splitn(2, ';') {
                let part = part.trim();
                if part.starts_with("model printing time:") {
                    stats.original_print_time = part
                        .strip_prefix("model printing time:")
                        .unwrap_or(part)
                        .trim()
                        .to_string();
                }
            }
        }

        if stats.total_layer_number == 0 && trimmed.contains("; total layer number:") {
            let nums = num_strip(trimmed);
            if let Some(&n) = nums.first() {
                stats.total_layer_number = n as i64;
            }
        }

        if stats.max_z_height == 0.0 && trimmed.contains("; max_z_height:") {
            let nums = num_strip(trimmed);
            if let Some(&n) = nums.first() {
                stats.max_z_height = n;
            }
        }

        if stats.slicer_version.is_empty()
            && let Some(version) = crate::postproc::head_facts::parse_slicer_version(trimmed)
        {
            stats.slicer_version = version;
        }

        if param_count < 9 {
            if trimmed.contains("; travel_speed =") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.travel_speed = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; nozzle_diameter = ") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.nozzle_diameter = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; initial_layer_print_height =") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.first_layer_height = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; layer_height = ") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.typical_layer_height = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; initial_layer_speed =") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.first_layer_speed = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; retraction_length = ") && ir_data.machine.retract_length == 0.0 {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.retract_length = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; filament_retraction_length = ") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.retract_length = n;
                }
            }
            if trimmed.contains("; nozzle_temperature = ") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.toolhead.nozzle_switch_temperature = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; outer_wall_speed =") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.wall_print_speed = n;
                }
                param_count += 1;
            }
            if trimmed.contains("; support_interface_speed = ") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    ir_data.machine.support_interface_speed = n;
                }
            }
            if trimmed.contains("; enable_support_ironing = ") {
                let nums = num_strip(trimmed);
                if let Some(&n) = nums.first() {
                    if n == 1.0 {
                        has_ironing_feature = true;
                    }
                }
            }
            if trimmed.contains("; support_type = ") {
                ir_data.machine.tree_support = trimmed.contains("tree");
            }
        }

        // 风扇状态跟踪（Phase 2：保存 / 恢复）：记录输入 G-code 的 M106 运行态，
        // 绝不写 Wiping.FanSpeed（配置值）。
        if trimmed.contains("M106 S") && !trimmed.contains("P1") && !trimmed.contains('[') {
            let nums = num_strip(trimmed);
            if nums.len() >= 2 {
                ir_data.state.current_fan_speed = nums[1];
                ir_data.state.current_fan_speed_set = true;
            }
        }
        if trimmed.contains("M106 P1 S") {
            let nums = num_strip(trimmed);
            if nums.len() >= 3 {
                ir_data.state.current_fan_speed = nums[2];
                ir_data.state.current_fan_speed_set = true;
            }
        }

        if class == LineClass::Feature
            && (has_slicer_comment_prefix(trimmed, "FEATURE: Outer wall")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Inner wall")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Internal infill")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Bridge")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Top surface"))
        {
            layer_feature_map.insert(ZKey(current_layer_height), true);
        }

        if class == LineClass::Feature
            && has_slicer_comment_prefix(trimmed, "FEATURE: Support interface")
        {
            copy_flag = true;
            start_idx = i;
            copy_flag_moisture = true;
            start_idx_moisture = i;
            copy_flag_fallback = true;
            start_idx_fallback = i;
            last_xy_command_fe_flag = false;
            start_pos_cmd = find_prev_position_cmd(content, i);
            start_pos_cmd_moisture = start_pos_cmd.clone();
            start_pos_cmd_fallback = start_pos_cmd.clone();
            if find_last_xy_flag {
                let mut j = i as isize - 1;
                while j > 0 {
                    if content[j as usize].contains("G1 X") && !content[j as usize].contains('E') {
                        let mut xy_line = content[j as usize].trim().to_string();
                        if let Some(z_idx) = xy_line.find('Z') {
                            xy_line.truncate(z_idx);
                        }
                        xy_moisture_command = xy_line;
                        find_last_xy_flag = false;
                        break;
                    }
                    j -= 1;
                }
            }
            ir_data
                .state
                .support_layer_z_set
                .insert(layer_key(current_layer_height), true);
        }

        if class == LineClass::Feature
            && has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support interface")
            && copy_flag_moisture
        {
            copy_flag_moisture = false;
            let mut end_idx_moisture = i;
            for j in start_idx_moisture..end_idx_moisture {
                if content[j].contains("M620 S") {
                    end_idx_moisture = j;
                    break;
                }
            }
            if !scan::is_support_related_feature(trimmed) {
                end_idx_moisture = trim_end_idx(
                    content,
                    start_idx_moisture,
                    end_idx_moisture,
                    contact_region_only,
                );
            }
            if end_idx_moisture > start_idx_moisture {
                if !iface_moisture.is_empty() {
                    iface_moisture.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                }
                let slice = &content[start_idx_moisture..end_idx_moisture];
                let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                    delete_wipe::delete_wipe(slice)
                } else {
                    delete_wipe::delete_wipe_continuous(slice)
                };
                if !start_pos_cmd_moisture.is_empty() {
                    let mut with_pos = vec![start_pos_cmd_moisture.clone()];
                    with_pos.extend(dw_result);
                    dw_result = with_pos;
                }
                start_pos_cmd_moisture = String::new();
                iface_moisture.extend(dw_result);
            }
        }

        if has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support interface")
            && copy_flag_fallback
        {
            copy_flag_fallback = false;
            let mut end_idx_fallback = i;
            for k in start_idx_fallback..end_idx_fallback {
                if content[k].contains("M620 S") {
                    end_idx_fallback = k;
                    break;
                }
            }
            if !scan::is_support_related_feature(trimmed) {
                end_idx_fallback = trim_end_idx(
                    content,
                    start_idx_fallback,
                    end_idx_fallback,
                    contact_region_only,
                );
            }
            if end_idx_fallback > start_idx_fallback {
                let slice = &content[start_idx_fallback..end_idx_fallback];
                let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                    delete_wipe::delete_wipe(slice)
                } else {
                    delete_wipe::delete_wipe_continuous(slice)
                };
                if !start_pos_cmd_fallback.is_empty() {
                    let mut with_pos = vec![start_pos_cmd_fallback.clone()];
                    with_pos.extend(dw_result);
                    dw_result = with_pos;
                }
                start_pos_cmd_fallback = String::new();
                iface_fallback = dw_result;
                if check_validity_interface_set(&iface_fallback) {
                    has_fallback_data = true;
                    valid_count += 1;
                } else {
                    iface_fallback.clear();
                    invalid_count += 1;
                }
            }
        }

        if copy_flag && match_slicer_comment(trimmed, "CHANGE_LAYER") {
            in_support_ironing_section = false;
            if ironing_removal_flag {
                ironing_removal_flag = false;
                append_prev_xy(content, i, &mut pending_lines);
            }
            if !act_flag {
                let mut end_idx = i;
                end_idx = trim_end_idx(content, start_idx, end_idx, contact_region_only);
                if end_idx > start_idx {
                    if !iface.is_empty() {
                        iface.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                        iface_source.push(PathSource::Other);
                    }
                    let iface_slice =
                        delete_wipe::strip_skippable_blocks(&content[start_idx..end_idx]);
                    let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                        delete_wipe::delete_wipe(&iface_slice)
                    } else {
                        delete_wipe::delete_wipe_continuous(&iface_slice)
                    };
                    if !start_pos_cmd.is_empty() {
                        let mut with_pos = vec![start_pos_cmd.clone()];
                        with_pos.extend(dw_result);
                        dw_result = with_pos;
                    }
                    start_pos_cmd = String::new();
                    let dw_sources = uniform_sources(&dw_result, PathSource::SupportInterface);
                    iface.extend(dw_result);
                    iface_source.extend(dw_sources);
                }
                if glue_enabled && check_validity_interface_set(&iface) {
                    act_flag = true;
                    valid_count += 1;
                } else {
                    iface.clear();
                    iface_source.clear();
                    iface_moisture.clear();
                    copy_flag_moisture = false;
                    copy_flag_fallback = false;
                    invalid_count += 1;
                }
            }
            start_idx = i;
            copy_flag = false;
        }

        if has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support interface")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Ironing")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing")
            && copy_flag
            && (!has_ironing_feature
                || (!ir_data.ironing.use_path && ir_data.ironing.mode == "off"))
        {
            in_support_ironing_section = false;
            if ironing_removal_flag {
                ironing_removal_flag = false;
                append_prev_xy(content, i, &mut pending_lines);
            }
            copy_flag = false;
            if !act_flag {
                let mut end_idx = i;
                for j in start_idx..end_idx {
                    if content[j].contains("M620 S") {
                        end_idx = j;
                        break;
                    }
                }
                if !scan::is_support_related_feature(trimmed) {
                    end_idx = trim_end_idx(content, start_idx, end_idx, contact_region_only);
                }
                if end_idx > start_idx {
                    if !iface.is_empty() {
                        iface.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                        iface_source.push(PathSource::Other);
                    }
                    let slice = &content[start_idx..end_idx];
                    let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                        delete_wipe::delete_wipe(slice)
                    } else {
                        delete_wipe::delete_wipe_continuous(slice)
                    };
                    if !start_pos_cmd.is_empty() {
                        let mut with_pos = vec![start_pos_cmd.clone()];
                        with_pos.extend(dw_result);
                        dw_result = with_pos;
                    }
                    start_pos_cmd = String::new();
                    let dw_sources = uniform_sources(&dw_result, PathSource::SupportInterface);
                    iface.extend(dw_result);
                    iface_source.extend(dw_sources);
                }
                if glue_enabled && check_validity_interface_set(&iface) {
                    act_flag = true;
                    valid_count += 1;
                } else {
                    iface.clear();
                    iface_source.clear();
                    iface_moisture.clear();
                    copy_flag_moisture = false;
                    copy_flag_fallback = false;
                    invalid_count += 1;
                }
            }
        }

        if has_slicer_comment_prefix(trimmed, "FEATURE: Ironing")
            && ir_data.ironing.mode == "off"
            && (has_ironing_feature || ir_data.ironing.use_path)
        {
            has_ironing_data = true;
            copy_flag = false;
            copy_flag_ironing = true;
            start_idx_ironing = i;
            start_pos_cmd_ironing = find_prev_position_cmd(content, i);
            last_xy_command_fe_flag = false;
            ironing_removal_flag = true;
            sink.push_str(&format!(
                "G1 E-{}",
                format_e(ir_data.machine.retract_length)
            ));
        }

        // M1031 S1 ;IRONING_EXTRUSIONS_START：前瞻 1-5 行确认是否支撑面熨平
        if trimmed.starts_with("M1031 S1") && trimmed.contains("IRONING_EXTRUSIONS_START") {
            let mut is_support_ironing = false;
            let lookahead_end = (i + 5).min(content.len() - 1);
            for t in content.iter().take(lookahead_end + 1).skip(i + 1) {
                let t = t.trim();
                if t.contains("FEATURE: Support ironing") {
                    is_support_ironing = true;
                    break;
                }
                if t.contains("IRONING_EXTRUSIONS_END") {
                    break;
                }
            }
            if !is_support_ironing && in_support_ironing_section && ir_data.ironing.mode != "on" {
                is_support_ironing = true;
            }
            if is_support_ironing {
                /* 一段（一张面）只合计、只判一次；后面的块沿用结论，不重复计数 */
                let remove = match ironing_run_decided {
                    Some(v) => v,
                    None => {
                        let e_sum = sum_ironing_run_e_sum(content, i);
                        let v = should_remove_ironing_segment(ir_data, e_sum);
                        ironing_facts.record_block(e_sum, v);
                        ironing_run_decided = Some(v);
                        v
                    }
                };
                if remove {
                    drop_pending_after_last_wipe_end(&mut pending_lines);
                    ironing_removal_flag = true;
                    // 跳过当前 M1031 S1 行（不进 pendingLines；Go 的 continue 同时
                    // 跳过本行末尾的刷新阈值检查，这里以真实 continue 复刻）
                    continue;
                }
            }
        }

        if has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing") {
            has_ironing_feature = true;
            has_ironing_data = true;
            in_support_ironing_section = true;
            if copy_flag {
                let end_idx = i;
                if end_idx > start_idx {
                    if !iface.is_empty() {
                        iface.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                        iface_source.push(PathSource::Other);
                    }
                    let slice = &content[start_idx..end_idx];
                    let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                        delete_wipe::delete_wipe(slice)
                    } else {
                        delete_wipe::delete_wipe_continuous(slice)
                    };
                    if !start_pos_cmd.is_empty() {
                        let mut with_pos = vec![start_pos_cmd.clone()];
                        with_pos.extend(dw_result);
                        dw_result = with_pos;
                    }
                    start_pos_cmd = String::new();
                    let dw_sources = uniform_sources(&dw_result, PathSource::SupportInterface);
                    iface.extend(dw_result);
                    iface_source.extend(dw_sources);
                }
                if glue_enabled && check_validity_interface_set(&iface) {
                    act_flag = true;
                    valid_count += 1;
                } else {
                    iface.clear();
                    iface_source.clear();
                    invalid_count += 1;
                }
            }
            copy_flag = false;
            if ir_data.ironing.mode != "off" || ir_data.ironing.use_path {
                copy_flag_ironing = true;
                start_idx_ironing = i;
                start_pos_cmd_ironing = find_prev_position_cmd(content, i);
                last_xy_command_fe_flag = false;
            }
            // 挤出过低就改走支撑面路径的防呆只在「开启」下保留：
            // 「自动」完全由用户设的挤出上限决定，两套判据不许同时说话。
            if ir_data.ironing.mode == "on" {
                let e_sum = sum_ironing_segment_e_sum(content, i);
                if e_sum < 0.1 {
                    this_layer_too_low = true;
                }
                if this_layer_too_low && e_sum > 0.15 {
                    this_layer_too_low = false;
                }
            }
        }

        if copy_flag_ironing && match_slicer_comment(trimmed, "CHANGE_LAYER") {
            let end_idx = i;
            if end_idx > start_idx_ironing {
                if !iface_ironing.is_empty() {
                    iface_ironing.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                }
                let slice = &content[start_idx_ironing..end_idx];
                let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                    delete_wipe::delete_wipe(slice)
                } else {
                    delete_wipe::delete_wipe_continuous(slice)
                };
                if !start_pos_cmd_ironing.is_empty() {
                    let mut with_pos = vec![start_pos_cmd_ironing.clone()];
                    with_pos.extend(dw_result);
                    dw_result = with_pos;
                }
                start_pos_cmd_ironing = String::new();
                iface_ironing.extend(dw_result);
            }
            copy_flag_ironing = false;
            start_idx_ironing = i;
        }

        if has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Ironing")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support interface")
            && copy_flag
            && has_ironing_feature
            && (ir_data.ironing.use_path || ir_data.ironing.mode != "off")
        {
            in_support_ironing_section = false;
            pending_lines.push(";Find different feature:".to_string());
            if ironing_removal_flag {
                ironing_removal_flag = false;
                append_prev_xy(content, i, &mut pending_lines);
            }
            copy_flag = false;
            let mut end_idx = i;
            for j in start_idx..end_idx {
                if content[j].contains("M620 S") {
                    end_idx = j;
                    break;
                }
            }
            if !scan::is_support_related_feature(trimmed) {
                end_idx = trim_end_idx(content, start_idx, end_idx, contact_region_only);
            }
            if end_idx > start_idx {
                if !iface.is_empty() {
                    iface.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                    iface_source.push(PathSource::Other);
                }
                let iface_slice = delete_wipe::strip_skippable_blocks(&content[start_idx..end_idx]);
                let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                    delete_wipe::delete_wipe(&iface_slice)
                } else {
                    delete_wipe::delete_wipe_continuous(&iface_slice)
                };
                if !start_pos_cmd.is_empty() {
                    let mut with_pos = vec![start_pos_cmd.clone()];
                    with_pos.extend(dw_result);
                    dw_result = with_pos;
                }
                start_pos_cmd = String::new();
                let dw_sources = uniform_sources(&dw_result, PathSource::SupportInterface);
                iface.extend(dw_result);
                iface_source.extend(dw_sources);
            }
            if glue_enabled && check_validity_interface_set(&iface) {
                act_flag = true;
                valid_count += 1;
            } else {
                iface.clear();
                iface_source.clear();
                invalid_count += 1;
            }
        }

        if copy_flag_ironing
            && has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Ironing")
        {
            let mut end_idx = i;
            for j in start_idx_ironing..end_idx {
                if content[j].contains("M620 S") {
                    end_idx = j;
                    break;
                }
            }
            if !scan::is_support_related_feature(trimmed) {
                end_idx = trim_end_idx(content, start_idx_ironing, end_idx, contact_region_only);
            }
            if end_idx > start_idx_ironing {
                if !iface_ironing.is_empty() {
                    iface_ironing.push(crate::gcode::MARKER_ZJUMP_START.to_string());
                }
                let slice = &content[start_idx_ironing..end_idx];
                let mut dw_result = if ir_data.machine.min_support_interface_enabled {
                    delete_wipe::delete_wipe(slice)
                } else {
                    delete_wipe::delete_wipe_continuous(slice)
                };
                if !start_pos_cmd_ironing.is_empty() {
                    let mut with_pos = vec![start_pos_cmd_ironing.clone()];
                    with_pos.extend(dw_result);
                    dw_result = with_pos;
                }
                start_pos_cmd_ironing = String::new();
                iface_ironing.extend(dw_result);
            }
            copy_flag_ironing = false;
        }

        if act_flag && trimmed.contains("; layer num/total_layer_count") {
            act_flag = false;
            // 涂胶块前先刷新 pendingLines，避免上一层末尾特征被劈开
            flush_pending(&mut pending_lines, &mut sink, 0);

            /* 这一层的涂胶路径最终从哪儿来 —— 下面各分支各记一次，收口处统一落账 */
            let mut layer_path = IroningLayerPath::None;
            /* 换层也意味着上一段熨烫结束（正常由 `FEATURE:` 复位，这里兜一道） */
            ironing_run_decided = None;

            ir_data.state.this_layer_revitalization = false;
            let saved_inconsistent_count = ir_data.state.inconsistent_count;
            let prime_mode = ir_data.prime.mode.as_str();
            let tower_available =
                crate::postproc::prime_plan::tower_prime_available(ir_data);
            let repeat_effective =
                prime_mode == "repeat" || (prime_mode == "tower" && !tower_available);
            if prime_mode == "off" {
                // 润笔关闭，跳过
            } else if repeat_effective && ir_data.prime.every_layer {
                ir_data.state.this_layer_revitalization = true;
            } else if ir_data.prime.trigger_height > 0.0
                && ir_data.state.prime_height_acc >= ir_data.prime.trigger_height
            {
                ir_data.state.this_layer_revitalization = true;
                ir_data.state.inconsistent_count = 0;
            } else if ir_data.prime.trigger_height <= 0.0
                && ir_data.prime.legacy_trigger_layers > 0
                && ir_data.state.inconsistent_count >= ir_data.prime.legacy_trigger_layers
            {
                /* 旧归档 IR JSON 只有 TriggerLayers：按旧层数口径触发。 */
                ir_data.state.this_layer_revitalization = true;
                ir_data.state.inconsistent_count = 0;
            }

            if ir_data.ironing.use_path {
                if !has_ironing_data || iface_ironing.is_empty() {
                    if !iface_moisture.is_empty() {
                        iface = iface_moisture.clone();
                        iface_source = uniform_sources(&iface, PathSource::SupportInterface);
                        layer_path = IroningLayerPath::Moisture;
                        if !xy_moisture_command.is_empty() {
                            last_xy_command = xy_moisture_command.clone();
                        }
                    }
                    tracing::info!("无熨烫特征数据，使用支撑面路径");
                } else if ir_data.ironing.coverage_threshold == 0.0 {
                    if !iface_moisture.is_empty() {
                        let (lines, lines_source, merge) =
                            model_iface::build_per_model_iface_with_sources(
                                &iface_ironing,
                                &iface_moisture,
                                0.0,
                                ir_data.ironing.suppress_expand,
                                &ir_data.ironing.suppress_expand_mode,
                            );
                        iface = lines;
                        iface_source = lines_source;
                        ironing_facts.record_merge(merge);
                        tracing::info!("熨烫覆盖阈值=0，按区域混合熨烫/支撑面");
                    } else {
                        iface = model_iface::convert_internal_jumps(&iface_ironing);
                        iface_source = uniform_sources(&iface, PathSource::SupportIroning);
                        tracing::info!("熨烫覆盖阈值=0，无支撑面数据，直接使用熨烫面");
                    }
                    layer_path = IroningLayerPath::Ironing;
                    if !xy_moisture_command.is_empty() {
                        last_xy_command = xy_moisture_command.clone();
                    }
                } else {
                    if !iface_moisture.is_empty() {
                        let (lines, lines_source, merge) =
                            model_iface::build_per_model_iface_with_sources(
                                &iface_ironing,
                                &iface_moisture,
                                ir_data.ironing.coverage_threshold,
                                ir_data.ironing.suppress_expand,
                                &ir_data.ironing.suppress_expand_mode,
                            );
                        iface = lines;
                        iface_source = lines_source;
                        ironing_facts.record_merge(merge);
                        layer_path = IroningLayerPath::Ironing;
                        tracing::info!(
                            threshold = ir_data.ironing.coverage_threshold,
                            "按区域混合熨烫/支撑面"
                        );
                    } else if has_fallback_data {
                        iface = iface_fallback.clone();
                        iface_source = uniform_sources(&iface, PathSource::Fallback);
                        layer_path = IroningLayerPath::Fallback;
                        tracing::info!("无支撑面数据但有回退数据，使用回退路径");
                    } else {
                        iface = model_iface::convert_internal_jumps(&iface_ironing);
                        iface_source = uniform_sources(&iface, PathSource::SupportIroning);
                        layer_path = IroningLayerPath::Ironing;
                        tracing::info!("无支撑面数据且无回退数据，使用熨烫面");
                    }
                    if !xy_moisture_command.is_empty() {
                        last_xy_command = xy_moisture_command.clone();
                    }
                }
                has_fallback_data = false;
                iface_fallback.clear();
                iface_moisture.clear();
            } else if has_ironing_feature && ir_data.ironing.mode == "off" {
                if !iface_moisture.is_empty() {
                    iface = iface_moisture.clone();
                    iface_source = uniform_sources(&iface, PathSource::SupportInterface);
                    layer_path = IroningLayerPath::Moisture;
                }
                iface_moisture.clear();
                if !xy_moisture_command.is_empty() {
                    last_xy_command = xy_moisture_command.clone();
                }
                find_last_xy_flag = true;
            } else if ir_data.ironing.use_path
                && ir_data.ironing.mode != "off"
                && has_ironing_data
                && !iface_ironing.is_empty()
            {
                if ir_data.ironing.coverage_threshold == 0.0 {
                    if !iface_moisture.is_empty() {
                        let (lines, lines_source, merge) =
                            model_iface::build_per_model_iface_with_sources(
                                &iface_ironing,
                                &iface_moisture,
                                0.0,
                                ir_data.ironing.suppress_expand,
                                &ir_data.ironing.suppress_expand_mode,
                            );
                        iface = lines;
                        iface_source = lines_source;
                        ironing_facts.record_merge(merge);
                    } else {
                        iface = model_iface::convert_internal_jumps(&iface_ironing);
                        iface_source = uniform_sources(&iface, PathSource::SupportIroning);
                    }
                    layer_path = IroningLayerPath::Ironing;
                    if !xy_moisture_command.is_empty() {
                        last_xy_command = xy_moisture_command.clone();
                    }
                } else {
                    if !iface_moisture.is_empty() {
                        let (lines, lines_source, merge) =
                            model_iface::build_per_model_iface_with_sources(
                                &iface_ironing,
                                &iface_moisture,
                                ir_data.ironing.coverage_threshold,
                                ir_data.ironing.suppress_expand,
                                &ir_data.ironing.suppress_expand_mode,
                            );
                        iface = lines;
                        iface_source = lines_source;
                        ironing_facts.record_merge(merge);
                        layer_path = IroningLayerPath::Ironing;
                    } else if has_fallback_data {
                        iface = iface_fallback.clone();
                        iface_source = uniform_sources(&iface, PathSource::Fallback);
                        layer_path = IroningLayerPath::Fallback;
                    } else {
                        iface = model_iface::convert_internal_jumps(&iface_ironing);
                        iface_source = uniform_sources(&iface, PathSource::SupportIroning);
                        layer_path = IroningLayerPath::Ironing;
                    }
                    if !xy_moisture_command.is_empty() {
                        last_xy_command = xy_moisture_command.clone();
                    }
                }
                iface_moisture.clear();
            } else if !ir_data.ironing.use_path && has_ironing_feature {
                if !iface_moisture.is_empty() {
                    iface = iface_moisture.clone();
                    iface_source = uniform_sources(&iface, PathSource::SupportInterface);
                    layer_path = IroningLayerPath::Moisture;
                }
                iface_moisture.clear();
                if !xy_moisture_command.is_empty() {
                    last_xy_command = xy_moisture_command.clone();
                }
                find_last_xy_flag = true;
            } else if ir_data.ironing.mode != "off" && saved_inconsistent_count > 5 {
                if !iface_moisture.is_empty() {
                    iface = iface_moisture.clone();
                    iface_source = uniform_sources(&iface, PathSource::SupportInterface);
                    layer_path = IroningLayerPath::Moisture;
                }
                iface_moisture.clear();
                if !xy_moisture_command.is_empty() {
                    last_xy_command = xy_moisture_command.clone();
                }
                find_last_xy_flag = true;
            } else if this_layer_too_low {
                sink.push_str(";Warning, Too low extrusion for ironing segment.");
                if !iface_moisture.is_empty() {
                    iface = iface_moisture.clone();
                    iface_source = uniform_sources(&iface, PathSource::SupportInterface);
                    layer_path = IroningLayerPath::Moisture;
                }
                if !xy_moisture_command.is_empty() {
                    last_xy_command = xy_moisture_command.clone();
                }
                iface_moisture.clear();
            } else {
                if !iface_moisture.is_empty() {
                    iface = iface_moisture.clone();
                    iface_source = uniform_sources(&iface, PathSource::SupportInterface);
                    layer_path = IroningLayerPath::Moisture;
                    if !xy_moisture_command.is_empty() {
                        last_xy_command = xy_moisture_command.clone();
                    }
                    find_last_xy_flag = true;
                }
                iface_moisture.clear();
            }
            if iface.is_empty()
                && has_fallback_data
                && (ir_data.ironing.mode != "off" || has_ironing_feature)
            {
                iface = iface_fallback.clone();
                iface_source = uniform_sources(&iface, PathSource::Fallback);
                layer_path = IroningLayerPath::Fallback;
                if !xy_moisture_command.is_empty() {
                    last_xy_command = xy_moisture_command.clone();
                }
                has_fallback_data = false;
                iface_fallback.clear();
            } else {
                has_fallback_data = false;
                iface_fallback.clear();
            }
            /* 这一层的路径归属：一层只记一次（各分支只置标记，收口处落账） */
            ironing_facts.record_layer(layer_path);
            this_layer_too_low = false;
            has_ironing_data = false;
            iface_ironing.clear();
            copy_flag_moisture = false;
            copy_flag_fallback = false;

            /*
             * 涂胶边缘带：只处理「本层要发射的这一份」，不写回 `iface` ——
             * 有些层没有新的支撑面数据会沿用上一层的 iface，写回会一层层叠加。
             *
             * 它带回来的是**带标记的同一份路径**（边缘段插 `;EDGE_RAISE`），一段不删；
             * 两个参数都是 0 时原样返回，输出逐字节不变。
             */
            /*
             * 边缘带支撑免抬：上一层支撑铺一张填过孔的覆盖图，余量够的段不让它抬。
             * 开关与阈值由 `edge_skip_params` 一处定案，`0` 是真实阈值。
             */
            let glue_prepare_started = std::time::Instant::now();
            let under_cfg = if edge_active && edge_skip_enabled && !prev_moves.is_empty() {
                let support: Vec<(f64, f64, f64, f64)> = prev_moves
                    .iter()
                    .filter(|m| m.4)
                    .map(|m| (m.0, m.1, m.2, m.3))
                    .collect();
                let all: Vec<(f64, f64, f64, f64)> =
                    prev_moves.iter().map(|m| (m.0, m.1, m.2, m.3)).collect();
                edge_band::UnderGrid::build(&support, &all)
                    .map(|grid| (grid, edge_skip_margin.max(0.0)))
            } else {
                None
            };
            let under_ref = under_cfg.as_ref().map(|(grid, mm)| (grid, *mm));
            let banded: Option<edge_band::PathBlock> = if iface.is_empty() {
                None
            } else {
                Some(edge_band::apply_sourced(
                    &iface,
                    &iface_source,
                    ir_data.glue.edge_lines,
                    edge_lift,
                    under_ref,
                ))
            };
            let base_block = banded
                .unwrap_or_else(|| edge_band::PathBlock::unchanged_sourced(&iface, &iface_source));
            let base_iface: &edge_band::PathBlock = &base_block;

            /*
             * 仅接触区涂胶：先按支撑面层（last_layer_height）向上找真实接触的模型层裁剪，
             * 再让边缘带在保留路径上给出结构化边缘事实；被删段不再留下空的 Z 升降。
             * 开关关着时保持原有顺序与 base_iface 原样，输出逐字节不变。
             * 底面涂胶是独立的一层，沿用未裁剪的 base_iface，不受本开关影响。
             */
            /* 支撑面面片（只由接触区开启路径使用；关闭时保持 None，输出零差异） */
            let mut layer_faces: Option<support_face::FaceMap> = None;
            let clipped_banded: Option<edge_band::PathBlock> = if ir_data.glue.contact_region_only {
                let idx = contact_index
                    .as_ref()
                    .expect("仅在模型接触区域涂胶开启时预扫描索引必已建立");
                let (clipped, clipped_source) = contact_region::clip_iface_with_sources(
                    &iface,
                    &iface_source,
                    idx,
                    last_layer_height,
                    ir_data.machine.nozzle_diameter,
                );
                Some(if clipped.is_empty() {
                    edge_band::PathBlock::empty()
                } else {
                    layer_faces = support_face::FaceMap::build(idx, last_layer_height);
                    edge_band::apply_contact_sourced(
                        &clipped,
                        &clipped_source,
                        ir_data.glue.edge_lines,
                        edge_lift,
                        under_ref,
                    )
                })
            } else {
                None
            };
            let layer_iface: &edge_band::PathBlock = clipped_banded.as_ref().unwrap_or(base_iface);
            glue_prepare_ms =
                glue_prepare_ms.saturating_add(glue_prepare_started.elapsed().as_millis() as u64);

            // 底面涂胶：主涂胶前深拷贝 iface（write_glue_lines 会改输入）
            let mut bottom_glue_iface_copy: Option<edge_band::PathBlock> = None;
            if ir_data.state.glue_bottom_enabled && last_layer_height > 0.0 {
                let skip = ir_data.state.glue_bottom_dedup_mode == "dedup"
                    && ir_data
                        .state
                        .support_layer_z_set
                        .contains_key(&layer_key(last_layer_height - layer_thickness));
                if !skip {
                    bottom_glue_iface_copy = Some(base_iface.clone());
                }
            }

            // 主涂胶
            let glue_emit_started = std::time::Instant::now();
            emit_glue_block(
                &mut sink,
                layer_iface,
                layer_faces.as_ref(),
                contact_index.as_ref(),
                ir_data,
                current_layer_height,
                last_layer_height,
                toml_machine,
                &layer_feature_map,
                &mut stats,
                Some(&mut prime_plan),
            )?;

            // 底面涂胶（比主涂胶低一个层高）
            if let Some(bottom_copy) = bottom_glue_iface_copy {
                let mut buf = LineSink::default();
                emit_glue_block(
                    &mut buf,
                    &bottom_copy,
                    None,
                    None,
                    ir_data,
                    last_layer_height,
                    last_layer_height - layer_thickness,
                    toml_machine,
                    &layer_feature_map,
                    &mut stats,
                    None,
                )?;
                ir_data
                    .state
                    .bottom_glue_entries
                    .push(crate::ir::BottomGlueEntry {
                        target_z: last_layer_height,
                        lines: buf.lines,
                    });
            }
            glue_emit_ms =
                glue_emit_ms.saturating_add(glue_emit_started.elapsed().as_millis() as u64);

            /* 原文空走行推算出来的笔尖定位点，角色是 GlueTravel：只算坐标，不判边界 */
            let pre_glue_xy = crate::postproc::offset::process_gcode_offset(
                &last_xy_command,
                PathFact::glue_travel(PathOrigin::Pass1Glue),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                ir_data.toolhead.z_offset + ir_data.glue.z_lift_height,
                crate::gcode::OffsetMode::Normal,
                ir_data,
            )?;
            let pre_glue_xy_no_offset = crate::postproc::offset::process_gcode_offset(
                &last_xy_command,
                PathFact::model_travel(),
                0.0,
                0.0,
                ir_data.toolhead.z_offset + ir_data.glue.z_lift_height,
                crate::gcode::OffsetMode::Normal,
                ir_data,
            )?;
            layer_height_index.insert(
                ZKey(current_layer_height),
                LayerHeightIndex {
                    last_layer_height,
                    pre_glue_xy,
                    pre_glue_xy_no_offset,
                    layer_thickness,
                },
            );

            iface.clear();
            iface_source.clear();
            last_xy_command_fe_flag = true;
        }

        /*
         * 换了一个特征 ⇒ 上一段连续熨烫到此为止。
         *
         * ★ **不带 `ironing_removal_flag` 这个条件**：那一位说的是"这一段正在被删"，
         *   而这里要复位的是"这一段判完了没有"—— 保留的那一段同样要复位，
         *   否则下一张面会沿用上一张面的结论（`sum_ironing_run_e_sum` 用的是同一判据）。
         */
        if has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Ironing")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing")
        {
            ironing_run_decided = None;
        }

        if has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Ironing")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing")
            && ironing_removal_flag
        {
            in_support_ironing_section = false;
            ironing_removal_flag = false;
            append_prev_xy(content, i, &mut pending_lines);
        }

        if !ironing_removal_flag {
            pending_lines.push(line.clone());
        } else {
            let mut should_skip = false;
            if trimmed.starts_with(';') {
                if trimmed.contains("Support ironing")
                    || trimmed.contains("Ironing removed")
                    || trimmed.contains("FEATURE: Support ironing")
                    || trimmed.contains("LINE_WIDTH")
                    || trimmed.contains("LAYER_HEIGHT")
                    || trimmed.contains("Current Layer Thickness")
                    || trimmed == "; WIPE_START"
                    || trimmed == "; WIPE_END"
                {
                    should_skip = true;
                    if trimmed == "; WIPE_END" {
                        ironing_removal_flag = false;
                    }
                }
            } else if trimmed.starts_with("M1031") {
                should_skip = true;
            } else if trimmed.starts_with("M204") {
                should_skip = true;
            } else if trimmed.starts_with("M73") {
                should_skip = true;
            } else if trimmed == "G17" {
                should_skip = true;
            } else if trimmed.starts_with("G1 ")
                || trimmed.starts_with("G2 ")
                || trimmed.starts_with("G3 ")
            {
                should_skip = true;
            }
            if !should_skip {
                pending_lines.push(line.clone());
            }
        }

        if pending_lines.len() > PENDING_FLUSH_THRESHOLD {
            flush_pending(&mut pending_lines, &mut sink, 0);
        }
    }

    flush_pending(&mut pending_lines, &mut sink, 0);
    crate::ir::fill_defaults(ir_data);
    stats.ironing = ironing_facts;
    tracing::info!(valid = valid_count, invalid = invalid_count, "Pass1完成");
    stats.variable_layer_height = detect_variable_layer_height(&z_height_values);
    /* 层高范围（界面那一格）：可变层高时摆 `min – max`，见 `layer_height_range` 的窗口口径 */
    if let Some((min, max)) = layer_height_range(&z_height_values) {
        stats.layer_height_min = min;
        stats.layer_height_max = max;
    }

    let main_loop_ms = main_loop_started.elapsed().as_millis() as u64;
    let main_scan_ms = main_loop_ms.saturating_sub(glue_prepare_ms.saturating_add(glue_emit_ms));
    let mut phase_timings = Vec::new();
    if contact_index_ms > 0 {
        phase_timings.push(crate::pipeline::StepPhaseTiming {
            id: "contact-index",
            elapsed_ms: contact_index_ms,
        });
    }
    phase_timings.push(crate::pipeline::StepPhaseTiming {
        id: "main-scan",
        elapsed_ms: main_scan_ms,
    });
    if glue_prepare_ms > 0 {
        phase_timings.push(crate::pipeline::StepPhaseTiming {
            id: "glue-prepare",
            elapsed_ms: glue_prepare_ms,
        });
    }
    if glue_emit_ms > 0 {
        phase_timings.push(crate::pipeline::StepPhaseTiming {
            id: "glue-emit",
            elapsed_ms: glue_emit_ms,
        });
    }
    Ok(Pass1Output {
        lines: sink.lines,
        stats,
        layer_index: layer_height_index,
        tower_prime_events: prime_plan.into_events(),
        phase_timings,
    })
}

/// 回溯上一条 G1 X/Y 行、剥 E 后追加进 pending（pass1.go 四处重复的小段）。
fn append_prev_xy(content: &[String], i: usize, pending: &mut Vec<String>) {
    let mut k = i as isize - 1;
    while k >= 0 {
        let c = &content[k as usize];
        if c.contains("G1 X") || c.contains("G1 Y") {
            let xy_temp = strip_e_from_g1(c.trim());
            pending.push(xy_temp);
            break;
        }
        k -= 1;
    }
}

/// State.SupportLayerZSet 的 f64 键序列化（Go map[float64] 的 JSON 键形态，
/// 'g' 最短表示）。写读同源，键相等 ⇔ 字符串相等（±0 除外，层高不为 -0）。
fn layer_key(z: f64) -> String {
    format_g_shortest(z)
}

/// Go `strconv.FormatFloat(v, 'g', -1, 64)` 的等价输出（覆盖层高量级）。
fn format_g_shortest(v: f64) -> String {
    // Rust {} 对 f64 就是最短往返表示；'g' 风格的指数阈值与既有口径 不同
    // （Go：exponent < -4 || exponent >= 21 才用科学计数法），层高量级
    // （0~1000）两种表示一致，直接用十进制最短表示。
    let s = format!("{v}");
    s
}

#[cfg(test)]
mod tests {
    use super::{edge_skip_params, step_pen};

    /// 新开关是唯一判据；阈值 0 是真实值，不再回落到旧设置。
    #[test]
    fn edge_skip_switch_is_the_only_authority_when_declared() {
        assert_eq!(
            edge_skip_params(Some(false), 1.25, true, 0.5),
            (false, 1.25)
        );
        assert_eq!(edge_skip_params(Some(true), 0.0, true, 0.5), (true, 0.0));
        assert_eq!(edge_skip_params(Some(true), 2.0, false, 0.5), (true, 2.0));
    }

    /// 老预设没写开关时按旧设置推导，历史产物逐字节不变。
    #[test]
    fn edge_skip_falls_back_to_old_settings_only_when_switch_absent() {
        assert_eq!(edge_skip_params(None, 1.25, true, 0.5), (true, 0.5));
        assert_eq!(edge_skip_params(None, 1.25, false, 0.5), (false, 0.5));
    }

    /// 空走推进笔位：下一段挤出的起点必须是空走落点，不能是上一段挤出的终点。
    ///
    /// 这一条就是「两块支撑中间隔着空气，却被连成一片」的现场：
    /// 支撑 A 打印完 → 空走到支撑 B → 打印 B，B 的第一条不能从 A 的终点起笔。
    #[test]
    fn travel_moves_the_pen_so_next_extrusion_starts_at_the_travel_end() {
        let mut pen = None;

        /* 层首第一条：零长度，不编造起点 */
        let (from, to) = step_pen(pen, Some(10.0), Some(10.0)).expect("有坐标");
        assert_eq!(from, to);
        pen = Some(to);

        /* 支撑 A 的第二条，首尾相接 */
        let (from, to) = step_pen(pen, Some(20.0), Some(10.0)).expect("有坐标");
        assert_eq!(from, (10.0, 10.0));
        pen = Some(to);

        /* 空走到支撑 B 的落点：不落料，但笔到了 */
        let (_, to) = step_pen(pen, Some(60.0), Some(40.0)).expect("有坐标");
        pen = Some(to);

        /* 支撑 B 的第一条：起点是空走落点，不是 A 的终点 */
        let (from, _) = step_pen(pen, Some(70.0), Some(40.0)).expect("有坐标");
        assert_eq!(from, (60.0, 40.0));
    }

    /// 反向：连续挤出仍然首尾相接，不能因为改成跟踪笔位就断开。
    #[test]
    fn consecutive_extrusions_stay_connected() {
        let mut pen = None;
        let mut prev_to: Option<(f64, f64)> = None;
        for (x, y) in [(1.0, 2.0), (3.0, 2.0), (3.0, 4.0), (1.0, 4.0)] {
            let (from, to) = step_pen(pen, Some(x), Some(y)).expect("有坐标");
            if let Some(p) = prev_to {
                assert_eq!(from, p, "相邻挤出必须首尾相接");
            }
            prev_to = Some(to);
            pen = Some(to);
        }
    }

    /// 只给一个轴：另一个轴沿用笔位，不能当 0。
    #[test]
    fn single_axis_move_keeps_the_other_coordinate() {
        let (from, to) = step_pen(Some((5.0, 7.0)), Some(9.0), None).expect("有坐标");
        assert_eq!(from, (5.0, 7.0));
        assert_eq!(to, (9.0, 7.0));

        let (_, to) = step_pen(Some((5.0, 7.0)), None, Some(1.0)).expect("有坐标");
        assert_eq!(to, (5.0, 1.0));
    }

    /// 两个轴都没有坐标：这条行不参与覆盖，也不改写笔位。
    #[test]
    fn move_without_xy_is_ignored() {
        assert!(step_pen(Some((5.0, 7.0)), None, None).is_none());
        assert!(step_pen(None, None, None).is_none());
    }
}
