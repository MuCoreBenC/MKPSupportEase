//! 塔上润笔的准备垫：在十字塔某个象限格子里铺单向平行线。
//!
//! 几何范围复用第一层塔上润笔（小螺旋）的 4 象限边界；每层单向（水平/竖直交替），
//! 窗口最后两层用更小的线距加密。这里只生成局部坐标的原始行（E 为参考层高 0.2mm、
//! 参考喷嘴 0.4mm 下的口径），实际偏移与挤出倍率由调用方走 `OffsetMode::Tower`。

use crate::gcode::format_float;

use super::constants::LINE_WIDTH_MULTIPLIER;
use super::spiral::quadrant_bounds;

/// 普通准备层的线距（× 线宽）。
pub const PAD_SPACING_NORMAL_FACTOR: f64 = 1.5;
/// 最后两层加密准备层的线距（× 线宽）。
pub const PAD_SPACING_DENSE_FACTOR: f64 = 0.8;
/// 按蹭时笔尖相对塔顶再下压的深度（mm），确保笔尖压到准备垫上。
pub const TOWER_PRIME_PRESS_DEPTH: f64 = 0.1;
/// 参考喷嘴 / 参考层高下每毫米路径的耗材长度（mm/mm），与十字模板同口径。
const PAD_E_PER_MM_REF: f64 = 0.03216;
const REF_NOZZLE: f64 = 0.4;

fn fmt_e(v: f64) -> String {
    crate::gcode::format_e_value((v * 1e5).round() / 1e5)
}

/// 生成一个象限格子的准备垫路径（局部塔坐标）。
///
/// `horizontal` 为真时画水平平行线、否则竖直平行线；`dense` 为真时用加密线距。
/// 返回的第一行是无挤出的横移到起点，其后是蛇形连续的挤出移动。
pub fn generate_pad_lines(
    quadrant: usize,
    horizontal: bool,
    dense: bool,
    nozzle_diameter: f64,
) -> Vec<String> {
    if quadrant >= 4 || !(nozzle_diameter.is_finite() && nozzle_diameter > 0.0) {
        return Vec::new();
    }
    let b = quadrant_bounds()[quadrant];
    let line_width = nozzle_diameter * LINE_WIDTH_MULTIPLIER;
    let inset = line_width * 0.5;
    let (x0, y0, x1, y1) = (b[0] + inset, b[1] + inset, b[2] - inset, b[3] - inset);
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let factor = if dense {
        PAD_SPACING_DENSE_FACTOR
    } else {
        PAD_SPACING_NORMAL_FACTOR
    };
    let spacing = (line_width * factor).max(0.05);
    let e_per_mm = PAD_E_PER_MM_REF * (nozzle_diameter / REF_NOZZLE);

    let mut lines = Vec::new();
    if horizontal {
        let mut ys = Vec::new();
        let mut y = y0 + spacing * 0.5;
        while y <= y1 + 1e-9 {
            ys.push(y);
            y += spacing;
        }
        if ys.is_empty() {
            ys.push((y0 + y1) * 0.5);
        }
        let mut cur_x = x0;
        for (i, &yy) in ys.iter().enumerate() {
            if i == 0 {
                lines.push(format!(
                    "G1 X{} Y{}",
                    format_float(cur_x),
                    format_float(yy)
                ));
            } else {
                let dy = (yy - ys[i - 1]).abs();
                lines.push(format!(
                    "G1 X{} Y{} E{}",
                    format_float(cur_x),
                    format_float(yy),
                    fmt_e(e_per_mm * dy)
                ));
            }
            let target_x = if i % 2 == 0 { x1 } else { x0 };
            let dx = (target_x - cur_x).abs();
            lines.push(format!(
                "G1 X{} Y{} E{}",
                format_float(target_x),
                format_float(yy),
                fmt_e(e_per_mm * dx)
            ));
            cur_x = target_x;
        }
    } else {
        let mut xs = Vec::new();
        let mut x = x0 + spacing * 0.5;
        while x <= x1 + 1e-9 {
            xs.push(x);
            x += spacing;
        }
        if xs.is_empty() {
            xs.push((x0 + x1) * 0.5);
        }
        let mut cur_y = y0;
        for (i, &xx) in xs.iter().enumerate() {
            if i == 0 {
                lines.push(format!(
                    "G1 X{} Y{}",
                    format_float(xx),
                    format_float(cur_y)
                ));
            } else {
                let dx = (xx - xs[i - 1]).abs();
                lines.push(format!(
                    "G1 X{} Y{} E{}",
                    format_float(xx),
                    format_float(cur_y),
                    fmt_e(e_per_mm * dx)
                ));
            }
            let target_y = if i % 2 == 0 { y1 } else { y0 };
            let dy = (target_y - cur_y).abs();
            lines.push(format!(
                "G1 X{} Y{} E{}",
                format_float(xx),
                format_float(target_y),
                fmt_e(e_per_mm * dy)
            ));
            cur_y = target_y;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_xy(line: &str) -> (f64, f64) {
        let mut x = 0.0;
        let mut y = 0.0;
        for tok in line.split_whitespace() {
            if let Some(v) = tok.strip_prefix('X') {
                x = v.parse().unwrap();
            }
            if let Some(v) = tok.strip_prefix('Y') {
                y = v.parse().unwrap();
            }
        }
        (x, y)
    }

    #[test]
    fn pad_stays_inside_its_quadrant_and_has_extrusion() {
        let lines = generate_pad_lines(1, true, false, 0.4);
        assert!(lines.len() > 2);
        let b = quadrant_bounds()[1];
        assert!(lines[0].starts_with("G1 X") && !lines[0].contains(" E"));
        assert!(lines[1..].iter().all(|l| l.contains(" E")));
        for l in &lines {
            let (x, y) = parse_xy(l);
            assert!(x >= b[0] - 1e-9 && x <= b[2] + 1e-9, "x={x} 越出象限");
            assert!(y >= b[1] - 1e-9 && y <= b[3] + 1e-9, "y={y} 越出象限");
        }
    }

    #[test]
    fn dense_layer_has_smaller_spacing_more_lines() {
        let normal = generate_pad_lines(2, true, false, 0.4);
        let dense = generate_pad_lines(2, true, true, 0.4);
        assert!(dense.len() > normal.len(), "加密层应有更多线段");
    }

    #[test]
    fn vertical_orientation_is_the_transpose_of_horizontal() {
        let horizontal = generate_pad_lines(0, true, false, 0.4);
        let vertical = generate_pad_lines(0, false, false, 0.4);
        assert_eq!(horizontal.len(), vertical.len());
        let (hx0, hy0) = parse_xy(&horizontal[0]);
        let (hx1, hy1) = parse_xy(&horizontal[1]);
        assert!(
            (hy0 - hy1).abs() < 1e-6 && (hx0 - hx1).abs() > 1.0,
            "水平层第一条挤出应沿 X 方向"
        );
        let (vx0, vy0) = parse_xy(&vertical[0]);
        let (vx1, vy1) = parse_xy(&vertical[1]);
        assert!(
            (vx0 - vx1).abs() < 1e-6 && (vy0 - vy1).abs() > 1.0,
            "竖直层第一条挤出应沿 Y 方向"
        );
    }
}
