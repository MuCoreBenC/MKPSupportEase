// pass2 —— 第二遍扫描（对照 processor/pass2.go 逐行移植）。
//
// 消耗式：`second_pass(p1: Pass1Output, ...)` 按值吃 pass1 产物（12.1，无 Option）。
// 输出为内存行序列；`.part` + rename 的落盘属 engine write 步（design §3.2/§八），
// 行为等价、少一层文件往返 —— 该偏离写入收口报告。
//
// 依赖 disk::wipe（圆盘擦拭，Task 12 随 pass2 落地，design §3.2 的
// 「wipe.go 随 pass2 落地」决定）。
#![allow(
    clippy::collapsible_if,
    clippy::needless_range_loop,
    clippy::too_many_lines,
    clippy::if_same_then_else
)]

mod revitalization;
mod support_machine;
mod support_wipe;

use std::collections::{HashMap, HashSet, VecDeque};

use crate::diag::PostprocError;
use crate::diag::messages::MessageRef;
use crate::gcode::{
    format_e, format_python_float, format_speed, format_speed_int, format_z,
    has_slicer_comment_prefix, match_slicer_comment, math_round,
};
use crate::ir::{Ir, num_strip};

use crate::postproc::disk::wipe::{
    CollisionLayer, DiskPosition, DiskWipeRequest, default_disk_wipe_options,
    generate_disk_wipe_segment,
};
use crate::postproc::offset::process_gcode_offset;
use crate::postproc::pass1::{LineSink, MM_PER_MINUTE, Pass1Output, ProcessStats};
use crate::postproc::path_role::PathFact;
use crate::postproc::{marks, tower};

pub(crate) const TOWER_SUGGESTED_LAYER_COEFF: f64 = 0.7;
pub(crate) const TOWER_MIN_LAYER_COEFF: f64 = 0.2;
/// 塔片最小层高的绝对下限：0.2 喷嘴按系数只有 0.04，按喷嘴口径仍太薄。
pub(crate) const TOWER_MIN_LAYER_HEIGHT_FLOOR: f64 = 0.06;
/// 换笔后的「多给一点」只对已经长过这个高度的塔片生效。
///
/// 比较的是 `current_layer_height` —— 那是 `; Z_HEIGHT:` 的**层顶绝对 Z**，不是层厚
/// （层厚在 `local_thickness`）。所以判据是「塔已经高过 0.4mm」，不是「这一层厚不厚」；
/// 层越薄，被它挡掉的片越多（0.08 层高时前两片都够不着）。
pub(crate) const TOWER_HEIGHT_THRESHOLD: f64 = 0.4;
pub(crate) const TOWER_FIRST_LAYER_REF: f64 = 0.2;
pub(crate) const TOWER_RETRACT_DIFF: f64 = 0.31;

/// 低于这个值的加速度才算「按短跳配的」。切片器的低加速档是 250 / 500。
pub(crate) const TOWER_TRAVEL_ACCEL_RAISE_BELOW: f64 = 1000.0;
pub const TOWER_COLLISION_KEEP_LAYERS: i64 = 5;
pub const TOWER_COLLISION_MAX_KEEP_LAYERS: i64 = 20;
pub(crate) const TOWER_COLLISION_TARGET_Z_RANGE: f64 = 0.8;
pub(crate) const TOWER_HEIGHT_COMP_OFFSET: f64 = 2.0;

/// 离塔落点只认支撑体：Bambu 官方输出写 `Support`，部分别的切片器写 `Support body`；
/// `Support interface` / `Support transition` / `Support ironing` / `Ironing` 全部排除。
fn is_support_purge_feature(trimmed: &str) -> bool {
    let rest = trimmed
        .strip_prefix("; FEATURE:")
        .or_else(|| trimmed.strip_prefix(";FEATURE:"));
    rest.is_some_and(|rest| matches!(rest.trim(), "Support" | "Support body"))
}

/// 塔片层高上限：0.7 × 喷嘴（0.4 → 0.28、0.2 → 0.14）。
///
/// 这也是切片器自己的层高上限 —— 一片再厚就不该一次打出来。
pub(crate) fn tower_max_layer_height(nozzle_diameter: f64) -> f64 {
    (TOWER_SUGGESTED_LAYER_COEFF * nozzle_diameter * 1000.0).round() / 1000.0
}

/// 塔片层高下限：0.2 × 喷嘴，但不低于 0.06（0.4 → 0.08、0.2 → 0.06）。
///
/// 比它还薄的一段并到下一层去 —— 可变层高里的细层不该把塔打成一片片薄纸。
pub(crate) fn tower_min_layer_height(nozzle_diameter: f64) -> f64 {
    let by_nozzle = (TOWER_MIN_LAYER_COEFF * nozzle_diameter * 1000.0).round() / 1000.0;
    by_nozzle.max(TOWER_MIN_LAYER_HEIGHT_FLOOR)
}

/// 塔片层高每片最多变多少：0.15 × 喷嘴（0.4 → 0.06、0.2 → 0.03）。
///
/// 这是「平滑过渡」（`wiping.tower_smooth_transition`）的唯一口径：片高可以变，
/// 但一次只走一档 —— 0.08 之后按 0.14 / 0.20 / 0.26 逐级回到上限，不再一口气
/// 跳回 0.28（见 `tower::plan::plan_smooth`）。
pub(crate) fn tower_smooth_max_step(nozzle_diameter: f64) -> f64 {
    (tower::plan::SMOOTH_STEP_COEFF * nozzle_diameter * 1000.0).round() / 1000.0
}

/// 这一趟的塔片上下限（两个口径都在这一处算，别处不要再乘一遍系数）。
pub(crate) fn tower_slice_bounds(nozzle_diameter: f64) -> tower::Bounds {
    tower::Bounds {
        min: tower_min_layer_height(nozzle_diameter),
        max: tower_max_layer_height(nozzle_diameter),
    }
}

/// 底部倒角已经爬过几个「典型层」—— 斜肋的 brim/chamfer 圈数按它递减。
///
/// 这个数**不按片序号算**：合片之后一片可能 0.24 / 0.28，按片序号递减会让底部那段
/// 实心突然高两三倍（0.08 层高时两者完全等价：`h/0.08 - 1` 就是片序号）。
fn tower_chamfer_steps(ir: &crate::ir::Ir, slice_z: f64) -> i64 {
    let typical = ir.machine.typical_layer_height.max(1e-6);
    let climb = slice_z - ir.machine.first_layer_height;
    if climb <= 0.0 {
        return 0;
    }
    ((climb / typical).round() as i64 - 1).max(0)
}

/// 一片塔的挤出比例：模板按 0.2 层高写死，先折成实际片高，再乘用户填的倍率。
///
/// 两段各管一件事，混在一起就会互相冒充：层高折算说明「这一片多厚」，
/// 用户倍率说明「塔要多硬」。报告里的 `towerExtrudeRatio` 是这两者乘完的结果。
pub(crate) fn tower_extrude_ratio(slice_h: f64, user_ratio: f64) -> f64 {
    math_round(
        math_round(slice_h / TOWER_FIRST_LAYER_REF, 3) * user_ratio,
        3,
    )
}

/// 塔层模板在参考层高（0.2mm）下的最大 E 值 / 路径长度（mm/mm）。
///
/// 模板的 E 是固定数值，pass2 再按 [`tower_extrude_ratio`] 缩放；这里取模板
/// 内所有正挤出移动里最大的 `E / 长度`（约 `0.03216`，短擦料段更大但体量可忽略），
/// 用保守上限换算实际体积流量，避免漏掉斜向长移动。
const TOWER_TEMPLATE_MAX_E_PER_MM: f64 = 0.03216;

/// 输入头（`; CONFIG_BLOCK_END` 之前）里与擦料塔流量/体积上限有关的事实。
///
/// 头部字段只在 pass2 开始扫描一次，不改变冻结的 IR JSON 结构。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TowerHeaderFacts {
    /// `filament_max_volumetric_speed`（mm³/s）；0 = 未配置、不限制。
    max_volumetric_speed_mm3_s: f64,
    /// 切片器首层流量比 `initial_layer_flow_ratio`；缺失/非正按 1.0。
    initial_layer_flow_ratio: f64,
    /// 耗材流量比 `filament_flow_ratio`；缺失/非正按 1.0。
    filament_flow_ratio: f64,
}

impl Default for TowerHeaderFacts {
    fn default() -> Self {
        Self {
            max_volumetric_speed_mm3_s: 0.0,
            initial_layer_flow_ratio: 1.0,
            filament_flow_ratio: 1.0,
        }
    }
}

impl TowerHeaderFacts {
    /// MKP 的 `tower_first_layer_flow` 是相对切片器正常流量的倍率：
    /// `1.2` 表示比模型首层再多 20%。模型首层流量同时受切片器首层流量比和耗材流量比
    /// 控制，所以塔首层有效流量也按同口径相乘，用户只改切片器即可让塔跟着变。
    fn effective_first_layer_flow(&self, tower_first_layer_flow: f64) -> f64 {
        tower_first_layer_flow * self.initial_layer_flow_ratio * self.filament_flow_ratio
    }
}

/// 解析单个流量比行（只取首个正值；缺失/0/非法 → None，由调用方保留默认 1.0）。
fn header_first_positive_ratio(trimmed: &str, key: &str) -> Option<f64> {
    let rest = trimmed.strip_prefix(key)?;
    rest.split(',')
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .find(|v| *v > 0.0)
}

/// 从输入头（`; CONFIG_BLOCK_END` 之前）读取丝材最大体积流量与流量比。
///
/// - `filament_max_volumetric_speed` 多值逗号列表取最小正值（最保守）；缺失/0/非法→0；
/// - `initial_layer_flow_ratio` / `filament_flow_ratio` 缺失/非正按 1.0；
/// - 只扫描前 5000 行，遇到配置块结束即停，避免把注释区之后的同名文本当真。
fn tower_header_facts_from_header(lines: &[String]) -> TowerHeaderFacts {
    let mut facts = TowerHeaderFacts::default();
    for text in lines.iter().take(5000) {
        let trimmed = text.trim();
        if trimmed.eq_ignore_ascii_case("; CONFIG_BLOCK_END") {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("; filament_max_volumetric_speed =") {
            for part in rest.split(',') {
                if let Ok(v) = part.trim().parse::<f64>()
                    && v > 0.0
                    && (facts.max_volumetric_speed_mm3_s <= 0.0
                        || v < facts.max_volumetric_speed_mm3_s)
                {
                    facts.max_volumetric_speed_mm3_s = v;
                }
            }
        } else if let Some(v) = header_first_positive_ratio(trimmed, "; initial_layer_flow_ratio =")
        {
            facts.initial_layer_flow_ratio = v;
        } else if let Some(v) = header_first_positive_ratio(trimmed, "; filament_flow_ratio =") {
            facts.filament_flow_ratio = v;
        }
    }
    facts
}

/// 护套每毫米路径的丝材体积（mm³/mm）：`层高 × 线距 × 流量倍率 × 用户倍率`。
///
/// 与 `tower/sheath.rs` 的 `seg_e` / `width_e` 同口径（护套的 `spacing` 不做 0.1 下限）。
fn sheath_volume_per_mm(nozzle_diameter: f64, lh: f64, flow_ratio: f64, user_ratio: f64) -> f64 {
    let line_width = nozzle_diameter * tower::LINE_WIDTH_MULTIPLIER;
    let spacing = line_width - lh * (1.0 - std::f64::consts::PI / 4.0);
    lh * spacing * flow_ratio * user_ratio
}

/// 斜肋每毫米路径的丝材体积（mm³/mm）。与 `tower/rib.rs` 的
/// `extrusion_per_mm * filament_area` 同口径（`spacing` 下限 0.1）。
fn rib_volume_per_mm(nozzle_diameter: f64, lh: f64, flow_ratio: f64, user_ratio: f64) -> f64 {
    let line_width = nozzle_diameter * tower::LINE_WIDTH_MULTIPLIER;
    let mut spacing = line_width - lh * (1.0 - std::f64::consts::PI / 4.0);
    if spacing < 0.1 {
        spacing = 0.1;
    }
    lh * spacing * flow_ratio * user_ratio
}

/// 非 0.4 喷嘴的动态模板按喷嘴比例缩放 E/mm；0.4 保持基准（既有黄金不变）。
fn template_e_scale_for_nozzle(nozzle_diameter: f64) -> f64 {
    if nozzle_diameter.is_finite() && nozzle_diameter > 0.0 {
        (nozzle_diameter / 0.4).clamp(0.25, 4.0)
    } else {
        1.0
    }
}

/// 塔层模板每毫米路径的丝材体积（mm³/mm）。
fn template_volume_per_mm(extrude_ratio: f64, nozzle_diameter: f64) -> f64 {
    let filament_area = std::f64::consts::PI * tower::FILAMENT_RADIUS * tower::FILAMENT_RADIUS;
    TOWER_TEMPLATE_MAX_E_PER_MM
        * template_e_scale_for_nozzle(nozzle_diameter)
        * extrude_ratio
        * filament_area
}

/// 按输入头 `filament_max_volumetric_speed` 给挤出进给（mm/min）封顶；
/// 上限缺失 / 非正或体积口径非法时原样返回。
fn cap_feed_by_volumetric(feed_mm_min: f64, volume_per_mm: f64, max_volumetric_mm3_s: f64) -> f64 {
    if feed_mm_min <= 0.0 || volume_per_mm <= 0.0 || max_volumetric_mm3_s <= 0.0 {
        return feed_mm_min;
    }
    feed_mm_min.min(max_volumetric_mm3_s * MM_PER_MINUTE / volume_per_mm)
}

/// 首层挤出还要不超过输入头的 `initial_layer_speed`（mm/s）；0 表示不限制。
fn cap_first_layer_feed(feed_mm_min: f64, first_layer_speed_mm_s: f64) -> f64 {
    if feed_mm_min <= 0.0 || first_layer_speed_mm_s <= 0.0 {
        feed_mm_min
    } else {
        feed_mm_min.min(first_layer_speed_mm_s * MM_PER_MINUTE)
    }
}

/// 这一趟走不走「收敛式合片」（[`tower::plan_converge`]）。
///
/// 塔只在换笔那一串里出场，所以没有涂胶的区间可以把塔打粗；但每个涂胶层都得
/// 与层顶齐平。两件事合起来就是合片 + 收口，见 `tower::plan::plan_converge`。
///
/// - `fast`（出厂档）：合片 + 收口。
/// - `custom`：按「塔层高策略」——`min` 是逐层跟随，其余（`max` / `auto`）合片。
/// - `follow`：跟着模型一层一片，`plan_layer` 的老语义。
///
/// `fast` 与 `min` 之外的档位都当合片处理：IR 里的 `fast_mode` 在 build 阶段
/// 已经被归一成 fast / follow / custom 三选一（`normalize_fast_tower_mode`），
/// 认不出的值只可能是手改过的文件。
pub(crate) fn tower_uses_converge(fast_mode: &str, custom_layer_height: &str) -> bool {
    match fast_mode {
        "follow" => false,
        "custom" => custom_layer_height != "min",
        _ => true,
    }
}

/// `towerCollisionKeepLayers`（pass2.go:39）：按层高自适应碰撞窗口容量。
pub(crate) fn tower_collision_keep_layers(typical_layer_height: f64) -> usize {
    if typical_layer_height <= 0.0 {
        return TOWER_COLLISION_KEEP_LAYERS as usize;
    }
    let n = (TOWER_COLLISION_TARGET_Z_RANGE / typical_layer_height).ceil() as i64;
    if n < TOWER_COLLISION_KEEP_LAYERS {
        TOWER_COLLISION_KEEP_LAYERS as usize
    } else if n > TOWER_COLLISION_MAX_KEEP_LAYERS {
        TOWER_COLLISION_MAX_KEEP_LAYERS as usize
    } else {
        n as usize
    }
}

/// `cachedLine`（pass2.go:60）：塔层模板行的预计算形态。
#[derive(Default, Clone)]
struct CachedLine {
    is_placeholder: bool,
    placeholder_key: &'static str,
    is_g1_with_e: bool,
    offset_applied: String,
    template_e: f64,
    template_line: String,
    is_g1_no_e: bool,
    offset_applied_ne: String,
    is_g1_f9600: bool,
    is_g1_f9600c: bool,
    is_g92_e0: bool,
    is_g1_e_static: bool,
    /// 塔模板的固定 E 行：`retract` = `G1 E-<小回抽> F5400`，`restore` = `G1 E<补回> F5400`。
    static_e_kind: &'static str,
    is_travel_f30000: bool,
    offset_applied_t: String,
    raw_line: String,
    /// 模板行语义锚点（换笔后首片 `;MoreExtrusion` 的落点）；切片器式模板全为 `None`。
    more_extrude_anchor: tower::TemplateAnchor,
    /// 切片器式密打行的速度档位（`RAMP_F <i>`）：由 pass2 按 BBS WipeSpeedMap 写 F。
    is_speed_ramp: bool,
    ramp_index: usize,
}

/// 按 `; Z_HEIGHT:` 分批，取出每层**切片器自己写过的**那个 Z 字面量。
///
/// 取哪一条：该层所有**挤出移动**里 Z 最大的那一条（`E>0` 且有 X/Y，与 Bambu 的
/// `EMoveType::Extrude` 同口径）。为什么是最大值：有斜接缝时一层的挤出 Z 是一条斜坡
/// （0.436…0.6），Bambu 的 tag 口径取的正是每层挤出 Z 的**最大**值
/// （`GCodeProcessor.cpp:4409-4421`）；塔跟着这个值走，才既落在层顶、又不改变它的层表。
///
/// 为什么必须是**原文**而不是重新格式化：`; Z_HEIGHT:` 只印 4~5 位，切片器的 `G1 Z`
/// 是 3 位，半值处两边对不上（`18.3455` 它写 `18.345`、`17.2545` 它写 `17.255`），
/// 从注释反推任何一种舍入都会错一批层；而 Bambu 的层判定容差只有 `1e-4`
/// （`libslic3r.h:52`），差 0.001 就是多一层。
///
/// 某层没有挤出移动时不补 —— 调用方退回 `; Z_HEIGHT:` 解析出来的那个值。
fn collect_layer_z_literals(lines: &[String]) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = Vec::new();
    // 模态 Z：最后一条带 Z 的移动写下的值，以及它的原文。
    let mut z: f64 = 0.0;
    let mut z_text = String::new();
    let mut relative_z = false;
    // 本层目前见过的最大挤出 Z。
    let mut best: Option<(f64, String)> = None;
    let mut layer_open = false;

    for text in lines {
        let trimmed = text.trim();
        if match_slicer_comment(trimmed, "Z_HEIGHT: ") {
            if layer_open {
                out.push(best.take().map(|(_, t)| t));
            }
            layer_open = true;
            best = None;
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        let code = trimmed.split(';').next().unwrap_or("").trim();
        let mut cmd = "";
        let mut nx = false;
        let mut ny = false;
        let mut nz: Option<&str> = None;
        let mut extrudes = false;
        for (i, tok) in code.split_whitespace().enumerate() {
            if i == 0 {
                cmd = tok;
                continue;
            }
            match tok.split_at(1) {
                ("X", _) => nx = true,
                ("Y", _) => ny = true,
                ("Z", v) if v.parse::<f64>().is_ok() => nz = Some(v),
                ("E", v) if v.parse::<f64>().is_ok_and(|e| e > 0.0) => extrudes = true,
                _ => {}
            }
        }
        if cmd == "G90" {
            relative_z = false;
            continue;
        }
        if cmd == "G91" {
            relative_z = true;
            continue;
        }
        if !matches!(cmd, "G0" | "G1" | "G2" | "G3") {
            continue;
        }
        if let Some(v) = nz {
            let parsed = v.parse::<f64>().unwrap_or(z);
            z = if relative_z { z + parsed } else { parsed };
            z_text = v.to_string();
        }
        if !extrudes || !(nx || ny) {
            continue;
        }
        if best.as_ref().is_none_or(|(top, _)| z > *top) && !z_text.is_empty() {
            best = Some((z, z_text.clone()));
        }
    }
    if layer_open {
        out.push(best.map(|(_, t)| t));
    }
    out
}

/// 材料与换笔调度预扫描结果（pass2 一次性只读算出）。
struct MaterialState {
    /// T 槽号（0 起）→ 材料类别（大写）。
    slot_materials: HashMap<usize, String>,
    /// 实际用到的材料类别（有序去重）。
    categories: Vec<String>,
    /// BBS `get_wall_filament_for_all_layer` 选出的固定外墙耗材类别。
    wall_category: String,
    /// 换笔前一层 + 换笔当层的层顶 z key（`support_wipe::z_key`）。
    dense_layers: HashSet<i64>,
    /// 每层实际出现的材料类别（按 `; Z_HEIGHT:` 顺序，对齐 `layer_tops`）。
    layer_categories: Vec<HashSet<String>>,
    /// 每层每个材料块是否活跃（真实 used）。
    layer_active_blocks: Vec<Vec<bool>>,
    /// 每层每个材料块的填充样式（按需 BBS Solid / Contact / Contact_UP / 换笔密打 / 普通 U-W / 稀疏）。
    layer_styles: Vec<Vec<tower::BlockFillStyle>>,
}

/// 行首 `T<0..=16>` 才算正常耗材槽；`T1000` 等切片器特殊指令不算。
fn parse_tool_slot_command(line: &str) -> Option<usize> {
    let code = line.trim();
    let code = code.split(';').next()?.trim();
    let rest = code.strip_prefix('T')?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let slot: usize = rest.parse().ok()?;
    (slot <= 16).then_some(slot)
}

/// 带 X/Y 且 E 为正的挤出移动（G1/G2/G3），用于判断本层真正用到的材料类别。
fn is_positive_xy_extrusion(line: &str) -> bool {
    let code = line.trim().split(';').next().unwrap_or("").trim();
    let mut parts = code.split_whitespace();
    let Some(g) = parts.next() else {
        return false;
    };
    if !matches!(g, "G1" | "G2" | "G3") {
        return false;
    }
    let mut has_x = false;
    let mut has_y = false;
    let mut e_pos = false;
    for tok in parts {
        if tok.starts_with('X') {
            has_x = tok[1..].parse::<f64>().is_ok();
        } else if tok.starts_with('Y') {
            has_y = tok[1..].parse::<f64>().is_ok();
        } else if let Some(v) = tok.strip_prefix('E') {
            if let Ok(val) = v.parse::<f64>() {
                e_pos = val > 0.0;
            }
        }
    }
    has_x && has_y && e_pos
}

fn material_for_slot_map(
    slot_materials: &HashMap<usize, String>,
    slot: usize,
    fallback: &str,
) -> String {
    slot_materials
        .get(&slot)
        .cloned()
        .unwrap_or_else(|| fallback.to_string())
}

fn add_layer_material_counts(
    layer_slots: &HashSet<usize>,
    slot_materials: &HashMap<usize, String>,
    fallback: &str,
    slot_counts: &mut HashMap<usize, usize>,
    category_counts: &mut HashMap<String, usize>,
) {
    let mut seen_categories: HashSet<String> = HashSet::new();
    for &slot in layer_slots {
        *slot_counts.entry(slot).or_insert(0) += 1;
        seen_categories.insert(material_for_slot_map(slot_materials, slot, fallback));
    }
    for cat in seen_categories {
        *category_counts.entry(cat).or_insert(0) += 1;
    }
}

/// 一次扫描得到：槽→材料、材料类别、固定外墙耗材槽、换笔前/当层集合。
fn precompute_material_state(
    ir_data: &Ir,
    pass1_lines: &[String],
    glue_tops: &[f64],
) -> MaterialState {
    let fallback = {
        let t = ir_data.filament.filament_type.trim().to_ascii_uppercase();
        if t.is_empty() {
            "UNKNOWN".to_string()
        } else {
            t
        }
    };
    let facts = crate::postproc::material_facts::read_material_facts_lines(
        pass1_lines.iter().map(String::as_str),
    );
    let mut slot_materials: HashMap<usize, String> = HashMap::new();
    for slot in &facts.slots {
        if slot.slot == 0 || slot.slot > 16 {
            continue;
        }
        let mat = slot.material_type.trim().to_ascii_uppercase();
        if !mat.is_empty() {
            slot_materials.insert(slot.slot - 1, mat);
        }
    }
    if slot_materials.is_empty() {
        slot_materials.insert(0, fallback.clone());
    }
    let mut categories: Vec<String> = slot_materials.values().cloned().collect();
    categories.sort();
    categories.dedup();
    if categories.is_empty() {
        categories.push(fallback.clone());
    }

    let mut current_slot = 0usize;
    let mut layer_active = false;
    let mut layer_slots: HashSet<usize> = HashSet::new();
    let mut slot_counts: HashMap<usize, usize> = HashMap::new();
    let mut category_counts: HashMap<String, usize> = HashMap::new();
    let mut layer_tops: Vec<f64> = Vec::new();
    let mut layer_categories: Vec<HashSet<String>> = Vec::new();
    let mut layer_used_categories: Vec<HashSet<String>> = Vec::new();
    let mut layer_used_slots: HashSet<usize> = HashSet::new();
    let category_set = |slots: &HashSet<usize>,
                        slot_materials: &HashMap<usize, String>,
                        fallback: &str|
     -> HashSet<String> { slots.iter().map(|&s| material_for_slot_map(slot_materials, s, fallback)).collect() };
    let finish_layer = |layer_active: bool,
                        layer_slots: &HashSet<usize>,
                        layer_used_slots: &HashSet<usize>,
                        slot_materials: &HashMap<usize, String>,
                        fallback: &str,
                        layer_categories: &mut Vec<HashSet<String>>,
                        layer_used_categories: &mut Vec<HashSet<String>>,
                        slot_counts: &mut HashMap<usize, usize>,
                        category_counts: &mut HashMap<String, usize>| {
        if !layer_active {
            return;
        }
        add_layer_material_counts(
            layer_slots,
            slot_materials,
            fallback,
            slot_counts,
            category_counts,
        );
        layer_categories.push(category_set(layer_slots, slot_materials, fallback));
        let used = if layer_used_slots.is_empty() {
            category_set(layer_slots, slot_materials, fallback)
        } else {
            category_set(layer_used_slots, slot_materials, fallback)
        };
        layer_used_categories.push(used);
    };
    for text in pass1_lines {
        let trimmed = text.trim();
        if match_slicer_comment(trimmed, "Z_HEIGHT: ") {
            finish_layer(
                layer_active,
                &layer_slots,
                &layer_used_slots,
                &slot_materials,
                &fallback,
                &mut layer_categories,
                &mut layer_used_categories,
                &mut slot_counts,
                &mut category_counts,
            );
            layer_active = true;
            layer_slots.clear();
            layer_used_slots.clear();
            layer_slots.insert(current_slot);
            if let Some(&n) = num_strip(trimmed).first() {
                layer_tops.push(n);
            }
        } else if let Some(slot) = parse_tool_slot_command(trimmed) {
            current_slot = slot;
            if layer_active {
                layer_slots.insert(slot);
            }
        } else if layer_active && is_positive_xy_extrusion(trimmed) {
            layer_used_slots.insert(current_slot);
        }
    }
    finish_layer(
        layer_active,
        &layer_slots,
        &layer_used_slots,
        &slot_materials,
        &fallback,
        &mut layer_categories,
        &mut layer_used_categories,
        &mut slot_counts,
        &mut category_counts,
    );

    // BBS get_wall_filament_for_all_layer：先出现层数最多的材料类别，
    // 再类内出现层数最多的耗材槽；并列取名称/槽号较小者，保证可复现。
    let mut wall_slot = slot_materials.keys().copied().min().unwrap_or(0);
    let mut best_cat: Option<String> = None;
    let mut best_cat_count = 0usize;
    let mut cat_names: Vec<&String> = category_counts.keys().collect();
    cat_names.sort();
    for cat in cat_names {
        let c = category_counts[cat];
        if c > best_cat_count {
            best_cat_count = c;
            best_cat = Some(cat.clone());
        }
    }
    if let Some(cat) = best_cat.as_deref() {
        let mut candidates: Vec<usize> = slot_materials
            .iter()
            .filter(|(_, m)| m.as_str() == cat)
            .map(|(&s, _)| s)
            .collect();
        candidates.sort_unstable();
        let mut best_slot_count = 0usize;
        for s in candidates {
            let c = slot_counts.get(&s).copied().unwrap_or(0);
            if c > best_slot_count {
                best_slot_count = c;
                wall_slot = s;
            }
        }
    }

    let mut dense_layers: HashSet<i64> = HashSet::new();
    for (i, z) in layer_tops.iter().copied().enumerate() {
        if glue_tops
            .iter()
            .any(|g| (g - z).abs() <= tower::plan::GLUE_STOP_EPS)
        {
            dense_layers.insert(support_wipe::z_key(z));
            if i > 0 {
                dense_layers.insert(support_wipe::z_key(layer_tops[i - 1]));
            }
        }
    }

    let wall_category = material_for_slot_map(&slot_materials, wall_slot, &fallback);

    // BBS generate_wipe_tower_blocks(add_solid_flag=true) 的按需口径：
    // - 真正 used 的块：类别刚开始使用 → Contact（20mm/s 慢速实心），下一层仍用 → Contact_UP；
    //   MKP 换笔前/当层 → DenseRamp；普通活跃层 → SerpentineNormal（连续 U/W 蛇形）。
    // - 未用块：默认 Sparse（闭合块边界 + 竖直格线）；仅未来 1..=4 层内将启用时提前 Solid。
    let layer_count = layer_categories
        .len()
        .min(layer_tops.len())
        .min(layer_used_categories.len());
    let block_count = categories.len().max(1);
    let mut layer_styles: Vec<Vec<tower::BlockFillStyle>> =
        vec![vec![tower::BlockFillStyle::Sparse; block_count]; layer_count];
    let mut layer_active_blocks: Vec<Vec<bool>> = vec![vec![false; block_count]; layer_count];
    for (ci, cat) in categories.iter().enumerate().take(block_count) {
        let used: Vec<bool> = (0..layer_count)
            .map(|i| layer_used_categories[i].contains(cat))
            .collect();
        for i in 0..layer_count {
            layer_active_blocks[i][ci] = used[i];
        }
        let mut types = vec![0u8; layer_count]; // 0 Normal, 1 Contact, 2 Solid, 3 Contact_UP
        // 未用块：未来 1..=4 层内会启用 → 提前 Solid 铺垫。
        for i in 0..layer_count {
            if !used[i]
                && (1..=4).any(|k| {
                    i + k < layer_count && used[i + k]
                })
            {
                types[i] = 2;
            }
        }
        // 活跃块：刚开始用的切换层 → Contact；上一层 Contact 且本层继续活跃 → Contact_UP。
        for i in 0..layer_count {
            if i > 0 && used[i] && !used[i - 1] {
                types[i] = 1;
            } else if i > 0 && types[i - 1] == 1 && used[i] {
                types[i] = 3;
            }
        }
        for i in 0..layer_count {
            let dense = dense_layers.contains(&support_wipe::z_key(layer_tops[i]));
            layer_styles[i][ci] = if used[i] {
                match types[i] {
                    1 | 3 => tower::BlockFillStyle::SlowSolid,
                    _ if dense => tower::BlockFillStyle::DenseRamp,
                    // 普通层一律稀疏竖格（由 wall 材料 PETG 打），PLA 只在密层/接触层出现。
                    _ => tower::BlockFillStyle::Sparse,
                }
            } else if types[i] == 2 {
                tower::BlockFillStyle::Solid
            } else {
                tower::BlockFillStyle::Sparse
            };
        }
    }

    MaterialState {
        slot_materials,
        categories,
        wall_category,
        dense_layers,
        layer_categories,
        layer_active_blocks,
        layer_styles,
    }
}

/// 塔片模板缓存：
/// - 十字：默认 1 份，随机起点时 4 个 90° 旋转版本；
/// - 切片器式：按层动态生成块计划（不再预缓存所有块组合）。
enum TowerLayerCache {
    Cross {
        variants: Vec<Vec<CachedLine>>,
        random_start: bool,
    },
    Slicer,
}

impl TowerLayerCache {
    fn pick_cross_rotation(
        &self,
        forced_rotation: Option<u8>,
        slice_seq: usize,
    ) -> &[CachedLine] {
        match self {
            Self::Cross {
                variants,
                random_start,
            } => {
                let idx = if let Some(rot) = forced_rotation {
                    if variants.len() == 4 {
                        (rot % 4) as usize
                    } else {
                        0
                    }
                } else if *random_start && variants.len() == 4 {
                    random_rotation_for_slice(slice_seq) as usize
                } else {
                    0
                };
                &variants[idx]
            }
            Self::Slicer => &[],
        }
    }
}

/// 每片塔片的确定性随机旋转档（固定盐值的 splitmix64，取模 4）。
/// 不消费 `get_pseudo_random()` 的全局序列，避免挪动擦嘴伪随机取值。
fn random_rotation_for_slice(slice_seq: usize) -> u8 {
    let mut z = (slice_seq as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z % 4) as u8
}

/// 十字塔随机落笔：打印点（塔片旋转档/起笔臂）随机四向；落点（Prepare 回塔的
/// 定位臂）取塔自身与打印点相邻的两侧之一，并在相邻两侧间交替随机，不再固定南中。
/// 返回 `(打印点旋转档, 落点旋转档)`；两档相差 ±1（相邻），不相等也不相对。
fn choose_cross_rotations(slice_seq: usize, last_landing: Option<u8>) -> (u8, u8) {
    let print_rot = random_rotation_for_slice(slice_seq) % 4;
    let adjacent = [(print_rot + 1) % 4, (print_rot + 3) % 4];
    let pick = (random_rotation_for_slice(slice_seq.wrapping_add(0xA5A5)) % 2) as usize;
    let mut landing = adjacent[pick];
    if last_landing == Some(landing) {
        landing = adjacent[1 - pick];
    }
    (print_rot, landing)
}

fn precompute_tower_layers(
    ir_data: &Ir,
    final_tower_height: f64,
    block_count: usize,
) -> Result<TowerLayerCache, PostprocError> {
    let style = tower::TowerStyle::from_ir(&ir_data.tower.tower_style);
    match style {
        tower::TowerStyle::Cross => {
            let random_start = ir_data.tower.cross_random_start;
            let rotations: &[u8] = if random_start { &[0, 1, 2, 3] } else { &[0] };
            let mut variants = Vec::with_capacity(rotations.len());
            for &rot in rotations {
                variants.push(precompute_tower_layer(
                    ir_data,
                    final_tower_height,
                    style,
                    rot,
                )?);
            }
            Ok(TowerLayerCache::Cross {
                variants,
                random_start,
            })
        }
        tower::TowerStyle::Slicer => {
            let _ = block_count;
            Ok(TowerLayerCache::Slicer)
        }
    }
}

/// `precomputeTowerLayer`（pass2.go:79），按样式与旋转档预计算一份模板缓存。
fn precompute_tower_layer(
    ir_data: &Ir,
    final_tower_height: f64,
    style: tower::TowerStyle,
    rotation: u8,
) -> Result<Vec<CachedLine>, PostprocError> {
    let template_lines = tower::layer_lines(style, ir_data.machine.nozzle_diameter, rotation);
    precompute_cached_lines(ir_data, final_tower_height, &template_lines)
}

fn precompute_cached_lines(
    ir_data: &Ir,
    final_tower_height: f64,
    template_lines: &[tower::LayerLine],
) -> Result<Vec<CachedLine>, PostprocError> {
    let bbox = tower::calculate_tower_bbox(
        &ir_data.wiping.outer_structure,
        ir_data.sheath.base_expand,
        ir_data.rib.extra_length,
        ir_data.rib.width,
        final_tower_height,
        ir_data.machine.nozzle_diameter,
        ir_data.machine.first_layer_height,
    );
    let x_off = ir_data.wiping.wiper_x - bbox.min_x;
    let y_off = ir_data.wiping.wiper_y - bbox.min_y;
    let mut result = Vec::with_capacity(template_lines.len());
    for tpl in template_lines {
        let tpl_line = &tpl.text;
        let mut cl = CachedLine::default();
        if let Some(rest) = tpl_line.strip_prefix("RAMP_F ") {
            cl.is_speed_ramp = true;
            cl.ramp_index = rest.trim().parse().unwrap_or(0);
        } else if tpl_line.contains("G1 F9600C") {
            cl.is_g1_f9600c = true;
        } else if tpl_line.contains("G1 F9600") {
            cl.is_g1_f9600 = true;
        } else if tpl_line.contains("TOWER_ZP_ST") {
            cl.raw_line = tpl_line.clone();
        } else if tpl_line.contains("NOZZLE_HEIGHT_ADJUST") {
            cl.is_placeholder = true;
            cl.placeholder_key = "NOZZLE_HEIGHT_ADJUST";
        } else if tpl_line.contains("EXTRUDER_REFILL") {
            cl.is_placeholder = true;
            cl.placeholder_key = "EXTRUDER_REFILL";
        } else if tpl_line.contains("EXTRUDER_RETRACT") {
            cl.is_placeholder = true;
            cl.placeholder_key = "EXTRUDER_RETRACT";
        } else if tpl_line.contains("G1 E-.21 F5400") {
            cl.is_g1_e_static = true;
            cl.static_e_kind = "retract";
        } else if tpl_line.contains("G1 E.3 F5400") {
            cl.is_g1_e_static = true;
            cl.static_e_kind = "restore";
        } else if tpl_line.contains("G92 E0") {
            cl.is_g92_e0 = true;
        } else if tpl_line.contains("G1 ") && tpl_line.contains("F30000") {
            cl.is_travel_f30000 = true;
            cl.offset_applied_t = process_gcode_offset(
                tpl_line,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Tower,
                ir_data,
            )?;
        } else if tpl_line.contains("G1 ") && tpl_line.contains('E') {
            cl.is_g1_with_e = true;
            cl.template_line = tpl_line.trim().to_string();
            cl.more_extrude_anchor = tpl.anchor;
            if let Some(e_idx) = tpl_line.rfind('E') {
                let mut e_str = &tpl_line[e_idx + 1..];
                if let Some(space_idx) = e_str.find(' ') {
                    e_str = &e_str[..space_idx];
                }
                if let Ok(v) = e_str.parse::<f64>() {
                    cl.template_e = v;
                }
            }
            cl.offset_applied = process_gcode_offset(
                tpl_line,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Tower,
                ir_data,
            )?;
        } else if tpl_line.contains("G1 ") {
            cl.is_g1_no_e = true;
            cl.offset_applied_ne = process_gcode_offset(
                tpl_line,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Tower,
                ir_data,
            )?;
        } else {
            cl.raw_line = tpl_line.clone();
        }
        result.push(cl);
    }
    Ok(result)
}

/// 把切片器模板行渲染成带偏移/速度/E 缩放的最终 G-code 行（slicer 专用）。
#[allow(clippy::too_many_arguments)]
fn render_slicer_template(
    ir: &Ir,
    template_lines: &[tower::LayerLine],
    slice_z: f64,
    ratio: f64,
    template_volume_per_mm: f64,
    max_vol: f64,
    x_off: f64,
    y_off: f64,
    small_retract: f64,
    small_restore: f64,
) -> Result<Vec<String>, PostprocError> {
    let mut out = Vec::with_capacity(template_lines.len());
    let ramp_enabled = ir.tower.tower_speed_ramp;
    let target = ir.wiping.tower_print_speed * MM_PER_MINUTE;
    let slow_speed = ir
        .wiping
        .tower_print_speed
        .min(ir.tower.glue_layer_speed)
        * MM_PER_MINUTE;
    for ll in template_lines {
        let t = ll.text.as_str();
        let trimmed = t.trim();
        if let Some(rest) = trimmed.strip_prefix("RAMP_F ") {
            let idx = rest.trim().parse::<usize>().unwrap_or(0);
            let raw = if ramp_enabled {
                match idx {
                    0 => 0.33 * target,
                    1 => 0.375 * target,
                    2 => 0.458 * target,
                    3 => 0.875 * target,
                    _ => target.min(0.875 * target + 50.0),
                }
            } else {
                slow_speed
            };
            let speed = cap_feed_by_volumetric(raw, template_volume_per_mm, max_vol);
            out.push(format!("G1 F{}", format_speed_int(speed)));
        } else if trimmed == "SLOW_F" {
            let speed = cap_feed_by_volumetric(20.0 * MM_PER_MINUTE, template_volume_per_mm, max_vol);
            out.push(format!("G1 F{}", format_speed_int(speed)));
        } else if trimmed.contains("G1 F9600") {
            let speed = cap_feed_by_volumetric(target, template_volume_per_mm, max_vol);
            out.push(format!("G1 F{}", format_speed_int(speed)));
        } else if trimmed.contains("NOZZLE_HEIGHT_ADJUST") {
            out.push(format!("G1 Z{};Tower Z", format_z(slice_z)));
        } else if trimmed.contains("EXTRUDER_REFILL") {
            out.push("G92 E0".into());
            out.push(format!(
                "G1 E{}",
                format_e(ir.machine.retract_length)
            ));
            out.push("G92 E0".into());
        } else if trimmed.contains("EXTRUDER_RETRACT") {
            out.push("G92 E0".into());
            out.push(format!(
                "G1 E-{}",
                format_e(math_round(
                    (ir.machine.retract_length - TOWER_RETRACT_DIFF).abs(),
                    3
                ))
            ));
            out.push("G92 E0".into());
        } else if trimmed.contains("G1 E-.21 F5400") {
            let mag = crate::gcode::format_float(small_retract);
            let mag = mag.strip_prefix('0').unwrap_or(&mag);
            out.push(format!("G1 E-{mag} F5400"));
        } else if trimmed.contains("G1 E.3 F5400") {
            let mag = crate::gcode::format_float(small_restore);
            let mag = mag.strip_prefix('0').unwrap_or(&mag);
            out.push(format!("G1 E{mag} F5400"));
        } else if trimmed == "G92 E0" {
            out.push("G92 E0".into());
        } else if trimmed.starts_with("G1 ") && trimmed.contains("F30000") {
            let offset = process_gcode_offset(
                trimmed,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Tower,
                ir,
            )?;
            let replaced = offset.replacen(
                "F30000",
                &format!("F{}", (ir.tower.travel_speed * MM_PER_MINUTE) as i64),
                1,
            );
            out.push(replaced);
        } else if trimmed.starts_with("G1 ") && trimmed.contains('E') {
            let offset = process_gcode_offset(
                trimmed,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Tower,
                ir,
            )?;
            let template_e = trimmed
                .split_whitespace()
                .find_map(|tok| tok.strip_prefix('E').and_then(|v| v.parse::<f64>().ok()))
                .unwrap_or(0.0);
            let new_e = crate::gcode::format_e_value(math_round(template_e * ratio, 5));
            out.push(replace_template_e_value(&offset, &new_e));
        } else if trimmed.starts_with("G1 ") {
            let offset = process_gcode_offset(
                trimmed,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Tower,
                ir,
            )?;
            out.push(offset);
        } else {
            out.push(t.to_string());
        }
    }
    Ok(out)
}

/// `scaleCachedEValue`（pass2.go:148）。
fn scale_cached_e_value(line: &str, template_e: f64, ratio: f64) -> String {
    let Some(e_idx) = line.rfind('E') else {
        return line.to_string();
    };
    let new_e = math_round(template_e * ratio, 5);
    let e_str = crate::gcode::format_e_value(new_e);
    format!("{}{}", &line[..e_idx + 1], e_str)
}

/// 把模板行里的 E 值换成新值，其余 token 原样保留。
fn replace_template_e_value(line: &str, new_e: &str) -> String {
    let Some(e_idx) = line.rfind(" E") else {
        return line.to_string();
    };
    let value_start = e_idx + 2;
    let rest = &line[value_start..];
    let end = rest
        .find(' ')
        .map(|i| value_start + i)
        .unwrap_or(line.len());
    format!("{}E{}{}", &line[..=e_idx], new_e, &line[end..])
}

/// 未来碰撞层（pass2.go:55）：预扫描收集的单层碰撞墙体。
struct FutureCollisionLayer {
    z_height: f64,
    wall_lines: Vec<String>,
}

/// pass2 产物：行序列 + 最终塔高（engine write 步消费）。
pub struct Pass2Output {
    pub lines: Vec<String>,
    pub tower_height: f64,
}

/// pass2 全部可变状态的载体（Go 用闭包共享，Rust 用结构体方法）。
/// 等待在墙耗材类别活跃段发射的墙/斜肋段（已含安全抬 Z/回塔/离塔包装）。
struct PendingWall {
    lines: Vec<String>,
    loop_layer: usize,
    wall_category: String,
}

struct Ctx<'a> {
    sink: LineSink,
    recent_lines: VecDeque<String>,
    ir_data: &'a mut Ir,
    /// 无稀疏层调度（开关打开且场景适用时由管线传入；`None` = 原路径一字不动）。
    compact: Option<&'a crate::postproc::compact_tower::CompactSchedule>,
    toml_machine: &'a str,
    last_key: f64,
    tower_bbox: tower::TowerBBox,
    /// 输入头解析出的塔流量/体积上限事实（只读一次）。
    header_facts: TowerHeaderFacts,

    current_layer_height: f64,
    last_layer_height: f64,
    /// **塔顶 Z**：最后一片塔实际打到的 Z（换笔 / 遮嘴那几句从这里下探擦嘴）。
    ///
    /// 它跟 [`Self::last_tower_z`] 同步推进。塔一律打在
    /// [`Self::current_layer_height`]（本层模型层顶）。为什么不能各打各的：
    /// Bambu Studio 的预览按「挤出移动的 Z」数层（`AdvancedRenderer.cpp:947-960`），
    /// 开斜接缝时取每层挤出 Z 的最大值（`GCodeProcessor.cpp:4409-4421`）。
    /// 塔比模型层低一截会把本层 Z 拉低，高出去会把本层顶高 —— 两种都会让
    /// 预览的层表与内容对不上。
    nominal_tower_height: f64,
    /// 上一片塔打到的模型层顶（算这一层要长多少、每片多厚用）。
    last_tower_z: f64,
    /// 上一片塔的**实际厚度**：平滑过渡按它限速，一片只走一档
    /// （见 `tower::plan::plan_smooth`）。首层底盘的厚度就是它的起点。
    last_tower_h: f64,
    /// 每层**切片器自己写过的**那个 Z 字面量（见 [`collect_layer_z_literals`]）。
    layer_z_literals: Vec<Option<String>>,
    /// 现在走到第几层（`; Z_HEIGHT:` 的序号，从 0 起）。
    layer_seq: usize,
    first_layer_tower_flag: bool,
    /// 首层塔已确认要发射，但要等第一层 `; LAYER_HEIGHT:` 层头写出后再落笔：
    /// 提前写会让预览把塔归到层头之前，层高显示成默认 0.30。
    pending_first_layer_tower: bool,
    first_layer_flag: bool,
    remove_g3_flag: bool,
    allow_print_flag: bool,
    remove_wrap_detect_flag: bool,
    remove_timelapse_flag: bool,
    local_thickness: f64,
    adjust_support_flag: bool,
    switch_tower_type: i64,
    pen_change_flag: bool,
    more_extrude_flag: bool,
    /// 刚换过笔：这一片的降速与外鞘都看它。
    ///
    /// 不能用 `switch_tower_type == 1` 代替 —— 那个计数器初值 0、每出一片自增一次，
    /// 打完第一片自然就是 1，第 2 片会被误判成「刚换过笔」。
    after_swap: bool,
    /// 刚写完离塔行：下一条 `M204 S…` 要抬到 [`TOWER_TRAVEL_ACCEL_FLOOR`]。
    accel_floor_pending: bool,
    /// 刚写完离塔行：下一条横跨回模型的 `G1 X…`（原文无 F）要补中转速度。
    transfer_speed_pending: bool,
    corner_extra_flow_active: bool,
    append_support_flag: bool,
    add_collision_line_flag: bool,
    bottom_glue_inserted_this_layer: bool,
    skip_slicer_wipe: bool,
    first_layer_model_finished_flag: bool,
    end_gcode_started: bool,
    end_gcode_timelapse_block: bool,

    supports: Vec<String>,
    collision_walls: Vec<String>,
    collision_check: Vec<CollisionLayer>,
    disk_history: Vec<crate::postproc::disk::wipe::DiskHistoryEntry>,
    last_selected_disk: Option<DiskPosition>,
    pending_paint_lines: Vec<String>,
    pending_finish_lines: Vec<String>,
    tower_layers: TowerLayerCache,
    /// 已输出过多少片塔片（随机起点按这个序号取旋转档，从 0 起）。
    tower_slice_seq: usize,
    /// 切片器式塔：当前活跃 T 槽、槽→材料、材料类别与材料块数。
    slot_materials: HashMap<usize, String>,
    material_categories: Vec<String>,
    current_tool_slot: usize,
    /// 固定外墙耗材类别。
    wall_category: String,
    /// MKP 换笔前一层 + 换笔当层的层顶 z key（只有这些层密打）。
    tower_dense_layers: HashSet<i64>,
    /// 每层材料类别使用情况（BBS Solid/Contact 预扫结果）。
    layer_categories: Vec<HashSet<String>>,
    /// 每层每个材料块的填充样式。
    layer_styles: Vec<Vec<tower::BlockFillStyle>>,
    /// 每层每个材料块是否真正活跃使用。
    layer_active_blocks: Vec<Vec<bool>>,
    /// 最终塔高（生成护套/斜肋用）。
    final_tower_height: f64,
    /// 延迟到同层匹配墙耗材段发射的墙/斜肋段。
    pending_wall: Option<PendingWall>,
    /// 上一层提前打好的下一层材料块掩码：`(目标层号, 已打块掩码)`。
    preprinted: Option<(usize, Vec<bool>)>,
    /// 十字塔随机起点：下一片塔片强制使用的打印点旋转档。
    pending_cross_rotation: Option<u8>,
    /// 上一次十字塔落点旋转档，用于相邻两侧交替随机。
    last_cross_rotation: Option<u8>,
    future_collision_layers: Vec<FutureCollisionLayer>,
    /// 小阳台台阶计划：按层 z（[`support_wipe::z_key`]）查该层要插入的台阶。
    balcony_steps: HashMap<i64, Vec<support_wipe::BalconyStep>>,
    /// 离塔回擦计划：按离塔层 z（[`support_wipe::z_key`]）查顶层回擦段。
    balcony_wipes: HashMap<i64, support_wipe::WipeSegment>,
    /// 小面积跳过塔片的擦料台计划：按层 z 查擦料段。
    balcony_pads: HashMap<i64, support_wipe::PadSegment>,

    /// 塔上润笔触发事件表（pass1 登记）：提前打准备垫与换笔后按蹭的象限来源。
    tower_prime_events: Vec<crate::postproc::prime_plan::TowerPrimeEvent>,
    /// 切片器原文当前生效的 `; FEATURE:` 名（MKP 自己写的塔块 `Inner wall` 不进这里）。
    ///
    /// 塔块写了自己的 `; FEATURE: Inner wall`（要那个黄），而原文回到模型段时
    /// 并不重发 FEATURE（Bambu 只在"变了"时才写）—— 预览就会把整段模型算成内墙。
    /// 塔块结束时用这一格把上下文还回去。
    slicer_feature: Option<String>,
}

const MAX_RECENT_LINES: usize = 500;

impl<'a> Ctx<'a> {
    fn write_line(&mut self, line: &str) {
        self.observe_tool_slot(line);
        self.sink.push_str(line);
        self.recent_lines.push_back(line.to_string());
        if self.recent_lines.len() > MAX_RECENT_LINES {
            self.recent_lines.pop_front();
        }
    }

    /// 透传行专用：行**已经**是 owned（`read_next` 交出来的原行）——
    /// sink 直接接管，recent 只留一份副本。语义与 [`Self::write_line`] 逐字相同，
    /// 少一次「先 `to_string` 进 sink、再 `to_string` 进 recent」里的第一份分配。
    fn write_line_owned(&mut self, line: String) {
        self.observe_tool_slot(&line);
        self.recent_lines.push_back(line.clone());
        if self.recent_lines.len() > MAX_RECENT_LINES {
            self.recent_lines.pop_front();
        }
        self.sink.push_owned(line);
    }

    /// 状态机：写出流里遇到 `T<0..=16>` 就记住当前活跃耗材槽。
    fn observe_tool_slot(&mut self, line: &str) {
        if let Some(slot) = parse_tool_slot_command(line) {
            self.current_tool_slot = slot;
        }
    }

    fn material_for_slot(&self, slot: usize) -> String {
        let fallback = {
            let t = self
                .ir_data
                .filament
                .filament_type
                .trim()
                .to_ascii_uppercase();
            if t.is_empty() {
                "UNKNOWN".to_string()
            } else {
                t
            }
        };
        self.slot_materials.get(&slot).cloned().unwrap_or(fallback)
    }

    fn current_material(&self) -> String {
        self.material_for_slot(self.current_tool_slot)
    }

    fn write_lines(&mut self, lines: &[String]) {
        for l in lines {
            self.write_line(l);
        }
    }

    /// 延迟墙段：当前活跃耗材类别进入墙类别时发射；force 在层切换前兜底。
    fn flush_pending_wall(&mut self, force: bool) {
        let Some(p) = self.pending_wall.as_ref() else {
            return;
        };
        let cur_cat = self.current_material();
        if !force && cur_cat != p.wall_category {
            return;
        }
        let p = self.pending_wall.take().expect("pending wall checked");
        let _ = p.loop_layer;
        self.write_lines(&p.lines);
    }

    fn slicer_rb_lines(
        &self,
        slice_z: f64,
        slice_h: f64,
        layer_top_z: f64,
    ) -> Result<Vec<String>, PostprocError> {
        let mut out = Vec::new();
        let nozzle_diameter = self.ir_data.machine.nozzle_diameter;
        let should_gen_rib = self.ir_data.wiping.outer_structure == "rib";
        let mut should_gen_sheath = true;
        match self.ir_data.tower.fast_mode.as_str() {
            "fast" => should_gen_sheath = self.after_swap,
            "follow" => should_gen_sheath = true,
            "custom" => match self.ir_data.tower.wipe_mode.as_str() {
                "on" => should_gen_sheath = true,
                "off" => should_gen_sheath = false,
                "auto" => should_gen_sheath = self.after_swap,
                _ => should_gen_sheath = self.after_swap,
            },
            _ => {}
        }
        let tower_safe_base = if self.compact.is_some() {
            slice_z
        } else {
            layer_top_z
        };
        let layer_count = self.ir_data.tower.layer_count;
        if should_gen_sheath {
            let sheath_flow = if layer_count == 0 {
                self.effective_first_layer_flow()
            } else {
                1.0
            };
            let sheath_speed = cap_feed_by_volumetric(
                self.ir_data.tower.sheath_speed * MM_PER_MINUTE,
                sheath_volume_per_mm(
                    nozzle_diameter,
                    slice_h,
                    sheath_flow,
                    self.ir_data.wiping.tower_extrude_ratio,
                ),
                self.header_facts.max_volumetric_speed_mm3_s,
            );
            let sheath_lines = tower::generate_sheath_gcode(
                layer_count,
                slice_z,
                slice_h,
                self.ir_data.machine.first_layer_height,
                self.ir_data.wiping.wiper_x,
                self.ir_data.wiping.wiper_y,
                self.ir_data.machine.travel_speed * MM_PER_MINUTE,
                sheath_speed,
                self.ir_data.machine.retract_length,
                nozzle_diameter,
                self.ir_data.wiping.outer_structure.as_str(),
                self.ir_data.sheath.base_expand,
                self.ir_data.sheath.enable_height,
                self.ir_data.sheath.converge_layers,
                self.ir_data.sheath.wall_width,
                self.final_tower_height,
                1.0,
                tower_safe_base,
                self.ir_data.tower.safe_z_offset,
                self.tower_bbox.min_x,
                self.tower_bbox.min_y,
                self.ir_data.wiping.tower_extrude_ratio,
                self.ir_data.tower.leave_wipe_speed * MM_PER_MINUTE,
                self.leave().spiral_lift_speed.unwrap_or(0.0) * MM_PER_MINUTE,
                &self.leave().wipe_retract_mode.clone().unwrap_or_default(),
                self.leave().wipe_retract_amount.unwrap_or(0.38),
                self.leave().swap_spiral_accel.unwrap(),
            );
            if let Some(lines) = sheath_lines.filter(|l| !l.is_empty()) {
                out.extend(lines);
            }
        }
        if should_gen_rib {
            let configured_rib_speed = if self.ir_data.tower.rib_speed_mode == "custom" {
                self.ir_data.tower.rib_speed_value * MM_PER_MINUTE
            } else {
                self.ir_data.wiping.tower_print_speed * MM_PER_MINUTE
            };
            let rib_flow = if layer_count == 0 {
                self.effective_first_layer_flow()
            } else {
                1.0
            };
            let rib_speed = cap_feed_by_volumetric(
                configured_rib_speed,
                rib_volume_per_mm(
                    nozzle_diameter,
                    slice_h,
                    rib_flow,
                    self.ir_data.wiping.tower_extrude_ratio,
                ),
                self.header_facts.max_volumetric_speed_mm3_s,
            );
            let rib_lines = tower::generate_rib_gcode(
                layer_count,
                slice_z,
                slice_h,
                self.ir_data.machine.first_layer_height,
                self.final_tower_height,
                self.ir_data.wiping.wiper_x,
                self.ir_data.wiping.wiper_y,
                self.ir_data.tower.travel_speed * MM_PER_MINUTE,
                rib_speed,
                self.ir_data.machine.retract_length,
                nozzle_diameter,
                self.ir_data.rib.extra_length,
                self.ir_data.rib.width,
                self.ir_data.rib.fillet_wall,
                1.0,
                self.ir_data.rib.bottom_fill_style.as_str(),
                (self.ir_data.machine.min_x + self.ir_data.machine.max_x) / 2.0,
                (self.ir_data.machine.min_y + self.ir_data.machine.max_y) / 2.0,
                tower_safe_base,
                self.ir_data.tower.safe_z_offset,
                self.tower_bbox.min_x,
                self.tower_bbox.min_y,
                self.ir_data.wiping.tower_extrude_ratio,
                tower_chamfer_steps(self.ir_data, slice_z),
                self.ir_data.tower.leave_wipe_speed * MM_PER_MINUTE,
                self.leave().spiral_lift_speed.unwrap_or(0.0) * MM_PER_MINUTE,
                &self.leave().wipe_retract_mode.clone().unwrap_or_default(),
                self.leave().wipe_retract_amount.unwrap_or(0.38),
                self.leave().swap_spiral_accel.unwrap(),
            );
            if let Some(lines) = rib_lines.filter(|l| !l.is_empty()) {
                out.extend(lines);
            }
        }
        Ok(out)
    }

    fn emit_slicer_slice(
        &mut self,
        slice_z: f64,
        slice_h: f64,
        layer_top_z: f64,
        rotation: u8,
    ) -> Result<(), PostprocError> {
        let ratio = self.ir_data.tower.extrude_ratio;
        let nozzle_diameter = self.ir_data.machine.nozzle_diameter;
        let template_volume_per_mm = template_volume_per_mm(ratio, nozzle_diameter);
        let max_vol = self.header_facts.max_volumetric_speed_mm3_s;
        let x_off = self.tower_x_off();
        let y_off = self.tower_y_off();
        let safe_z = slice_z + self.ir_data.tower.safe_z_offset;
        let small_retract = self.leave().tower_small_retract.unwrap_or(0.21);
        let small_restore = self.leave().tower_small_restore.unwrap_or(0.3);

        let styles = self
            .layer_styles
            .get(self.layer_seq)
            .cloned()
            .unwrap_or_else(|| {
                vec![
                    tower::BlockFillStyle::SerpentineNormal;
                    self.material_categories.len().max(1)
                ]
            });
        let styles = if styles.is_empty() {
            vec![tower::BlockFillStyle::SerpentineNormal]
        } else {
            styles
        };
        let block_count = styles.len();
        let current_cat = self.current_material();
        let current_idx = self.material_categories.iter().position(|m| *m == current_cat);
        // 活跃组只放：当前活跃材料类别对应、且本层确实是密打/接触/提前 Solid 的块；
        // 普通稀疏竖格一律进墙组用 PETG 墙耗材打，避免 PLA 在普通层来回染色。
        let used_mask = self
            .layer_active_blocks
            .get(self.layer_seq)
            .cloned()
            .unwrap_or_else(|| vec![true; block_count]);
        let mut active_mask = vec![false; block_count];
        for i in 0..block_count {
            let is_current = match current_idx {
                Some(idx) => idx % block_count == i,
                None => i == 0,
            };
            let dense_style = !matches!(styles[i], tower::BlockFillStyle::Sparse);
            let is_used = used_mask.get(i).copied().unwrap_or(true);
            active_mask[i] = is_current && is_used && dense_style;
        }
        // 上一层已提前打好的块：本层直接跳过，避免重复打印或用 PETG 再填一遍。
        let mut preprinted_taken = vec![false; block_count];
        if let Some((target, mask)) = self.preprinted.take() {
            if target == self.layer_seq && mask.len() == block_count {
                preprinted_taken = mask;
            } else if target > self.layer_seq {
                self.preprinted = Some((target, mask));
            }
        }
        for i in 0..block_count {
            if preprinted_taken[i] {
                active_mask[i] = false;
            }
        }
        let inactive_mask: Vec<bool> = (0..block_count)
            .map(|i| !active_mask[i] && !preprinted_taken[i])
            .collect();
        let has_active = active_mask.iter().any(|&b| b);

        // 当前活跃非墙材料（如 PLA）在密层打印时，把下一层的同块稀疏块提前到下一层 Z
        // 用同一材料打掉：下一层就不会被 PETG 竖格替代，PLA 可以连续几层不断开。
        let next_layer = self.layer_seq + 1;
        let mut next_pre_mask = vec![false; block_count];
        let mut preprint_lines: Option<Vec<String>> = None;
        let next_z = self
            .layer_z_literals
            .get(next_layer)
            .and_then(|s| s.as_deref())
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|nz| slice_z + (nz - layer_top_z))
            .filter(|z| *z > slice_z + 1e-6)
            .unwrap_or(slice_z + slice_h);
        if let Some(next_styles) = self.layer_styles.get(next_layer).cloned() {
            if next_styles.len() == block_count {
                for i in 0..block_count {
                    let is_wall_cat = self
                        .material_categories
                        .get(i)
                        .is_some_and(|c| *c == self.wall_category);
                    if active_mask[i] && !is_wall_cat {
                        next_pre_mask[i] = true;
                        let next_rot = ((next_layer % 4) as u8) % 4;
                        let tpl = tower::slicer_layer_plan_subset(
                            nozzle_diameter,
                            block_count,
                            next_rot,
                            &next_styles,
                            &next_pre_mask,
                        );
                        let rendered = render_slicer_template(
                            self.ir_data,
                            &tpl,
                            next_z,
                            ratio,
                            template_volume_per_mm,
                            max_vol,
                            x_off,
                            y_off,
                            small_retract,
                            small_restore,
                        )?;
                        // 提前打的是下一层的块，本层后续还有当前 Z 的墙/占位块；
                        // 不写 `;Tower Z` 标记避免被“塔片 Z 必须单调”校验误判（预览按 G1 Z 照常归层）。
                        preprint_lines = Some(
                            rendered
                                .into_iter()
                                .map(|l| l.replace(";Tower Z", ""))
                                .collect(),
                        );
                        break;
                    }
                }
            }
        }

        let active_lines = if has_active {
            let active_tpl = tower::slicer_layer_plan_subset(
                nozzle_diameter,
                block_count,
                rotation,
                &styles,
                &active_mask,
            );
            Some(render_slicer_template(
                self.ir_data,
                &active_tpl,
                slice_z,
                ratio,
                template_volume_per_mm,
                max_vol,
                x_off,
                y_off,
                small_retract,
                small_restore,
            )?)
        } else {
            None
        };

        let travel_f = format_speed(self.ir_data.machine.travel_speed * MM_PER_MINUTE);
        self.write_line(&format!("G1 F{travel_f}"));
        if self.compact.is_none() {
            self.write_line(&format!("G1 Z{}", format_z(safe_z)));
        }
        self.write_line("; FEATURE: Inner wall");
        self.write_line(&format!(
            "; LINE_WIDTH: {:.3}",
            self.ir_data.machine.nozzle_diameter * tower::LINE_WIDTH_MULTIPLIER
        ));
        self.write_line(&format!(
            ";Extruding Ratio: {}",
            format_python_float(self.ir_data.tower.extrude_ratio)
        ));
        self.write_line(&format!(
            "; LAYER_HEIGHT: {}",
            format_python_float(math_round(slice_h, 4))
        ));
        if let Some(lines) = active_lines {
            self.write_lines(&lines);
        }
        if let Some(lines) = preprint_lines {
            let pre_top = next_z + self.ir_data.tower.safe_z_offset;
            self.write_line(&format!("G1 F{travel_f}"));
            self.write_line(&format!("G1 Z{}", format_z(pre_top.max(safe_z))));
            self.write_lines(&lines);
            self.write_line(&format!("G1 F{travel_f}"));
            self.write_line(&format!(
                "G1 Z{}",
                format_z((next_z + 0.1).max(safe_z))
            ));
            self.preprinted = Some((next_layer, next_pre_mask));
        }
        self.write_line(&format!("G1 F{travel_f}"));

        // 未用块占位/提前 Solid 组：跟外墙/斜肋一起走固定墙耗材调度段。
        let has_inactive = inactive_mask.iter().any(|&b| b);
        let inactive_lines = if has_inactive {
            let inactive_tpl = tower::slicer_layer_plan_subset(
                nozzle_diameter,
                block_count,
                rotation,
                &styles,
                &inactive_mask,
            );
            Some(render_slicer_template(
                self.ir_data,
                &inactive_tpl,
                slice_z,
                ratio,
                template_volume_per_mm,
                max_vol,
                x_off,
                y_off,
                small_retract,
                small_restore,
            )?)
        } else {
            None
        };

        let wall_tpl = tower::slicer_wall_lines(nozzle_diameter, rotation);
        let wall_lines = render_slicer_template(
            self.ir_data,
            &wall_tpl,
            slice_z,
            ratio,
            template_volume_per_mm,
            max_vol,
            x_off,
            y_off,
            small_retract,
            small_restore,
        )?;
        let rb_lines = self.slicer_rb_lines(slice_z, slice_h, layer_top_z)?;
        let leaving = process_gcode_offset(
            &format!(
                "G1 X{} Y{}",
                crate::gcode::format_float(tower::LEAVE_TOWER_X),
                crate::gcode::format_float(tower::LEAVE_TOWER_Y)
            ),
            PathFact::tower_move(),
            x_off,
            y_off,
            safe_z,
            crate::gcode::OffsetMode::Tower,
            self.ir_data,
        )?;
        let mut seg = Vec::new();
        seg.push(format!("G1 F{travel_f}"));
        seg.push(format!("G1 Z{}", format_z(safe_z)));
        if let Some(lines) = inactive_lines {
            seg.extend(lines);
        }
        seg.extend(wall_lines);
        seg.extend(rb_lines);
        seg.push(format!("G1 F{travel_f}"));
        seg.push(format!("G1 Z{}", format_z(safe_z)));
        seg.push(format!(
            "{} ;Leaving Wiping Tower ;MKP_STAGE: LeaveTower ; 离开擦料塔",
            leaving
        ));

        let wall_cat = self.wall_category.clone();
        let cur_cat = self.current_material();
        let layer_has_wall = self
            .layer_categories
            .get(self.layer_seq)
            .is_some_and(|set| set.contains(&wall_cat));
        if cur_cat != wall_cat && layer_has_wall {
            self.pending_wall = Some(PendingWall {
                lines: seg,
                loop_layer: self.layer_seq,
                wall_category: wall_cat,
            });
        } else {
            self.write_lines(&seg);
        }
        Ok(())
    }

    fn write_line_offset(
        &mut self,
        gcommand: &str,
        fact: PathFact,
        x_offset: f64,
        y_offset: f64,
        z_offset: f64,
        mode: crate::gcode::OffsetMode,
    ) -> Result<(), PostprocError> {
        let result = process_gcode_offset(
            gcommand,
            fact,
            x_offset,
            y_offset,
            z_offset,
            mode,
            self.ir_data,
        )?;
        self.write_line(&result);
        Ok(())
    }

    /// 展开 `;MKP_TOWER_PRIME_RUB`：空驶到准备格 → 按下 → 来回蹭 → 抬笔
    /// → 空驶到首条涂胶起点 → 落笔并切回涂胶速度。
    fn expand_tower_prime_rub(&mut self, trimmed: &str) -> Result<(), PostprocError> {
        let Some(rub) = marks::parse_tower_prime_rub(trimmed) else {
            return Err(PostprocError::Processing {
                message: format!("塔上润笔标记格式错误：{trimmed}"),
            });
        };
        let bounds = tower::quadrant_bounds()[rub.quadrant as usize];
        let cx = (bounds[0] + bounds[2]) * 0.5;
        let cy = (bounds[1] + bounds[3]) * 0.5;
        let half = (bounds[2] - bounds[0]).min(bounds[3] - bounds[1]) * 0.25;
        let travel_feed = self.ir_data.machine.travel_speed * MM_PER_MINUTE;
        let descend_feed = if self.ir_data.glue.z_descend_speed > 0.0 {
            self.ir_data.glue.z_descend_speed * MM_PER_MINUTE
        } else {
            rub.feed
        };
        let lift_feed = if self.ir_data.glue.z_lift_speed > 0.0 {
            self.ir_data.glue.z_lift_speed * MM_PER_MINUTE
        } else {
            travel_feed
        };
        let pad_z = math_round(
            self.nominal_tower_height - tower::pad::TOWER_PRIME_PRESS_DEPTH
                + self.ir_data.toolhead.z_offset,
            3,
        );
        let (x_off, y_off) = (self.tower_x_off(), self.tower_y_off());

        self.write_line(&format!("G1 F{}", format_speed(travel_feed)));
        self.write_line_offset(
            &format!(
                "G1 X{} Y{}",
                crate::gcode::format_float(cx),
                crate::gcode::format_float(cy)
            ),
            PathFact::tower_move(),
            x_off,
            y_off,
            0.0,
            crate::gcode::OffsetMode::Normal,
        )?;
        self.write_line(&format!("G1 F{}", format_speed(descend_feed)));
        self.write_line(&format!("G1 Z{}", format_z(pad_z)));
        for tx in [cx - half, cx + half, cx - half] {
            self.write_line_offset(
                &format!(
                    "G1 X{} Y{}",
                    crate::gcode::format_float(tx),
                    crate::gcode::format_float(cy)
                ),
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
        }
        self.write_line(&format!("G1 F{}", format_speed(lift_feed)));
        self.write_line(&format!("G1 Z{}", format_z(rub.travel_z)));
        self.write_line(&format!("G1 F{}", format_speed(travel_feed)));
        self.write_line(&format!(
            "G1 X{} Y{}",
            crate::gcode::format_float(rub.x),
            crate::gcode::format_float(rub.y)
        ));
        self.write_line(&format!("G1 F{}", format_speed(descend_feed)));
        self.write_line(&format!("G1 Z{}", format_z(rub.z)));
        self.write_line(&format!("G1 F{}", format_speed(rub.feed)));
        Ok(())
    }

    fn tower_x_off(&self) -> f64 {
        self.ir_data.wiping.wiper_x - self.tower_bbox.min_x
    }
    fn tower_y_off(&self) -> f64 {
        self.ir_data.wiping.wiper_y - self.tower_bbox.min_y
    }

    /// 塔块落地用的层 Z：**本层切片器原文那串数**（拿不到才退回解析值）。
    ///
    /// 不是简单的 `current_layer_height`：那一格是 `; Z_HEIGHT:` 的文本（4~5 位小数），
    /// 重新印成 3 位时半值处会与切片器自己的 `G1 Z` 差 0.001，而 Bambu 的层判定
    /// 容差只有 `1e-4` —— 差这一点就会多算一层（`AdvancedRenderer.cpp:947-960`）。
    fn layer_z(&self) -> f64 {
        self.layer_z_literals
            .get(self.layer_seq)
            .and_then(|l| l.as_deref())
            .and_then(|l| l.parse::<f64>().ok())
            .unwrap_or(self.current_layer_height)
    }

    /// 当前喷嘴 / 层高对应的离塔参数档。标量已带原版默认值，空表时原样返回。
    fn leave(&self) -> crate::ir::types::LeaveProfile {
        self.ir_data.tower.leave(
            self.ir_data.machine.nozzle_diameter,
            self.ir_data.machine.typical_layer_height,
        )
    }

    /// 首层塔有效流量：MKP 参数作为相对倍率，叠乘切片器首层/耗材流量比。
    fn effective_first_layer_flow(&self) -> f64 {
        self.header_facts
            .effective_first_layer_flow(self.ir_data.tower.first_layer_flow)
    }

    /// 发射首层塔底盘（护套 + 斜肋）。
    ///
    /// 调用时机由主循环保证在本层 `; LAYER_HEIGHT:` 写出之后（见
    /// [`Self::pending_first_layer_tower`]），此时 `current_layer_height` / `layer_z()` 已是最新值；
    /// 打印路径、坐标、E 计算公式不变，只按输入头给挤出进给加体积流量与首层速度上限。
    fn emit_first_layer_tower(&mut self, final_tower_height: f64) -> Result<(), PostprocError> {
        let first_layer_height = self.ir_data.machine.first_layer_height;
        let nozzle_diameter = self.ir_data.machine.nozzle_diameter;
        let user_extrude_ratio = self.ir_data.wiping.tower_extrude_ratio;
        let first_layer_flow = self.effective_first_layer_flow();
        self.ir_data.tower.extrude_ratio =
            tower_extrude_ratio(first_layer_height, user_extrude_ratio);

        let leave = self.leave();
        let wipe_retract_mode = leave.wipe_retract_mode.clone().unwrap_or_default();
        let max_volumetric_speed = self.header_facts.max_volumetric_speed_mm3_s;
        let first_layer_speed = self.ir_data.machine.first_layer_speed;
        let sheath_speed = cap_first_layer_feed(
            cap_feed_by_volumetric(
                self.ir_data.tower.sheath_speed * MM_PER_MINUTE,
                sheath_volume_per_mm(
                    nozzle_diameter,
                    first_layer_height,
                    first_layer_flow,
                    user_extrude_ratio,
                ),
                max_volumetric_speed,
            ),
            first_layer_speed,
        );
        let sheath_lines = tower::generate_sheath_gcode(
            0,
            first_layer_height,
            first_layer_height,
            first_layer_height,
            self.ir_data.wiping.wiper_x,
            self.ir_data.wiping.wiper_y,
            self.ir_data.machine.travel_speed * MM_PER_MINUTE,
            sheath_speed,
            self.ir_data.machine.retract_length,
            nozzle_diameter,
            self.ir_data.wiping.outer_structure.as_str(),
            self.ir_data.sheath.base_expand,
            self.ir_data.sheath.enable_height,
            self.ir_data.sheath.converge_layers,
            self.ir_data.sheath.wall_width,
            self.last_key,
            first_layer_flow,
            self.current_layer_height,
            self.ir_data.tower.safe_z_offset,
            self.tower_bbox.min_x,
            self.tower_bbox.min_y,
            user_extrude_ratio,
            self.ir_data.tower.leave_wipe_speed * MM_PER_MINUTE,
            leave.spiral_lift_speed.unwrap() * MM_PER_MINUTE,
            &wipe_retract_mode,
            leave.wipe_retract_amount.unwrap_or(0.38),
            leave.swap_spiral_accel.unwrap(),
        );
        if let Some(lines) = sheath_lines.filter(|l| !l.is_empty()) {
            self.write_lines(&lines);
        }
        if self.ir_data.wiping.outer_structure == "rib" {
            let configured_rib_speed = if self.ir_data.tower.rib_speed_mode == "custom" {
                self.ir_data.tower.rib_speed_value * MM_PER_MINUTE
            } else {
                self.ir_data.wiping.tower_print_speed * MM_PER_MINUTE
            };
            let rib_speed = cap_first_layer_feed(
                cap_feed_by_volumetric(
                    configured_rib_speed,
                    rib_volume_per_mm(
                        nozzle_diameter,
                        first_layer_height,
                        first_layer_flow,
                        user_extrude_ratio,
                    ),
                    max_volumetric_speed,
                ),
                first_layer_speed,
            );
            let rib_lines = tower::generate_rib_gcode(
                0,
                first_layer_height,
                first_layer_height,
                first_layer_height,
                final_tower_height,
                self.ir_data.wiping.wiper_x,
                self.ir_data.wiping.wiper_y,
                self.ir_data.tower.travel_speed * MM_PER_MINUTE,
                rib_speed,
                self.ir_data.machine.retract_length,
                nozzle_diameter,
                self.ir_data.rib.extra_length,
                self.ir_data.rib.width,
                self.ir_data.rib.fillet_wall,
                first_layer_flow,
                self.ir_data.rib.bottom_fill_style.as_str(),
                (self.ir_data.machine.min_x + self.ir_data.machine.max_x) / 2.0,
                (self.ir_data.machine.min_y + self.ir_data.machine.max_y) / 2.0,
                self.current_layer_height,
                self.ir_data.tower.safe_z_offset,
                self.tower_bbox.min_x,
                self.tower_bbox.min_y,
                user_extrude_ratio,
                0, // 首块底盘没有倒角
                self.ir_data.tower.leave_wipe_speed * MM_PER_MINUTE,
                leave.spiral_lift_speed.unwrap() * MM_PER_MINUTE,
                &wipe_retract_mode,
                leave.wipe_retract_amount.unwrap_or(0.38),
                leave.swap_spiral_accel.unwrap(),
            );
            if let Some(lines) = rib_lines.filter(|l| !l.is_empty()) {
                self.write_lines(&lines);
            }
        }
        self.ir_data.tower.layer_count += 1;
        let z = self.layer_z();
        self.last_tower_z = z;
        self.last_tower_h = z;
        self.nominal_tower_height = z;
        Ok(())
    }

    /// 当前层是否因涂胶时长过短而跳过塔片/塔上擦嘴。
    fn is_short_glue_skip_layer(&self) -> bool {
        self.compact
            .and_then(|s| s.layer(self.layer_seq))
            .is_some_and(|l| l.short_glue_skip)
    }

    /// `handlePrepareNextTower`（pass2.go:447）。
    fn handle_prepare_next_tower(&mut self) -> Result<(), PostprocError> {
        let skip_tower = self.is_short_glue_skip_layer();
        self.remove_g3_flag = true;
        self.more_extrude_flag = true;
        self.after_swap = true;
        self.switch_tower_type = 1;

        if !self.collision_walls.is_empty() {
            self.collision_check
                .push(CollisionLayer::new(std::mem::take(
                    &mut self.collision_walls,
                )));
        }
        if self.collision_check.len()
            > tower_collision_keep_layers(self.ir_data.machine.typical_layer_height)
        {
            self.collision_check.remove(0);
        }

        let mut disk_req_supports_none_pending = false;
        if !self.pending_paint_lines.is_empty() {
            // pending lines 将在 tower wiping + E5.5 之后写入
            self.supports.clear();
        } else if !self.supports.is_empty() && !self.ir_data.tower.use_towers {
            disk_req_supports_none_pending = true;
        } else {
            self.supports.clear();
        }

        if disk_req_supports_none_pending {
            // 无 ;Pre-glue preparation 的情况（无换笔涂胶）：整体写入 SegmentLines。
            // 未来层（含"同层但尚未打印"的支撑墙体，>= 判定）放 collisionCheck 开头。
            let mut effective: Vec<CollisionLayer> = Vec::new();
            let mut future_layer_count = 0usize;
            for fl in &self.future_collision_layers {
                if fl.z_height >= self.current_layer_height
                    && fl.z_height <= self.current_layer_height + TOWER_COLLISION_TARGET_Z_RANGE
                {
                    effective.push(CollisionLayer::new(fl.wall_lines.clone()));
                    future_layer_count += 1;
                }
            }
            effective.extend(
                self.collision_check
                    .iter()
                    .map(|l| CollisionLayer::new(l.wall_lines.clone())),
            );
            let supports = std::mem::take(&mut self.supports);
            let req = DiskWipeRequest {
                supports: &supports,
                collision_check: &mut effective,
                disk_history: std::mem::take(&mut self.disk_history),
                last_selected_disk: self.last_selected_disk.as_ref(),
                current_layer_height: self.current_layer_height,
                last_layer_height: self.last_layer_height,
                ir: self.ir_data,
                machine_type: self.toml_machine,
                recent_lines: &self.recent_lines.iter().cloned().collect::<Vec<_>>(),
                future_layer_count,
            };
            let segment = generate_disk_wipe_segment(req, default_disk_wipe_options());
            if let Some(seg) = segment {
                self.write_lines(&seg.segment_lines.clone());
                if let Some(d) = seg.selected_disk {
                    self.last_selected_disk = Some(d);
                }
                if !seg.disk_history.is_empty() {
                    self.disk_history = seg.disk_history;
                }
            }
        }

        if self.ir_data.tower.use_towers && skip_tower {
            // 小面积涂胶不打塔：这一层不出塔片也不回塔上擦嘴；
            // 换笔后的补料仍要落盘（塔路径默认由下面塔块写），喷嘴不回抽大料。
            let custom_skip = self
                .ir_data
                .tower
                .no_sparse_support_skip_retract_mode
                .trim()
                .eq_ignore_ascii_case("custom");
            if self.pen_change_flag {
                if !crate::postproc::pass1::custom_unmount_gcode_has_extrude(self.ir_data) {
                    let amt = if custom_skip {
                        self.ir_data
                            .tower
                            .no_sparse_support_skip_prime
                            .clamp(0.0, 10.0)
                    } else {
                        self.ir_data.gcode.mkp_extrude
                    };
                    if amt > 1e-9 {
                        self.write_line(&format!(
                            "G1 E{} F{}",
                            format_e(amt),
                            format_speed(self.ir_data.gcode.mkp_extrude_speed * MM_PER_MINUTE)
                        ));
                    }
                }
                self.pen_change_flag = false;
            }
            // 回补行会把 F 留在 E 轴慢速；恢复空走速度，后续回模型空走才快。
            self.write_line(&format!(
                "G1 F{}",
                format_speed(self.ir_data.machine.travel_speed * MM_PER_MINUTE)
            ));
        } else if self.ir_data.tower.use_towers {
            let style = tower::TowerStyle::from_ir(&self.ir_data.tower.tower_style);
            if style == tower::TowerStyle::Slicer {
                /* BBS 口径：收笔回塔后落点直接去下一片塔片的真实起笔角，
                 * 不再停在固定南中锚点；补料留在该起笔点完成。先在当前位置
                 * 水平移动到起笔点（换笔收回时 Z 仍在安全高度），再降到塔顶补料。 */
                let rotation = (self.layer_seq % 4) as u8;
                let (lx, ly) = tower::slicer_entry_point(rotation);
                let entry = process_gcode_offset(
                    &format!(
                        "G1 X{} Y{}",
                        crate::gcode::format_float(lx),
                        crate::gcode::format_float(ly)
                    ),
                    PathFact::tower_move(),
                    self.tower_x_off(),
                    self.tower_y_off(),
                    0.0,
                    crate::gcode::OffsetMode::Tower,
                    self.ir_data,
                )?;
                self.write_line(&format!(
                    "G1 F{}",
                    format_speed(self.ir_data.tower.travel_speed * MM_PER_MINUTE)
                ));
                self.write_line(&entry);
                self.write_line(&format!("G1 Z{}", format_z(self.nominal_tower_height)));
                if self.pen_change_flag
                    && !crate::postproc::pass1::custom_unmount_gcode_has_extrude(self.ir_data)
                {
                    self.write_line(&format!(
                        "G1 E{} F{}",
                        format_e(self.ir_data.gcode.mkp_extrude),
                        format_speed(
                            self.ir_data.gcode.mkp_extrude_speed * MM_PER_MINUTE
                        )
                    ));
                }
                self.pen_change_flag = false;
                self.write_line(&format!(
                    "G1 F{}",
                    format_speed(self.ir_data.machine.travel_speed * MM_PER_MINUTE)
                ));
                if self.compact.is_some() {
                    let safe_z =
                        self.nominal_tower_height + self.ir_data.tower.safe_z_offset;
                    self.write_line(&format!(
                        "G1 Z{} ;Ascend from compacted wipe",
                        format_z(safe_z)
                    ));
                }
            } else {
            let no_wipe = self.ir_data.tower.tower_wipe_disabled;
            let cross_random = self.ir_data.tower.cross_random_start;
            let cross_landing_rotation = if cross_random {
                let (print_rot, landing_rot) = choose_cross_rotations(
                    self.tower_slice_seq,
                    self.last_cross_rotation,
                );
                self.pending_cross_rotation = Some(print_rot);
                self.last_cross_rotation = Some(landing_rot);
                let (lx, ly) = tower::cross_entry_point(landing_rot);
                let entry = crate::postproc::offset::process_gcode_offset(
                    &format!(
                        "G1 X{} Y{}",
                        crate::gcode::format_float(lx),
                        crate::gcode::format_float(ly)
                    ),
                    PathFact::tower_move(),
                    self.tower_x_off(),
                    self.tower_y_off(),
                    0.0,
                    crate::gcode::OffsetMode::Normal,
                    self.ir_data,
                )?;
                self.write_line(&format!(
                    "G1 F{}",
                    format_speed(self.ir_data.tower.travel_speed * MM_PER_MINUTE)
                ));
                self.write_line(&entry);
                landing_rot
            } else {
                0
            };
            let wipe = if no_wipe {
                tower::wipe::TowerWipe::build_without_wipe(
                    self.ir_data,
                    &self.tower_bbox,
                    self.nominal_tower_height,
                    self.pen_change_flag,
                )?
            } else {
                tower::wipe::TowerWipe::build_rotated(
                    self.ir_data,
                    &self.tower_bbox,
                    self.nominal_tower_height,
                    self.pen_change_flag,
                    cross_landing_rotation,
                )?
            };
            self.write_lines(&wipe.entry);
            /* 无稀疏层：擦嘴段发生在回塔路上，之前刚离开模型段；不切 FEATURE 的话
             * 这批带 E 的擦嘴移动会被 Bambu 预览按上一层模型特征上色（每层不同）。
             * 切到塔片同一档内墙色，段尾把切片器当前特征还回去。 */
            let tower_feature = !no_wipe
                && self.compact.is_some()
                && self.slicer_feature.as_deref() != Some("Inner wall");
            if tower_feature {
                self.write_line("; FEATURE: Inner wall");
            }
            self.write_lines(&wipe.spread_head);
            self.write_lines(&wipe.moves);
            self.write_lines(&wipe.refill);
            // 无塔路径的回填由 pass1 在 `;Prepare for next tower` 后写出，
            // 这里再补一笔就成了双份 E；只有塔路径在这里回填。
            if self.pen_change_flag {
                self.pen_change_flag = false;
            }
            if tower_feature {
                if let Some(feat) = self.slicer_feature.clone() {
                    if feat != "Inner wall" {
                        self.write_line(&format!("; FEATURE: {feat}"));
                    }
                }
            }
            self.write_lines(&wipe.exit);
            /* 无稀疏层：擦嘴发生在压缩塔顶（远低于模型层顶）。擦完只在塔上方抬到
             * 「压缩塔顶 + 安全余量」——后面是塔内动作（下一片塔片），不需要抬到
             * 模型层高；真正离开塔回模型时由 `;Leaving Wiping Tower` 的 Z 负责抬到
             * 模型层高 + 安全余量。 */
            if self.compact.is_some() {
                let safe_z = self.nominal_tower_height + self.ir_data.tower.safe_z_offset;
                self.write_line(&format!(
                    "G1 Z{} ;Ascend from compacted wipe",
                    format_z(safe_z)
                ));
            }
            }
        }

        // Phase 4：tower wiping + 恢复挤出后写入圆盘绘制段与退出段
        if !self.pending_paint_lines.is_empty() {
            let paint = std::mem::take(&mut self.pending_paint_lines);
            self.write_lines(&paint);
        }
        if !self.pending_finish_lines.is_empty() {
            let finish = std::mem::take(&mut self.pending_finish_lines);
            self.write_lines(&finish);
            // 圆盘段用了 E 值层高，结束后恢复实际层高注释
            self.write_line(&format!(
                "; LAYER_HEIGHT: {}",
                format_python_float(self.local_thickness)
            ));
        }

        Ok(())
    }
}

/// `SecondPass`（pass2.go:165）：第二遍扫描。
///
/// 消耗式吃 `Pass1Output`；`final_tower_height` = pass1 stats.MaxZHeight。
/// `cancel` 协作取消：主循环顶部时间基检查（Task 17.2，对照
/// pass2.go:624-640），未取消路径零行为变化。
/// `cancel_check_interval` 由调用方注入：产品默认 100ms（engine 的
/// `DEFAULT_CANCEL_CHECK_INTERVAL`），判据注入极小值以摆脱墙钟依赖。
#[allow(clippy::too_many_arguments)]
pub fn second_pass(
    p1: Pass1Output,
    ir_data: &mut Ir,
    final_tower_height: f64,
    toml_machine: &str,
    progress: &mut dyn FnMut(f64, String),
    pass2_stats: &mut ProcessStats,
    cancel: &crate::diag::CancelToken,
    cancel_check_interval: std::time::Duration,
) -> Result<Pass2Output, PostprocError> {
    second_pass_with_schedule(
        p1,
        ir_data,
        final_tower_height,
        toml_machine,
        progress,
        pass2_stats,
        cancel,
        cancel_check_interval,
        None,
    )
}

/// 带无稀疏层调度的第二遍扫描（`compact = None` 时与 [`second_pass`] 逐字节相同）。
#[allow(clippy::too_many_arguments)]
pub fn second_pass_with_schedule(
    p1: Pass1Output,
    ir_data: &mut Ir,
    final_tower_height: f64,
    toml_machine: &str,
    progress: &mut dyn FnMut(f64, String),
    pass2_stats: &mut ProcessStats,
    cancel: &crate::diag::CancelToken,
    cancel_check_interval: std::time::Duration,
    compact: Option<&crate::postproc::compact_tower::CompactSchedule>,
) -> Result<Pass2Output, PostprocError> {
    let Pass1Output {
        lines: pass1_lines,
        layer_index,
        tower_prime_events,
        ..
    } = p1;
    let mut cancel_checker = crate::postproc::cancel::CancelChecker::with_interval(
        std::time::Instant::now(),
        cancel_check_interval,
    );

    if toml_machine.is_empty() || toml_machine == "UNKNOWN" {
        tracing::warn!(
            machine = toml_machine,
            "SecondPass toml 机型缺失或未知，机型相关业务决策将被跳过"
        );
    }

    let tower_bbox = tower::calculate_tower_bbox(
        &ir_data.wiping.outer_structure,
        ir_data.sheath.base_expand,
        ir_data.rib.extra_length,
        ir_data.rib.width,
        final_tower_height,
        ir_data.machine.nozzle_diameter,
        ir_data.machine.first_layer_height,
    );
    let (balcony_steps, balcony_wipes, balcony_pads) =
        if let Some(schedule) = compact.filter(|_| ir_data.tower.no_sparse_support_purge) {
            let printable =
                crate::postproc::compact_tower::clearance::printable_of(&pass1_lines, ir_data);
            let plan = support_wipe::build_balcony_plan(
                &pass1_lines,
                schedule,
                &printable,
                &tower_bbox,
                &support_wipe::SupportParams::from_tower(
                    &ir_data.tower,
                    ir_data.machine.nozzle_diameter,
                ),
            );
            (plan.steps_by_layer, plan.wipes_by_layer, plan.pads_by_layer)
        } else {
            (HashMap::new(), HashMap::new(), HashMap::new())
        };

    // 预扫描：涂胶事件标记 + 全部涂胶层顶 + 按层收集未来碰撞墙体
    // 校准件擦料塔（`calibration_tower`）这一趟没有普通涂胶块，但按普通模型口径当作有
    // 涂胶事件：首层塔底与后续各层塔片照常生成（见 `pipeline` 里同名字段的置位处）。
    let mut has_glue_event = ir_data.safety.calibration_tower;
    // 最后一次涂胶所在层的层顶：塔只长到这一片（见 `tower::plan::prints_at_layer`）。
    let mut last_glue_z: Option<f64> = None;
    /* 全部涂胶层的层顶（升序、去重）：合片要看「离下一次涂胶还有多远」，
    只有最后一个是判不出收口距离的（见 `tower::plan::plan_converge`）。 */
    let mut glue_tops: Vec<f64> = Vec::new();
    let mut future_collision_layers: Vec<FutureCollisionLayer> = Vec::new();
    /* 每层「切片器自己写过的那个 Z 字面量」：塔块要原样复用它，不许自己算一个
    （差 0.001 就会被 Bambu 数成多一层，见 `format_layer_z`）。 */
    let layer_z_literals = collect_layer_z_literals(&pass1_lines);
    {
        let mut cur_z = 0.0f64;
        let mut cur_walls: Vec<String> = Vec::new();
        let mut add_collision = false;
        let mut layer_started = false;
        for text in &pass1_lines {
            if text.contains(crate::gcode::MARKER_RISING_NOZZLE) {
                has_glue_event = true;
            }
            // 底面涂胶块没进 pass1 行（由 pass2 插入），但它的层顶永远低于主涂胶，
            // 不会成为「最后一次」；只认主涂胶事件即可。
            if let Some(z) = marks::paint_z(text.trim()) {
                last_glue_z = Some(last_glue_z.map_or(z, |m| m.max(z)));
                glue_tops.push(z);
            }
            let trimmed = text.trim();
            if match_slicer_comment(trimmed, "Z_HEIGHT: ") {
                if layer_started && !cur_walls.is_empty() {
                    future_collision_layers.push(FutureCollisionLayer {
                        z_height: cur_z,
                        wall_lines: std::mem::take(&mut cur_walls),
                    });
                }
                let nums = num_strip(trimmed);
                let Some(&n) = nums.first() else {
                    return Err(crate::diag::PostprocError::Processing {
                        message: format!("`{trimmed}` 缺 Z 数值 —— 预扫描拒绝用旧值冒充"),
                    });
                };
                cur_z = n;
                cur_walls.clear();
                add_collision = false;
                layer_started = true;
                continue;
            }
            let is_collision_feature = has_slicer_comment_prefix(trimmed, "FEATURE: Outer wall")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Inner wall")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Top surface")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Internal infill")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Bridge")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Support")
                || has_slicer_comment_prefix(trimmed, "FEATURE: Ironing");
            if is_collision_feature {
                add_collision = true;
            }
            if add_collision && trimmed.starts_with("G1 X") && trimmed.contains('E') {
                cur_walls.push(trimmed.to_string());
            }
            if has_slicer_comment_prefix(trimmed, "FEATURE:") && !is_collision_feature {
                add_collision = false;
            }
        }
        if layer_started && !cur_walls.is_empty() {
            future_collision_layers.push(FutureCollisionLayer {
                z_height: cur_z,
                wall_lines: cur_walls,
            });
        }
    }

    // 涂胶层顶：升序去重。合片靠它算「离下一次涂胶还有多远」，
    // 也靠它判断本层是不是收口层（塔顶必须与层顶齐平）。
    glue_tops.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    glue_tops.dedup_by(|a, b| (*a - *b).abs() <= tower::plan::GLUE_STOP_EPS);

    let tower_style = tower::TowerStyle::from_ir(&ir_data.tower.tower_style);
    let material_state = precompute_material_state(ir_data, &pass1_lines, &glue_tops);
    let tower_block_count = material_state.categories.len().clamp(1, 8);
    if tower_style == tower::TowerStyle::Slicer
        && ir_data.tower.use_towers
        && has_glue_event
        && material_state.categories.len() > 2
    {
        let count = material_state.categories.len().to_string();
        ir_data.warnings.push(MessageRef::new(
            "postproc.tower_material_overflow",
            &[("count", count.as_str())],
        ));
    }
    let tower_layers = precompute_tower_layers(ir_data, final_tower_height, tower_block_count)?;

    let header_facts = tower_header_facts_from_header(&pass1_lines);

    let mut last_key = 0.0f64;
    for k in layer_index.keys() {
        if k.0 > last_key {
            last_key = k.0;
        }
    }

    let mut ctx = Ctx {
        sink: LineSink::default(),
        recent_lines: VecDeque::new(),
        ir_data,
        compact,
        toml_machine,
        last_key,
        tower_bbox,
        header_facts,
        current_layer_height: 0.0,
        last_layer_height: 0.0,
        nominal_tower_height: 0.0, // 占位，下方按首层高度设置
        last_tower_z: 0.0,
        last_tower_h: 0.0, // 占位，下方按首层高度设置
        first_layer_tower_flag: true,
        pending_first_layer_tower: false,
        first_layer_flag: true,
        remove_g3_flag: false,
        allow_print_flag: true,
        remove_wrap_detect_flag: false,
        remove_timelapse_flag: false,
        local_thickness: 0.0,
        layer_z_literals,
        layer_seq: 0,
        adjust_support_flag: false,
        switch_tower_type: 0,
        pen_change_flag: false,
        more_extrude_flag: false,
        after_swap: false,
        accel_floor_pending: false,
        transfer_speed_pending: false,
        corner_extra_flow_active: false,
        append_support_flag: false,
        add_collision_line_flag: false,
        bottom_glue_inserted_this_layer: false,
        skip_slicer_wipe: false,
        first_layer_model_finished_flag: true,
        end_gcode_started: false,
        end_gcode_timelapse_block: false,
        supports: Vec::new(),
        collision_walls: Vec::new(),
        collision_check: Vec::new(),
        disk_history: Vec::new(),
        last_selected_disk: None,
        pending_paint_lines: Vec::new(),
        pending_finish_lines: Vec::new(),
        tower_layers,
        tower_slice_seq: 0,
        slot_materials: material_state.slot_materials,
        material_categories: material_state.categories,
        current_tool_slot: 0,
        wall_category: material_state.wall_category,
        tower_dense_layers: material_state.dense_layers,
        layer_categories: material_state.layer_categories,
        layer_active_blocks: material_state.layer_active_blocks,
        layer_styles: material_state.layer_styles,
        final_tower_height,
        pending_wall: None,
        preprinted: None,
        pending_cross_rotation: None,
        last_cross_rotation: None,
        slicer_feature: None,
        future_collision_layers,
        balcony_steps,
        balcony_wipes,
        balcony_pads,
        tower_prime_events,
    };
    // 首层底盘（`first_layer_tower_flag` 那一块）打到的 Z 就是塔的起点。
    ctx.nominal_tower_height = ctx.ir_data.machine.first_layer_height;
    ctx.last_tower_z = ctx.ir_data.machine.first_layer_height;

    // 读队列（Go 的 scanner + peekBuffer 合并成一条队列）：
    // `read_next` = 队头弹出（**移动**，不再每行 `clone`）；`peek_lines` = 看队头 n 行。
    // 旧实现把「读游标 + 预读缓冲」拆成两段，于是每行都要 `pass1_lines[pos].clone()`
    // 才能交给主循环 —— 一份 90 万行的中间产物就是 90 万次堆分配。peek 只克隆
    // 被看的那几行（调用点每层两次、合计约 20 万行），与旧口径一致（peek 的行之后
    // 仍会被 `read_next` 按原序返回）。
    let total = pass1_lines.len();
    let mut remaining: VecDeque<String> = pass1_lines.into();
    // 已读行数（进度百分比用）。
    let mut pos: usize = 0;

    let mut last_progress: i64 = -1;
    let mut support_extrusion_count = 0i64;
    let mut line_num: i64 = 0;
    /* `; Z_HEIGHT:` 的序号 —— 与 `layer_z_literals` 的下标一一对应。 */
    let mut layer_seq: usize = 0;

    let read_next = |q: &mut VecDeque<String>, read: &mut usize| -> Option<String> {
        let l = q.pop_front()?;
        *read += 1;
        Some(l)
    };

    let peek_lines =
        |q: &VecDeque<String>, n: usize| -> Vec<String> { q.iter().take(n).cloned().collect() };

    while let Some(line) = read_next(&mut remaining, &mut pos) {
        // 协作取消（Task 17.2）：循环顶部（pass2.go:624-640 同位——所有含
        // continue 的分支都会经过这里），100ms 时间基节流
        cancel_checker.check(cancel, std::time::Instant::now())?;
        // 延迟墙段只在层尾换层前发射，避免中途插进换料 G-code 破坏 Z/坐标上下文；
        // 此时若当前喷头已是墙耗材类别即用墙耗材，否则回退当前槽。
        if line.trim().contains("; CHANGE_LAYER") {
            ctx.flush_pending_wall(true);
        }
        // 改写位：`;Adjust as support` 那一支**不再就地改 `line`**（那会锁死下面
        // `trimmed` 的借用），改成记一份改写结果，出行时二选一。
        let mut adjusted: Option<String> = None;
        // 借用而不是 `to_string()`：一行一次堆分配只为 trim，而绝大多数行没有空白；
        // 且它是只读的（改行走 `adjusted`），所以 `line` 最后可以整份移动进 sink。
        let trimmed = line.trim();
        line_num += 1;

        /* 缺 `; LAYER_HEIGHT:` 的非常规输入兜底：层头注释已经走完，碰到第一条非注释
         * 移动前把首层塔补发出去，避免塔丢失或落到第一条移动之后。 */
        if ctx.pending_first_layer_tower && !trimmed.is_empty() && !trimmed.starts_with(';') {
            ctx.pending_first_layer_tower = false;
            ctx.emit_first_layer_tower(final_tower_height)?;
        }

        /* 塔上润笔按蹭：pass1 只写占位标记，这里按当前实际塔顶展开成
         * 空驶到准备格 → 按下 → 来回蹭 → 抬笔 → 空驶到首条涂胶起点 → 落笔。 */
        if trimmed.starts_with(crate::gcode::MARKER_TOWER_PRIME_RUB) {
            ctx.expand_tower_prime_rub(trimmed)?;
            continue;
        }

        if line_num % 500 == 0 {
            let mut p = pos as f64 / total as f64 * 100.0;
            if p > 99.0 {
                p = 99.0;
            }
            if p as i64 != last_progress {
                progress(p, format!("第二遍扫描: {:.0}%", p));
                last_progress = p as i64;
            }
        }

        // Phase 4：;Pre-glue preparation 之前写阶梯/连接线，绘制/退出段延后
        if trimmed.contains(crate::gcode::MARKER_PRE_GLUE)
            && !ctx.supports.is_empty()
            && !ctx.ir_data.tower.use_towers
        {
            let mut effective: Vec<CollisionLayer> = Vec::new();
            let mut future_layer_count = 0usize;
            for fl in &ctx.future_collision_layers {
                if fl.z_height >= ctx.current_layer_height
                    && fl.z_height <= ctx.current_layer_height + TOWER_COLLISION_TARGET_Z_RANGE
                {
                    effective.push(CollisionLayer::new(fl.wall_lines.clone()));
                    future_layer_count += 1;
                }
            }
            if !ctx.collision_walls.is_empty() {
                effective.push(CollisionLayer::new(ctx.collision_walls.clone()));
            }
            effective.extend(
                ctx.collision_check
                    .iter()
                    .map(|l| CollisionLayer::new(l.wall_lines.clone())),
            );
            let supports = std::mem::take(&mut ctx.supports);
            let recent: Vec<String> = ctx.recent_lines.iter().cloned().collect();
            let req = DiskWipeRequest {
                supports: &supports,
                collision_check: &mut effective,
                disk_history: std::mem::take(&mut ctx.disk_history),
                last_selected_disk: ctx.last_selected_disk.as_ref(),
                current_layer_height: ctx.current_layer_height,
                last_layer_height: ctx.last_layer_height,
                ir: ctx.ir_data,
                machine_type: ctx.toml_machine,
                recent_lines: &recent,
                future_layer_count,
            };
            let segment = generate_disk_wipe_segment(req, default_disk_wipe_options());
            if let Some(seg) = segment {
                ctx.write_lines(&seg.connection_lines.clone());
                ctx.pending_paint_lines = seg.paint_lines.clone();
                ctx.pending_finish_lines = seg.finish_lines.clone();
                if let Some(d) = seg.selected_disk {
                    ctx.last_selected_disk = Some(d);
                }
                if !seg.disk_history.is_empty() {
                    ctx.disk_history = seg.disk_history;
                }
            }
        }

        if match_slicer_comment(trimmed, "LAYER_HEIGHT:") {
            let nums = num_strip(trimmed);
            let Some(&n) = nums.first() else {
                return Err(crate::diag::PostprocError::Processing {
                    message: format!("`{trimmed}` 缺层厚数值 —— 拒绝拿上一层的层厚冒充"),
                });
            };
            ctx.local_thickness = n;
            ctx.write_line(&format!(
                "; Current Layer Thickness:{}",
                format_python_float(ctx.local_thickness)
            ));
        }

        if ctx.current_layer_height > 0.3 {
            if has_slicer_comment_prefix(trimmed, "FEATURE: Support body") {
                ctx.adjust_support_flag = true;
            }
            if has_slicer_comment_prefix(trimmed, "FEATURE: ")
                && !has_slicer_comment_prefix(trimmed, "FEATURE: Support body")
            {
                ctx.adjust_support_flag = false;
            }
        }

        if ctx.adjust_support_flag && trimmed.contains("G1 X") && trimmed.contains('E') {
            if let Some(e_idx) = trimmed.find('E') {
                if e_idx + 1 < trimmed.len() && trimmed.as_bytes()[e_idx + 1] != b'-' {
                    let e_value_str = &trimmed[e_idx + 1..];
                    let mut e_value = 0.0f64;
                    if !e_value_str.is_empty() && e_value_str.as_bytes()[0] == b'.' {
                        let nums = num_strip(&format!("0{e_value_str}"));
                        if let Some(&n) = nums.first() {
                            e_value = n;
                        }
                    } else if !e_value_str.is_empty() {
                        let nums = num_strip(e_value_str);
                        if let Some(&n) = nums.first() {
                            e_value = n;
                        }
                    }
                    if e_value > 0.0 {
                        let new_e_value = math_round(
                            e_value * ctx.ir_data.wiping.support_extrusion_multiplier,
                            5,
                        );
                        let e_str = crate::gcode::format_e_value(new_e_value);
                        adjusted = Some(format!(
                            "{}{};Adjust as support",
                            &trimmed[..e_idx + 1],
                            e_str
                        ));
                        support_extrusion_count += 1;
                    }
                }
            }
        }

        if crate::gcode::is_support_related_feature(trimmed)
            || has_slicer_comment_prefix(trimmed, "FEATURE: Support")
        {
            ctx.append_support_flag = true;
        }
        if (has_slicer_comment_prefix(trimmed, "FEATURE: ")
            && !has_slicer_comment_prefix(trimmed, "FEATURE: Support"))
            || has_slicer_comment_prefix(trimmed, "FEATURE: Support ironing")
        {
            ctx.append_support_flag = false;
        }
        if ctx.append_support_flag && trimmed.starts_with("G1 X") {
            ctx.supports.push(trimmed.to_string());
        }

        if match_slicer_comment(trimmed, "Z_HEIGHT: ") {
            let nums = num_strip(trimmed);
            let Some(&n) = nums.first() else {
                return Err(crate::diag::PostprocError::Processing {
                    message: format!(
                        "`{trimmed}` 缺 Z 数值 —— 拒绝拿上一层的 Z 冒充，避免层号错位"
                    ),
                });
            };
            ctx.last_layer_height = ctx.current_layer_height;
            ctx.current_layer_height = n;
            ctx.layer_seq = layer_seq;
            layer_seq += 1;
            ctx.bottom_glue_inserted_this_layer = false;
            ctx.skip_slicer_wipe = false;

            // Go 此处对 layerHeightIndex 命中有一个空语句块（pass2.go:810），无行为。

            if ctx.ir_data.tower.use_towers
                && ctx.first_layer_flag
                && ctx.current_layer_height > 0.01
            {
                ctx.first_layer_flag = false;
            }

            // 这一层是不是换料层：只看紧跟的几行里有没有「抬喷嘴」那条。
            // 这里只决定塔片策略（`switch_tower_type`）。回填标志由主循环直接认
            // `;Rising Nozzle a little` 那一行置位 —— 切片器在层尾多写几行收尾代码
            // 就会把 marker 推出这个窗口，回填不能跟着行数走。
            let peek = peek_lines(&remaining, 20);
            for pk in &peek {
                if pk.contains(";Rising Nozzle a little") {
                    ctx.switch_tower_type = 1;
                    break;
                }
            }

            // 塔出不出片不在这里定：只要这一层比上一片高，就出片（见塔块处）。

            // 底面涂胶块插入（pass1 预生成于 State.BottomGlueEntries）。
            // 先按值取出命中条目再写（避免与 ctx 的可变借用冲突；既有语义不变）。
            if !ctx.ir_data.state.bottom_glue_entries.is_empty() {
                let mut hit: Option<(usize, Vec<String>)> = None;
                for (i, entry) in ctx.ir_data.state.bottom_glue_entries.iter().enumerate() {
                    if entry.target_z == ctx.current_layer_height {
                        hit = Some((i, entry.lines.clone()));
                        break;
                    }
                }
                if let Some((idx, lines)) = hit {
                    for glue_line in lines {
                        if glue_line.is_empty() {
                            continue;
                        }
                        if glue_line.contains(crate::gcode::MARKER_RISING_NOZZLE) {
                            ctx.pen_change_flag = true;
                            ctx.write_line(&glue_line);
                        } else if glue_line.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER) {
                            ctx.handle_prepare_next_tower()?;
                        } else {
                            ctx.write_line(&glue_line);
                        }
                    }
                    ctx.ir_data.state.bottom_glue_entries[idx].target_z = -1.0; // 标记已消费
                    ctx.bottom_glue_inserted_this_layer = true;
                }
            }
        }

        let was_first_layer_tower_flag = ctx.first_layer_tower_flag;

        if match_slicer_comment(trimmed, "CHANGE_LAYER")
            && ctx.first_layer_tower_flag
            && ctx.ir_data.tower.use_towers
            && has_glue_event
        {
            ctx.first_layer_tower_flag = false;
            /* 首层塔不能在这一行就写出：`; CHANGE_LAYER` 本身与随后的
             * `; Z_HEIGHT` / `; LAYER_HEIGHT` 要到循环末尾才落盘，提前写会让预览
             * 读不到第一层层高（按默认 0.30 显示）并把塔归到层头之前。
             * 这里只记待发射，等层头注释写出后再调 `emit_first_layer_tower`。 */
            ctx.pending_first_layer_tower = true;
        }

        // 第二个 CHANGE_LAYER：首层模型打完 → 润笔（校准模式禁用）
        if !was_first_layer_tower_flag
            && ctx.first_layer_model_finished_flag
            && match_slicer_comment(trimmed, "CHANGE_LAYER")
            && ctx.ir_data.tower.use_towers
            && ctx.ir_data.toolhead.first_pen_revitalization_flag
            && has_glue_event
            && !ctx.ir_data.safety.is_calibration_mode
        {
            ctx.first_layer_model_finished_flag = false;
            revitalization::emit_first_pen_revitalization(
                &mut ctx.sink,
                ctx.ir_data,
                ctx.ir_data.machine.first_layer_height,
                final_tower_height,
                Some(pass2_stats),
                false,
            )?;
        }

        let compact_tower_slices = match ctx.compact {
            Some(sched) => {
                if trimmed.contains("; update layer progress")
                    && ctx.ir_data.tower.use_towers
                    && !ctx.first_layer_tower_flag
                    && ctx.layer_seq > 0
                {
                    sched
                        .layer(ctx.layer_seq)
                        .filter(|l| l.retained && !l.slices.is_empty())
                        .map(|l| l.slices.clone())
                } else {
                    None
                }
            }
            None => None,
        };
        let old_tower_fire = ctx.compact.is_none()
            && trimmed.contains("; update layer progress")
            && ctx.ir_data.tower.use_towers
            && !ctx.first_layer_tower_flag
            && ctx.current_layer_height != ctx.ir_data.machine.first_layer_height
            && tower::plan::prints_at_layer(last_glue_z, ctx.layer_z())
            /* 校准件擦料塔：打到件顶之前一层就够了，最上面一层不再出片。 */
            && !(ctx.ir_data.safety.calibration_tower
                && ctx.layer_seq + 1 >= ctx.layer_z_literals.len());
        if old_tower_fire || compact_tower_slices.is_some() {
            let layer_top_z = ctx.layer_z();
            let slicer_dense = ctx
                .tower_dense_layers
                .contains(&support_wipe::z_key(layer_top_z));

            let bounds = tower_slice_bounds(ctx.ir_data.machine.nozzle_diameter);
            let slices = match compact_tower_slices {
                Some(s) => s,
                None => {
                    // 最后一层差得再少也要打（塔跟到件顶）；塔停的那一层同样要补满到层顶。
                    // 校准件擦料塔没有涂胶事件：每层层顶都算出片（与普通模型「涂胶层必出片」同义；
                    // 最顶层由 `old_tower_fire` 那一闸跳过，这里不必再判）。
                    let must_reach = ctx.layer_seq + 1 >= ctx.layer_z_literals.len()
                        || tower::plan::must_reach_at(last_glue_z, layer_top_z)
                        || ctx.ir_data.safety.calibration_tower;
                    // 本层就是某个涂胶层的层顶：这一层必定出塔片。平滑档片高不薄于下限、
                    // 相邻片高逐档过渡，压不下时塔顶略高于层顶。
                    let is_glue_layer = glue_tops
                        .iter()
                        .any(|g| (g - layer_top_z).abs() <= tower::plan::GLUE_STOP_EPS);
                    // 塔顶之后最近的那个涂胶层顶：合片靠它算「离收口还有多远」。
                    let next_glue = glue_tops
                        .iter()
                        .copied()
                        .find(|&g| g > ctx.last_tower_z + tower::plan::SLICE_EPS);
                    let reach_top = is_glue_layer || must_reach;
                    // 塔自己决定这一层怎么长：细层并到下一层，超上限的层拆成几片
                    // （见 `tower::plan`）。模型只负责报层顶，不负责说这一片多厚。
                    //
                    // 三选一：平滑过渡（片高逐级走，见 `tower::plan::plan_smooth`）只在合片档
                    // 里生效；跟随模型 / 自定义·最小层高照旧一层一片。
                    if tower_uses_converge(
                        ctx.ir_data.tower.fast_mode.as_str(),
                        ctx.ir_data.tower.custom_layer_height.as_str(),
                    ) {
                        if ctx.ir_data.tower.smooth_transition {
                            tower::plan_smooth(
                                ctx.last_tower_z,
                                layer_top_z,
                                ctx.last_tower_h,
                                &glue_tops,
                                reach_top,
                                bounds,
                                tower_smooth_max_step(ctx.ir_data.machine.nozzle_diameter),
                            )
                        } else {
                            tower::plan_converge(
                                ctx.last_tower_z,
                                layer_top_z,
                                next_glue,
                                reach_top,
                                bounds,
                            )
                        }
                    } else {
                        tower::plan_layer(ctx.last_tower_z, layer_top_z, bounds, must_reach)
                    }
                }
            };
            if !slices.is_empty() {
                // 判据读「本层开始时的值」：`switch_tower_type` 每出一片自增一次，
                // 自增之后它就不再是 1 了。
                let switch_tower_type = ctx.switch_tower_type;
                // 层高折算（模板是按 0.2 层高写的）× 用户填的「擦料塔挤出倍率」。
                let user_ratio = ctx.ir_data.wiping.tower_extrude_ratio;
                let is_slicer = tower_style == tower::TowerStyle::Slicer;
                for slice in &slices {
                    let slice_z = slice.z;
                    let slice_h = slice.height;
                    ctx.ir_data.tower.extrude_ratio = tower_extrude_ratio(slice_h, user_ratio);
                    if is_slicer {
                        let rotation = (ctx.layer_seq % 4) as u8;
                        ctx.emit_slicer_slice(slice_z, slice_h, layer_top_z, rotation)?;
                        ctx.ir_data.tower.layer_count += 1;
                        ctx.last_tower_z = slice_z;
                        ctx.last_tower_h = slice_h;
                        ctx.nominal_tower_height = slice_z;
                        continue;
                    }
                    let ratio = ctx.ir_data.tower.extrude_ratio;
                    let safe_z = slice_z + ctx.ir_data.tower.safe_z_offset;
                    let processed = process_gcode_offset(
                        "G1 X20 Y20",
                        PathFact::tower_move(),
                        ctx.tower_x_off(),
                        ctx.tower_y_off(),
                        0.0,
                        crate::gcode::OffsetMode::Tower,
                        ctx.ir_data,
                    )?;
                    ctx.write_line(&format!(
                        "G1 F{}",
                        format_speed(ctx.ir_data.machine.travel_speed * MM_PER_MINUTE)
                    ));
                    if is_slicer {
                        /* 切片器式（BBS 口径）：进出塔先抬 Z 再水平空驶。
                         * 非压缩塔先在当前 XY 抬到 safe_z；随后模板入口的
                         * `G1 X.. Y..` 在 safe_z 水平到起笔角，再降 slice_z。
                         * 压缩塔当前已在模型层高，模板入口在模型高度横移到塔位，
                         * 再竖直下探到压缩塔片高度。 */
                        if ctx.compact.is_none() {
                            ctx.write_line(&format!("G1 Z{}", format_z(safe_z)));
                        }
                    } else if ctx.compact.is_some() {
                        /* 压缩塔：先在当前（模型）高度横移到塔上方，再在塔上方下探/抬到
                         * safe_z；绝不在模型上方直接写低 Z（Bambu crash guard 同义）。 */
                        ctx.write_line(&processed);
                        ctx.write_line(&format!("G1 Z{}", format_z(safe_z)));
                    } else {
                        ctx.write_line(&format!("{} Z{}", processed, format_z(safe_z)));
                    }
                    ctx.write_line("; FEATURE: Inner wall");
                    ctx.write_line(&format!(
                        "; LINE_WIDTH: {:.3}",
                        ctx.ir_data.machine.nozzle_diameter * tower::LINE_WIDTH_MULTIPLIER
                    ));
                    ctx.write_line(&format!(
                        ";Extruding Ratio: {}",
                        format_python_float(ctx.ir_data.tower.extrude_ratio)
                    ));
                    // 4 位小数：片高是两个 Z 相减来的，直接印会带出 `0.19999999999996`
                    // 这种浮点尾巴。
                    ctx.write_line(&format!(
                        "; LAYER_HEIGHT: {}",
                        format_python_float(math_round(slice_h, 4))
                    ));
                    let template_volume_per_mm = template_volume_per_mm(
                        ctx.ir_data.tower.extrude_ratio,
                        ctx.ir_data.machine.nozzle_diameter,
                    );
                    let forced_cross_rotation = ctx.pending_cross_rotation.take();
                    let layer_variant = ctx
                        .tower_layers
                        .pick_cross_rotation(forced_cross_rotation, ctx.tower_slice_seq)
                        .to_vec();
                    ctx.tower_slice_seq += 1;
                    let slicer_outer_speed =
                        ctx.ir_data.wiping.tower_print_speed * MM_PER_MINUTE;
                    let slicer_slow_speed = ctx
                        .ir_data
                        .wiping
                        .tower_print_speed
                        .min(ctx.ir_data.tower.glue_layer_speed)
                        * MM_PER_MINUTE;
                    let speed_ramp = ctx.ir_data.tower.tower_speed_ramp;
                    for cl in &layer_variant {
                        if cl.is_speed_ramp {
                            if is_slicer && slicer_dense {
                                let raw = if speed_ramp {
                                    // BBS WipeSpeedMap：密打前 5 条水平线逐档提速，之后保持末档。
                                    match cl.ramp_index {
                                        0 => 0.33 * slicer_outer_speed,
                                        1 => 0.375 * slicer_outer_speed,
                                        2 => 0.458 * slicer_outer_speed,
                                        3 => 0.875 * slicer_outer_speed,
                                        _ => slicer_outer_speed
                                            .min(0.875 * slicer_outer_speed + 50.0),
                                    }
                                } else {
                                    slicer_slow_speed
                                };
                                let speed = cap_feed_by_volumetric(
                                    raw,
                                    template_volume_per_mm,
                                    ctx.header_facts.max_volumetric_speed_mm3_s,
                                );
                                ctx.write_line(&format!("G1 F{}", format_speed_int(speed)));
                            } else {
                                let speed = cap_feed_by_volumetric(
                                    slicer_outer_speed,
                                    template_volume_per_mm,
                                    ctx.header_facts.max_volumetric_speed_mm3_s,
                                );
                                ctx.write_line(&format!("G1 F{}", format_speed(speed)));
                            }
                        } else if cl.is_g1_f9600 {
                            if is_slicer {
                                let raw = if slicer_dense {
                                    if speed_ramp {
                                        slicer_outer_speed
                                    } else {
                                        slicer_slow_speed
                                    }
                                } else {
                                    slicer_outer_speed
                                };
                                let speed = cap_feed_by_volumetric(
                                    raw,
                                    template_volume_per_mm,
                                    ctx.header_facts.max_volumetric_speed_mm3_s,
                                );
                                if slicer_dense {
                                    ctx.write_line(&format!("G1 F{}", format_speed_int(speed)));
                                } else {
                                    ctx.write_line(&format!("G1 F{}", format_speed(speed)));
                                }
                            } else {
                                let need_speed_limit = match ctx.ir_data.tower.fast_mode.as_str()
                                {
                                    "fast" => ctx.after_swap,
                                    "follow" => switch_tower_type <= 3,
                                    "custom" => ctx.after_swap,
                                    _ => false,
                                };
                                if need_speed_limit {
                                    let speed = cap_feed_by_volumetric(
                                        ctx.ir_data
                                            .wiping
                                            .tower_print_speed
                                            .min(ctx.ir_data.tower.glue_layer_speed)
                                            * MM_PER_MINUTE,
                                        template_volume_per_mm,
                                        ctx.header_facts.max_volumetric_speed_mm3_s,
                                    );
                                    ctx.write_line(&format!("G1 F{}", format_speed_int(speed)));
                                } else {
                                    let speed = cap_feed_by_volumetric(
                                        ctx.ir_data.wiping.tower_print_speed * MM_PER_MINUTE,
                                        template_volume_per_mm,
                                        ctx.header_facts.max_volumetric_speed_mm3_s,
                                    );
                                    ctx.write_line(&format!("G1 F{}", format_speed(speed)));
                                }
                            }
                        } else if cl.is_g1_f9600c {
                            let mut corner_speed = ctx.ir_data.wiping.tower_print_speed
                                * tower::TOWER_CORNER_SPEED_RATIO;
                            let need_speed_limit = match ctx.ir_data.tower.fast_mode.as_str() {
                                "fast" => ctx.after_swap,
                                "follow" => switch_tower_type <= 3,
                                "custom" => ctx.after_swap,
                                _ => false,
                            };
                            if need_speed_limit {
                                corner_speed = corner_speed.min(ctx.ir_data.tower.glue_layer_speed);
                            }
                            let corner_speed = cap_feed_by_volumetric(
                                corner_speed * MM_PER_MINUTE,
                                template_volume_per_mm,
                                ctx.header_facts.max_volumetric_speed_mm3_s,
                            );
                            ctx.write_line(&format!("G1 F{}", format_speed_int(corner_speed)));
                            ctx.corner_extra_flow_active = true;
                        } else if !cl.raw_line.is_empty() {
                            ctx.write_line(&cl.raw_line);
                        } else if cl.is_placeholder {
                            match cl.placeholder_key {
                                // 这一片落在哪就写哪：补片时它是层内那个中间 Z，
                                // 不是本层层顶（层顶留给这一层的最后一片）。
                                "NOZZLE_HEIGHT_ADJUST" => {
                                    ctx.write_line(&format!("G1 Z{};Tower Z", format_z(slice_z)));
                                }
                                "EXTRUDER_REFILL" => {
                                    ctx.write_line("G92 E0");
                                    ctx.write_line(&format!(
                                        "G1 E{}",
                                        format_e(ctx.ir_data.machine.retract_length)
                                    ));
                                    ctx.write_line("G92 E0");
                                }
                                "EXTRUDER_RETRACT" => {
                                    ctx.write_line("G92 E0");
                                    ctx.write_line(&format!(
                                        "G1 E-{}",
                                        format_e(math_round(
                                            (ctx.ir_data.machine.retract_length
                                                - TOWER_RETRACT_DIFF)
                                                .abs(),
                                            3,
                                        ))
                                    ));
                                    ctx.write_line("G92 E0");
                                }
                                _ => {}
                            }
                        } else if cl.is_g1_e_static {
                            let leave = ctx.leave();
                            let (sign, value) = if cl.static_e_kind == "retract" {
                                ("-", leave.tower_small_retract.unwrap_or(0.21))
                            } else {
                                ("", leave.tower_small_restore.unwrap_or(0.3))
                            };
                            let mag = crate::gcode::format_float(value);
                            let mag = mag.strip_prefix('0').unwrap_or(&mag);
                            ctx.write_line(&format!("G1 E{sign}{mag} F5400"));
                        } else if cl.is_g92_e0 {
                            ctx.write_line("G92 E0");
                        } else if cl.is_g1_with_e {
                            // `current_layer_height` 是层顶绝对 Z（见常量注释），
                            // 0.4 说的是「塔已经长过 0.4mm」。
                            if ctx.more_extrude_flag
                                && ctx.current_layer_height >= TOWER_HEIGHT_THRESHOLD
                            {
                                if cl.more_extrude_anchor != tower::TemplateAnchor::None {
                                    let more_s = match cl.more_extrude_anchor {
                                        tower::TemplateAnchor::MoreExtrudeCenter => {
                                            let more_e = ctx.leave().more_extrude_e.unwrap();
                                            let more_s = crate::gcode::format_float(more_e);
                                            more_s.strip_prefix('0').unwrap_or(&more_s).to_string()
                                        }
                                        tower::TemplateAnchor::MoreExtrudeSpoke => ".34".into(),
                                        tower::TemplateAnchor::None => unreachable!(),
                                    };
                                    let line = replace_template_e_value(&cl.template_line, &more_s);
                                    let processed = process_gcode_offset(
                                        &format!(
                                            "{} {}",
                                            line,
                                            crate::gcode::MARKER_MORE_EXTRUSION
                                        ),
                                        PathFact::tower_move(),
                                        ctx.tower_x_off(),
                                        ctx.tower_y_off(),
                                        0.0,
                                        crate::gcode::OffsetMode::Tower,
                                        ctx.ir_data,
                                    )?;
                                    ctx.write_line(&processed);
                                    ctx.corner_extra_flow_active = false;
                                } else if ctx.corner_extra_flow_active {
                                    let scaled_e =
                                        cl.template_e * (1.0 + tower::TOWER_CORNER_EXTRA_FLOW);
                                    ctx.write_line(&scale_cached_e_value(
                                        &cl.offset_applied,
                                        scaled_e,
                                        ratio,
                                    ));
                                    ctx.corner_extra_flow_active = false;
                                } else {
                                    ctx.write_line(&scale_cached_e_value(
                                        &cl.offset_applied,
                                        cl.template_e,
                                        ratio,
                                    ));
                                }
                            } else if ctx.corner_extra_flow_active {
                                let scaled_e =
                                    cl.template_e * (1.0 + tower::TOWER_CORNER_EXTRA_FLOW);
                                ctx.write_line(&scale_cached_e_value(
                                    &cl.offset_applied,
                                    scaled_e,
                                    ratio,
                                ));
                                ctx.corner_extra_flow_active = false;
                            } else {
                                ctx.write_line(&scale_cached_e_value(
                                    &cl.offset_applied,
                                    cl.template_e,
                                    ratio,
                                ));
                            }
                        } else if cl.is_g1_no_e {
                            ctx.write_line(&cl.offset_applied_ne);
                        } else if cl.is_travel_f30000 {
                            let replaced = cl.offset_applied_t.replacen(
                                "F30000",
                                &format!(
                                    "F{}",
                                    (ctx.ir_data.tower.travel_speed * MM_PER_MINUTE) as i64
                                ),
                                1,
                            );
                            ctx.write_line(&replaced);
                        }
                    }
                    /* 塔上润笔准备垫：在触发涂胶层之前的窗口内，把选定象限格铺满单向平行线
                    （水平/竖直逐层交替，窗口最后两层线距更小）。 */
                    if !is_slicer {
                        let advance = ctx.ir_data.prime.advance_layers.clamp(1, 5) as usize;
                        let pad_target = crate::postproc::prime_plan::pad_target_for_layer(
                            &ctx.tower_prime_events,
                            ctx.layer_seq,
                            advance,
                        )
                        .map(|(ev, dense)| (*ev, dense));
                        if let Some((ev, dense)) = pad_target {
                            let horizontal = ctx.layer_seq % 2 == 0;
                            let pad_lines = tower::pad::generate_pad_lines(
                                ev.quadrant as usize,
                                horizontal,
                                dense,
                                ctx.ir_data.machine.nozzle_diameter,
                            );
                            if !pad_lines.is_empty() {
                                let pad_speed = cap_feed_by_volumetric(
                                    ctx.ir_data.wiping.tower_print_speed * MM_PER_MINUTE,
                                    template_volume_per_mm,
                                    ctx.header_facts.max_volumetric_speed_mm3_s,
                                );
                                ctx.write_line(&format!("G1 F{}", format_speed(pad_speed)));
                                let x_off = ctx.tower_x_off();
                                let y_off = ctx.tower_y_off();
                                for pad_line in &pad_lines {
                                    let processed = process_gcode_offset(
                                        pad_line,
                                        PathFact::tower_move(),
                                        x_off,
                                        y_off,
                                        0.0,
                                        crate::gcode::OffsetMode::Tower,
                                        ctx.ir_data,
                                    )?;
                                    ctx.write_line(&processed);
                                }
                            }
                        }
                    }
                    ctx.write_line(&format!(
                        "G1 F{}",
                        format_speed(ctx.ir_data.machine.travel_speed * MM_PER_MINUTE)
                    ));
                    /* 这里决定的只是「外鞘那一圈」要不要出，**不是擦嘴有没有发生**。
                    擦嘴动作是塔块里每片都有的那几段（`; WIPE_START` / `; WIPE_END`
                    与塔内跨段空驶），换笔那一片和普通片都有；外鞘只是额外刷一圈。
                    斜肋结构下外鞘本来也只在第 0 层生成（见 `calculate_sheath_expansion`），
                    所以「有没有外鞘」不能拿来判断擦没擦。 */
                    let mut should_gen_sheath = true;
                    let should_gen_rib = ctx.ir_data.wiping.outer_structure == "rib";
                    match ctx.ir_data.tower.fast_mode.as_str() {
                        "fast" => should_gen_sheath = ctx.after_swap,
                        "follow" => should_gen_sheath = true,
                        "custom" => match ctx.ir_data.tower.wipe_mode.as_str() {
                            "on" => should_gen_sheath = true,
                            "off" => should_gen_sheath = false,
                            "auto" => should_gen_sheath = ctx.after_swap,
                            _ => should_gen_sheath = ctx.after_swap,
                        },
                        _ => {}
                    }
                    /* 无稀疏层：塔片与斜肋/护套都落在压缩塔顶；塔内空驶的 Safe Z
                     * 只按压缩后的当前片高算。`next_model_z` 是非压缩档用来兜住
                     * 「塔片落后模型层」的模型层顶，压缩档传当前片高即可。 */
                    let tower_safe_base = if ctx.compact.is_some() {
                        slice_z
                    } else {
                        ctx.current_layer_height
                    };
                    if should_gen_sheath {
                        let sheath_flow = if ctx.ir_data.tower.layer_count == 0 {
                            ctx.effective_first_layer_flow()
                        } else {
                            1.0
                        };
                        let sheath_speed = cap_feed_by_volumetric(
                            ctx.ir_data.tower.sheath_speed * MM_PER_MINUTE,
                            sheath_volume_per_mm(
                                ctx.ir_data.machine.nozzle_diameter,
                                slice_h,
                                sheath_flow,
                                ctx.ir_data.wiping.tower_extrude_ratio,
                            ),
                            ctx.header_facts.max_volumetric_speed_mm3_s,
                        );
                        let sheath_lines = tower::generate_sheath_gcode(
                            ctx.ir_data.tower.layer_count,
                            slice_z,
                            slice_h,
                            ctx.ir_data.machine.first_layer_height,
                            ctx.ir_data.wiping.wiper_x,
                            ctx.ir_data.wiping.wiper_y,
                            ctx.ir_data.machine.travel_speed * MM_PER_MINUTE,
                            sheath_speed,
                            ctx.ir_data.machine.retract_length,
                            ctx.ir_data.machine.nozzle_diameter,
                            ctx.ir_data.wiping.outer_structure.as_str(),
                            ctx.ir_data.sheath.base_expand,
                            ctx.ir_data.sheath.enable_height,
                            ctx.ir_data.sheath.converge_layers,
                            ctx.ir_data.sheath.wall_width,
                            final_tower_height,
                            1.0,
                            tower_safe_base,
                            ctx.ir_data.tower.safe_z_offset,
                            ctx.tower_bbox.min_x,
                            ctx.tower_bbox.min_y,
                            ctx.ir_data.wiping.tower_extrude_ratio,
                            ctx.ir_data.tower.leave_wipe_speed * MM_PER_MINUTE,
                            ctx.leave().spiral_lift_speed.unwrap() * MM_PER_MINUTE,
                            &ctx.leave().wipe_retract_mode.clone().unwrap_or_default(),
                            ctx.leave().wipe_retract_amount.unwrap_or(0.38),
                            ctx.leave().swap_spiral_accel.unwrap(),
                        );
                        if let Some(lines) = sheath_lines.filter(|l| !l.is_empty()) {
                            ctx.write_lines(&lines);
                        }
                    }
                    if should_gen_rib {
                        let configured_rib_speed = if ctx.ir_data.tower.rib_speed_mode == "custom" {
                            ctx.ir_data.tower.rib_speed_value * MM_PER_MINUTE
                        } else {
                            ctx.ir_data.wiping.tower_print_speed * MM_PER_MINUTE
                        };
                        let rib_flow = if ctx.ir_data.tower.layer_count == 0 {
                            ctx.effective_first_layer_flow()
                        } else {
                            1.0
                        };
                        let rib_speed = cap_feed_by_volumetric(
                            configured_rib_speed,
                            rib_volume_per_mm(
                                ctx.ir_data.machine.nozzle_diameter,
                                slice_h,
                                rib_flow,
                                ctx.ir_data.wiping.tower_extrude_ratio,
                            ),
                            ctx.header_facts.max_volumetric_speed_mm3_s,
                        );
                        let rib_lines = tower::generate_rib_gcode(
                            ctx.ir_data.tower.layer_count,
                            slice_z,
                            slice_h,
                            ctx.ir_data.machine.first_layer_height,
                            final_tower_height,
                            ctx.ir_data.wiping.wiper_x,
                            ctx.ir_data.wiping.wiper_y,
                            ctx.ir_data.tower.travel_speed * MM_PER_MINUTE,
                            rib_speed,
                            ctx.ir_data.machine.retract_length,
                            ctx.ir_data.machine.nozzle_diameter,
                            ctx.ir_data.rib.extra_length,
                            ctx.ir_data.rib.width,
                            ctx.ir_data.rib.fillet_wall,
                            1.0,
                            ctx.ir_data.rib.bottom_fill_style.as_str(),
                            (ctx.ir_data.machine.min_x + ctx.ir_data.machine.max_x) / 2.0,
                            (ctx.ir_data.machine.min_y + ctx.ir_data.machine.max_y) / 2.0,
                            tower_safe_base,
                            ctx.ir_data.tower.safe_z_offset,
                            ctx.tower_bbox.min_x,
                            ctx.tower_bbox.min_y,
                            ctx.ir_data.wiping.tower_extrude_ratio,
                            tower_chamfer_steps(ctx.ir_data, slice_z),
                            ctx.ir_data.tower.leave_wipe_speed * MM_PER_MINUTE,
                            ctx.leave().spiral_lift_speed.unwrap() * MM_PER_MINUTE,
                            &ctx.leave().wipe_retract_mode.clone().unwrap_or_default(),
                            ctx.leave().wipe_retract_amount.unwrap_or(0.38),
                            ctx.leave().swap_spiral_accel.unwrap(),
                        );
                        if let Some(lines) = rib_lines.filter(|l| !l.is_empty()) {
                            ctx.write_lines(&lines);
                        }
                    }
                    ctx.ir_data.tower.layer_count += 1;
                    ctx.last_tower_z = slice_z;
                    ctx.last_tower_h = slice_h;
                    ctx.nominal_tower_height = slice_z;
                }
                // 塔顶只认最后一片打到的那个 Z。合片后一层可能不出片（余量顺延），
                // 这时候写成层顶就会把塔顶虚报高一截 —— `;Prepare for next tower` 的
                // `G1 Z`、`;Lower pentip`、`;Shielding Nozzle` 都读它。
                // 「换料后第几层」：一层推一次，与本层有没有出塔片无关。
                // 塔片可能因合片顺延而不生成，但层数照推。
                if ctx.switch_tower_type <= 3 {
                    ctx.switch_tower_type += 1;
                }
                if ctx.more_extrude_flag {
                    ctx.more_extrude_flag = false;
                }
                // 「刚换过笔」只对紧跟的那一片有效。
                if ctx.after_swap {
                    ctx.after_swap = false;
                }
                let safe_z = layer_top_z + ctx.ir_data.tower.safe_z_offset;
                let leaving = process_gcode_offset(
                    &format!(
                        "G1 X{} Y{}",
                        crate::gcode::format_float(tower::LEAVE_TOWER_X),
                        crate::gcode::format_float(tower::LEAVE_TOWER_Y)
                    ),
                    PathFact::tower_move(),
                    ctx.tower_x_off(),
                    ctx.tower_y_off(),
                    safe_z,
                    crate::gcode::OffsetMode::Tower,
                    ctx.ir_data,
                )?;
                if is_slicer {
                    ctx.write_line(&format!("G1 Z{}", format_z(safe_z)));
                    ctx.write_line(&format!(
                        "{} ;Leaving Wiping Tower ;MKP_STAGE: LeaveTower ; 离开擦料塔",
                        leaving
                    ));
                } else {
                    ctx.write_line(&format!(
                        "{} Z{} ;Leaving Wiping Tower ;MKP_STAGE: LeaveTower ; 离开擦料塔",
                        leaving,
                        format_z(safe_z)
                    ));
                }
                /* 实验开关：无稀疏层离塔回模型前，在当前层支撑体外缘做一段外伸回擦；
                 * 只认 Support / Support body，延伸段避开整层挤出线与塔框，找不到合法点
                 * 就保持原路径。用 `remaining` 预读，**不消费**任何输入行。 */
                let purge_changed_feature = ctx.compact.is_some()
                    && ctx.ir_data.tower.no_sparse_support_purge
                    && ctx
                        .balcony_wipes
                        .contains_key(&support_wipe::z_key(ctx.current_layer_height));
                ctx.write_line(&format!(
                    "; LAYER_HEIGHT: {}",
                    format_python_float(ctx.local_thickness)
                ));
                // 下一步要横跨回模型：切片器给这一条配的加速度是按「收尾点离模型 9mm」
                // 定的，塔把它拉长了几十倍，必须抬回来（见 `TOWER_TRAVEL_ACCEL_FLOOR`）。
                ctx.accel_floor_pending = true;
                ctx.transfer_speed_pending = true;
                ctx.remove_g3_flag = true;

                // 把 feature 上下文还给切片器。
                //
                // 这一层最前面写的是塔块的 `; FEATURE: Inner wall`（要那个黄，不能改）；
                // 而原文回到模型段时**不会**重发 FEATURE —— Bambu 只在 feature 变化时才写。
                // 于是从塔块到本层结束的所有模型走线都会挂在「内墙」名下：
                // 预览里模型支撑被染成内墙黄，`切片结果` 面板的内墙占比也跟着虚高。
                // 这里补一条，位置就是 Bambu 自己会写的那一处（塔块之后、原文第一段之前）。
                if let Some(feat) = ctx.slicer_feature.clone() {
                    if purge_changed_feature || feat != "Inner wall" {
                        ctx.write_line(&format!("; FEATURE: {feat}"));
                    }
                }

                // 规划器把层内差值切到不超过上限了；只有「切到 32 片仍超上限」
                // （一层厚过 32 × max ≈ 9mm）才会走到这里 —— 记下来给报告页看。
                if let Some(first) = slices
                    .iter()
                    .find(|s| s.height > bounds.max + tower::plan::SLICE_EPS)
                {
                    pass2_stats.tower_layer_height_warnings.push(
                        crate::postproc::pass1::TowerLayerHeightWarning {
                            z: layer_top_z,
                            layer_height: first.height,
                            max_lh: bounds.max,
                        },
                    );
                }
            }
        }

        if trimmed.starts_with("; layer num/total_layer_count") {
            // 空条目也追加：挤出窗口中陈旧墙体，避免假阳性碰撞
            ctx.collision_check.push(CollisionLayer::new(std::mem::take(
                &mut ctx.collision_walls,
            )));
            if ctx.collision_check.len()
                > tower_collision_keep_layers(ctx.ir_data.machine.typical_layer_height)
            {
                ctx.collision_check.remove(0);
            }
            ctx.supports.clear();
        }

        // 碰撞特征收集（所有可能形成实体表面的 FEATURE）
        let is_collision_feature = has_slicer_comment_prefix(trimmed, "FEATURE: Outer wall")
            || has_slicer_comment_prefix(trimmed, "FEATURE: Inner wall")
            || has_slicer_comment_prefix(trimmed, "FEATURE: Top surface")
            || has_slicer_comment_prefix(trimmed, "FEATURE: Internal infill")
            || has_slicer_comment_prefix(trimmed, "FEATURE: Bridge")
            || has_slicer_comment_prefix(trimmed, "FEATURE: Support")
            || has_slicer_comment_prefix(trimmed, "FEATURE: Ironing");
        if is_collision_feature {
            ctx.add_collision_line_flag = true;
        }
        if ctx.add_collision_line_flag && trimmed.starts_with("G1 X") && trimmed.contains('E') {
            ctx.collision_walls.push(trimmed.to_string());
        }
        if has_slicer_comment_prefix(trimmed, "FEATURE:") && !is_collision_feature {
            ctx.add_collision_line_flag = false;
        }

        if !ctx.remove_wrap_detect_flag && !ctx.remove_timelapse_flag {
            ctx.allow_print_flag = true;
        }

        // 删除范围只到离塔后第一条带 E 的 G1：切片器那条 F5400 螺旋紧挨离塔行，
        // MKP 塔块自己会在后面写 F<螺旋速度> 的收笔螺旋，两条都留就抬升两次。
        // 模型自身的 G3 不在这个范围里，不动。
        if ctx.remove_g3_flag && trimmed.contains("G1 X") && trimmed.contains('E') {
            ctx.remove_g3_flag = false;
        }

        if ctx.remove_g3_flag && trimmed.contains("G3 Z") {
            ctx.remove_g3_flag = false;
            ctx.allow_print_flag = false;
        }

        if has_slicer_comment_prefix(trimmed, "SKIPTYPE: head_wrap_detect") {
            let should_remove = ctx.ir_data.safety.disable_3rd_layer_clog_detect
                || (ctx.toml_machine != "A1" && ctx.toml_machine != "A1_MINI");
            if should_remove {
                ctx.allow_print_flag = false;
                ctx.remove_wrap_detect_flag = true;
            }
        }

        if has_slicer_comment_prefix(trimmed, "SKIPTYPE: timelapse")
            && ctx.ir_data.safety.disable_timelapse
        {
            ctx.allow_print_flag = false;
            ctx.remove_timelapse_flag = true;
        }

        // Bambu Studio 直接输出的延时摄影段（独有注释触发）
        if ctx.ir_data.safety.disable_timelapse
            && trimmed.contains(
                "don't support timelapse gcode in spiral_mode and by object sequence for I3 structure printer",
            )
        {
            ctx.allow_print_flag = false;
            ctx.remove_timelapse_flag = true;
        }

        if (ctx.remove_wrap_detect_flag || ctx.remove_timelapse_flag)
            && trimmed.contains("; SKIPPABLE_END")
        {
            ctx.remove_wrap_detect_flag = false;
            ctx.remove_timelapse_flag = false;
            ctx.allow_print_flag = true;
            continue;
        }

        // 机器结束 gcode 段中的延时摄影过滤
        if trimmed.contains("; MACHINE_END_GCODE_START") {
            ctx.end_gcode_started = true;
        }

        if ctx.end_gcode_started && ctx.ir_data.safety.disable_timelapse {
            if trimmed.contains("M1002 judge_flag timelapse_record_flag") {
                ctx.end_gcode_timelapse_block = true;
                continue;
            }
            if ctx.end_gcode_timelapse_block {
                if trimmed.starts_with("M623") {
                    ctx.end_gcode_timelapse_block = false;
                }
                continue;
            }
        }

        // 清除切片器原始擦拭残留（底面涂胶层插入后）
        if ctx.bottom_glue_inserted_this_layer
            && !ctx.skip_slicer_wipe
            && trimmed.starts_with("; WIPE_START")
        {
            ctx.skip_slicer_wipe = true;
        }
        if ctx.skip_slicer_wipe {
            if trimmed.contains("; layer num") {
                ctx.skip_slicer_wipe = false;
                // 不 continue，让此行正常写入
            } else {
                continue;
            }
        }

        // —— 出行的唯一消费点 ——
        // 后续要用的标记判定先算成值（bool / Option<f64>，零分配；逐条与旧实现同序），
        // `trimmed` 对 `line` 的借用到此结束 —— 原行（或被 Adjust 改写的那份）可以
        // **移动**进 sink，不再每行一次 `to_string`。
        let h_reset_status = trimmed.contains(";===== reset machine status");
        let h_layer_height = trimmed.starts_with("; LAYER_HEIGHT:");
        let h_lower_pentip = trimmed.contains(crate::gcode::MARKER_LOWER_PENTIP);
        let h_shield_nozzle = trimmed.contains(crate::gcode::MARKER_SHIELD_NOZZLE);
        let h_lift_z = trimmed.contains(crate::gcode::MARKER_LIFT_Z);
        let lift_z_first = if h_lift_z {
            num_strip(trimmed).first().copied()
        } else {
            None
        };
        let h_prepare_next_tower = trimmed.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER);
        /* 短涂胶跳过塔片的层：本层所有塔位定位 / 塔上擦嘴 / 降笔尖动作都不输出。 */
        let skip_short_glue_tower = ctx.ir_data.tower.use_towers && ctx.is_short_glue_skip_layer();
        let h_adjust_cooling = trimmed.contains(crate::gcode::MARKER_ADJUST_COOLING);
        // 回填标志的唯一置位处：pass1 在取笔块里写出这条 marker，主循环逐行遇到它时
        // 记账。marker 到 `;Prepare for next tower` 的行距由切片器决定，不设窗口。
        let h_rising_nozzle = trimmed.contains(crate::gcode::MARKER_RISING_NOZZLE);
        // 支撑体特征注释行：小阳台台阶插在这一行之前（原行走完会重新声明 `; FEATURE:`）。
        // 加速度下限那一处要在 `line` 被移动之后用，值先取出来。
        let m204_value = if trimmed.starts_with("M204 S") {
            num_strip(trimmed).first().copied()
        } else {
            None
        };
        // 记住切片器当前那一档 feature（只认原文里的 `; FEATURE:` 行；
        // MKP 塔块自己写的那条走 `write_line`，不经过这里，不会污染这一格）。
        // 塔块结束时靠它把上下文还回去 —— 见「把 feature 上下文还给切片器」。
        if let Some(feat) = crate::gcode::is_feature_line(trimmed) {
            if ctx.slicer_feature.as_deref() != Some(feat) {
                ctx.slicer_feature = Some(feat.to_string());
            }
        }
        let need_transfer_f = ctx.transfer_speed_pending
            && trimmed.starts_with("G1 ")
            && trimmed.contains(" X")
            && !trimmed.contains('F');
        let out_line = adjusted.unwrap_or(line);

        if ctx.allow_print_flag {
            // 主涂胶块的取笔 marker 走这里；底面涂胶块由 `:1193` 那一支置同一标志，
            // 两条路径互斥，不会重复记账。销账在 `handle_prepare_next_tower` 发完回填。
            if h_rising_nozzle {
                ctx.pen_change_flag = true;
            }
            // 离塔后的第一条加速度：低于下限就抬回来。只动这一条，别处的 M204 原样保留。
            if let Some(current) = m204_value
                && ctx.accel_floor_pending
            {
                ctx.accel_floor_pending = false;
                let floor = ctx.leave().travel_accel_floor.unwrap();
                if current < TOWER_TRAVEL_ACCEL_RAISE_BELOW {
                    ctx.write_line(&format!("M204 S{}", floor as i64));
                    continue;
                }
            }
            // Go 的 m630Inserted 是每轮循环内新建的局部量，检查处恒为 false —— 逐字保持
            if ctx.ir_data.safety.disable_front_cover_alarm
                && ctx.toml_machine == "P1S"
                && h_reset_status
            {
                ctx.write_line_owned(out_line);
                ctx.write_line("M630 S0 P0");
                continue;
            }
            if need_transfer_f {
                ctx.transfer_speed_pending = false;
                let speed = ctx.leave().leave_transfer_speed.unwrap() * MM_PER_MINUTE;
                // 原文这条横跨线没写 F，会继承离塔中转的 F12000（慢 3.5 倍）；
                // 补上切片器口径的 F42000。
                let with_f = format!("{out_line} F{}", crate::gcode::format_speed_int(speed));
                ctx.write_line(&with_f);
                continue;
            }
            ctx.write_line_owned(out_line);
            if ctx.pending_first_layer_tower && h_layer_height {
                ctx.pending_first_layer_tower = false;
                ctx.emit_first_layer_tower(final_tower_height)?;
            }
        }

        if h_lower_pentip && !skip_short_glue_tower {
            ctx.write_line(&format!(
                "G1 Z{}",
                format_z(ctx.nominal_tower_height + ctx.ir_data.toolhead.z_offset)
            ));
        }

        if h_shield_nozzle && !skip_short_glue_tower {
            let (x_off, y_off) = (ctx.tower_x_off(), ctx.tower_y_off());
            ctx.write_line_offset(
                &format!(
                    "G1 X{} Y{}",
                    crate::gcode::format_float(tower::WIPE_CENTER_X),
                    crate::gcode::format_float(tower::WIPE_CENTER_Y)
                ),
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
            ctx.write_line(&format!("G1 Z{}", format_z(ctx.nominal_tower_height)));
            let variable_wipe_code = format!("G1 X15 Y2{}", crate::gcode::get_pseudo_random());
            if ctx.ir_data.filament.filament_type == "PLA" {
                ctx.write_line_offset(
                    &variable_wipe_code,
                    PathFact::tower_move(),
                    x_off,
                    y_off,
                    0.0,
                    crate::gcode::OffsetMode::Normal,
                )?;
                ctx.write_line_offset(
                    &format!(
                        "G1 X{} Y{}",
                        crate::gcode::format_float(tower::WIPE_CENTER_X),
                        crate::gcode::format_float(tower::WIPE_CENTER_Y)
                    ),
                    PathFact::tower_move(),
                    x_off,
                    y_off,
                    0.0,
                    crate::gcode::OffsetMode::Normal,
                )?;
                ctx.write_line_offset(
                    &variable_wipe_code,
                    PathFact::tower_move(),
                    x_off,
                    y_off,
                    0.0,
                    crate::gcode::OffsetMode::Normal,
                )?;
                ctx.write_line_offset(
                    &format!(
                        "G1 X{} Y{}",
                        crate::gcode::format_float(tower::WIPE_CENTER_X),
                        crate::gcode::format_float(tower::WIPE_CENTER_Y)
                    ),
                    PathFact::tower_move(),
                    x_off,
                    y_off,
                    0.0,
                    crate::gcode::OffsetMode::Normal,
                )?;
            }
            ctx.write_line_offset(
                &variable_wipe_code,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
            ctx.write_line_offset(
                &format!(
                    "G1 X{} Y{}",
                    crate::gcode::format_float(tower::WIPE_CENTER_X),
                    crate::gcode::format_float(tower::WIPE_CENTER_Y)
                ),
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
            ctx.write_line_offset(
                &variable_wipe_code,
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
            ctx.write_line_offset(
                &format!(
                    "G1 X{} Y{}",
                    crate::gcode::format_float(tower::WIPE_ALT_X),
                    crate::gcode::format_float(tower::WIPE_ALT_Y)
                ),
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
            ctx.write_line_offset(
                &format!("G1 X20 Y1{}", crate::gcode::get_pseudo_random()),
                PathFact::tower_move(),
                x_off,
                y_off,
                0.0,
                crate::gcode::OffsetMode::Normal,
            )?;
            /* 无稀疏层：Shielding/擦嘴同样发生在压缩塔顶；擦完先回安全高度再横移。 */
            if ctx.compact.is_some() {
                let safe_z = ctx.current_layer_height + ctx.ir_data.tower.safe_z_offset;
                ctx.write_line(&format!(
                    "G1 Z{} ;Ascend from compacted wipe",
                    format_z(safe_z)
                ));
            }
        }

        if let Some(lift_z) = lift_z_first {
            let comp = math_round(ctx.nominal_tower_height + TOWER_HEIGHT_COMP_OFFSET, 3);
            if comp > lift_z {
                ctx.write_line(&format!("G1 Z{};Compensation", format_z(comp)));
            }
        }

        if h_prepare_next_tower {
            ctx.handle_prepare_next_tower()?;
        }

        if h_adjust_cooling {
            ctx.write_line(&format!(
                "G1 Z{}",
                format_z(math_round(
                    ctx.nominal_tower_height + TOWER_HEIGHT_COMP_OFFSET,
                    3,
                ))
            ));
        }
    }

    // 两个跳段标志靠「下一层的 layer num」/ `M623` 收口。走到 EOF 还开着，
    // 说明收尾标记缺失，后面的 G-code 已被 continue 吞掉 —— 报错，不静默出缺尾的件。
    if ctx.skip_slicer_wipe {
        return Err(crate::diag::PostprocError::Processing {
            message:
                "切片器 wipe 跳段到文件末尾仍未收口（缺 `; layer num`）—— 拒绝写出缺尾的 G-code"
                    .into(),
        });
    }
    if ctx.end_gcode_timelapse_block {
        return Err(crate::diag::PostprocError::Processing {
            message: "延时摄影跳段到文件末尾仍未收口（缺 `M623`）—— 拒绝写出缺尾的 G-code".into(),
        });
    }
    if ctx.pending_first_layer_tower {
        ctx.pending_first_layer_tower = false;
        ctx.emit_first_layer_tower(final_tower_height)?;
    }

    progress(99.0, "第二遍扫描: 99%".to_string());

    if support_extrusion_count > 0 {
        tracing::info!(count = support_extrusion_count, "支撑挤出调整");
    }

    let tower_height = ctx.last_tower_z;
    let travel_f = ctx.ir_data.machine.travel_speed * MM_PER_MINUTE;
    let speed_mm_min = |v: f64| {
        let s = if v > 0.0 { v } else { 30.0 };
        s * MM_PER_MINUTE
    };
    let style = support_machine::Style {
        travel_f,
        balcony_f: speed_mm_min(ctx.ir_data.tower.no_sparse_support_balcony_speed),
        wipe_f: speed_mm_min(ctx.ir_data.tower.no_sparse_support_wipe_speed),
        safe_z_offset: ctx.ir_data.tower.safe_z_offset,
        line_spacing: support_wipe::line_spacing_for_nozzle(
            ctx.ir_data.tower.no_sparse_support_line_spacing,
            ctx.ir_data.machine.nozzle_diameter,
        ),
        line_width: support_wipe::line_width_for_nozzle(ctx.ir_data.machine.nozzle_diameter),
        retract_len: ctx.ir_data.machine.retract_length.max(0.05),
        prime_len: if ctx.ir_data.tower.return_prime > 0.0 {
            ctx.ir_data.tower.return_prime
        } else {
            0.4
        },
    };
    let mut lines = std::mem::take(&mut ctx.sink.lines);
    if ctx.compact.is_some() && ctx.ir_data.tower.no_sparse_support_purge {
        let skip_layers: HashSet<i64> = ctx
            .compact
            .map(|s| {
                s.layers
                    .iter()
                    .filter(|l| l.short_glue_skip)
                    .map(|l| support_wipe::z_key(l.top_z))
                    .collect()
            })
            .unwrap_or_default();
        let mode = if ctx
            .ir_data
            .tower
            .no_sparse_support_skip_retract_mode
            .trim()
            .eq_ignore_ascii_case("custom")
        {
            support_wipe::SkipRetractMode::Custom
        } else {
            support_wipe::SkipRetractMode::Follow
        };
        let raw_skip_retract = ctx.ir_data.tower.no_sparse_support_skip_retract;
        let skip_retract = (if raw_skip_retract > 0.0 {
            -raw_skip_retract
        } else {
            raw_skip_retract
        })
        .clamp(-5.0, 0.0);
        let skip_swap = support_machine::SkipSwap {
            layers: skip_layers,
            mode,
            retract: skip_retract,
            prime: ctx
                .ir_data
                .tower
                .no_sparse_support_skip_prime
                .clamp(0.0, 10.0),
        };
        let steps = std::mem::take(&mut ctx.balcony_steps);
        let wipes = std::mem::take(&mut ctx.balcony_wipes);
        let pads = std::mem::take(&mut ctx.balcony_pads);
        lines = support_machine::rewrite(lines, steps, wipes, pads, &style, Some(&skip_swap))?;
    }
    Ok(Pass2Output {
        lines,
        tower_height,
    })
}

#[cfg(test)]
mod spread_extrude_tests {
    use super::tower_extrude_ratio;

    /// 底部倒角按爬升高度记步，不按片序号：0.08 层高时两者等价，
    /// 合片之后（一片 0.24/0.28）倒角高度才不会跟着翻三倍。
    #[test]
    fn tower_chamfer_steps_follow_height_not_slice_index() {
        let mut ir = crate::ir::Ir::default();
        ir.machine.first_layer_height = 0.2;
        ir.machine.typical_layer_height = 0.08;
        // 0.08 一致：第 k 片（Z = 0.2 + 0.08*(k+1)）算出 k。
        for k in 0..5 {
            let z = 0.2 + 0.08 * (k + 1) as f64;
            assert_eq!(super::tower_chamfer_steps(&ir, z), k, "0.08 第 {k} 片");
        }
        // 合片：0.24 一片也要按高度算 —— 第二片就爬了 0.48。
        assert_eq!(super::tower_chamfer_steps(&ir, 0.44), 2);
        assert_eq!(super::tower_chamfer_steps(&ir, 0.68), 5);
        // 0.2 层高同理。
        ir.machine.typical_layer_height = 0.2;
        assert_eq!(super::tower_chamfer_steps(&ir, 0.4), 0);
        assert_eq!(super::tower_chamfer_steps(&ir, 0.8), 2);
    }

    /// 比例 = 层高折算 × 用户倍率。0.4 与喷嘴直径无关，它是 `0.08 / 0.2`。
    #[test]
    fn tower_extrude_ratio_is_layer_height_times_user() {
        assert_eq!(tower_extrude_ratio(0.2, 1.0), 1.0);
        assert_eq!(tower_extrude_ratio(0.08, 1.0), 0.4);
        assert_eq!(tower_extrude_ratio(0.08, 1.2), 0.48);
        assert_eq!(tower_extrude_ratio(0.28, 1.0), 1.4);
    }

    /// 塔片最小层高：0.4 喷嘴 0.08，0.2 喷嘴 0.06（不是 0.04）。
    #[test]
    fn min_layer_height_follows_the_nozzle_with_a_floor() {
        assert!((super::tower_min_layer_height(0.4) - 0.08).abs() < 1e-9);
        assert!((super::tower_min_layer_height(0.2) - 0.06).abs() < 1e-9);
        assert!((super::tower_min_layer_height(0.6) - 0.12).abs() < 1e-9);
    }

    /// 平滑过渡的步长 = 0.15 × 喷嘴，按 0.001 取整：0.4 → 0.06、0.2 → 0.03。
    #[test]
    fn smooth_step_follows_the_nozzle() {
        assert!((super::tower_smooth_max_step(0.4) - 0.06).abs() < 1e-9);
        assert!((super::tower_smooth_max_step(0.2) - 0.03).abs() < 1e-9);
        // 永远小于一片的上限：步长不该比能打的一片还厚。
        for d in [0.2, 0.4, 0.6, 0.8] {
            assert!(super::tower_smooth_max_step(d) < super::tower_max_layer_height(d));
        }
    }

    #[test]
    fn tower_header_facts_read_limits_and_flow_ratios_only_before_end() {
        let lines = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let facts = super::tower_header_facts_from_header(&lines(&[
            "; CONFIG_BLOCK_START",
            "; filament_max_volumetric_speed = 1",
            "; initial_layer_flow_ratio = 0.94",
            "; filament_flow_ratio = 0.98",
            "; CONFIG_BLOCK_END",
        ]));
        assert_eq!(facts.max_volumetric_speed_mm3_s, 1.0);
        assert_eq!(facts.initial_layer_flow_ratio, 0.94);
        assert_eq!(facts.filament_flow_ratio, 0.98);

        let multi = super::tower_header_facts_from_header(&lines(&[
            "; CONFIG_BLOCK_START",
            "; filament_max_volumetric_speed = 12, 3.5, 8",
            "; CONFIG_BLOCK_END",
        ]));
        assert_eq!(multi.max_volumetric_speed_mm3_s, 3.5, "多值取最小正值");
        assert_eq!(multi.initial_layer_flow_ratio, 1.0);
        assert_eq!(multi.filament_flow_ratio, 1.0);

        let zero = super::tower_header_facts_from_header(&lines(&[
            "; CONFIG_BLOCK_START",
            "; filament_max_volumetric_speed = 0",
            "; initial_layer_flow_ratio = 0",
            "; filament_flow_ratio = -1",
            "; CONFIG_BLOCK_END",
        ]));
        assert_eq!(zero, super::TowerHeaderFacts::default(), "0/非正按默认值");
        assert_eq!(zero.effective_first_layer_flow(1.2), 1.2);

        let after = super::tower_header_facts_from_header(&lines(&[
            "; CONFIG_BLOCK_START",
            "; CONFIG_BLOCK_END",
            "; filament_max_volumetric_speed = 5",
            "; initial_layer_flow_ratio = 0.5",
        ]));
        assert_eq!(
            after,
            super::TowerHeaderFacts::default(),
            "配置块结束后的同名字段不算"
        );
    }

    #[test]
    fn effective_first_layer_flow_multiplies_slicer_ratios_and_drives_speed_cap() {
        let facts = super::TowerHeaderFacts {
            max_volumetric_speed_mm3_s: 0.5,
            initial_layer_flow_ratio: 0.8,
            filament_flow_ratio: 0.94,
        };
        // MKP 1.2 是相对切片器正常流量的倍率：1.2 × 首层流量比 × 耗材流量比。
        let effective = facts.effective_first_layer_flow(1.2);
        assert!((effective - 1.2 * 0.8 * 0.94).abs() < 1e-12);

        // 改小切片器首层流量比：E 变小，同时同一条挤出速度可放得更高（不被旧上限误压）。
        let vol = super::sheath_volume_per_mm(0.2, 0.1, effective, 1.0);
        let feed = 60.0 * 60.0;
        let capped = super::cap_feed_by_volumetric(feed, vol, facts.max_volumetric_speed_mm3_s);
        assert!(capped < feed, "合成流量超上限时应压低速度");
        let lower = super::TowerHeaderFacts {
            initial_layer_flow_ratio: 0.4,
            ..facts
        };
        let lower_vol =
            super::sheath_volume_per_mm(0.2, 0.1, lower.effective_first_layer_flow(1.2), 1.0);
        let lower_capped =
            super::cap_feed_by_volumetric(feed, lower_vol, lower.max_volumetric_speed_mm3_s);
        assert!(
            lower_capped > capped,
            "首层流量比改小后塔首层速度上限应跟着放宽：{capped} -> {lower_capped}"
        );
        assert!((lower_capped / capped - 2.0).abs() < 1e-12);
    }

    #[test]
    fn small_nozzle_tower_feeds_are_capped_by_volume_and_first_layer_speed() {
        // 真实 0.2 喷嘴 PETG 输入：0.1 首层、1.2 首层流量、上限 1 mm³/s、首层 16 mm/s。
        let sheath_vol = super::sheath_volume_per_mm(0.2, 0.1, 1.2, 1.0);
        let rib_vol = super::rib_volume_per_mm(0.2, 0.1, 1.2, 1.0);
        assert!((sheath_vol - 0.027425).abs() < 1e-6);
        assert!((rib_vol - 0.027425).abs() < 1e-6);
        let sheath_cap = super::cap_first_layer_feed(
            super::cap_feed_by_volumetric(40.0 * 60.0, sheath_vol, 1.0),
            16.0,
        );
        let rib_cap = super::cap_first_layer_feed(
            super::cap_feed_by_volumetric(200.0 * 60.0, rib_vol, 1.0),
            16.0,
        );
        assert_eq!(sheath_cap, 960.0, "首层护套应压到 16 mm/s = F960");
        assert_eq!(rib_cap, 960.0, "首层斜肋应压到 16 mm/s = F960");

        // 后续塔层模板：slice_h 0.06 → 折算 0.3，体积流量上限约 43 mm/s。
        let extrude_ratio = tower_extrude_ratio(0.06, 1.0);
        let template_vol = super::template_volume_per_mm(extrude_ratio, 0.4);
        let template_cap = super::cap_feed_by_volumetric(200.0 * 60.0, template_vol, 1.0);
        assert!(
            template_cap > 2500.0 && template_cap < 2650.0,
            "模板主路径 F 应压到约 2580 mm/min，实际 {template_cap}"
        );
        let corner_cap = super::cap_feed_by_volumetric(80.0 * 60.0, template_vol, 1.0);
        assert!(corner_cap < 3000.0, "拐角同样受体积上限约束");
    }

    #[test]
    fn feed_caps_are_noops_without_profile_limits() {
        assert_eq!(super::cap_feed_by_volumetric(12000.0, 0.027, 0.0), 12000.0);
        assert_eq!(super::cap_first_layer_feed(12000.0, 0.0), 12000.0);
        assert_eq!(super::cap_feed_by_volumetric(12000.0, 0.0, 1.0), 12000.0);
    }
}

#[cfg(test)]
mod material_state_tests {
    use super::*;

    #[test]
    fn material_state_selects_wall_slot_and_dense_layers() {
        let mut ir = Ir::default();
        ir.filament.filament_type = "PETG".to_string();
        let lines: Vec<String> = [
            "; filament: 1,2,3",
            "; filament_type = PLA;PETG;PETG",
            "; Z_HEIGHT: 0.2",
            "T0",
            "T1",
            "; Z_HEIGHT: 0.4",
            "T1",
            "; Z_HEIGHT: 0.6",
            "T1",
            "T2",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let st = precompute_material_state(&ir, &lines, &[0.4]);
        assert_eq!(st.categories, vec!["PETG".to_string(), "PLA".to_string()]);
        assert_eq!(st.wall_category, "PETG");
        assert_eq!(st.layer_categories.len(), 3);
        assert!(st.dense_layers.contains(&support_wipe::z_key(0.4)));
        assert!(st.dense_layers.contains(&support_wipe::z_key(0.2)));
        assert!(!st.dense_layers.contains(&support_wipe::z_key(0.6)));
        assert_eq!(st.slot_materials.get(&0).map(String::as_str), Some("PLA"));
    }
}
