//! **耗材用量事实**（报告「结论」里的总耗材）—— 只读统计，不参与任何变换。
//!
//! 总耗材 = 切片器在输入头部写的总耗材 + 本次后处理写进产物的 MKP 擦料塔挤出。
//!
//! - 切片器总耗材认 `; total filament weight [g] : 1.23`（多槽是逗号分隔的一串数，
//!   全部求和）；头部没有这一行 ⇒ `None`（不编 0）。
//! - MKP 擦料塔只认自己那几段成对标记（塔层 / 塔底 / 护套 / 斜肋），按与
//!   [`crate::postproc::prime_tower`] 相同的口径累计：带 X/Y 的正 E 才算塔身挤出，
//!   负 E（擦回抽）与纯 E（回填 / 退料）不算。
//! - 克数换算与切片器擦料塔同一条：`E_mm × 截面积 × 密度 / 1000`。

/// 线材截面积（mm²）：π × (1.75/2)²。
pub const FILAMENT_AREA_MM2: f64 = 2.4053;

/// 线材密度（g/cm³）。与切片器面板的口径一致：PETG/PLA 都按 1.24 估。
pub const FILAMENT_DENSITY_G_PER_CM3: f64 = 1.24;

/// 线材长度（E，mm）→ 克数（g）。
pub fn e_mm_to_grams(e_mm: f64) -> f64 {
    e_mm * FILAMENT_AREA_MM2 * FILAMENT_DENSITY_G_PER_CM3 / 1000.0
}

/// 输入 G-code 头部切片器写的总耗材（g，多槽求和）；读不到 ⇒ `None`。
pub fn input_total_grams(lines: &[String]) -> Option<f64> {
    const PREFIX: &str = "; total filament weight [g]";
    for raw in lines {
        let line = raw.trim();
        if line == "; HEADER_BLOCK_END" || line == "; CONFIG_BLOCK_START" {
            break;
        }
        let Some(rest) = line.strip_prefix(PREFIX) else {
            continue;
        };
        let rest = rest.trim_start();
        let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('='))?;
        let mut sum = 0.0_f64;
        let mut count = 0usize;
        for part in rest.split(',') {
            let value = part.trim().parse::<f64>().ok()?;
            if !value.is_finite() {
                return None;
            }
            sum += value;
            count += 1;
        }
        return (count > 0).then_some(sum);
    }
    None
}

/// MKP 擦料塔挤出的耗材（g）—— 扫描最终输出行里的塔区段。
pub fn mkp_tower_grams(lines: &[String]) -> f64 {
    let mut e_mm = 0.0_f64;
    let mut span: Option<&'static str> = None;
    for raw in lines {
        let line = raw.trim();
        if let Some(end) = span {
            if line == end {
                span = None;
                continue;
            }
            if let Some((has_xy, e)) = move_xy_e(line) {
                if has_xy && e > 0.0 {
                    e_mm += e;
                }
            }
            continue;
        }
        span = start_marker(line);
    }
    e_mm_to_grams(e_mm)
}

/// 塔区段起点（整行精确相等）→ 对应的终点标记。
fn start_marker(line: &str) -> Option<&'static str> {
    match line {
        ";Tower_Layer_Gcode" => Some(";Tower_Layer_Gcode Finished"),
        ";Tower_Base_Layer_Gcode" => Some(";Tower Base Layer Finished"),
        "; === Trapezoidal Sheath Start ===" => Some("; === Trapezoidal Sheath End ==="),
        "; === Diagonal Rib Start ===" => Some("; === Diagonal Rib End ==="),
        _ => None,
    }
}

/// 一条 `G1/G2/G3` 走线里的（是否带 X 或 Y，E 增量）。
///
/// 与 `parse_xyze` 不同：E 允许 `.10263` 这种无前导 0 的写法与负号（塔层模板里两者都有），
/// 否则模板生成的挤出会被漏掉。
fn move_xy_e(line: &str) -> Option<(bool, f64)> {
    let code = line.split(';').next()?.trim();
    let mut parts = code.split_whitespace();
    let cmd = parts.next()?;
    if !matches!(cmd, "G1" | "G2" | "G3") {
        return None;
    }
    let mut has_xy = false;
    let mut e = 0.0_f64;
    for part in parts {
        let (axis, value) = part.split_at(1);
        if !matches!(axis, "X" | "Y" | "Z" | "E") {
            continue;
        }
        let Ok(v) = value.parse::<f64>() else {
            continue;
        };
        match axis {
            "X" | "Y" => has_xy = true,
            "E" => e = v,
            _ => {}
        }
    }
    Some((has_xy, e))
}

/// 一次成功趟的耗材用量（报告归档 `detail.filament` 的来源）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilamentUsage {
    /// 输入 G-code 头部切片器总耗材（多槽求和，g）。
    pub slicer_grams: f64,
    /// 本次后处理 MKP 擦料塔挤出耗材（g）。
    pub tower_grams: f64,
    /// 两者之和（g）。
    pub total_grams: f64,
}

/// 从输入头 + 最终落盘行算一份用量；头部没有耗材行 ⇒ `None`。
pub fn compute(input_lines: &[String], output_lines: &[String]) -> Option<FilamentUsage> {
    let slicer_grams = input_total_grams(input_lines)?;
    let tower_grams = mkp_tower_grams(output_lines);
    Some(FilamentUsage {
        slicer_grams,
        tower_grams,
        total_grams: slicer_grams + tower_grams,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn header_single_and_multi_slot_are_summed() {
        assert_eq!(
            input_total_grams(&lines(&[
                "; HEADER_BLOCK_START",
                "; total filament weight [g] : 0.89",
                "; HEADER_BLOCK_END",
            ])),
            Some(0.89)
        );
        assert_eq!(
            input_total_grams(&lines(&[
                "; total filament weight [g] : 46.25,17.64,15.60",
                "; CONFIG_BLOCK_START",
            ])),
            Some(79.49)
        );
        assert_eq!(
            input_total_grams(&lines(&["; total filament weight [g] = 2.5"])),
            Some(2.5)
        );
    }

    #[test]
    fn missing_header_is_none_not_zero() {
        assert_eq!(
            input_total_grams(&lines(&["; HEADER_BLOCK_START", "; HEADER_BLOCK_END"])),
            None
        );
        assert_eq!(
            input_total_grams(&lines(&[
                "; CONFIG_BLOCK_START",
                "; total filament weight [g] : 9.9",
            ])),
            None
        );
    }

    #[test]
    fn tower_spans_count_only_positive_xy_extrusion() {
        let grams = mkp_tower_grams(&lines(&[
            "G1 X10.0 Y10.0 E50.0",
            ";Tower_Layer_Gcode",
            "G92 E0",
            "G1 E0.4",
            "G1 X20.0 Y20.0 E.10263",
            "G1 X30.0 E0.5",
            "G1 X10.0 Y10.0 E-0.21",
            "G1 X40.0 Y40.0 E0.25 ; comment",
            ";Tower_Layer_Gcode Finished",
            "G1 X99.0 Y99.0 E99.0",
            "; === Trapezoidal Sheath Start ===",
            "G1 X1.000 Y2.000 E1.00000",
            "; === Trapezoidal Sheath End ===",
            "; === Diagonal Rib Start ===",
            "G1 X3.000 Y4.000 E0.50000",
            "; === Diagonal Rib End ===",
        ]));
        let expect_e = 0.10263 + 0.5 + 0.25 + 1.0 + 0.5;
        assert!((grams - e_mm_to_grams(expect_e)).abs() < 1e-12);
    }

    #[test]
    fn no_tower_spans_is_zero() {
        assert_eq!(
            mkp_tower_grams(&lines(&["; FEATURE: Inner wall", "G1 X1.0 Y1.0 E9.0"])),
            0.0
        );
    }

    #[test]
    fn compute_adds_tower_to_slicer_total() {
        let usage = compute(
            &lines(&["; total filament weight [g] : 2.25", "; HEADER_BLOCK_END"]),
            &lines(&[
                ";Tower_Layer_Gcode",
                "G1 X1.000 Y1.000 E1.00000",
                ";Tower_Layer_Gcode Finished",
            ]),
        )
        .expect("头部有总耗材就该有一份用量");
        assert_eq!(usage.slicer_grams, 2.25);
        assert!((usage.tower_grams - e_mm_to_grams(1.0)).abs() < 1e-12);
        assert!((usage.total_grams - (2.25 + usage.tower_grams)).abs() < 1e-12);
        assert!(compute(&lines(&["; HEADER_BLOCK_END"]), &[]).is_none());
    }

    #[test]
    fn tower_layer_lines_with_leading_dot_e_are_counted() {
        // 真实塔层行没有前导 0（`E.10263`），这种写法同样要计入。
        assert_eq!(
            move_xy_e("G1 X36.547 Y36.547 E.10263"),
            Some((true, 0.10263))
        );
    }
}
