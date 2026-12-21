//! 紧凑塔的安全挪位搜索（只读，不改 IR）。
//!
//! 候选必须同时满足：
//! 1. 原版摆放约束：塔框整块在 `可摆放区`（打印区扣 `edgeZone`）、不压占用格、
//!    不与机型禁区相交；
//! 2. 新严格净空规则：按 [`ClearanceState`] 的 `W` 表判喷嘴圈 / 本体圈 / 杆带 / 上盖。

use crate::ir::Ir;
use crate::postproc::compact_tower::clearance::{
    CLEARANCE_SLACK, ClearanceState, CompactClearanceParams, NOZZLE_CONE_RADIUS, state_collides_at,
    tower_geometry,
};
use crate::postproc::disk::collision::{Box4, Occupancy};
use crate::postproc::geom;
use crate::postproc::tower::calculate_tower_bbox;

const WIPER_X_MIN: f64 = -40.0;
const WIPER_X_MAX: f64 = 260.0;
const WIPER_Y_MIN: f64 = 0.0;
const WIPER_Y_MAX: f64 = 265.0;

/// 找离当前位置最近、同时满足原版约束与新净空规则的塔左下角。
pub fn find_safe_position(
    ir: &Ir,
    state: &ClearanceState,
    occupancy: &Occupancy,
    final_tower_height: f64,
    params: &CompactClearanceParams,
    printable: Box4,
) -> Option<[f64; 2]> {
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
        return None;
    }
    let place = placement_bed(ir, &printable);
    let lo_x = place.x_min.max(WIPER_X_MIN);
    let hi_x = place.x_max.min(WIPER_X_MAX) - w;
    let lo_y = place.y_min.max(WIPER_Y_MIN);
    let hi_y = place.y_max.min(WIPER_Y_MAX) - h;
    if hi_x < lo_x || hi_y < lo_y {
        return None;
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
        if occupancy.overlaps(&b) {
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
        if state_collides_at(state, ir, final_tower_height, params, printable, [x, y]) {
            return false;
        }
        true
    };

    let step = (w.min(h) / 4.0).clamp(2.0, 8.0);
    let mut best: Option<(f64, [f64; 2])> = None;
    let consider = |x: f64, y: f64, best: &mut Option<(f64, [f64; 2])>| {
        if !fits(x, y) {
            return;
        }
        let d = (x - orig[0]).powi(2) + (y - orig[1]).powi(2);
        let nearer = match best {
            Some((bd, _)) => d < *bd - 1e-9,
            None => true,
        };
        if nearer {
            *best = Some((d, [x, y]));
        }
    };

    let mut x = lo_x;
    while x <= hi_x + 1e-9 {
        let mut y = lo_y;
        while y <= hi_y + 1e-9 {
            consider(x, y, &mut best);
            y += step;
        }
        x += step;
    }
    // 细搜：在粗搜最优点 ±step 内按 1mm 步进再收一遍。
    if let Some((_, [bx, by])) = best {
        let rx0 = (bx - step).max(lo_x);
        let rx1 = (bx + step).min(hi_x);
        let ry0 = (by - step).max(lo_y);
        let ry1 = (by + step).min(hi_y);
        let mut fx = rx0;
        while fx <= rx1 + 1e-9 {
            let mut fy = ry0;
            while fy <= ry1 + 1e-9 {
                consider(fx, fy, &mut best);
                fy += 1.0;
            }
            fx += 1.0;
        }
    }
    let _ = (NOZZLE_CONE_RADIUS, CLEARANCE_SLACK);
    let _ = tower_geometry;
    best.map(|(_, p)| p)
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
