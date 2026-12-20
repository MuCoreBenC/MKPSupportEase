//! **仅在模型接触区域涂胶**：把涂胶候选段裁剪到"上层模型压下来的地方"。
//!
//! # 层关系
//!
//! 涂胶写在层 N+1 的开头、涂的是层 N 的支撑面。以支撑面层 `support_z` 为基准，
//! 沿 Z 向上逐层找**第一个有材料的层**（模型或支撑都算材料）：
//!
//! - 该层在该点是模型 → 按模型胶囊与该点的带线宽距离判定接触（保留 / 切开）；
//! - 该层在该点是支撑（支撑叠支撑：多层支撑面、支撑界面或支撑体）→ 不涂；
//! - 上方没有任何材料（Top Z distance / 可变层高隔出的空层，或全高都无挤出）→ 不涂。
//!
//! 同一层内既有模型又有支撑（交错层）时模型优先（先查模型胶囊再查支撑胶囊）。
//! 这样多层支撑面（支撑 interface 连续叠几层）只有最顶上那一层接触模型的支撑面会涂胶。
//!
//! # 判据
//!
//! ```text
//! 接触区 = 第一个有材料层上的模型挤出（含 G2/G3 圆弧）∩ 支撑挤出路径（直线与圆弧）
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
use super::arc_geom::{ArcPath, Curve, from_gcode};
use super::path_source::PathSource;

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
    pub(crate) from: (f64, f64),
    pub(crate) to: (f64, f64),
    pub(crate) half_width: f64,
    pub(crate) min_x: f64,
    pub(crate) max_x: f64,
    pub(crate) min_y: f64,
    pub(crate) max_y: f64,
}

impl Capsule {
    pub(crate) fn new(from: (f64, f64), to: (f64, f64), half_width: f64) -> Self {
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

/// 一层的挤出事实：模型胶囊与支撑胶囊（判定用）+ 支撑线宽（膨胀半径用）+ 各自总 bbox。
pub(crate) struct ExtrusionLayer {
    pub(crate) model: Vec<Capsule>,
    pub(crate) support: Vec<Capsule>,
    support_half_width: f64,
    /// 模型胶囊总包围盒 `(min_x, max_x, min_y, max_y)`；无模型时为 `None`。
    model_bbox: Option<(f64, f64, f64, f64)>,
    /// 支撑胶囊总包围盒；无支撑挤出时为 `None`。
    support_bbox: Option<(f64, f64, f64, f64)>,
}

impl ExtrusionLayer {
    fn new(support_half_width: f64) -> Self {
        Self {
            model: Vec::new(),
            support: Vec::new(),
            support_half_width,
            model_bbox: None,
            support_bbox: None,
        }
    }

    fn push_model(&mut self, capsule: Capsule) {
        extend_bbox(&mut self.model_bbox, &capsule);
        self.model.push(capsule);
    }

    fn push_support(&mut self, capsule: Capsule) {
        extend_bbox(&mut self.support_bbox, &capsule);
        self.support.push(capsule);
    }
}

/// 把胶囊（连半宽）并进层的包围盒：早退比较只需再膨胀 support_half。
fn extend_bbox(bbox: &mut Option<(f64, f64, f64, f64)>, capsule: &Capsule) {
    let reach = capsule.half_width;
    let (min_x, max_x, min_y, max_y) = (
        capsule.min_x - reach,
        capsule.max_x + reach,
        capsule.min_y - reach,
        capsule.max_y + reach,
    );
    *bbox = Some(match *bbox {
        Some(b) => (
            b.0.min(min_x),
            b.1.max(max_x),
            b.2.min(min_y),
            b.3.max(max_y),
        ),
        None => (min_x, max_x, min_y, max_y),
    });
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

    /// 支撑面层 `support_z` 上全部支撑材料胶囊（Support interface / ironing / body 等）。
    pub(crate) fn support_capsules(&self, support_z: f64) -> Option<&[Capsule]> {
        let layer = self.by_z.get(&ZKey(support_z))?;
        if layer.support.is_empty() {
            return None;
        }
        Some(&layer.support)
    }
}

/// 预扫描一层层挤出，建按层索引。仅在开关开启时调用。
///
/// 模型与支撑都按同一套口径入胶囊（G1 与 G2/G3 挤出；圆弧按 [`ARC_CHORD_MM`] 弦采样）：
/// 模型白名单特征记 `model`，`Support*` 记 `support`（含 Support ironing 的 E0）。
/// 支撑线宽另计均值供膨胀半径用。所有带 XY 的 G1/G2/G3 移动都推进笔位（含空走），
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
        /* 带非负 E 的移动是材料（Support ironing 的 E0 也算）；无 E 或负 E 是空走/退刀 */
        let material = e.is_some_and(|v| v >= 0.0);
        let extruding = e.is_some_and(|v| v > 0.0);
        let facts = MaterialFacts {
            z,
            default_half,
            line_width,
            in_support,
            in_model,
            extruding,
            material,
        };

        if is_arc {
            let clockwise = t.starts_with("G2 ");
            let Some(from) = pen else {
                let (Some(x), Some(y)) = (x, y) else { continue };
                pen = Some((x, y));
                record_material(
                    &mut layers,
                    &mut support_widths,
                    facts,
                    (x, y),
                    (x, y),
                    None,
                );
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
            record_material(&mut layers, &mut support_widths, facts, from, end, arc);
            continue;
        }

        let Some((from, to)) = step_pen(pen, x, y) else {
            continue;
        };
        pen = Some(to);
        record_material(&mut layers, &mut support_widths, facts, from, to, None);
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

/// 记一层挤出事实需要的上下文（随行变化）。
struct MaterialFacts {
    z: f64,
    default_half: f64,
    line_width: f64,
    in_support: bool,
    in_model: bool,
    extruding: bool,
    material: bool,
}

/// 按当前特征类型把一条挤出移动记进对应层（模型白名单 → model；Support* → support）。
fn record_material(
    layers: &mut HashMap<ZKey, ExtrusionLayer>,
    support_widths: &mut HashMap<ZKey, (f64, usize)>,
    facts: MaterialFacts,
    from: (f64, f64),
    to: (f64, f64),
    arc: Option<ArcPath>,
) {
    let half = facts.line_width / 2.0;
    if facts.in_support {
        if facts.extruding {
            add_support_width(support_widths, facts.z, facts.line_width);
        }
        if facts.material {
            let layer = layers
                .entry(ZKey(facts.z))
                .or_insert_with(|| ExtrusionLayer::new(facts.default_half));
            push_curve(layer, true, from, to, arc, half);
        }
    } else if facts.in_model && facts.extruding {
        let layer = layers
            .entry(ZKey(facts.z))
            .or_insert_with(|| ExtrusionLayer::new(facts.default_half));
        push_curve(layer, false, from, to, arc, half);
    }
}

fn push_curve(
    layer: &mut ExtrusionLayer,
    support: bool,
    from: (f64, f64),
    to: (f64, f64),
    arc: Option<ArcPath>,
    half: f64,
) {
    let mut push = |a: (f64, f64), b: (f64, f64)| {
        let capsule = Capsule::new(a, b, half);
        if support {
            layer.push_support(capsule);
        } else {
            layer.push_model(capsule);
        }
    };
    match arc {
        Some(a) => {
            for (a0, a1) in a.chords(ARC_CHORD_MM, ARC_MAX_SEGMENTS) {
                push(a0, a1);
            }
        }
        None => push(from, to),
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
        "Overhang wall",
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
    Travel { to: (f64, f64) },
    /// 带 E 的挤出移动（直线或圆弧）。
    Extrude(Move),
}

struct Move {
    from: (f64, f64),
    e: f64,
    curve: Curve,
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
        let mut curve: Option<Curve> = None;
        if is_arc {
            let clockwise = t.starts_with("G2 ");
            let i = extract_coord(bytes, b'I');
            let j = extract_coord(bytes, b'J');
            let turns = extract_coord(bytes, b'P');
            if let Some(arc) = from_gcode(from, x, y, i, j, clockwise, turns) {
                end = arc.end;
                curve = Some(Curve::Arc(arc));
            }
        }
        let curve = curve.unwrap_or(Curve::Line { from, to: end });
        pen = Some(end);
        /* 带 E 且非负的移动是涂胶路径（Support ironing 的 `E0` 也在此列）；无 E 或负 E 是空走/退刀 */
        match e.filter(|v| *v >= 0.0) {
            Some(e) => items.push(Item::Extrude(Move { from, e, curve })),
            None => items.push(Item::Travel { to: end }),
        }
    }
    items
}

/// 采样点 p 正上方（Z 更高的层）第一个有材料的层：是模型 → true；是支撑 / 无材料 → false。
///
/// 每层先查模型胶囊、再查支撑胶囊：同层既有模型又有支撑（交错层）时模型优先。
/// 在该层该点没有任何材料（空层 / 其它对象区域）时继续向上找。
fn above_material_is_model(
    p: (f64, f64),
    index: &ContactIndex,
    support_z: f64,
    support_half: f64,
) -> bool {
    for &z in &index.sorted_z {
        if z <= support_z + Z_EPS {
            continue;
        }
        let Some(layer) = index.by_z.get(&ZKey(z)) else {
            continue;
        };
        if touches_capsules(p, &layer.model, layer.model_bbox, support_half) {
            return true;
        }
        if touches_capsules(p, &layer.support, layer.support_bbox, support_half) {
            return false;
        }
    }
    false
}

/// 采样点 p 所在支撑面层（含同层）向下第一个有材料的层：是模型 → true；
/// 是支撑（支撑叠支撑）→ false；该层该点无材料则继续向下；全高无材料 → false。
///
/// 宽口径：膨胀半径沿用支撑面的半宽，供**空驶/跨越**判断是否经过模型
/// （同层、下层、旁边模型都算）。
pub(crate) fn below_material_is_model(
    p: (f64, f64),
    index: &ContactIndex,
    support_z: f64,
    support_half: f64,
) -> bool {
    below_material_impl(p, index, support_z, support_half)
}

/// 收紧口径：只判断胶线中心点是否与模型胶囊**实际重叠**（不再叠加支撑半宽膨胀），
/// 避免把旁边的模型墙误判成“压模型”而让正常支撑面涂胶悬空。
pub(crate) fn below_material_is_glue_over_model(
    p: (f64, f64),
    index: &ContactIndex,
    support_z: f64,
) -> bool {
    below_material_impl(p, index, support_z, 0.0)
}

fn below_material_impl(
    p: (f64, f64),
    index: &ContactIndex,
    support_z: f64,
    extra_half: f64,
) -> bool {
    for &z in index.sorted_z.iter().rev() {
        if z > support_z + Z_EPS {
            continue;
        }
        let Some(layer) = index.by_z.get(&ZKey(z)) else {
            continue;
        };
        if touches_capsules(p, &layer.model, layer.model_bbox, extra_half) {
            return true;
        }
        if touches_capsules(p, &layer.support, layer.support_bbox, extra_half) {
            return false;
        }
    }
    false
}

/// 裁剪涂胶候选段。`support_z` 是支撑面所在层（涂胶块的 `last_layer_height`）。
#[cfg(test)]
pub(crate) fn clip_iface(
    iface: &[String],
    index: &ContactIndex,
    support_z: f64,
    nozzle_diameter: f64,
) -> Vec<String> {
    let sources = vec![PathSource::Other; iface.len()];
    clip_iface_with_sources(iface, &sources, index, support_z, nozzle_diameter).0
}

/// 带逐行来源的 [`clip_iface`]：原行与子弧继承来源，插入的跳转/空走为 `Other`。
pub(crate) fn clip_iface_with_sources(
    iface: &[String],
    sources: &[PathSource],
    index: &ContactIndex,
    support_z: f64,
    nozzle_diameter: f64,
) -> (Vec<String>, Vec<PathSource>) {
    assert_eq!(
        iface.len(),
        sources.len(),
        "clip_iface 来源长度必须与行数一致"
    );
    if iface.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let items = parse_items(iface);
    let support_half = index.support_half(support_z, nozzle_diameter);
    let source_at = |idx: usize| sources.get(idx).copied().unwrap_or(PathSource::Other);
    let mut out = Vec::with_capacity(iface.len());
    let mut out_source = Vec::with_capacity(iface.len());
    /* 上一行是落着笔的接触挤出：下一段若从 t=0 接着，可不抬笔直接续画 */
    let mut open = false;
    /*
     * 输出笔位：只看已经真正写进 out 的移动。被裁掉的挤出会改变 open，
     * 但不会改变输出笔位；完整保留一行前必须确认输出笔位就在它的真实起点，
     * 否则前面的圆弧被裁掉后，这条 G1 会从旧笔位直接连到新终点（虚假斜线）。
     * 坐标按 G-code 三位小数格式落盘，容差取 1e-3 mm。
     */
    let mut out_pen: Option<(f64, f64)> = None;
    let mut kept_any = false;
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Raw { zjump } => {
                if *zjump {
                    open = false;
                }
                out.push(iface[i].clone());
                out_source.push(source_at(i));
            }
            Item::Travel { to } => {
                out.push(iface[i].clone());
                out_source.push(source_at(i));
                out_pen = Some(*to);
            }
            Item::Extrude(m) => {
                let ranges = contact_intervals(m, index, support_z, support_half);
                if ranges.is_empty() {
                    open = false;
                    continue;
                }
                kept_any = true;
                if ranges.len() == 1 && ranges[0].0 <= EPS_T && ranges[0].1 >= 1.0 - EPS_T {
                    let from = m.curve.from();
                    if out_pen.is_some_and(|p| dist(p, from) > 1e-3) {
                        out.push(MARKER_ZJUMP_START.to_string());
                        out_source.push(PathSource::Other);
                        out.push(travel_move(from));
                        out_source.push(PathSource::Other);
                    }
                    out.push(iface[i].clone());
                    out_source.push(source_at(i));
                    out_pen = Some(m.curve.to());
                    open = true;
                    continue;
                }
                for &(t0, t1) in &ranges {
                    let e_part = m.e * (t1 - t0);
                    let start = point_at(m, t0);
                    if !(open && t0 <= EPS_T) {
                        out.push(MARKER_ZJUMP_START.to_string());
                        out_source.push(PathSource::Other);
                        out.push(travel_move(start));
                        out_source.push(PathSource::Other);
                    }
                    out.push(m.curve.sub_move_line(t0, t1, e_part));
                    out_source.push(source_at(i));
                    out_pen = Some(point_at(m, t1));
                    open = t1 >= 1.0 - EPS_T;
                }
            }
        }
    }
    if !kept_any {
        return (Vec::new(), Vec::new());
    }
    debug_assert_eq!(out.len(), out_source.len());
    (out, out_source)
}

fn point_at(m: &Move, t: f64) -> (f64, f64) {
    m.curve.point_at(t)
}

/// 一条挤出移动上落在接触区的参数区间列表（已按 t 升序、互不重叠）。
fn contact_intervals(
    m: &Move,
    index: &ContactIndex,
    support_z: f64,
    support_half: f64,
) -> Vec<(f64, f64)> {
    let len = m.curve.length();
    if len <= 1e-9 {
        return if above_material_is_model(m.from, index, support_z, support_half) {
            vec![(0.0, 1.0)]
        } else {
            Vec::new()
        };
    }
    let at = |t: f64| point_at(m, t);
    let steps = ((len / SAMPLE_MM).ceil() as usize).clamp(1, MAX_SAMPLES);
    let mut ranges = Vec::new();
    let mut prev = above_material_is_model(at(0.0), index, support_z, support_half);
    let mut start = 0.0;
    for k in 1..=steps {
        let t = k as f64 / steps as f64;
        let cur = above_material_is_model(at(t), index, support_z, support_half);
        if cur != prev {
            let lo = (k - 1) as f64 / steps as f64;
            let cross = bisect(&at, lo, t, prev, index, support_z, support_half);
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

/// 采样点是否落在任一胶囊内（含支撑半宽的膨胀）。
fn touches_capsules(
    p: (f64, f64),
    capsules: &[Capsule],
    bbox: Option<(f64, f64, f64, f64)>,
    support_half: f64,
) -> bool {
    if capsules.is_empty() {
        return false;
    }
    if let Some((min_x, max_x, min_y, max_y)) = bbox {
        if p.0 < min_x - support_half
            || p.0 > max_x + support_half
            || p.1 < min_y - support_half
            || p.1 > max_y + support_half
        {
            return false;
        }
    }
    capsules.iter().any(|m| {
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
    index: &ContactIndex,
    support_z: f64,
    support_half: f64,
) -> f64 {
    let (mut lo, mut hi) = (t0, t1);
    for _ in 0..BISECT_STEPS {
        let mid = (lo + hi) / 2.0;
        if above_material_is_model(point_at(mid), index, support_z, support_half) == was_inside {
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

    fn model_layer(model: Vec<Capsule>, support_half: f64) -> ExtrusionLayer {
        let mut l = ExtrusionLayer::new(support_half);
        for c in model {
            l.push_model(c);
        }
        l
    }

    fn support_layer(support: Vec<Capsule>, support_half: f64) -> ExtrusionLayer {
        let mut l = ExtrusionLayer::new(support_half);
        for c in support {
            l.push_support(c);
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
        by_z.insert(ZKey(model_z), model_layer(model, support_half));
        ContactIndex {
            by_z,
            sorted_z: vec![support_z, model_z],
        }
    }

    fn line_move(from: (f64, f64), to: (f64, f64), e: f64) -> Move {
        Move {
            from,
            e,
            curve: Curve::Line { from, to },
        }
    }

    #[test]
    fn centerlines_apart_but_extrusion_areas_overlap() {
        /* 两条平行线相隔 0.30mm；各自半宽 0.21mm ⇒ 中心线不相交但胶囊重叠 */
        let m = Capsule::new((0.0, 0.15), (10.0, 0.15), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &idx, 0.2, 0.21);
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].0 <= EPS_T && ranges[0].1 >= 1.0 - EPS_T);
    }

    #[test]
    fn far_apart_means_no_contact() {
        let m = Capsule::new((0.0, 3.0), (10.0, 3.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        assert!(
            contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &idx, 0.2, 0.21).is_empty()
        );
    }

    #[test]
    fn partial_overlap_yields_one_interval() {
        /* 模型只压住支撑段右半：x ∈ [5,10] */
        let m = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &idx, 0.2, 0.21);
        assert_eq!(ranges.len(), 1);
        /* 模型端点 x=5、两半宽合计 0.42 ⇒ 接触从 x≈4.58 起，归一化 t≈0.458 */
        assert!(ranges[0].0 > 0.45 && ranges[0].0 < 0.5, "{ranges:?}");
        assert!(ranges[0].1 >= 1.0 - EPS_T, "{ranges:?}");
    }

    #[test]
    fn two_separate_model_regions_yield_two_intervals() {
        let m1 = Capsule::new((0.0, 0.0), (2.0, 0.0), 0.21);
        let m2 = Capsule::new((8.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m1, m2]);
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &idx, 0.2, 0.21);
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

    /// 空走后的完整接触行：输出笔位与 m.from 一致，不得多插一段跳转/空走。
    #[test]
    fn clip_full_kept_after_travel_is_byte_identical() {
        let m = Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert_eq!(out, iface, "笔位已对齐时不应额外插入空走/跳转");
    }

    /// 部分接触后紧接完整接触：笔位随子线终点更新，后续完整行不再重复补空走。
    #[test]
    fn clip_partial_then_full_keep_joins_without_extra_jump() {
        let m1 = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let m2 = Capsule::new((10.0, 0.0), (10.0, 5.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m1, m2]);
        let iface = vec![
            "G1 X0 Y0".to_string(),
            "G1 X10 Y0 E1.0".to_string(),
            "G1 X10 Y5 E1.0".to_string(),
        ];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert_eq!(
            out.iter()
                .filter(|l| l.contains(MARKER_ZJUMP_START))
                .count(),
            1,
            "只应为首条部分接触行补一次跳转: {out:?}"
        );
        let full_pos = out
            .iter()
            .position(|l| l == "G1 X10 Y5 E1.0")
            .expect("完整接触行保留");
        assert!(
            !out[full_pos - 1].contains(MARKER_ZJUMP_START)
                && out[full_pos - 1].starts_with("G1 X"),
            "完整接触行前不应再补跳转/空走: {out:?}"
        );
    }

    /// 逐行来源在裁剪后保持对齐：原行/子弧继承来源，插入的跳转与空走为 Other。
    #[test]
    fn clip_keeps_per_line_sources_aligned() {
        let m = Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with(0.2, 0.21, 0.4, vec![m]);
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let sources = vec![PathSource::SupportInterface, PathSource::SupportIroning];
        let (out, out_sources) = clip_iface_with_sources(&iface, &sources, &idx, 0.2, 0.4);
        assert_eq!(out.len(), out_sources.len());
        assert_eq!(out_sources[0], PathSource::SupportInterface);
        let sub_pos = out
            .iter()
            .position(|l| l.contains("E0.5"))
            .expect("部分接触子线输出");
        assert_eq!(
            out_sources[sub_pos],
            PathSource::SupportIroning,
            "子弧/子线必须继承原移动来源"
        );
        assert_eq!(
            out_sources[sub_pos - 1],
            PathSource::Other,
            "插入的空走不能冒充涂胶来源"
        );
        assert_eq!(
            out_sources[sub_pos - 2],
            PathSource::Other,
            "插入的跳转标记来源必须是 Other"
        );
    }

    #[test]
    fn clip_no_model_layer_drops_all_strokes() {
        let idx = index_with(0.2, 0.21, 0.4, Vec::new());
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let out = clip_iface(&iface, &idx, 0.2, 0.4);
        assert!(out.is_empty(), "无模型接触应无输出: {out:?}");
    }

    #[test]
    fn above_material_skips_gap_and_unrelated_layers() {
        /* 支撑面 z=0.4：z=0.5 是无关竖条（x20-30），z=0.6 才是压在支撑面上的模型 */
        let mut by_z = HashMap::new();
        by_z.insert(ZKey(0.4), ExtrusionLayer::new(0.21));
        let mut unrelated = ExtrusionLayer::new(0.21);
        unrelated.push_model(Capsule::new((20.0, 0.0), (30.0, 0.0), 0.21));
        by_z.insert(ZKey(0.5), unrelated);
        let mut model = ExtrusionLayer::new(0.21);
        model.push_model(Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21));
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
    fn multi_layer_support_only_top_layer_is_glued() {
        /* 多层支撑面（Support interface 连续叠在 z=0.4/0.6/0.8，同坐标 x0..10），
         * 模型底面在 z=1.0 只覆盖 x5..10：只有 z=0.8（最顶支撑面）会涂胶。 */
        let mut by_z = HashMap::new();
        for z in [0.4, 0.6, 0.8] {
            let mut l = support_layer(vec![Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21)], 0.21);
            l.support_half_width = 0.21;
            by_z.insert(ZKey(z), l);
        }
        let mut model = ExtrusionLayer::new(0.21);
        model.push_model(Capsule::new((5.0, 0.0), (10.0, 0.0), 0.21));
        by_z.insert(ZKey(1.0), model);
        let idx = ContactIndex {
            by_z,
            sorted_z: vec![0.4, 0.6, 0.8, 1.0],
        };
        let iface = vec!["G1 X0 Y0".to_string(), "G1 X10 Y0 E1.0".to_string()];

        /* z=0.4、z=0.6 的上面第一个材料层仍是支撑（支撑叠支撑）⇒ 整层不涂 */
        let at_04 = clip_iface(&iface, &idx, 0.4, 0.4);
        assert!(at_04.is_empty(), "z=0.4 是下层支撑不应涂: {at_04:?}");
        let at_06 = clip_iface(&iface, &idx, 0.6, 0.4);
        assert!(at_06.is_empty(), "z=0.6 是下层支撑不应涂: {at_06:?}");

        /* z=0.8 的上面是 z=1.0 模型（覆盖 x5..10）⇒ 只保留接触段 */
        let at_08 = clip_iface(&iface, &idx, 0.8, 0.4);
        assert!(at_08.iter().any(|s| s.contains("E0.5")), "{at_08:?}");
    }

    #[test]
    fn mixed_layer_prefers_model_over_support() {
        /* z=0.4 同一层既有模型（x5..8）又有支撑（x0..10）：模型优先 */
        let mut by_z = HashMap::new();
        by_z.insert(ZKey(0.2), ExtrusionLayer::new(0.21));
        let mut mixed = ExtrusionLayer::new(0.21);
        mixed.push_support(Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21));
        mixed.push_model(Capsule::new((5.0, 0.0), (8.0, 0.0), 0.21));
        by_z.insert(ZKey(0.4), mixed);
        let idx = ContactIndex {
            by_z,
            sorted_z: vec![0.2, 0.4],
        };
        let ranges = contact_intervals(&line_move((0.0, 0.0), (10.0, 0.0), 1.0), &idx, 0.2, 0.21);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        /* 模型 x5..8 两端各膨胀 0.42 ⇒ x≈4.58..8.42（t≈0.458..0.842） */
        assert!(ranges[0].0 > 0.45 && ranges[0].0 < 0.47, "{ranges:?}");
        assert!(ranges[0].1 > 0.83 && ranges[0].1 < 0.85, "{ranges:?}");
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
        assert!(!sup.support.is_empty(), "支撑挤出应记进 support 胶囊");
        let model_layer = idx.by_z.get(&ZKey(0.4)).expect("模型层");
        assert!(model_layer.model.len() > 2, "圆弧应采样成多段胶囊");
        assert!(model_layer.support.is_empty());
        let (min_x, max_x, min_y, max_y) = model_layer.model_bbox.expect("bbox");
        assert!(min_x <= 0.01 && max_x >= 9.99, "{min_x}..{max_x}");
        /* G3 从 (0,0) 逆时针到 (10,0) 经下半圆 */
        assert!(min_y <= -4.8 && max_y >= -0.01, "{min_y}..{max_y}");
    }

    #[test]
    fn build_index_records_support_ironing_e0_as_support() {
        let content: Vec<String> = [
            "; Z_HEIGHT: 0.2",
            "; LINE_WIDTH: 0.42",
            "; FEATURE: Support ironing",
            "G1 X0 Y0 E0",
            "G1 X10 Y0 E0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let idx = build_index(&content, 0.4);
        let sup = idx.by_z.get(&ZKey(0.2)).expect("支撑层");
        assert!(
            !sup.support.is_empty(),
            "Support ironing 的 E0 也是支撑材料"
        );
        assert!(sup.model.is_empty());
    }

    fn index_with_layers(entries: Vec<(f64, ExtrusionLayer)>) -> ContactIndex {
        let mut by_z = HashMap::new();
        for (z, layer) in entries {
            by_z.insert(ZKey(z), layer);
        }
        let mut sorted_z: Vec<f64> = by_z.keys().map(|k| k.0).collect();
        sorted_z.sort_by(|a, b| a.partial_cmp(b).unwrap());
        ContactIndex { by_z, sorted_z }
    }

    #[test]
    fn below_material_prefers_model_on_same_layer() {
        let cap = Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21);
        let mut same = support_layer(vec![cap], 0.21);
        same.push_model(cap);
        let idx = index_with_layers(vec![(0.2, model_layer(vec![cap], 0.21)), (0.4, same)]);
        assert!(
            below_material_is_model((5.0, 0.0), &idx, 0.4, 0.21),
            "支撑面层自身既有模型又有支撑时模型优先"
        );
    }

    #[test]
    fn below_material_scans_down_until_model_or_support() {
        let cap = Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21);
        let elsewhere = Capsule::new((20.0, 0.0), (30.0, 0.0), 0.21);
        let sup = support_layer(vec![cap], 0.21);
        let idx = index_with_layers(vec![
            (0.2, model_layer(vec![cap], 0.21)),
            (0.4, support_layer(vec![elsewhere], 0.21)),
        ]);
        assert!(
            below_material_is_model((5.0, 0.0), &idx, 0.4, 0.21),
            "支撑面层该点没有材料、下一层是模型 ⇒ 判为下方有模型"
        );
        let idx_sup = index_with_layers(vec![(0.2, support_layer(vec![cap], 0.21)), (0.4, sup)]);
        assert!(
            !below_material_is_model((5.0, 0.0), &idx_sup, 0.4, 0.21),
            "下方也是支撑 ⇒ 支撑叠支撑，不启用高抬升"
        );
    }

    #[test]
    fn below_material_no_lower_material_is_false() {
        let cap = Capsule::new((0.0, 0.0), (10.0, 0.0), 0.21);
        let idx = index_with_layers(vec![(0.4, support_layer(vec![cap], 0.21))]);
        assert!(!below_material_is_model((5.0, 0.0), &idx, 0.4, 0.21));
    }

    #[test]
    fn parse_num_reads_leading_dot() {
        assert_eq!(parse_num("; LINE_WIDTH: .42"), Some(0.42));
        assert_eq!(parse_num("; Z_HEIGHT: 0.76"), Some(0.76));
    }

    #[test]
    fn overhang_wall_counts_as_model_for_contact() {
        assert!(is_model_feature("; FEATURE: Overhang wall"));
        let content: Vec<String> = [
            "; Z_HEIGHT: 0.4",
            "; FEATURE: Overhang wall",
            "; LINE_WIDTH: 0.42",
            "G1 X0 Y0 E1.0",
            "G1 X10 Y0 E1.0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let idx = build_index(&content, 0.4);
        let layer = idx.by_z.get(&ZKey(0.4)).expect("模型层");
        assert!(!layer.model.is_empty(), "Overhang wall 必须收录为模型胶囊");
        let iface = vec!["G1 X0 Y0 E1.0".to_string(), "G1 X10 Y0 E1.0".to_string()];
        let sources = vec![PathSource::SupportInterface; iface.len()];
        let (out, out_src) = clip_iface_with_sources(&iface, &sources, &idx, 0.2, 0.4);
        assert_eq!(out, iface, "Overhang wall 上方压住的支撑面应保留");
        assert_eq!(out_src, sources);
    }
}
