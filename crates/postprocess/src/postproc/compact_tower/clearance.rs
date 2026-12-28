//! **独立紧凑塔净空检测**（与 `disk/collision.rs` 的原版检测互不影响）。
//!
//! 规则移植自上游 `Print.cpp` 的 `CompactedTowerZone/Clearance`：
//!
//! - 塔足迹先按螺旋进出包络外扩，再分别派生「喷嘴锥净空圈」「工具头本体净空圈」
//!   与「X 杆扫掠 Y 带」；改装工具头（笔偏移）只让工具头本体圈在 −Y 前侧多伸
//!   一段 `offset_y + 占位余量`，后侧 / 左右 / 杆带 / 喷嘴圈不变；
//! - 逐层用**实际已打印模型几何**判 `rise = 模型高度 - 该层压缩塔顶`：
//!   - 喷嘴圈内允许上升 0；
//!   - 工具头圈内允许上升不超过 `min(远档, nozzle_height)`（等价于 `nozzle_height`）；
//!   - 远处若与杆 Y 带重叠允许上升不超过有效杆净空（头部 `height_to_rod` 封顶 20mm，25→20 留 5mm 容错），否则不超过 `height_to_lid`。
//!
//! 关键净空参数**只从 G-code 头部读**，缺一项就报错（上层转成 `E_NO_SPARSE_TOWER_001`），
//! 不猜默认值。模型障碍用 1mm 栅格记录每格最高已打印 Z；判定用
//! `W(格) = max_保留层(该层之前已打印高度 - 该层压缩塔顶)` 一次扫描预计算，
//! 挪塔候选搜索与最终事实共用同一份 `W`。
//!
//! A1 mini / A1 走 [`head_profile`] 的**模型分层轮廓**：热端、导风罩、工具头本体、
//! X 轴横梁各有自己的高度档与长方形水平范围（见该模块的实测表）；其它机型没有模型
//! 轮廓，继续走上面的单档圆环口径，一条不差。

use serde::{Deserialize, Serialize};

use crate::gcode::markers;
use crate::ir::Ir;
use crate::postproc::compact_tower::head_profile::{P_SERIES_CLEARANCE_MM, head_profile_for};
use crate::postproc::compact_tower::schedule::CompactSchedule;
use crate::postproc::disk::collision::{Box4, ModelRaster, TowerShape};
use crate::postproc::tower::calculate_tower_bbox;
use crate::postproc::tower::constants::{TOWER_INNER_BOUND, TOWER_OUTER_BOUND};

/// Bambu/Orca 的 `MAX_OUTER_NOZZLE_RADIUS`（喷嘴锥净空半径，mm）。
pub const NOZZLE_CONE_RADIUS: f64 = 4.0;
/// 双轮廓各让 0.1mm 的舍入余量（与上游 `compacted_tower_half_clearance` 同义）。
pub const CLEARANCE_SLACK: f64 = 0.2;
/// 判定用的极小容差（严格大于才算撞）。
const CLEARANCE_EPS: f64 = 1e-4;
const GRID_MAX_SIDE: f64 = 256.0;

/// 头部读到的工具头 / X 杆 / 上盖净空参数（进事实与图示）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompactClearanceParams {
    /// 喷嘴锥半径（固定 4.0，与上游 `MAX_OUTER_NOZZLE_RADIUS` 同值）。
    pub nozzle_cone_radius: f64,
    /// 工具头本体半径（`extruder_clearance_max_radius`）。
    pub body_radius: f64,
    /// X 杆离喷嘴的垂直高度（`extruder_clearance_height_to_rod`，有效值封顶 20mm 留 5mm 容错）。
    pub rod_height: f64,
    /// 喷嘴到滑杆的水平偏移（`extruder_clearance_dist_to_rod`，Y 带每侧取一半）。
    pub rod_distance: f64,
    /// 上盖离喷嘴的垂直高度（`extruder_clearance_height_to_lid`）。
    pub lid_height: f64,
    /// 喷嘴锥高度（`nozzle_height`）：矮物体例外与本体档上限。
    pub nozzle_height: f64,
    /// 螺旋进出包络（mm）。
    pub spiral_reach: f64,
    /// 头部声明的 `z_hop`（mm，取最大值）。
    pub z_hop: f64,
    /// 改装工具头在 −Y 前侧额外伸出的净空（mm）：`toolhead.offset_y` + 占位余量。
    /// 旧归档缺这一格按 0 处理（对称口径）。
    #[serde(default)]
    pub front_extra: f64,
    /// 模型四周统一安全余量（mm，`wiping.tower_no_sparse_clearance_margin`）。
    /// 旧归档缺这一格按 0 处理（无余量视图）；新运行来自 IR，缺键默认 5.0。
    #[serde(default)]
    pub collision_margin: f64,
    /// 笔尖 X 偏移（mm，`toolhead.offset_x`）；只供图示绘制，不参与碰撞判定。
    #[serde(default)]
    pub pen_offset_x: f64,
    /// 笔尖 Y 偏移（mm，`toolhead.offset_y`）；只供图示绘制。
    #[serde(default)]
    pub pen_offset_y: f64,
    /// 笔尖 Z 偏移（mm，`toolhead.offset_z`；落笔时笔尖比喷嘴低这么多）；只供图示绘制。
    #[serde(default)]
    pub pen_offset_z: f64,
}

/// 工具头前侧（−Y）额外余量占位（mm）。先硬编码 0：当前前侧只需叠加 `offset_y`，
/// 以后要加安全余量改这里一处即可。
pub const TOOLHEAD_FRONT_EXTRA_MARGIN_MM: f64 = 0.0;

/// 塔的净空几何（机器坐标，mm）。
#[derive(Debug, Clone, PartialEq)]
pub struct CompactTowerGeometry {
    /// 塔的实际判据包围盒（左下角 = `wiper_x`/`wiper_y`）。
    pub tower_bbox: Box4,
    /// 含螺旋进出包络后的矩形（所有净空圈/杆带的底）。
    pub hull: Box4,
    /// 工具头本体的基框：`hull` 仅在 −Y 前侧下移 `front_extra`。
    /// `body_ring` 与工具头档距离判定都以它为基底。
    pub body_base: Box4,
    /// 喷嘴净空圈（圆角矩形多边形）。
    pub nozzle_ring: Vec<[f64; 2]>,
    /// 工具头本体净空圈（圆角矩形多边形）。
    pub body_ring: Vec<[f64; 2]>,
    /// X 杆扫掠带（横跨可打印区 X 全宽）。
    pub rod_band: Box4,
    /// 分层工具头扫掠范围（A1 mini / A1 模型轮廓；P 系列为整块 XY 范围；其它机型为空 ⇒ 走旧单档判据）。
    pub head_layers: Vec<CompactHeadLayer>,
    /// 净空档位族：`"a"`（A 系列分层）/ `"p"`（P 系列整块 XY 范围）/ `""`（旧单档）。
    pub profile_family: String,
    /// 塔的真实外形参数（frontend `TowerCoreSvg` 画塔身/斜肋/护套用）。
    pub tower_shape: TowerShape,
}

/// 一个分层轮廓档的**长方形扫掠范围**（机器坐标，mm）：塔足迹 ⊕ 该档相对喷嘴的矩形。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompactHeadLayer {
    /// 档位 id：`hotend` / `shroud` / `body` / `beam`。
    pub id: String,
    /// 部件类别：`nozzle` / `toolhead` / `rod`。
    pub part: String,
    /// 该档最低处离喷嘴针尖的高度（mm）= 该范围的允许上升高度。
    pub from_z: f64,
    /// 该档的长方形扫掠范围（机器坐标）。
    pub sweep: Box4,
}

/// 保留层采样（高度剖视图 / 摘要）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompactLayerSample {
    pub layer_index: usize,
    /// 本层模型层顶 Z。
    pub layer_z: f64,
    /// 本层回塔擦嘴/进入塔片时下探到的压缩塔顶 Z（此前塔高）。
    pub tower_z: f64,
    /// 本层塔片打完后压缩塔顶 Z。
    pub tower_top_z: f64,
    /// 判定时已打印模型的最高 Z。
    pub model_top_z: f64,
    pub collided: bool,
    /// `nozzle` / `toolhead` / `rod` / `lid`；没撞为 `None`。
    pub part: Option<String>,
    pub allowed_rise: Option<f64>,
    pub max_rise: Option<f64>,
}

/// 越界障碍（一个连通块）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompactOffender {
    /// `nozzle` / `toolhead` / `rod` / `lid`
    pub part: String,
    pub layer_index: usize,
    pub layer_z: f64,
    pub tower_z: f64,
    pub allowed_rise: f64,
    pub max_rise: f64,
    pub excess: f64,
    pub cell_count: usize,
    /// 连通块轮廓（凸包，≤24 边，机器坐标）。
    pub outline: Vec<[f64; 2]>,
}

/// 最坏的一处碰撞（标量摘要，给弹窗表格用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompactCollisionDetail {
    pub part: String,
    pub layer_index: usize,
    pub layer_z: f64,
    pub tower_z: f64,
    pub allowed_rise: f64,
    pub max_rise: f64,
    pub excess: f64,
    pub cell_count: usize,
}

/// 碰撞事实（写归档 + 画两幅图，全部来自这一趟的真实几何）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompactTowerCollisionFacts {
    pub tower_bbox: Box4,
    pub tower_hull: Vec<[f64; 2]>,
    pub nozzle_ring: Vec<[f64; 2]>,
    pub body_ring: Vec<[f64; 2]>,
    pub rod_band: Box4,
    /// 分层工具头扫掠范围（旧归档缺这一格 ⇒ 空，图示退回旧净空圈）。
    #[serde(default)]
    pub head_layers: Vec<CompactHeadLayer>,
    /// 净空档位族：`"a"` / `"p"` / `""`（旧归档缺省为空）。
    #[serde(default)]
    pub profile_family: String,
    /// 正视图模型高度剪影：`[x, 最高Z]`（≤128 点；空 = 无模型/旧归档）。
    #[serde(default)]
    pub front_profile: Vec<[f64; 2]>,
    /// 左侧视图模型高度剪影：`[y, 最高Z]`（≤128 点；空 = 无模型/旧归档）。
    #[serde(default)]
    pub side_profile: Vec<[f64; 2]>,
    /// 塔的外形参数（旧归档缺这一格 ⇒ `None`，图示退回快照或无塔形兜底）。
    #[serde(default)]
    pub tower_shape: Option<TowerShape>,
    pub printable: Box4,
    pub clearance: CompactClearanceParams,
    /// 本次判定实际使用的模型四周安全余量（mm）；旧归档缺这一格 = 0（无余量视图）。
    #[serde(default)]
    pub collision_margin: f64,
    /// 真实模型外形（与报告 `modelMap.modelOutlines` 同源；旧归档为空 ⇒ 退回 `modelPolygons`）。
    #[serde(default)]
    pub model_outlines: Vec<Vec<[f64; 2]>>,
    /// 真实模型框（与报告 `modelMap.modelBoxes` 同源；旧归档为空）。
    #[serde(default)]
    pub model_boxes: Vec<Box4>,
    /// 模型走线投影（与报告 `modelMap.modelRaster` 同源；旧档案缺省不画）。
    #[serde(default)]
    pub model_raster: Option<ModelRaster>,
    /// 正视走线投影（X-Z；旧档案缺省不画）。
    #[serde(default)]
    pub front_raster: Option<ModelRaster>,
    /// 左侧走线投影（Y-Z；旧档案缺省不画）。
    #[serde(default)]
    pub side_raster: Option<ModelRaster>,
    pub worst: CompactCollisionDetail,
    pub offenders: Vec<CompactOffender>,
    /// 板上全部模型轮廓（上下文用；连通块凸包，最多 12 块）。
    pub model_polygons: Vec<Vec<[f64; 2]>>,
    /// 冲突格中心采样（≤200 点）。
    pub conflict_points: Vec<[f64; 2]>,
    pub total_layers: usize,
    pub model_max_z: f64,
    pub compacted_top_z: f64,
    pub layers: Vec<CompactLayerSample>,
}

/// 预扫描出的模型高度状态。`w` 与塔位置无关，挪塔搜索与最终事实共用。
#[derive(Debug, Clone)]
pub struct ClearanceState {
    pub bed: Box4,
    pub cell: f64,
    pub cols: usize,
    pub rows: usize,
    /// 每个格子的 `max_保留层(之前已打印高度 - 该层压缩塔顶)`，负值截成 0。
    pub w: Vec<f32>,
    /// `w` 取到最大值的那一层（`layer_index`）。
    pub w_layer: Vec<u32>,
    /// 整份 G-code 打完后每格的最高已打印 Z（画模型轮廓）。
    pub final_top: Vec<f32>,
    pub row_max_w: Vec<f32>,
    /// 行向稀疏表（`levels * rows * cols`）：O(1) 查询行区间最大值，
    /// 供候选判定按层矩形快速查“该层覆盖格里 w 的最大值”，避免逐格扫整床。
    pub row_sparse: Vec<f32>,
    pub row_levels: usize,
    pub global_max_w: f32,
    /// `w > 0` 的格子索引（行优先）；候选判定只扫这些格，避免每候选扫满整床。
    pub active_cells: Vec<usize>,
    pub model_polygons: Vec<Vec<[f64; 2]>>,
    pub model_max_z: f64,
    pub layer_meta: Vec<LayerMeta>,
}

#[derive(Debug, Clone)]
pub struct LayerMeta {
    pub layer_index: usize,
    pub layer_z: f64,
    pub tower_z: f64,
    pub tower_top_z: f64,
    pub model_top_z: f64,
}

pub type CompactRelocationGrid = ClearanceState;

/// X 轴横杆有效净空上限（用户 2026-12-21：A1 mini 头部 `height_to_rod = 25` 偏极限，
/// 统一按 20mm 判、留 5mm 容错；头部若声明更小值仍取更小值）。
pub const ROD_HEIGHT_CAP_MM: f64 = 20.0;

/// X 杆有效允许上升高度：头部声明值与 20mm 容错上限取更严。
pub fn effective_rod_height(header_height_to_rod: f64) -> f64 {
    header_height_to_rod.min(ROD_HEIGHT_CAP_MM)
}

/// 从 G-code 头部读净空参数；缺任一必填项返回缺失键列表。
pub fn parse_header_clearance(lines: &[String], ir: &Ir) -> Result<CompactClearanceParams, String> {
    let mut dist_to_rod: Option<f64> = None;
    let mut height_to_rod: Option<f64> = None;
    let mut height_to_lid: Option<f64> = None;
    let mut max_radius: Option<f64> = None;
    let mut nozzle_height: Option<f64> = None;
    let mut z_hop: Option<f64> = None;
    let mut lift_height: Option<f64> = None;

    for raw in lines {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        if !s.starts_with(';') {
            // 头部的 HEADER / CONFIG 块都是注释；碰到第一行实体 G-code 即止。
            break;
        }
        let lower = s.to_ascii_lowercase();
        if lower.contains("config_block_end") || lower.contains("executable_block_start") {
            break;
        }
        if dist_to_rod.is_none() {
            dist_to_rod = header_f64(s, "extruder_clearance_dist_to_rod");
        }
        if height_to_rod.is_none() {
            height_to_rod = header_f64(s, "extruder_clearance_height_to_rod");
        }
        if height_to_lid.is_none() {
            height_to_lid = header_f64(s, "extruder_clearance_height_to_lid");
        }
        if max_radius.is_none() {
            max_radius = header_f64(s, "extruder_clearance_max_radius");
        }
        if nozzle_height.is_none() {
            nozzle_height = header_f64(s, "nozzle_height");
        }
        if z_hop.is_none() {
            z_hop = header_f64_list_max(s, "z_hop");
        }
        if lift_height.is_none() {
            lift_height = header_f64(s, "prime_tower_lift_height");
        }
    }

    let mut missing: Vec<&str> = Vec::new();
    if dist_to_rod.is_none() {
        missing.push("extruder_clearance_dist_to_rod");
    }
    if height_to_rod.is_none() {
        missing.push("extruder_clearance_height_to_rod");
    }
    if height_to_lid.is_none() {
        missing.push("extruder_clearance_height_to_lid");
    }
    if max_radius.is_none() {
        missing.push("extruder_clearance_max_radius");
    }
    if nozzle_height.is_none() {
        missing.push("nozzle_height");
    }
    if z_hop.is_none() {
        missing.push("z_hop");
    }
    if !missing.is_empty() {
        return Err(missing.join(", "));
    }
    let mut zhop = z_hop.unwrap_or(0.0);
    if let Some(lift) = lift_height.filter(|&v| v > 0.0) {
        zhop = zhop.max(lift);
    }
    let leave = ir
        .tower
        .leave(ir.machine.nozzle_diameter, ir.machine.typical_layer_height);
    let mut si = leave.swap_spiral_i.unwrap_or(0.0);
    let mut sj = leave.swap_spiral_j.unwrap_or(0.0);
    if si <= 0.0 {
        si = 0.706;
    }
    if sj <= 0.0 {
        sj = 0.991;
    }
    let spiral_radius = (si * si + sj * sj).sqrt();
    // 上游：螺旋圆心离起点一个半径，整圆最多外扩 2R。
    let spiral_reach = 2.0 * spiral_radius;
    Ok(CompactClearanceParams {
        nozzle_cone_radius: NOZZLE_CONE_RADIUS,
        body_radius: max_radius.unwrap_or(0.0),
        rod_height: effective_rod_height(height_to_rod.unwrap_or(0.0)),
        rod_distance: dist_to_rod.unwrap_or(0.0),
        lid_height: height_to_lid.unwrap_or(0.0),
        nozzle_height: nozzle_height.unwrap_or(0.0),
        spiral_reach,
        z_hop: zhop,
        front_extra: ir.toolhead.y_offset.max(0.0) + TOOLHEAD_FRONT_EXTRA_MARGIN_MM,
        collision_margin: collision_margin_of(ir.tower.no_sparse_clearance_margin),
        pen_offset_x: ir.toolhead.x_offset,
        pen_offset_y: ir.toolhead.y_offset,
        pen_offset_z: ir.toolhead.z_offset,
    })
}

fn header_f64(line: &str, key: &str) -> Option<f64> {
    let rest = header_value(line, key)?;
    rest.trim().parse::<f64>().ok()
}

/// 头部 `; key = value` 的取值：键名必须精确命中，不能把 `z_hop_types` 当成 `z_hop`。
fn header_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(';')?.trim_start();
    let rest = rest.strip_prefix(key)?;
    let next = rest.chars().next()?;
    if next != '=' && !next.is_whitespace() {
        return None;
    }
    let rest = rest.trim_start().strip_prefix('=')?;
    Some(rest.trim())
}

fn header_f64_list_max(line: &str, key: &str) -> Option<f64> {
    let rest = header_value(line, key)?;
    let mut best: Option<f64> = None;
    for tok in rest.split(',') {
        if let Ok(v) = tok.trim().parse::<f64>() {
            best = Some(match best {
                Some(b) => b.max(v),
                None => v,
            });
        }
    }
    best
}

/// 按给定塔位（左下角 `pos`）与塔高算出塔框、净空圈与杆带。
pub fn tower_geometry_at(
    ir: &Ir,
    pos: [f64; 2],
    final_tower_height: f64,
    params: &CompactClearanceParams,
    printable: Box4,
) -> CompactTowerGeometry {
    let local = calculate_tower_bbox(
        &ir.wiping.outer_structure,
        ir.sheath.base_expand,
        ir.rib.extra_length,
        ir.rib.width,
        final_tower_height,
        ir.machine.nozzle_diameter,
        ir.machine.first_layer_height,
    );
    let bbox = Box4 {
        x_min: pos[0],
        x_max: pos[0] + local.width(),
        y_min: pos[1],
        y_max: pos[1] + local.height(),
    };
    let hull = expand_box(&bbox, params.spiral_reach);
    let half_nozzle = 0.5 * (params.nozzle_cone_radius - CLEARANCE_SLACK).max(0.0);
    let half_body = 0.5 * (params.body_radius - CLEARANCE_SLACK).max(0.0);
    let nozzle_ring = rounded_rect_polygon(&hull, half_nozzle, 5);
    /* 改装工具头只在 −Y 前侧多伸：基框下沿下移 front_extra，其余三边与 hull 一致。 */
    let body_base = Box4 {
        x_min: hull.x_min,
        x_max: hull.x_max,
        y_min: hull.y_min - params.front_extra.max(0.0),
        y_max: hull.y_max,
    };
    let body_ring = rounded_rect_polygon(&body_base, half_body, 5);
    let rod_band = Box4 {
        x_min: printable.x_min,
        x_max: printable.x_max,
        y_min: hull.y_min - params.rod_distance * 0.5,
        y_max: hull.y_max + params.rod_distance * 0.5,
    };
    let tower_shape = TowerShape {
        outer_structure: ir.wiping.outer_structure.clone(),
        body_mm: TOWER_OUTER_BOUND - TOWER_INNER_BOUND,
        rib_width: ir.rib.width,
        rib_extra_length: ir.rib.extra_length,
        rib_fillet_wall: ir.rib.fillet_wall,
        sheath_base_expand: ir.sheath.base_expand,
    };
    let head_layers = build_head_layers(ir.machine.machine_type.as_str(), &hull, params, printable);
    let profile_family = head_profile_for(ir.machine.machine_type.as_str())
        .map(|p| p.family.to_string())
        .unwrap_or_default();
    CompactTowerGeometry {
        tower_bbox: bbox,
        hull,
        body_base,
        nozzle_ring,
        body_ring,
        rod_band,
        head_layers,
        profile_family,
        tower_shape,
    }
}

/// 按当前 `wiper_x/y` 与塔高算出塔框、净空圈与杆带。
pub fn tower_geometry(
    ir: &Ir,
    final_tower_height: f64,
    params: &CompactClearanceParams,
    printable: Box4,
) -> CompactTowerGeometry {
    tower_geometry_at(
        ir,
        [ir.wiping.wiper_x, ir.wiping.wiper_y],
        final_tower_height,
        params,
        printable,
    )
}

/// 按机型分层表生成各档的长方形扫掠范围。命中机型才算；其它机型返回空（走旧单档）。
fn build_head_layers(
    machine_type: &str,
    hull: &Box4,
    params: &CompactClearanceParams,
    printable: Box4,
) -> Vec<CompactHeadLayer> {
    let Some(profile) = head_profile_for(machine_type) else {
        return Vec::new();
    };
    if profile.family == "p" {
        /* P 系列：没有真机实测净空，保守地按整个热床（可打印区）统一 20mm 净空，
         * 不单独按 X 轴横杆 Y 带或局部工具头范围；范围内任何模型高出压缩塔顶 20mm
         * 即视为会撞上盖/工具头。 */
        let _ = hull;
        return vec![CompactHeadLayer {
            id: "range".to_string(),
            part: "toolhead".to_string(),
            from_z: P_SERIES_CLEARANCE_MM,
            sweep: Box4 {
                x_min: printable.x_min,
                x_max: printable.x_max,
                y_min: printable.y_min,
                y_max: printable.y_max,
            },
        }];
    }
    let mut out: Vec<CompactHeadLayer> = profile
        .layers
        .iter()
        .map(|l| {
            let front = if l.front_extra {
                params.front_extra.max(0.0)
            } else {
                0.0
            };
            /* 矩形 Minkowski 和：塔足迹只是「喷嘴可能落到的范围」，工具头整块随之平移。 */
            CompactHeadLayer {
                id: l.id.to_string(),
                part: l.part.to_string(),
                from_z: l.from_z,
                sweep: Box4 {
                    x_min: hull.x_min + l.rect.x_min,
                    x_max: hull.x_max + l.rect.x_max,
                    y_min: hull.y_min + l.rect.y_min - front,
                    y_max: hull.y_max + l.rect.y_max,
                },
            }
        })
        .collect();
    /* X 横梁横跨可打印区全宽，Y 相对喷嘴固定在实测区间；高度用头部声明封顶后的有效 rod_height（≤20mm）。 */
    let (beam_y0, beam_y1) = profile.beam_y;
    out.push(CompactHeadLayer {
        id: "beam".to_string(),
        part: "rod".to_string(),
        from_z: params.rod_height,
        sweep: Box4 {
            x_min: printable.x_min,
            x_max: printable.x_max,
            y_min: hull.y_min + beam_y0,
            y_max: hull.y_max + beam_y1,
        },
    });
    out.sort_by(|a, b| {
        a.from_z
            .partial_cmp(&b.from_z)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// 扫描 pass1 行序列构建模型高度栅格与 `W` 表。
pub fn build_clearance_state(
    lines: &[String],
    schedule: &CompactSchedule,
    bed: Box4,
) -> ClearanceState {
    let width = (bed.x_max - bed.x_min).max(1e-6);
    let height = (bed.y_max - bed.y_min).max(1e-6);
    let cell = (width.max(height) / GRID_MAX_SIDE).max(1.0);
    let cols = ((width / cell).ceil() as usize).max(1);
    let rows = ((height / cell).ceil() as usize).max(1);
    let n = cols * rows;
    let mut top = vec![0f32; n];
    let mut w = vec![0f32; n];
    let mut w_layer = vec![0u32; n];

    let mut layer_meta: Vec<LayerMeta> = Vec::new();
    let mut cur_layer: Option<usize> = None;
    let mut layer_seq: usize = 0;
    let mut in_glue_block = false;

    let mut abs_xy = true;
    let mut x = f64::NAN;
    let mut y = f64::NAN;
    let mut running_model_top = 0.0f64;

    for raw in lines {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with(';') {
            if crate::gcode::match_slicer_comment(t, "Z_HEIGHT: ") {
                /* 本层开始：`top` 刚好只有前面各层已打印的模型。塔片在本层模型之前
                 * 打印/擦嘴，所以保留层就用此刻（不含本层）的模型高度并进 W，再记层采样。 */
                let idx = layer_seq;
                layer_seq += 1;
                cur_layer = Some(idx);
                in_glue_block = false;
                x = f64::NAN;
                y = f64::NAN;
                let retained_layer = schedule
                    .layer(idx)
                    .filter(|cl| idx > 0 && cl.retained && !cl.slices.is_empty());
                if let Some(cl) = retained_layer {
                    for i in 0..n {
                        let h = top[i] as f64;
                        if h > 0.0 {
                            let rise = (h - cl.tower_start_z).max(0.0) as f32;
                            if rise > w[i] {
                                w[i] = rise;
                                w_layer[i] = idx as u32;
                            }
                        }
                    }
                    layer_meta.push(LayerMeta {
                        layer_index: idx,
                        layer_z: cl.top_z,
                        tower_z: cl.tower_start_z,
                        tower_top_z: cl.tower_top_z,
                        model_top_z: running_model_top,
                    });
                }
                continue;
            }
            if t.contains(markers::MARKER_PRE_GLUE)
                || t.contains(";MKP_BEGIN swap")
                || t.contains(";MKP_BEGIN paint")
            {
                in_glue_block = true;
            }
            if t.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER) || t.contains(";MKP_END paint") {
                in_glue_block = false;
            }
            continue;
        }
        if in_glue_block || crate::gcode::virtual_extrude::is_tagged(raw) {
            continue;
        }
        let Some(idx) = cur_layer else {
            continue;
        };
        let z = match schedule.layer(idx) {
            Some(l) => l.top_z,
            None => continue,
        };

        let code = t.split(';').next().unwrap_or("").trim();
        let mut it = code.split_whitespace();
        let Some(cmd) = it.next() else { continue };
        if cmd == "G90" {
            abs_xy = true;
            continue;
        }
        if cmd == "G91" {
            abs_xy = false;
            continue;
        }
        if cmd == "G92" {
            for tok in it {
                if let Some(v) = tok.strip_prefix('X').and_then(|v| v.parse::<f64>().ok()) {
                    x = v;
                }
                if let Some(v) = tok.strip_prefix('Y').and_then(|v| v.parse::<f64>().ok()) {
                    y = v;
                }
            }
            continue;
        }
        if !matches!(cmd, "G0" | "G1" | "G2" | "G3") {
            continue;
        }
        let mut nx: Option<f64> = None;
        let mut ny: Option<f64> = None;
        let mut extrudes = false;
        for tok in it {
            let (axis, rest) = tok.split_at(1);
            match axis {
                "X" => nx = rest.parse::<f64>().ok(),
                "Y" => ny = rest.parse::<f64>().ok(),
                "E" => {
                    if matches!(rest.parse::<f64>(), Ok(e) if e > 0.0) {
                        extrudes = true;
                    }
                }
                _ => {}
            }
        }
        let old_x = x;
        let old_y = y;
        if let Some(v) = nx {
            x = if abs_xy {
                v
            } else {
                if x.is_nan() { v } else { x + v }
            };
        }
        if let Some(v) = ny {
            y = if abs_xy {
                v
            } else {
                if y.is_nan() { v } else { y + v }
            };
        }
        if !extrudes || x.is_nan() || y.is_nan() {
            continue;
        }
        let from = if old_x.is_nan() || old_y.is_nan() {
            (x, y)
        } else {
            (old_x, old_y)
        };
        mark_grid_line(&mut top, &bed, cell, cols, rows, from, (x, y), z);
        if z > running_model_top {
            running_model_top = z;
        }
    }

    let final_top = top.clone();
    let mut row_max_w = vec![0f32; rows];
    let mut global_max_w = 0f32;
    for r in 0..rows {
        let mut m = 0f32;
        for c in 0..cols {
            let v = w[r * cols + c];
            if v > m {
                m = v;
            }
        }
        row_max_w[r] = m;
        if m > global_max_w {
            global_max_w = m;
        }
    }
    let poly_cell = final_top_polygons(&final_top, &bed, cell, cols, rows);
    let model_max_z = final_top
        .iter()
        .fold(0.0f32, |a, &b| if b > a { b } else { a }) as f64;
    let row_levels = cols.max(1).ilog2() as usize + 1;
    let mut row_sparse = vec![0f32; row_levels * rows * cols];
    row_sparse[..rows * cols].copy_from_slice(&w);
    for level in 1..row_levels {
        let half = 1usize << (level - 1);
        let prev = (level - 1) * rows * cols;
        let cur = level * rows * cols;
        for r in 0..rows {
            let row = r * cols;
            for c in 0..cols {
                let a = row_sparse[prev + row + c];
                let b = if c + half < cols {
                    row_sparse[prev + row + c + half]
                } else {
                    0.0
                };
                row_sparse[cur + row + c] = if a > b { a } else { b };
            }
        }
    }
    let active_cells = w
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0.0)
        .map(|(i, _)| i)
        .collect();
    ClearanceState {
        bed,
        cell,
        cols,
        rows,
        w,
        w_layer,
        final_top,
        row_max_w,
        row_sparse,
        row_levels,
        global_max_w,
        active_cells,
        model_polygons: poly_cell,
        model_max_z,
        layer_meta,
    }
}

#[allow(clippy::too_many_arguments)]
fn mark_grid_line(
    top: &mut [f32],
    bed: &Box4,
    cell: f64,
    cols: usize,
    rows: usize,
    from: (f64, f64),
    to: (f64, f64),
    z: f64,
) {
    let ax = ((from.0 - bed.x_min) / cell).floor() as i32;
    let ay = ((from.1 - bed.y_min) / cell).floor() as i32;
    let bx = ((to.0 - bed.x_min) / cell).floor() as i32;
    let by = ((to.1 - bed.y_min) / cell).floor() as i32;
    let dx = (bx - ax).abs();
    let sx = if ax < bx { 1 } else { -1 };
    let dy = -(by - ay).abs();
    let sy = if ay < by { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (ax, ay);
    let zf = z as f32;
    loop {
        if x >= 0 && y >= 0 && (x as usize) < cols && (y as usize) < rows {
            let i = y as usize * cols + x as usize;
            if zf > top[i] {
                top[i] = zf;
            }
        }
        if x == bx && y == by {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// 栅格到距离塔外壳 `hull` 的距离（到矩形的欧氏距离）。
fn dist_to_rect(x: f64, y: f64, hull: &Box4) -> f64 {
    let dx = if x < hull.x_min {
        hull.x_min - x
    } else if x > hull.x_max {
        x - hull.x_max
    } else {
        0.0
    };
    let dy = if y < hull.y_min {
        hull.y_min - y
    } else if y > hull.y_max {
        y - hull.y_max
    } else {
        0.0
    };
    (dx * dx + dy * dy).sqrt()
}

fn noz_extent(params: &CompactClearanceParams) -> (f64, f64) {
    let nozzle_limit = (params.nozzle_cone_radius - CLEARANCE_SLACK).max(0.0);
    let body_limit = (params.body_radius - CLEARANCE_SLACK).max(nozzle_limit);
    (nozzle_limit, body_limit)
}

/// IR 里的余量转非负有限值：参数校验在上游拒绝非法值，判定侧只做防卫。
fn collision_margin_of(raw: f64) -> f64 {
    if raw.is_finite() { raw.max(0.0) } else { 0.0 }
}

/// 本次判定实际使用的余量（旧归档缺省为 0 ⇒ 与旧行为等价）。
fn collision_margin(params: &CompactClearanceParams) -> f64 {
    collision_margin_of(params.collision_margin)
}

/// 碰撞体扫掠范围按余量四边外扩；`margin <= 0` 原样返回。
fn inflate_box(b: &Box4, margin: f64) -> Box4 {
    expand_box(b, margin)
}

/// 栅格格子代表的整块方块（`x±cell/2, y±cell/2`）。
/// 模型高度按整格记录，碰撞判定按**整格方块**与扫掠范围求交/求距，不用中心点：
/// 中心点会把与扫掠带只差半格的模型边角漏掉（190 文件里高模型边缘 0.27mm 的实例）。
fn cell_touches_box(x: f64, y: f64, cell: f64, b: &Box4) -> bool {
    let h = cell * 0.5;
    x + h >= b.x_min && x - h <= b.x_max && y + h >= b.y_min && y - h <= b.y_max
}

/// 格方块到轴对齐矩形的最小欧氏距离（忽略格中心到矩形的减法误差）。
fn cell_dist_to_rect(x: f64, y: f64, cell: f64, r: &Box4) -> f64 {
    let h = cell * 0.5;
    let dx = if x + h < r.x_min {
        r.x_min - (x + h)
    } else if x - h > r.x_max {
        x - h - r.x_max
    } else {
        0.0
    };
    let dy = if y + h < r.y_min {
        r.y_min - (y + h)
    } else if y - h > r.y_max {
        y - h - r.y_max
    } else {
        0.0
    };
    (dx * dx + dy * dy).sqrt()
}

/// 分层档 `part` 字符串 → 稳定静态标签。
fn layer_part(part: &str) -> &'static str {
    match part {
        "nozzle" => "nozzle",
        "toolhead" => "toolhead",
        "rod" => "rod",
        _ => "lid",
    }
}

/// 某个格子按塔位置分到的档与允许上升高度（唯一出口：事实判定与挪塔复检共用）。
/// 分层轮廓走整格方块（保守半格）；无分层表的旧口径保持点判定，不改旧行为。
fn cell_threshold(
    x: f64,
    y: f64,
    cell: f64,
    geometry: &CompactTowerGeometry,
    params: &CompactClearanceParams,
) -> (f64, &'static str) {
    let (nozzle_limit, body_limit) = noz_extent(params);
    let margin = collision_margin(params);
    if !geometry.head_layers.is_empty() {
        if cell_dist_to_rect(x, y, cell, &geometry.hull) < nozzle_limit + margin {
            return (0.0, "nozzle");
        }
        let mut best = (params.lid_height, "lid");
        for l in &geometry.head_layers {
            let sweep = inflate_box(&l.sweep, margin);
            if l.from_z < best.0 && cell_touches_box(x, y, cell, &sweep) {
                best = (l.from_z, layer_part(&l.part));
            }
        }
        return best;
    }
    if dist_to_rect(x, y, &geometry.hull) < nozzle_limit + margin {
        return (0.0, "nozzle");
    }
    if dist_to_rect(x, y, &geometry.body_base) < body_limit + margin {
        (params.nozzle_height, "toolhead")
    } else if y >= geometry.rod_band.y_min - margin && y <= geometry.rod_band.y_max + margin {
        (params.rod_height, "rod")
    } else {
        (params.lid_height, "lid")
    }
}

/// 行区间 `[c0, c1]` 的 `w` 最大值（行向稀疏表 O(1)）。
fn row_range_max(state: &ClearanceState, row: usize, c0: usize, c1: usize) -> f32 {
    if c0 > c1 || row >= state.rows {
        return 0.0;
    }
    let len = c1 - c0 + 1;
    let level = (usize::BITS - 1 - len.leading_zeros()) as usize;
    let span = 1usize << level;
    let base = level * state.rows * state.cols + row * state.cols;
    let a = state.row_sparse[base + c0];
    let b = state.row_sparse[base + (c1 + 1 - span)];
    if a > b { a } else { b }
}

/// 与 `cell_touches_box` 等价的格子索引范围：格方块与 `b` 相交的格子。
fn cell_ranges_touch(
    b: &Box4,
    bed: &Box4,
    cell: f64,
    cols: usize,
    rows: usize,
) -> Option<(usize, usize, usize, usize)> {
    let half = cell * 0.5;
    let lo_x = ((b.x_min - half - bed.x_min) / cell - 0.5 - 1e-9).ceil();
    let hi_x = ((b.x_max + half - bed.x_min) / cell - 0.5 + 1e-9).floor();
    let lo_y = ((b.y_min - half - bed.y_min) / cell - 0.5 - 1e-9).ceil();
    let hi_y = ((b.y_max + half - bed.y_min) / cell - 0.5 + 1e-9).floor();
    if hi_x < lo_x || hi_y < lo_y {
        return None;
    }
    let c0 = lo_x.max(0.0) as usize;
    let c1 = hi_x.min((cols as f64) - 1.0) as usize;
    let r0 = lo_y.max(0.0) as usize;
    let r1 = hi_y.min((rows as f64) - 1.0) as usize;
    if c0 > c1 || r0 > r1 {
        return None;
    }
    Some((c0, c1, r0, r1))
}

/// 矩形 `b` 触及的格子里的最大 `w`（整格相交口径，与 `cell_touches_box` 一致）。
fn rect_touch_max(state: &ClearanceState, b: &Box4) -> f32 {
    let Some((c0, c1, r0, r1)) =
        cell_ranges_touch(b, &state.bed, state.cell, state.cols, state.rows)
    else {
        return 0.0;
    };
    let mut out = 0.0f32;
    for r in r0..=r1 {
        let m = row_range_max(state, r, c0, c1);
        if m > out {
            out = m;
        }
    }
    out
}

/// 平移候选塔位后是否**存在**碰撞（挪塔搜索、问句候选与复检共用同一阈值出口）。
///
/// 与 [`evaluate_collision`] 共用 [`cell_threshold`] 的阈值口径：分层档用扫掠矩形与
/// `w` 的区间最大值比较，喷嘴/机身圆角区做整格距离判定；喷嘴环与旧单档保持同一数学条件。
pub fn state_collides_at(
    state: &ClearanceState,
    ir: &Ir,
    final_tower_height: f64,
    params: &CompactClearanceParams,
    printable: Box4,
    candidate: [f64; 2],
) -> bool {
    if (state.global_max_w as f64) > params.lid_height + CLEARANCE_EPS {
        return true;
    }
    let geometry = tower_geometry_at(ir, candidate, final_tower_height, params, printable);
    let (bed, cell) = (state.bed, state.cell);
    let (cols, rows) = (state.cols, state.rows);
    let (nozzle_limit, body_limit) = noz_extent(params);
    let margin = collision_margin(params);
    let nozzle_reach = nozzle_limit + margin;
    let body_reach = body_limit + margin;

    let scan_nozzle = |b: &Box4| -> bool {
        let Some((c0, c1, r0, r1)) = cell_ranges_touch(b, &bed, cell, cols, rows) else {
            return false;
        };
        for r in r0..=r1 {
            let cy = bed.y_min + (r as f64 + 0.5) * cell;
            for c in c0..=c1 {
                let idx = r * cols + c;
                if state.w[idx] <= CLEARANCE_EPS as f32 {
                    continue;
                }
                let cx = bed.x_min + (c as f64 + 0.5) * cell;
                if cell_dist_to_rect(cx, cy, cell, &geometry.hull) < nozzle_reach {
                    return true;
                }
            }
        }
        false
    };

    let nozzle_zone = Box4 {
        x_min: geometry.hull.x_min - nozzle_reach,
        x_max: geometry.hull.x_max + nozzle_reach,
        y_min: geometry.hull.y_min - nozzle_reach,
        y_max: geometry.hull.y_max + nozzle_reach,
    };
    if scan_nozzle(&nozzle_zone) {
        return true;
    }

    if !geometry.head_layers.is_empty() {
        for l in &geometry.head_layers {
            if l.from_z >= params.lid_height {
                continue;
            }
            let sweep = inflate_box(&l.sweep, margin);
            if (rect_touch_max(state, &sweep) as f64) > l.from_z + CLEARANCE_EPS {
                return true;
            }
        }
        return false;
    }

    // 旧单档：工具头本体圆角矩形区允许 nozzle_height；X 杆 Y 带允许 rod_height；其余上盖。
    let body_zone = Box4 {
        x_min: geometry.body_base.x_min - body_reach,
        x_max: geometry.body_base.x_max + body_reach,
        y_min: geometry.body_base.y_min - body_reach,
        y_max: geometry.body_base.y_max + body_reach,
    };
    if (rect_touch_max(state, &body_zone) as f64) > params.nozzle_height + CLEARANCE_EPS
        && let Some((c0, c1, r0, r1)) = cell_ranges_touch(&body_zone, &bed, cell, cols, rows)
    {
        for r in r0..=r1 {
            let cy = bed.y_min + (r as f64 + 0.5) * cell;
            for c in c0..=c1 {
                let idx = r * cols + c;
                let w = state.w[idx] as f64;
                if w <= params.nozzle_height + CLEARANCE_EPS {
                    continue;
                }
                let cx = bed.x_min + (c as f64 + 0.5) * cell;
                if dist_to_rect(cx, cy, &geometry.body_base) < body_reach {
                    return true;
                }
            }
        }
    }
    let rod_band = inflate_box(&geometry.rod_band, margin);
    if rod_band.y_max >= bed.y_min && rod_band.y_min <= bed.y_max {
        let y0 = (((rod_band.y_min - bed.y_min) / cell).floor().max(0.0) as usize)
            .min(rows.saturating_sub(1));
        let y1 = (((rod_band.y_max - bed.y_min) / cell).floor().max(0.0) as usize)
            .min(rows.saturating_sub(1));
        for r in y0..=y1 {
            if (row_range_max(state, r, 0, cols - 1) as f64) > params.rod_height + CLEARANCE_EPS {
                return true;
            }
        }
    }
    false
}

/// 对给定塔位生成完整碰撞事实与是否碰撞标志；干净位置也返回可画图的完整事实。
pub fn evaluate_at(
    state: &ClearanceState,
    geometry: &CompactTowerGeometry,
    params: &CompactClearanceParams,
    schedule: &CompactSchedule,
    printable: Box4,
) -> (bool, CompactTowerCollisionFacts) {
    let n = state.cols * state.rows;
    let mut offender_mask = vec![false; n];
    let mut offender_w = vec![0f32; n];
    let mut hit_layer = vec![u32::MAX; n];
    let mut hit_part = vec![0u8; n]; // 1 nozzle,2 toolhead,3 rod,4 lid
    let mut hit_allowed = vec![0f32; n];
    let mut by_layer_max: std::collections::HashMap<usize, (f64, String, f64, f64)> =
        std::collections::HashMap::new();
    let mut worst: Option<(CompactCollisionDetail, Vec<[f64; 2]>)> = None;
    let mut any = false;

    for &idx in &state.active_cells {
        let w = state.w[idx] as f64;
        if w <= CLEARANCE_EPS {
            continue;
        }
        let c = idx % state.cols;
        let r = idx / state.cols;
        let cy = state.bed.y_min + (r as f64 + 0.5) * state.cell;
        let cx = state.bed.x_min + (c as f64 + 0.5) * state.cell;
        let (threshold, part) = cell_threshold(cx, cy, state.cell, geometry, params);
        if w <= threshold + CLEARANCE_EPS {
            continue;
        }
        {
            any = true;
            offender_mask[idx] = true;
            offender_w[idx] = w as f32;
            let layer = state.w_layer[idx] as usize;
            hit_layer[idx] = layer as u32;
            hit_part[idx] = match part {
                "nozzle" => 1,
                "toolhead" => 2,
                "rod" => 3,
                _ => 4,
            };
            hit_allowed[idx] = threshold as f32;
            let excess = w - threshold;
            let entry = by_layer_max
                .entry(layer)
                .or_insert((0.0, String::new(), 0.0, 0.0));
            if excess > entry.0 {
                *entry = (excess, part.to_string(), threshold, w);
            }
            let better = match &worst {
                Some((w_detail, _)) => excess > w_detail.excess + 1e-9,
                None => true,
            };
            if better {
                let detail = CompactCollisionDetail {
                    part: part.to_string(),
                    layer_index: layer,
                    layer_z: schedule.layer(layer).map_or(0.0, |l| l.top_z),
                    tower_z: schedule.layer(layer).map_or(0.0, |l| l.tower_start_z),
                    allowed_rise: threshold,
                    max_rise: w,
                    excess,
                    cell_count: 0,
                };
                worst = Some((detail, vec![[cx, cy]]));
            } else {
                match worst.as_mut() {
                    Some((detail, pts))
                        if (excess - detail.excess).abs() <= 1e-9 && pts.len() < 64 =>
                    {
                        pts.push([cx, cy]);
                    }
                    _ => {}
                }
            }
        }
    }

    // 连通块 → 越界障碍轮廓（最多 8 块，按最大超限排序）。
    let components = grid_components(&offender_mask, state.cols, state.rows);
    let mut offenders: Vec<CompactOffender> = Vec::new();
    let mut all_conflict_cells: Vec<(usize, f64)> = Vec::new();
    for comp in &components {
        let mut best_idx = comp[0];
        let mut max_excess = 0.0f64;
        for &idx in comp {
            let ex = offender_w[idx] as f64 - hit_allowed[idx] as f64;
            if ex > max_excess {
                max_excess = ex;
                best_idx = idx;
            }
        }
        let layer = hit_layer[best_idx] as usize;
        let part = match hit_part[best_idx] {
            1 => "nozzle",
            2 => "toolhead",
            3 => "rod",
            _ => "lid",
        };
        let outline = component_outline(comp, &state.bed, state.cell, state.cols);
        offenders.push(CompactOffender {
            part: part.to_string(),
            layer_index: layer,
            layer_z: schedule.layer(layer).map_or(0.0, |l| l.top_z),
            tower_z: schedule.layer(layer).map_or(0.0, |l| l.tower_start_z),
            allowed_rise: hit_allowed[best_idx] as f64,
            max_rise: offender_w[best_idx] as f64,
            excess: max_excess,
            cell_count: comp.len(),
            outline,
        });
        for &idx in comp {
            all_conflict_cells.push((idx, offender_w[idx] as f64));
        }
    }
    offenders.sort_by(|a, b| {
        b.excess
            .partial_cmp(&a.excess)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.cell_count.cmp(&a.cell_count))
    });
    offenders.truncate(8);

    all_conflict_cells.sort_by(|a, b| {
        (b.1 - a.1)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut conflict_points: Vec<[f64; 2]> = Vec::new();
    if !all_conflict_cells.is_empty() {
        let total = all_conflict_cells.len();
        let step = (total / 200).max(1);
        for &(idx, _) in all_conflict_cells.iter().step_by(step) {
            let c = idx % state.cols;
            let r = idx / state.cols;
            conflict_points.push([
                state.bed.x_min + (c as f64 + 0.5) * state.cell,
                state.bed.y_min + (r as f64 + 0.5) * state.cell,
            ]);
            if conflict_points.len() >= 200 {
                break;
            }
        }
    }

    // 层采样：保留层全部在 `layer_meta`；合并本几何下的命中结果，封顶 200。
    let mut samples: Vec<CompactLayerSample> = Vec::with_capacity(state.layer_meta.len());
    for m in &state.layer_meta {
        let hit = by_layer_max.get(&m.layer_index);
        let mut sample = CompactLayerSample {
            layer_index: m.layer_index,
            layer_z: m.layer_z,
            tower_z: m.tower_z,
            tower_top_z: m.tower_top_z,
            model_top_z: m.model_top_z,
            collided: false,
            part: None,
            allowed_rise: None,
            max_rise: None,
        };
        if let Some((_, part, allowed, max_rise)) = hit {
            sample.collided = true;
            sample.part = Some(part.clone());
            sample.allowed_rise = Some(*allowed);
            sample.max_rise = Some(*max_rise);
        } else {
            sample.max_rise = Some((m.model_top_z - m.tower_z).max(0.0));
        }
        samples.push(sample);
    }
    let samples = sample_layers(samples, 200);

    let (mut worst_detail, mut worst_points) = worst.take().unwrap_or_default();
    worst_detail.cell_count = all_conflict_cells.len();
    if worst_points.is_empty() {
        worst_points = conflict_points.iter().take(32).copied().collect();
    }
    let _ = worst_points;

    /* 兼容旧前端的 bodyRing / rodBand：有分层轮廓时写成主工具头档（导风罩）与 X 横梁的
     * 长方形扫掠框，旧界面也能画出接近真实的范围；无分层时保持旧圆环/旧杆带。 */
    let (body_ring, rod_band) = if geometry.head_layers.is_empty() {
        (geometry.body_ring.clone(), geometry.rod_band)
    } else {
        let main = geometry
            .head_layers
            .iter()
            .filter(|l| l.part == "toolhead")
            .max_by(|a, b| {
                rect_area(&a.sweep)
                    .partial_cmp(&rect_area(&b.sweep))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        let beam = geometry.head_layers.iter().find(|l| l.id == "beam");
        (
            main.map(|l| rect_polygon(&l.sweep))
                .unwrap_or_else(|| geometry.body_ring.clone()),
            beam.map(|l| l.sweep).unwrap_or(geometry.rod_band),
        )
    };

    let facts = CompactTowerCollisionFacts {
        tower_bbox: geometry.tower_bbox,
        tower_hull: rect_polygon(&geometry.hull),
        nozzle_ring: geometry.nozzle_ring.clone(),
        body_ring,
        rod_band,
        head_layers: geometry.head_layers.clone(),
        profile_family: geometry.profile_family.clone(),
        front_profile: axis_profile(state, true, PROFILE_CAP),
        side_profile: axis_profile(state, false, PROFILE_CAP),
        tower_shape: Some(geometry.tower_shape.clone()),
        printable,
        clearance: params.clone(),
        collision_margin: collision_margin(params),
        model_outlines: Vec::new(),
        model_boxes: Vec::new(),
        model_raster: None,
        front_raster: None,
        side_raster: None,
        worst: worst_detail,
        offenders,
        model_polygons: state.model_polygons.clone(),
        conflict_points,
        total_layers: schedule.layers.len(),
        model_max_z: state.model_max_z,
        compacted_top_z: schedule.final_top_z,
        layers: samples,
    };
    (any, facts)
}

/// 对给定塔位生成完整碰撞事实；没撞返回 `None`。
pub fn evaluate_collision(
    state: &ClearanceState,
    geometry: &CompactTowerGeometry,
    params: &CompactClearanceParams,
    schedule: &CompactSchedule,
    printable: Box4,
) -> Option<CompactTowerCollisionFacts> {
    let (has_collision, facts) = evaluate_at(state, geometry, params, schedule, printable);
    has_collision.then_some(facts)
}

fn rect_area(b: &Box4) -> f64 {
    (b.x_max - b.x_min).max(0.0) * (b.y_max - b.y_min).max(0.0)
}

/// 投影剪影点数上限（正视图/左侧视图各一条）。
const PROFILE_CAP: usize = 120;

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// 把 `final_top` 栅格按 X 列 / Y 行取最高模型高度，压成 ≤`cap` 点的折线 `[坐标, 最高Z]`。
/// 无模型返回空；空列/空行保留 `0` 当基线，前端画剪影时不断开。
fn axis_profile(state: &ClearanceState, by_x: bool, cap: usize) -> Vec<[f64; 2]> {
    let (n, m) = if by_x {
        (state.cols, state.rows)
    } else {
        (state.rows, state.cols)
    };
    if n == 0 || m == 0 {
        return Vec::new();
    }
    let mut tops = vec![0f64; n];
    if by_x {
        for (j, top) in tops.iter_mut().enumerate() {
            let mut best = 0f64;
            for i in 0..m {
                let z = state.final_top[i * state.cols + j] as f64;
                if z > best {
                    best = z;
                }
            }
            *top = best;
        }
    } else {
        for (j, top) in tops.iter_mut().enumerate() {
            let row = &state.final_top[j * state.cols..(j + 1) * state.cols];
            let mut best = 0f64;
            for &zv in row {
                let z = zv as f64;
                if z > best {
                    best = z;
                }
            }
            *top = best;
        }
    }
    if tops.iter().all(|&z| z <= 0.0) {
        return Vec::new();
    }
    let step = n.div_ceil(cap.max(1)).max(1);
    let origin = if by_x {
        state.bed.x_min
    } else {
        state.bed.y_min
    };
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(n.div_ceil(step));
    let mut start = 0;
    while start < n {
        let end = (start + step).min(n);
        let mx = tops[start..end].iter().fold(0f64, |a, &b| a.max(b));
        let coord = origin + (start as f64 + end as f64) * 0.5 * state.cell;
        out.push([round2(coord), round2(mx)]);
        start = end;
    }
    out
}

/// 保留层采样：有碰撞事实时直接用事实里的（含碰撞标注），否则按 `state.layer_meta`
/// 生成一份「没撞」的完整高度曲线采样。
pub fn layer_samples_for_record(
    state: &ClearanceState,
    facts: Option<&CompactTowerCollisionFacts>,
) -> Vec<CompactLayerSample> {
    if let Some(f) = facts {
        return f.layers.clone();
    }
    let samples: Vec<CompactLayerSample> = state
        .layer_meta
        .iter()
        .map(|m| CompactLayerSample {
            layer_index: m.layer_index,
            layer_z: m.layer_z,
            tower_z: m.tower_z,
            tower_top_z: m.tower_top_z,
            model_top_z: m.model_top_z,
            collided: false,
            part: None,
            allowed_rise: None,
            max_rise: Some((m.model_top_z - m.tower_z).max(0.0)),
        })
        .collect();
    sample_layers(samples, 200)
}

pub fn collision_detail(facts: &CompactTowerCollisionFacts) -> String {
    let w = &facts.worst;
    format!(
        "part={}, layer={}, layerZ={:.2}mm, towerZ={:.2}mm, allowedRise={:.2}mm, maxRise={:.2}mm",
        w.part, w.layer_index, w.layer_z, w.tower_z, w.allowed_rise, w.max_rise
    )
}

fn sample_layers(samples: Vec<CompactLayerSample>, cap: usize) -> Vec<CompactLayerSample> {
    if samples.len() <= cap {
        return samples;
    }
    let n = samples.len();
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut picks = Vec::new();
    for k in 1..cap.saturating_sub(1) {
        let idx = k * (n - 1) / (cap - 1).max(1);
        picks.push(idx);
    }
    // 碰撞层优先：抽样落在非碰撞层而区间里有碰撞层时，换成碰撞层。
    for k in 0..picks.len() {
        let idx = picks[k];
        if samples[idx].collided {
            keep[idx] = true;
            continue;
        }
        let next_idx = if k + 1 < picks.len() {
            picks[k + 1]
        } else {
            n - 1
        };
        if let Some(hit) = (idx + 1..next_idx).find(|&j| samples[j].collided) {
            keep[hit] = true;
            picks[k] = hit;
        } else {
            keep[idx] = true;
        }
    }
    // 仍未覆盖到的碰撞层（超过 40 个时等距抽 40 个）。
    let mut missing: Vec<usize> = (0..n)
        .filter(|&i| samples[i].collided && !keep[i])
        .collect();
    if !missing.is_empty() {
        let step = (missing.len() / 40).max(1);
        let chosen: Vec<usize> = missing.iter().step_by(step).copied().collect();
        for i in chosen {
            keep[i] = true;
        }
        missing.clear();
    }
    samples
        .into_iter()
        .enumerate()
        .filter(|(i, _)| keep[*i])
        .map(|(_, s)| s)
        .collect()
}

fn grid_components(mask: &[bool], cols: usize, rows: usize) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut seen = vec![false; mask.len()];
    let mut stack: Vec<usize> = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            if !mask[idx] || seen[idx] {
                continue;
            }
            seen[idx] = true;
            stack.push(idx);
            let mut cells = Vec::new();
            while let Some(i) = stack.pop() {
                cells.push(i);
                let x = i % cols;
                let y = i / cols;
                let neigh = [
                    if x > 0 { Some(i - 1) } else { None },
                    if x + 1 < cols { Some(i + 1) } else { None },
                    if y > 0 { Some(i - cols) } else { None },
                    if y + 1 < rows { Some(i + cols) } else { None },
                ];
                for n in neigh.into_iter().flatten() {
                    if mask[n] && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
            out.push(cells);
        }
    }
    out
}

fn component_outline(cells: &[usize], bed: &Box4, cell: f64, cols: usize) -> Vec<[f64; 2]> {
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(cells.len() * 4);
    for &idx in cells {
        let c = (idx % cols) as f64;
        let r = (idx / cols) as f64;
        let x0 = bed.x_min + c * cell;
        let y0 = bed.y_min + r * cell;
        pts.push([x0, y0]);
        pts.push([x0 + cell, y0]);
        pts.push([x0 + cell, y0 + cell]);
        pts.push([x0, y0 + cell]);
    }
    simplify_polygon(crate::postproc::disk::wipe::convex_hull(&pts), 24)
}

fn final_top_polygons(
    top: &[f32],
    bed: &Box4,
    cell: f64,
    cols: usize,
    rows: usize,
) -> Vec<Vec<[f64; 2]>> {
    let mask: Vec<bool> = top.iter().map(|&v| v > 0.0).collect();
    let mut comps = grid_components(&mask, cols, rows);
    comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
    comps.truncate(12);
    comps
        .iter()
        .map(|c| component_outline(c, bed, cell, cols))
        .collect()
}

pub(crate) fn expand_box(b: &Box4, amount: f64) -> Box4 {
    if amount <= 0.0 {
        return *b;
    }
    Box4 {
        x_min: b.x_min - amount,
        x_max: b.x_max + amount,
        y_min: b.y_min - amount,
        y_max: b.y_max + amount,
    }
}

pub(crate) fn rect_polygon(b: &Box4) -> Vec<[f64; 2]> {
    vec![
        [b.x_min, b.y_min],
        [b.x_max, b.y_min],
        [b.x_max, b.y_max],
        [b.x_min, b.y_max],
    ]
}

/// 矩形外扩 `radius` 的圆角矩形多边形（顺时针，段数够画图不毛糙）。
pub(crate) fn rounded_rect_polygon(b: &Box4, radius: f64, seg: usize) -> Vec<[f64; 2]> {
    if radius <= 1e-9 {
        return rect_polygon(b);
    }
    let seg = seg.max(2);
    let corners = [
        (b.x_max - radius, b.y_max - radius, 0.0f64),
        (
            b.x_min + radius,
            b.y_max - radius,
            std::f64::consts::FRAC_PI_2,
        ),
        (b.x_min + radius, b.y_min + radius, std::f64::consts::PI),
        (
            b.x_max - radius,
            b.y_min + radius,
            3.0 * std::f64::consts::FRAC_PI_2,
        ),
    ];
    let mut out = Vec::with_capacity(4 * (seg + 1));
    for (cx, cy, start) in corners {
        for i in 0..=seg {
            let a = start + (std::f64::consts::FRAC_PI_2) * (i as f64 / seg as f64);
            out.push([cx + radius * a.cos(), cy + radius * a.sin()]);
        }
    }
    out
}

fn simplify_polygon(points: Vec<[f64; 2]>, max_points: usize) -> Vec<[f64; 2]> {
    let mut pts = points;
    while pts.len() > max_points && pts.len() > 3 {
        let n = pts.len();
        let mut best = 0usize;
        let mut best_score = f64::INFINITY;
        for i in 0..n {
            let a = pts[(i + n - 1) % n];
            let b = pts[i];
            let c = pts[(i + 1) % n];
            let cross = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
            if cross < best_score {
                best_score = cross;
                best = i;
            }
        }
        pts.remove(best);
    }
    pts
}

/// `bed`（可打印区）按 `printable_area_of` 或机型范围取；与 `disk::collision` 同口径。
pub fn printable_of(lines: &[String], ir: &Ir) -> Box4 {
    match crate::postproc::disk::collision::printable_area_of(lines) {
        Some(b) => b,
        None => Box4 {
            x_min: ir.machine.min_x,
            x_max: ir.machine.max_x,
            y_min: ir.machine.min_y,
            y_max: ir.machine.max_y,
        },
    }
}

/// 未用到但保留给诊断与测试的常量（与上游 `PRINTABLE` 同义）。
pub const _CLEARANCE_SLACK_MM: f64 = CLEARANCE_SLACK;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_ring_covers_expected_extent() {
        let b = Box4 {
            x_min: 10.0,
            x_max: 30.0,
            y_min: 10.0,
            y_max: 30.0,
        };
        let ring = rounded_rect_polygon(&expand_box(&b, 2.0), 1.9, 4);
        assert!(ring.len() >= 16);
        let min_x = ring.iter().fold(f64::INFINITY, |a, p| a.min(p[0]));
        assert!((min_x - 8.0).abs() < 1e-6, "min_x={min_x}");
    }

    #[test]
    fn dist_to_rect_is_zero_inside_and_euclidean_outside() {
        let b = Box4 {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        assert_eq!(dist_to_rect(5.0, 5.0, &b), 0.0);
        assert_eq!(dist_to_rect(13.0, 14.0, &b), 5.0);
    }

    fn margin_params(margin: f64) -> CompactClearanceParams {
        CompactClearanceParams {
            nozzle_cone_radius: NOZZLE_CONE_RADIUS,
            body_radius: 73.0,
            rod_height: 20.0,
            rod_distance: 56.5,
            lid_height: 100.0,
            nozzle_height: 4.76,
            spiral_reach: 0.0,
            z_hop: 0.4,
            front_extra: 0.0,
            collision_margin: margin,
            pen_offset_x: 0.0,
            pen_offset_y: 0.0,
            pen_offset_z: 0.0,
        }
    }

    fn geometry_with(hull: Box4, sweep: Box4, from_z: f64) -> CompactTowerGeometry {
        CompactTowerGeometry {
            tower_bbox: hull,
            hull,
            body_base: hull,
            nozzle_ring: Vec::new(),
            body_ring: Vec::new(),
            rod_band: Box4 {
                x_min: 0.0,
                x_max: 10.0,
                y_min: 0.0,
                y_max: 10.0,
            },
            head_layers: vec![CompactHeadLayer {
                id: "shroud".to_string(),
                part: "toolhead".to_string(),
                from_z,
                sweep,
            }],
            profile_family: "a".to_string(),
            tower_shape: TowerShape {
                outer_structure: "brim".to_string(),
                body_mm: 19.58,
                rib_width: 0.0,
                rib_extra_length: 0.0,
                rib_fillet_wall: false,
                sheath_base_expand: 0.0,
            },
        }
    }

    fn layered_geometry() -> CompactTowerGeometry {
        // 塔壳收在中心（4.5..5.5），让喷嘴区不干扰工具头扫掠四边余量判据。
        let hull = Box4 {
            x_min: 4.5,
            x_max: 5.5,
            y_min: 4.5,
            y_max: 5.5,
        };
        let sweep = Box4 {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        geometry_with(hull, sweep, 4.0)
    }

    #[test]
    fn margin_expands_toolhead_sweep_on_all_sides_and_diagonals() {
        let g = layered_geometry();
        let p0 = margin_params(0.0);
        let p5 = margin_params(5.0);
        assert_eq!(
            inflate_box(&g.head_layers[0].sweep, 5.0),
            Box4 {
                x_min: -5.0,
                x_max: 15.0,
                y_min: -5.0,
                y_max: 15.0,
            }
        );
        // 4.9 落在余量边界内、5.1 在外面：上 / 下 / 左 / 右都成立。
        for (x, y, inside) in [
            (14.9, 5.0, true),
            (15.1, 5.0, false),
            (-4.9, 5.0, true),
            (-5.1, 5.0, false),
            (5.0, 14.9, true),
            (5.0, 15.1, false),
            (5.0, -4.9, true),
            (5.0, -5.1, false),
            // 斜向按外扩后的矩形同样覆盖（≥5mm 的保守余量）。
            (14.9, 14.9, true),
            (15.1, 15.1, false),
        ] {
            let (th5, part5) = cell_threshold(x, y, 0.0, &g, &p5);
            let (th0, part0) = cell_threshold(x, y, 0.0, &g, &p0);
            if inside {
                assert_eq!((th5, part5), (4.0, "toolhead"), "point {x},{y}");
                if th0 != 4.0 {
                    assert_eq!(part0, "lid", "margin 0 point {x},{y}");
                }
            } else {
                assert_eq!((th5, part5), (100.0, "lid"), "point {x},{y}");
            }
        }
    }

    #[test]
    fn margin_also_extends_nozzle_ring_euclidean_distance() {
        let hull = Box4 {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        let g = geometry_with(hull, hull, 4.0);
        let p0 = margin_params(0.0);
        let p5 = margin_params(5.0);
        // 旧归档余量为 0 时 (14.7, 5) 在喷嘴区外；新余量 5 下距 hull=4.7 < 3.8+5 判喷嘴。
        assert_ne!(cell_threshold(14.7, 5.0, 0.0, &g, &p0).1, "nozzle");
        assert_eq!(cell_threshold(14.7, 5.0, 0.0, &g, &p5), (0.0, "nozzle"));
        // 斜向欧氏距离：sqrt(6.2² + 6.2²) ≈ 8.77 < 8.8 仍判喷嘴。
        assert_ne!(cell_threshold(16.2, 16.2, 0.0, &g, &p0).1, "nozzle");
        assert_eq!(cell_threshold(16.2, 16.2, 0.0, &g, &p5), (0.0, "nozzle"));
        // 稍远一点超过 8.8mm 则不判喷嘴：sqrt(6.3² + 6.3²) ≈ 8.91。
        let d = cell_dist_to_rect(16.3, 16.3, 0.0, &g.hull);
        assert!(d > 8.8, "d={d}");
        assert_eq!(cell_threshold(16.3, 16.3, 0.0, &g, &p5), (100.0, "lid"));
    }

    #[test]
    fn margin_does_not_weaken_p_series_whole_bed_20mm() {
        let hull = Box4 {
            x_min: 0.0,
            x_max: 10.0,
            y_min: 0.0,
            y_max: 10.0,
        };
        let g = geometry_with(
            hull,
            Box4 {
                x_min: 0.0,
                x_max: 256.0,
                y_min: 0.0,
                y_max: 256.0,
            },
            20.0,
        );
        let p = margin_params(10.0);
        assert_eq!(cell_threshold(50.0, 50.0, 0.0, &g, &p), (20.0, "toolhead"));
        assert_eq!(
            cell_threshold(128.0, 128.0, 0.0, &g, &p),
            (20.0, "toolhead")
        );
    }
}
