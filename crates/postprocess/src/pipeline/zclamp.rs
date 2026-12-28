//! 涂胶 Z 下限保护（2026-12-24）。
//!
//! 只在**涂胶相关块**里生效：
//!   · pass1 正常涂胶块：`;MKP_BEGIN paint` 到 `;MKP_END paint`；
//!   · 热床预涂胶块：`;===== pre-print bed glue …` 到 `… end …`；
//!   · 校准块的涂胶段：从 `; XY/ZOffset/LShape Repetition Calibration` 起，到
//!     `;Toolhead Unmounted` 止；其中 `;Mounting/Unmounting Toolhead` 到
//!     `;Toolhead Mounted/Unmounted` 之间的换笔自定义 G-code 跳过。
//!
//! **不碰切片器原本的模型打印行，也不碰普通生成行** —— 作者明确要求：
//! 「不要影响正常打印，只在涂胶的时候检测，打印的不要影响到」。
//!
//! 规则：涂胶段里目标 Z < 0.1mm（含偏移计算后落到负数）一律钳制到 **0.1mm**，
//! 并统计钳制行数、钳制前最低 Z、被钳制的原始 Z 取值列表，供日志与报告展示。

use crate::gcode::format_float;
use crate::pipeline::origin::OutLines;

/// 涂胶 Z 的最低允许值（mm）。
pub const Z_FLOOR_MM: f64 = 0.1;

/// 涂胶 Z 下限钳制的统计事实（报告页 `detail.zClamp`）。
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZClampFacts {
    /// 下限值（mm，恒为 0.1）。
    pub floor_mm: f64,
    /// 被钳制的行数（0 = 未触发）。
    pub clamped_lines: usize,
    /// 被钳制行里的最低原始 Z（mm）；没有触发为 `None`。
    pub lowest_before_mm: Option<f64>,
    /// 钳制后最低 Z（mm）；没有触发为 `None`。
    pub lowest_after_mm: Option<f64>,
    /// 被钳制过的不同原始 Z 值（升序、去重、最多保留 24 个）。
    pub values_before_mm: Vec<f64>,
}

impl ZClampFacts {
    fn empty() -> Self {
        Self {
            floor_mm: Z_FLOOR_MM,
            ..Default::default()
        }
    }
}

/// 对最终行序列做涂胶 Z 下限钳制，返回新行序列与统计。
pub(crate) fn apply_z_floor(out: OutLines) -> (OutLines, ZClampFacts) {
    let (mut lines, meta) = out.into_parts();
    let mut facts = ZClampFacts::empty();
    let mut seen: Vec<f64> = Vec::new();
    let mut in_paint = false;
    let mut in_bed_glue = false;
    let mut in_calib = false;
    let mut in_swap_gcode = false;

    for (line, _tag) in lines.iter_mut().zip(meta.iter()) {
        let trimmed = line.trim_start();
        if trimmed.starts_with(";MKP_BEGIN paint") {
            in_paint = true;
            continue;
        }
        if trimmed.starts_with(";MKP_END paint") {
            in_paint = false;
            continue;
        }
        if trimmed.starts_with(";===== pre-print bed glue ===") {
            in_bed_glue = true;
            continue;
        }
        if trimmed.starts_with(";===== pre-print bed glue end") {
            in_bed_glue = false;
            continue;
        }
        if trimmed == "; XY Offset Calibration"
            || trimmed == "; ZOffset Calibration"
            || trimmed == "; LShape Repetition Calibration"
        {
            in_calib = true;
            in_swap_gcode = false;
            continue;
        }
        if trimmed.starts_with(";Mounting Toolhead") || trimmed.starts_with(";Unmounting Toolhead")
        {
            // 换笔自定义 G-code 段（可能含特殊 Z 指令）：不钳制
            in_swap_gcode = true;
            continue;
        }
        if trimmed.starts_with(";Toolhead Mounted") {
            in_swap_gcode = false;
            continue;
        }
        if trimmed.starts_with(";Toolhead Unmounted") {
            in_swap_gcode = false;
            in_calib = false;
            continue;
        }
        /* 只处理涂胶块与校准涂胶段；切片器模型打印行、普通生成行一律不碰。 */
        let eligible = in_paint || in_bed_glue || (in_calib && !in_swap_gcode);
        if !eligible {
            continue;
        }
        let Some((rewritten, old_z)) = clamp_motion_z(line, Z_FLOOR_MM) else {
            continue;
        };
        *line = rewritten;
        facts.clamped_lines += 1;
        facts.lowest_before_mm = Some(match facts.lowest_before_mm {
            Some(cur) => cur.min(old_z),
            None => old_z,
        });
        facts.lowest_after_mm = Some(Z_FLOOR_MM);
        let rounded = round3(old_z);
        if !seen.iter().any(|v| (v - rounded).abs() < 1e-9) && seen.len() < 24 {
            seen.push(rounded);
        }
    }

    seen.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    facts.values_before_mm = seen;

    if facts.clamped_lines > 0 {
        tracing::warn!(
            floor_mm = facts.floor_mm,
            clamped_lines = facts.clamped_lines,
            lowest_before_mm = ?facts.lowest_before_mm,
            values_before_mm = ?facts.values_before_mm,
            "涂胶 Z 低于 0.1mm 下限，已钳制到 0.1mm"
        );
    } else {
        tracing::debug!(floor_mm = Z_FLOOR_MM, "涂胶 Z 下限检查：未触发");
    }

    (OutLines::from_parts(lines, meta), facts)
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// 若这一行是 G0/G1/G2/G3 运动且 Z 目标 < floor，返回（改写后的行, 原 Z）。
fn clamp_motion_z(line: &str, floor: f64) -> Option<(String, f64)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with(';') {
        return None;
    }
    let cmd = trimmed.split_whitespace().next()?;
    if !matches!(cmd, "G0" | "G1" | "G2" | "G3") {
        return None;
    }
    let z_vals = z_values_in_motion(line);
    if z_vals.is_empty() {
        return None;
    }
    let lowest = z_vals.iter().copied().fold(f64::INFINITY, f64::min);
    if !lowest.is_finite() || lowest >= floor - 1e-9 {
        return None;
    }
    let rewritten = rewrite_motion_z(line, floor)?;
    Some((rewritten, lowest))
}

/// 提取指令部分（分号注释之前）所有数值型 Z 坐标。
fn z_values_in_motion(line: &str) -> Vec<f64> {
    let cmd_end = line.find(';').unwrap_or(line.len());
    let bytes = &line.as_bytes()[..cmd_end];
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'Z' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            let start = i + 1;
            let end = z_number_end(bytes, start);
            if end > start
                && let Ok(s) = std::str::from_utf8(&bytes[start..end])
                && let Ok(v) = s.parse::<f64>()
            {
                out.push(v);
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// 把指令部分里数值 < floor 的 Z 坐标改写为 floor；没有可改写的返回 None。
fn rewrite_motion_z(line: &str, floor: f64) -> Option<String> {
    let cmd_end = line.find(';').unwrap_or(line.len());
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len() + 8);
    let mut last = 0usize;
    let mut changed = false;
    let mut i = 0usize;
    let replacement = format_float(floor);
    while i < cmd_end {
        if bytes[i] == b'Z' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            let start = i + 1;
            let end = z_number_end(bytes, start);
            if end > start
                && let Ok(s) = std::str::from_utf8(&bytes[start..end])
                && let Ok(v) = s.parse::<f64>()
                && v.is_finite()
                && v < floor - 1e-9
            {
                out.push_str(&line[last..i]);
                out.push('Z');
                out.push_str(&replacement);
                last = end;
                changed = true;
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    if !changed {
        return None;
    }
    out.push_str(&line[last..]);
    Some(out)
}

/// Z 数值 token 的结束位置（可选负号、数字、可选小数）。至少有一位数字才返回 > start。
fn z_number_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    if i < bytes.len() && bytes[i] == b'-' {
        i += 1;
    }
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - digits_start;
    if i < bytes.len() && bytes[i] == b'.' {
        let dot = i;
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            /* `Z1.` 这种：小数部分为空，不把点算进去 */
            i = dot;
        } else {
            digits += i - frac_start;
        }
    }
    if digits == 0 { start } else { i }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::origin::{LineMeta, OutLines};

    fn out(lines: Vec<&str>, metas: Vec<LineMeta>) -> OutLines {
        OutLines::from_parts(lines.into_iter().map(str::to_string).collect(), metas)
    }

    #[test]
    fn clamps_calibration_glue_z_but_not_normal_print_or_swap_gcode() {
        let input = out(
            vec![
                "G1 Z0.3",
                "G1 Z-0.5 F1800",
                "; ZOffset Calibration",
                "G1 Z10.2",
                ";Mounting Toolhead",
                "G1 Z-1.0 ; custom mount gcode",
                ";Toolhead Mounted",
                "G1 Z0.4",
                "G1 Z0.0",
                "G1 X10 Y10 Z-0.8 E0.1",
                ";Unmounting Toolhead",
                "G1 Z-1.2 ; custom unmount gcode",
                ";Toolhead Unmounted",
                "G1 Z-0.3 ; tail outside calibration",
                "; comment Z-5",
            ],
            vec![
                LineMeta::Slicer,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
                LineMeta::Generated,
            ],
        );
        let (after, facts) = apply_z_floor(input);
        let lines = after.into_lines();
        assert_eq!(lines[0], "G1 Z0.3", "普通打印行不许动");
        assert_eq!(lines[1], "G1 Z-0.5 F1800", "普通生成行（非涂胶块）不许动");
        assert_eq!(lines[3], "G1 Z10.2");
        assert_eq!(
            lines[5], "G1 Z-1.0 ; custom mount gcode",
            "换笔自定义 gcode 不钳制"
        );
        assert_eq!(lines[7], "G1 Z0.4");
        assert_eq!(lines[8], "G1 Z0.1");
        assert_eq!(lines[9], "G1 X10 Y10 Z0.1 E0.1");
        assert_eq!(lines[11], "G1 Z-1.2 ; custom unmount gcode");
        assert_eq!(lines[13], "G1 Z-0.3 ; tail outside calibration");
        assert_eq!(lines[14], "; comment Z-5");
        assert_eq!(facts.floor_mm, 0.1);
        assert_eq!(facts.clamped_lines, 2);
        assert_eq!(facts.lowest_before_mm, Some(-0.8));
        assert_eq!(facts.lowest_after_mm, Some(0.1));
        assert_eq!(facts.values_before_mm, vec![-0.8, 0.0]);
    }

    #[test]
    fn clamps_bed_glue_and_paint_blocks_only() {
        let input = out(
            vec![
                "G1 Z-0.2",
                ";MKP_BEGIN paint ev=1 z=0.4",
                "G1 X1 Y1 Z-0.2 E0.1",
                ";MKP_END paint",
                ";===== pre-print bed glue =================",
                "G1 Z-0.3",
                ";===== pre-print bed glue end ============",
                "G1 Z-0.4",
            ],
            vec![LineMeta::Slicer; 8],
        );
        let (after, facts) = apply_z_floor(input);
        let lines = after.into_lines();
        assert_eq!(lines[0], "G1 Z-0.2", "普通模型打印行不许动");
        assert_eq!(lines[2], "G1 X1 Y1 Z0.1 E0.1", "普通涂胶块要钳制");
        assert_eq!(lines[5], "G1 Z0.1", "热床预涂胶块要钳制");
        assert_eq!(lines[7], "G1 Z-0.4", "块外打印行不许动");
        assert_eq!(facts.clamped_lines, 2);
        assert_eq!(facts.lowest_before_mm, Some(-0.3));
    }

    #[test]
    fn zero_or_integer_z_forms_are_rewritten() {
        assert_eq!(
            rewrite_motion_z("G1 Z-1 F600", 0.1).as_deref(),
            Some("G1 Z0.1 F600")
        );
        assert_eq!(
            rewrite_motion_z("G2 X10 Y10 Z-0.05 I1 J1 E.1", 0.1).as_deref(),
            Some("G2 X10 Y10 Z0.1 I1 J1 E.1")
        );
        assert_eq!(rewrite_motion_z("G1 X10 E.1", 0.1), None);
    }
}
