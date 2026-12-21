//! 离塔支撑外伸回擦：几何选点（纯函数，不碰输出流）。
//!
//! 选点口径：当前层 `Support`/`Support body` 的挤出线聚类成支撑块 → 每块凸包角点 →
//! 角点朝外（必要时朝内）外伸 `WIPE_LENGTH_MM`；延伸段避开整层所有挤出线、塔框与
//! 可打印边界。找不到合法点返回 `None`（保持原路径）。

use std::collections::{HashMap, VecDeque};

use crate::gcode::math_round;
use crate::postproc::disk::collision::Box4;
use crate::postproc::pass1::arc_geom::{ParsedMotion, parse_motion};
use crate::postproc::tower::{TOWER_FINAL_RETRACT, TOWER_FINAL_RETRACT_SPEED, TowerBBox};

pub(super) const WIPE_LENGTH_MM: f64 = 3.0;
const START_TRIM_MM: f64 = 0.5;
const CLEARANCE_MM: f64 = 0.35;
const CLUSTER_GAP_MM: f64 = 0.8;
const SCAN_LIMIT: usize = 20_000;
const CLUSTER_CELL_MM: f64 = 1.5;
const OBSTACLE_CELL_MM: f64 = 2.0;
const PRINTABLE_MARGIN_MM: f64 = 0.5;
const MIN_CLUSTER_AREA_MM2: f64 = 5.0;
/// 「块面大」口径：面积至少达到候选里最大簇的这一比例。
const LARGE_CLUSTER_RATIO: f64 = 0.25;
const DEFAULT_FLOW_PER_MM: f64 = 0.03;
const FLOW_MIN_PER_MM: f64 = 0.005;
const FLOW_MAX_PER_MM: f64 = 0.08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WipePick {
    NearestLarge,
    LargestOuter,
    Nearest,
}

impl WipePick {
    pub(super) fn from_param(value: &str) -> Self {
        match value.trim() {
            "nearest" => Self::Nearest,
            "largest_outer" => Self::LargestOuter,
            _ => Self::NearestLarge,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ObstacleSeg {
    pub ax: f64,
    pub ay: f64,
    pub bx: f64,
    pub by: f64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct WipeSegment {
    pub start: [f64; 2],
    pub end: [f64; 2],
    pub layer_z: f64,
    pub purge_e: f64,
}

/// 回擦收尾的极小回抽（沿用离塔收尾口径）。
pub(super) fn retract_line() -> String {
    format!("G1 E-{TOWER_FINAL_RETRACT:.5} F{TOWER_FINAL_RETRACT_SPEED}")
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

fn append_points_segments(segs: &mut Vec<ObstacleSeg>, pts: &[(f64, f64)]) {
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if (a.0 - b.0).abs() > 1e-9 || (a.1 - b.1).abs() > 1e-9 {
            segs.push(ObstacleSeg {
                ax: a.0,
                ay: a.1,
                bx: b.0,
                by: b.1,
            });
        }
    }
}

/// 预扫整份 pass1 行：按 `; Z_HEIGHT:` 分层收集该层全部挤出线段（弧按 0.4mm 弦展开）。
pub(crate) fn collect_layer_obstacles(lines: &[String]) -> HashMap<u64, Vec<ObstacleSeg>> {
    let mut map: HashMap<u64, Vec<ObstacleSeg>> = HashMap::new();
    let mut cur_z: Option<f64> = None;
    let mut pos: Option<(f64, f64)> = None;
    let mut relative = false;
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
            cur_z = Some(z);
            continue;
        }
        if relative {
            continue;
        }
        let Some(motion) = parse_motion(pos, t) else {
            continue;
        };
        pos = Some(motion.to);
        let Some(e) = motion.e else {
            continue;
        };
        if e <= 0.0 {
            continue;
        }
        let Some(z) = cur_z else {
            continue;
        };
        let pts = motion_points(&motion);
        if pts.len() < 2 {
            continue;
        }
        let out = map.entry(z.to_bits()).or_default();
        append_points_segments(out, &pts);
    }
    map
}

fn collect_support(remaining: &VecDeque<String>) -> (Vec<ObstacleSeg>, Vec<f64>) {
    let mut segs: Vec<ObstacleSeg> = Vec::new();
    let mut flows: Vec<f64> = Vec::new();
    let mut in_support_body = false;
    let mut pos: Option<(f64, f64)> = None;
    let mut scanned = 0usize;
    for raw in remaining {
        scanned += 1;
        if scanned > SCAN_LIMIT {
            break;
        }
        let t = raw.trim();
        if super::match_slicer_comment(t, "Z_HEIGHT: ") {
            break;
        }
        if super::has_slicer_comment_prefix(t, "FEATURE:") {
            in_support_body = super::is_support_purge_feature(t);
            continue;
        }
        let Some(motion) = parse_motion(pos, t) else {
            continue;
        };
        pos = Some(motion.to);
        if !in_support_body {
            continue;
        }
        let Some(e) = motion.e else {
            continue;
        };
        if e <= 0.0 {
            continue;
        }
        let pts = motion_points(&motion);
        if pts.len() < 2 {
            continue;
        }
        append_points_segments(&mut segs, &pts);
        let mut len = 0.0;
        for pair in pts.windows(2) {
            len += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
        }
        if len > 0.05 {
            flows.push(e / len);
        }
    }
    (segs, flows)
}

struct Dsu(Vec<usize>);

impl Dsu {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] != x {
            self.0[x] = self.0[self.0[x]];
            x = self.0[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.0[rb] = ra;
        }
    }
}

fn cluster_segments(segs: &[ObstacleSeg]) -> Vec<Vec<ObstacleSeg>> {
    type CellPoint = (f64, f64, usize);
    let n = segs.len();
    let mut dsu = Dsu::new(n);
    let mut grid: HashMap<(i32, i32), Vec<CellPoint>> = HashMap::new();
    for (sid, s) in segs.iter().enumerate() {
        let len = (s.bx - s.ax).hypot(s.by - s.ay);
        let steps = ((len / 0.5).ceil() as usize).max(1);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let px = s.ax + (s.bx - s.ax) * t;
            let py = s.ay + (s.by - s.ay) * t;
            let cell = (
                (px / CLUSTER_CELL_MM).floor() as i32,
                (py / CLUSTER_CELL_MM).floor() as i32,
            );
            grid.entry(cell).or_default().push((px, py, sid));
        }
    }
    let gap2 = CLUSTER_GAP_MM * CLUSTER_GAP_MM;
    for (&(cx, cy), items) in &grid {
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(other) = grid.get(&(cx + dx, cy + dy)) else {
                    continue;
                };
                for &(px, py, sid) in items {
                    for &(qx, qy, osid) in other {
                        if sid != osid && (px - qx).powi(2) + (py - qy).powi(2) <= gap2 {
                            dsu.union(sid, osid);
                        }
                    }
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<ObstacleSeg>> = HashMap::new();
    for (sid, s) in segs.iter().enumerate() {
        let root = dsu.find(sid);
        groups.entry(root).or_default().push(*s);
    }
    groups.into_values().collect()
}

fn cross2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn convex_hull(mut pts: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4);
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross2(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross2(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    let mut area2 = 0.0;
    for k in 0..lower.len() {
        let a = lower[k];
        let b = lower[(k + 1) % lower.len()];
        area2 += a[0] * b[1] - b[0] * a[1];
    }
    if area2 < 0.0 {
        lower.reverse();
    }
    lower
}

fn polygon_area(hull: &[[f64; 2]]) -> f64 {
    if hull.len() < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for k in 0..hull.len() {
        let a = hull[k];
        let b = hull[(k + 1) % hull.len()];
        s += a[0] * b[1] - b[0] * a[1];
    }
    s.abs() / 2.0
}

fn seg_point_dist(px: f64, py: f64, s: &ObstacleSeg) -> f64 {
    let dx = s.bx - s.ax;
    let dy = s.by - s.ay;
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-12 {
        return (px - s.ax).hypot(py - s.ay);
    }
    let t = (((px - s.ax) * dx + (py - s.ay) * dy) / l2).clamp(0.0, 1.0);
    (px - (s.ax + t * dx)).hypot(py - (s.ay + t * dy))
}

fn seg_seg_dist(a: &ObstacleSeg, b: &ObstacleSeg) -> f64 {
    let d1x = a.bx - a.ax;
    let d1y = a.by - a.ay;
    let d2x = b.bx - b.ax;
    let d2y = b.by - b.ay;
    let denom = d1x * d2y - d1y * d2x;
    if denom.abs() > 1e-12 {
        let t = ((b.ax - a.ax) * d2y - (b.ay - a.ay) * d2x) / denom;
        let u = ((b.ax - a.ax) * d1y - (b.ay - a.ay) * d1x) / denom;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            return 0.0;
        }
    }
    seg_point_dist(a.ax, a.ay, b)
        .min(seg_point_dist(a.bx, a.by, b))
        .min(seg_point_dist(b.ax, b.ay, a))
        .min(seg_point_dist(b.bx, b.by, a))
}

fn seg_hits_expanded_box(a: [f64; 2], b: [f64; 2], tower: &TowerBBox, expand: f64) -> bool {
    let x_min = tower.min_x - expand;
    let x_max = tower.max_x + expand;
    let y_min = tower.min_y - expand;
    let y_max = tower.max_y + expand;
    let inside = |p: [f64; 2]| p[0] >= x_min && p[0] <= x_max && p[1] >= y_min && p[1] <= y_max;
    if inside(a) || inside(b) {
        return true;
    }
    let stub = ObstacleSeg {
        ax: a[0],
        ay: a[1],
        bx: b[0],
        by: b[1],
    };
    let edges = [
        ObstacleSeg {
            ax: x_min,
            ay: y_min,
            bx: x_max,
            by: y_min,
        },
        ObstacleSeg {
            ax: x_max,
            ay: y_min,
            bx: x_max,
            by: y_max,
        },
        ObstacleSeg {
            ax: x_max,
            ay: y_max,
            bx: x_min,
            by: y_max,
        },
        ObstacleSeg {
            ax: x_min,
            ay: y_max,
            bx: x_min,
            by: y_min,
        },
    ];
    edges.iter().any(|edge| seg_seg_dist(&stub, edge) < 1e-9)
}

struct ObstacleGrid<'a> {
    cell: f64,
    map: HashMap<(i32, i32), Vec<usize>>,
    segs: &'a [ObstacleSeg],
}

impl<'a> ObstacleGrid<'a> {
    fn new(segs: &'a [ObstacleSeg]) -> Self {
        let cell = OBSTACLE_CELL_MM;
        let mut map: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (idx, s) in segs.iter().enumerate() {
            let minx = s.ax.min(s.bx) - CLEARANCE_MM;
            let maxx = s.ax.max(s.bx) + CLEARANCE_MM;
            let miny = s.ay.min(s.by) - CLEARANCE_MM;
            let maxy = s.ay.max(s.by) + CLEARANCE_MM;
            for cx in (minx / cell).floor() as i32..=(maxx / cell).floor() as i32 {
                for cy in (miny / cell).floor() as i32..=(maxy / cell).floor() as i32 {
                    map.entry((cx, cy)).or_default().push(idx);
                }
            }
        }
        Self { cell, map, segs }
    }

    fn nearby(&self, a: [f64; 2], b: [f64; 2]) -> Vec<usize> {
        let cell = self.cell;
        let minx = a[0].min(b[0]) - CLEARANCE_MM;
        let maxx = a[0].max(b[0]) + CLEARANCE_MM;
        let miny = a[1].min(b[1]) - CLEARANCE_MM;
        let maxy = a[1].max(b[1]) + CLEARANCE_MM;
        let mut seen: Vec<usize> = Vec::new();
        for cx in (minx / cell).floor() as i32..=(maxx / cell).floor() as i32 {
            for cy in (miny / cell).floor() as i32..=(maxy / cell).floor() as i32 {
                if let Some(list) = self.map.get(&(cx, cy)) {
                    for &idx in list {
                        if !seen.contains(&idx) {
                            seen.push(idx);
                        }
                    }
                }
            }
        }
        seen
    }
}

struct Candidate {
    cluster: usize,
    area: f64,
    p0: [f64; 2],
    p1: [f64; 2],
    near_d: f64,
    far_d: f64,
}

fn pick_by_key(
    candidates: &[Candidate],
    better: impl Fn(&Candidate, &Candidate) -> std::cmp::Ordering,
) -> Option<&Candidate> {
    let mut best: Option<&Candidate> = None;
    for c in candidates {
        match best {
            None => best = Some(c),
            Some(b) if better(c, b).is_lt() => best = Some(c),
            _ => {}
        }
    }
    best
}

fn cmp_near(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    a.near_d
        .total_cmp(&b.near_d)
        .then_with(|| b.area.total_cmp(&a.area))
        .then_with(|| a.p0[0].total_cmp(&b.p0[0]))
        .then_with(|| a.p0[1].total_cmp(&b.p0[1]))
}

fn select_candidate<'a>(
    pick: WipePick,
    candidates: &'a [Candidate],
    cluster_areas: &[f64],
) -> Option<&'a Candidate> {
    if candidates.is_empty() {
        return None;
    }
    match pick {
        WipePick::Nearest => pick_by_key(candidates, cmp_near),
        WipePick::LargestOuter => {
            let mut best_cluster: Option<usize> = None;
            for c in candidates {
                let better = match best_cluster {
                    None => true,
                    Some(ci) => cluster_areas[c.cluster] > cluster_areas[ci],
                };
                if better {
                    best_cluster = Some(c.cluster);
                }
            }
            let ci = best_cluster?;
            let of_cluster: Vec<&Candidate> =
                candidates.iter().filter(|c| c.cluster == ci).collect();
            let mut best: Option<&Candidate> = None;
            for c in of_cluster {
                let better = match best {
                    None => true,
                    Some(b) => {
                        c.far_d.total_cmp(&b.far_d).is_gt()
                            || (c.far_d == b.far_d && cmp_near(c, b).is_lt())
                    }
                };
                if better {
                    best = Some(c);
                }
            }
            best
        }
        WipePick::NearestLarge => {
            let max_area = candidates
                .iter()
                .map(|c| c.area)
                .fold(f64::NEG_INFINITY, f64::max);
            let threshold = (max_area * LARGE_CLUSTER_RATIO).max(MIN_CLUSTER_AREA_MM2);
            let mut best: Option<&Candidate> = None;
            for c in candidates.iter().filter(|c| c.area >= threshold) {
                match best {
                    None => best = Some(c),
                    Some(b) if cmp_near(c, b).is_lt() => best = Some(c),
                    _ => {}
                }
            }
            best
        }
    }
}

/// 在当前层剩余原行里选支撑外缘一点与朝外（或朝内）方向。
pub(super) fn select_support_wipe(
    remaining: &VecDeque<String>,
    layer_z: f64,
    near: [f64; 2],
    obstacles: &[ObstacleSeg],
    printable: &Box4,
    tower: &TowerBBox,
    pick: WipePick,
) -> Option<WipeSegment> {
    let (support_segs, flow_vals) = collect_support(remaining);
    if support_segs.is_empty() {
        return None;
    }
    let mut flow_values: Vec<f64> = flow_vals
        .iter()
        .copied()
        .filter(|v| (FLOW_MIN_PER_MM..=FLOW_MAX_PER_MM).contains(v))
        .collect();
    if flow_values.is_empty() {
        flow_values = flow_vals.into_iter().filter(|v| *v > 0.0).collect();
    }
    if flow_values.is_empty() {
        flow_values.push(DEFAULT_FLOW_PER_MM);
    }
    flow_values.sort_by(|a, b| a.total_cmp(b));
    let flow = flow_values[flow_values.len() / 2];

    let clusters = cluster_segments(&support_segs);
    let grid = ObstacleGrid::new(obstacles);
    let is_free = |p0: [f64; 2], d: [f64; 2]| -> bool {
        let p1 = [p0[0] + d[0] * WIPE_LENGTH_MM, p0[1] + d[1] * WIPE_LENGTH_MM];
        for p in [p0, p1] {
            if p[0] < printable.x_min + PRINTABLE_MARGIN_MM
                || p[0] > printable.x_max - PRINTABLE_MARGIN_MM
                || p[1] < printable.y_min + PRINTABLE_MARGIN_MM
                || p[1] > printable.y_max - PRINTABLE_MARGIN_MM
            {
                return false;
            }
        }
        let a = [p0[0] + d[0] * START_TRIM_MM, p0[1] + d[1] * START_TRIM_MM];
        if seg_hits_expanded_box(a, p1, tower, CLEARANCE_MM) {
            return false;
        }
        let stub = ObstacleSeg {
            ax: a[0],
            ay: a[1],
            bx: p1[0],
            by: p1[1],
        };
        for idx in grid.nearby(a, p1) {
            if seg_seg_dist(&stub, &grid.segs[idx]) < CLEARANCE_MM {
                return false;
            }
        }
        true
    };

    let mut cluster_areas: Vec<f64> = Vec::with_capacity(clusters.len());
    let mut candidates: Vec<Candidate> = Vec::new();
    for (ci, csegs) in clusters.iter().enumerate() {
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for s in csegs {
            pts.push([s.ax, s.ay]);
            pts.push([s.bx, s.by]);
        }
        let hull = convex_hull(pts);
        let area = polygon_area(&hull);
        cluster_areas.push(area);
        if hull.len() < 3 {
            continue;
        }
        let cx = hull.iter().map(|p| p[0]).sum::<f64>() / hull.len() as f64;
        let cy = hull.iter().map(|p| p[1]).sum::<f64>() / hull.len() as f64;
        let n = hull.len();
        for vi in 0..n {
            let v = hull[vi];
            let pv = hull[(vi + n - 1) % n];
            let nv = hull[(vi + 1) % n];
            let Some(n1) = edge_outward_normal(pv, v) else {
                continue;
            };
            let Some(n2) = edge_outward_normal(v, nv) else {
                continue;
            };
            let bx = n1[0] + n2[0];
            let by = n1[1] + n2[1];
            let bl = bx.hypot(by);
            if bl < 1e-9 {
                continue;
            }
            let mut bis = [bx / bl, by / bl];
            if (v[0] - cx) * bis[0] + (v[1] - cy) * bis[1] < 0.0 {
                bis = [-bis[0], -bis[1]];
            }
            let dirs = [bis, n1, n2, [-bis[0], -bis[1]]];
            let mut seen: Vec<[f64; 2]> = Vec::new();
            for d in dirs {
                let dl = d[0].hypot(d[1]);
                if dl < 1e-9 {
                    continue;
                }
                let d = [d[0] / dl, d[1] / dl];
                if seen.iter().any(|s| d[0] * s[0] + d[1] * s[1] > 0.999) {
                    continue;
                }
                seen.push(d);
                if !is_free(v, d) {
                    continue;
                }
                let p1 = [v[0] + d[0] * WIPE_LENGTH_MM, v[1] + d[1] * WIPE_LENGTH_MM];
                candidates.push(Candidate {
                    cluster: ci,
                    area,
                    p0: v,
                    p1,
                    near_d: (v[0] - near[0]).hypot(v[1] - near[1]),
                    far_d: (v[0] - cx).hypot(v[1] - cy),
                });
                break;
            }
        }
    }
    let chosen = select_candidate(pick, &candidates, &cluster_areas)?;
    Some(WipeSegment {
        start: chosen.p0,
        end: chosen.p1,
        layer_z,
        purge_e: math_round(flow * WIPE_LENGTH_MM, 5),
    })
}

fn edge_outward_normal(a: [f64; 2], b: [f64; 2]) -> Option<[f64; 2]> {
    let ex = b[0] - a[0];
    let ey = b[1] - a[1];
    let len = ex.hypot(ey);
    if len < 1e-9 {
        return None;
    }
    Some([ey / len, -ex / len])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remaining(lines: &[&str]) -> VecDeque<String> {
        let mut out = VecDeque::new();
        out.push_back("; FEATURE: Support body".to_string());
        for line in lines {
            out.push_back((*line).to_string());
        }
        out.push_back("; Z_HEIGHT: 1.4".to_string());
        out
    }

    fn obstacles_of(lines: &[&str]) -> Vec<ObstacleSeg> {
        let mut full: Vec<String> = vec!["; Z_HEIGHT: 1.2".to_string()];
        full.push("; FEATURE: Support body".to_string());
        full.extend(lines.iter().map(|l| (*l).to_string()));
        collect_layer_obstacles(&full)
            .remove(&1.2f64.to_bits())
            .unwrap_or_default()
    }

    #[test]
    fn pick_modes_choose_different_clusters() {
        let lines = [
            // 小簇（面积 4）：只有 nearest 会选
            "G1 X65 Y95",
            "G1 X67 Y95 E0.05",
            "G1 X67 Y97 E0.05",
            "G1 X65 Y97 E0.05",
            "G1 X65 Y95 E0.05",
            // 中等簇（面积 100）：near_large 会选
            "G1 X85 Y105",
            "G1 X95 Y105 E0.1",
            "G1 X95 Y115 E0.1",
            "G1 X85 Y115 E0.1",
            "G1 X85 Y105 E0.1",
            // 最大不规则簇：largest_outer 会选
            "G1 X100 Y90",
            "G1 X115 Y90 E0.15",
            "G1 X115 Y100 E0.15",
            "G1 X110 Y110 E0.15",
            "G1 X100 Y110 E0.15",
            "G1 X100 Y90 E0.15",
        ];
        let lines = remaining(&lines);
        let obstacles = obstacles_of(&[
            "G1 X65 Y95",
            "G1 X67 Y95 E0.05",
            "G1 X67 Y97 E0.05",
            "G1 X65 Y97 E0.05",
            "G1 X65 Y95 E0.05",
            "G1 X85 Y105",
            "G1 X95 Y105 E0.1",
            "G1 X95 Y115 E0.1",
            "G1 X85 Y115 E0.1",
            "G1 X85 Y105 E0.1",
            "G1 X100 Y90",
            "G1 X115 Y90 E0.15",
            "G1 X115 Y100 E0.15",
            "G1 X110 Y110 E0.15",
            "G1 X100 Y110 E0.15",
            "G1 X100 Y90 E0.15",
        ]);
        let printable = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 256.0,
        };
        let tower = TowerBBox {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 2.0,
            max_y: 2.0,
        };
        let near = [50.0, 120.0];
        let select = |pick: WipePick| {
            select_support_wipe(&lines, 1.2, near, &obstacles, &printable, &tower, pick)
                .expect("有合法候选")
        };
        let nearest = select(WipePick::Nearest);
        assert!(
            (65.0..=67.0).contains(&nearest.start[0]) && (95.0..=97.0).contains(&nearest.start[1]),
            "nearest 应选离塔最近的小簇角：{:?}",
            nearest.start
        );
        let near_large = select(WipePick::NearestLarge);
        assert!(
            (85.0..=95.0).contains(&near_large.start[0])
                && (105.0..=115.0).contains(&near_large.start[1]),
            "near_large 过滤小簇后应选中等簇角：{:?}",
            near_large.start
        );
        let largest = select(WipePick::LargestOuter);
        assert!(
            (100.0..=115.0).contains(&largest.start[0])
                && (90.0..=110.0).contains(&largest.start[1]),
            "largest_outer 应选最大簇角：{:?}",
            largest.start
        );
    }

    #[test]
    fn from_param_defaults_to_near_large() {
        assert_eq!(WipePick::from_param(""), WipePick::NearestLarge);
        assert_eq!(WipePick::from_param("near_large"), WipePick::NearestLarge);
        assert_eq!(
            WipePick::from_param("largest_outer"),
            WipePick::LargestOuter
        );
        assert_eq!(WipePick::from_param("nearest"), WipePick::Nearest);
    }
}
