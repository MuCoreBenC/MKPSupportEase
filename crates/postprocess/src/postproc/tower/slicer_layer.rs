//! 切片器式塔片（`wiping.tower_style = "slicer"`）：按 Bambu Studio
//! `WipeTower::finish_layer_new` / `WipeTowerWriter::rectangle_fill_box` 的
//! 贴边 U 型走线生成，套在现有 20×20 塔框内。
//!
//! - 普通层：外圈 + 少量竖直稀疏线；竖线两端贴到外圈上下边，横移连接贴着
//!   外圈上下边走，形成 BBS 那样的 U 型往返。
//! - MKP 换笔前一层/换笔当层：块内水平往返密打，水平线贴到外圈左右边，
//!   行间在左右边竖向挤出连接（BBS 的 U 型蛇形），用来恢复喷嘴压力。
//! - 多材料时填充区沿 Y 分成若干块（同类共块、不同材料互不接触）。
//! - 起笔点按层号 mod 4 在四角轮换。
//! - 换笔密打层每行带 `RAMP_F <i>` 速度档位标记，由 pass2 按 BBS
//!   `WipeSpeedMap` 写入提速后的 F 值。

use super::constants::LINE_WIDTH_MULTIPLIER;
use super::template::{
    LayerLine, REF_INNER_E_PER_MM, TEMPLATE_CENTER, TEMPLATE_OUTER_HALF, TEMPLATE_REF_NOZZLE,
    TemplateAnchor, coord,
};

/// BBS 稀疏层的竖直格线间距（mm）：线数 n = 1 + floor(跨度 / 10)，共 n+1 条。
const SPARSE_BRIDGING_MM: f64 = 10.0;
/// BBS 密打行距相对线宽的倍率（样本 0.5mm 线宽 → 0.75mm 行距）。
const FILL_SPARSE_FACTOR: f64 = 1.5;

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

/// 模板局部坐标的起笔角（0=左下、1=右下、2=右上、3=左上）。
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

/// 生成一份切片器式塔片模板行。
///
/// - `dense`：是否为换笔前一层/换笔当层的密打（恢复喷嘴压力）层；
/// - `block_index` / `block_count`：当前活跃材料块与总块数（1 块即单料）；
/// - `rotation`：每层起笔角轮换档（按层号 mod 4）。
pub(super) fn generate(
    nozzle_diameter: f64,
    dense: bool,
    block_index: usize,
    block_count: usize,
    rotation: u8,
) -> Vec<LayerLine> {
    let nozzle = if nozzle_diameter.is_finite() && nozzle_diameter > 0.0 {
        nozzle_diameter
    } else {
        TEMPLATE_REF_NOZZLE
    };
    let scale = (nozzle / TEMPLATE_REF_NOZZLE).clamp(0.25, 4.0);
    let e_per_mm = REF_INNER_E_PER_MM * scale;
    let line_width = nozzle * LINE_WIDTH_MULTIPLIER;

    let cx = TEMPLATE_CENTER;
    let cy = TEMPLATE_CENTER;
    let outer = TEMPLATE_OUTER_HALF;
    let left = cx - outer;
    let right = cx + outer;
    let bottom = cy - outer;
    let top = cy + outer;

    let block_count = block_count.max(1);
    let block_index = block_index.min(block_count - 1);

    // 多材料块沿 Y 分带：最外两块贴外圈上下边，块间留 >= 2 线宽的不粘连间隔。
    let separator = line_width * 2.0;
    let available = (top - bottom) - separator * (block_count - 1) as f64;
    let band_h = (available / block_count as f64).max(line_width);
    let band_bottom = bottom + block_index as f64 * (band_h + separator);
    let band_top = band_bottom + band_h;

    let outer_side = 2.0 * outer;
    let e_outer = outer_side * e_per_mm;

    let rotation = rotation % 4;
    let start = entry_point(rotation);
    let corners = [
        (left, bottom),
        (right, bottom),
        (right, top),
        (left, top),
    ];
    let x_from_left = rotation == 0 || rotation == 3;
    let y_from_bottom = rotation == 0 || rotation == 1;

    let mut lines: Vec<LayerLine> = Vec::new();
    lines.push(line(";Tower_Layer_Gcode".into()));
    // 先水平空驶到起笔角（调用方已把 Z 抬到安全高度），再降到本片打印高度。
    lines.push(line(format!("G1 X{} Y{}", coord(start.0), coord(start.1))));
    lines.push(line("NOZZLE_HEIGHT_ADJUST".into()));
    lines.push(line("EXTRUDER_REFILL".into()));
    lines.push(line("G1 F9600".into()));

    // 外圈四条边（从起笔角逆时针一圈）。
    for k in 0..4 {
        let next = corners[(rotation as usize + k + 1) % 4];
        lines.push(line(format!(
            "G1 X{} Y{} E{}",
            coord(next.0),
            coord(next.1),
            fmt_e(e_outer)
        )));
    }

    if dense {
        // 换笔前一层/换笔当层：贴左右外圈边的水平 U 型蛇形密打。
        let target_spacing = line_width * FILL_SPARSE_FACTOR;
        let gaps = (((band_top - band_bottom) / target_spacing).ceil() as usize).max(1);
        let spacing = (band_top - band_bottom) / gaps as f64;
        let mut ys: Vec<f64> = (0..=gaps)
            .map(|i| band_bottom + spacing * i as f64)
            .collect();
        if !y_from_bottom {
            ys.reverse();
        }
        let first_x = if x_from_left { left } else { right };
        let other_x = if x_from_left { right } else { left };
        let e_row = outer_side * e_per_mm;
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
            lines.push(line(format!("RAMP_F {i}")));
            lines.push(line(format!(
                "G1 X{} Y{} E{}",
                coord(end_x),
                coord(y),
                fmt_e(e_row)
            )));
            prev_y = y;
        }
    } else {
        // 普通层：BBS 稀疏竖直格线，竖线上下贴外圈边，横移贴边形成 U 型往返。
        let inset = line_width * 2.0;
        let left_x = left + inset;
        let right_x = right - inset;
        let span = (right_x - left_x).max(0.0);
        let n = 1 + (span / SPARSE_BRIDGING_MM).floor() as usize;
        let dx = span / n as f64;
        let mut xs: Vec<f64> = (0..=n).map(|i| left_x + dx * i as f64).collect();
        if !x_from_left {
            xs.reverse();
        }
        let y_lo = band_bottom;
        let y_hi = band_top;
        let start_y = if y_from_bottom { y_lo } else { y_hi };
        let end_y = if y_from_bottom { y_hi } else { y_lo };
        let e_line = (y_hi - y_lo) * e_per_mm;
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

    // 收抽：不再输出裸 TOWER_ZP_ST；离开/换层抬 Z 由 pass2 按 BBS 顺序负责。
    lines.push(line("G92 E0".into()));
    lines.push(line("G1 E-.21 F5400".into()));
    lines.push(line("G1 F9600".into()));
    lines.push(line("EXTRUDER_RETRACT".into()));
    lines.push(line(";Tower_Layer_Gcode Finished".into()));
    lines
}
