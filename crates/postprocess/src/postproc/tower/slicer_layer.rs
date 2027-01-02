//! 切片器式塔片（`wiping.tower_style = "slicer"`）：参照 Bambu Studio
//! `WipeTower::finish_layer_new` 的外圈加直线填充几何，套在现有 20×20 塔框内。
//!
//! 与十字模板共用同一套模板行协议（占位符、`G1 F9600`/`G1 F9600C`、固定小回抽与
//! 补回行等），让 pass2 的速度、体积流量上限、层高与倍率缩放继续生效；
//! 本模板没有十字辐条坐标、没有 `;START_HERE`，尾部只做收抽与抬升。

use super::template::{
    LayerLine, REF_INNER_E_PER_MM, TEMPLATE_CENTER, TEMPLATE_OUTER_HALF, TEMPLATE_REF_GAP,
    TEMPLATE_REF_NOZZLE, TemplateAnchor, coord,
};

/// BBS `finish_layer_new` 非实心层的填充线距倍率（`sparse_factor`）。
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

/// 生成一份切片器式塔片模板行。
pub(super) fn generate(nozzle_diameter: f64) -> Vec<LayerLine> {
    let nozzle = if nozzle_diameter.is_finite() && nozzle_diameter > 0.0 {
        nozzle_diameter
    } else {
        TEMPLATE_REF_NOZZLE
    };
    let scale = (nozzle / TEMPLATE_REF_NOZZLE).clamp(0.25, 4.0);
    let gap = TEMPLATE_REF_GAP * scale;
    let e_per_mm = REF_INNER_E_PER_MM * scale;

    let cx = TEMPLATE_CENTER;
    let cy = TEMPLATE_CENTER;
    let outer = TEMPLATE_OUTER_HALF;
    let left = cx - outer;
    let right = cx + outer;
    let bottom = cy - outer;
    let top = cy + outer;

    // 外圈方框：起点左下角，逆时针一圈。
    let outer_side = 2.0 * outer;
    let e_outer = outer_side * e_per_mm;

    // 填充区：外圈向内缩一条线宽，再向内再缩一条线宽作为第一条扫描线的中心。
    let fill_left = left + gap;
    let fill_right = right - gap;
    let fill_bottom = bottom + gap;
    let fill_top = top - gap;
    let fill_width = fill_right - fill_left;
    let fill_height = fill_top - fill_bottom;

    // 与 BBS solid_infill 的扫描线分配同口径：行数按 fill_height / (线距×sparse_factor) 取整，
    // 首行从填充区下边界向内一条线宽起，最后一行落在填充区上边界。
    let rows = ((fill_height / (gap * FILL_SPARSE_FACTOR)).floor() as i64).max(1);
    let y_first = fill_bottom + gap;
    let row_spacing = if rows > 1 {
        (fill_top - y_first) / ((rows - 1) as f64)
    } else {
        0.0
    };

    let mut lines: Vec<LayerLine> = Vec::new();
    lines.push(line(";Tower_Layer_Gcode".into()));
    lines.push(line("EXTRUDER_REFILL".into()));
    lines.push(line(format!("G1 X{} Y{}", coord(left), coord(bottom))));
    lines.push(line("NOZZLE_HEIGHT_ADJUST".into()));
    lines.push(line("G1 F9600".into()));

    // 外圈四条边。
    lines.push(line(format!(
        "G1 X{} Y{} E{}",
        coord(right),
        coord(bottom),
        fmt_e(e_outer)
    )));
    lines.push(line(format!(
        "G1 X{} Y{} E{}",
        coord(right),
        coord(top),
        fmt_e(e_outer)
    )));
    lines.push(line(format!(
        "G1 X{} Y{} E{}",
        coord(left),
        coord(top),
        fmt_e(e_outer)
    )));
    lines.push(line(format!(
        "G1 X{} Y{} E{}",
        coord(left),
        coord(bottom),
        fmt_e(e_outer)
    )));

    // 从外圈左下角空走到填充起点，再切回打印速度。
    lines.push(line(format!(
        "G1 X{} Y{} F30000",
        coord(fill_left),
        coord(y_first)
    )));
    lines.push(line("G1 F9600".into()));

    let e_row = fill_width * e_per_mm;
    let mut prev_y = y_first;
    for i in 0..rows {
        let y = y_first + row_spacing * (i as f64);
        let side_x = if i % 2 == 0 { fill_left } else { fill_right };
        let other_x = if i % 2 == 0 { fill_right } else { fill_left };
        if i > 0 {
            let dy = y - prev_y;
            if dy > 1e-9 {
                lines.push(line(format!(
                    "G1 X{} Y{} E{}",
                    coord(side_x),
                    coord(y),
                    fmt_e(dy * e_per_mm)
                )));
            }
        }
        lines.push(line(format!(
            "G1 X{} Y{} E{}",
            coord(other_x),
            coord(y),
            fmt_e(e_row)
        )));
        prev_y = y;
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
