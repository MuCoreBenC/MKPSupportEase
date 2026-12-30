//! 离塔支撑小阳台与顶层回擦（纯规划，不碰输出流）。
//!
//! 口径：在每个离塔层（无稀疏塔保留层）的当前层 `Support`/`Support body` 外轮廓上
//! 找一段平缓、无尖角/凹陷且朝外开阔的边界点，往下找 2~5 个同位置还有支撑体墙的层。
//! 每层从支撑体内部起笔，沿外法线向外打印 1、2、3… 条并排的径向短臂，外侧两臂在外端
//! 用沿墙短线封口成 U 形（内层臂补齐为肋），自下而上横向渐宽、外伸很短；顶层（离塔层）
//! 在阳台顶上做短外伸回擦。所有台阶与回擦避开整层任何挤出线、模型/支撑面（含阳台上下
//! 竖直邻域内的模型与支撑面）、已规划阳台、塔框与可打印边界。

#![allow(clippy::too_many_arguments)]

use std::collections::{HashMap, HashSet};

use crate::gcode::math_round;
use crate::postproc::compact_tower::CompactSchedule;
use crate::postproc::disk::collision::Box4;
use crate::postproc::pass1::arc_geom::{ParsedMotion, parse_motion};
use crate::postproc::tower::TowerBBox;

/// 每条径向臂在墙外保留的最小起笔基准外伸（按配置长度从底层线性过渡到顶层）。
const BASE_REACH_MM: f64 = 0.55;
const MAX_LAYERS: usize = 5;
const MIN_LAYERS: usize = 2;
const MAX_SPAN_MM: f64 = 1.8;
const MIN_LINE_SPACING_MM: f64 = 0.1;
const MAX_LINE_SPACING_MM: f64 = 2.0;
const MIN_WIPE_WIDTH_MM: f64 = 0.4;
const MAX_WIPE_WIDTH_MM: f64 = 10.0;
/// 台阶实际 footprint 外再留的安全空域（侧向/前向）。
const FOOTPRINT_CLEARANCE_MM: f64 = 0.90;
const OUTWARD_X_LO_MM: f64 = 0.35;
const INNER_HI_MM: f64 = -0.15;
const SAMPLE_STEP_MM: f64 = 0.4;
const SMOOTH_WINDOW_MM: f64 = 2.4;
const MAX_STEP_TURN_DEG: f64 = 15.0;
const MAX_TOTAL_TURN_DEG: f64 = 110.0;
const WALL_NEAR_MM: f64 = 0.80;
const WALL_ANGLE_SIN: f64 = 0.207_911_692_4; // sin(12°)
/// 外侧开阔度探测：沿外法线前向扇形测到最近障碍的距离上限。
const OPEN_PROBE_MAX_MM: f64 = 10.0;
const MIN_OPEN_CLEARANCE_MM: f64 = 4.0;
/// 阳台竖直邻域：上方和底台阶下方都要避开模型/支撑面。
const ABOVE_WINDOW_MM: f64 = 0.8;
const BELOW_WINDOW_MM: f64 = 0.8;
const DEFAULT_FLOW_PER_MM: f64 = 0.03;
const FLOW_MIN_PER_MM: f64 = 0.005;
const FLOW_MAX_PER_MM: f64 = 0.08;
const PRINTABLE_MARGIN_MM: f64 = 0.5;
const TOWER_CLEARANCE_MM: f64 = 0.5;
const WIPE_AVOID_HALF_MM: f64 = 0.35;
const GRID_CELL_MM: f64 = 2.0;
const GRID_MARGIN_MM: f64 = 0.9;

/// 由喷嘴直径派生的挤出线宽（mm）：0.4 喷嘴约 0.42，随喷嘴缩放，不写死常量。
pub(super) fn line_width_for_nozzle(nozzle_diameter: f64) -> f64 {
    let d = if nozzle_diameter > 0.0 {
        nozzle_diameter
    } else {
        0.4
    };
    (d * 1.05).clamp(0.1, 1.2)
}

/// 以 0.4 喷嘴为基准的几何缩放系数：0.4 严格为 1.0，0.2→0.5、0.6→1.5、0.8→2.0。
/// 与 `pass2::template_e_scale_for_nozzle` 的 `nozzle/0.4` 同源，0.4 时乘 1 保证既有行为逐字节不变。
pub(super) fn nozzle_scale(nozzle_diameter: f64) -> f64 {
    let d = if nozzle_diameter > 0.0 {
        nozzle_diameter
    } else {
        0.4
    };
    (d / 0.4).clamp(0.5, 2.0)
}

/// 把以 0.4 喷嘴为基准的 mm 值按喷嘴等比派生；0.4 时逐字节返回 `base`。
pub(super) fn nozzle_scaled_base(base: f64, nozzle_diameter: f64) -> f64 {
    base * nozzle_scale(nozzle_diameter)
}

/// 小喷嘴的挤出补偿：换笔后要吸收的余料不随喷嘴缩小，而支撑 flow 随层高×线宽
/// 约按喷嘴²缩小，故对小喷嘴适度补挤出；0.4 严格为 1.0，0.6/0.8 不放大以免过挤。
/// 上限 1.35 让单线等效宽度保持在约 1.2×线宽以内，不产生 blob。
pub(super) fn extrude_compensation_for_nozzle(nozzle_diameter: f64) -> f64 {
    let d = if nozzle_diameter > 0.0 {
        nozzle_diameter
    } else {
        0.4
    };
    (0.4 / d).clamp(1.0, 1.35)
}

/// 小阳台/擦料线线距的唯一派生口径（规划与行流状态机共用，避免分叉）。
/// `raw` 是预设里的 0.4 基准值（0 或负取默认 0.38）。
pub(super) fn line_spacing_for_nozzle(raw: f64, nozzle_diameter: f64) -> f64 {
    let base = if raw > 0.0 {
        raw.clamp(MIN_LINE_SPACING_MM, MAX_LINE_SPACING_MM)
    } else {
        0.38
    };
    nozzle_scaled_base(base, nozzle_diameter).clamp(MIN_LINE_SPACING_MM, MAX_LINE_SPACING_MM)
}

/// U 型擦料线宽度的唯一派生口径（与线距同系数，保证列数不随喷嘴变化）。
/// `raw` 是预设里的 0.4 基准值（0 或负取默认 1.6）。
pub(super) fn wipe_width_for_nozzle(raw: f64, nozzle_diameter: f64) -> f64 {
    let base = if raw > 0.0 {
        raw.clamp(MIN_WIPE_WIDTH_MM, MAX_WIPE_WIDTH_MM)
    } else {
        1.6
    };
    nozzle_scaled_base(base, nozzle_diameter).clamp(MIN_WIPE_WIDTH_MM, MAX_WIPE_WIDTH_MM)
}

/// 离塔擦料线形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WipeShape {
    I,
    U,
}

/// 跳过塔片时的回抽/回补口径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SkipRetractMode {
    Follow,
    Custom,
}

/// 小阳台/回擦线的运行时可调参数（来自 `Ir.tower` 的无稀疏层落点字段）。
#[derive(Debug, Clone, Copy)]
pub(super) struct SupportParams {
    pub balcony_enabled: bool,
    pub layers: usize,
    pub balcony_length: f64,
    pub balcony_inside: f64,
    pub wipe_length: f64,
    pub wipe_inside: f64,
    pub min_height: f64,
    pub line_width: f64,
    pub line_spacing: f64,
    pub wipe_shape: WipeShape,
    pub wipe_width: f64,
    pub extrude_scale: f64,
}

impl SupportParams {
    pub fn from_tower(t: &crate::ir::TowerIr, nozzle_diameter: f64) -> Self {
        let scale_or = |v: f64| if v > 0.0 { v.clamp(0.2, 5.0) } else { 1.0 };
        let wipe_shape = match t
            .no_sparse_support_wipe_shape
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "u" => WipeShape::U,
            _ => WipeShape::I,
        };
        // 横向几何按 0.4 基准等比派生（线距与擦料宽度同系数 → 列数不随喷嘴变化，
        // 且 0.38/0.4 < 1.05 = 线宽/喷嘴 保证任意喷嘴下 line_spacing < line_width 搭接成片）。
        // 径向长度是相对支撑墙的绝对外伸尺度，保留基准 mm，不随喷嘴缩小，避免小喷嘴路径塌缩。
        // 挤出倍率乘小喷嘴补偿：0.4 严格为 1.0，既有行为逐字节不变。
        Self {
            balcony_enabled: t.no_sparse_support_balcony,
            layers: t
                .no_sparse_support_balcony_layers
                .clamp(MIN_LAYERS as i64, MAX_LAYERS as i64) as usize,
            // 长度 0 是合法值（不向外伸），范围 0~10mm。
            balcony_length: t.no_sparse_support_balcony_length.clamp(0.0, 10.0),
            balcony_inside: t.no_sparse_support_balcony_inside.clamp(0.0, 3.0),
            wipe_length: t.no_sparse_support_wipe_length.clamp(0.0, 10.0),
            wipe_inside: t.no_sparse_support_wipe_inside.clamp(0.0, 3.0),
            min_height: t.no_sparse_support_min_height.max(0.0),
            line_width: line_width_for_nozzle(nozzle_diameter),
            line_spacing: line_spacing_for_nozzle(
                t.no_sparse_support_line_spacing,
                nozzle_diameter,
            ),
            wipe_shape,
            wipe_width: wipe_width_for_nozzle(t.no_sparse_support_wipe_width, nozzle_diameter),
            extrude_scale: (scale_or(t.no_sparse_support_extrude_scale)
                * extrude_compensation_for_nozzle(nozzle_diameter))
            .clamp(0.2, 5.0),
        }
    }

    /// U 型列在宽度方向占用的中心距总数（从首列到末列）。I 型为 0。
    fn wipe_lane_span(&self) -> f64 {
        if self.wipe_shape != WipeShape::U {
            return 0.0;
        }
        let width = self.wipe_width.max(self.line_width);
        let spacing = self.line_spacing.max(MIN_LINE_SPACING_MM);
        let lanes = ((width / spacing).floor() as usize + 1).max(2);
        (lanes - 1) as f64 * spacing
    }

    /// 擦料线占用宽度的外侧半宽（含线宽与安全余量）。
    fn wipe_avoid_half(&self) -> f64 {
        if self.wipe_shape == WipeShape::U {
            self.wipe_lane_span() * 0.5 + self.line_width * 0.5 + 0.30
        } else {
            WIPE_AVOID_HALF_MM
        }
    }
}

/// 由参数派生的候选空域检查范围（footprint 随层数/长度/内嵌深度/擦料宽度动态变化）。
#[derive(Debug, Clone, Copy)]
struct Geometry {
    footprint_half: f64,
    outward_x_hi: f64,
    model_x_lo: f64,
    inner_lo: f64,
    inner_half: f64,
    open_beam_half: f64,
}

impl Geometry {
    fn new(params: &SupportParams) -> Self {
        let balcony_half = if params.balcony_enabled {
            line_span_half(params.layers, params.line_spacing, params.line_width)
        } else {
            0.0
        };
        let wipe_half = if params.wipe_shape == WipeShape::U {
            params.wipe_lane_span() * 0.5 + params.line_width * 0.5
        } else {
            params.line_width * 0.5
        };
        let max_half = balcony_half.max(wipe_half);
        let max_reach = if params.balcony_enabled {
            params.balcony_length.max(params.wipe_length)
        } else {
            params.wipe_length
        };
        let max_inside = if params.balcony_enabled {
            params.balcony_inside.max(params.wipe_inside)
        } else {
            params.wipe_inside
        };
        let footprint_half = max_half + FOOTPRINT_CLEARANCE_MM;
        Self {
            footprint_half,
            outward_x_hi: max_reach + FOOTPRINT_CLEARANCE_MM,
            model_x_lo: -(max_inside + 0.15),
            inner_lo: -(max_inside.max(1.6)),
            inner_half: balcony_half.max(0.60),
            open_beam_half: footprint_half,
        }
    }
}

/// 第 `line_count` 条臂（自下而上 1..=k）的外伸：底层取基准小外伸，顶层等于配置长度。
fn step_reach_for(line_count: usize, total_layers: usize, top_reach: f64) -> f64 {
    let k = total_layers.max(1);
    let base = BASE_REACH_MM.min(top_reach);
    if k <= 1 {
        return top_reach;
    }
    base + (top_reach - base) * (line_count.max(1) as f64 - 1.0) / (k as f64 - 1.0)
}

/// 第 `j` 条臂在墙切线方向上的中心偏移（关于中心线对称）。
pub(super) fn arm_offset(j: usize, line_count: usize, line_spacing: f64) -> f64 {
    let n = line_count.max(1);
    (j as f64 - (n - 1) as f64 * 0.5) * line_spacing.max(MIN_LINE_SPACING_MM)
}

/// `line_count` 条臂占用的外侧半宽（含线宽）。
pub(super) fn line_span_half(line_count: usize, line_spacing: f64, line_width: f64) -> f64 {
    let n = line_count.max(1) as f64;
    let s = (n - 1.0) * 0.5 * line_spacing.max(MIN_LINE_SPACING_MM);
    s + line_width * 0.5
}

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

/// 离塔擦料线：I 型为两点直线，U 型为蛇形折返折线（首尾相连）。
#[derive(Debug, Clone)]
pub(super) struct WipeSegment {
    pub points: Vec<[f64; 2]>,
    pub layer_z: f64,
    pub purge_e: f64,
}

/// 小面积跳过塔片时，在模型支撑处插入的擦料台。
#[derive(Debug, Clone)]
pub(super) struct PadSegment {
    pub wipe: WipeSegment,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct BalconyStep {
    pub layer_z: f64,
    pub point: [f64; 2],
    pub normal: [f64; 2],
    pub tangent: [f64; 2],
    /// 本层并排的径向短臂数量（自下而上 1、2、3…）。
    pub line_count: usize,
    /// 本层最外端离墙距离（mm，按配置长度逐层过渡）。
    pub reach: f64,
    /// 本层每条臂向支撑内起笔长度（mm，来自参数）。
    pub inside: f64,
    pub flow_per_mm: f64,
}

#[derive(Debug, Default)]
pub(super) struct BalconyPlan {
    pub steps_by_layer: HashMap<i64, Vec<BalconyStep>>,
    pub wipes_by_layer: HashMap<i64, WipeSegment>,
    pub pads_by_layer: HashMap<i64, PadSegment>,
}

/// 擦料线折线路径。起点在支撑内、终点在墙外；U 型在给定宽度内蛇形来回。
fn wipe_points(p: [f64; 2], n: [f64; 2], t: [f64; 2], params: &SupportParams) -> Vec<[f64; 2]> {
    let at = |dist: f64, side: f64| -> [f64; 2] {
        [
            p[0] + n[0] * dist + t[0] * side,
            p[1] + n[1] * dist + t[1] * side,
        ]
    };
    if params.wipe_shape == WipeShape::I {
        return vec![at(-params.wipe_inside, 0.0), at(params.wipe_length, 0.0)];
    }
    let spacing = params.line_spacing.max(MIN_LINE_SPACING_MM);
    let width = params.wipe_width.max(params.line_width).max(spacing);
    let lanes = ((width / spacing).floor() as usize + 1).max(2);
    let span = (lanes - 1) as f64 * spacing;
    let first = -span * 0.5;
    let mut pts = Vec::with_capacity(lanes * 2);
    for i in 0..lanes {
        let side = first + i as f64 * spacing;
        if i % 2 == 0 {
            pts.push(at(-params.wipe_inside, side));
            pts.push(at(params.wipe_length, side));
        } else {
            pts.push(at(params.wipe_length, side));
            pts.push(at(-params.wipe_inside, side));
        }
    }
    pts
}

/// 折线总长（mm）。
pub(super) fn polyline_length(points: &[[f64; 2]]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        })
        .sum()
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
    segments_hit_zone_filter(
        layer,
        p,
        n,
        t,
        x_lo,
        x_hi,
        half,
        support_only,
        false,
        scratch,
    )
}

fn segments_hit_zone_filter(
    layer: &LayerGeo,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    x_lo: f64,
    x_hi: f64,
    half: f64,
    support_only: bool,
    non_support_only: bool,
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
        if non_support_only && seg.support {
            continue;
        }
        if seg_hits_zone(seg, p, n, t, x_lo, x_hi, half) {
            return true;
        }
    }
    false
}

/// 阳台墙点+footprint 附近（含墙线）不能有模型/支撑面/过渡/熨烫。
fn model_zone_clear(
    layer: &LayerGeo,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> bool {
    !segments_hit_zone_filter(
        layer,
        p,
        n,
        t,
        geom.model_x_lo,
        geom.outward_x_hi,
        geom.footprint_half,
        false,
        true,
        scratch,
    )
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
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> bool {
    let zone = zone_corners(p, n, t, geom.inner_lo, INNER_HI_MM, geom.inner_half);
    if extras_hit_zone(extras, &zone) {
        return false;
    }
    segments_hit_zone(
        layer,
        p,
        n,
        t,
        geom.inner_lo,
        INNER_HI_MM,
        geom.inner_half,
        true,
        scratch,
    )
}

/// footprint（最大台阶范围再外扩安全余量）是否空闲。
fn footprint_free(
    layer: &LayerGeo,
    extras: &[[[f64; 2]; 4]],
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> bool {
    zone_free(
        layer,
        extras,
        p,
        n,
        t,
        OUTWARD_X_LO_MM,
        geom.outward_x_hi,
        geom.footprint_half,
        scratch,
    )
}

/// 目标层上方窗口内的层也不能压住阳台 footprint（避免贴着模型/支撑面圆盘底下）。
fn above_layers_clear(
    layers: &[LayerGeo],
    extras: &[Vec<[[f64; 2]; 4]>],
    ti: usize,
    lz: f64,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> bool {
    let mut j = ti + 1;
    while j < layers.len() {
        let layer = &layers[j];
        if layer.z <= lz + 1e-6 {
            j += 1;
            continue;
        }
        if layer.z > lz + ABOVE_WINDOW_MM {
            break;
        }
        if !footprint_free(layer, &extras[j], p, n, t, geom, scratch) {
            return false;
        }
        j += 1;
    }
    true
}

/// 阳台整个竖直区间（底台阶下 BELOW_WINDOW 到目标层上 ABOVE_WINDOW）逐层检查：
/// 墙点与 footprint 邻域内不得有模型/支撑面/过渡/熨烫，避免阳台落在模型上方或夹层里。
fn vertical_model_clear(
    layers: &[LayerGeo],
    lz: f64,
    z_bottom: f64,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> bool {
    let z_lo = z_bottom - BELOW_WINDOW_MM;
    let z_hi = lz + ABOVE_WINDOW_MM;
    let mut j = layers.partition_point(|layer| layer.z < z_lo - 1e-6);
    while j < layers.len() && layers[j].z <= z_hi + 1e-6 {
        if !model_zone_clear(&layers[j], p, n, t, geom, scratch) {
            return false;
        }
        j += 1;
    }
    true
}

/// 单层里沿外法线前向扇形的自由距离（到最近障碍的外法线坐标，上限 OPEN_PROBE_MAX_MM）。
fn forward_clearance(
    layer: &LayerGeo,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> f64 {
    let x_start = OUTWARD_X_LO_MM;
    let beam_half = geom.open_beam_half;
    let corners = zone_corners(p, n, t, x_start, OPEN_PROBE_MAX_MM, beam_half);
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
    let mut best = OPEN_PROBE_MAX_MM;
    for &idx in scratch.iter() {
        let Some(seg) = layer.obstacles.get(idx as usize) else {
            continue;
        };
        let local = |x: f64, y: f64| {
            let dx = x - p[0];
            let dy = y - p[1];
            (dx * n[0] + dy * n[1], dx * t[0] + dy * t[1])
        };
        let (x0, y0) = local(seg.ax, seg.ay);
        let (x1, y1) = local(seg.bx, seg.by);
        let dy = y1 - y0;
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        if dy.abs() < 1e-12 {
            if y0.abs() > beam_half {
                continue;
            }
        } else {
            let ta = (-beam_half - y0) / dy;
            let tb = (beam_half - y0) / dy;
            lo = lo.max(ta.min(tb));
            hi = hi.min(ta.max(tb));
            if lo > hi {
                continue;
            }
        }
        let dx = x1 - x0;
        let xa = x0 + dx * lo;
        let xb = x0 + dx * hi;
        let seg_min = xa.min(xb);
        let seg_max = xa.max(xb);
        if seg_max < x_start {
            continue;
        }
        let clr = if seg_min <= x_start { x_start } else { seg_min };
        if clr < best {
            best = clr;
        }
    }
    best
}

/// 汇总目标层、各台阶层及上方窗口层的朝外开放度（取最小值）。
fn outward_openness(
    layers: &[LayerGeo],
    ti: usize,
    lz: f64,
    step_indices: &[usize],
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> f64 {
    let mut best = forward_clearance(&layers[ti], p, n, t, geom, scratch);
    for &idx in step_indices {
        best = best.min(forward_clearance(&layers[idx], p, n, t, geom, scratch));
    }
    let mut j = ti + 1;
    while j < layers.len() {
        let layer = &layers[j];
        if layer.z <= lz + 1e-6 {
            j += 1;
            continue;
        }
        if layer.z > lz + ABOVE_WINDOW_MM {
            break;
        }
        best = best.min(forward_clearance(layer, p, n, t, geom, scratch));
        j += 1;
    }
    best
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
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> bool {
    let zone = zone_corners(
        p,
        n,
        t,
        OUTWARD_X_LO_MM,
        geom.outward_x_hi,
        geom.footprint_half,
    );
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
        OUTWARD_X_LO_MM,
        geom.outward_x_hi,
        geom.footprint_half,
        false,
        scratch,
    ) {
        return false;
    }
    if !model_zone_clear(layer, p, n, t, geom, scratch) {
        return false;
    }
    inner_support_ok(layer, extras, p, n, t, geom, scratch)
}

struct Feasible {
    openness: f64,
    turn: f64,
    p: [f64; 2],
    n: [f64; 2],
    t: [f64; 2],
    k: usize,
    /// (layer_idx, z, line_count, reach)
    steps: Vec<(usize, f64, usize, f64)>,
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
    params: &SupportParams,
    geom: &Geometry,
    scratch: &mut Vec<u32>,
) -> Option<Feasible> {
    let mut steps: Vec<(usize, f64)> = Vec::new();
    if params.balcony_enabled {
        let mut j = 1usize;
        while ti >= j && steps.len() < params.layers {
            let low_idx = ti - j;
            let low = layers.get(low_idx)?;
            if lz - low.z > MAX_SPAN_MM {
                break;
            }
            if !wall_near(low, p, t, scratch) {
                j += 1;
                continue;
            }
            if !footprint_free(low, &extras[low_idx], p, n, t, geom, scratch) {
                break;
            }
            if !model_zone_clear(low, p, n, t, geom, scratch) {
                break;
            }
            if !inner_support_ok(low, &extras[low_idx], p, n, t, geom, scratch) {
                break;
            }
            steps.push((low_idx, low.z));
            j += 1;
        }
        if steps.len() < MIN_LAYERS {
            return None;
        }
    }
    if !above_layers_clear(layers, extras, ti, lz, p, n, t, geom, scratch) {
        return None;
    }
    let z_bottom = steps.last().map(|&(_, z)| z).unwrap_or(lz);
    if !vertical_model_clear(layers, lz, z_bottom, p, n, t, geom, scratch) {
        return None;
    }
    let step_indices: Vec<usize> = steps.iter().map(|&(li, _)| li).collect();
    let openness = outward_openness(layers, ti, lz, &step_indices, p, n, t, geom, scratch);
    if openness < MIN_OPEN_CLEARANCE_MM {
        return None;
    }
    let k = steps.len();
    let out_steps = steps
        .iter()
        .enumerate()
        .map(|(idx, &(li, sz))| {
            let line_count = k - idx;
            let reach = step_reach_for(line_count, k, params.balcony_length);
            (li, sz, line_count, reach)
        })
        .collect();
    Some(Feasible {
        openness,
        turn,
        p,
        n,
        t,
        k,
        steps: out_steps,
    })
}

fn feasible_better(a: &Feasible, b: &Feasible) -> bool {
    b.openness
        .total_cmp(&a.openness)
        .then_with(|| a.turn.total_cmp(&b.turn))
        .then_with(|| b.k.cmp(&a.k))
        .then_with(|| a.p[0].total_cmp(&b.p[0]))
        .then_with(|| a.p[1].total_cmp(&b.p[1]))
        .is_lt()
}

/// 预规划所有离塔层的阳台台阶与回擦线。
///
/// 按 Z 层占用：每个层最多落一处擦料台 / 回擦线 / 阳台台阶。第一遍为每个目标层
/// 选点并保留该层的擦料台或回擦线；第二遍才把下方台阶分配到尚未占用的层，
/// 落空后按剩余存活层自下而上重算臂数与外伸，避免多个目标层的倒金字塔在同一低层
/// 叠加出多处不同位置的阳台或擦料小段。
pub(super) fn build_balcony_plan(
    lines: &[String],
    compact: &CompactSchedule,
    printable: &Box4,
    tower: &TowerBBox,
    params: &SupportParams,
) -> BalconyPlan {
    let (layers, z_index) = parse_layers(lines);
    let mut plan = BalconyPlan::default();
    if layers.is_empty() {
        return plan;
    }
    let geom = Geometry::new(params);
    let mut extras: Vec<Vec<[[f64; 2]; 4]>> = vec![Vec::new(); layers.len()];
    let mut scratch: Vec<u32> = Vec::new();
    let targets: Vec<(usize, f64, bool)> = compact
        .layers
        .iter()
        .filter(|cl| cl.index > 0 && ((cl.retained && !cl.slices.is_empty()) || cl.short_glue_skip))
        .filter(|cl| cl.short_glue_skip || cl.top_z - cl.tower_top_z + 1e-6 >= params.min_height)
        .filter_map(|cl| {
            z_index
                .get(&z_key(cl.top_z))
                .map(|&idx| (idx, layers[idx].z, cl.short_glue_skip))
        })
        .collect();

    let mut occupied: HashSet<i64> = HashSet::new();
    let mut chosen: Vec<Feasible> = Vec::new();

    // 第一遍：逐目标层选点。擦料台与阳台台阶解耦：
    //   - `feasible` 是同时满足阳台台阶净空的候选（含下方台阶），
    //   - `pad_only` 只要求本层支撑外缘能擦（environment_ok + 上方窗口不被压住），不依赖阳台台阶。
    // 短涂胶跳过层只要有擦料台候选就落 pad；阳台台阶仍只从 `feasible` 分配。
    // 同层最多一处：pad/wipe 优先占用本层 z，第二遍台阶跳过已占用层。
    for (ti, lz, short_skip) in targets {
        let Some(target_layer) = layers.get(ti) else {
            continue;
        };
        let mut feasible: Vec<Feasible> = Vec::new();
        let mut pad_only: Vec<Feasible> = Vec::new();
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
                            &geom,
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
                            params,
                            &geom,
                            &mut scratch,
                        ) {
                            feasible.push(f);
                        } else if short_skip
                            && above_layers_clear(
                                &layers,
                                &extras,
                                ti,
                                lz,
                                p,
                                n,
                                t,
                                &geom,
                                &mut scratch,
                            )
                        {
                            // 阳台叠不出，但本层支撑外缘可擦：独立候选，不要求下方台阶。
                            pad_only.push(Feasible {
                                openness: outward_openness(
                                    &layers,
                                    ti,
                                    lz,
                                    &[],
                                    p,
                                    n,
                                    t,
                                    &geom,
                                    &mut scratch,
                                ),
                                turn,
                                p,
                                n,
                                t,
                                k: 0,
                                steps: Vec::new(),
                            });
                        }
                    }
                }
                s += SAMPLE_STEP_MM;
            }
        }
        let reduce_best = |cands: Vec<Feasible>| {
            cands.into_iter().reduce(|best, cand| {
                if feasible_better(&cand, &best) {
                    cand
                } else {
                    best
                }
            })
        };
        let best_balcony = reduce_best(feasible);
        let best_pad_only = reduce_best(pad_only);
        // 擦料台落点优先与阳台同点（两者可同层并存），否则退回纯擦料候选。
        let pad_point = best_balcony.as_ref().or(best_pad_only.as_ref());
        let flow_target = target_layer.support_flow * params.extrude_scale;
        if let Some(loc) = pad_point {
            let points = wipe_points(loc.p, loc.n, loc.t, params);
            let wipe_len = polyline_length(&points);
            if wipe_len > 1e-6 {
                let wipe = WipeSegment {
                    points,
                    layer_z: lz,
                    purge_e: math_round(flow_target * wipe_len, 5),
                };
                if short_skip {
                    plan.pads_by_layer.insert(z_key(lz), PadSegment { wipe });
                } else if best_balcony.is_some() {
                    // 离塔擦料线仍以阳台可行性为前提（打塔片的层不用短涂胶擦料台）。
                    plan.wipes_by_layer.insert(z_key(lz), wipe);
                }
                occupied.insert(z_key(lz));
                extras[ti].push(zone_corners(
                    loc.p,
                    loc.n,
                    loc.t,
                    -params.wipe_inside,
                    params.wipe_length,
                    params.wipe_avoid_half(),
                ));
            }
        }
        if let Some(best) = best_balcony {
            chosen.push(best);
        }
    }

    // 第二遍：下方台阶只能占用尚未落计划的层；每层最多一处。
    for best in chosen {
        let mut survivors: Vec<(usize, f64)> = Vec::new();
        for &(li, sz, _, _) in &best.steps {
            if occupied.contains(&z_key(sz)) {
                continue;
            }
            if !footprint_free(
                &layers[li],
                &extras[li],
                best.p,
                best.n,
                best.t,
                &geom,
                &mut scratch,
            ) || !model_zone_clear(&layers[li], best.p, best.n, best.t, &geom, &mut scratch)
                || !inner_support_ok(
                    &layers[li],
                    &extras[li],
                    best.p,
                    best.n,
                    best.t,
                    &geom,
                    &mut scratch,
                )
            {
                continue;
            }
            survivors.push((li, sz));
        }
        let k = survivors.len();
        for (idx, &(li, sz)) in survivors.iter().enumerate() {
            let line_count = k - idx;
            let reach = step_reach_for(line_count, k, params.balcony_length);
            let flow = (layers[li].support_flow * params.extrude_scale).clamp(0.001, 0.2);
            plan.steps_by_layer
                .entry(z_key(sz))
                .or_default()
                .push(BalconyStep {
                    layer_z: sz,
                    point: best.p,
                    normal: best.n,
                    tangent: best.t,
                    line_count,
                    reach,
                    inside: params.balcony_inside,
                    flow_per_mm: flow,
                });
            occupied.insert(z_key(sz));
            extras[li].push(zone_corners(
                best.p,
                best.n,
                best.t,
                -params.balcony_inside,
                reach,
                line_span_half(line_count, params.line_spacing, params.line_width) + 0.30,
            ));
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::postproc::compact_tower::CompactLayer;
    use crate::postproc::tower::TowerSlice;

    #[derive(Clone, Copy, PartialEq)]
    enum Extra {
        None,
        BlockLeftWall,
        ModelAboveLeft,
    }

    fn layer_lines(z: f64, extra: Extra) -> Vec<String> {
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
        if extra == Extra::BlockLeftWall {
            lines.push("G1 X88.5 Y90".to_string());
            lines.push("G1 X88.5 Y95 E0.5".to_string());
        }
        if extra == Extra::ModelAboveLeft && (z - 1.4).abs() < 1e-6 {
            // 目标层 1.2 上方 0.2mm 的左墙外侧放一段模型，挡住贴模型的位置。
            lines.push("G1 X87.5 Y91.5".to_string());
            lines.push("G1 X90.5 Y93.5 E0.5".to_string());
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

    fn fixture_lines(extra: Extra) -> Vec<String> {
        let mut lines: Vec<String> = vec![
            "; enable_wrapping_detection = 0".to_string(),
            "; printable_area = 0x0,256x0,256x256,0x256".to_string(),
            "; config_block_end".to_string(),
        ];
        for i in 1..=10 {
            lines.extend(layer_lines(i as f64 * 0.2, extra));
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
                short_glue_skip: false,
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

    fn default_params() -> SupportParams {
        SupportParams {
            balcony_enabled: true,
            layers: 5,
            balcony_length: 2.0,
            balcony_inside: 0.3,
            wipe_length: 2.0,
            wipe_inside: 0.3,
            min_height: 0.0,
            line_width: 0.42,
            line_spacing: 0.38,
            wipe_shape: WipeShape::I,
            wipe_width: 1.6,
            extrude_scale: 1.0,
        }
    }

    #[test]
    fn plans_balcony_steps_and_top_wipe() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let params = default_params();
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(1.2))
            .expect("目标层应有回擦线");
        let len = polyline_length(&wipe.points);
        assert!(
            (len - (params.wipe_inside + params.wipe_length)).abs() < 0.01,
            "回擦线总长应=内嵌+外伸：{len}"
        );
        // 下方 5 层 0.2..1.0 各有一级台阶；自下而上线数 1..5、外伸从底到配置长度。
        for (i, z) in (1..=5).map(|i| (i, i as f64 * 0.2)) {
            let steps = plan
                .steps_by_layer
                .get(&z_key(z))
                .unwrap_or_else(|| panic!("z={z} 应有台阶"));
            assert_eq!(steps.len(), 1);
            assert_eq!(steps[0].line_count, i);
            assert!((steps[0].inside - params.balcony_inside).abs() < 1e-9);
            let want_reach = step_reach_for(i, 5, params.balcony_length);
            assert!(
                (steps[0].reach - want_reach).abs() < 1e-9,
                "z={z} reach={} 期望 {want_reach}",
                steps[0].reach
            );
        }
        assert_eq!(plan.steps_by_layer.len(), 5);
    }

    #[test]
    fn needs_at_least_two_lower_support_layers() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        // 目标层 0.4 下面只有一层 0.2，开阳台凑不够 2 层 → 不规划。
        let schedule = schedule_with_target(&layers, 0.4);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        assert!(plan.wipes_by_layer.is_empty());
        assert!(plan.steps_by_layer.is_empty());
    }

    #[test]
    fn short_glue_skip_plans_pad_even_without_balcony_steps() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        // 目标层 0.4 下面只有一层 0.2，阳台叠不出（steps 仍需 ≥2 层），
        // 但短涂胶跳过层的擦料台与阳台解耦，只要有支撑外缘就应独立规划。
        let mut schedule = schedule_with_target(&layers, 0.4);
        mark_target(&mut schedule, 0.4, true);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        assert!(
            plan.pads_by_layer.contains_key(&z_key(0.4)),
            "短涂胶跳过层即使叠不出阳台也应规划擦料台"
        );
        assert!(plan.steps_by_layer.is_empty(), "阳台仍按 ≥2 层判据不叠");
    }

    #[test]
    fn balcony_off_plans_only_single_wipe_without_lower_layers() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 0.4);
        let params = SupportParams {
            balcony_enabled: false,
            balcony_inside: 0.0,
            wipe_length: 1.5,
            wipe_inside: 0.4,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        assert!(plan.steps_by_layer.is_empty());
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(0.4))
            .expect("关阳台后即使没有下层支撑也应规划单线");
        let len = polyline_length(&wipe.points);
        assert!((len - 1.9).abs() < 0.01, "单线总长=0.4+1.5：{len}");
    }

    #[test]
    fn custom_balcony_layers_and_length_are_respected() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let params = SupportParams {
            layers: 3,
            balcony_length: 2.0,
            balcony_inside: 0.5,
            wipe_length: 1.5,
            wipe_inside: 0.4,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        assert_eq!(plan.steps_by_layer.len(), 3);
        for (i, z) in (1..=3).map(|i| (i, i as f64 * 0.2 + 0.4)) {
            let step = &plan.steps_by_layer[&z_key(z)][0];
            assert_eq!(step.line_count, i);
            assert!((step.inside - 0.5).abs() < 1e-9);
            assert!((step.reach - step_reach_for(i, 3, 2.0)).abs() < 1e-9);
        }
        let wipe = &plan.wipes_by_layer[&z_key(1.2)];
        let len = polyline_length(&wipe.points);
        assert!((len - 1.9).abs() < 0.01);
    }

    #[test]
    fn skips_layers_close_to_compacted_tower_height() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let params = SupportParams {
            min_height: 20.0,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        assert!(plan.wipes_by_layer.is_empty());
        assert!(plan.steps_by_layer.is_empty());

        let params = SupportParams {
            min_height: 1.2,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        assert!(plan.wipes_by_layer.contains_key(&z_key(1.2)));
    }

    #[test]
    fn avoids_blocked_side() {
        let lines = fixture_lines(Extra::BlockLeftWall);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(1.2))
            .expect("左侧被堵后应换到其他边");
        let first = wipe.points[0];
        let last = *wipe.points.last().unwrap();
        assert!(
            first[0] > 89.0 && last[0] > 89.0,
            "回擦不能朝被模型墙堵住的左侧：{:?} -> {:?}",
            first,
            last
        );
        assert_eq!(plan.steps_by_layer.len(), 5);
        assert!(
            plan.steps_by_layer
                .values()
                .all(|steps| { steps.iter().all(|s| s.point[0] > 89.0) })
        );
    }

    #[test]
    fn avoids_model_above_balcony() {
        let lines = fixture_lines(Extra::ModelAboveLeft);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(1.2))
            .expect("左墙上方被模型挡住时应换到其他边");
        let first = wipe.points[0];
        let last = *wipe.points.last().unwrap();
        assert!(
            first[0] > 90.0 && last[0] > 90.0,
            "不能把阳台放在上方紧贴模型的左墙：{:?} -> {:?}",
            first,
            last
        );
    }

    #[test]
    fn avoids_model_between_step_layers() {
        let mut lines: Vec<String> = vec![
            "; enable_wrapping_detection = 0".to_string(),
            "; printable_area = 0x0,256x0,256x256,0x256".to_string(),
            "; config_block_end".to_string(),
        ];
        for i in 1..=10 {
            let z = i as f64 * 0.2;
            lines.extend(layer_lines(z, Extra::None));
            if i == 5 {
                lines.extend(
                    [
                        "; CHANGE_LAYER",
                        "; Z_HEIGHT: 1.1",
                        "; LAYER_HEIGHT: 0.1",
                        "; FEATURE: Outer wall",
                        "G1 Z1.100",
                        "G1 X60 Y50",
                        "G1 X60 Y50 E0.5",
                        "G1 X62 Y50 E0.5",
                        "G1 X87.5 Y91.5",
                        "G1 X90.5 Y93.5 E0.5",
                    ]
                    .iter()
                    .map(|s| (*s).to_string()),
                );
            }
        }
        let layers = vec![0.2, 0.4, 0.6, 0.8, 1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0];
        let schedule = schedule_with_target(&layers, 1.2);
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        let wipe = plan
            .wipes_by_layer
            .get(&z_key(1.2))
            .expect("左墙夹层被模型挡住时应换到其他边");
        let first = wipe.points[0];
        let last = *wipe.points.last().unwrap();
        assert!(
            first[0] > 90.0 && last[0] > 90.0,
            "不能把阳台放在夹层里有模型的左墙：{:?} -> {:?}",
            first,
            last
        );
    }

    #[test]
    fn u_shape_plans_serpentine_covering_width() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let params = SupportParams {
            wipe_shape: WipeShape::U,
            wipe_width: 1.6,
            line_spacing: 0.38,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        let wipe = &plan.wipes_by_layer[&z_key(1.2)];
        // W=1.6 / S=0.38 → 5 列，蛇形 10 个点。
        assert_eq!(wipe.points.len(), 10, "U 型蛇形点数：{:?}", wipe.points);
        let ys: Vec<f64> = wipe.points.iter().map(|p| p[1]).collect();
        let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let span = 4.0 * 0.38;
        assert!(
            (max_y - min_y - span).abs() < 1e-6,
            "横向宽度应按线距铺开：{min_y}..{max_y}"
        );
        // 5 条横向长线各 (inside+length)，加上 4 条沿墙短连接各一个 spacing。
        let want_len = 5.0 * (params.wipe_inside + params.wipe_length) + 4.0 * 0.38;
        assert!(
            (polyline_length(&wipe.points) - want_len).abs() < 1e-6,
            "总长不符：{}",
            polyline_length(&wipe.points)
        );
        // 长线（内嵌+外伸）与短连接（线距）交替，相邻长线方向相反（蛇形来回）。
        let seg_len = |i: usize| {
            let (a, b) = (wipe.points[i], wipe.points[i + 1]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        };
        let long = params.wipe_inside + params.wipe_length;
        for i in 0..9 {
            let want = if i % 2 == 0 { long } else { 0.38 };
            assert!(
                (seg_len(i) - want).abs() < 1e-6,
                "第 {i} 段长度不符：{}",
                seg_len(i)
            );
        }
        let v0 = [
            wipe.points[1][0] - wipe.points[0][0],
            wipe.points[1][1] - wipe.points[0][1],
        ];
        let v2 = [
            wipe.points[3][0] - wipe.points[2][0],
            wipe.points[3][1] - wipe.points[2][1],
        ];
        assert!(v0[0] * v2[0] + v0[1] * v2[1] < 0.0, "相邻长线应反向折返");
        assert!(
            wipe.purge_e > 0.1,
            "折线总挤出应随总长增加：{}",
            wipe.purge_e
        );
    }

    #[test]
    fn extrude_scale_scales_flow_and_zero_length_skips() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let schedule = schedule_with_target(&layers, 1.2);
        let base = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        let scaled_params = SupportParams {
            extrude_scale: 2.0,
            ..default_params()
        };
        let scaled = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &scaled_params);
        let w0 = &base.wipes_by_layer[&z_key(1.2)];
        let w2 = &scaled.wipes_by_layer[&z_key(1.2)];
        assert!(
            (w2.purge_e - 2.0 * w0.purge_e).abs() < 1e-4,
            "倍率应作用在挤出量上"
        );
        let s0 = &base.steps_by_layer[&z_key(1.0)][0];
        let s2 = &scaled.steps_by_layer[&z_key(1.0)][0];
        assert!((s2.flow_per_mm - 2.0 * s0.flow_per_mm).abs() < 1e-9);

        // 外伸与内嵌都为 0 ⇒ 没有可打的擦料线，不生成 wipe。
        let degenerate = SupportParams {
            wipe_length: 0.0,
            wipe_inside: 0.0,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &degenerate);
        assert!(!plan.wipes_by_layer.contains_key(&z_key(1.2)));
        // 仅长度 0、保留内嵌：仍有一条贴墙短擦。
        let inside_only = SupportParams {
            wipe_length: 0.0,
            wipe_inside: 0.3,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &inside_only);
        let wipe = &plan.wipes_by_layer[&z_key(1.2)];
        assert!((polyline_length(&wipe.points) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn short_glue_skip_layer_plans_pad_instead_of_leave_wipe() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let mut schedule = schedule_with_target(&layers, 1.2);
        let idx = schedule
            .layers
            .iter()
            .position(|l| (l.top_z - 1.2).abs() < 1e-6)
            .unwrap();
        schedule.layers[idx].slices.clear();
        schedule.layers[idx].short_glue_skip = true;
        let params = default_params();
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        assert!(
            !plan.wipes_by_layer.contains_key(&z_key(1.2)),
            "跳过塔的层没有离塔行，不能挂离塔擦料"
        );
        let pad = plan
            .pads_by_layer
            .get(&z_key(1.2))
            .expect("跳过塔的层应规划支撑擦料台");
        assert_eq!(pad.wipe.points.len(), 2);
        assert_eq!(plan.steps_by_layer.len(), 5, "擦料台下方仍应叠小阳台");
    }

    fn mark_target(schedule: &mut CompactSchedule, z: f64, skip: bool) {
        let idx = schedule
            .layers
            .iter()
            .position(|l| (l.top_z - z).abs() < 1e-6)
            .unwrap_or_else(|| panic!("缺目标层 z={z}"));
        let layer = &mut schedule.layers[idx];
        layer.retained = true;
        layer.short_glue_skip = skip;
        layer.slices = if skip {
            Vec::new()
        } else {
            vec![TowerSlice {
                z: 0.0,
                height: 1.0,
            }]
        };
    }

    #[test]
    fn glued_layers_share_one_balcony_per_layer() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let mut schedule = schedule_with_target(&layers, 0.6);
        for z in [0.6, 0.8, 1.0, 1.2] {
            mark_target(&mut schedule, z, true);
        }
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &default_params());
        for z in [0.6, 0.8, 1.0, 1.2] {
            assert!(
                plan.pads_by_layer.contains_key(&z_key(z)),
                "跳过塔层 z={z} 应有擦料台"
            );
            assert!(
                !plan.steps_by_layer.contains_key(&z_key(z)),
                "已落擦料台的层不能再叠台阶 z={z}"
            );
        }
        let mut counts: HashMap<i64, usize> = HashMap::new();
        for key in plan
            .steps_by_layer
            .keys()
            .chain(plan.wipes_by_layer.keys())
            .chain(plan.pads_by_layer.keys())
        {
            *counts.entry(*key).or_default() += 1;
        }
        assert!(
            counts.values().all(|&n| n == 1),
            "同一 Z 层只允许一处阳台/擦料台：{counts:?}"
        );
        assert!(
            plan.steps_by_layer.values().all(|steps| steps.len() <= 1),
            "同层也不能并行两个台阶"
        );
    }

    #[test]
    fn steps_recomputed_after_layer_claimed_by_pad() {
        let lines = fixture_lines(Extra::None);
        let layers: Vec<f64> = (1..=10).map(|i| i as f64 * 0.2).collect();
        let mut schedule = schedule_with_target(&layers, 1.0);
        mark_target(&mut schedule, 1.0, true);
        mark_target(&mut schedule, 1.4, false);
        let params = SupportParams {
            layers: 3,
            ..default_params()
        };
        let plan = build_balcony_plan(&lines, &schedule, &box4(), &tower(), &params);
        assert!(plan.pads_by_layer.contains_key(&z_key(1.0)));
        assert!(plan.wipes_by_layer.contains_key(&z_key(1.4)));
        assert!(
            !plan.steps_by_layer.contains_key(&z_key(1.0)),
            "1.0 已被本层擦料台占用，1.4 目标的下方台阶必须跳过该层"
        );
        assert!(
            plan.steps_by_layer.contains_key(&z_key(0.8)),
            "1.0 目标自己的下方台阶 0.8 应保留"
        );
        let step = &plan.steps_by_layer[&z_key(1.2)][0];
        assert_eq!(
            step.line_count, 1,
            "去掉被占用层后只剩 1 层存活，应按 1 条臂重算"
        );
        assert!(
            (step.reach - 2.0).abs() < 1e-9,
            "去掉被占用层后唯一存活层外伸应重算到配置长度：{}",
            step.reach
        );
        assert!(
            plan.steps_by_layer.values().all(|steps| steps.len() <= 1),
            "同一层只允许一个台阶"
        );
    }

    #[test]
    fn line_width_is_derived_from_nozzle_diameter_and_length_ranges_to_ten() {
        assert!((line_width_for_nozzle(0.4) - 0.42).abs() < 1e-9);
        assert!((line_width_for_nozzle(0.2) - 0.21).abs() < 1e-9);
        assert!((line_width_for_nozzle(0.6) - 0.63).abs() < 1e-9);
        let tower = crate::ir::TowerIr {
            no_sparse_support_balcony: true,
            no_sparse_support_balcony_length: 10.0,
            no_sparse_support_wipe_length: 9.5,
            no_sparse_support_balcony_layers: 5,
            ..Default::default()
        };
        let p = SupportParams::from_tower(&tower, 0.2);
        assert!((p.line_width - 0.21).abs() < 1e-9);
        assert!((p.balcony_length - 10.0).abs() < 1e-9);
        assert!((p.wipe_length - 9.5).abs() < 1e-9);
        // 0.2 喷嘴线距按 0.4 基准等比缩到 0.19（≤ 线宽 0.21，搭接成片）。
        assert!((p.line_spacing - 0.19).abs() < 1e-9);
        assert_eq!(p.wipe_shape, WipeShape::I);
    }

    /// 0.4 基准逐字节等价：任何派生函数在 0.4 下都返回基准值，保证既有黄金快照不回归。
    #[test]
    fn nozzle_derivation_is_identity_at_0_4() {
        assert!((nozzle_scale(0.4) - 1.0).abs() < 1e-12);
        assert!((extrude_compensation_for_nozzle(0.4) - 1.0).abs() < 1e-12);
        assert!((line_spacing_for_nozzle(0.38, 0.4) - 0.38).abs() < 1e-12);
        assert!((wipe_width_for_nozzle(1.6, 0.4) - 1.6).abs() < 1e-12);

        let tower = crate::ir::TowerIr {
            no_sparse_support_line_spacing: 0.38,
            no_sparse_support_wipe_width: 1.6,
            no_sparse_support_extrude_scale: 1.0,
            no_sparse_support_wipe_shape: "u".into(),
            no_sparse_support_wipe_length: 2.0,
            no_sparse_support_wipe_inside: 0.3,
            no_sparse_support_balcony: true,
            no_sparse_support_balcony_length: 2.0,
            no_sparse_support_balcony_inside: 0.3,
            ..Default::default()
        };
        let p = SupportParams::from_tower(&tower, 0.4);
        assert!((p.line_width - 0.42).abs() < 1e-12);
        assert_eq!(p.line_spacing, 0.38);
        assert_eq!(p.wipe_width, 1.6);
        assert_eq!(p.extrude_scale, 1.0);
        assert_eq!(p.wipe_length, 2.0);
        assert_eq!(p.wipe_inside, 0.3);
        assert_eq!(p.balcony_length, 2.0);
        assert_eq!(p.balcony_inside, 0.3);
    }

    /// 全喷嘴搭接不变量：线距 < 线宽（相邻线互相搭接成连续片），U 型列数恒定，
    /// 径向长度保留基准 mm，小喷嘴有挤出补偿而大喷嘴不放大挤出。
    #[test]
    fn nozzle_derivation_keeps_overlap_and_lanes_across_nozzles() {
        let tower = crate::ir::TowerIr {
            no_sparse_support_line_spacing: 0.38,
            no_sparse_support_wipe_width: 1.6,
            no_sparse_support_extrude_scale: 1.0,
            no_sparse_support_wipe_shape: "u".into(),
            no_sparse_support_wipe_length: 2.0,
            no_sparse_support_wipe_inside: 0.3,
            no_sparse_support_balcony: true,
            no_sparse_support_balcony_length: 2.0,
            no_sparse_support_balcony_inside: 0.3,
            ..Default::default()
        };
        let p = SupportParams::from_tower(&tower, 0.4);
        let ref_lanes = (p.wipe_width / p.line_spacing).floor() as usize + 1;

        for nozzle in [0.2, 0.4, 0.6, 0.8] {
            let q = SupportParams::from_tower(&tower, nozzle);
            assert!(
                q.line_spacing < q.line_width,
                "nozzle={nozzle} 线距 {} 必须小于线宽 {} 才搭接成片",
                q.line_spacing,
                q.line_width
            );
            let lanes = (q.wipe_width / q.line_spacing).floor() as usize + 1;
            assert_eq!(lanes, ref_lanes, "nozzle={nozzle} U 型列数须恒定");
            assert_eq!(q.wipe_length, 2.0, "径向长度保留基准 mm");
            assert_eq!(q.wipe_inside, 0.3, "径向内嵌保留基准 mm");
            assert_eq!(q.balcony_length, 2.0, "阳台外伸保留基准 mm");
            assert_eq!(q.balcony_inside, 0.3, "阳台内嵌保留基准 mm");
        }

        let p02 = SupportParams::from_tower(&tower, 0.2);
        let p04 = SupportParams::from_tower(&tower, 0.4);
        let p06 = SupportParams::from_tower(&tower, 0.6);
        let p08 = SupportParams::from_tower(&tower, 0.8);
        assert!((p02.line_spacing - 0.19).abs() < 1e-9);
        assert!((p02.wipe_width - 0.8).abs() < 1e-9);
        assert!(p02.extrude_scale > 1.0, "0.2 需补偿挤出");
        assert_eq!(p04.extrude_scale, 1.0);
        assert_eq!(p06.extrude_scale, 1.0, "0.6 不放大挤出");
        assert_eq!(p08.extrude_scale, 1.0, "0.8 不放大挤出");

        // 0.2 下 U 型擦料线总挤出量应高于未补偿（补偿确实补足了料量），
        // 且单线等效宽度 ≤ 1.25×线宽不过挤。
        let points = wipe_points([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], &p02);
        let wipe_len = polyline_length(&points);
        let compensated_e = p02.extrude_scale * 0.0078 * wipe_len;
        let uncompensated_e = 1.0 * 0.0078 * wipe_len;
        assert!(compensated_e > uncompensated_e);
        let equiv_width = compensated_e / wipe_len * 2.405 / 0.1;
        assert!(
            equiv_width <= 1.25 * p02.line_width,
            "0.2 擦料线等效宽度 {equiv_width} 不应超过 1.25×线宽 {}",
            p02.line_width
        );
    }

    /// 规划/行流状态机两处 line_spacing 派生同源，避免分叉。
    #[test]
    fn style_line_spacing_matches_support_params() {
        for nozzle in [0.2, 0.4, 0.6, 0.8] {
            let toml = crate::ir::TowerIr {
                no_sparse_support_line_spacing: 0.38,
                ..Default::default()
            };
            let p = SupportParams::from_tower(&toml, nozzle);
            assert_eq!(
                line_spacing_for_nozzle(toml.no_sparse_support_line_spacing, nozzle),
                p.line_spacing,
                "nozzle={nozzle} Style 与小阳台规划的线距必须一致"
            );
        }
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
