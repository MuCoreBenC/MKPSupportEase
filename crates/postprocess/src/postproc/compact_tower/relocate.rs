//! 紧凑塔的安全挪位搜索（只读，不改 IR）。
//!
//! 候选必须同时满足：
//! 1. 原版摆放约束：塔框整块在 `可摆放区`（打印区扣 `edgeZone`）、不压占用格、
//!    不与机型禁区相交；
//! 2. 与复检同一个严格净空判据（[`state_collides_at`]，内部共用 `cell_threshold`），
//!    含 A 系列分层轮廓 / P 系列整床 20mm / 旧单档规则。
//!
//! 搜索会返回按到原塔位距离升序排列的全部已验证候选，供事务在挪后复检失败时
//! 换下一个候选；后续“不设默认位置、自动找位”可直接复用同一入口。

use crate::ir::Ir;
use crate::postproc::compact_tower::clearance::{
    ClearanceState, CompactClearanceParams, state_collides_at,
};
use crate::postproc::disk::collision::{Box4, Occupancy};
use crate::postproc::geom;
use crate::postproc::tower::calculate_tower_bbox;

const WIPER_X_MIN: f64 = -40.0;
const WIPER_X_MAX: f64 = 260.0;
const WIPER_Y_MIN: f64 = 0.0;
const WIPER_Y_MAX: f64 = 265.0;

/// 已验证的安全候选（机器坐标 = 塔框左下角）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacementCandidate {
    pub pos: [f64; 2],
    pub distance_mm: f64,
}

/// 找离当前位置最近、同时满足原版约束与新净空规则的塔左下角（兼容入口）。
pub fn find_safe_position(
    ir: &Ir,
    state: &ClearanceState,
    occupancy: &Occupancy,
    final_tower_height: f64,
    params: &CompactClearanceParams,
    printable: Box4,
) -> Option<[f64; 2]> {
    search_safe_positions(
        ir,
        state,
        occupancy,
        final_tower_height,
        params,
        printable,
        1,
    )
    .into_iter()
    .next()
    .map(|c| c.pos)
}

/// 枚举并按到原位距离排序的安全候选；每个候选都已用与复检同一个判据检查过。
pub fn search_safe_positions(
    ir: &Ir,
    state: &ClearanceState,
    occupancy: &Occupancy,
    final_tower_height: f64,
    params: &CompactClearanceParams,
    printable: Box4,
    limit: usize,
) -> Vec<PlacementCandidate> {
    if limit == 0 {
        return Vec::new();
    }
    let local = calculate_tower_bbox(
        &ir.wiping.outer_structure,
        ir.sheath.base_expand,
        ir.rib.extra_length,
        ir.rib.width,
        final_tower_height,
        ir.machine.nozzle_diameter,
        ir.machine.first_layer_height,
    );
    let w = local.width();
    let h = local.height();
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let place = placement_bed(ir, &printable);
    let lo_x = place.x_min.max(WIPER_X_MIN);
    let hi_x = place.x_max.min(WIPER_X_MAX) - w;
    let lo_y = place.y_min.max(WIPER_Y_MIN);
    let hi_y = place.y_max.min(WIPER_Y_MAX) - h;
    if hi_x < lo_x || hi_y < lo_y {
        return Vec::new();
    }
    let orig = [ir.wiping.wiper_x, ir.wiping.wiper_y];

    let fits = |x: f64, y: f64| -> bool {
        if x < lo_x - 1e-9 || x > hi_x + 1e-9 || y < lo_y - 1e-9 || y > hi_y + 1e-9 {
            return false;
        }
        let b = geom::BBox {
            x_min: x,
            x_max: x + w,
            y_min: y,
            y_max: y + h,
        };
        if b.x_min < place.x_min
            || b.x_max > place.x_max
            || b.y_min < place.y_min
            || b.y_max > place.y_max
        {
            return false;
        }
        /* 占用格查询也按模型四周余量外扩塔框：候选位置给模型留出可见安全间距。 */
        let margin = if params.collision_margin.is_finite() && params.collision_margin > 0.0 {
            params.collision_margin
        } else {
            0.0
        };
        let occupied_probe = geom::BBox {
            x_min: b.x_min - margin,
            x_max: b.x_max + margin,
            y_min: b.y_min - margin,
            y_max: b.y_max + margin,
        };
        if occupancy.overlaps(&occupied_probe) {
            return false;
        }
        let poly = vec![
            vec![b.x_min, b.y_min],
            vec![b.x_max, b.y_min],
            vec![b.x_max, b.y_max],
            vec![b.x_min, b.y_max],
        ];
        if ir
            .machine
            .forbidden_zones
            .iter()
            .any(|zone| geom::polygons_intersect(&poly, zone))
        {
            return false;
        }
        !state_collides_at(state, ir, final_tower_height, params, printable, [x, y])
    };

    let distance =
        |x: f64, y: f64| -> f64 { ((x - orig[0]).powi(2) + (y - orig[1]).powi(2)).sqrt() };

    let mut coarse: Vec<PlacementCandidate> = Vec::new();
    let step = (w.min(h) / 6.0).clamp(2.0, 6.0);
    let nx = (((hi_x - lo_x) / step).ceil() as i32).max(0);
    let ny = (((hi_y - lo_y) / step).ceil() as i32).max(0);
    for ix in 0..=nx {
        let x = if ix == nx {
            hi_x
        } else {
            lo_x + ix as f64 * step
        };
        for iy in 0..=ny {
            let y = if iy == ny {
                hi_y
            } else {
                lo_y + iy as f64 * step
            };
            if fits(x, y) {
                coarse.push(PlacementCandidate {
                    pos: [x, y],
                    distance_mm: distance(x, y),
                });
            }
        }
    }
    coarse.sort_by(|a, b| {
        a.distance_mm
            .partial_cmp(&b.distance_mm)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    coarse
        .dedup_by(|a, b| (a.pos[0] - b.pos[0]).abs() < 1e-6 && (a.pos[1] - b.pos[1]).abs() < 1e-6);

    // 在最靠近的若干个粗候选周围按 1mm 细搜，得到真正最近的安全位；
    // 同时保留其它粗候选，供挪后复检失败时继续换位。
    let mut out = coarse.clone();
    for cand in coarse.iter().take(12) {
        let rx0 = (cand.pos[0] - step).max(lo_x);
        let rx1 = (cand.pos[0] + step).min(hi_x);
        let ry0 = (cand.pos[1] - step).max(lo_y);
        let ry1 = (cand.pos[1] + step).min(hi_y);
        let fx_n = ((rx1 - rx0) / 1.0).ceil() as i32;
        let fy_n = ((ry1 - ry0) / 1.0).ceil() as i32;
        for ix in 0..=fx_n {
            let x = if ix == fx_n { rx1 } else { rx0 + ix as f64 };
            for iy in 0..=fy_n {
                let y = if iy == fy_n { ry1 } else { ry0 + iy as f64 };
                if fits(x, y) {
                    out.push(PlacementCandidate {
                        pos: [x, y],
                        distance_mm: distance(x, y),
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| {
        a.distance_mm
            .partial_cmp(&b.distance_mm)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.pos[0]
                    .partial_cmp(&b.pos[0])
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(
                a.pos[1]
                    .partial_cmp(&b.pos[1])
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    let mut deduped: Vec<PlacementCandidate> = Vec::new();
    for c in out {
        if deduped.last().is_some_and(|prev| {
            (prev.pos[0] - c.pos[0]).abs() < 0.05 && (prev.pos[1] - c.pos[1]).abs() < 0.05
        }) {
            continue;
        }
        deduped.push(c);
        if deduped.len() >= limit {
            break;
        }
    }
    deduped
}

fn placement_bed(ir: &Ir, bed: &Box4) -> Box4 {
    let e = if ir.machine.machine_type.is_empty() {
        0.0
    } else {
        crate::postproc::machine_dims::get_machine_dimensions(&ir.machine.machine_type).edge_zone
    };
    if e.is_nan() || e <= 0.0 {
        return *bed;
    }
    let mut b = *bed;
    if b.x_max - b.x_min > 2.0 * e {
        b.x_min += e;
        b.x_max -= e;
    }
    if b.y_max - b.y_min > 2.0 * e {
        b.y_min += e;
        b.y_max -= e;
    }
    b
}
