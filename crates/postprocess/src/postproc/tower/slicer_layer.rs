//! 切片器式塔片（`wiping.tower_style = "slicer"`）：参照 Bambu Studio
//! `WipeTower::finish_layer_new` 的节能写法，套在现有 20×20 塔框内。
//!
//! 每层都有的只有外圈方框；填充按层角色区分：
//! - 普通层：少量竖直稀疏线（对齐 BBS 的 `CP EMPTY GRID`，间距约 10mm）；
//! - MKP 换笔前一层 / 换笔当层：在对应材料块内密打水平往返，恢复喷嘴压力。
//!
//! 多材料时填充区沿 Y 分成若干块（同类耗材共块、不同材料互不接触），
//! 每片只画当前活跃材料对应的那一块；外墙/斜肋仍绕整个 20×20 塔框。
//! 起笔点按层号 mod 4 在四个角轮换，避免接缝堆在同一点。

use super::constants::LINE_WIDTH_MULTIPLIER;
use super::template::{
    LayerLine, REF_INNER_E_PER_MM, TEMPLATE_CENTER, TEMPLATE_OUTER_HALF, TEMPLATE_REF_GAP,
    TEMPLATE_REF_NOZZLE, TemplateAnchor, coord,
};

/// BBS 稀疏层的竖直格线近似间距（mm）；格线数 = 2 + floor(宽度 / 该值)。
const SPARSE_BRIDGING_MM: f64 = 10.0;
/// BBS `finish_layer_new` 非实心/实心的扫描线间距倍率。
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

fn point(rotation: u8, left: f64, right: f64, bottom: f64, top: f64) -> (f64, f64) {
    // 0=左下、1=右下、2=右上、3=左上；按逆时针方向走外圈。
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
    let gap = TEMPLATE_REF_GAP * scale;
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

    // 填充区：外圈向内缩一条线宽；多材料块沿 Y 均分，块间留不粘连间隔。
    let fill_left = left + gap;
    let fill_right = right - gap;
    let inner_bottom = bottom + gap;
    let inner_top = top - gap;
    let separator = (line_width * 1.5).max(gap);
    let available = (inner_top - inner_bottom) - separator * (block_count - 1) as f64;
    let band_h = (available / block_count as f64).max(line_width * 0.8);
    let band_bottom = inner_bottom + block_index as f64 * (band_h + separator);
    let band_top = band_bottom + band_h;

    // 走线范围再向内缩一个 gap，避免与外圈/相邻材料块粘连。
    let path_bottom = band_bottom + gap;
    let path_top = band_top.max(path_bottom + gap * 0.5);
    let fill_width = (fill_right - fill_left).max(line_width);

    let outer_side = 2.0 * outer;
    let e_outer = outer_side * e_per_mm;

    let rotation = rotation % 4;
    let start = point(rotation, left, right, bottom, top);
    let corners = [(left, bottom), (right, bottom), (right, top), (left, top)];
    let x_from_left = rotation == 0 || rotation == 3;
    let y_from_bottom = rotation == 0 || rotation == 1;

    let mut lines: Vec<LayerLine> = Vec::new();
    lines.push(line(";Tower_Layer_Gcode".into()));
    lines.push(line("EXTRUDER_REFILL".into()));
    lines.push(line(format!("G1 X{} Y{}", coord(start.0), coord(start.1))));
    lines.push(line("NOZZLE_HEIGHT_ADJUST".into()));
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

    // 填充起点：左右按起笔侧，上下按起笔上下侧。
    let first_fill_x = if x_from_left { fill_left } else { fill_right };
    let first_fill_y = if y_from_bottom { path_bottom } else { path_top };
    lines.push(line(format!(
        "G1 X{} Y{} F30000",
        coord(first_fill_x),
        coord(first_fill_y)
    )));
    lines.push(line("G1 F9600".into()));

    if dense {
        // 换笔前一层/换笔当层：块内水平往返密打，恢复喷嘴压力。
        let rows = (((path_top - path_bottom) / (gap * FILL_SPARSE_FACTOR)).floor() as i64).max(1)
            as usize;
        let row_spacing = if rows > 1 {
            (path_top - path_bottom) / ((rows - 1) as f64)
        } else {
            0.0
        };
        let mut ys: Vec<f64> = (0..rows)
            .map(|i| path_bottom + row_spacing * (i as f64))
            .collect();
        if !y_from_bottom {
            ys.reverse();
        }
        let first_x = if x_from_left { fill_left } else { fill_right };
        let other_x = if x_from_left { fill_right } else { fill_left };
        let e_row = fill_width * e_per_mm;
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
            lines.push(line(format!(
                "G1 X{} Y{} E{}",
                coord(end_x),
                coord(y),
                fmt_e(e_row)
            )));
            prev_y = y;
        }
    } else {
        // 普通层：少量竖直稀疏线（与位置无关的固定 x 列，沿块内上下走）。
        let columns = 2 + (fill_width / SPARSE_BRIDGING_MM).floor() as usize;
        let mut xs: Vec<f64> = (0..columns)
            .map(|i| fill_left + fill_width * (i as f64) / ((columns - 1) as f64))
            .collect();
        if !x_from_left {
            xs.reverse();
        }
        let start_y = if y_from_bottom { path_bottom } else { path_top };
        let end_y = if y_from_bottom { path_top } else { path_bottom };
        let e_line = (path_top - path_bottom) * e_per_mm;
        let mut current_x = first_fill_x;
        let mut current_y = first_fill_y;
        for (i, x) in xs.iter().copied().enumerate() {
            let (line_start_y, line_end_y) = if i % 2 == 0 {
                (start_y, end_y)
            } else {
                (end_y, start_y)
            };
            if (x - current_x).abs() > 1e-9 || (line_start_y - current_y).abs() > 1e-9 {
                lines.push(line(format!("G1 X{} Y{}", coord(x), coord(line_start_y))));
            }
            lines.push(line(format!(
                "G1 X{} Y{} E{}",
                coord(x),
                coord(line_end_y),
                fmt_e(e_line)
            )));
            current_x = x;
            current_y = line_end_y;
        }
    }

    // 收抽与抬升：不留塔上擦嘴移动。
    lines.push(line("G92 E0".into()));
    lines.push(line("G1 E-.21 F5400".into()));
    lines.push(line("G1 F9600".into()));
    lines.push(line("EXTRUDER_RETRACT".into()));
    lines.push(line("G1 X28.7 Y29.76".into()));
    lines.push(line("TOWER_ZP_ST".into()));
    lines.push(line(";Tower_Layer_Gcode Finished".into()));
    lines
}
