//! **仅在模型接触区域涂胶**：把涂胶候选段裁剪到"上层模型压下来的地方"。
//!
//! # 层关系
//!
//! 涂胶写在层 N+1 的开头、涂的是层 N 的支撑面；压住支撑面的模型底面可能在更上方的层
//! （Top Z distance 与可变层高会隔出一个或多个空层/过渡层）。所以不能按涂胶块所在层查
//! 模型，而是以支撑面层 `support_z` 为基准，在 Z 更高的层里向上找**第一个与支撑路径
//! 真实接触的模型层**；找不到则整层不涂（没有模型接触的支撑面不涂胶）。
//!
//! # 判据
//!
//! ```text
//! 接触区 = 上层模型挤出（含 G2/G3 圆弧）∩ 支撑挤出路径（G1 直线与 G2/G3 圆弧）
//! ```
//!
//! 挤出线自身有线宽：中心线采样点到模型胶囊（直线胶囊 / 圆弧弦胶囊）的距离
//! ≤ 两半线宽之和。模型与支撑两侧都按 `SAMPLE_MM` 采样、二分精修。
//!
//! # 输出
//!
//! 只删改涂胶移动（带 E 的 G1 直线与 G2/G3 圆弧；Support ironing 的 `E0` 也算：
//! 熨烫路径不挤出但仍是涂胶线）：整段接触原样保留，部分接触按参数区间
//! 切开（直线重算端点，圆弧重算相对新起点的 I/J 并保留方向），E 按长度分摊；非接触区
//! 不输出。保留段与上一段不连续时，在它前面插 [`MARKER_ZJUMP_START`] 与空走
//! `travel_move`。笔位（pen）跟随所有移动（含空走、被删除的移动终点与圆弧终点）。
//!
//! 开关关闭时 [`clip_iface`] 不调用；模型侧与支撑侧都按同一份 G-code 事实索引。

use std::collections::HashMap;

use crate::gcode::{MARKER_ZJUMP_START, extract_coord, format_float, has_slicer_comment_prefix};

use super::ZKey;
use super::arc_geom::{ArcPath, from_gcode};

/// 采样步长（mm）。与 `edge_band` 同一量级，足够抓住接触区边界。
const SAMPLE_MM: f64 = 0.1;
/// 单段采样上限，防止一条超长移动把内存吃爆。
const MAX_SAMPLES: usize = 4000;
/// 二分精修次数。
const BISECT_STEPS: usize = 20;
/// 参数区间的容差：小于它的首尾 gap 视为贴边（整段保留）。
const EPS_T: f64 = 1e-6;
/// 模型圆弧离散成弦胶囊的弦长上限（mm）与单弧段数上限。
const ARC_CHORD_MM: f64 = 0.25;
const ARC_MAX_SEGMENTS: usize = 512;
/// Z 层比较的浮点容差。
const Z_EPS: f64 = 1e-9;

/// 一条带线宽的挤出段（胶囊）。端点为中心线，半径为半线宽。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Capsule {
    from: (f64, f64),
    to: (f64, f64),
    half_width: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
}

impl Capsule {
    fn new(from: (f64, f64), to: (f64, f64), half_width: f64) -> Self {
        Self {
            from,
            to,
            half_width,
            min_x: from.0.min(to.0),
            max_x: from.0.max(to.0),
            min_y: from.1.min(to.1),
            max_y: from.1.max(to.1),
        }
    }
}

/// 一层的挤出事实：模型胶囊（判定用）+ 支撑线宽（膨胀半径用）+ 模型总 bbox。
pub(crate) struct ExtrusionLayer {
    pub(crate) model: Vec<Capsule>,
    support_half_width: f64,
    /// 模型胶囊总包围盒 `(min_x, max_x, min_y, max_y)`；无模型时为 `None`。
    bbox: Option<(f64, f64, f64, f64)>,
}

impl ExtrusionLayer {
    fn new(support_half_width: f64) -> Self {
        Self {
            model: Vec::new(),
            support_half_width,
            bbox: None,
        }
    }

    fn push(&mut self, capsule: Capsule) {
        /* 层 bbox 把胶囊半宽也包进去：早退比较只需再膨胀 support_half */
        let reach = capsule.half_width;
        let (min_x, max_x, min_y, max_y) = (
            capsule.min_x - reach,
            capsule.max_x + reach,
            capsule.min_y - reach,
            capsule.max_y + reach,
        );
        let (min_x, max_x, min_y, max_y) = match self.bbox {
            Some(b) => (
                b.0.min(min_x),
                b.1.max(max_x),
                b.2.min(min_y),
                b.3.max(max_y),
            ),
            None => (min_x, max_x, min_y, max_y),
        };
        self.bbox = Some((min_x, max_x, min_y, max_y));
        self.model.push(capsule);
    }
}

/// 按 Z 排好序的层挤出索引（预扫描一遍全文建立）。
pub(crate) struct ContactIndex {
    by_z: HashMap<ZKey, ExtrusionLayer>,
    sorted_z: Vec<f64>,
}

impl ContactIndex {
    /// 支撑面层 `support_z` 的支撑半宽（缺省 `nozzle * 1.1 / 2`）。
    pub(crate) fn support_half(&self, support_z: f64, nozzle_diameter: f64) -> f64 {
        let default_half = nozzle_diameter * 1.1 / 2.0;
        let half = self
            .by_z
            .get(&ZKey(support_z))
            .map(|l| l.support_half_width)
            .unwrap_or(default_half);
        half.max(nozzle_diameter / 2.0)
    }
}

/// 预扫描一层层挤出，建按层索引。仅在开关开启时调用。
///
/// G1 与 G2/G3 挤出都进模型胶囊：圆弧按 [`ARC_CHORD_MM`] 弦采样成若干胶囊；
/// 支撑侧只统计线宽（膨胀半径用）。所有带 XY 的 G1/G2/G3 移动都推进笔位（含空走），
/// 无 XY 的 Z 螺旋弧不推进 XY 笔位。
pub(crate) fn build_index(content: &[String], nozzle_diameter: f64) -> ContactIndex {
    let default_half = nozzle_diameter * 1.1 / 2.0;
    let mut layers: HashMap<ZKey, ExtrusionLayer> = HashMap::new();
    let mut support_widths: HashMap<ZKey, (f64, usize)> = HashMap::new();
    let mut z = 0.0f64;
    let mut line_width = nozzle_diameter * 1.1;
    let mut in_support = false;
    /* feature 注释只出现在段首，挤出行本身不带它 —— 必须记住当前段的类型 */
    let mut in_model = false;
    let mut pen: Option<(f64, f64)> = None;

    for line in content {
        let t = line.trim();
        if has_slicer_comment_prefix(t, "Z_HEIGHT: ") {
            if let Some(n) = parse_num(t) {
                z = n;
                pen = None;
            }
            continue;
        }
        if has_slicer_comment_prefix(t, "LINE_WIDTH: ") {
            if let Some(n) = parse_num(t) {
                if n > 0.0 {
                    line_width = n;
                }
            }
            continue;
        }
        if has_slicer_comment_prefix(t, "FEATURE: ") {
            in_support = crate::gcode::is_support_material_feature(t);
            in_model = is_model_feature(t);
            continue;
        }
        let is_arc = t.starts_with("G2 ") || t.starts_with("G3 ");
        let is_line = t.starts_with("G1 ") && !t.starts_with("G1 F");
        if !is_arc && !is_line {
            continue;
        }
        let bytes = t.as_bytes();
        let x = extract_coord(bytes, b'X');
        let y = extract_coord(bytes, b'Y');
        let e = extract_e(t);
        let extruding = e.is_some_and(|v| v > 0.0);

        if is_arc {
            let clockwise = t.starts_with("G2 ");
            let Some(from) = pen else {
                let (Some(x), Some(y)) = (x, y) else { continue };
                pen = Some((x, y));
                if extruding {
                    if in_support {
                        add_support_width(&mut support_widths, z, line_width);
                    } else if in_model {
                        layers
                            .entry(ZKey(z))
                            .or_insert_with(|| ExtrusionLayer::new(default_half))
                            .push(Capsule::new((x, y), (x, y), line_width / 2.0));
                    }
                }
                continue;
            };
            let i = extract_coord(bytes, b'I');
            let j = extract_coord(bytes, b'J');
            let turns = extract_coord(bytes, b'P');
            let arc = from_gcode(from, x, y, i, j, clockwise, turns);
            let end = arc
                .map(|a| a.end)
                .unwrap_or((x.unwrap_or(from.0), y.unwrap_or(from.1)));
            pen = Some(end);
            if !extruding {
                continue;
            }
            if in_support {
                add_support_width(&mut support_widths, z, line_width);
            } else if in_model {
                let layer = layers
                    .entry(ZKey(z))
                    .or_insert_with(|| ExtrusionLayer::new(default_half));
                match arc {
                    Some(a) => {
                        for (a0, a1) in a.chords(ARC_CHORD_MM, ARC_MAX_SEGMENTS) {
                            layer.push(Capsule::new(a0, a1, line_width / 2.0));
                        }
                    }
                    None => layer.push(Capsule::new(from, end, line_width / 2.0)),
                }
            }
            continue;
        }

        let Some((from, to)) = step_pen(pen, x, y) else {
            continue;
        };
        pen = Some(to);
        if !extruding {
            continue;
        }
        if in_support {
            add_support_width(&mut support_widths, z, line_width);
        } else if in_model {
            layers
                .entry(ZKey(z))
                .or_insert_with(|| ExtrusionLayer::new(default_half))
                .push(Capsule::new(from, to, line_width / 2.0));
        }
    }

    for (key, (sum, count)) in support_widths {
        if count > 0 {
            layers
                .entry(key)
                .or_insert_with(|| ExtrusionLayer::new(default_half))
                .support_half_width = (sum / count as f64) / 2.0;
        }
    }
    let mut sorted_z: Vec<f64> = layers.keys().map(|k| k.0).collect();
    sorted_z.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sorted_z.dedup_by(|a, b| (*a - *b).abs() <= Z_EPS);
    ContactIndex {
        by_z: layers,
        sorted_z,
    }
}

fn add_support_width(widths: &mut HashMap<ZKey, (f64, usize)>, z: f64, line_width: f64) {
    let ent = widths.entry(ZKey(z)).or_insert((0.0, 0));
    ent.0 += line_width;
    ent.1 += 1;
}

/// 模型挤出特征白名单。支撑/熨烫/塔/裙边都不算"压在支撑面上的模型"。
fn is_model_feature(line: &str) -> bool {
    if crate::gcode::is_support_material_feature(line) || crate::gcode::is_ironing_feature(line) {
        return false;
    }
    const MODEL_FEATURES: &[&str] = &[
        "Outer wall",
        "Inner wall",
        "Internal solid infill",
        "Internal infill",
        "Sparse infill",
        "Top surface",
        "Bottom surface",
        "Bridge",
        "Bridge infill",
    ];
    MODEL_FEATURES
        .iter()
        .any(|f| has_slicer_comment_prefix(line, &format!("FEATURE: {f}")))
}

/// iface 一行的解析结果（与输入行一一对应）。
enum Item {
    /// 非移动行（注释、marker、M204、`G1 F..` 等）：原样输出；含 ZJUMP 标记时复位续画标志。
    Raw { zjump: bool },
    /// 无挤出移动（空走 / 退刀）：原样输出，笔位已在预处理中推进。
    Travel,
    /// 带 E 的挤出移动（直线或圆弧）。
    Extrude(Move),
}

enum Curve {
    Line,
    Arc(ArcPath),
}

struct Move {
    from: (f64, f64),
    to: (f64, f64),
    e: f64,
    curve: Curve,
    /// 圆弧方向（G2 顺时针）；直线恒 false。
    clockwise: bool,
}

fn parse_items(iface: &[String]) -> Vec<Item> {
    let mut items = Vec::with_capacity(iface.len());
    let mut pen: Option<(f64, f64)> = None;
    for line in iface {
        let t = line.trim();
        let zjump = t.contains(MARKER_ZJUMP_START);
        let is_arc = t.starts_with("G2 ") || t.starts_with("G3 ");
        let is_g1 = t.starts_with("G1 ") && !t.starts_with("G1 F");
        if !is_arc && !is_g1 {
            items.push(Item::Raw { zjump });
            continue;
        }
        let bytes = t.as_bytes();
        let x = extract_coord(bytes, b'X');
        let y = extract_coord(bytes, b'Y');
        if x.is_none() && y.is_none() {
            items.push(Item::Raw { zjump });
            continue;
        }
        let to = (
            x.or(pen.map(|p| p.0)).unwrap_or(0.0),
            y.or(pen.map(|p| p.1)).unwrap_or(0.0),
        );
        let from = pen.unwrap_or(to);
        let e = extract_e(t);
        let mut end = to;
        let mut curve = Curve::Line;
        let mut clockwise = false;
        if is_arc {
            clockwise = t.starts_with("G2 ");
            let i = extract_coord(bytes, b'I');
            let j = extract_coord(bytes, b'J');
            let turns = extract_coord(bytes, b'P');
            if let Some(arc) = from_gcode(from, x, y, i, j, clockwise, turns) {
                end = arc.end;
                curve = Curve::Arc(arc);
            }
        }
        pen = Some(end);
        /* 带 E 且非负的移动是涂胶路径（Support ironing 的 `E0` 也在此列）；无 E 或负 E 是空走/退刀 */
        match e.filter(|v| *v >= 0.0) {
            Some(e) => items.push(Item::Extrude(Move {
                from,
                to: end,
                e,
                curve,
                clockwise,
            })),
            None => items.push(Item::Travel),
        }
    }
    items
}

/// 向上找第一个与 iface 有真实几何接触的模型层。
fn contact_layer<'a>(
    items: &[Item],
    index: &'a ContactIndex,
    support_z: f64,
    support_half: f64,
) -> Option<&'a ExtrusionLayer> {
    let mut bbox: Option<(f64, f64, f64, f64)> = None;
    for item in items {
        if let Item::Extrude(m) = item {
            let (min_x, max_x, min_y, max_y) = match &m.curve {
                Curve::Line => (
                    m.from.0.min(m.to.0),
                    m.from.0.max(m.to.0),
                    m.from.1.min(m.to.1),
                    m.from.1.max(m.to.1),
                ),
                Curve::Arc(a) => (
                    a.center.0 - a.radius,
                    a.center.0 + a.radius,
                    a.center.1 - a.radius,
                    a.center.1 + a.radius,
                ),
            };
            bbox = Some(match bbox {
                Some(b) => (
                    b.0.min(min_x),
                    b.1.max(max_x),
                    b.2.min(min_y),
                    b.3.max(max_y),
                ),
                None => (min_x, max_x, min_y, max_y),
            });
        }
    }
    let (iface_min_x, iface_max_x, iface_min_y, iface_max_y) = bbox?;
    for &z in &index.sorted_z {
        if z <= support_z + Z_EPS {
            continue;
        }
        let Some(layer) = index.by_z.get(&ZKey(z)) else {
            continue;
        };
        if layer.model.is_empty() {
            continue;
        }
        let Some((min_x, max_x, min_y, max_y)) = layer.bbox else {
            continue;
        };
        if iface_max_x < min_x - support_half
            || iface_min_x > max_x + support_half
            || iface_max_y < min_y - support_half
            || iface_min_y > max_y + support_half
        {
            continue;
        }
        for item in items {
            if let Item::Extrude(m) = item {
                if !contact_intervals(m, layer, support_half).is_empty() {
                    return Some(layer);
                }
            }
        }
    }
    None
}

/// 裁剪涂胶候选段。`support_z` 是支撑面所在层（涂胶块的 `last_layer_height`）。
pub(crate) fn clip_iface(
    iface: &[String],
    index: &ContactIndex,
    support_z: f64,
    nozzle_diameter: f64,
) -> Vec<String> {
    if iface.is_empty() {
        return Vec::new();
    }
    let items = parse_items(iface);
    let support_half = index.support_half(support_z, nozzle_diameter);
    let Some(layer) = contact_layer(&items, index, support_z, support_half) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(iface.len());
    /* 上一行是落着笔的接触挤出：下一段若从 t=0 接着，可不抬笔直接续画 */
    let mut open = false;
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Raw { zjump } => {
                if *zjump {
                    open = false;
                }
                out.push(iface[i].clone());
            }
            Item::Travel => out.push(iface[i].clone()),
            Item::Extrude(m) => {
                let ranges = contact_intervals(m, layer, support_half);
                if ranges.len() == 1 && ranges[0].0 <= EPS_T && ranges[0].1 >= 1.0 - EPS_T {
                    out.push(iface[i].clone());
                    open = true;
                    continue;
                }
                for &(t0, t1) in &ranges {
                    let e_part = m.e * (t1 - t0);
                    let start = point_at(m, t0);
                    if !(open && t0 <= EPS_T) {
                        out.push(MARKER_ZJUMP_START.to_string());
                        out.push(travel_move(start));
                    }
                    match &m.curve {
                        Curve::Arc(a) => out.push(a.sub_move_line(t0, t1, e_part, m.clockwise)),
                        Curve::Line => out.push(g1_move(point_at(m, t1), e_part)),
                    }
                    open = t1 >= 1.0 - EPS_T;
                }
                if ranges.is_empty() {
                    open = false;
                }
            }
        }
    }
    out
}

fn point_at(m: &Move, t: f64) -> (f64, f64) {
    match &m.curve {
        Curve::Line => lerp(m.from, m.to, t),
        Curve::Arc(a) => a.point_at(t),
    }
}

/// 一条挤出移动上落在接触区的参数区间列表（已按 t 升序、互不重叠）。
fn contact_intervals(m: &Move, layer: &ExtrusionLayer, support_half: f64) -> Vec<(f64, f64)> {
    let len = match &m.curve {
        Curve::Line => dist(m.from, m.to),
        Curve::Arc(a) => a.len,
    };
    if len <= 1e-9 {
        return if touches_model(m.from, layer, support_half) {
            vec![(0.0, 1.0)]
        } else {
            Vec::new()
        };
    }
    let at = |t: f64| point_at(m, t);
    let steps = ((len / SAMPLE_MM).ceil() as usize).clamp(1, MAX_SAMPLES);
    let mut ranges = Vec::new();
    let mut prev = touches_model(at(0.0), layer, support_half);
    let mut start = 0.0;
    for k in 1..=steps {
        let t = k as f64 / steps as f64;
        let cur = touches_model(at(t), layer, support_half);
        if cur != prev {
            let lo = (k - 1) as f64 / steps as f64;
            let cross = bisect(&at, lo, t, prev, layer, support_half);
            if prev {
                ranges.push((start, cross));
            }
            start = cross;
            prev = cur;
        }
    }
    if prev {
        ranges.push((start, 1.0));
    }
    ranges
}

/// 采样点是否落在任一模型胶囊内（含支撑半宽的膨胀）。
fn touches_model(p: (f64, f64), layer: &ExtrusionLayer, support_half: f64) -> bool {
    if layer.model.is_empty() {
        return false;
    }
    if let Some((min_x, max_x, min_y, max_y)) = layer.bbox {
        if p.0 < min_x - support_half
            || p.0 > max_x + support_half
            || p.1 < min_y - support_half
            || p.1 > max_y + support_half
        {
            return false;
        }
    }
    layer.model.iter().any(|m| {
        let reach = m.half_width + support_half;
        if p.0 < m.min_x - reach
            || p.0 > m.max_x + reach
            || p.1 < m.min_y - reach
            || p.1 > m.max_y + reach
        {
            return false;
        }
        point_seg_dist(p, m.from, m.to) <= reach
    })
}

fn bisect<P: Fn(f64) -> (f64, f64)>(
    point_at: &P,
    t0: f64,
    t1: f64,
    was_inside: bool,
    layer: &ExtrusionLayer,
    support_half: f64,
) -> f64 {
    let (mut lo, mut hi) = (t0, t1);
    for _ in 0..BISECT_STEPS {
        let mid = (lo + hi) / 2.0;
        if touches_model(point_at(mid), layer, support_half) == was_inside {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

fn step_pen(
    pen: Option<(f64, f64)>,
    x: Option<f64>,
    y: Option<f64>,
) -> Option<((f64, f64), (f64, f64))> {
    if x.is_none() && y.is_none() {
        return None;
    }
    let to = (
        x.or_else(|| pen.map(|p| p.0)).unwrap_or(0.0),
        y.or_else(|| pen.map(|p| p.1)).unwrap_or(0.0),
    );
    let from = pen.unwrap_or(to);
    Some((from, to))
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

fn lerp(a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn point_seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len2 = vx * vx + vy * vy;
    if len2 < 1e-12 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * vx, a.1 + t * vy))
}

fn travel_move(p: (f64, f64)) -> String {
    format!("G1 X{} Y{}", format_float(p.0), format_float(p.1))
}

fn g1_move(p: (f64, f64), e: f64) -> String {
    format!("G1 X{} Y{} E{:.5}", format_float(p.0), format_float(p.1), e)
}

/// 取 `G1`/`G2`/`G3` 行里的 E 值（`E.01111` 省前导零的写法一并认），与 `edge_band::extract_e` 同口径。
fn extract_e(line: &str) -> Option<f64> {
    let idx = line.find(" E")?;
    let rest = &line[idx + 2..];
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        .collect();
    num.parse().ok()
}

/// 从 `; XXX: 0.42` 里取第一个数（含 `.` 开头的小数写法）。
fn parse_num(line: &str) -> Option<f64> {
    let s: String = line
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+'))
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        .collect();
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(model: Vec<Capsule>, support_half: f64) -> ExtrusionLayer {
        let mut l = ExtrusionLayer::new(support_half);
        for c in model {
            l.push(c);
        }
        l
    }

    fn index_with(
        support_z: f64,
        support_half: f64,
        model_z: f64,
        model: Vec<Capsule>,
    ) -> ContactIndex {
        let mut by_z = HashMap::new();
        let mut sup = ExtrusionLayer::new(support_half);
        sup.support_half_width = support_half;
        by_z.insert(ZKey(support_z), sup);
        by_z.insert(ZKey(model_z), layer(model, support_half));
        ContactIndex {
            by_z,
            sorted_z: vec![support_z, model_z],
        }
    }

    fn line_move(from: (f64, f64), to: (f64, f64), e: f64) -> Move {
        Move {
            from,
            to,
            e,
            curve: Curve::Line,
            clockwise: false,
        }
    }

    #[test]
    fn centerlines_apart_but_extrusion_areas_overlap() {
        /* 两条平行线相隔 0.30mm；各自半宽 0.21mm ⇒ 中心线不相交但胶囊重叠 */
        let m = Capsule::new((0.0, 0.15), (10.0, 0.15), 0.21);
        let l = layer(vec![m], 0.21);
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &l, 0.21);
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].0 <= EPS_T && ranges[0].1 >= 1.0 - EPS_T);
    }

    #[test]
    fn far_apart_means_no_contact() {
        let m = Capsule::new((0.0, 3.0), (10.0, 3.0), 0.21);
        let l = layer(vec![m], 0.21);
        assert!(contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &l, 0.21).is_empty());
    }

    #[test]
    fn partial_overlap_yields_one_interval() {
        /* 模型只压住支撑段右半：x ∈ [5,10] */
        let m = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let l = layer(vec![m], 0.21);
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &l, 0.21);
        assert_eq!(ranges.len(), 1);
        /* 模型端点 x=5、两半宽合计 0.42 ⇒ 接触从 x≈4.58 起，归一化 t≈0.458 */
        assert!(ranges[0].0 > 0.45 && ranges[0].0 < 0.5, "{ranges:?}");
        assert!(ranges[0].1 >= 1.0 - EPS_T, "{ranges:?}");
    }

    #[test]
    fn two_separate_model_regions_yield_two_intervals() {
        let m1 = Capsule::new((0.0, 0.0), (2.0, 0.0), 0.21);
        let m2 = Capsule::new((8.0, 0.0), (10.0, 0.0), 0.21);
        let l = layer(vec![m1, m2], 0.21);
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &l, 0.21);
        assert_eq!(ranges.len(), 2, "{ranges:?}");
    }

    #[test]
    fn clip_splits_partial_line_and_marks_gap() {
        let m = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert!(out.iter().any(|s| s.contains(MARKER_ZJUMP_START)));
        assert!(out.iter().any(|s| s.contains("E0.5")), "{out:?}");
    }

    #[test]
    fn clip_all_contact_keeps_line_byte_identical() {
        let m = Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let iface = vec!["G1 X10 Y0 E1.00000".to_string()];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert_eq!(out, iface);
    }

    #[test]
    fn clip_no_model_layer_drops_all_strokes() {
        let idx = index_with(0.2, 0.21, 0.4, Vec::new());
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert!(out.is_empty(), "无模型接触应无输出: {out:?}");
    }

    #[test]
    fn contact_layer_skips_gap_and_unrelated_layers() {
        /* 支撑面 z=0.4：z=0.5 是无关竖条（x20-30），z=0.6 才是压在支撑面上的模型 */
        let mut by_z = HashMap::new();
        by_z.insert(ZKey(0.4), ExtrusionLayer::new(0.21));
        let mut unrelated = ExtrusionLayer::new(0.21);
        unrelated.push(Capsule::new((20.0, 0.0), (30.0, 0.0), 0.21));
        by_z.insert(ZKey(0.5), unrelated);
        let mut model = ExtrusionLayer::new(0.21);
        model.push(Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21));
        by_z.insert(ZKey(0.6), model);
        let idx = ContactIndex {
            by_z,
            sorted_z: vec![0.4, 0.5, 0.6],
        };
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, &idx, 0.4, 0.4);
        assert!(out.iter().any(|s| s.contains("E0.5")), "{out:?}");
        assert!(
            !out.iter()
                .any(|s| s == "G1 X0 Y0 E1.00000" || s == "G1 X10 Y0 E1.00000")
        );
    }

    #[test]
    fn arc_partial_contact_emits_sub_arc_with_relative_ij() {
        /* 支撑路径是一整段半圆：起点 (0,0)、圆心 (1,0)（I1 J0）、终点 (2,0)。
         * 模型胶囊只覆盖圆弧右半（x≥1 的那半圈）。 */
        let m = Capsule::new((1.0, -1.5), (1.0, 1.5), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let iface = vec![
            "G1 X0 Y0".to_string(),
            "G3 X2 Y0 I1 J0 E1.00000".to_string(),
        ];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        let arcs: Vec<&String> = out.iter().filter(|s| s.starts_with("G3 ")).collect();
        assert_eq!(arcs.len(), 1, "{out:?}");
        assert!(arcs[0].contains(" I"), "子弧必须重算 I/J: {}", arcs[0]);
        assert!(out.iter().any(|s| s == MARKER_ZJUMP_START), "{out:?}");
        /* 弧长只保留一部分 ⇒ E 变小 */
        let e: f64 = arcs[0]
            .split(" E")
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        assert!(e > 0.05 && e < 0.95, "e={e} out={out:?}");
    }

    #[test]
    fn arc_all_contact_keeps_original_line() {
        /* 模型胶囊沿整条半圆铺满（与圆弧弦采样同口径） */
        let arc = from_gcode(
            (0.0, 0.0),
            Some(2.0),
            Some(0.0),
            Some(1.0),
            Some(0.0),
            false,
            None,
        )
        .expect("圆弧");
        let model: Vec<Capsule> = arc
            .chords(0.25, 512)
            .into_iter()
            .map(|(a, b)| Capsule::new(a, b, 0.25))
            .collect();
        let idx = index_with(0.2, 0.21, 0.4, model);
        let iface = vec![
            "G1 X0 Y0".to_string(),
            "G3 X2 Y0 I1 J0 E1.00000".to_string(),
        ];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert!(
            out.contains(&"G3 X2 Y0 I1 J0 E1.00000".to_string()),
            "{out:?}"
        );
    }

    #[test]
    fn build_index_records_arc_extrusions_as_chords() {
        let content: Vec<String> = [
            "; Z_HEIGHT: 0.2",
            "; LINE_WIDTH: 0.42",
            "; FEATURE: Support interface",
            "G1 X0 Y0 E1.0",
            "G3 X10 Y0 I5 J0 E1.0",
            "; Z_HEIGHT: 0.4",
            "; FEATURE: Outer wall",
            "G1 X0 Y0 E1.0",
            "G3 X10 Y0 I5 J0 E1.0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let idx = build_index(&content, 0.4);
        let sup = idx.by_z.get(&ZKey(0.2)).expect("支撑层");
        assert!(sup.model.is_empty());
        let model_layer = idx.by_z.get(&ZKey(0.4)).expect("模型层");
        assert!(model_layer.model.len() > 2, "圆弧应采样成多段胶囊");
        let (min_x, max_x, min_y, max_y) = model_layer.bbox.expect("bbox");
        assert!(min_x <= 0.01 && max_x >= 9.99, "{min_x}..{max_x}");
        /* G3 从 (0,0) 逆时针到 (10,0) 经下半圆 */
        assert!(min_y <= -4.8 && max_y >= -0.01, "{min_y}..{max_y}");
    }

    #[test]
    fn parse_num_reads_leading_dot() {
        assert_eq!(parse_num("; LINE_WIDTH: .42"), Some(0.42));
        assert_eq!(parse_num("; Z_HEIGHT: 0.76"), Some(0.76));
    }
}
