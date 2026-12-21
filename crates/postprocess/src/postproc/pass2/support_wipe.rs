//! 离塔支撑小阳台与顶层回擦（纯规划，不碰输出流）。
//!
//! 口径：在每个离塔层（无稀疏塔保留层）的当前层 `Support`/`Support body` 外轮廓上
//! 找一段平缓、无尖角/凹陷的边界点，往下找 2~5 个同位置还有支撑体墙的层，逐层向外
//! 叠出小阳台（斜角默认按 3mm 目标外伸折算，最缓 10°）；顶层（离塔层）在阳台顶上
//! 做外伸回擦。所有延伸段避开整层挤出线、已规划阳台、塔框与可打印边界。

#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;

use crate::gcode::math_round;
use crate::postproc::compact_tower::CompactSchedule;
use crate::postproc::disk::collision::Box4;
use crate::postproc::pass1::arc_geom::{ParsedMotion, parse_motion};
use crate::postproc::tower::{TOWER_FINAL_RETRACT, TOWER_FINAL_RETRACT_SPEED, TowerBBox};

pub(super) const INNER_OVERLAP_MM: f64 = 0.35;
pub(super) const LINE_SPACING_MM: f64 = 0.42;
const R_TARGET_MM: f64 = 3.0;
const W_HALF_MM: f64 = 0.60;
const CLEAR_OUT_MM: f64 = 0.30;
const INNER_LO_MM: f64 = -2.0;
const INNER_HI_MM: f64 = -0.20;
const SAMPLE_STEP_MM: f64 = 0.4;
const SMOOTH_WINDOW_MM: f64 = 2.4;
const MAX_STEP_TURN_DEG: f64 = 15.0;
const MAX_TOTAL_TURN_DEG: f64 = 110.0;
const WALL_NEAR_MM: f64 = 0.80;
const WALL_ANGLE_SIN: f64 = 0.207_911_692_4; // sin(12°)
const MAX_STEPS: usize = 5;
const MIN_STEPS: usize = 2;
const MAX_SPAN_MM: f64 = 1.8;
const MIN_ANGLE_DEG: f64 = 10.0;
const DEFAULT_LAYER_DZ_MM: f64 = 0.2;
const DEFAULT_FLOW_PER_MM: f64 = 0.03;
const FLOW_MIN_PER_MM: f64 = 0.005;
const FLOW_MAX_PER_MM: f64 = 0.08;
const PRINTABLE_MARGIN_MM: f64 = 0.5;
const TOWER_CLEARANCE_MM: f64 = 0.5;
const PATCH_AVOID_HALF_MM: f64 = 0.30;
const WIPE_AVOID_HALF_MM: f64 = 0.25;
const GRID_CELL_MM: f64 = 2.0;
const GRID_MARGIN_MM: f64 = 0.9;

fn default_flow() -> f64 {
    DEFAULT_FLOW_PER_MM
}

/// 图层 z 归类键：比较/查表统一按 1e-4 mm 取整，避免浮点尾巴。
pub(super) fn z_key(z: f64) -> i64 {
    (z * 10_000.0).round() as i64
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ObstacleSeg {
    pub ax: f64,
    pub ay: f64,
    pub bx: f64,
    pub by: f64,
    pub support: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct WipeSegment {
    pub start: [f64; 2],
    pub end: [f64; 2],
    pub layer_z: f64,
    pub purge_e: f64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct BalconyStep {
    pub layer_z: f64,
    pub point: [f64; 2],
    pub normal: [f64; 2],
    pub tangent: [f64; 2],
    pub reach: f64,
    pub flow_per_mm: f64,
}

#[derive(Debug, Default)]
pub(super) struct BalconyPlan {
    pub steps_by_layer: HashMap<i64, Vec<BalconyStep>>,
    pub wipes_by_layer: HashMap<i64, WipeSegment>,
}

/// 回擦收尾的极小回抽（沿用离塔收尾口径）。
pub(super) fn retract_line() -> String {
    format!("G1 E-{TOWER_FINAL_RETRACT:.5} F{TOWER_FINAL_RETRACT_SPEED}")
}

/// 恢复回抽（与 [`retract_line`] 数额一致）。
pub(super) fn unretract_line() -> String {
    format!("G1 E{TOWER_FINAL_RETRACT:.5} F{TOWER_FINAL_RETRACT_SPEED}")
}

fn z_height_of(line: &str) -> Option<f64> {
    let t = line.trim();
    for prefix in ["; Z_HEIGHT:", ";Z_HEIGHT:"] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return rest.split_whitespace().next()?.parse::<f64>().ok();
        }
    }
    None
}

fn is_feature_line(line: &str) -> bool {
    line.starts_with("; FEATURE:") || line.starts_with(";FEATURE:")
}

fn motion_points(motion: &ParsedMotion) -> Vec<(f64, f64)> {
    if motion.is_arc && !motion.arc_parse_failed {
        return motion.curve.sample_points(0.4, 512);
    }
    if (motion.from.0 - motion.to.0).abs() > 1e-9 || (motion.from.1 - motion.to.1).abs() > 1e-9 {
        vec![motion.from, motion.to]
    } else {
        Vec::new()
    }
}

fn median_flow(mut values: Vec<f64>) -> f64 {
    let mut filtered: Vec<f64> = values
        .iter()
        .copied()
        .filter(|v| (FLOW_MIN_PER_MM..=FLOW_MAX_PER_MM).contains(v))
        .collect();
    if filtered.is_empty() {
        filtered = values.drain(..).filter(|v| *v > 0.0).collect();
    }
    if filtered.is_empty() {
        return default_flow();
    }
    filtered.sort_by(|a, b| a.total_cmp(b));
    filtered[filtered.len() / 2]
}

struct SegmentGrid {
    map: HashMap<(i32, i32), Vec<u32>>,
}

impl SegmentGrid {
    fn build(segs: &[ObstacleSeg]) -> Self {
        let mut map: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (idx, seg) in segs.iter().enumerate() {
            let minx = seg.ax.min(seg.bx) - GRID_MARGIN_MM;
            let maxx = seg.ax.max(seg.bx) + GRID_MARGIN_MM;
            let miny = seg.ay.min(seg.by) - GRID_MARGIN_MM;
            let maxy = seg.ay.max(seg.by) + GRID_MARGIN_MM;
            let x0 = (minx / GRID_CELL_MM).floor() as i32;
            let x1 = (maxx / GRID_CELL_MM).floor() as i32;
            let y0 = (miny / GRID_CELL_MM).floor() as i32;
            let y1 = (maxy / GRID_CELL_MM).floor() as i32;
            for cx in x0..=x1 {
                for cy in y0..=y1 {
                    map.entry((cx, cy)).or_default().push(idx as u32);
                }
            }
        }
        Self { map }
    }

    fn query_bbox(&self, minx: f64, miny: f64, maxx: f64, maxy: f64, out: &mut Vec<u32>) {
        out.clear();
        let x0 = (minx / GRID_CELL_MM).floor() as i32;
        let x1 = (maxx / GRID_CELL_MM).floor() as i32;
        let y0 = (miny / GRID_CELL_MM).floor() as i32;
        let y1 = (maxy / GRID_CELL_MM).floor() as i32;
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                if let Some(list) = self.map.get(&(cx, cy)) {
                    out.extend_from_slice(list);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

struct LayerBuilder {
    z: f64,
    obstacles: Vec<ObstacleSeg>,
    support_polys: Vec<Vec<[f64; 2]>>,
    cur_poly: Vec<[f64; 2]>,
    flow_vals: Vec<f64>,
}

impl LayerBuilder {
    fn new(z: f64) -> Self {
        Self {
            z,
            obstacles: Vec::new(),
            support_polys: Vec::new(),
            cur_poly: Vec::new(),
            flow_vals: Vec::new(),
        }
    }

    fn flush_poly(&mut self) {
        if self.cur_poly.len() >= 2 {
            let poly = std::mem::take(&mut self.cur_poly);
            self.support_polys.push(poly);
        } else {
            self.cur_poly.clear();
        }
    }

    fn finish(mut self) -> LayerGeo {
        self.flush_poly();
        let grid = SegmentGrid::build(&self.obstacles);
        let support_flow = median_flow(std::mem::take(&mut self.flow_vals));
        LayerGeo {
            z: self.z,
            obstacles: self.obstacles,
            grid,
            support_polys: self.support_polys,
            support_flow,
        }
    }
}

struct LayerGeo {
    z: f64,
    obstacles: Vec<ObstacleSeg>,
    grid: SegmentGrid,
    support_polys: Vec<Vec<[f64; 2]>>,
    support_flow: f64,
}

fn parse_layers(lines: &[String]) -> (Vec<LayerGeo>, HashMap<i64, usize>) {
    let mut layers: Vec<LayerGeo> = Vec::new();
    let mut current: Option<LayerBuilder> = None;
    let mut pos: Option<(f64, f64)> = None;
    let mut relative = false;
    let mut in_support = false;

    let push_layer = |current: &mut Option<LayerBuilder>, layers: &mut Vec<LayerGeo>| {
        if let Some(layer) = current.take() {
            layers.push(layer.finish());
        }
    };

    for raw in lines {
        let t = raw.trim();
        if t == "G90" || t.starts_with("G90 ") {
            relative = false;
            continue;
        }
        if t == "G91" || t.starts_with("G91 ") {
            relative = true;
            continue;
        }
        if let Some(z) = z_height_of(t) {
            push_layer(&mut current, &mut layers);
            current = Some(LayerBuilder::new(z));
            in_support = false;
            continue;
        }
        if let Some(layer) = current.as_mut() {
            if is_feature_line(t) {
                layer.flush_poly();
                in_support = super::is_support_purge_feature(t);
                continue;
            }
        } else {
            continue;
        }
        if relative {
            continue;
        }
        let Some(motion) = parse_motion(pos, t) else {
            continue;
        };
        pos = Some(motion.to);
        let extruding = motion.e.is_some_and(|e| e > 0.0);
        let Some(layer) = current.as_mut() else {
            continue;
        };
        if !extruding {
            if in_support {
                layer.flush_poly();
            }
            continue;
        }
        let pts = motion_points(&motion);
        if pts.len() < 2 {
            continue;
        }
        let mut total_len = 0.0;
        for pair in pts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            total_len += len;
            if len < 1e-9 {
                continue;
            }
            layer.obstacles.push(ObstacleSeg {
                ax: a.0,
                ay: a.1,
                bx: b.0,
                by: b.1,
                support: in_support,
            });
        }
        if in_support {
            if total_len > 0.05 {
                if let Some(e) = motion.e {
                    layer.flow_vals.push(e / total_len);
                }
            }
            let first = [pts[0].0, pts[0].1];
            let fresh = match layer.cur_poly.last() {
                None => true,
                Some(last) => (last[0] - first[0]).hypot(last[1] - first[1]) > 0.05,
            };
            if fresh {
                layer.flush_poly();
                layer.cur_poly.push(first);
            }
            for p in &pts[1..] {
                let q = [p.0, p.1];
                if let Some(last) = layer.cur_poly.last() {
                    if (last[0] - q[0]).hypot(last[1] - q[1]) <= 1e-9 {
                        continue;
                    }
                }
                layer.cur_poly.push(q);
            }
        }
    }
    push_layer(&mut current, &mut layers);
    let z_index = layers
        .iter()
        .enumerate()
        .map(|(i, l)| (z_key(l.z), i))
        .collect();
    (layers, z_index)
}

fn zone_corners(
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    x_lo: f64,
    x_hi: f64,
    half: f64,
) -> [[f64; 2]; 4] {
    let pt = |x: f64, y: f64| [p[0] + n[0] * x + t[0] * y, p[1] + n[1] * x + t[1] * y];
    [
        pt(x_lo, -half),
        pt(x_hi, -half),
        pt(x_hi, half),
        pt(x_lo, half),
    ]
}

fn rects_overlap(a: &[[f64; 2]; 4], b: &[[f64; 2]; 4]) -> bool {
    for poly in [a, b] {
        for i in 0..4 {
            let p1 = poly[i];
            let p2 = poly[(i + 1) % 4];
            let axis = [-(p2[1] - p1[1]), p2[0] - p1[0]];
            let (amin, amax) = project(a, axis);
            let (bmin, bmax) = project(b, axis);
            if amax < bmin - 1e-7 || bmax < amin - 1e-7 {
                return false;
            }
        }
    }
    true
}

fn project(poly: &[[f64; 2]; 4], axis: [f64; 2]) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in poly {
        let v = p[0] * axis[0] + p[1] * axis[1];
        lo = lo.min(v);
        hi = hi.max(v);
    }
    (lo, hi)
}

fn clip_segment_to_zone(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    x_lo: f64,
    x_hi: f64,
    half: f64,
) -> bool {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let checks = [
        (-dx, x0 - x_lo),
        (dx, x_hi - x0),
        (-dy, y0 + half),
        (dy, half - y0),
    ];
    for (pp, qq) in checks {
        if pp.abs() < 1e-12 {
            if qq < 0.0 {
                return false;
            }
            continue;
        }
        let r = qq / pp;
        if pp < 0.0 {
            if r > t1 {
                return false;
            }
            if r > t0 {
                t0 = r;
            }
        } else {
            if r < t0 {
                return false;
            }
            if r < t1 {
                t1 = r;
            }
        }
    }
    t0 <= t1
}

fn seg_hits_zone(
    seg: &ObstacleSeg,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    x_lo: f64,
    x_hi: f64,
    half: f64,
) -> bool {
    let local = |x: f64, y: f64| {
        let dx = x - p[0];
        let dy = y - p[1];
        (dx * n[0] + dy * n[1], dx * t[0] + dy * t[1])
    };
    let (x0, y0) = local(seg.ax, seg.ay);
    let (x1, y1) = local(seg.bx, seg.by);
    clip_segment_to_zone(x0, y0, x1, y1, x_lo, x_hi, half)
}

fn segments_hit_zone(
    layer: &LayerGeo,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    x_lo: f64,
    x_hi: f64,
    half: f64,
    support_only: bool,
    scratch: &mut Vec<u32>,
) -> bool {
    let corners = zone_corners(p, n, t, x_lo, x_hi, half);
    let mut minx = f64::INFINITY;
    let mut miny = f64::INFINITY;
    let mut maxx = f64::NEG_INFINITY;
    let mut maxy = f64::NEG_INFINITY;
    for c in corners {
        minx = minx.min(c[0]);
        maxx = maxx.max(c[0]);
        miny = miny.min(c[1]);
        maxy = maxy.max(c[1]);
    }
    layer.grid.query_bbox(minx, miny, maxx, maxy, scratch);
    for &idx in scratch.iter() {
        let Some(seg) = layer.obstacles.get(idx as usize) else {
            continue;
        };
        if support_only && !seg.support {
            continue;
        }
        if seg_hits_zone(seg, p, n, t, x_lo, x_hi, half) {
            return true;
        }
    }
    false
}

fn extras_hit_zone(extras: &[[[f64; 2]; 4]], zone: &[[f64; 2]; 4]) -> bool {
    extras.iter().any(|rect| rects_overlap(rect, zone))
}

fn zone_free(
    layer: &LayerGeo,
    extras: &[[[f64; 2]; 4]],
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    x_lo: f64,
    x_hi: f64,
    half: f64,
    scratch: &mut Vec<u32>,
) -> bool {
    let zone = zone_corners(p, n, t, x_lo, x_hi, half);
    if extras_hit_zone(extras, &zone) {
        return false;
    }
    !segments_hit_zone(layer, p, n, t, x_lo, x_hi, half, false, scratch)
}

fn inner_support_ok(
    layer: &LayerGeo,
    extras: &[[[f64; 2]; 4]],
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    scratch: &mut Vec<u32>,
) -> bool {
    let zone = zone_corners(p, n, t, INNER_LO_MM, INNER_HI_MM, W_HALF_MM);
    if extras_hit_zone(extras, &zone) {
        return false;
    }
    segments_hit_zone(
        layer,
        p,
        n,
        t,
        INNER_LO_MM,
        INNER_HI_MM,
        W_HALF_MM,
        true,
        scratch,
    )
}

fn point_seg_dist(p: [f64; 2], seg: &ObstacleSeg) -> f64 {
    let dx = seg.bx - seg.ax;
    let dy = seg.by - seg.ay;
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-12 {
        return (p[0] - seg.ax).hypot(p[1] - seg.ay);
    }
    let tt = (((p[0] - seg.ax) * dx + (p[1] - seg.ay) * dy) / l2).clamp(0.0, 1.0);
    (p[0] - (seg.ax + tt * dx)).hypot(p[1] - (seg.ay + tt * dy))
}

fn wall_near(layer: &LayerGeo, p: [f64; 2], t: [f64; 2], scratch: &mut Vec<u32>) -> bool {
    let r = WALL_NEAR_MM;
    layer
        .grid
        .query_bbox(p[0] - r, p[1] - r, p[0] + r, p[1] + r, scratch);
    for &idx in scratch.iter() {
        let Some(seg) = layer.obstacles.get(idx as usize) else {
            continue;
        };
        if !seg.support {
            continue;
        }
        let ex = seg.bx - seg.ax;
        let ey = seg.by - seg.ay;
        let len = ex.hypot(ey);
        if len < 1e-9 {
            continue;
        }
        if (t[0] * ey - t[1] * ex).abs() / len > WALL_ANGLE_SIN {
            continue;
        }
        if point_seg_dist(p, seg) <= r {
            return true;
        }
    }
    false
}

fn cumulative_lengths(poly: &[[f64; 2]]) -> Vec<f64> {
    let mut cum = Vec::with_capacity(poly.len());
    let mut total = 0.0;
    cum.push(0.0);
    for pair in poly.windows(2) {
        total += (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
        cum.push(total);
    }
    cum
}

fn point_at(poly: &[[f64; 2]], cum: &[f64], s: f64) -> [f64; 2] {
    if s <= 0.0 {
        return poly[0];
    }
    let total = *cum.last().unwrap_or(&0.0);
    if s >= total {
        return poly[poly.len() - 1];
    }
    // cum 单调递增；找最后一个 cum <= s 的段
    let mut lo = 0usize;
    let mut hi = cum.len() - 1;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if cum[mid] <= s {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let seg = cum[hi] - cum[lo];
    if seg <= 1e-12 {
        return poly[lo];
    }
    let t = (s - cum[lo]) / seg;
    [
        poly[lo][0] + (poly[hi][0] - poly[lo][0]) * t,
        poly[lo][1] + (poly[hi][1] - poly[lo][1]) * t,
    ]
}

fn point_tangent_at(poly: &[[f64; 2]], cum: &[f64], s: f64) -> Option<([f64; 2], [f64; 2])> {
    if poly.len() < 2 {
        return None;
    }
    let total = *cum.last()?;
    let s = s.clamp(0.0, total);
    let mut idx = 0usize;
    while idx + 2 < poly.len() && cum[idx + 1] <= s {
        idx += 1;
    }
    if idx + 1 >= poly.len() {
        idx = poly.len() - 2;
    }
    let seg = cum[idx + 1] - cum[idx];
    if seg <= 1e-12 {
        return None;
    }
    let f = ((s - cum[idx]) / seg).clamp(0.0, 1.0);
    let a = poly[idx];
    let b = poly[idx + 1];
    let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
    let t = [(b[0] - a[0]) / seg, (b[1] - a[1]) / seg];
    Some((p, t))
}

fn window_points(poly: &[[f64; 2]], cum: &[f64], lo: f64, hi: f64) -> Vec<[f64; 2]> {
    let mut pts = Vec::with_capacity(8);
    pts.push(point_at(poly, cum, lo));
    for (k, &c) in cum.iter().enumerate() {
        if c > lo + 1e-9 && c < hi - 1e-9 {
            pts.push(poly[k]);
        }
    }
    pts.push(point_at(poly, cum, hi));
    pts
}

fn window_turns(poly: &[[f64; 2]], cum: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let pts = window_points(poly, cum, lo, hi);
    let mut turns = Vec::new();
    let mut prev: Option<[f64; 2]> = None;
    for pair in pts.windows(2) {
        let dx = pair[1][0] - pair[0][0];
        let dy = pair[1][1] - pair[0][1];
        let len = dx.hypot(dy);
        if len < 1e-6 {
            continue;
        }
        let d = [dx / len, dy / len];
        if let Some(pv) = prev {
            let cr = pv[0] * d[1] - pv[1] * d[0];
            let dt = pv[0] * d[0] + pv[1] * d[1];
            turns.push(cr.atan2(dt));
        }
        prev = Some(d);
    }
    turns
}

fn smooth_turn(poly: &[[f64; 2]], cum: &[f64], s: f64) -> Option<f64> {
    let total = *cum.last()?;
    if s < SMOOTH_WINDOW_MM || total - s < SMOOTH_WINDOW_MM {
        return None;
    }
    let lo = s - SMOOTH_WINDOW_MM;
    let hi = s + SMOOTH_WINDOW_MM;
    let turns = window_turns(poly, cum, lo, hi);
    if turns.is_empty() {
        return Some(0.0);
    }
    let max_turn = turns.iter().fold(0.0_f64, |m, a| m.max(a.abs()));
    if max_turn.to_degrees() > MAX_STEP_TURN_DEG {
        return None;
    }
    let total_turn: f64 = turns.iter().sum();
    if total_turn.abs().to_degrees() > MAX_TOTAL_TURN_DEG {
        return None;
    }
    let lt: f64 = window_turns(poly, cum, lo, s).iter().sum();
    let rt: f64 = window_turns(poly, cum, s, hi).iter().sum();
    let eps = 0.8_f64.to_radians();
    if lt.abs() > eps && rt.abs() > eps && (lt > 0.0) != (rt > 0.0) {
        return None;
    }
    Some(total_turn.abs())
}

fn environment_ok(
    layer: &LayerGeo,
    extras: &[[[f64; 2]; 4]],
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    printable: &Box4,
    tower: &TowerBBox,
    scratch: &mut Vec<u32>,
) -> bool {
    let zone = zone_corners(p, n, t, CLEAR_OUT_MM, R_TARGET_MM, W_HALF_MM);
    for c in &zone {
        if c[0] < printable.x_min + PRINTABLE_MARGIN_MM
            || c[0] > printable.x_max - PRINTABLE_MARGIN_MM
            || c[1] < printable.y_min + PRINTABLE_MARGIN_MM
            || c[1] > printable.y_max - PRINTABLE_MARGIN_MM
        {
            return false;
        }
    }
    let tower_box = [
        [
            tower.min_x - TOWER_CLEARANCE_MM,
            tower.min_y - TOWER_CLEARANCE_MM,
        ],
        [
            tower.max_x + TOWER_CLEARANCE_MM,
            tower.min_y - TOWER_CLEARANCE_MM,
        ],
        [
            tower.max_x + TOWER_CLEARANCE_MM,
            tower.max_y + TOWER_CLEARANCE_MM,
        ],
        [
            tower.min_x - TOWER_CLEARANCE_MM,
            tower.max_y + TOWER_CLEARANCE_MM,
        ],
    ];
    if rects_overlap(&zone, &tower_box) {
        return false;
    }
    if extras_hit_zone(extras, &zone) {
        return false;
    }
    if segments_hit_zone(
        layer,
        p,
        n,
        t,
        CLEAR_OUT_MM,
        R_TARGET_MM,
        W_HALF_MM,
        false,
        scratch,
    ) {
        return false;
    }
    inner_support_ok(layer, extras, p, n, t, scratch)
}

struct Feasible {
    turn: f64,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    reach: f64,
    steps: Vec<(usize, f64, f64)>, // (layer_idx, z, reach)
}

fn find_balcony_steps(
    layers: &[LayerGeo],
    extras: &[Vec<[[f64; 2]; 4]>],
    ti: usize,
    lz: f64,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    turn: f64,
    scratch: &mut Vec<u32>,
) -> Option<Feasible> {
    let mut steps: Vec<(usize, f64)> = Vec::new();
    let mut z_ref: Option<f64> = None;
    let mut j = 1usize;
    while ti >= j {
        let low_idx = ti - j;
        let low = layers.get(low_idx)?;
        if lz - low.z > MAX_SPAN_MM {
            break;
        }
        if !wall_near(low, p, t, scratch) {
            j += 1;
            continue;
        }
        if steps.len() >= MAX_STEPS {
            z_ref = Some(low.z);
            break;
        }
        if !zone_free(
            low,
            &extras[low_idx],
            p,
            n,
            t,
            CLEAR_OUT_MM,
            R_TARGET_MM,
            W_HALF_MM,
            scratch,
        ) {
            break;
        }
        if !inner_support_ok(low, &extras[low_idx], p, n, t, scratch) {
            break;
        }
        steps.push((low_idx, low.z));
        j += 1;
    }
    if steps.len() < MIN_STEPS {
        return None;
    }
    let z_bottom = steps.last()?.1;
    let z_ref = z_ref.unwrap_or(z_bottom - DEFAULT_LAYER_DZ_MM);
    let z_top = steps.first()?.1;
    let height = z_top - z_ref;
    if height <= 0.05 {
        return None;
    }
    let alpha = (height / R_TARGET_MM)
        .atan()
        .max(MIN_ANGLE_DEG.to_radians());
    let tan_a = alpha.tan();
    let reach = (height / tan_a).min(R_TARGET_MM);
    if reach < 0.2 {
        return None;
    }
    let mut out_steps = Vec::with_capacity(steps.len());
    for &(li, sz) in &steps {
        let x = (sz - z_ref) / tan_a;
        if x <= 0.05 || x > R_TARGET_MM + 1e-4 {
            return None;
        }
        out_steps.push((li, sz, x.min(R_TARGET_MM)));
    }
    Some(Feasible {
        turn,
        p,
        n,
        t,
        reach,
        steps: out_steps,
    })
}

fn feasible_better(a: &Feasible, b: &Feasible) -> bool {
    a.turn
        .total_cmp(&b.turn)
        .then_with(|| b.steps.len().cmp(&a.steps.len()))
        .then_with(|| b.reach.total_cmp(&a.reach))
        .then_with(|| a.p[0].total_cmp(&b.p[0]))
        .then_with(|| a.p[1].total_cmp(&b.p[1]))
        .is_lt()
}

/// 预规划所有离塔层的阳台台阶与顶层回擦。
pub(super) fn build_balcony_plan(
    lines: &[String],
    compact: &CompactSchedule,
    printable: &Box4,
    tower: &TowerBBox,
) -> BalconyPlan {
    let (layers, z_index) = parse_layers(lines);
    let mut plan = BalconyPlan::default();
    if layers.is_empty() {
        return plan;
    }
    let mut extras: Vec<Vec<[[f64; 2]; 4]>> = vec![Vec::new(); layers.len()];
    let mut scratch: Vec<u32> = Vec::new();
    let targets: Vec<(usize, f64)> = compact
        .retained_after_base()
        .filter_map(|cl| {
            z_index
                .get(&z_key(cl.top_z))
                .map(|&idx| (idx, layers[idx].z))
        })
        .collect();

    for (ti, lz) in targets {
        let Some(target_layer) = layers.get(ti) else {
            continue;
        };
        let mut feasible: Vec<Feasible> = Vec::new();
        for poly in &target_layer.support_polys {
            if poly.len() < 2 {
                continue;
            }
            let cum = cumulative_lengths(poly);
            let total = *cum.last().unwrap_or(&0.0);
            if total < 2.0 * SMOOTH_WINDOW_MM + 0.8 {
                continue;
            }
            let mut s = SMOOTH_WINDOW_MM;
            while s <= total - SMOOTH_WINDOW_MM {
                if let (Some((p, t)), Some(turn)) =
                    (point_tangent_at(poly, &cum, s), smooth_turn(poly, &cum, s))
                {
                    for sgn in [1.0_f64, -1.0_f64] {
                        let n = [-t[1] * sgn, t[0] * sgn];
                        if !environment_ok(
                            target_layer,
                            &extras[ti],
                            p,
                            n,
                            t,
                            printable,
                            tower,
                            &mut scratch,
                        ) {
                            continue;
                        }
                        if let Some(f) = find_balcony_steps(
                            &layers,
                            &extras,
                            ti,
                            lz,
                            p,
                            n,
                            t,
                            turn,
                            &mut scratch,
                        ) {
                            feasible.push(f);
                        }
                    }
                }
                s += SAMPLE_STEP_MM;
            }
        }
        let best = feasible.into_iter().reduce(|best, cand| {
            if feasible_better(&cand, &best) {
                cand
            } else {
                best
            }
        });
        let Some(best) = best else {
            continue;
        };
        let flow_target = target_layer.support_flow;
        let wipe_end = [
            best.p[0] + best.n[0] * best.reach,
            best.p[1] + best.n[1] * best.reach,
        ];
        plan.wipes_by_layer.insert(
            z_key(lz),
            WipeSegment {
                start: best.p,
                end: wipe_end,
                layer_z: lz,
                purge_e: math_round(flow_target * best.reach, 5),
            },
        );
        for (li, sz, reach) in &best.steps {
            let flow = layers[*li].support_flow;
            plan.steps_by_layer
                .entry(z_key(*sz))
                .or_default()
                .push(BalconyStep {
                    layer_z: *sz,
                    point: best.p,
                    normal: best.n,
                    tangent: best.t,
                    reach: *reach,
                    flow_per_mm: flow,
                });
            extras[*li].push(zone_corners(
                best.p,
                best.n,
                best.t,
                -INNER_OVERLAP_MM,
                *reach,
                PATCH_AVOID_HALF_MM,
            ));
        }
        extras[ti].push(zone_corners(
            best.p,
            best.n,
            best.t,
            -0.05,
            best.reach,
            WIPE_AVOID_HALF_MM,
        ));
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::postproc::compact_tower::CompactLayer;
    use crate::postproc::tower::TowerSlice;

    fn layer_lines(z: f64, blocked: bool) -> Vec<String> {
        let mut lines = vec![
            "; CHANGE_LAYER".to_string(),
            format!("; Z_HEIGHT: {z}"),
            "; LAYER_HEIGHT: 0.2".to_string(),
            "; FEATURE: Outer wall".to_string(),
            format!("G1 Z{z:.3}"),
            "G1 X60 Y50".to_string(),
            "G1 X60 Y50 E0.5".to_string(),
            "G1 X62 Y50 E0.5".to_string(),
        ];
        if blocked {
            lines.push("G1 X88.5 Y90".to_string());
            lines.push("G1 X88.5 Y95 E0.5".to_string());
        }
        lines.extend(
            [
                "; FEATURE: Support body",
                "G1 X90 Y90",
                "G1 X90 Y95 E0.06",
                "G1 X95 Y95 E0.05",
                "G1 X95 Y90 E0.05",
                "G1 X90 Y90 E0.05",
                "G1 X90.8 Y90.8",
                "G1 X90.8 Y94.2 E0.05",
                "G1 X94.2 Y94.2 E0.05",
                "G1 X94.2 Y90.8 E0.05",
                "G1 X90.8 Y90.8 E0.05",
            ]
            .iter()
            .map(|s| (*s).to_string()),
        );
        lines
    }

    fn fixture_lines(blocked: bool) -> Vec<String> {
        let mut lines: Vec<String> = vec![
            "; enable_wrapping_detection = 0".to_string(),
            "; printable_area = 0x0,256x0,256x256,0x256".to_string(),
            "; config_block_end".to_string(),
        ];
        for i in 1..=10 {
            lines.extend(layer_lines(i as f64 * 0.2, blocked));
        }
        lines
    }

    fn schedule_with_target(layers: &[f64], target: f64) -> CompactSchedule {
        let mut schedule = CompactSchedule {
            first_layer_z: layers.first().copied().unwrap_or(0.0),
            final_top_z: layers.last().copied().unwrap_or(0.0),
            layers: Vec::new(),
            retained_layers: 0,
            skipped_layers: 0,
            has_glue_event: true,
        };
        let mut prev = 0.0;
        for (i, &z) in layers.iter().enumerate() {
            let thickness = if i == 0 { z } else { z - prev };
            let retained = (z - target).abs() < 1e-4 || i == 0;
            let slices = if retained && i > 0 {
                vec![TowerSlice {
                    z: 0.0,
                    height: 1.0,
                }]
            } else {
                Vec::new()
            };
            schedule.layers.push(CompactLayer {
                index: i,
                top_z: z,
                thickness,
                retained,
                tower_start_z: 0.0,
                tower_top_z: 0.0,
                slices,
            });
            if retained {
                schedule.retained_layers += 1;
            } else {
                schedule.skipped_layers += 1;
            }
            prev = z;
        }
        schedule
    }

    fn box4() -> Box4 {
        Box4 {
            x_min: 0.0,
            x_max: 180.0,
            y_min: 0.0,
            y_max: 180.0,
        }
    }

    fn tower() -> TowerBBox {
        TowerBBox {
            min_x: 20.0,
            min_y: 20.0,
            max_x: 30.0,
            max_y: 30.0,
        }
    }

    #[test]
    fn plans_balcony_steps_and_top_wipe() {
        let lines = fixture_lines(false);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower());
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(1.2))
            .expect("目标层应有顶层回擦");
        let len = (wipe.end[0] - wipe.start[0]).hypot(wipe.end[1] - wipe.start[1]);
        assert!((len - 3.0).abs() < 0.01, "顶层回擦应有 3mm 外伸：{len}");
        // 下方 5 层 0.2..1.0 各有一级台阶，最外伸从 0.6 递增到 3.0。
        for (i, z) in (1..=5).map(|i| (i, i as f64 * 0.2)) {
            let steps = plan
                .steps_by_layer
                .get(&z_key(z))
                .unwrap_or_else(|| panic!("z={z} 应有台阶"));
            assert_eq!(steps.len(), 1);
            let want = 0.6 * i as f64;
            assert!(
                (steps[0].reach - want).abs() < 0.02,
                "z={z} 台阶外伸={} 期望 {want}",
                steps[0].reach
            );
        }
        assert_eq!(plan.steps_by_layer.len(), 5);
    }

    #[test]
    fn needs_at_least_two_lower_support_layers() {
        let lines = fixture_lines(false);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        // 目标层 0.4 下面只有一层 0.2，凑不够 2 层 → 不规划。
        let schedule = schedule_with_target(&layers, 0.4);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower());
        assert!(plan.wipes_by_layer.is_empty());
        assert!(plan.steps_by_layer.is_empty());
    }

    #[test]
    fn avoids_blocked_side() {
        let lines = fixture_lines(true);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower());
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(1.2))
            .expect("左侧被堵后应换到其他边");
        assert!(
            wipe.start[0] > 89.0 && wipe.end[0] > 89.0,
            "回擦不能朝被模型墙堵住的左侧：{:?} -> {:?}",
            wipe.start,
            wipe.end
        );
        assert_eq!(plan.steps_by_layer.len(), 5);
        assert!(
            plan.steps_by_layer
                .values()
                .all(|steps| { steps.iter().all(|s| s.point[0] > 89.0) })
        );
    }

    #[test]
    fn clipping_and_overlap_helpers() {
        // 线段穿过局部矩形返回 true；完全在外返回 false。
        assert!(clip_segment_to_zone(0.5, 0.0, 4.0, 0.0, 0.0, 3.0, 0.5));
        assert!(!clip_segment_to_zone(0.5, 1.0, 4.0, 1.0, 0.0, 3.0, 0.5));
        // 两个轴对齐矩形相交/分离。
        let a = zone_corners([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], 0.0, 2.0, 1.0);
        let b = zone_corners([1.0, 0.0], [1.0, 0.0], [0.0, 1.0], 0.0, 2.0, 1.0);
        let c = zone_corners([3.0, 0.0], [1.0, 0.0], [0.0, 1.0], 0.0, 2.0, 1.0);
        assert!(rects_overlap(&a, &b));
        assert!(!rects_overlap(&a, &c));
    }
}
