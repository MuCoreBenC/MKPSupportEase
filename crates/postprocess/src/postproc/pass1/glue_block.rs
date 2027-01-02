//! 涂胶块发射（对照 processor/glue_block.go + pass1_emit.go 的 Z 补偿与微抬）。

// 逐字对照 glue_block.go：嵌套 if 与 同形（涂胶块的分支链本身就近百行）。
#![allow(
    clippy::collapsible_if,
    clippy::needless_range_loop,
    clippy::too_many_lines,
    clippy::manual_clamp
)]

use std::collections::HashMap;

use super::ZKey;

use crate::diag::PostprocError;
use crate::gcode::{
    format_e, format_float, format_python_float, format_speed, format_z, get_e_value, has_e_param,
    replace_e_value,
};
use crate::ir::{Ir, num_strip};
use crate::postproc::marks;
use crate::postproc::path_role::{PathFact, PathOrigin};

use super::LineSink;
use super::arc_geom::{Pt, extract_e, parse_motion};
use super::contact_region::{
    ContactIndex, below_material_is_model, classify_glue_runs, curve_has_glue_conflict,
};
use super::edge_band::PathBlock;
use super::glue_group::{group_segments, group_segments_with_faces};
use super::glue_height::{
    GlueHeights, GlueTarget, HeightParams, MoveFacts, PenController, PenState, decide_target,
};
use super::glue_pacing::{group_feed_mm_min, group_wait_ms};
use super::glue_trace::{self, MoveRecordInput};
use super::model_iface::{IfaceBbox, total_path_length};
use super::path_source::PathSource;
use super::scan::{find_seg_start_cmd, parse_xy_from_g1, strip_z_and_e};
use super::stages::{MkpStage, stage_comment_line};
use super::support_face::FaceMap;

/// Z 补偿包围盒每侧外扩量（pass1_emit.go ZCompExpandMM，±2mm/侧）。
const Z_COMP_EXPAND_MM: f64 = 2.0;

/// `calcGlueZ`：按 4 角双线性插值计算 (x, y) 处的涂胶 Z 补偿量。
pub(crate) fn calc_glue_z(
    base_z: f64,
    x: f64,
    y: f64,
    ir_data: &Ir,
    patch_bbox: Option<IfaceBbox>,
) -> f64 {
    if !ir_data.glue.z_comp_enabled {
        return base_z;
    }
    let (corners, mut bbox) = if ir_data.glue.z_comp_mode == "patch" {
        match patch_bbox {
            Some(b) => (&ir_data.glue.z_comp_patch, b),
            None => (
                &ir_data.glue.z_comp_bed,
                IfaceBbox {
                    min_x: ir_data.machine.min_x,
                    max_x: ir_data.machine.max_x,
                    min_y: ir_data.machine.min_y,
                    max_y: ir_data.machine.max_y,
                },
            ),
        }
    } else {
        (
            &ir_data.glue.z_comp_bed,
            IfaceBbox {
                min_x: ir_data.machine.min_x,
                max_x: ir_data.machine.max_x,
                min_y: ir_data.machine.min_y,
                max_y: ir_data.machine.max_y,
            },
        )
    };
    // 全 0 快速返回（常见「未配置补偿」场景）
    if corners.front_left == 0.0
        && corners.front_right == 0.0
        && corners.back_left == 0.0
        && corners.back_right == 0.0
    {
        return base_z;
    }
    // 外扩 2mm（每侧 +2，总 +4）
    bbox.min_x -= Z_COMP_EXPAND_MM;
    bbox.max_x += Z_COMP_EXPAND_MM;
    bbox.min_y -= Z_COMP_EXPAND_MM;
    bbox.max_y += Z_COMP_EXPAND_MM;
    let dx = bbox.max_x - bbox.min_x;
    let dy = bbox.max_y - bbox.min_y;
    if dx == 0.0 || dy == 0.0 {
        return base_z;
    }
    let mut xn = (x - bbox.min_x) / dx;
    let mut yn = (y - bbox.min_y) / dy;
    if xn < 0.0 {
        xn = 0.0;
    } else if xn > 1.0 {
        xn = 1.0;
    }
    if yn < 0.0 {
        yn = 0.0;
    } else if yn > 1.0 {
        yn = 1.0;
    }
    // 双线性插值（yn=0 → Front，yn=1 → Back）
    let comp = corners.front_left * (1.0 - xn) * (1.0 - yn)
        + corners.front_right * xn * (1.0 - yn)
        + corners.back_left * (1.0 - xn) * yn
        + corners.back_right * xn * yn;
    base_z + comp
}

/// 笔的姿态。**所有** 涂胶高度都必须经过这里，避免同一公式散落成多份。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PenZ {
    /// 段间跳转：笔尖离层顶 `inter_model_lift_height`（测试/兼容用；生产走三档）
    #[allow(dead_code)]
    Hop,
    /// 平飞 / 收笔 / 装笔：笔尖离层顶 `z_lift_height`（首层分支用 `_first_layers`，判据是层顶高度）
    Travel,
    /// 落笔：笔尖到达层顶（不再叠加额外涂胶 Z 下压）
    Landed,
}

/// 笔尖相对给定层顶的目标高度。
///
/// `Z_t = Z_n - offset_z`，`Z_n = 层顶 + offset_z + 净空` ⇒ `Z_t = 层顶 + 净空`。
/// 净空与笔伸多长无关；界面上的「涂胶区域间 Z 轴抬升高度」就是这个净空。
fn glue_pen_z(ir_data: &Ir, layer_z: f64, kind: PenZ) -> f64 {
    let clearance = match kind {
        PenZ::Hop => ir_data.glue.inter_model_lift_height,
        PenZ::Travel => {
            if layer_z < 3.0 {
                ir_data.glue.z_lift_height_first_layers
            } else {
                ir_data.glue.z_lift_height
            }
        }
        PenZ::Landed => 0.0,
    };
    layer_z + clearance
}

/// 喷嘴（G-code 里的 Z）目标高度 = 笔尖高度 + 笔的机械偏移。
fn glue_nozzle_z(ir_data: &Ir, layer_z: f64, kind: PenZ) -> f64 {
    glue_pen_z(ir_data, layer_z, kind) + ir_data.toolhead.z_offset
}

/// 一段跳转：抬一次 → 走完整段空走 → 只在涂胶行之前落一次（`pass1_emit.go:88`）。
///
/// 切片器在长跳转上会把移动拆成**多条首尾相接的空走**（实测最多两条，都带 Z）。
/// 旧实现只把标记后**紧邻的一条**交出去，后面的空走要么被 `delete_wipe` 丢弃、
/// 要么按涂胶线原样发出 —— 两者都会让笔在落笔高度飞过一段距离。
/// 这里按「连续空走」整段抬着走完，返回第一条未消费的下标。
/// 一段连续空走的发射（跳转 / 段间平飞 / 段内空走共用）。
///
/// 新口径（2026-12-19）：这里**只负责把笔抬到空驶状态并把空走发完**，不再决定
/// 落笔高度；空驶结束后的第一条涂胶路径由 `write_glue_lines` 用 `PenController::reach`
/// 无条件落到决策层给出的目标档（即使 Hop 与 ModelLift 数值相同，也按状态切换）。
/// 返回 `(下一条未消费行, 最后 X, 最后 Y)`；没移动过时 X/Y 为 `None`。
#[allow(clippy::too_many_arguments)]
fn emit_travel_run(
    sink: &mut LineSink,
    lines: &[String],
    from: usize,
    ir_data: &Ir,
    pen: &mut PenController,
) -> Result<(usize, Option<f64>, Option<f64>), PostprocError> {
    let lift_height = ir_data.glue.inter_model_lift_height;
    if let Some(z) = pen.lift_for_travel() {
        emit_lift_z(sink, ir_data, z);
    }
    sink.push_str(&format!(
        "G1 F{}",
        format_speed(travel_feed_mm_min(ir_data))
    ));

    let mut i = from;
    let mut moved = 0usize;
    let mut last = (f64::NAN, f64::NAN);
    while i < lines.len() {
        let tl = lines[i].trim();
        if !is_travel_line(tl) {
            break;
        }
        let jump_cmd = strip_z_and_e(tl);
        // 与上一句同点 ⇒ 0mm 移动，发出去只会多一根竖线，跳过
        let (px, py, pok) = parse_xy_from_g1(&jump_cmd);
        if pok && moved > 0 && (px - last.0).abs() < 1e-9 && (py - last.1).abs() < 1e-9 {
            i += 1;
            continue;
        }
        let processed = crate::postproc::offset::process_gcode_offset(
            &jump_cmd,
            PathFact::glue_travel(PathOrigin::Pass1Glue),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset + lift_height,
            crate::gcode::OffsetMode::Normal,
            ir_data,
        )?;
        sink.push_str(&processed);
        let (lx, ly, ok) = parse_xy_from_g1(&jump_cmd);
        if ok {
            if jump_cmd.contains('X') {
                last.0 = lx;
            }
            if jump_cmd.contains('Y') {
                last.1 = ly;
            }
        }
        moved += 1;
        i += 1;
    }
    if moved == 0 {
        // 标记后面不是空走（少见）：退回「一条」的旧行为，别把涂胶行吞掉
        let jump_cmd = strip_z_and_e(lines[from].trim());
        let processed = crate::postproc::offset::process_gcode_offset(
            &jump_cmd,
            PathFact::glue_travel(PathOrigin::Pass1Glue),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset + lift_height,
            crate::gcode::OffsetMode::Normal,
            ir_data,
        )?;
        sink.push_str(&processed);
        i = from + 1;
    }
    let (lx, ly) = if moved > 0 && last.0.is_finite() && last.1.is_finite() {
        (Some(last.0), Some(last.1))
    } else {
        (None, None)
    };
    Ok((i, lx, ly))
}

/// 这一段连续空走是否真的把笔挪了位置（零长度重复句不算）。
///
/// **看每一个点，不只看终点**：`A → B → A` 这种来回，终点等于起点，但中间
/// 确实飞出去过一段——只看终点会把它当成「没动」，于是这段就落在落笔高度上。
fn travel_run_moves(lines: &[String], from: usize, cur_x: f64, cur_y: f64) -> bool {
    let (mut x, mut y) = (cur_x, cur_y);
    let mut i = from;
    while i < lines.len() {
        let tl = lines[i].trim();
        if !is_travel_line(tl) {
            break;
        }
        let (nx, ny, _) = parse_xy_from_g1(&strip_z_and_e(tl));
        if tl.contains('X') {
            x = nx;
        }
        if tl.contains('Y') {
            y = ny;
        }
        if (x - cur_x).abs() > 1e-6 || (y - cur_y).abs() > 1e-6 {
            return true;
        }
        i += 1;
    }
    false
}

/// 只移动不挤出的一行（空走）。判据是语法：`G1` + 有 X/Y + 没有 `E`。
fn is_travel_line(line: &str) -> bool {
    let code = line.split(';').next().unwrap_or("").trim();
    code.starts_with("G1 ") && (code.contains('X') || code.contains('Y')) && !code.contains(" E")
}

/// 段首的**前导空走**：连续若干条不带 `E` 的移动。返回 (最后一条命令, 跳过几条)。
///
/// 这些点是切片器从**上一个特征**出发时的路径（它会先飞到特征前的位置、再飞到涂胶
/// 起点）。我们的笔是从换笔位飞过来的，逐点复刻只会多绕一段 —— 作者 2026-11-04 指出的
/// 「为什么先去 X137.456 而不直接到 X155.812」就是这一段。回位直接取这段的终点。
fn leading_travel_run(seg: &[String]) -> Option<(String, usize)> {
    let is_marker = |t: &str| {
        t.contains(crate::gcode::MARKER_ZJUMP_START)
            || t.contains(crate::gcode::MARKER_ZJUMP_INTERNAL)
            || t.contains(crate::gcode::MARKER_MICRO_LIFT)
    };
    let mut i = 0;
    while i < seg.len() {
        let t = seg[i].trim();
        if t.is_empty() || t.starts_with(';') {
            i += 1;
            continue;
        }
        break;
    }
    if i >= seg.len() {
        return None;
    }
    // 第一条必须是空走；第一条就是涂胶行 ⇒ 没有前导段
    let first = &seg[i];
    if !(first.contains("G1 X") || first.contains("G1 Y")) || first.contains(" E") {
        return None;
    }
    let mut end = i;
    let mut j = i;
    while j < seg.len() {
        let t = seg[j].trim();
        if t.is_empty() || is_marker(t) || t.starts_with("; FEATURE") || t.starts_with(";FEATURE") {
            j += 1;
            continue;
        }
        if (t.contains("G1 X") || t.contains("G1 Y")) && !t.contains(" E") {
            end = j;
            j += 1;
            continue;
        }
        break;
    }
    Some((seg[end].trim().to_string(), end + 1))
}

/// 段内每一条移动的模型事实：
/// - `glue_over_model`：收紧口径（胶线中心线与模型实际重叠），只用于涂胶目标；
/// - `travel_over_model`：宽口径（含支撑半宽膨胀，同层/下层/旁边模型都算），用于跨越判断。
///
/// 圆弧按真实曲线采样（`Curve::sample_points`）。
fn segment_model_flags(
    seg: &[String],
    index: Option<&ContactIndex>,
    support_z: f64,
    support_half: f64,
    start_xy: Option<Pt>,
) -> (Vec<bool>, Vec<bool>) {
    let mut glue_flags = vec![false; seg.len()];
    let mut travel_flags = vec![false; seg.len()];
    let Some(index) = index else {
        return (glue_flags, travel_flags);
    };
    /* 上一段终点作为本段前导空走的起点：否则第一段移动会被当成零长度、漏判整条 travel */
    let mut last = start_xy;
    for (line_idx, line) in seg.iter().enumerate() {
        let t = line.trim();
        let Some(pm) = parse_motion(last, t) else {
            continue;
        };
        last = Some(pm.to);
        if pm.arc_parse_failed {
            /* 解析失败 = 材料关系未知：保守按压模型处理 */
            if line_is_glue(t) {
                glue_flags[line_idx] = true;
            }
            continue;
        }
        if line_is_glue(t) {
            if curve_has_glue_conflict(&pm.curve, index, support_z, support_half) {
                glue_flags[line_idx] = true;
            }
        }
        for p in pm.curve.sample_points(0.5, 4096) {
            if !travel_flags[line_idx] && below_material_is_model(p, index, support_z, support_half)
            {
                travel_flags[line_idx] = true;
                break;
            }
        }
    }
    (glue_flags, travel_flags)
}

/// 这一行是不是带非负 E 的涂胶移动（G1/G2/G3；Support ironing 的 E0 也算）。
fn line_is_glue(t: &str) -> bool {
    let is_move = t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ");
    is_move && !t.starts_with("G1 F") && extract_e(t).is_some_and(|v| v >= 0.0)
}

/// **按局部材料关系拆分涂胶移动（2026-12-20）**。
///
/// 同一条直线 / 圆弧沿曲线 0.1mm 采样，冲突段与非冲突段在这里就分开成子移动，
/// 各自携带原来的 `EdgeFact` / `PathSource`；后续 `decide_target` 逐行决策即可。
/// - 整条同目标、或来源是 `SupportIroning`（豁免压模型）⇒ 原行原样保留（逐字节不变）；
/// - 直线重算端点、圆弧重算相对新起点的 I/J、E 按弧长/参数比例分摊（复用 `arc_geom`）。
fn split_segments_for_local_heights(
    blocks: Vec<PathBlock>,
    index: Option<&ContactIndex>,
    support_z: f64,
    support_half: f64,
) -> Vec<PathBlock> {
    let Some(index) = index else {
        return blocks;
    };
    blocks
        .into_iter()
        .map(|block| {
            let mut out = PathBlock::default();
            let mut pen: Option<Pt> = None;
            for (i, line) in block.lines.iter().enumerate() {
                let t = line.trim();
                let edge = block.edge.get(i).copied().unwrap_or_default();
                let source = block.source.get(i).copied().unwrap_or(PathSource::Other);
                let Some(pm) = parse_motion(pen, t) else {
                    out.push_line(line.clone(), edge, source);
                    continue;
                };
                pen = Some(pm.to);
                if pm.arc_parse_failed || !line_is_glue(t) || source.exempt_from_model_lift() {
                    out.push_line(line.clone(), edge, source);
                    continue;
                }
                let runs = classify_glue_runs(&pm.curve, index, support_z, support_half);
                let has_conflict = runs.iter().any(|r| r.conflict);
                let has_clean = runs.iter().any(|r| !r.conflict);
                if runs.len() <= 1 || !(has_conflict && has_clean) {
                    out.push_line(line.clone(), edge, source);
                    continue;
                }
                let e = pm.e.unwrap_or(0.0);
                for r in &runs {
                    let e_part = e * (r.t1 - r.t0);
                    glue_trace::mark_split_curve(pm.curve.sub_curve(r.t0, r.t1));
                    let sub = pm.curve.sub_move_line(r.t0, r.t1, e_part);
                    out.push_line(sub, edge, source);
                }
            }
            out
        })
        .collect()
}

/// 段内最后一条平面移动（G1/G2/G3）的终点；圆弧按真实端点推进。
fn last_xy_of_segment(seg: &[String]) -> Option<Pt> {
    let mut last: Option<Pt> = None;
    for line in seg {
        if let Some(pm) = parse_motion(last, line.trim()) {
            last = Some(pm.to);
        }
    }
    last
}

/// 把边缘带的 `EdgeFact` 与两类模型事实合并成逐行 `MoveFacts`（与 `lines` 等长）。
fn build_move_facts(
    block: &PathBlock,
    glue_over_model: &[bool],
    travel_over_model: &[bool],
) -> Vec<MoveFacts> {
    block
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let t = line.trim();
            let is_move = t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ");
            let is_glue = is_move
                && !t.starts_with("G1 F")
                && super::arc_geom::extract_e(t).is_some_and(|v| v >= 0.0);
            let ef = block.edge.get(i).copied().unwrap_or_default();
            MoveFacts {
                is_glue,
                on_edge: ef.on_edge,
                under_support_ok: ef.under_support_ok,
                glue_over_model: glue_over_model.get(i).copied().unwrap_or(false),
                travel_over_model: travel_over_model.get(i).copied().unwrap_or(false),
                source: block.source.get(i).copied().unwrap_or(PathSource::Other),
            }
        })
        .collect()
}

/// 段内第一条涂胶移动的决策目标（用于段首落笔，不依赖任何标记）。
fn first_glue_target(facts: &[MoveFacts], params: &HeightParams) -> GlueTarget {
    facts
        .iter()
        .find(|f| f.is_glue)
        .map(|f| decide_target(f, params))
        .unwrap_or(GlueTarget::Land)
}

/// 段内落在正常（落笔档）的涂胶路径长度（mm）：按曲线弧长累计，供小面积停留判据。
fn low_glue_length(seg: &[String], facts: &[MoveFacts], params: &HeightParams) -> f64 {
    let mut pen: Option<Pt> = None;
    let mut total = 0.0;
    for (i, line) in seg.iter().enumerate() {
        let t = line.trim();
        if t.contains(crate::gcode::MARKER_ZJUMP_START)
            || t.contains(crate::gcode::MARKER_ZJUMP_INTERNAL)
        {
            pen = None;
            continue;
        }
        let Some(pm) = parse_motion(pen, t) else {
            continue;
        };
        pen = Some(pm.to);
        if pm.arc_parse_failed {
            continue;
        }
        let is_glue = facts.get(i).is_some_and(|f| f.is_glue);
        if is_glue && decide_target(&facts[i], params) == GlueTarget::Land {
            total += pm.curve.length();
        }
    }
    total
}

/// 需要离开低位时把「小面积低位停留」的 `G4 P` 发出去（只在笔真的停在低位时）。
fn flush_low_dwell(
    sink: &mut LineSink,
    dwell_ms: Option<i64>,
    armed: &mut bool,
    done: &mut bool,
    pen_at_low: bool,
) {
    if !pen_at_low || !*armed || *done {
        return;
    }
    if let Some(ms) = dwell_ms {
        sink.push_str(&format!(
            "G4 P{} ; 小面积低位停留 {:.2}s",
            ms,
            ms as f64 / 1000.0
        ));
        *done = true;
        *armed = false;
    }
}

/// 涂胶速度（mm/min）：涂胶 XY 用这个 F。
fn glue_feed_mm_min(ir_data: &Ir) -> f64 {
    ir_data.toolhead.max_speed * ir_data.wiping.small_feature_factor
}

/// 空驶 XY 速度（mm/min）。
fn travel_feed_mm_min(ir_data: &Ir) -> f64 {
    ir_data.machine.travel_speed * super::MM_PER_MINUTE
}

/// 下降到支撑面的 Z 速度（mm/min）：独立参数 `Glue.ZDescendSpeed`（mm/s），0 跟随涂胶速度。
fn descend_feed_mm_min(ir_data: &Ir) -> f64 {
    let speed = ir_data.glue.z_descend_speed;
    if speed > 0.0 {
        speed * super::MM_PER_MINUTE
    } else {
        glue_feed_mm_min(ir_data)
    }
}

/// 离开支撑面向上的抬起 Z 速度（mm/min）：独立参数 `Glue.ZLiftSpeed`，0 回落空驶速度。
fn lift_feed_mm_min(ir_data: &Ir) -> f64 {
    let speed = ir_data.glue.z_lift_speed;
    if speed > 0.0 {
        speed * super::MM_PER_MINUTE
    } else {
        travel_feed_mm_min(ir_data)
    }
}

/// 发一次向上抬升：先切抬起速度 F，再 `G1 Z`。
fn emit_lift_z(sink: &mut LineSink, ir_data: &Ir, z: f64) {
    sink.push_str(&format!("G1 F{}", format_speed(lift_feed_mm_min(ir_data))));
    sink.push_str(&format!("G1 Z{}", format_z(z)));
}

fn emit_travel_f(sink: &mut LineSink, ir_data: &Ir) {
    sink.push_str(&format!(
        "G1 F{}",
        format_speed(travel_feed_mm_min(ir_data))
    ));
}

fn emit_glue_f(sink: &mut LineSink, ir_data: &Ir) {
    sink.push_str(&format!("G1 F{}", format_speed(glue_feed_mm_min(ir_data))));
}

/// 段间/空驶前：先按抬起速度抬到 Middle（Hop），再切回空驶速度准备横移。
fn hop_for_travel(sink: &mut LineSink, pen: &mut PenController, ir_data: &Ir) {
    if let Some(z) = pen.go_hop() {
        emit_lift_z(sink, ir_data, z);
    }
    emit_travel_f(sink, ir_data);
}

/// 发一次 Z 移动：向下用下降速度、向上用抬起速度；若随后要在目标高度涂胶，
/// 与涂胶速度不同则切回涂胶速度。
fn emit_z_with_speed(sink: &mut LineSink, ir_data: &Ir, from_z: f64, to_z: f64) {
    let z_feed = if to_z < from_z - 1e-9 {
        descend_feed_mm_min(ir_data)
    } else {
        lift_feed_mm_min(ir_data)
    };
    sink.push_str(&format!("G1 F{}", format_speed(z_feed)));
    sink.push_str(&format!("G1 Z{}", format_z(to_z)));
    let glue = glue_feed_mm_min(ir_data);
    if (z_feed - glue).abs() > 1e-6 {
        emit_glue_f(sink, ir_data);
    }
}

/// 进入涂胶目标档：按方向切对应的 Z 速度（下降用下降速度、向上用抬起速度），
/// 移动完成后恢复涂胶速度给 XY 涂胶用（与 Z 速度相同则不重复发 F）。
fn reach_for_glue(sink: &mut LineSink, pen: &mut PenController, target: GlueTarget, ir_data: &Ir) {
    let before = pen.current_z();
    let reach = pen.reach(target);
    if let Some(z) = reach.z {
        emit_z_with_speed(sink, ir_data, before, z);
    } else if reach.entered_from_travel {
        emit_glue_f(sink, ir_data);
    }
}

/// 找到 `from` 起下一条涂胶移动的目标档；没有则按 `Land` 处理。
fn next_glue_target(facts: &[MoveFacts], from: usize, params: &HeightParams) -> GlueTarget {
    facts
        .iter()
        .skip(from)
        .find(|f| f.is_glue)
        .map(|f| decide_target(f, params))
        .unwrap_or(GlueTarget::Land)
}

/// 发射一个段的涂胶移动（2026-12-19 状态机版）。
///
/// - 目标档由 `decide_target` 逐行纯函数决定（边缘带 + 压模型事实），不再读文本标记；
/// - `PenController` 只负责切档：进入涂胶必 `reach(target)`，空驶只进入 `Hop`；
/// - 原先 `pen_is_up` / `pending_raise` / `cur_raised` 的数值推断全部移除。
#[allow(clippy::too_many_arguments)]
fn write_glue_lines(
    sink: &mut LineSink,
    lines: &mut [String],
    facts: &mut [MoveFacts],
    ir_data: &Ir,
    skip_leading: usize,
    params: &HeightParams,
    pen: &mut PenController,
    dwell_ms: Option<i64>,
    contact_index: Option<&ContactIndex>,
    support_z: f64,
    support_half: f64,
) -> Result<(), PostprocError> {
    use crate::gcode::MARKER_MICRO_LIFT;
    use crate::gcode::{MARKER_ZJUMP_INTERNAL, MARKER_ZJUMP_START};

    // Patch 模式 Z 补偿 bbox 预计算（每层一个总 bbox 的降级策略）
    let mut layer_bbox: Option<IfaceBbox> = None;
    if ir_data.glue.z_comp_enabled && ir_data.glue.z_comp_mode == "patch" {
        let mut bx = IfaceBbox {
            min_x: f64::MAX,
            max_x: f64::MIN,
            min_y: f64::MAX,
            max_y: f64::MIN,
        };
        for l in lines.iter() {
            let tl = l.trim();
            if !tl.starts_with("G1 ") {
                continue;
            }
            let (x, y, ok) = parse_xy_from_g1(tl);
            if !ok {
                continue;
            }
            if tl.contains('X') {
                bx.min_x = bx.min_x.min(x);
                bx.max_x = bx.max_x.max(x);
            }
            if tl.contains('Y') {
                bx.min_y = bx.min_y.min(y);
                bx.max_y = bx.max_y.max(y);
            }
        }
        if bx.max_x > bx.min_x && bx.max_y > bx.min_y {
            layer_bbox = Some(bx);
        }
    }

    let mut prev_x = 0.0;
    let mut prev_y = 0.0;
    if skip_leading > 0 {
        if let Some(l) = lines.get(skip_leading - 1) {
            let (x, y, ok) = parse_xy_from_g1(l.trim());
            if ok {
                prev_x = x;
                prev_y = y;
            }
        }
    }
    for l in lines.iter().skip(skip_leading) {
        let t = l.trim();
        if is_travel_line(t) || (t.starts_with("G1 ") && t.contains(" E")) {
            let (x, y, ok) = parse_xy_from_g1(t);
            if ok {
                prev_x = x;
                prev_y = y;
            }
            break;
        }
    }

    let dwell_ms = dwell_ms.filter(|ms| *ms > 0);
    let mut dwell_armed = false;
    let mut dwell_done = false;
    /* 诊断用笔位：跟踪本段实际发出的移动（含空走），给局部材料判定还原曲线起点。 */
    let mut diag_pen: Option<Pt> = if skip_leading > 0 {
        lines.get(skip_leading - 1).and_then(|l| {
            let (x, y, ok) = parse_xy_from_g1(l.trim());
            ok.then_some((x, y))
        })
    } else {
        None
    };

    /*
     * 段尾的多余空走：最后一条涂胶行之后的空走没有任何用处（收笔由 `;Glueing Finished`
     * 前的那次抬升负责），发出去只会多一段空驶 —— 作者 2026-11-04 截图里的 310078。
     */
    let last_glue = lines.iter().rposition(|l| {
        let t = l.trim();
        (t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ")) && t.contains(" E")
    });
    let mut emitted_move = skip_leading > 0;
    let mut idx = skip_leading;
    while idx < lines.len() {
        let il = lines[idx].trim().to_string();
        if last_glue.is_some_and(|i| idx > i) && is_travel_line(&il) {
            idx += 1;
            continue;
        }
        if il.contains(MARKER_ZJUMP_START)
            || il.contains(MARKER_ZJUMP_INTERNAL)
            || il.contains(MARKER_MICRO_LIFT)
        {
            if il.contains(MARKER_ZJUMP_INTERNAL) {
                let feature_idx = il.find("; FEATURE:").or_else(|| il.find(";FEATURE:"));
                if let Some(fi) = feature_idx {
                    sink.push_str(&format!(";Feature transition: {}", &il[fi..]));
                }
            }
            let mut next_start_idx: isize = -1;
            for ni in idx + 1..lines.len() {
                if lines[ni].contains("G1 X") || lines[ni].contains("G1 Y") {
                    next_start_idx = ni as isize;
                    break;
                }
            }
            if next_start_idx < 0 {
                idx += 1;
                continue;
            }
            if !travel_run_moves(lines, next_start_idx as usize, prev_x, prev_y) {
                idx = next_start_idx as usize;
                continue;
            }
            flush_low_dwell(
                sink,
                dwell_ms,
                &mut dwell_armed,
                &mut dwell_done,
                pen.state() == PenState::Landed(GlueTarget::Land),
            );
            let (next, lx, ly) =
                emit_travel_run(sink, lines, next_start_idx as usize, ir_data, pen)?;
            if let (Some(x), Some(y)) = (lx, ly) {
                prev_x = x;
                prev_y = y;
                diag_pen = Some((x, y));
            }
            let target = next_glue_target(facts, next, params);
            reach_for_glue(sink, pen, target, ir_data);
            idx = next;
            continue;
        }
        // 段首那句与回位同点的定位行：只在「本段还没发出任何移动」时丢
        if !emitted_move && is_travel_line(&il) {
            let (tx, ty, ok) = parse_xy_from_g1(&il);
            if ok && (tx - prev_x).abs() < 1e-9 && (ty - prev_y).abs() < 1e-9 {
                idx += 1;
                continue;
            }
        }
        if is_travel_line(&il) && travel_run_moves(lines, idx, prev_x, prev_y) {
            flush_low_dwell(
                sink,
                dwell_ms,
                &mut dwell_armed,
                &mut dwell_done,
                pen.state() == PenState::Landed(GlueTarget::Land),
            );
            let (next, lx, ly) = emit_travel_run(sink, lines, idx, ir_data, pen)?;
            if let (Some(x), Some(y)) = (lx, ly) {
                prev_x = x;
                prev_y = y;
                diag_pen = Some((x, y));
            }
            let target = next_glue_target(facts, next, params);
            reach_for_glue(sink, pen, target, ir_data);
            idx = next;
            continue;
        }
        // `G2/G3` 是圆弧挤出移动，必须和 `G1` 一样发出去（I/J 是相对量，偏移不影响）。
        let is_move_cmd = il.starts_with("G1 ") || il.starts_with("G2 ") || il.starts_with("G3 ");
        if is_move_cmd && !il.contains("G1 F") {
            emitted_move = true;
            let fact = facts.get(idx).copied().unwrap_or_default();
            let mut diag_comment: Option<String> = None;
            if fact.is_glue {
                let target = decide_target(&fact, params);
                if glue_trace::is_active() {
                    let pm = parse_motion(diag_pen, &il);
                    if let Some(pm) = pm {
                        diag_pen = Some(pm.to);
                        let runs = if let (Some(idx), false) = (contact_index, pm.arc_parse_failed)
                        {
                            classify_glue_runs(&pm.curve, idx, support_z, support_half)
                        } else {
                            Vec::new()
                        };
                        let reason = if let Some(r) = runs.iter().find(|r| r.conflict) {
                            if fact.source.exempt_from_model_lift() {
                                "support_ironing_exempt"
                            } else {
                                r.reason
                            }
                        } else if target == GlueTarget::Edge {
                            "edge_band"
                        } else if target == GlueTarget::Middle {
                            if fact.glue_over_model {
                                "model_unknown_conservative"
                            } else {
                                "height_lift"
                            }
                        } else if runs.is_empty() {
                            if contact_index.is_none() {
                                "contact_region_off"
                            } else {
                                "model_or_parse_unknown"
                            }
                        } else {
                            runs[0].reason
                        };
                        let move_id = glue_trace::record_move(MoveRecordInput {
                            source: fact.source.label(),
                            curve: pm.curve,
                            target: target.label(),
                            reason,
                            runs: &runs,
                        });
                        if !move_id.is_empty() && glue_trace::embed_enabled() {
                            diag_comment = Some(format!(
                                ";SupportEase move={move_id} target={} reason={reason}",
                                target.label()
                            ));
                        }
                    }
                }
                if target != GlueTarget::Land && pen.state() == PenState::Landed(GlueTarget::Land) {
                    flush_low_dwell(sink, dwell_ms, &mut dwell_armed, &mut dwell_done, true);
                }
                reach_for_glue(sink, pen, target, ir_data);
                if target == GlueTarget::Land {
                    dwell_armed = true;
                }
            } else if glue_trace::is_active() {
                if let Some(pm) = parse_motion(diag_pen, &il) {
                    diag_pen = Some(pm.to);
                }
            }
            let mut glue_line = il.clone();
            if glue_line.contains(" E") {
                let e_idx = glue_line.find(" E").unwrap();
                let after_e = &glue_line[e_idx + 2..];
                let mut end_of_e = 0;
                for (ci, ch) in after_e.bytes().enumerate() {
                    if ch == b' ' || ch == b';' {
                        end_of_e = ci;
                        break;
                    }
                }
                if end_of_e > 0 {
                    glue_line = format!("{}{}", &glue_line[..e_idx], &after_e[end_of_e..]);
                } else {
                    glue_line = glue_line[..e_idx].to_string();
                }
            }
            if glue_line.contains('X') || glue_line.contains('Y') {
                let (x, y, ok) = parse_xy_from_g1(&glue_line);
                if ok {
                    if glue_line.contains('X') {
                        prev_x = x;
                    }
                    if glue_line.contains('Y') {
                        prev_y = y;
                    }
                }
                let comp_z = calc_glue_z(0.0, prev_x, prev_y, ir_data, layer_bbox);
                let processed = crate::postproc::offset::process_gcode_offset(
                    &glue_line,
                    PathFact::glue_stroke(PathOrigin::Pass1Glue),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset,
                    ir_data.toolhead.z_offset + comp_z,
                    crate::gcode::OffsetMode::Normal,
                    ir_data,
                )?;
                if let Some(comment) = diag_comment.as_deref() {
                    sink.push_str(comment);
                }
                sink.push_str(&processed);
            }
        } else if il.contains("M204") {
            sink.push_str(&il);
        }
        idx += 1;
    }
    /* 段尾仍在低位：在最后一条低位涂胶之后、调用方抬笔之前停一次 */
    flush_low_dwell(
        sink,
        dwell_ms,
        &mut dwell_armed,
        &mut dwell_done,
        pen.state() == PenState::Landed(GlueTarget::Land),
    );
    Ok(())
}

/// `customMountGcodeHasRetract`（glue_block.go:471）：custom_mount_gcode 含负 E 指令。
pub(crate) fn custom_mount_gcode_has_retract(ir_data: &Ir) -> bool {
    ir_data
        .toolhead
        .custom_mount_gcode
        .iter()
        .any(|line| get_e_value(line).is_some_and(|v| v < 0.0))
}

/// `customUnmountGcodeHasExtrude`（glue_block.go:483；pass2 的 prepare-next-tower 消费）。
pub(crate) fn custom_unmount_gcode_has_extrude(ir_data: &Ir) -> bool {
    ir_data
        .toolhead
        .custom_unmount_gcode
        .iter()
        .any(|line| get_e_value(line).is_some_and(|v| v > 0.0))
}

/// 换笔相关长距离横移的目标 Z（笔伸出态）。
///
/// 笔尖 = 喷嘴 − `toolhead.z_offset`，所以"笔尖离层顶的净空"恒等于 `lift_height`，
/// 与笔伸多长无关；与 RiseNozzle / GlueEnd 同公式、同分支，避免出现两套基准。
/// `< 3.0` 的判据是**层顶高度**，不是层序号。
fn extended_travel_z(ir_data: &Ir, layer_z: f64) -> f64 {
    glue_nozzle_z(ir_data, layer_z, PenZ::Travel)
}

/// 一次换笔的回抽：抽多少（`amount`，负数）与抽多快（`speed_mm_per_s`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SwapRetract {
    pub amount: f64,
    pub speed_mm_per_s: f64,
}

impl SwapRetract {
    /// 独立一行 `G1 E{量} F{速度}`（面板是 mm/s，G-code 要 mm/min）。
    pub(crate) fn line(&self) -> String {
        format!(
            "G1 E{} F{}",
            format_e(self.amount),
            format_speed(self.speed_mm_per_s * super::MM_PER_MINUTE)
        )
    }
}

/// 回抽插在换笔的哪一刻。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RetractAt {
    /// 脱层小螺旋之前（模型处，起飞前）
    Model,
    /// 挂载块里第一条带 X 的移动之后（到达等待位、推入之前）
    Wait,
    /// 挂载块末尾（换笔动作之后）
    AfterDock,
}

/// 面板那一格 `MKP_retract_at` → 枚举。认不出的值由 `build` 在更早一步报错，
/// 直接吃 IR JSON 的那条路按 `model` 处理并留一条 warn（不静默换成别的档）。
pub(crate) fn retract_at(ir_data: &Ir) -> RetractAt {
    match ir_data.gcode.mkp_retract_at.as_str() {
        "wait" => RetractAt::Wait,
        "after_dock" => RetractAt::AfterDock,
        "model" | "" => RetractAt::Model,
        other => {
            tracing::warn!(value = other, "MKP_retract_at 认不出，按 model 处理");
            RetractAt::Model
        }
    }
}

/// 一次换笔该发多少回抽：`Some(..)` = 内核发这一笔，`None` = 不发（模板自带，或量填 0）。
///
/// **整段 swap 只有一笔回抽。** 两个发起 swap 的地方各发一次：涂胶块与润笔，
/// 插在哪由 [`retract_at`] 决定。`mount_toolhead` 只在 `wait` / `after_dock` 两档动手 ——
/// 谁在里面无条件补一笔，就等于每次换笔抽两遍（0.0.11 就是这么把 E 抽成了两笔）。
pub(crate) fn swap_retract(ir_data: &Ir) -> Option<SwapRetract> {
    if custom_mount_gcode_has_retract(ir_data) || ir_data.gcode.mkp_retract == 0.0 {
        return None;
    }
    Some(SwapRetract {
        amount: ir_data.gcode.mkp_retract,
        speed_mm_per_s: ir_data.gcode.mkp_retract_speed,
    })
}

/// 这一行是不是「带 X 的 G1 移动」（判断是否已经到等待位）。
fn is_x_move(line: &str) -> bool {
    let code = line.split(';').next().unwrap_or("").trim();
    code.starts_with("G1") && code.contains('X')
}

/// `mountToolhead`（glue_block.go:376）：custom_mount_gcode 切换下笔。
#[allow(clippy::too_many_arguments)]
pub(crate) fn mount_toolhead(
    sink: &mut LineSink,
    ir_data: &Ir,
    current_layer_height: f64,
    skip_final_z: bool,
    retract: Option<SwapRetract>,
    at: RetractAt,
) {
    sink.push_str(";Mounting Toolhead");
    sink.push_str(&stage_comment_line(MkpStage::MountToolhead, ""));

    /* `model` 那一档由调用方在起飞前发过，这里只管另外两档：
     * `wait` 插在「到达等待位」那一行之后（推入之前），`after_dock` 落在块尾。 */
    let mut pending = if at == RetractAt::Model {
        None
    } else {
        retract
    };
    let mut injected = false;

    for mount_line in &ir_data.toolhead.custom_mount_gcode {
        let ml = mount_line.trim();
        if ml.is_empty() {
            continue;
        }
        if ml.contains("L801") {
            // 与平飞/飞回同一个高度：装笔是机构动作，垂直位置不影响能否装上，
            // 让它跟着 `glue_z_lift_height` 走，整段只有一个可调参数。
            let l801_z = extended_travel_z(ir_data, current_layer_height);
            sink.push_str(&format!("G1 Z{};L801", format_z(l801_z)));
        } else if !ir_data.gcode.custom_gcode_e_ownership && has_e_param(ml) {
            sink.push_str(&replace_e_value(ml, ir_data.gcode.mkp_retract));
        } else {
            sink.push_str(ml);
        }
        /* 「到达等待位」= 挂载块里第一条带 X 移动的 G1。模板里已经没有 E，
         * 也不许再塞占位符，所以只能按这个形状认。 */
        if at == RetractAt::Wait && !injected && is_x_move(ml) {
            if let Some(r) = pending.take() {
                sink.push_str(&r.line());
            }
            injected = true;
        }
    }
    if let Some(r) = pending.take() {
        if at == RetractAt::Wait {
            tracing::warn!(
                "挂载模板里找不到带 X 的移动，回抽落到换笔之后（本该插在到达等待位那一刻）"
            );
        }
        sink.push_str(&r.line());
    }
    sink.push_str(";Toolhead Mounted");
    if !skip_final_z {
        // 装好笔后的飞回段用 `current`（原来误用 `last`，凭空少 0.2），
        // 并且抬到与收笔同口径的净空，笔尖余量 2.8 → lift_height。
        sink.push_str(&format!(
            "G1 Z{}",
            format_z(extended_travel_z(ir_data, current_layer_height))
        ));
    }
}

/// `unmountToolhead`（glue_block.go:413）：;Wipe/;Brush 跳过 + [AUTO] 风扇替换。
pub(crate) fn unmount_toolhead(sink: &mut LineSink, ir_data: &Ir) {
    sink.push_str(";Unmounting Toolhead");
    for unmount_line in &ir_data.toolhead.custom_unmount_gcode {
        let ul = unmount_line.trim();
        if ul.is_empty() {
            continue;
        }
        if ul.contains(";Wipe") {
            // 跳过
        } else if ul.contains(";Brush") {
            // 跳过
        } else if ul.contains("M106 S[AUTO]") {
            sink.push_str(&format!(
                "M106 S{}",
                format_python_float(ir_data.wiping.fan_speed)
            ));
        } else if ul.contains("M106 P1 S[AUTO]") {
            sink.push_str(&format!(
                "M106 P1 S{}",
                format_python_float(ir_data.wiping.fan_speed)
            ));
        } else if !ir_data.gcode.custom_gcode_e_ownership && has_e_param(ul) {
            sink.push_str(&replace_e_value(ul, ir_data.gcode.mkp_extrude));
        } else {
            sink.push_str(ul);
        }
    }
    sink.push_str(";Toolhead Unmounted");
}

/// `restoreFanState`（glue_block.go:455）：恢复 MKP 插入前的原始风扇状态。
pub(crate) fn restore_fan_state(sink: &mut LineSink, ir_data: &Ir, machine_type: &str) {
    if !ir_data.state.current_fan_speed_set {
        return;
    }
    sink.push_str(";Restore fan state");
    let fan_speed = format_python_float(ir_data.state.current_fan_speed);
    if crate::postproc::machine_dims::get_machine_dimensions(machine_type)
        .flags
        .has_second_fan
    {
        sink.push_str(&format!("M106 P1 S{fan_speed}"));
    } else {
        sink.push_str(&format!("M106 S{fan_speed}"));
    }
}

/// `emitGlueBlock`（glue_block.go:27）：生成完整涂胶块（换笔→涂胶→擦料→准备下一塔）。
///
/// 副作用：修改 ir_data.state.this_layer_revitalization 与 stats 计数字段。
#[allow(clippy::too_many_arguments)]
/// 按 `;ZJUMP_START` 切段，同时保持 `lines` 与 `edge` 一一对应（与 `split_iface_by_model`
/// 同语义，空输入返回一个空段）。
fn split_block_by_zjump(block: &PathBlock) -> Vec<PathBlock> {
    let mut segments: Vec<PathBlock> = Vec::new();
    let mut current = PathBlock::default();
    let source_at = |i: usize| block.source.get(i).copied().unwrap_or(PathSource::Other);
    for (i, (line, fact)) in block.lines.iter().zip(block.edge.iter()).enumerate() {
        if line.contains(crate::gcode::MARKER_ZJUMP_START) {
            if !current.is_empty() {
                segments.push(current);
            }
            current = PathBlock::default();
            continue;
        }
        current.push_line(line.clone(), *fact, source_at(i));
    }
    if !current.is_empty() {
        segments.push(current);
    }
    if segments.is_empty() {
        segments.push(block.clone());
    }
    segments
}

/// 小喷嘴涂胶稀疏化的喷嘴上限（毫米）。常见喷嘴只有 0.2 / 0.4 / 0.6 / 0.8，
/// 这里只认 **0.2 及以下**，不写 0.3 这种不存在的档位。
const SMALL_NOZZLE_MAX_MM: f64 = 0.2;

/// 这一档是否启用「小喷嘴涂胶：保留比例」：
/// - 喷嘴未识别 / 非法（`<= 0`）不算；只认 `0 < nozzle <= 0.2`；
/// - 比例 `0` 与 `>= 100` 都等于全部保留，不进入抽样（也避免无谓拷贝）。
fn sparse_applies(nozzle_diameter: f64, sparse_ratio: f64) -> bool {
    nozzle_diameter > 0.0
        && nozzle_diameter <= SMALL_NOZZLE_MAX_MM
        && sparse_ratio > 0.0
        && sparse_ratio < 100.0
}

/// 小喷嘴涂胶稀疏化：在**整块涂胶路径**的涂胶移动序列上按 `ratio`（%）抽样 ——
/// 每 `100 / ratio` 条保留 1 条，首尾必留；`<= 0` 或 `>= 100` 原样返回。
///
/// 抽样必须跨整块做：涂胶路径会被 `;ZJUMP_START` / 局部材料冲突切成很多单条移动的短段，
/// 逐段判断「移动数 > 2」几乎永远不成立（改成 50 / 30 / 10 输出一样）。
/// 调用顺序是**先裁剪范围、再抽样**：`emit_glue_block` 拿到的 `iface` 已经过
/// 「仅在模型区域涂胶」/边缘带处理，这里只对保留下来的涂胶移动抽样；行级 `edge` / `source`
/// 同步剔除，非涂胶行（标记、空走）原样保留。
fn thin_glue_moves(block: &PathBlock, ratio: f64) -> PathBlock {
    if ratio <= 0.0 || ratio >= 100.0 {
        return block.clone();
    }
    let glue_indices: Vec<usize> = block
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| line_is_glue(l.trim()))
        .map(|(i, _)| i)
        .collect();
    if glue_indices.len() <= 2 {
        return block.clone();
    }
    let step = 100.0 / ratio;
    let mut keep = vec![false; block.lines.len()];
    let mut k = 0.0f64;
    while k < glue_indices.len() as f64 {
        let mut idx = k as usize;
        if idx >= glue_indices.len() {
            idx = glue_indices.len() - 1;
        }
        keep[glue_indices[idx]] = true;
        k += step;
    }
    keep[glue_indices[0]] = true;
    keep[*glue_indices.last().unwrap()] = true;
    let mut out = PathBlock::default();
    for (i, line) in block.lines.iter().enumerate() {
        if line_is_glue(line.trim()) && !keep[i] {
            continue;
        }
        out.push_line(
            line.clone(),
            block.edge.get(i).copied().unwrap_or_default(),
            block.source.get(i).copied().unwrap_or(PathSource::Other),
        );
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_glue_block(
    sink: &mut LineSink,
    iface: &PathBlock,
    faces: Option<&FaceMap>,
    contact_index: Option<&ContactIndex>,
    ir_data: &mut Ir,
    current_layer_height: f64,
    last_layer_height: f64,
    machine_type: &str,
    _layer_feature_map: &HashMap<ZKey, bool>,
    stats: &mut super::ProcessStats,
    mut prime_plan: Option<&mut crate::postproc::prime_plan::PrimePlan>,
) -> Result<(), PostprocError> {
    /*
     * 小喷嘴涂胶稀疏化：**在切段之前**对整块路径抽样（逐段做会因每段只有单条移动而失效）。
     * 范围裁剪（`仅在模型区域涂胶` / 边缘带）由调用方在进入本函数前完成 —— 顺序必须是
     * **先按模型范围裁剪、再对保留路径抽样**；反过来的话先抽掉再裁剪，裁剪后的首尾与
     * 长段覆盖都会变样。这里只处理裁剪后的 `iface`。
     */
    let thinned = sparse_applies(ir_data.machine.nozzle_diameter, ir_data.glue.sparse_ratio)
        .then(|| thin_glue_moves(iface, ir_data.glue.sparse_ratio));
    let iface = thinned.as_ref().unwrap_or(iface);
    /*
     * 先按既有的分段 + active 口径判断有没有真正带挤出的涂胶段：整层被裁空
     * （只剩注释 / 标记 / 空走）时直接跳过整块 —— 不写换笔与涂胶标记、不挂卸笔、
     * 不动统计与事件序号；有效段存在时保持原有发射流程一个字节不动。
     */
    let segments = split_block_by_zjump(iface);
    let active: Vec<usize> = (0..segments.len())
        .filter(|&i| segments[i].lines.iter().any(|l| l.contains(" E")))
        .collect();
    if active.is_empty() {
        return Ok(());
    }
    let tower_prime_available =
        crate::postproc::prime_plan::tower_prime_available(ir_data);
    let repeat_prime_mode = ir_data.prime.mode == "repeat"
        || (ir_data.prime.mode == "tower" && !tower_prime_available);
    let tower_prime_mode = ir_data.prime.mode == "tower"
        && tower_prime_available
        && prime_plan.is_some();

    // MKP 标记协议 v1：本块的事件序号。glue_cutter_changes 在下面 +1，这里先读，
    // 三个区间共享同一个值。最终 ev 会在 marks::finalize 里按落盘行序重编号。
    let ev = stats.glue_cutter_changes + 1;

    sink.push_str(";Pre-glue preparation");
    // swap#1（取笔）。END 必须在 ;Toolhead Mounted 附近闭合：pass2 的
    // skipping_mount_sequence 会丢弃这一整段，标记靠 marks::is_mark_line 穿透。
    sink.push_str(&marks::swap_begin(ev, "pen", current_layer_height));

    if ir_data.filament.filament_type.to_uppercase() != "ABS" {
        let fan_speed = format_python_float(ir_data.wiping.fan_speed);
        if crate::postproc::machine_dims::get_machine_dimensions(machine_type)
            .flags
            .has_second_fan
        {
            sink.push_str(&format!("M106 P1 S{fan_speed}"));
        } else {
            sink.push_str(&format!("M106 S{fan_speed}"));
        }
    }

    let wipe_x = crate::postproc::machine_dims::get_machine_dimensions(machine_type)
        .glue_area
        .wipe_x;
    if ir_data.wiping.nozzle_cooling {
        sink.push_str(";Pervent Leakage");
        sink.push_str(&format!(
            "M104 S{:.0}",
            ir_data.toolhead.nozzle_switch_temperature - 30.0
        ));
    }

    // 1) 小螺旋只做 z-hop：抬到「层顶 + swap_hop_height」脱离层顶（默认 1.0，面板可调）。
    //    尺度与切片器自己的 `G3 Z.8 I.706 J.991 P1` 一致（只脱层 0.2~1.0）；
    //    I/J 分量沿用切片器（`sqrt(.706² + .991²) = 1.217`），不用 `I{半径} J0` 那种写法。
    let leave = ir_data.tower.leave(
        ir_data.machine.nozzle_diameter,
        ir_data.machine.typical_layer_height,
    );
    sink.push_str(&format!(
        "M204 S{}",
        leave.swap_spiral_accel.unwrap() as i64
    ));
    sink.push_str("G17");
    /* 回抽单独一行，位置由 `MKP_retract_at` 决定（默认就是这里：起飞前）。
     * 小螺旋只做脱层 —— 它那句的 F 是空走速度（700 mm/s），带着 E 就等于按空走速度抽。 */
    let retract = swap_retract(ir_data);
    let at = retract_at(ir_data);
    if at == RetractAt::Model {
        if let Some(r) = retract {
            sink.push_str(&r.line());
        }
    }
    let si = crate::gcode::format_float(leave.swap_spiral_i.unwrap());
    let sj = crate::gcode::format_float(leave.swap_spiral_j.unwrap());
    let si = si.strip_prefix('0').unwrap_or(&si);
    let sj = sj.strip_prefix('0').unwrap_or(&sj);
    sink.push_str(&format!(
        "G3 Z{} I{si} J{sj} P1 F{}",
        format_z(current_layer_height + ir_data.glue.swap_hop_height),
        format_speed(ir_data.machine.travel_speed * super::MM_PER_MINUTE)
    ));

    sink.push_str(crate::gcode::MARKER_RISING_NOZZLE);
    sink.push_str(&stage_comment_line(MkpStage::RiseNozzle, ""));
    // 2) 脱层之后**先**原位抬到净空高度（`层顶 + offset_z + lift`，也就是
    //    `glue_z_lift_height` —— 面板上那一个值说了算），
    //    3) **再**平飞到切笔位 —— 平飞 / 装笔 / 飞回同一个高度，全程不升降往返。
    //    只抬 1mm 就平飞会贴着同层的其它模型走，这里必须抬到位再走。
    sink.push_str(&format!(
        "G1 Z{}",
        format_z(extended_travel_z(ir_data, current_layer_height))
    ));
    sink.push_str(&format!(
        "G1 X{} F{}",
        format_float(wipe_x),
        format_speed(ir_data.machine.travel_speed * super::MM_PER_MINUTE)
    ));

    mount_toolhead(sink, ir_data, current_layer_height, false, retract, at);
    sink.push_str(&marks::end("swap"));

    sink.push_str(";Glueing Started");
    sink.push_str(&stage_comment_line(MkpStage::GlueStart, ""));
    sink.push_str(&marks::paint_begin(ev, current_layer_height));

    /* 落笔档：Land（层顶+ZOffset）/ Edge（Land+边缘抬笔高度）/ Middle（Land+InterModelLiftHeight）/ Travel（安全平飞） */
    let land_z = glue_nozzle_z(ir_data, last_layer_height, PenZ::Landed);
    let edge_z = land_z + ir_data.glue.edge_lift.max(0.0);
    let middle_z = land_z + ir_data.glue.inter_model_lift_height.max(0.0);
    let travel_z = extended_travel_z(ir_data, current_layer_height);
    let block_id = glue_trace::begin_block(
        ev as u64,
        current_layer_height,
        last_layer_height,
        land_z,
        middle_z,
        travel_z,
    );
    if glue_trace::embed_enabled() {
        sink.push_str(&format!(
            ";SupportEase block={block_id} ev={ev} z={} land={} middle={}",
            format_z(current_layer_height),
            format_z(land_z),
            format_z(middle_z)
        ));
    }

    stats.glue_cutter_changes += 1;
    stats.glue_layer_count += 1;
    for seg in &segments {
        stats.glue_total_length += total_path_length(&seg.lines) * ir_data.glue.pass_count as f64;
    }

    /*
     * 段的分组：`glue.group_mode` 选 global（默认）/ kernel，间隙 `glue.group_gap`。
     * 组只用来插标记与后续配速/等待，**段顺序与发射结构一个字节不动**。
     */
    /* 支撑面层自身/下方压着模型的段：逐点判定（胶线收紧、空驶放宽） */
    let support_half = contact_index
        .map(|idx| idx.support_half(last_layer_height, ir_data.machine.nozzle_diameter))
        .unwrap_or(0.0);
    let active_segments: Vec<PathBlock> = split_segments_for_local_heights(
        active.iter().map(|&i| segments[i].clone()).collect(),
        contact_index,
        last_layer_height,
        support_half,
    );
    let active_lines: Vec<Vec<String>> = active_segments.iter().map(|s| s.lines.clone()).collect();
    let active_lengths: Vec<f64> = active_lines.iter().map(|s| total_path_length(s)).collect();
    /* 每段归属的支撑面面片（只来自支撑面层；无面片地图时不改原分组与输出） */
    let face_of_active: Vec<Option<usize>> = active_segments
        .iter()
        .map(|seg| faces.and_then(|fm| fm.face_of_segment(&seg.lines)))
        .collect();
    let model_flags_of_active: Vec<(Vec<bool>, Vec<bool>)> = active_segments
        .iter()
        .enumerate()
        .map(|(i, seg)| {
            let start_xy = if i > 0 {
                last_xy_of_segment(&active_segments[i - 1].lines)
            } else {
                None
            };
            segment_model_flags(
                &seg.lines,
                contact_index,
                last_layer_height,
                support_half,
                start_xy,
            )
        })
        .collect();
    /* 每条移动的完整几何事实：边缘带事实 + 压模型事实（互不决定，只在决策层相遇） */
    let facts_of_active: Vec<Vec<MoveFacts>> = active_segments
        .iter()
        .enumerate()
        .map(|(i, seg)| {
            let (glue_flags, travel_flags) = model_flags_of_active
                .get(i)
                .map(|(g, t)| (g.as_slice(), t.as_slice()))
                .unwrap_or((&[], &[]));
            build_move_facts(seg, glue_flags, travel_flags)
        })
        .collect();
    let groups = match faces {
        Some(_) => group_segments_with_faces(
            &active_lines,
            &active_lengths,
            &face_of_active,
            &ir_data.glue.group_mode,
            ir_data.glue.group_gap,
        ),
        None => group_segments(
            &active_lines,
            &active_lengths,
            &ir_data.glue.group_mode,
            ir_data.glue.group_gap,
        ),
    };
    let mut group_of_active: Vec<usize> = vec![0; active.len()];
    for (group_idx, group) in groups.iter().enumerate() {
        for &member in &group.members {
            if let Some(slot) = group_of_active.get_mut(member) {
                *slot = group_idx;
            }
        }
    }

    /*
     * 事务区间：一个逻辑组可能被别的组插开，发射顺序里就出现多个 run。
     * `;MKP_GROUP_BEGIN/END` 用 `occ` 区分这些 run，后处理再按 `id` 归并回逻辑组。
     */
    #[derive(Clone, Copy)]
    struct GroupRun {
        occ: usize,
        start: usize,
        end: usize,
    }
    let mut occurrence_count: Vec<usize> = vec![0; groups.len()];
    let mut runs: Vec<GroupRun> = Vec::new();
    let mut run_of_active: Vec<usize> = vec![0; active.len()];
    let mut cursor = 0;
    while cursor < active.len() {
        let group_idx = group_of_active[cursor] as usize;
        occurrence_count[group_idx] += 1;
        let start = cursor;
        while cursor + 1 < active.len() && group_of_active[cursor + 1] == group_idx {
            cursor += 1;
        }
        let run_idx = runs.len();
        for slot in run_of_active.iter_mut().take(cursor + 1).skip(start) {
            *slot = run_idx;
        }
        runs.push(GroupRun {
            occ: occurrence_count[group_idx],
            start,
            end: cursor,
        });
        cursor += 1;
    }

    /*
     * 组速度与组等待：`feed` 是 mm/min（与 `F` 同口径），`wait_ms` 为 0 时不写 G4。
     * 段循环里临时改 `max_speed`，组内所有涂胶 F 就都跟着这一组的数走；循环结束恢复。
     */
    let base_feed = ir_data.toolhead.max_speed * ir_data.wiping.small_feature_factor;
    let feed_by_group: Vec<f64> = groups
        .iter()
        .map(|group| {
            group_feed_mm_min(
                group.length_mm,
                &ir_data.glue.group_speed_mode,
                ir_data.glue.group_speed_threshold,
                ir_data.glue.group_speed_linear_end,
                ir_data.glue.group_speed_long,
                base_feed,
            )
        })
        .collect();
    let wait_by_group: Vec<i64> = groups
        .iter()
        .map(|group| {
            group_wait_ms(
                group.length_mm,
                &ir_data.glue.group_wait_mode,
                &ir_data.glue.group_wait_by_length_mode,
                ir_data.glue.group_wait_seconds,
                ir_data.glue.group_wait_threshold,
                ir_data.glue.group_wait_linear_end,
                ir_data.glue.group_wait_long_seconds,
            )
        })
        .collect();
    let saved_max_speed = ir_data.toolhead.max_speed;

    let heights = GlueHeights {
        land_z,
        edge_z,
        middle_z,
        travel_z,
    };
    let params = HeightParams {
        edge_band_enabled: ir_data.glue.edge_lines > 0 && ir_data.glue.edge_lift > 0.0,
        model_lift_enabled: contact_index.is_some(),
    };
    let mut pen = PenController::new(PenState::Travel, travel_z, heights);

    for (active_idx, &seg_idx) in active.iter().enumerate() {
        let seg_block = &active_segments[active_idx];
        let seg = &seg_block.lines;
        let seg_facts = facts_of_active
            .get(active_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let _ = seg_idx;
        let group_idx = group_of_active.get(active_idx).copied().unwrap_or(0);
        let run_idx = run_of_active.get(active_idx).copied().unwrap_or(0);
        let run = runs.get(run_idx).copied();

        /* 这一组的涂胶速度：组内每一段、每一遍、润笔共用同一个 F */
        let group_feed = feed_by_group.get(group_idx).copied().unwrap_or(base_feed);
        let factor = ir_data.wiping.small_feature_factor;
        ir_data.toolhead.max_speed = if factor > 1e-9 {
            group_feed / factor
        } else {
            saved_max_speed
        };

        /* 换 run 了：先报这一组的身份，后处理按 `;MKP_GROUP_BEGIN` 找 */
        if run.is_some_and(|r| r.start == active_idx) {
            if let (Some(group), Some(r)) = (groups.get(group_idx), run) {
                let first = group
                    .members
                    .first()
                    .map(|m| m + 1)
                    .unwrap_or(active_idx + 1);
                let last = group
                    .members
                    .last()
                    .map(|m| m + 1)
                    .unwrap_or(active_idx + 1);
                let extra = format!(
                    "{}/{} 段{}-{} 长度{:.2}",
                    group_idx + 1,
                    groups.len(),
                    first,
                    last,
                    group.length_mm
                );
                sink.push_str(&stage_comment_line(MkpStage::GlueGroup, &extra));
                sink.push_str(&marks::group_begin_with_face(
                    group_idx + 1,
                    r.occ,
                    groups.len(),
                    r.start + 1,
                    r.end + 1,
                    group.length_mm,
                    group_feed,
                    wait_by_group.get(group_idx).copied().unwrap_or(0),
                    group.face,
                ));
            }
        }

        // 段首若是「先飞到特征前、再飞到起点」的两段空走，回位直接取后者（见 leading_travel_run）
        let (seg_start_cmd, skip_leading) = match leading_travel_run(seg) {
            Some((cmd, n)) => (cmd, n),
            None => (find_seg_start_cmd(seg), 0),
        };

        if !seg_start_cmd.is_empty() {
            let repos_cmd = strip_z_and_e(&seg_start_cmd);
            /*
             * 段首那一句如果是**空走**，说明这一段的第一个动作是「跳到某处」而不是
             * 「就在起点涂」。此时回位不该先落一次笔：落了又立刻为同一次跳转抬起，
             * 就是成品里「点一下又抬」的来源（一段一处，实测 135 处）。
             * 保持抬着交给 `write_glue_lines`，由它在真正的涂胶行之前落到目标档。
             */
            let starts_with_jump = is_travel_line(seg_start_cmd.trim());
            if active_idx == 0 {
                let tower_rub_ready = tower_prime_mode
                    && ir_data.state.this_layer_revitalization
                    && repos_cmd.contains('X')
                    && repos_cmd.contains('Y');
                let mut tower_rub_done = false;
                if tower_rub_ready {
                    let (raw_x, raw_y, ok) = parse_xy_from_g1(&repos_cmd);
                    if ok {
                        let land_x =
                            ((raw_x + ir_data.toolhead.x_offset) * 1000.0).round() / 1000.0;
                        let land_y =
                            ((raw_y + ir_data.toolhead.y_offset) * 1000.0).round() / 1000.0;
                        let target = first_glue_target(seg_facts, &params);
                        let target_z = heights.target_z(target);
                        let quadrant = prime_plan
                            .as_deref_mut()
                            .expect("tower_prime_mode 已确认有排程")
                            .register(ir_data.state.prime_layer_seq, current_layer_height);
                        sink.push_str(&marks::tower_prime_rub(
                            quadrant,
                            land_x,
                            land_y,
                            target_z,
                            travel_z,
                            group_feed,
                        ));
                        pen.force(PenState::Landed(target), target_z);
                        ir_data.state.this_layer_revitalization = false;
                        tower_rub_done = true;
                    }
                }
                if !tower_rub_done {
                    emit_travel_f(sink, ir_data);
                    let offset_result = crate::postproc::offset::process_gcode_offset(
                        &repos_cmd,
                        PathFact::glue_travel(PathOrigin::Pass1Glue),
                        ir_data.toolhead.x_offset,
                        ir_data.toolhead.y_offset,
                        ir_data.toolhead.z_offset,
                        crate::gcode::OffsetMode::Normal,
                        ir_data,
                    )?;
                    sink.push_str(&offset_result);
                    if starts_with_jump {
                        pen.force(PenState::Travel, travel_z);
                    } else {
                        let target = first_glue_target(seg_facts, &params);
                        reach_for_glue(sink, &mut pen, target, ir_data);
                    }
                }
            } else {
                /*
                 * 段间平飞统一走 Hop/Middle（跨模型必抬）：空驶高度与涂胶目标分离；
                 * 到达后是否落笔由下面的 reach 决定。
                 */
                hop_for_travel(sink, &mut pen, ir_data);
                let offset_result = crate::postproc::offset::process_gcode_offset(
                    &repos_cmd,
                    PathFact::glue_travel(PathOrigin::Pass1Glue),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset,
                    ir_data.toolhead.z_offset + ir_data.glue.inter_model_lift_height,
                    crate::gcode::OffsetMode::Normal,
                    ir_data,
                )?;
                sink.push_str(&offset_result);
                if !starts_with_jump {
                    let target = first_glue_target(seg_facts, &params);
                    reach_for_glue(sink, &mut pen, target, ir_data);
                }
            }
        }

        if repeat_prime_mode
            && ir_data.state.this_layer_revitalization
            && (ir_data.prime.min_path_length == 0.0
                || total_path_length(seg) >= ir_data.prime.min_path_length)
        {
            sink.push_str(";Gluepen Revitalization Start");
            sink.push_str(&stage_comment_line(MkpStage::RevitalizationStart, ""));
            /*
             * 润笔在**目标高度**上重画：高度口径与正式涂胶共用 `decide_target`，
             * 不再读边缘标记；同一位置提前重画一遍用同一档。
             */
            let prime_iface = seg;
            let mut revit_target = first_glue_target(seg_facts, &params);
            let mut revit_z = heights.target_z(revit_target);
            emit_z_with_speed(sink, ir_data, pen.current_z(), revit_z);
            let mut target_length = ir_data.prime.length;
            if target_length < 20.0 {
                target_length = 100.0;
            }
            let mut accumulated_dist = 0.0;
            let mut last_rx = f64::NAN;
            let mut last_ry = f64::NAN;
            for (pi, iface_line) in prime_iface.iter().enumerate() {
                let il = iface_line.trim();
                if il.contains(crate::gcode::MARKER_ZJUMP_START) {
                    break;
                }
                if let Some(f) = seg_facts.get(pi) {
                    if f.is_glue {
                        let tz = decide_target(f, &params);
                        let z = heights.target_z(tz);
                        if tz != revit_target || (revit_z - z).abs() > 1e-9 {
                            let from_z = revit_z;
                            revit_target = tz;
                            revit_z = z;
                            emit_z_with_speed(sink, ir_data, from_z, revit_z);
                        }
                    }
                }
                if !il.starts_with("G1 ") || il.contains("G1 F") {
                    continue;
                }
                let mut revit_line = il.to_string();
                if revit_line.contains(" E") {
                    let e_idx = revit_line.find(" E").unwrap();
                    let after_e = &revit_line[e_idx + 2..];
                    let mut end_of_e = 0;
                    for (ci, ch) in after_e.bytes().enumerate() {
                        if ch == b' ' || ch == b';' {
                            end_of_e = ci;
                            break;
                        }
                    }
                    if end_of_e > 0 {
                        revit_line = format!("{}{}", &revit_line[..e_idx], &after_e[end_of_e..]);
                    } else {
                        revit_line = revit_line[..e_idx].to_string();
                    }
                }
                if !revit_line.contains('X') && !revit_line.contains('Y') {
                    continue;
                }
                let mut rx = 0.0;
                let mut ry = 0.0;
                let mut has_x = false;
                let mut has_y = false;
                if let Some(x_idx) = revit_line.find('X') {
                    let mut x_end = x_idx + 1;
                    let rb = revit_line.as_bytes();
                    while x_end < rb.len() && rb[x_end] != b' ' && rb[x_end] != b';' {
                        x_end += 1;
                    }
                    let mut x_part = revit_line[x_idx..x_end].to_string();
                    if x_part.len() > 1 && x_part.as_bytes()[1] == b'.' {
                        x_part = format!("{}0{}", &x_part[..1], &x_part[1..]);
                    }
                    let x_nums = num_strip(&x_part);
                    if let Some(&n) = x_nums.first() {
                        rx = n;
                        has_x = true;
                    }
                }
                if let Some(y_idx) = revit_line.find('Y') {
                    let mut y_end = y_idx + 1;
                    let rb = revit_line.as_bytes();
                    while y_end < rb.len() && rb[y_end] != b' ' && rb[y_end] != b';' {
                        y_end += 1;
                    }
                    let mut y_part = revit_line[y_idx..y_end].to_string();
                    if y_part.len() > 1 && y_part.as_bytes()[1] == b'.' {
                        y_part = format!("{}0{}", &y_part[..1], &y_part[1..]);
                    }
                    let y_nums = num_strip(&y_part);
                    if let Some(&n) = y_nums.first() {
                        ry = n;
                        has_y = true;
                    }
                }
                if has_x && has_y {
                    if !last_rx.is_nan() && !last_ry.is_nan() {
                        let dx = rx - last_rx;
                        let dy = ry - last_ry;
                        accumulated_dist += (dx * dx + dy * dy).sqrt();
                    }
                    last_rx = rx;
                    last_ry = ry;
                    if accumulated_dist >= target_length {
                        break;
                    }
                    let processed = crate::postproc::offset::process_gcode_offset(
                        &revit_line,
                        PathFact::glue_stroke(PathOrigin::Pass1Glue),
                        ir_data.toolhead.x_offset,
                        ir_data.toolhead.y_offset,
                        ir_data.toolhead.z_offset,
                        crate::gcode::OffsetMode::Normal,
                        ir_data,
                    )?;
                    sink.push_str(&processed);
                }
            }
            sink.push_str(";Gluepen Revitalization End");
            sink.push_str(&stage_comment_line(MkpStage::RevitalizationEnd, ""));
            pen.force(PenState::Landed(revit_target), revit_z);
            stats.prime_total_length += accumulated_dist;
            if !ir_data.prime.per_model {
                ir_data.state.this_layer_revitalization = false;
            }
            /* 回位是空走：抬回 Hop 再走；到达后是否落笔由 reach 决策，不继承空驶高度。 */
            let revit_repos_cmd = strip_z_and_e(&seg_start_cmd);
            hop_for_travel(sink, &mut pen, ir_data);
            let offset_result = crate::postproc::offset::process_gcode_offset(
                &revit_repos_cmd,
                PathFact::glue_travel(PathOrigin::Pass1Glue),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                ir_data.toolhead.z_offset + ir_data.glue.inter_model_lift_height,
                crate::gcode::OffsetMode::Normal,
                ir_data,
            )?;
            sink.push_str(&offset_result);
            if !is_travel_line(seg_start_cmd.trim()) {
                let target = first_glue_target(seg_facts, &params);
                reach_for_glue(sink, &mut pen, target, ir_data);
            }
        }

        /* 小面积低位停留：仅接触区开启 + 秒数 > 0；段内低位涂胶长度 ≤ 上限才算 */
        let low_dwell_ms: Option<i64> =
            if ir_data.glue.contact_region_only && ir_data.glue.small_area_dwell_seconds > 0.0 {
                let max_len = if ir_data.glue.small_area_dwell_max_length > 0.0 {
                    ir_data.glue.small_area_dwell_max_length
                } else {
                    2.0
                };
                let ms = (ir_data.glue.small_area_dwell_seconds * 1000.0).round() as i64;
                let low_len = low_glue_length(seg, seg_facts, &params);
                (ms > 0 && low_len > 0.0 && low_len <= max_len).then_some(ms)
            } else {
                None
            };
        let mut seg_owned = seg.clone();
        let mut facts_owned = seg_facts.to_vec();
        write_glue_lines(
            sink,
            &mut seg_owned,
            &mut facts_owned,
            ir_data,
            skip_leading,
            &params,
            &mut pen,
            low_dwell_ms,
            contact_index,
            last_layer_height,
            support_half,
        )?;

        for pass_idx in 1..ir_data.glue.pass_count {
            sink.push_str(&format!(";Glue Pass {}", pass_idx + 1));
            sink.push_str(&stage_comment_line(
                MkpStage::GluePass,
                &format!("{}", pass_idx + 1),
            ));
            let inpos_cmd = strip_z_and_e(&seg_start_cmd);
            hop_for_travel(sink, &mut pen, ir_data);
            let offset_result = crate::postproc::offset::process_gcode_offset(
                &inpos_cmd,
                PathFact::glue_travel(PathOrigin::Pass1Glue),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                ir_data.toolhead.z_offset + ir_data.glue.inter_model_lift_height,
                crate::gcode::OffsetMode::Normal,
                ir_data,
            )?;
            sink.push_str(&offset_result);
            if !is_travel_line(seg_start_cmd.trim()) {
                let target = first_glue_target(&facts_owned, &params);
                reach_for_glue(sink, &mut pen, target, ir_data);
            }
            // 多遍涂胶：每遍都从目标档开始（Q7：第二阶段之前不改这个语义）；停留只在首遍每段一次
            write_glue_lines(
                sink,
                &mut seg_owned,
                &mut facts_owned,
                ir_data,
                0,
                &params,
                &mut pen,
                None,
                contact_index,
                last_layer_height,
                support_half,
            )?;
        }

        if !ir_data.prime.per_model {
            ir_data.state.this_layer_revitalization = false;
        }

        /* 这一组发完了：跟下一段不是同一组（或已是最后一段）就收口 */
        if run.is_some_and(|r| r.end == active_idx) {
            let wait_ms = wait_by_group.get(group_idx).copied().unwrap_or(0);
            if wait_ms > 0 {
                /* 先按抬起速度抬到组间高度再等：笔留在面上会继续积胶 */
                hop_for_travel(sink, &mut pen, ir_data);
                sink.push_str(&format!(
                    "G4 P{} ; 涂胶组静置 {:.1}s",
                    wait_ms,
                    wait_ms as f64 / 1000.0
                ));
            }
            sink.push_str(&stage_comment_line(
                MkpStage::GlueGroupEnd,
                &format!("{}", group_idx + 1),
            ));
            if let Some(r) = run {
                sink.push_str(&marks::group_end(group_idx + 1, r.occ));
            }
        }
    }

    /* 恢复进入前的涂胶速度，后面的层与其它逻辑还按原值走 */
    ir_data.toolhead.max_speed = saved_max_speed;
    glue_trace::end_block();

    sink.push_str(";Glueing Finished");
    sink.push_str(&stage_comment_line(MkpStage::GlueEnd, ""));
    let mut glue_finished_z =
        current_layer_height + ir_data.toolhead.z_offset + ir_data.glue.z_lift_height;
    if current_layer_height < 3.0 {
        glue_finished_z = current_layer_height
            + ir_data.toolhead.z_offset
            + ir_data.glue.z_lift_height_first_layers;
    }
    emit_lift_z(sink, ir_data, glue_finished_z);
    emit_travel_f(sink, ir_data);
    sink.push_str(&format!(";Lift-z:{}", format_z(glue_finished_z)));
    sink.push_str(&marks::end("paint"));

    // swap#2（放笔）。END 必须在 ;Prepare for next tower 之前 —— pass2 会在那之后
    // 灌入延迟的圆盘擦拭段（;DISK_WIPE_START/END 是别名区间），否则会嵌套。
    sink.push_str(&marks::swap_begin(ev, "print", current_layer_height));
    unmount_toolhead(sink, ir_data);
    restore_fan_state(sink, ir_data, machine_type);
    sink.push_str(&marks::end("swap"));

    if ir_data.tower.use_towers {
        /* 切片器式塔：收笔后的落点由 pass2 移到下一片塔片真实起笔角并补料，
         * 这里不再先写固定南中锚点（否则会多一次南中落点）。 */
        let slicer_style = ir_data
            .tower
            .tower_style
            .trim()
            .eq_ignore_ascii_case("slicer");
        let cross_random = ir_data.tower.cross_random_start && !slicer_style;
        if !slicer_style && !cross_random {
            let tower_bbox = crate::postproc::tower::calculate_tower_bbox(
                &ir_data.wiping.outer_structure,
                ir_data.sheath.base_expand,
                ir_data.rib.extra_length,
                ir_data.rib.width,
                stats.max_z_height,
                ir_data.machine.nozzle_diameter,
                ir_data.machine.first_layer_height,
            );
            let offset_result = crate::postproc::offset::process_gcode_offset(
                "G1 X20 Y10.19",
                PathFact::tower_move(),
                ir_data.wiping.wiper_x - tower_bbox.min_x,
                ir_data.wiping.wiper_y - tower_bbox.min_y,
                current_layer_height + 3.0,
                crate::gcode::OffsetMode::Normal,
                ir_data,
            )?;
            sink.push_str(&offset_result);
        }
        sink.push_str(";Prepare for next tower");
        if ir_data.wiping.nozzle_cooling {
            /* 有涂胶后等待时不用等喷嘴降到换笔温度：等待期间它会自然降温。 */
            let wait_on = !matches!(ir_data.glue.group_wait_mode.as_str(), "" | "off");
            if wait_on {
                sink.push_str(&format!(
                    "M104 S{:.0}",
                    ir_data.toolhead.nozzle_switch_temperature
                ));
            } else {
                sink.push_str(&format!(
                    "M109 S{:.0}",
                    ir_data.toolhead.nozzle_switch_temperature
                ));
            }
        }
    } else {
        sink.push_str(";Prepare for next tower");
        if !ir_data.gcode.refill_extrude_command.is_empty() {
            let mut cmd = ir_data.gcode.refill_extrude_command.clone();
            if !ir_data.gcode.custom_gcode_e_ownership {
                cmd = replace_e_value(&cmd, ir_data.gcode.mkp_extrude);
            }
            sink.push_str(&cmd);
            sink.push_str(&format!(
                "G1 F{}",
                format_speed(ir_data.machine.travel_speed * super::MM_PER_MINUTE)
            ));
        }
    }

    /* 本块已发生涂胶：距上次涂胶的高度清零，下一次要重新累计到触发高度才润笔。 */
    ir_data.state.prime_height_acc = 0.0;
    Ok(())
}

/// 涂胶路径连续性回归（2026-11-03）。
///
/// 病灶：切片器在两段涂胶之间写的是「空走1（带 Z）+ 空走2（带 Z）+ 一条微小
/// 涂胶行（离空走2 终点 0.15~0.4mm）」。`delete_wipe` 只保留 `WIPE_END` 之后
/// 第一条空走，第二条被静默丢弃；发射层又只把标记后**紧邻的一条**交给抬升。
/// 于是涂胶行从空走1 的终点直飞自己的终点 —— 这段位移在落笔高度完成，笔尖
/// 压着模型表面走（真实导出件里最长 65mm，打印时撞件）。
///
/// 判据不看距离：只要求「两条空走都在抬升高度上走完，之后才落笔」。
#[cfg(test)]
mod continuity_tests {
    use super::*;
    use crate::postproc::pass1::delete_wipe::{delete_wipe, delete_wipe_continuous};

    const LAYER_Z: f64 = 40.84;
    const LAST_LAYER_Z: f64 = 40.68;

    fn test_ir() -> Ir {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        let mut ir = Ir::default();
        ir.machine.nozzle_diameter = 0.4;
        ir.machine.travel_speed = 700.0;
        ir.machine.max_x = 256.0;
        ir.machine.max_y = 256.0;
        ir.machine.glue_max_x = 256.0;
        ir.machine.glue_max_y = 256.0;
        ir.machine.min_support_interface_enabled = true;
        ir.toolhead.x_offset = -0.7;
        ir.toolhead.y_offset = 24.4;
        ir.toolhead.z_offset = 3.95;
        ir.toolhead.glue_z_offset = 0.0;
        ir.glue.z_offset = 0.0;
        ir.glue.z_lift_height = 5.0;
        ir.glue.z_lift_height_first_layers = 6.0;
        ir.glue.inter_model_lift_height = 2.0;
        ir.machine.support_interface_speed = 70.0;
        ir.machine.wall_print_speed = 200.0;
        ir
    }

    /// 真实切片器（BambuStudio 02.08）在这类边界上的原样写法。
    fn raw_iface() -> Vec<String> {
        [
            "; WIPE_END",
            "G1 E-.04 F1800",
            "M204 S10000",
            "G1 X173.56 Y126.782 Z41.08 F42000",
            "G1 X108.902 Y124.207 Z41.08",
            "G1 Z40.68",
            "G1 E.8 F1800",
            "G1 X108.532 Y124.075 E.00154",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn hop_z() -> f64 {
        LAST_LAYER_Z + 3.95 + 2.0
    }

    fn land_z() -> f64 {
        LAST_LAYER_Z + 3.95
    }

    fn test_heights(ir: &Ir) -> GlueHeights {
        let land = glue_nozzle_z(ir, LAST_LAYER_Z, PenZ::Landed);
        let edge = land + ir.glue.edge_lift;
        let middle = land + ir.glue.inter_model_lift_height;
        GlueHeights {
            land_z: land,
            edge_z: edge,
            middle_z: middle,
            travel_z: extended_travel_z(ir, LAYER_Z),
        }
    }

    fn test_params(ir: &Ir) -> HeightParams {
        HeightParams {
            edge_band_enabled: ir.glue.edge_lines > 0 && ir.glue.edge_lift > 0.0,
            model_lift_enabled: false,
        }
    }

    fn test_facts(lines: &[String], block: &PathBlock) -> Vec<MoveFacts> {
        lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let t = l.trim();
                let is_move = t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 ");
                let is_glue = is_move
                    && !t.starts_with("G1 F")
                    && super::super::arc_geom::extract_e(t).is_some_and(|v| v >= 0.0);
                let ef = block.edge.get(i).copied().unwrap_or_default();
                MoveFacts {
                    is_glue,
                    on_edge: ef.on_edge,
                    under_support_ok: ef.under_support_ok,
                    glue_over_model: false,
                    travel_over_model: false,
                    source: block.source.get(i).copied().unwrap_or(PathSource::Other),
                }
            })
            .collect()
    }

    fn emit(iface: &[String]) -> Vec<String> {
        let ir = test_ir();
        let block = PathBlock::unchanged(iface);
        let mut lines = iface.to_vec();
        let mut facts = test_facts(iface, &block);
        let heights = test_heights(&ir);
        let params = test_params(&ir);
        let mut sink = LineSink { lines: Vec::new() };
        let mut pen =
            PenController::new(PenState::Landed(GlueTarget::Land), heights.land_z, heights);
        write_glue_lines(
            &mut sink, &mut lines, &mut facts, &ir, 0, &params, &mut pen, None, None, 0.0, 0.0,
        )
        .expect("write_glue_lines 失败");
        sink.lines
    }

    fn z_moves(out: &[String]) -> Vec<f64> {
        out.iter()
            .filter_map(|l| {
                let (_, _, z) = parse_xy_from_g1(l.trim());
                let _ = z;
                if l.trim().starts_with("G1 Z") || l.trim().contains(" Z") {
                    l.split_whitespace()
                        .find_map(|t| t.strip_prefix('Z'))
                        .and_then(|v| v.parse::<f64>().ok())
                } else {
                    None
                }
            })
            .collect()
    }

    fn has_xy(out: &[String], x: f64, y: f64) -> bool {
        out.iter().any(|l| {
            let line = l.trim();
            line.contains(&format!("X{x}")) && line.contains(&format!("Y{y}"))
        })
    }

    /// 抬升 / 落笔各一次，且两条空走都在抬升高度上。
    fn assert_single_lift_and_both_travels(iface: &[String]) {
        let out = emit(iface);

        /*
         * 段首那句「与回位同点」的空走会被去重丢掉（0mm，发出去也是白走），
         * 所以这里不再要求它出现；要保证的是**真正移动的那一段**在，且只抬落一次。
         */
        assert!(
            has_xy(&out, 108.202, 148.607),
            "空走2 被吞掉了 —— 涂胶行会从空走1 的终点直飞，落笔高度横移 \
             （输出：\n{}\n）",
            out.join("\n")
        );

        let zs = z_moves(&out);
        let ups = zs.iter().filter(|z| (**z - hop_z()).abs() < 1e-6).count();
        let downs = zs.iter().filter(|z| (**z - land_z()).abs() < 1e-6).count();
        assert_eq!(
            ups,
            1,
            "抬升应恰好 1 次，实际 Z 序列 {zs:?}（hop={}）",
            hop_z()
        );
        assert_eq!(
            downs,
            1,
            "落笔应恰好 1 次，实际 Z 序列 {zs:?}（land={}）",
            land_z()
        );

        // 两条空走之间不许落笔：落笔只能发生在最后一条涂胶行之前
        let land_at = out
            .iter()
            .position(|l| {
                l.split_whitespace()
                    .find_map(|t| t.strip_prefix('Z'))
                    .and_then(|v| v.parse::<f64>().ok())
                    .is_some_and(|z| (z - land_z()).abs() < 1e-6)
            })
            .expect("找不到落笔指令");
        let second_travel = out
            .iter()
            .position(|l| l.contains("108.202"))
            .expect("找不到空走2");
        assert!(
            second_travel < land_at,
            "落笔早于空走2 —— 空走2 是在落笔高度走的，输出：\n{}",
            out.join("\n")
        );
    }

    /// 段首那句与回位重复的零长度空走，不许再抬一次（成品里 382 处「落→抬→落」的来源）。
    #[test]
    fn zero_length_travel_after_marker_never_lifts() {
        let iface: Vec<String> = [
            ";ZJUMP_START",
            "G1 X173.56 Y126.782",
            "G1 X173.56 Y126.782",
            "G1 X173.1 Y126.4 E.00154",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let out = emit(&iface);
        let zs = z_moves(&out);
        assert!(
            zs.is_empty(),
            "零长度空走不该产生任何 Z 动作，实际 {zs:?}，输出：\n{}",
            out.join("\n")
        );
        assert!(
            out.iter().any(|l| l.contains("172.4")),
            "涂胶行丢了，输出：\n{}",
            out.join("\n")
        );
    }

    /// 两个标记背靠背（段首重复一次）时，只许为真正的那次跳转抬落一次。
    #[test]
    fn duplicated_marker_lifts_once() {
        let iface: Vec<String> = [
            ";ZJUMP_START",
            "G1 X173.56 Y126.782",
            ";ZJUMP_START",
            "G1 X173.56 Y126.782",
            "G1 X108.902 Y124.207",
            "G1 X108.532 Y124.075 E.00154",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let out = emit(&iface);
        let zs = z_moves(&out);
        assert_eq!(
            zs.iter().filter(|z| (**z - hop_z()).abs() < 1e-6).count(),
            1,
            "抬升应恰好 1 次，实际 {zs:?}，输出：\n{}",
            out.join("\n")
        );
        assert_eq!(
            zs.iter().filter(|z| (**z - land_z()).abs() < 1e-6).count(),
            1,
            "落笔应恰好 1 次，实际 {zs:?}，输出：\n{}",
            out.join("\n")
        );
    }

    #[test]
    fn two_consecutive_travels_lift_once() {
        assert_single_lift_and_both_travels(&delete_wipe(&raw_iface()));
    }

    #[test]
    fn two_consecutive_travels_lift_once_continuous() {
        assert_single_lift_and_both_travels(&delete_wipe_continuous(&raw_iface()));
    }

    /// 只有一条空走时，输出必须与修复前逐字相同（防止改动波及正常涂胶）。
    /// 段中段的真实空走（不靠标记）：落笔态下仍必须先抬后走。
    ///
    /// 旧的 `single_travel_keeps_previous_behaviour` 要求「只有一条空走也抬一次」，
    /// 但那一条其实是**段首与回位重复的零长度移动**——抬起来走 0mm 再落下，
    /// 正是成品里 382 处「落→抬→落」的形状。段首那条不抬，中段的真实位移照抬。
    #[test]
    fn mid_segment_travel_still_lifts_once() {
        let iface: Vec<String> = [
            "G1 X173.56 Y126.782",
            "G1 X173.1 Y126.4 E.00154",
            "G1 X150.0 Y120.0",
            "G1 X149.5 Y119.5 E.00154",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let out = emit(&iface);
        let zs = z_moves(&out);
        assert_eq!(
            zs.iter().filter(|z| (**z - hop_z()).abs() < 1e-6).count(),
            1,
            "段中段空走应抬一次，实际 {zs:?}，输出：\n{}",
            out.join("\n")
        );
        assert_eq!(
            zs.iter().filter(|z| (**z - land_z()).abs() < 1e-6).count(),
            1,
            "段中段空走应落一次，实际 {zs:?}，输出：\n{}",
            out.join("\n")
        );
    }

    /// 行里的负 E（回抽）。
    fn negative_e(line: &str) -> Option<f64> {
        line.split_whitespace()
            .find_map(|t| t.strip_prefix('E'))
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| *v < 0.0)
    }

    /// 回抽归谁发：模板带 E 就归模板（内核一条都不发），量填 0 也不发。
    #[test]
    fn swap_retract_follows_template_ownership() {
        let mut ir = test_ir();
        ir.gcode.mkp_retract = -5.0;
        ir.gcode.mkp_retract_speed = 18.0;
        ir.toolhead.custom_mount_gcode = ["G92 E0", "L801"].iter().map(|s| s.to_string()).collect();
        let r = swap_retract(&ir).expect("模板没有 E 时该由内核发");
        assert_eq!(r.amount, -5.0);
        assert_eq!(r.speed_mm_per_s, 18.0);
        assert_eq!(r.line(), "G1 E-5.0 F1080.0");

        ir.toolhead.custom_mount_gcode = ["G92 E0", "G1 E-5 F1800", "L801"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(
            swap_retract(&ir).is_none(),
            "模板自带 E 时内核不许再发第二笔"
        );

        ir.toolhead.custom_mount_gcode = ["G92 E0", "L801"].iter().map(|s| s.to_string()).collect();
        ir.gcode.mkp_retract = 0.0;
        assert!(swap_retract(&ir).is_none(), "回抽填 0 就一行都不发");
    }

    /// 组速度与组等待：短组走基础速度、长组走长组速度，等待在组末抬笔后各一次。
    #[test]
    fn group_speed_and_wait_follow_group_length() {
        let mut ir = swap_ir();
        ir.toolhead.max_speed = 70.0 * 60.0;
        ir.wiping.small_feature_factor = 1.0;
        ir.glue.group_gap = 1.0;
        ir.glue.group_mode = "global".to_string();
        ir.glue.group_speed_mode = "threshold".to_string();
        ir.glue.group_speed_threshold = 10.0;
        ir.glue.group_speed_linear_end = 200.0;
        ir.glue.group_speed_long = 90.0;
        ir.glue.group_wait_mode = "on".to_string();
        ir.glue.group_wait_seconds = 2.0;

        /* 短面 5mm + 长面 20mm，中间用 ZJUMP_START 切开 */
        let iface: Vec<String> = [
            "G1 X10 Y50 E.001",
            "G1 X15 Y50 E.001",
            ";ZJUMP_START",
            "G1 X100 Y50 E.001",
            "G1 X120 Y50 E.001",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();

        let mut sink = LineSink { lines: Vec::new() };
        let mut stats = crate::postproc::pass1::ProcessStats::default();
        let features = HashMap::new();
        emit_glue_block(
            &mut sink,
            &PathBlock::unchanged(&iface),
            None,
            None,
            &mut ir,
            LAYER_Z,
            LAST_LAYER_Z,
            "A1",
            &features,
            &mut stats,
            None,
        )
        .expect("emit_glue_block 失败");

        let out = sink.lines;
        assert!(
            out.iter().any(|l| l.starts_with("G1 F4200")),
            "短组应走基础速度 G1 F4200，输出：\n{}",
            out.join("\n")
        );
        assert!(
            out.iter().any(|l| l.starts_with("G1 F5400")),
            "长组应走长组速度 G1 F5400，输出：\n{}",
            out.join("\n")
        );

        let g4: Vec<usize> = out
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("G4 P"))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(g4.len(), 2, "两组各等一次，实际 {} 次：{g4:?}", g4.len());
        assert!(
            out[g4[0]].starts_with("G4 P2000"),
            "等待秒数应换算成毫秒：{}",
            out[g4[0]]
        );
        assert!(
            out[..g4[0]]
                .iter()
                .rev()
                .take(3)
                .any(|l| l.starts_with("G1 Z")),
            "G4 之前应先把笔抬起来：{:?}",
            &out[g4[0] - 3..=g4[0]]
        );
        assert!(
            out[g4[0] + 1].contains("GlueGroupEnd"),
            "G4 之后应跟组结束标记：{}",
            out[g4[0] + 1]
        );
    }

    /// 组事务协议：同一个逻辑组被别的组插开时，用 `occ` 记成两个 run。
    #[test]
    fn group_marks_are_transactional_with_occurrences() {
        let mut ir = swap_ir();
        ir.toolhead.max_speed = 70.0 * 60.0;
        ir.wiping.small_feature_factor = 1.0;
        ir.glue.group_gap = 1.0;
        ir.glue.group_mode = "global".to_string();
        ir.glue.group_speed_mode = "threshold".to_string();
        ir.glue.group_speed_threshold = 10.0;
        ir.glue.group_speed_linear_end = 200.0;
        ir.glue.group_speed_long = 90.0;
        ir.glue.group_wait_mode = "on".to_string();
        ir.glue.group_wait_seconds = 2.0;

        /* A 左、B 远、C 又回到 A 旁边：逻辑组 1 在发射顺序里出现两次 */
        let iface: Vec<String> = [
            "G1 X10 Y50 E.001",
            "G1 X14 Y50 E.001",
            ";ZJUMP_START",
            "G1 X100 Y50 E.001",
            "G1 X120 Y50 E.001",
            ";ZJUMP_START",
            "G1 X14.5 Y50 E.001",
            "G1 X18.5 Y50 E.001",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();

        let mut sink = LineSink { lines: Vec::new() };
        let mut stats = crate::postproc::pass1::ProcessStats::default();
        let features = HashMap::new();
        emit_glue_block(
            &mut sink,
            &PathBlock::unchanged(&iface),
            None,
            None,
            &mut ir,
            LAYER_Z,
            LAST_LAYER_Z,
            "A1",
            &features,
            &mut stats,
            None,
        )
        .expect("emit_glue_block 失败");

        let marks: Vec<&String> = sink
            .lines
            .iter()
            .filter(|l| l.starts_with(";MKP_GROUP_BEGIN") || l.starts_with(";MKP_GROUP_END"))
            .collect();
        assert_eq!(
            marks,
            vec![
                ";MKP_GROUP_BEGIN v=1 id=1 occ=1 of=2 run=1-1 len=8.000 feed=4200.000 wait_ms=2000",
                ";MKP_GROUP_END v=1 id=1 occ=1",
                ";MKP_GROUP_BEGIN v=1 id=2 occ=1 of=2 run=2-2 len=20.000 feed=5400.000 wait_ms=2000",
                ";MKP_GROUP_END v=1 id=2 occ=1",
                ";MKP_GROUP_BEGIN v=1 id=1 occ=2 of=2 run=3-3 len=8.000 feed=4200.000 wait_ms=2000",
                ";MKP_GROUP_END v=1 id=1 occ=2",
            ]
        );
    }

    /// 默认那一档：一笔 `G1 E..` 落在小螺旋之前，挂载段里干净。
    ///
    /// 0.0.11 在 `mount_toolhead` 末尾又补了一笔，小螺旋那笔没让位 —— 每次换笔抽 −10，
    /// 收笔只补 +5.5，净账每层 −4.5mm。模板骨架里不含 E 时，这条判据必须恰好是 1 笔。
    #[test]
    fn swap_block_retracts_exactly_once() {
        let out = emit_swap_block(RetractAt::Model);
        let retracts: Vec<&String> = out.iter().filter(|l| negative_e(l).is_some()).collect();
        assert_eq!(
            retracts.len(),
            1,
            "换笔回抽应恰好 1 笔，实际 {} 笔：{retracts:?}\n输出：\n{}",
            retracts.len(),
            out.join("\n")
        );
        assert_eq!(
            retracts[0], "G1 E-5.0 F1500.0",
            "回抽应是一句独立移动（速度 25 mm/s = F1500）"
        );

        let hop_at = out
            .iter()
            .position(|l| l.starts_with("G3 "))
            .expect("没有脱层小螺旋");
        assert!(
            !out[hop_at].contains(" E"),
            "小螺旋只做脱层：{}",
            out[hop_at]
        );
        let mount_at = out
            .iter()
            .position(|l| l.contains(";Mounting Toolhead"))
            .expect("没有 ;Mounting Toolhead");
        let mounted_at = out
            .iter()
            .position(|l| l.contains(";Toolhead Mounted"))
            .expect("没有 ;Toolhead Mounted");
        assert!(
            out[mount_at..mounted_at]
                .iter()
                .all(|l| negative_e(l).is_none()),
            "挂载段里不许再有第二笔回抽：\n{}",
            out[mount_at..mounted_at].join("\n")
        );

        fn emit_swap_block(at: RetractAt) -> Vec<String> {
            let mut ir = swap_ir();
            ir.gcode.mkp_retract_at = match at {
                RetractAt::Model => "model",
                RetractAt::Wait => "wait",
                RetractAt::AfterDock => "after_dock",
            }
            .to_string();
            let iface: Vec<String> = ["G1 X108.532 Y124.075 E.00154", "G1 X108.9 Y124.2 E.00154"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let mut sink = LineSink { lines: Vec::new() };
            let mut stats = crate::postproc::pass1::ProcessStats::default();
            let features = HashMap::new();
            emit_glue_block(
                &mut sink,
                &PathBlock::unchanged(&iface),
                None,
                None,
                &mut ir,
                LAYER_Z,
                LAST_LAYER_Z,
                "A1",
                &features,
                &mut stats,
                None,
            )
            .expect("emit_glue_block 失败");
            sink.lines
        }
    }

    /// `wait`：回抽插在「到达等待位」那一行之后、推入之前。
    #[test]
    fn retract_at_wait_sits_between_wait_and_dock() {
        let out = emit_with_position("wait");
        let retract_at = out
            .iter()
            .position(|l| negative_e(l).is_some())
            .expect("没有回抽");
        assert_eq!(out[retract_at], "G1 E-5.0 F1500.0");
        assert!(
            out[retract_at - 1].starts_with("G1 X168"),
            "回抽前一句该是到达等待位，实际：{}",
            out[retract_at - 1]
        );
        assert!(
            out[retract_at + 1].starts_with("G1 X182"),
            "回抽后一句该是推入动作位，实际：{}",
            out[retract_at + 1]
        );
        assert_eq!(
            out.iter().filter(|l| negative_e(l).is_some()).count(),
            1,
            "仍然只许一笔"
        );
    }

    /// `after_dock`：回抽落在挂载块末尾（`;Toolhead Mounted` 之前）。
    #[test]
    fn retract_after_dock_sits_at_the_end_of_the_mount_block() {
        let out = emit_with_position("after_dock");
        let retract_at = out
            .iter()
            .position(|l| negative_e(l).is_some())
            .expect("没有回抽");
        assert_eq!(out[retract_at + 1].trim(), ";Toolhead Mounted");
        assert!(
            out[retract_at - 1].starts_with("G1 F30000"),
            "回抽前一句该是挂载块的最后一句，实际：{}",
            out[retract_at - 1]
        );
    }

    fn emit_with_position(position: &str) -> Vec<String> {
        let mut ir = swap_ir();
        ir.gcode.mkp_retract_at = position.to_string();
        let iface: Vec<String> = ["G1 X108.532 Y124.075 E.00154", "G1 X108.9 Y124.2 E.00154"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut sink = LineSink { lines: Vec::new() };
        let mut stats = crate::postproc::pass1::ProcessStats::default();
        let features = HashMap::new();
        emit_glue_block(
            &mut sink,
            &PathBlock::unchanged(&iface),
            None,
            None,
            &mut ir,
            LAYER_Z,
            LAST_LAYER_Z,
            "A1",
            &features,
            &mut stats,
            None,
        )
        .expect("emit_glue_block 失败");
        sink.lines
    }

    /// 换笔块的固定底盘：骨架模板（不含 E）、无塔、收笔只留一句。
    fn swap_ir() -> Ir {
        let mut ir = test_ir();
        ir.gcode.mkp_retract = -5.0;
        ir.gcode.mkp_extrude = 5.5;
        ir.gcode.mkp_retract_speed = 25.0;
        ir.tower.use_towers = false;
        ir.toolhead.custom_mount_gcode = [
            "G92 E0",
            "L801",
            "M204 S10000",
            "G1 X168 F30000",
            "G1 X182 F10000",
            "G1 X168 F30000",
            "G1 F30000",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        ir.toolhead.custom_unmount_gcode = ["G92 E0", "G1 F30000"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        ir
    }

    #[test]
    fn first_glue_target_uses_edge_fact_after_leading_travel() {
        let seg = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let mut block = PathBlock::unchanged(&seg);
        block.edge[1] = super::super::edge_band::EdgeFact {
            on_edge: true,
            under_support_ok: false,
        };
        let facts = build_move_facts(&block, &[], &[]);
        let ir = test_ir();
        let params = HeightParams {
            edge_band_enabled: true,
            model_lift_enabled: false,
        };
        assert_eq!(
            first_glue_target(&facts, &params),
            GlueTarget::Edge,
            "前导空走之后的边缘涂胶行必须用边缘抬笔档作为首落档"
        );
        /* 支撑免抬只抵消边缘档 */
        block.edge[1].under_support_ok = true;
        let facts_skip = build_move_facts(&block, &[], &[]);
        assert_eq!(first_glue_target(&facts_skip, &params), GlueTarget::Land);
        let _ = ir;
    }

    /// 压模型判定必须沿真实圆弧采样：半圆弧经过 (2,2) 的模型，按弦 (0,0)-(4,0) 会漏判。
    #[test]
    fn below_model_flags_follow_arc_not_chord() {
        let content: Vec<String> = [
            "; Z_HEIGHT: 0.4",
            "; FEATURE: Inner wall",
            "; LINE_WIDTH: 0.42",
            "G1 X0 Y2 E1.0",
            "G1 X4 Y2 E1.0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let idx = super::super::contact_region::build_index(&content, 0.4);
        let seg = vec!["G2 X4 Y0 I2 J0 E0.01".to_string()];
        let (glue_flags, travel_flags) =
            segment_model_flags(&seg, Some(&idx), 0.4, 0.2, Some((0.0, 0.0)));
        assert!(
            glue_flags[0],
            "半圆弧经过模型线 y=2，真实弧采样应判压模型（按弦会漏判）"
        );
        assert!(travel_flags[0], "空驶宽口径同样应判经过模型");
    }

    /// 端到端：同一条压模型涂胶路径，只有 SupportIroning 来源免发模型档；
    /// SupportInterface / Fallback / Other 都保留模型保护（不改变其他高度规则）。
    #[test]
    fn ironing_source_exempts_model_lift_in_glue_emitter() {
        let content: Vec<String> = [
            "; Z_HEIGHT: 0.2",
            "; FEATURE: Inner wall",
            "; LINE_WIDTH: 0.42",
            "G1 X10 Y12 E1.0",
            "G1 X14 Y12 E1.0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let idx = super::super::contact_region::build_index(&content, 0.4);
        let lines = vec![
            "G1 X10 Y12 E0.001".to_string(),
            "G1 X14 Y12 E0.001".to_string(),
        ];
        for (source, want_model) in [
            (PathSource::SupportIroning, false),
            (PathSource::SupportInterface, true),
            (PathSource::Fallback, true),
            (PathSource::Other, true),
        ] {
            let mut ir = swap_ir();
            ir.glue.contact_region_only = true;
            ir.glue.edge_lines = 0;
            ir.glue.edge_lift = 0.0;
            ir.prime.mode = "off".to_string();
            let block = PathBlock {
                lines: lines.clone(),
                edge: vec![super::super::edge_band::EdgeFact::default(); lines.len()],
                source: vec![source; lines.len()],
            };
            let mut sink = LineSink::default();
            let mut stats = crate::postproc::pass1::ProcessStats::default();
            let features = HashMap::new();
            emit_glue_block(
                &mut sink,
                &block,
                None,
                Some(&idx),
                &mut ir,
                0.4,
                0.2,
                "A1",
                &features,
                &mut stats,
                None,
            )
            .expect("emit_glue_block 失败");
            let zs: Vec<f64> = sink
                .lines
                .iter()
                .filter_map(|l| {
                    l.trim()
                        .strip_prefix("G1 Z")
                        .and_then(|v| v.parse::<f64>().ok())
                })
                .collect();
            let land = glue_nozzle_z(&ir, 0.2, PenZ::Landed);
            let model = glue_nozzle_z(&ir, 0.2, PenZ::Hop);
            if want_model {
                assert!(
                    zs.iter().any(|z| (z - model).abs() < 1e-6),
                    "source={source:?} 应保留模型档 {model}: {zs:?}"
                );
            } else {
                assert!(
                    zs.iter().any(|z| (z - land).abs() < 1e-6),
                    "Support ironing 应落回 Land {land}: {zs:?}"
                );
                assert!(
                    !zs.iter().any(|z| (z - model).abs() < 1e-6),
                    "Support ironing 不应发模型档 {model}: {zs:?}"
                );
            }
        }
    }

    #[test]
    fn split_block_keeps_sources_aligned() {
        let block = PathBlock {
            lines: vec![
                "G1 X0 Y0 E1".to_string(),
                ";ZJUMP_START".to_string(),
                "G1 X5 Y0 E1".to_string(),
            ],
            edge: vec![Default::default(); 3],
            source: vec![
                PathSource::SupportIroning,
                PathSource::Other,
                PathSource::SupportInterface,
            ],
        };
        let segs = split_block_by_zjump(&block);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].source, vec![PathSource::SupportIroning]);
        assert_eq!(segs[1].source, vec![PathSource::SupportInterface]);
        for seg in &segs {
            assert_eq!(seg.lines.len(), seg.edge.len());
            assert_eq!(seg.lines.len(), seg.source.len());
        }
    }

    #[test]
    fn small_area_dwell_stays_at_low_point() {
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X3 Y0 E1.0".to_string()];
        let block = PathBlock::unchanged(&iface);
        let mut lines = iface.clone();
        let mut facts = test_facts(&iface, &block);
        let mut sink = LineSink { lines: Vec::new() };
        let ir = test_ir();
        let heights = test_heights(&ir);
        let params = test_params(&ir);
        let mut pen =
            PenController::new(PenState::Landed(GlueTarget::Land), heights.land_z, heights);
        write_glue_lines(
            &mut sink,
            &mut lines,
            &mut facts,
            &ir,
            0,
            &params,
            &mut pen,
            Some(100),
            None,
            0.0,
            0.0,
        )
        .expect("write_glue_lines 失败");
        let out = sink.lines;
        let g4 = out
            .iter()
            .position(|l| l.starts_with("G4 P100"))
            .expect("100ms 停留应输出 G4");
        assert!(out[g4].contains("小面积低位停留 0.10s"));
        assert!(
            out[g4 - 1].starts_with("G1 X") && !out[g4 - 1].contains(" Z"),
            "G4 应在最后一条低位涂胶之后、抬笔之前: {out:?}"
        );
        assert!(out[g4 + 1..].iter().all(|l| !l.contains("小面积低位停留")));
        assert!(
            !emit(&iface).iter().any(|l| l.starts_with("G4 P")),
            "dwell_ms=None 时不输出 G4"
        );
    }

    #[test]
    fn descend_and_lift_speeds_are_independent() {
        let mut ir = test_ir();
        ir.toolhead.max_speed = 3000.0; /* 50 mm/s */
        ir.wiping.small_feature_factor = 1.0;
        ir.glue.z_descend_speed = 30.0; /* F1800 */
        ir.glue.z_lift_speed = 80.0; /* F4800 */
        let heights = test_heights(&ir);
        let mut pen = PenController::new(PenState::Travel, heights.travel_z, heights);
        let mut sink = LineSink::default();
        /* 从空驶高度下降到涂胶高度：下降用 descend，随后恢复涂胶 F */
        reach_for_glue(&mut sink, &mut pen, GlueTarget::Land, &ir);
        assert_eq!(
            sink.lines,
            vec![
                "G1 F1800.0".to_string(),
                format!("G1 Z{}", format_z(heights.land_z)),
                "G1 F3000.0".to_string(),
            ]
        );
        /* 从低位抬到中间档：向上用 lift，随后恢复涂胶 F */
        sink.lines.clear();
        reach_for_glue(&mut sink, &mut pen, GlueTarget::Middle, &ir);
        assert_eq!(
            sink.lines,
            vec![
                "G1 F4800.0".to_string(),
                format!("G1 Z{}", format_z(heights.middle_z)),
                "G1 F3000.0".to_string(),
            ]
        );
        /* 0 = 跟随涂胶速度，不重复发 F */
        ir.glue.z_descend_speed = 0.0;
        let mut pen2 = PenController::new(PenState::Travel, heights.travel_z, heights);
        let mut sink2 = LineSink::default();
        reach_for_glue(&mut sink2, &mut pen2, GlueTarget::Land, &ir);
        assert_eq!(
            sink2.lines,
            vec![
                "G1 F3000.0".to_string(),
                format!("G1 Z{}", format_z(heights.land_z)),
            ]
        );
    }

    /// 连续多段路径：只拆真正与模型同层重叠的那一段，干净段原样保留，
    /// 子段继承 source/edge，E 按区间分摊后总和不变。
    #[test]
    fn local_split_keeps_continuous_clean_segments_and_preserves_total_e() {
        use crate::postproc::pass1::contact_region::build_index;
        let content: Vec<String> = [
            "; Z_HEIGHT: 0.4",
            "; LINE_WIDTH: 0.42",
            "; FEATURE: Support interface",
            "G1 X0 Y0 E1.0",
            "G1 X10 Y0 E1.0",
            "; FEATURE: Outer wall",
            "G1 X5 Y-1 E0.2",
            "G1 X5 Y1 E0.2",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let idx = build_index(&content, 0.4);
        let mut block = PathBlock::default();
        let src = PathSource::SupportInterface;
        for line in ["G1 X0 Y0", "G1 X4 Y0 E0.4", "G1 X6 Y0 E0.2"] {
            block.push_line(
                line.to_string(),
                crate::postproc::pass1::edge_band::EdgeFact::default(),
                src,
            );
        }
        let out = split_segments_for_local_heights(vec![block], Some(&idx), 0.4, 0.21);
        assert_eq!(out.len(), 1);
        /* 1 条空走 + 1 条干净段 + 第二段拆成 3 段 = 5 行 */
        assert_eq!(out[0].lines.len(), 5, "{:?}", out[0].lines);
        assert_eq!(out[0].lines[0], "G1 X0 Y0");
        assert_eq!(out[0].lines[1], "G1 X4 Y0 E0.4", "干净的整段原样保留");
        assert!(
            out[0].lines[2].starts_with("G1 X4.79"),
            "{:?}",
            out[0].lines
        );
        assert!(
            out[0].lines[3].starts_with("G1 X5.21"),
            "{:?}",
            out[0].lines
        );
        assert!(out[0].lines[4].starts_with("G1 X6"), "{:?}", out[0].lines);
        let e_sum: f64 = out[0].lines.iter().filter_map(|l| extract_e(l)).sum();
        assert!((e_sum - 0.6).abs() < 1e-6, "E 总和必须守恒: {e_sum}");
        assert!(out[0].source.iter().all(|s| *s == src));
        assert_eq!(out[0].source.len(), out[0].lines.len());
    }

    /// 小喷嘴稀疏化必须跨整块抽样：每段只有单条移动时逐段做会永远不触发。
    #[test]
    fn small_nozzle_sparse_thins_across_segments_in_a_block() {
        assert!(sparse_applies(0.2, 50.0), "0.2 喷嘴 + 50% 应启用");
        assert!(!sparse_applies(0.3, 50.0), "0.3 不是小喷嘴档位，不启用");
        assert!(!sparse_applies(0.0, 50.0), "喷嘴未识别不启用");
        assert!(!sparse_applies(-0.2, 50.0), "非法喷嘴不启用");
        assert!(!sparse_applies(0.2, 0.0), "比例 0 = 全部保留，不抽样");
        assert!(!sparse_applies(0.2, 100.0), "比例 100 = 全部保留，不抽样");
        assert!(!sparse_applies(0.2, 101.0), "超过 100 按全部保留");

        let mut iface = Vec::new();
        for i in 0..10 {
            if i > 0 {
                iface.push(";ZJUMP_START".to_string());
            }
            iface.push(format!("G1 X{} Y50 E.1", 20 + i * 10));
        }
        let block = PathBlock {
            lines: iface.clone(),
            edge: vec![Default::default(); iface.len()],
            source: vec![PathSource::SupportInterface; iface.len()],
        };

        let count_glue = |b: &PathBlock| b.lines.iter().filter(|l| line_is_glue(l.trim())).count();
        assert_eq!(
            count_glue(&thin_glue_moves(&block, 100.0)),
            10,
            "100 全部保留"
        );
        assert_eq!(
            count_glue(&thin_glue_moves(&block, 0.0)),
            10,
            "0 也等于全部保留"
        );
        assert_eq!(
            count_glue(&thin_glue_moves(&block, 50.0)),
            6,
            "50 每两条留一条 + 末条必留"
        );
        assert_eq!(count_glue(&thin_glue_moves(&block, 10.0)), 2, "10 只留首尾");
        let half = thin_glue_moves(&block, 50.0);
        assert_eq!(half.lines.len(), half.edge.len());
        assert_eq!(half.lines.len(), half.source.len());
        assert!(
            half.lines.iter().filter(|l| *l == ";ZJUMP_START").count() == 9,
            "标记行与非涂胶行原样保留"
        );

        fn emit_sparse(nozzle: f64, ratio: f64) -> (Vec<String>, f64) {
            let mut ir = swap_ir();
            ir.machine.nozzle_diameter = nozzle;
            ir.glue.sparse_ratio = ratio;
            ir.glue.pass_count = 1;
            let mut iface = Vec::new();
            for i in 0..10 {
                if i > 0 {
                    iface.push(";ZJUMP_START".to_string());
                }
                iface.push(format!("G1 X{} Y50 E.1", 20 + i * 10));
                iface.push(format!("G1 X{} Y52 E.1", 20 + i * 10));
            }
            let mut sink = LineSink { lines: Vec::new() };
            let mut stats = crate::postproc::pass1::ProcessStats::default();
            let features = HashMap::new();
            emit_glue_block(
                &mut sink,
                &PathBlock::unchanged(&iface),
                None,
                None,
                &mut ir,
                LAYER_Z,
                LAST_LAYER_Z,
                "A1",
                &features,
                &mut stats,
                None,
            )
            .expect("emit_glue_block 失败");
            (sink.lines, stats.glue_total_length)
        }

        let (out100, len100) = emit_sparse(0.2, 100.0);
        let (out50, len50) = emit_sparse(0.2, 50.0);
        let (out10, len10) = emit_sparse(0.2, 10.0);
        assert!(
            len100 > len50 && len50 > len10,
            "{len100} > {len50} > {len10}"
        );
        assert!(
            out10.len() < out50.len() && out50.len() < out100.len(),
            "改成 10 必须真的少涂：{} / {} / {}",
            out100.len(),
            out50.len(),
            out10.len()
        );
        assert!(!out10.is_empty(), "首尾必留，不能整块消失");

        let (out0, len0) = emit_sparse(0.2, 0.0);
        assert_eq!(out0, out100, "比例 0 与 100 输出一致");
        assert_eq!(len0, len100, "比例 0 与 100 总长一致");
        let (out03_10, len03_10) = emit_sparse(0.3, 10.0);
        let (out03_100, len03_100) = emit_sparse(0.3, 100.0);
        assert_eq!(out03_10, out03_100, "0.3 不是小喷嘴，任何比例都不稀疏");
        assert_eq!(len03_10, len03_100);
        assert_eq!(out03_10.len(), out100.len(), "0.3 输出与全保留一致");
    }
}
