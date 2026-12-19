//! G2/G3 圆弧几何（接触区判定与裁剪共用）。
//!
//! 只放纯几何：解析（相对起点的 I/J、顺时针 G2 / 逆时针 G3、整圆与 P 圈数）、
//! 按参数取点、子弧输出（重算相对新起点的 I/J、E 按弧长比例）、弦采样。
//! 坐标格式化与 `g1_move` 同口径（`format_float` + 5 位小数 E）。

use crate::gcode::format_float;

/// 三角运算在 π 的整数倍处会留下 `-1e-16` 这类尾数，格式化后变成 `-0.0`；归零。
fn clean_zero(v: f64) -> f64 {
    if v.abs() < 1e-12 { 0.0 } else { v }
}

/// 一整段圆弧：圆心、起止点、带方向的扫角。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ArcPath {
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub center: (f64, f64),
    pub radius: f64,
    pub start_angle: f64,
    /// 扫角（radians）：G3 逆时针为正、G2 顺时针为负；整圆为 ±2π×圈数。
    pub sweep: f64,
    /// 弧长 = radius × |sweep|。
    pub len: f64,
}

impl ArcPath {
    /// 参数 `t ∈ [0,1]` 处的点（t 线性对应扫角，也就线性对应弧长）。
    pub(crate) fn point_at(&self, t: f64) -> (f64, f64) {
        let angle = self.start_angle + self.sweep * t;
        (
            clean_zero(self.center.0 + self.radius * angle.cos()),
            clean_zero(self.center.1 + self.radius * angle.sin()),
        )
    }

    /// 切出参数区间 `[t0, t1]` 的子弧（端点按精确角度取）。
    pub(crate) fn sub_arc(&self, t0: f64, t1: f64) -> ArcPath {
        ArcPath {
            start: self.point_at(t0),
            end: self.point_at(t1),
            center: self.center,
            radius: self.radius,
            start_angle: self.start_angle + self.sweep * t0,
            sweep: self.sweep * (t1 - t0),
            len: self.len * (t1 - t0),
        }
    }

    /// 子弧的 G-code 行：重算相对新起点的 I/J，E 按弧长比例分摊。
    pub(crate) fn sub_move_line(&self, t0: f64, t1: f64, e: f64, clockwise: bool) -> String {
        let sub = self.sub_arc(t0, t1);
        let i = self.center.0 - sub.start.0;
        let j = self.center.1 - sub.start.1;
        let code = if clockwise { "G2" } else { "G3" };
        format!(
            "{code} X{} Y{} I{} J{} E{:.5}",
            format_float(sub.end.0),
            format_float(sub.end.1),
            format_float(i),
            format_float(j),
            e
        )
    }

    /// 用弦逼近整段圆弧：每段弦长不超过 `max_chord`，段数上限 `max_segments`。
    pub(crate) fn chords(
        &self,
        max_chord: f64,
        max_segments: usize,
    ) -> Vec<((f64, f64), (f64, f64))> {
        let chord = if max_chord > 1e-9 { max_chord } else { 0.25 };
        let segments = ((self.len / chord).ceil() as usize).clamp(1, max_segments.max(1));
        let mut out = Vec::with_capacity(segments);
        let mut prev = self.start;
        for k in 1..=segments {
            let t = k as f64 / segments as f64;
            let next = if k == segments {
                self.end
            } else {
                self.point_at(t)
            };
            out.push((prev, next));
            prev = next;
        }
        out
    }
}

/// 从一行 G2/G3 的起终点与 I/J/P 还原圆弧。
///
/// - `i`/`j` 缺省按 0；半径为 0 或终点与圆心半径明显不符（退化弧）返回 `None`，
///   调用方按直线处理。
/// - X/Y 都缺省（或终点回到起点附近）视为整圆；`turns` 是 Bambu 的 `P` 圈数（缺省 1）。
/// - `clockwise` = G2（顺时针，扫角为负）；G3 逆时针（扫角为正）。
pub(crate) fn from_gcode(
    start: (f64, f64),
    x: Option<f64>,
    y: Option<f64>,
    i: Option<f64>,
    j: Option<f64>,
    clockwise: bool,
    turns: Option<f64>,
) -> Option<ArcPath> {
    let i = i.unwrap_or(0.0);
    let j = j.unwrap_or(0.0);
    let radius = (i * i + j * j).sqrt();
    if radius <= 1e-9 {
        return None;
    }
    let center = (start.0 + i, start.1 + j);
    let end = (x.unwrap_or(start.0), y.unwrap_or(start.1));
    let dist_end_center = ((end.0 - center.0).powi(2) + (end.1 - center.1).powi(2)).sqrt();
    if (dist_end_center - radius).abs() > radius * 0.25 + 0.01 {
        return None;
    }
    let start_angle = (start.1 - center.1).atan2(start.0 - center.0);
    let end_angle = (end.1 - center.1).atan2(end.0 - center.0);
    let back_to_start = (end.0 - start.0).hypot(end.1 - start.1) <= 1e-6;
    let full_circle = (x.is_none() && y.is_none()) || back_to_start;
    let sweep = if full_circle {
        let turns = turns.filter(|t| *t >= 1.0).unwrap_or(1.0);
        let tau = std::f64::consts::TAU * turns;
        if clockwise { -tau } else { tau }
    } else if clockwise {
        let mut raw = end_angle - start_angle;
        while raw >= -1e-9 {
            raw -= std::f64::consts::TAU;
        }
        if raw < -std::f64::consts::TAU {
            raw = -std::f64::consts::TAU;
        }
        raw
    } else {
        let mut raw = end_angle - start_angle;
        while raw <= 1e-9 {
            raw += std::f64::consts::TAU;
        }
        if raw > std::f64::consts::TAU {
            raw = std::f64::consts::TAU;
        }
        raw
    };
    let len = radius * sweep.abs();
    Some(ArcPath {
        start,
        end,
        center,
        radius,
        start_angle,
        sweep,
        len,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn g3_half_circle_sweeps_ccw() {
        /* 起点 (0,0)、圆心 (1,0) → 终点 (2,0)：G3 逆时针经下半圆 (1,-1) */
        let arc = from_gcode(
            (0.0, 0.0),
            Some(2.0),
            Some(0.0),
            Some(1.0),
            Some(0.0),
            false,
            None,
        )
        .expect("圆弧应可解析");
        assert!(approx(arc.radius, 1.0, 1e-9));
        assert!(approx(arc.sweep, std::f64::consts::PI, 1e-9));
        assert!(approx(arc.len, std::f64::consts::PI, 1e-9));
        let mid = arc.point_at(0.5);
        assert!(approx(mid.0, 1.0, 1e-9), "mid={mid:?}");
        assert!(approx(mid.1, -1.0, 1e-9), "mid={mid:?}");
        let end = arc.point_at(1.0);
        assert!(approx(end.0, 2.0, 1e-9) && approx(end.1, 0.0, 1e-9));
    }

    #[test]
    fn g2_half_circle_sweeps_cw() {
        let arc = from_gcode(
            (0.0, 0.0),
            Some(2.0),
            Some(0.0),
            Some(1.0),
            Some(0.0),
            true,
            None,
        )
        .expect("圆弧应可解析");
        assert!(approx(arc.sweep, -std::f64::consts::PI, 1e-9));
        let mid = arc.point_at(0.5);
        assert!(
            approx(mid.0, 1.0, 1e-9) && approx(mid.1, 1.0, 1e-9),
            "mid={mid:?}"
        );
    }

    #[test]
    fn full_circle_without_xy_and_with_turns() {
        let one = from_gcode((5.0, 5.0), None, None, Some(2.0), Some(0.0), false, None)
            .expect("整圆应可解析");
        assert!(approx(one.sweep, std::f64::consts::TAU, 1e-9));
        assert!(approx(one.len, std::f64::consts::TAU * 2.0, 1e-9));
        assert!(approx(one.end.0, 5.0, 1e-9) && approx(one.end.1, 5.0, 1e-9));

        let two = from_gcode(
            (5.0, 5.0),
            None,
            None,
            Some(2.0),
            Some(0.0),
            true,
            Some(2.0),
        )
        .expect("整圆应可解析");
        assert!(approx(two.sweep, -2.0 * std::f64::consts::TAU, 1e-9));
        assert!(approx(two.len, 2.0 * std::f64::consts::TAU * 2.0, 1e-9));
    }

    #[test]
    fn degenerate_arc_falls_back_to_none() {
        assert!(from_gcode((0.0, 0.0), Some(2.0), Some(0.0), None, None, false, None).is_none());
        /* 终点半径与起点半径差太多：按直线处理 */
        assert!(
            from_gcode(
                (0.0, 0.0),
                Some(5.0),
                Some(0.0),
                Some(1.0),
                Some(0.0),
                false,
                None
            )
            .is_none()
        );
    }

    #[test]
    fn sub_move_recomputes_relative_ij_and_splits_e() {
        let arc = from_gcode(
            (0.0, 0.0),
            Some(2.0),
            Some(0.0),
            Some(1.0),
            Some(0.0),
            false,
            None,
        )
        .expect("圆弧应可解析");
        /* 后半圈 t=0.5..1：起点 (1,-1)，圆心 (1,0) ⇒ I=0 J=1，终点 (2,0) */
        let line = arc.sub_move_line(0.5, 1.0, 0.25, false);
        assert_eq!(line, "G3 X2.0 Y0.0 I0.0 J1.0 E0.25000", "line={line}");
        let first = arc.sub_move_line(0.0, 0.5, 0.25, false);
        assert_eq!(first, "G3 X1.0 Y-1.0 I1.0 J0.0 E0.25000", "first={first}");
    }

    #[test]
    fn chords_follow_arc_with_bounded_length() {
        let arc = from_gcode(
            (0.0, 0.0),
            Some(2.0),
            Some(0.0),
            Some(1.0),
            Some(0.0),
            false,
            None,
        )
        .expect("圆弧应可解析");
        let chords = arc.chords(0.25, 512);
        assert!(chords.len() >= 7, "len={}", chords.len());
        for (a, b) in &chords {
            let d = (b.0 - a.0).hypot(b.1 - a.1);
            assert!(d <= 0.26, "弦长应不超过上限: {d}");
        }
        assert!(approx(chords[0].0.0, 0.0, 1e-9) && approx(chords[0].0.1, 0.0, 1e-9));
        let last = chords.last().unwrap().1;
        assert!(approx(last.0, 2.0, 1e-9) && approx(last.1, 0.0, 1e-9));
    }
}
