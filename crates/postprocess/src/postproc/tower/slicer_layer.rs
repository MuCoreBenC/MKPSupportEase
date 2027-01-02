//! 切片器式塔片（`wiping.tower_style = "slicer"`）：对照 Bambu Studio
//! `WipeTower::finish_layer_new` / `finish_block` / `finish_block_solid`。
//!
//! 每个材料块都画成闭合矩形（块内框 + 内部填充），填充不越界：
//! - `Sparse`：框内稀疏竖直格线，横移沿块上下边界走，形成 U 型往返；
//! - `DenseRamp`：框内水平 U/W 蛇形折返，每行带 `RAMP_F` 由 pass2 按 BBS 曲线提速；
//! - `Solid`：更密的 U/W 实心蛇形；
//! - `SlowSolid`（Contact / Contact_UP）：同实心，但用 20 mm/s 慢速（`SLOW_F`）。
//!
//! 外墙与斜肋单独出一份墙模板，供 pass2 在固定墙耗材活跃段发射。

use super::constants::LINE_WIDTH_MULTIPLIER;
use super::template::{
    LayerLine, REF_INNER_E_PER_MM, TEMPLATE_CENTER, TEMPLATE_OUTER_HALF, TEMPLATE_REF_NOZZLE,
    TemplateAnchor, coord,
};

const SPARSE_BRIDGING_MM: f64 = 10.0;
const DENSE_SPACING_FACTOR: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockFillStyle {
    Sparse,
    /// 活跃块普通层：水平连续 U/W 蛇形（1.5×线宽行距），普通塔体速度。
    SerpentineNormal,
    DenseRamp,
    Solid,
    SlowSolid,
}


fn fmt_e(v: f64) -> String {
    let s = format!("{v:.5}");
    if let Some(rest) = s.strip_prefix("0.") {
        format!(".{rest}")
    } else {
        s
    }
}

fn line(text: String) -> LayerLine {
    LayerLine {
        text,
        anchor: TemplateAnchor::None,
    }
}

pub(super) fn entry_point(rotation: u8) -> (f64, f64) {
    let outer = TEMPLATE_OUTER_HALF;
    let left = TEMPLATE_CENTER - outer;
    let right = TEMPLATE_CENTER + outer;
    let bottom = TEMPLATE_CENTER - outer;
    let top = TEMPLATE_CENTER + outer;
    match rotation % 4 {
        0 => (left, bottom),
        1 => (right, bottom),
        2 => (right, top),
        _ => (left, top),
    }
}

fn geometry(nozzle_diameter: f64) -> (f64, f64, f64, f64, f64, f64) {
    let nozzle = if nozzle_diameter.is_finite() && nozzle_diameter > 0.0 {
        nozzle_diameter
    } else {
        TEMPLATE_REF_NOZZLE
    };
    let scale = (nozzle / TEMPLATE_REF_NOZZLE).clamp(0.25, 4.0);
    let e_per_mm = REF_INNER_E_PER_MM * scale;
    let line_width = nozzle * LINE_WIDTH_MULTIPLIER;
    let outer = TEMPLATE_OUTER_HALF;
    let left = TEMPLATE_CENTER - outer;
    let right = TEMPLATE_CENTER + outer;
    let bottom = TEMPLATE_CENTER - outer;
    let top = TEMPLATE_CENTER + outer;
    (left, right, bottom, top, line_width, e_per_mm)
}

/// 材料块在塔框中的闭合矩形范围（局部坐标）：x 左右内缩一个线宽，y 按分带。
fn block_box(
    block_index: usize,
    block_count: usize,
    block_count_total: usize,
    left: f64,
    right: f64,
    bottom: f64,
    top: f64,
    line_width: f64,
) -> (f64, f64, f64, f64) {
    let _ = block_count;
    let total = block_count_total.max(1);
    let idx = block_index.min(total - 1);
    let separator = line_width * 2.0;
    let x_lo = left + line_width;
    let x_hi = right - line_width;
    let y_outer_lo = bottom + line_width;
    let y_outer_hi = top - line_width;
    let available = (y_outer_hi - y_outer_lo) - separator * (total - 1) as f64;
    let band_h = (available / total as f64).max(line_width * 0.8);
    let y_lo = y_outer_lo + idx as f64 * (band_h + separator);
    (x_lo, x_hi, y_lo, y_lo + band_h)
}

fn push_rect_border(
    lines: &mut Vec<LayerLine>,
    x_lo: f64,
    x_hi: f64,
    y_lo: f64,
    y_hi: f64,
    e_per_mm: f64,
    start_corner: usize,
) {
    let corners = [
        (x_lo, y_lo),
        (x_hi, y_lo),
        (x_hi, y_hi),
        (x_lo, y_hi),
    ];
    let e_w = (x_hi - x_lo).abs() * e_per_mm;
    let e_h = (y_hi - y_lo).abs() * e_per_mm;
    let e_edge = |from: usize, to: usize| -> f64 {
        let dx = (corners[from].0 - corners[to].0).abs();
        if dx > 1e-9 { e_w } else { e_h }
    };
    lines.push(line(format!(
        "G1 X{} Y{} F30000",
        coord(corners[start_corner].0),
        coord(corners[start_corner].1)
    )));
    for k in 0..4 {
        let from = (start_corner + k) % 4;
        let to = (start_corner + k + 1) % 4;
        lines.push(line(format!(
            "G1 X{} Y{} E{}",
            coord(corners[to].0),
            coord(corners[to].1),
            fmt_e(e_edge(from, to))
        )));
    }
}

fn push_serpentine_rows(
    lines: &mut Vec<LayerLine>,
    x_lo: f64,
    x_hi: f64,
    y_lo: f64,
    y_hi: f64,
    spacing_factor: f64,
    line_width: f64,
    e_per_mm: f64,
    x_from_left: bool,
    y_from_bottom: bool,
    ramp: bool,
) {
    let height = (y_hi - y_lo).abs().max(0.0);
    let target = (line_width * spacing_factor).max(0.05);
    let gaps = ((height / target).ceil() as usize).max(1);
    let spacing = height / gaps as f64;
    let mut ys: Vec<f64> = (0..=gaps)
        .map(|i| y_lo + spacing * i as f64)
        .collect();
    if !y_from_bottom {
        ys.reverse();
    }
    let first_x = if x_from_left { x_lo } else { x_hi };
    let other_x = if x_from_left { x_hi } else { x_lo };
    let e_row = (x_hi - x_lo).abs() * e_per_mm;
    lines.push(line(format!(
        "G1 X{} Y{} F30000",
        coord(first_x),
        coord(ys[0])
    )));
    let mut prev_y = ys[0];
    for (i, y) in ys.iter().copied().enumerate() {
        let start_x = if i % 2 == 0 { first_x } else { other_x };
        let end_x = if i % 2 == 0 { other_x } else { first_x };
        if i > 0 {
            let dy = (y - prev_y).abs();
            if dy > 1e-9 {
                lines.push(line(format!(
                    "G1 X{} Y{} E{}",
                    coord(start_x),
                    coord(y),
                    fmt_e(dy * e_per_mm)
                )));
            }
        }
        if ramp {
            lines.push(line(format!("RAMP_F {i}")));
        }
        lines.push(line(format!(
            "G1 X{} Y{} E{}",
            coord(end_x),
            coord(y),
            fmt_e(e_row)
        )));
        prev_y = y;
    }
}

fn push_sparse_grid(
    lines: &mut Vec<LayerLine>,
    x_lo: f64,
    x_hi: f64,
    y_lo: f64,
    y_hi: f64,
    line_width: f64,
    e_per_mm: f64,
    x_from_left: bool,
    y_from_bottom: bool,
) {
    let inset = line_width * 2.0;
    let left_x = x_lo + inset;
    let right_x = x_hi - inset;
    let span = (right_x - left_x).max(0.0);
    let n = 1 + (span / SPARSE_BRIDGING_MM).floor() as usize;
    let dx = span / n as f64;
    let mut xs: Vec<f64> = (0..=n).map(|i| left_x + dx * i as f64).collect();
    if !x_from_left {
        xs.reverse();
    }
    let start_y = if y_from_bottom { y_lo } else { y_hi };
    let end_y = if y_from_bottom { y_hi } else { y_lo };
    let e_line = (y_hi - y_lo).abs() * e_per_mm;
    lines.push(line(format!(
        "G1 X{} Y{} F30000",
        coord(xs[0]),
        coord(start_y)
    )));
    lines.push(line("G1 F9600".into()));
    for (j, x) in xs.iter().copied().enumerate() {
        let (from_y, to_y) = if j % 2 == 0 {
            (start_y, end_y)
        } else {
            (end_y, start_y)
        };
        if j > 0 {
            lines.push(line(format!("G1 X{} Y{}", coord(x), coord(from_y))));
        }
        lines.push(line(format!(
            "G1 X{} Y{} E{}",
            coord(x),
            coord(to_y),
            fmt_e(e_line)
        )));
    }
}

/// 生成一组材料块（每块都是闭合矩形 + 内部填充）。
pub(super) fn generate_plan(
    nozzle_diameter: f64,
    block_count: usize,
    rotation: u8,
    block_styles: &[BlockFillStyle],
) -> Vec<LayerLine> {
    let enabled = vec![true; block_styles.len().max(1)];
    generate_plan_subset(nozzle_diameter, block_count, rotation, block_styles, &enabled)
}

/// 只生成指定材料块子集；块分带仍按 `block_count` 计算，保证坐标不变。
pub(super) fn generate_plan_subset(
    nozzle_diameter: f64,
    block_count: usize,
    rotation: u8,
    block_styles: &[BlockFillStyle],
    enabled: &[bool],
) -> Vec<LayerLine> {
    let (left, right, bottom, top, line_width, e_per_mm) = geometry(nozzle_diameter);
    let total = block_count.max(1);
    let rotation = rotation % 4;
    let start = entry_point(rotation);
    let x_from_left = rotation == 0 || rotation == 3;
    let y_from_bottom = rotation == 0 || rotation == 1;

    let mut lines = Vec::new();
    lines.push(line(";Tower_Layer_Gcode".into()));
    lines.push(line(format!("G1 X{} Y{}", coord(start.0), coord(start.1))));
    lines.push(line("NOZZLE_HEIGHT_ADJUST".into()));
    lines.push(line("EXTRUDER_REFILL".into()));

    for (idx, style) in block_styles.iter().copied().enumerate().take(total) {
        if !enabled.get(idx).copied().unwrap_or(true) {
            continue;
        }
        let (x_lo, x_hi, y_lo, y_hi) = block_box(
            idx,
            block_styles.len(),
            total,
            left,
            right,
            bottom,
            top,
            line_width,
        );
        let start_corner = rotation as usize;
        let mut block = Vec::new();
        match style {
            BlockFillStyle::SlowSolid => block.push(line("SLOW_F".into())),
            _ => block.push(line("G1 F9600".into())),
        }
        push_rect_border(
            &mut block,
            x_lo,
            x_hi,
            y_lo,
            y_hi,
            e_per_mm,
            start_corner,
        );
        if matches!(style, BlockFillStyle::Sparse) {
            push_sparse_grid(
                &mut block,
                x_lo,
                x_hi,
                y_lo,
                y_hi,
                line_width,
                e_per_mm,
                x_from_left,
                y_from_bottom,
            );
        } else {
            let spacing_factor = match style {
                BlockFillStyle::DenseRamp | BlockFillStyle::SerpentineNormal => {
                    DENSE_SPACING_FACTOR
                }
                _ => 1.0,
            };
            let ramp = style == BlockFillStyle::DenseRamp;
            push_serpentine_rows(
                &mut block,
                x_lo,
                x_hi,
                y_lo,
                y_hi,
                spacing_factor,
                line_width,
                e_per_mm,
                x_from_left,
                y_from_bottom,
                ramp,
            );
        }
        // 块之间保速：下一块开头的速度档会重设，这里直接接续。
        lines.extend(block);
    }

    lines.push(line("G92 E0".into()));
    lines.push(line("G1 E-.21 F5400".into()));
    lines.push(line("G1 F9600".into()));
    lines.push(line("EXTRUDER_RETRACT".into()));
    lines.push(line(";Tower_Layer_Gcode Finished".into()));
    lines
}

/// 只生成整塔外墙（4 边），给墙/斜肋固定耗材单独发射。
pub(super) fn generate_wall(nozzle_diameter: f64, rotation: u8) -> Vec<LayerLine> {
    let (left, right, bottom, top, _line_width, e_per_mm) = geometry(nozzle_diameter);
    let rotation = rotation % 4;
    let start = entry_point(rotation);
    let corners = [
        (left, bottom),
        (right, bottom),
        (right, top),
        (left, top),
    ];
    let e_outer = (right - left).abs() * e_per_mm;
    let mut lines = Vec::new();
    lines.push(line(";Tower_Layer_Gcode".into()));
    lines.push(line(format!("G1 X{} Y{}", coord(start.0), coord(start.1))));
    lines.push(line("NOZZLE_HEIGHT_ADJUST".into()));
    lines.push(line("EXTRUDER_REFILL".into()));
    lines.push(line("G1 F9600".into()));
    for k in 0..4 {
        let next = corners[(rotation as usize + k + 1) % 4];
        lines.push(line(format!(
            "G1 X{} Y{} E{}",
            coord(next.0),
            coord(next.1),
            fmt_e(e_outer)
        )));
    }
    lines.push(line("G92 E0".into()));
    lines.push(line("G1 E-.21 F5400".into()));
    lines.push(line("G1 F9600".into()));
    lines.push(line("EXTRUDER_RETRACT".into()));
    lines.push(line(";Tower_Layer_Gcode Finished".into()));
    lines
}

/// 兼容旧调用：单块计划，密打/稀疏二选一（测试与旧缓存路径用）。
pub(super) fn generate(
    nozzle_diameter: f64,
    dense: bool,
    block_index: usize,
    block_count: usize,
    rotation: u8,
) -> Vec<LayerLine> {
    let total = block_count.max(1);
    let idx = block_index.min(total - 1);
    let style = if dense {
        BlockFillStyle::DenseRamp
    } else {
        BlockFillStyle::Sparse
    };
    if total == 1 {
        return generate_plan(nozzle_diameter, 1, rotation, &[style]);
    }
    {
        // 旧单块接口：只画目标块，但布局仍按 total 分带。
        let (left, right, bottom, top, line_width, e_per_mm) = geometry(nozzle_diameter);
        let (x_lo, x_hi, y_lo, y_hi) = block_box(
            idx,
            total,
            total,
            left,
            right,
            bottom,
            top,
            line_width,
        );
        let mut out = Vec::new();
        out.push(line(";Tower_Layer_Gcode".into()));
        let rot = rotation % 4;
        let start = entry_point(rot);
        out.push(line(format!("G1 X{} Y{}", coord(start.0), coord(start.1))));
        out.push(line("NOZZLE_HEIGHT_ADJUST".into()));
        out.push(line("EXTRUDER_REFILL".into()));
        out.push(line("G1 F9600".into()));
        push_rect_border(
            &mut out,
            x_lo,
            x_hi,
            y_lo,
            y_hi,
            e_per_mm,
            rot as usize,
        );
        if dense {
            push_serpentine_rows(
                &mut out,
                x_lo,
                x_hi,
                y_lo,
                y_hi,
                DENSE_SPACING_FACTOR,
                line_width,
                e_per_mm,
                rot == 0 || rot == 3,
                rot == 0 || rot == 1,
                true,
            );
        } else {
            // 旧单块接口保持稀疏；活跃块普通层由 pass2 走 SerpentineNormal。
            push_sparse_grid(
                &mut out,
                x_lo,
                x_hi,
                y_lo,
                y_hi,
                line_width,
                e_per_mm,
                rot == 0 || rot == 3,
                rot == 0 || rot == 1,
            );
        }
        out.push(line("G92 E0".into()));
        out.push(line("G1 E-.21 F5400".into()));
        out.push(line("G1 F9600".into()));
        out.push(line("EXTRUDER_RETRACT".into()));
        out.push(line(";Tower_Layer_Gcode Finished".into()));
        return out;
    }
}
