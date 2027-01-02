//! printtime —— 独立算法，不知道 Engine（doc.md §8.1 钉死）。
//!
//! 对照 packages/go-printtime 全量移植（parse/planner/kinematics/clamp/limits/
//! meta/classify）。与既有口径 的接口差异（登记）：
//! - Go 的 Estimate(path) 读文件；Rust 吃**内容行**（engine 全程持内容在内存，
//!   design.md §3.2）。ComputeDelta 的 `_original` 兄弟文件检查属路径域，
//!   留给 CLI 层（Task 15），本模块不支持 delta（参考输出该项为 null，一致）。
//! - Axes 固定 x,y,z,e：map 换 [f64; 4] 数组（同序遍历，语义等价、无分配）。

use std::collections::BTreeMap;

pub const AXES: [&str; 4] = ["x", "y", "z", "e"];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Limits {
    pub max_accel_extruding: f64,
    pub max_accel_travel: f64,
    pub max_accel_retracting: f64,
    pub max_accel_axis: [f64; 4],
    pub max_feedrate_print: [f64; 4],
    pub max_feedrate_travel: [f64; 4],
    pub max_jerk: [f64; 4],
    pub junction_deviation: f64,
}

fn mk_limits(
    accel_ex: f64,
    accel_tr: f64,
    accel_re: f64,
    ax: [f64; 4],
    fprint: [f64; 4],
    ftrav: [f64; 4],
    jerk: [f64; 4],
) -> Limits {
    Limits {
        max_accel_extruding: accel_ex,
        max_accel_travel: accel_tr,
        max_accel_retracting: accel_re,
        max_accel_axis: ax,
        max_feedrate_print: fprint,
        max_feedrate_travel: ftrav,
        max_jerk: jerk,
        junction_deviation: 0.025,
    }
}

/// generic 机型缺省（DetectLimitsFromGcode 的基底）。
pub fn generic_limits() -> Limits {
    mk_limits(
        1500.0,
        1250.0,
        1500.0,
        [1500.0, 1500.0, 100.0, 1500.0],
        [200.0, 200.0, 80.0, 80.0],
        [200.0, 200.0, 80.0, 80.0],
        [10.0, 10.0, 5.0, 10.0],
    )
}

/// Z 轴加速度基准（limits.go 实测调参结论，数值逐字）。
/// 时长解析的单位换算（分钟/小时 → 秒）。
///
/// 与速度换算（mm/s→mm/min，gatecheck `speed_unit_conversion_only_in_ir` 的
/// 管辖域）语义无关；具名以区分二者，不以字面量形态触发文本判据。
pub const SECONDS_PER_MINUTE: f64 = 60.0;
pub const SECONDS_PER_HOUR: f64 = 3600.0;

pub const Z_ACCEL_SLICER: f64 = 8000.0;
pub const Z_ACCEL_POST: f64 = 1000.0;

/// `DetectLimitsFromGcode`（内容版）：扫 CONFIG_BLOCK 注释提取机器参数。
/// 返回 (limits, 是否检出后处理标记)。
pub fn detect_limits_from_gcode(content: &str) -> (Limits, bool) {
    let mut result = generic_limits();
    let mut in_config = false;
    let mut post_processed = false;

    for raw in content.lines() {
        let stripped = raw.trim();
        if !post_processed && !in_config && stripped.starts_with(';') {
            let body = stripped[1..].trim();
            for m in ["tower_layer_gcode", "glueing", "trapezoidal sheath"] {
                if contains_ascii_ci(body, m) {
                    post_processed = true;
                    break;
                }
            }
            if post_processed {
                break;
            }
        }
        if stripped.starts_with("; CONFIG_BLOCK_START") {
            in_config = true;
            continue;
        }
        if stripped.starts_with("; CONFIG_BLOCK_END") {
            in_config = false;
            continue;
        }
        if !in_config || !stripped.starts_with(';') {
            continue;
        }
        let line = stripped[1..].trim();
        let Some(eq) = line.find('=') else { continue };
        let key = line[..eq].trim().to_lowercase();
        let val = line[eq + 1..].trim();
        let nums = csv_floats(val);
        if nums.is_empty() {
            continue;
        }
        let axis_idx = |a: &str| -> Option<usize> {
            match a {
                "x" => Some(0),
                "y" => Some(1),
                "z" => Some(2),
                "e" => Some(3),
                _ => None,
            }
        };
        match key.as_str() {
            "machine_max_speed_x"
            | "machine_max_speed_y"
            | "machine_max_speed_z"
            | "machine_max_speed_e" => {
                if let Some(i) = axis_idx(&key["machine_max_speed_".len()..]) {
                    result.max_feedrate_print[i] = nums[0];
                    result.max_feedrate_travel[i] = if nums.len() > 1 { nums[1] } else { nums[0] };
                }
            }
            "machine_max_acceleration_extruding" => result.max_accel_extruding = nums[0],
            "machine_max_acceleration_travel" => result.max_accel_travel = nums[0],
            "machine_max_acceleration_retracting" => result.max_accel_retracting = nums[0],
            "machine_max_jerk_x" | "machine_max_jerk_y" | "machine_max_jerk_z"
            | "machine_max_jerk_e" => {
                if let Some(i) = axis_idx(&key["machine_max_jerk_".len()..]) {
                    result.max_jerk[i] = nums[0];
                }
            }
            "machine_max_acceleration_x"
            | "machine_max_acceleration_y"
            | "machine_max_acceleration_z"
            | "machine_max_acceleration_e" => {
                if let Some(i) = axis_idx(&key["machine_max_acceleration_".len()..]) {
                    result.max_accel_axis[i] = nums[0];
                }
            }
            _ => {}
        }
    }

    result.max_accel_axis[2] = if post_processed {
        Z_ACCEL_POST
    } else {
        Z_ACCEL_SLICER
    };
    (result, post_processed)
}

fn csv_floats(val: &str) -> Vec<f64> {
    val.split(',')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<f64>().ok())
        .collect()
}

// ---- 运动学（kinematics.go 逐行） ----

fn estimated_acceleration_distance(initial: f64, target: f64, accel: f64) -> f64 {
    if accel == 0.0 {
        return 0.0;
    }
    (target * target - initial * initial) / (2.0 * accel)
}

fn intersection_distance(initial: f64, final_v: f64, accel: f64, distance: f64) -> f64 {
    if accel == 0.0 {
        return 0.0;
    }
    (2.0 * accel * distance - initial * initial + final_v * final_v) / (4.0 * accel)
}

fn speed_from_distance(initial: f64, distance: f64, accel: f64) -> f64 {
    (0.0f64.max(initial * initial + 2.0 * accel * distance)).sqrt()
}

fn max_allowable_speed(target_velocity: f64, accel: f64, distance: f64) -> f64 {
    (0.0f64.max(target_velocity * target_velocity - 2.0 * accel * distance)).sqrt()
}

fn acceleration_time_from_distance(initial: f64, distance: f64, accel: f64) -> f64 {
    if accel == 0.0 {
        return 0.0;
    }
    (speed_from_distance(initial, distance, accel) - initial) / accel
}

fn trapezoid_time(entry: f64, cruise: f64, exit_v: f64, distance: f64, accel: f64) -> f64 {
    if distance <= 0.0 {
        return 0.0;
    }
    let mut accel_dist = 0.0f64.max(estimated_acceleration_distance(entry, cruise, accel));
    let decel_dist = 0.0f64.max(estimated_acceleration_distance(cruise, exit_v, -accel));
    let mut cruise_dist = distance - accel_dist - decel_dist;

    let peak;
    if cruise_dist < 0.0 {
        accel_dist =
            distance.min(0.0f64.max(intersection_distance(entry, exit_v, accel, distance)));
        cruise_dist = 0.0;
        peak = speed_from_distance(entry, accel_dist, accel);
    } else {
        peak = cruise;
    }

    let mut t_accel = 0.0;
    if accel_dist > 0.0 {
        t_accel = acceleration_time_from_distance(entry, accel_dist, accel);
    }
    let remain = distance - accel_dist - cruise_dist;
    let mut t_decel = 0.0;
    if remain > 0.0 {
        t_decel = acceleration_time_from_distance(peak, remain, -accel);
    }
    let mut t_cruise = 0.0;
    if cruise_dist > 0.0 && peak > 0.0 {
        t_cruise = cruise_dist / peak;
    }
    t_accel + t_cruise + t_decel
}

// 9 参签名是原口径 arcLength 契约的复刻。
#[allow(clippy::too_many_arguments)]
fn arc_length(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    i_off: f64,
    j_off: f64,
    r_param: f64,
    has_ij: bool,
    clockwise: bool,
) -> f64 {
    let (cx, cy, r);
    if has_ij {
        cx = x0 + i_off;
        cy = y0 + j_off;
        r = i_off.hypot(j_off);
    } else if r_param != 0.0 {
        r = r_param.abs();
        let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let d = dx.hypot(dy);
        if d < 1e-9 {
            return 0.0;
        }
        let mut h2 = r * r - (d / 2.0) * (d / 2.0);
        if h2 < 0.0 {
            h2 = 0.0;
        }
        let h = h2.sqrt();
        let sign = if !clockwise { 1.0 } else { -1.0 };
        cx = mx + sign * h * (-dy) / d;
        cy = my + sign * h * dx / d;
    } else {
        return (x1 - x0).hypot(y1 - y0);
    }

    if r < 1e-9 {
        return 0.0;
    }

    let a0 = (y0 - cy).atan2(x0 - cx);
    let a1 = (y1 - cy).atan2(x1 - cx);
    let mut da = a1 - a0;
    let two_pi = 2.0 * std::f64::consts::PI;
    while da > std::f64::consts::PI {
        da -= two_pi;
    }
    while da < -std::f64::consts::PI {
        da += two_pi;
    }
    if clockwise {
        if da > 0.0 {
            da -= two_pi;
        }
    } else if da < 0.0 {
        da += two_pi;
    }
    (r * da).abs()
}

fn unit3(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < 1e-12 {
        return [0.0, 0.0, 0.0];
    }
    [v[0] / n, v[1] / n, v[2] / n]
}

fn arc_tangent(px: f64, py: f64, cx: f64, cy: f64, ccw: bool) -> [f64; 3] {
    let (rx, ry) = (px - cx, py - cy);
    let (tx, ty) = if ccw { (-ry, rx) } else { (ry, -rx) };
    unit3([tx, ty, 0.0])
}

// ---- 逐轴钳制（clamp.go） ----

fn clamp_feedrate_by_axis(
    target: f64,
    delta: &[f64; 4],
    inv_distance: f64,
    max_feedrate: &[f64; 4],
) -> f64 {
    let mut f = target;
    for a in 0..4 {
        let da = delta[a].abs() * inv_distance;
        if da != 0.0 {
            let mf = max_feedrate[a];
            if mf > 0.0 && f > mf / da {
                f = mf / da;
            }
        }
    }
    f
}

fn clamp_accel_by_axis(
    accel: f64,
    delta: &[f64; 4],
    inv_distance: f64,
    max_accel_axis: &[f64; 4],
) -> f64 {
    let mut accel = accel;
    for a in 0..4 {
        let da = delta[a].abs() * inv_distance;
        if da != 0.0 {
            let maa = max_accel_axis[a];
            if maa > 0.0 {
                let limit = maa / da;
                if accel > limit {
                    accel = limit;
                }
            }
        }
    }
    accel
}

fn clamp_safe_feedrate_by_jerk(
    cruise: f64,
    delta: &[f64; 4],
    inv_distance: f64,
    max_jerk: &[f64; 4],
) -> f64 {
    let mut sf = cruise;
    for a in 0..4 {
        let da = delta[a].abs() * inv_distance;
        if da != 0.0 {
            let mj = max_jerk[a];
            if mj > 0.0 && (cruise * da).abs() > mj && mj < sf {
                sf = mj;
            }
        }
    }
    sf
}

// ---- 解析器（parse.go） ----

/// 运动段所属的 MKP 动作区间（按 `;MKP_BEGIN/END swap|paint` 标记划）。
/// 用来把切换笔 / 涂胶的运动耗时从最终 G-code 里单独拆出来；`None` = 切片器原有运动。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MkpZone {
    #[default]
    None,
    Swap,
    Paint,
}

/// 运动段所属的**区域**（按 `; FEATURE:` 标签与塔/斜肋标记划）。
///
/// 只回答「这一段在打什么」，不含 MKP 动作区间（后者见 [`MkpZone`]，优先级更高）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Area {
    #[default]
    Model,
    Support,
    /// MKP 擦料塔（塔层 / 塔底 / 护套 / 斜肋四个成对区间）。
    TowerMkp,
    /// 切片软件擦料塔（`; FEATURE: Prime tower`）。
    TowerSlicer,
}

#[derive(Debug, Clone, Default)]
pub struct Block {
    pub distance: f64,
    pub entry: f64,
    pub cruise: f64,
    pub exit: f64,
    pub accel: f64,
    pub nominal: bool,
    pub recalculate: bool,
    pub safe_feedrate: f64,
    pub max_entry_speed: f64,
    pub kind: &'static str,
    /// 该段所属 `type:` 行对应的**类名**（`None` = 没命中 type 表 ⇒ 按 `kind` 分类）。
    ///
    /// 为什么不是 type 原串：一份 G-code 有几十万运动段而 `type:` 行只有几千条，
    /// 「type → 类名」在 parse 时算掉（[`classify_type`]），逐段求和里就没有
    /// trim + lowercase + 匹配 + 每段一次字符串分配。**判定面一个字没变**：
    /// classify 原本就是「先按 type 查表、不中再按 kind 分类」，这里只是把前半段提前。
    pub type_class: Option<&'static str>,
    /// 该段落在哪个 MKP 动作区间（见 [`MkpZone`]）。
    pub zone: MkpZone,
    /// 该段所在区域（见 [`Area`]）。
    pub area: Area,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Overhead {
    pub g4_dwell: f64,
    pub m400_wait: f64,
    /// `G4` 停留且位于 `;MKP_BEGIN paint`..`;MKP_END paint` 区间内（MKP 涂胶组静置）。
    pub glue_wait: f64,
}

#[derive(Clone, Copy, Default)]
struct PrevDirState {
    cruise: f64,
    safe: f64,
    exit: [f64; 3],
}

struct Parser {
    limits: Limits,
    pos: [f64; 4],
    absolute: bool,
    e_absolute: bool,
    /// 当前 `type:` 行对应的类名（`None` = 没命中 type 表）。见 [`Block::type_class`]。
    cur_type_class: Option<&'static str>,
    /// 当前所在 MKP 动作区间（`;MKP_BEGIN/END swap|paint` 之间），见 [`MkpZone`]。
    cur_zone: MkpZone,
    /// 当前 `; FEATURE:` 对应的区域（没命中按模型）。
    cur_feature: Area,
    /// 是否处于 MKP 擦料塔区段（塔层 / 塔底 / 护套 / 斜肋成对标记之间）。
    in_mkp_tower: bool,
    cur_feedrate: f64,
    cur_accel: f64,
    cur_travel_accel: f64,
    cur_retract_accel: f64,
    blocks: Vec<Block>,
    overhead: Overhead,
    prev_dir: Option<PrevDirState>,
    disable_arc: bool,
}

impl Parser {
    fn new(limits: Limits, disable_arc: bool) -> Self {
        Self {
            cur_accel: limits.max_accel_extruding,
            cur_travel_accel: limits.max_accel_travel,
            cur_retract_accel: limits.max_accel_retracting,
            limits,
            pos: [0.0; 4],
            absolute: true,
            e_absolute: true,
            cur_type_class: None,
            cur_zone: MkpZone::None,
            cur_feature: Area::Model,
            in_mkp_tower: false,
            cur_feedrate: 0.0,
            blocks: Vec::new(),
            overhead: Overhead::default(),
            prev_dir: None,
            disable_arc,
        }
    }

    /// 当前生效的区域：MKP 塔区段优先（塔块嵌在层内、`; FEATURE:` 仍是上一段的标签）。
    fn current_area(&self) -> Area {
        if self.in_mkp_tower {
            Area::TowerMkp
        } else {
            self.cur_feature
        }
    }

    fn process_one(&mut self, sdx: f64, sdy: f64, sdz: f64, sde: f64, _has_e: bool) {
        if sdx == 0.0 && sdy == 0.0 && sdz == 0.0 && sde == 0.0 {
            return;
        }
        let xyz_len2 = sdx * sdx + sdy * sdy + sdz * sdz;
        let path_dist = if xyz_len2 > 0.0 {
            xyz_len2.sqrt()
        } else {
            sde.abs()
        };
        if path_dist <= 1e-9 {
            return;
        }

        let kind: &'static str = if sde < 0.0 {
            if sdx != 0.0 || sdy != 0.0 || sdz != 0.0 {
                "travel"
            } else {
                "retract"
            }
        } else if sde > 0.0 {
            if sdx == 0.0 && sdy == 0.0 {
                if sdz != 0.0 { "travel" } else { "unretract" }
            } else {
                "extrude"
            }
        } else if sdx != 0.0 || sdy != 0.0 || sdz != 0.0 {
            "travel"
        } else {
            "none"
        };

        let is_extrusion_only = sdx == 0.0 && sdy == 0.0 && sdz == 0.0 && sde != 0.0;
        let mut accel = if is_extrusion_only {
            self.cur_retract_accel
        } else if kind == "travel" {
            self.cur_travel_accel
        } else {
            self.cur_accel
        };

        let delta = [sdx, sdy, sdz, sde];
        let inv_distance = 1.0 / path_dist;

        let mut cruise = self.cur_feedrate / 60.0;
        let prev_xy = self
            .prev_dir
            .is_some_and(|p| p.exit[0] != 0.0 || p.exit[1] != 0.0);
        if let Some(p) = self.prev_dir
            && prev_xy
            && (sdx * sdx + sdy * sdy) > 1e-8
            && !is_extrusion_only
        {
            let (mut v1x, mut v1y) = (p.exit[0], p.exit[1]);
            let v1n = v1x.hypot(v1y);
            if v1n > 0.0 {
                v1x /= v1n;
                v1y /= v1n;
            }
            let (mut v2x, mut v2y) = (sdx, sdy);
            let v2n = v2x.hypot(v2y);
            if v2n > 0.0 {
                v2x /= v2n;
                v2y /= v2n;
            }
            let norm_diff = (v2x - v1x).hypot(v2y - v1y);
            if 0.00001 < norm_diff && norm_diff < 0.5 {
                let dot = v1x * v2x + v1y * v2y;
                let cross = v1x * v2y - v1y * v2x;
                let angle = cross.atan2(dot);
                let sin_t2 = ((1.0 - angle.cos()) * 0.5).sqrt();
                if sin_t2 > 0.0 {
                    let r = (sdx * sdx + sdy * sdy).sqrt() * 0.5 / sin_t2;
                    cruise = cruise.min((accel * r).sqrt());
                }
            }
        }

        cruise = clamp_feedrate_by_axis(
            cruise,
            &delta,
            inv_distance,
            &self.limits.max_feedrate_print,
        );
        accel = clamp_accel_by_axis(accel, &delta, inv_distance, &self.limits.max_accel_axis);
        let safe_feedrate =
            clamp_safe_feedrate_by_jerk(cruise, &delta, inv_distance, &self.limits.max_jerk);

        let mut enter_dir = [0.0f64; 3];
        if !is_extrusion_only {
            let nrm = (sdx * sdx + sdy * sdy + sdz * sdz).sqrt();
            if nrm > 0.0 {
                enter_dir = [sdx / nrm, sdy / nrm, sdz / nrm];
            }
        }

        let mut vmax_junction = safe_feedrate;
        if let Some(p) = self.prev_dir
            && p.cruise > 0.0001
        {
            vmax_junction = p.cruise.min(cruise);
            let jv = [
                (enter_dir[0] - p.exit[0]).abs(),
                (enter_dir[1] - p.exit[1]).abs(),
                (enter_dir[2] - p.exit[2]).abs(),
            ];
            let max_jerk_xyz = [
                self.limits.max_jerk[0],
                self.limits.max_jerk[1],
                self.limits.max_jerk[2],
            ];
            let mut k_min = 10000.0;
            let mut limited = false;
            for i in 0..3 {
                if jv[i] > 0.0 {
                    limited = true;
                    let k = max_jerk_xyz[i] / jv[i];
                    if k < k_min {
                        k_min = k;
                    }
                }
            }
            if limited {
                vmax_junction = k_min;
            }
            let vmax_junction_threshold = vmax_junction * 0.99;
            if p.safe > vmax_junction_threshold && safe_feedrate > vmax_junction_threshold {
                vmax_junction = safe_feedrate;
            }
        }

        let v_allowable = max_allowable_speed(safe_feedrate, -accel, path_dist);
        let entry = vmax_junction.min(v_allowable);
        let nominal = cruise <= v_allowable;

        self.blocks.push(Block {
            distance: path_dist,
            entry,
            cruise,
            exit: safe_feedrate,
            accel,
            nominal,
            recalculate: true,
            safe_feedrate,
            max_entry_speed: vmax_junction,
            kind,
            type_class: self.cur_type_class,
            zone: self.cur_zone,
            area: self.current_area(),
        });
        self.prev_dir = Some(PrevDirState {
            cruise,
            safe: safe_feedrate,
            exit: enter_dir,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn process_arc(
        &mut self,
        sdx: f64,
        sdy: f64,
        sdz: f64,
        sde: f64,
        arc_xy: f64,
        radius: f64,
        start_dir: [f64; 3],
        end_dir: [f64; 3],
    ) {
        if sdx == 0.0 && sdy == 0.0 && sdz == 0.0 && sde == 0.0 {
            return;
        }
        let distance = (arc_xy * arc_xy + sdz * sdz).sqrt();
        if distance <= 1e-9 {
            return;
        }
        let inv_distance = 1.0 / distance;

        let kind: &'static str = if sde < 0.0 {
            if sdx != 0.0 || sdy != 0.0 || sdz != 0.0 {
                "travel"
            } else {
                "retract"
            }
        } else if sde > 0.0 {
            if sdx == 0.0 && sdy == 0.0 {
                if sdz != 0.0 { "travel" } else { "unretract" }
            } else {
                "extrude"
            }
        } else if sdx != 0.0 || sdy != 0.0 || sdz != 0.0 {
            "travel"
        } else {
            "none"
        };

        let is_extrusion_only = sdx == 0.0 && sdy == 0.0 && sdz == 0.0 && sde != 0.0;
        let mut accel = if is_extrusion_only {
            self.cur_retract_accel
        } else if kind == "travel" {
            self.cur_travel_accel
        } else {
            self.cur_accel
        };

        let centripetal_accel = self.cur_accel;
        let mut cruise = self.cur_feedrate / 60.0;

        let centri_limit = (centripetal_accel * radius).sqrt() / (arc_xy * inv_distance);
        cruise = cruise.min(centri_limit);

        let mut aaf = [
            (cruise * arc_xy * inv_distance).abs(),
            (cruise * arc_xy * inv_distance).abs(),
            (cruise * sdz * inv_distance).abs(),
            (cruise * sde * inv_distance).abs(),
        ];
        let mut min_feedrate_factor = 1.0f64;
        for (a, v) in aaf.iter().enumerate() {
            let amf = self.limits.max_feedrate_print[a];
            if amf > 0.0 && *v > 0.0 {
                min_feedrate_factor = min_feedrate_factor.min(amf / v);
            }
        }
        cruise *= min_feedrate_factor;
        for v in aaf.iter_mut() {
            *v *= min_feedrate_factor;
        }

        let mut min_acc_factor = 1.0f64;
        for (a, maa) in self.limits.max_accel_axis.iter().enumerate().take(3) {
            let axis_acc = if a < 2 {
                accel * arc_xy * inv_distance
            } else {
                accel * sdz.abs() * inv_distance
            };
            if *maa > 0.0 && axis_acc > *maa {
                min_acc_factor = min_acc_factor.min(*maa / axis_acc);
            }
        }
        accel *= min_acc_factor;

        let mut safe_feedrate = cruise;
        for (a, v) in aaf.iter().enumerate() {
            let mj = self.limits.max_jerk[a];
            if mj > 0.0 && *v > mj && mj < safe_feedrate {
                safe_feedrate = mj;
            }
        }

        let mut vmax_junction = safe_feedrate;
        if let Some(p) = self.prev_dir
            && p.cruise > 0.0001
        {
            vmax_junction = p.cruise.min(cruise);
            let ed = unit3(start_dir);
            let xd = unit3(p.exit);
            let jv = [
                (ed[0] - xd[0]).abs(),
                (ed[1] - xd[1]).abs(),
                (ed[2] - xd[2]).abs(),
            ];
            let mjv = [
                self.limits.max_jerk[0],
                self.limits.max_jerk[1],
                self.limits.max_jerk[2],
            ];
            let mut k_min = 10000.0;
            let mut limited = false;
            for i in 0..3 {
                if jv[i] > 0.0 {
                    limited = true;
                    let k = mjv[i] / jv[i];
                    if k < k_min {
                        k_min = k;
                    }
                }
            }
            if limited {
                vmax_junction = k_min;
            }
            let vt = vmax_junction * 0.99;
            if p.safe > vt && safe_feedrate > vt {
                vmax_junction = safe_feedrate;
            }
        }

        let v_allowable = max_allowable_speed(safe_feedrate, -accel, distance);
        let entry = vmax_junction.min(v_allowable);
        let nominal = cruise <= v_allowable;
        self.blocks.push(Block {
            distance,
            entry,
            cruise,
            exit: safe_feedrate,
            accel,
            nominal,
            recalculate: true,
            safe_feedrate,
            max_entry_speed: vmax_junction,
            kind,
            type_class: self.cur_type_class,
            zone: self.cur_zone,
            area: self.current_area(),
        });
        self.prev_dir = Some(PrevDirState {
            cruise,
            safe: safe_feedrate,
            exit: end_dir,
        });
    }
}

/// 参数表定长容量（X/Y/Z/E/F/I/J/R/S/P/T = 11 个字母，留 1 个余量）。
const PARAM_BUF_CAP: usize = 12;

/// 运动行参数表：栈上定长 + 线性查找（**后写覆盖先写**，与 `HashMap::insert` 同义）。
///
/// 为什么不是 `HashMap<u8, f64>`：一份 G-code 有几十万运动行，每行建一个 HashMap
/// 就是每行一次堆分配 + 哈希；而一行最多出现 11 个不同字母，线性扫十来项的代价
/// 远低于一次分配。溢出（真实 G-code 到不了的超过 [`PARAM_BUF_CAP`] 个不同字母）
/// 落进 `overflow` —— 这是「绝不悄悄丢参数」的兜底，不是预期路径。
struct ParamBuf {
    items: [(u8, f64); PARAM_BUF_CAP],
    len: usize,
    overflow: Vec<(u8, f64)>,
}

impl ParamBuf {
    fn new() -> Self {
        Self {
            items: [(0, 0.0); PARAM_BUF_CAP],
            len: 0,
            overflow: Vec::new(),
        }
    }

    fn clear(&mut self) {
        self.len = 0;
        self.overflow.clear();
    }

    fn insert(&mut self, key: u8, value: f64) {
        for it in &mut self.items[..self.len] {
            if it.0 == key {
                it.1 = value;
                return;
            }
        }
        for it in &mut self.overflow {
            if it.0 == key {
                it.1 = value;
                return;
            }
        }
        if self.len < PARAM_BUF_CAP {
            self.items[self.len] = (key, value);
            self.len += 1;
        } else {
            self.overflow.push((key, value));
        }
    }

    fn get(&self, key: u8) -> Option<f64> {
        for it in &self.items[..self.len] {
            if it.0 == key {
                return Some(it.1);
            }
        }
        self.overflow.iter().find(|it| it.0 == key).map(|it| it.1)
    }

    fn contains(&self, key: u8) -> bool {
        self.get(key).is_some()
    }
}

/// 参数扫描 `([A-Za-z])(-?(?:\d+\.?\d*|\.\d+))`（手写字符扫描，无 regex 依赖）。
/// 接受面必须含无整数部分形态（"-.02" / ".4"）——G-code 的回抽/复位行大量使用，
/// 拒绝它们会让纯 E 移动行整体丢块（实测 segments 16265 vs Go 16668）。
///
/// 写进调用方的 [`ParamBuf`]（零分配）。`G`/`M` 不进参数表 —— 与旧实现调用点的
/// `if c == b'G' || c == b'M' { continue; }` 同义，只是把过滤前移到这里。
fn scan_params_into(line: &str, out: &mut ParamBuf) {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() {
            let mut j = i + 1;
            let num_start = j;
            if j < b.len() && b[j] == b'-' {
                j += 1;
            }
            // 形态 A：数字串 + 可选点 + 可选小数（"5" / "5." / "5.2"）
            let d1_start = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let has_digits = j > d1_start;
            let mut num_end = j;
            if has_digits {
                if j < b.len() && b[j] == b'.' {
                    j += 1;
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                }
                num_end = j;
            } else if j < b.len() && b[j] == b'.' {
                // 形态 B：点 + 至少一位数字（".4"）
                j += 1;
                let f_start = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j > f_start {
                    num_end = j;
                }
                // 孤点：num_end 不动，本字符不构成数字
            }
            if num_end > num_start
                && let Ok(v) = line[num_start..num_end].parse::<f64>()
            {
                let key = b[i].to_ascii_uppercase();
                if key != b'G' && key != b'M' {
                    out.insert(key, v);
                }
                i = num_end;
                continue;
            }
        }
        i += 1;
    }
}

/// ASCII 大小写不敏感的前缀剥离；命中时返回**原串**的尾巴切片（不改大小写）。
fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

/// ASCII 大小写不敏感的子串查找（`needle` 必须小写）；返回命中的字节下标。
///
/// 替代「`to_lowercase()` 后 `contains`/`find`」：一份 G-code 里注释行占近一半，
/// 后者每行一次堆分配。调用点的针都是固定短串，朴素窗口比较够用。
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let (h, n) = (haystack.as_bytes(), needle.as_bytes());
    if n.is_empty() {
        return Some(0);
    }
    if h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// [`find_ascii_ci`] 的布尔形态。
fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    find_ascii_ci(haystack, needle).is_some()
}

/// ParseGcode（内容版）。
// in_config_block 的两个置位在 Go 里同样只写不读（注释行分支恒 continue）——
// 保留状态机形态与原口径对照。
#[allow(unused_assignments)]
pub fn parse_gcode(content: &str, limits: &Limits, disable_arc: bool) -> (Vec<Block>, Overhead) {
    let mut p = Parser::new(*limits, disable_arc);
    let mut in_config_block = false;
    let mut params = ParamBuf::new();

    for raw in content.lines() {
        let stripped = raw.trim();

        if let Some(after_semi) = stripped.strip_prefix(';') {
            let body = after_semi.trim();
            if contains_ascii_ci(body, "config_block_start") {
                in_config_block = true;
                continue;
            }
            if contains_ascii_ci(body, "config_block_end") {
                in_config_block = false;
                continue;
            }
            if let Some(rest) = strip_prefix_ascii_ci(body, "type:") {
                p.cur_type_class = classify_type(rest.trim());
            }
            /* `; FEATURE:` 区域标签（Orca/Bambu 写法）：支撑与切片器擦料塔各归各的区域 */
            if let Some(rest) = strip_prefix_ascii_ci(body, "FEATURE:") {
                p.cur_feature = classify_feature(rest.trim());
            }
            /* MKP 擦料塔四个成对区间（与 `filament_usage` 同一组标记；必须整行精确相等：
               `;Tower_Layer_Gcode` 是结束行的前缀，不能 starts_with） */
            match body {
                "Tower_Layer_Gcode" | "Tower_Base_Layer_Gcode" => p.in_mkp_tower = true,
                "Tower_Layer_Gcode Finished" | "Tower Base Layer Finished" => {
                    p.in_mkp_tower = false
                }
                "=== Trapezoidal Sheath Start ===" | "=== Diagonal Rib Start ===" => {
                    p.in_mkp_tower = true
                }
                "=== Trapezoidal Sheath End ===" | "=== Diagonal Rib End ===" => {
                    p.in_mkp_tower = false
                }
                _ => {}
            }
            /* MKP 动作区间标记（零分配前缀比较）：给区间内的运动段打归属，
               供结果按「切换笔 / 涂胶」拆耗时。`;MKP_END` 不带类型，用当前区间收尾。 */
            if body.starts_with("MKP_BEGIN swap") {
                p.cur_zone = MkpZone::Swap;
            } else if body.starts_with("MKP_BEGIN paint") {
                p.cur_zone = MkpZone::Paint;
            } else if body.starts_with("MKP_END swap") || body.starts_with("MKP_END paint") {
                p.cur_zone = MkpZone::None;
            }
            continue;
        }

        let mut line = stripped;
        if let Some(idx) = line.find(';') {
            line = &line[..idx];
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let first = line.as_bytes()[0].to_ascii_uppercase();
        if first != b'G' && first != b'M' {
            continue;
        }
        let mut num_end = 1;
        let lb = line.as_bytes();
        while num_end < lb.len() && lb[num_end].is_ascii_digit() {
            num_end += 1;
        }
        if num_end == 1 {
            continue;
        }
        let gnum = &line[1..num_end];
        let m = first;

        if (m == b'G' && gnum == "4") || (m == b'M' && gnum == "400") {
            let mut matched: Option<f64> = None;
            let mut used_s = false;
            for (c, v) in scan_params_sp(line) {
                if c == b'S' {
                    matched = Some(v);
                    used_s = true;
                    break;
                }
            }
            if !used_s {
                for (c, v) in scan_params_sp(line) {
                    if c == b'P' {
                        matched = Some(v);
                        break;
                    }
                }
            }
            if let Some(unit_s) = matched {
                let seconds = if used_s { unit_s } else { unit_s / 1000.0 };
                if m == b'G' {
                    p.overhead.g4_dwell += seconds;
                    /* 涂胶组静置的 G4 落在 `;MKP_BEGIN paint`..`;MKP_END paint` 区间内 */
                    if p.cur_zone == MkpZone::Paint {
                        p.overhead.glue_wait += seconds;
                    }
                } else {
                    p.overhead.m400_wait += seconds;
                }
            }
            continue;
        }

        // 参数表复用同一块栈缓冲：每行零分配
        params.clear();
        scan_params_into(line, &mut params);

        match (m, gnum) {
            (b'G', "90") => {
                p.absolute = true;
                continue;
            }
            (b'G', "91") => {
                p.absolute = false;
                continue;
            }
            (b'M', "82") => {
                p.e_absolute = true;
                continue;
            }
            (b'M', "83") => {
                p.e_absolute = false;
                continue;
            }
            _ => {}
        }

        if m == b'M' && gnum == "204" {
            if let Some(s) = params.get(b'S') {
                p.cur_accel = s.abs();
                p.cur_travel_accel = s.abs();
                if let Some(t) = params.get(b'T') {
                    p.cur_retract_accel = t.abs();
                }
            } else {
                if let Some(v) = params.get(b'P') {
                    p.cur_accel = v.abs();
                }
                if let Some(v) = params.get(b'R') {
                    p.cur_retract_accel = v.abs();
                }
                if let Some(v) = params.get(b'T') {
                    p.cur_travel_accel = v.abs();
                }
            }
            continue;
        }

        let is_linear = m == b'G' && matches!(gnum, "0" | "1" | "00" | "01");
        let is_arc = m == b'G' && matches!(gnum, "2" | "3" | "02" | "03");
        if !is_linear && !is_arc {
            continue;
        }

        let nx = axis_coord(&params, b'X', &p.pos, p.absolute);
        let ny = axis_coord(&params, b'Y', &p.pos, p.absolute);
        let nz = axis_coord(&params, b'Z', &p.pos, p.absolute);
        let mut ne = p.pos[3];
        let has_e = params.contains(b'E');
        if let Some(v) = params.get(b'E') {
            if p.e_absolute {
                ne = v;
            } else {
                ne = p.pos[3] + v;
            }
        }
        if let Some(v) = params.get(b'F') {
            p.cur_feedrate = v;
        }

        let (sdx, sdy, sdz) = (nx - p.pos[0], ny - p.pos[1], nz - p.pos[2]);
        let sde = ne - p.pos[3];

        if is_arc {
            let cw = gnum == "2" || gnum == "02";
            let ccw = !cw;
            let (mut cx, mut cy, mut r): (f64, f64, f64) = (0.0, 0.0, 0.0);
            let mut has_ij = false;
            if let (Some(vi), Some(vj)) = (params.get(b'I'), params.get(b'J')) {
                has_ij = true;
                cx = p.pos[0] + vi;
                cy = p.pos[1] + vj;
                r = vi.hypot(vj);
            } else if let Some(vr) = params.get(b'R') {
                r = vr.abs();
                let (mx, my) = ((p.pos[0] + nx) / 2.0, (p.pos[1] + ny) / 2.0);
                let (ddx, ddy) = (nx - p.pos[0], ny - p.pos[1]);
                let d = ddx.hypot(ddy);
                if d < 1e-9 {
                    r = 0.0;
                } else {
                    let mut h2 = r * r - (d / 2.0) * (d / 2.0);
                    if h2 < 0.0 {
                        h2 = 0.0;
                    }
                    let h = h2.sqrt();
                    let sign = if cw { -1.0 } else { 1.0 };
                    cx = mx + sign * h * (-ddy) / d;
                    cy = my + sign * h * ddx / d;
                }
            } else {
                r = 0.0;
            }

            if p.disable_arc || r < 1e-9 {
                p.process_one(sdx, sdy, sdz, sde, has_e);
            } else {
                let arc_xy = arc_length(
                    p.pos[0],
                    p.pos[1],
                    nx,
                    ny,
                    params.get(b'I').unwrap_or(0.0),
                    params.get(b'J').unwrap_or(0.0),
                    params.get(b'R').unwrap_or(0.0),
                    has_ij,
                    cw,
                );
                if arc_xy <= 1e-9 {
                    p.process_one(sdx, sdy, sdz, sde, has_e);
                } else {
                    let start_dir = arc_tangent(p.pos[0], p.pos[1], cx, cy, ccw);
                    let end_dir = arc_tangent(nx, ny, cx, cy, ccw);
                    p.process_arc(sdx, sdy, sdz, sde, arc_xy, r, start_dir, end_dir);
                }
            }
            p.pos = [nx, ny, nz, ne];
        } else {
            p.process_one(sdx, sdy, sdz, sde, has_e);
            p.pos = [nx, ny, nz, ne];
        }
    }
    let _ = in_config_block; // Go 同款只写状态（见函数头注释）
    (p.blocks, p.overhead)
}

/// 绝对/相对坐标解析。
fn axis_coord(params: &ParamBuf, axis: u8, pos: &[f64; 4], absolute: bool) -> f64 {
    let idx = match axis {
        b'X' => 0,
        b'Y' => 1,
        b'Z' => 2,
        _ => 3,
    };
    match params.get(axis) {
        None => pos[idx],
        Some(v) => {
            if absolute {
                v
            } else {
                pos[idx] + v
            }
        }
    }
}

/// spRE：`[SP](\d+\.?\d*)`（无符号、无负号 —— 与 paramRE 的有符号形态不同）。
fn scan_params_sp(line: &str) -> Vec<(u8, f64)> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'S' || b[i] == b'P' {
            let mut j = i + 1;
            let start = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let mut end = j;
            if j > start && j < b.len() && b[j] == b'.' {
                j += 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                end = j;
            }
            if end > start
                && let Ok(v) = line[start..end].parse::<f64>()
            {
                out.push((b[i].to_ascii_uppercase(), v));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

// ---- 规划器（planner.go） ----

fn planner_forward_pass(blocks: &mut [Block]) {
    let n = blocks.len();
    for i in 0..n.saturating_sub(1) {
        let (prev_entry, prev_accel, prev_distance, prev_nominal) = (
            blocks[i].entry,
            blocks[i].accel,
            blocks[i].distance,
            blocks[i].nominal,
        );
        let curr_entry = blocks[i + 1].entry;
        if !prev_nominal && prev_entry < curr_entry {
            let entry_speed =
                curr_entry.min(max_allowable_speed(prev_entry, -prev_accel, prev_distance));
            if curr_entry != entry_speed {
                blocks[i + 1].entry = entry_speed;
                blocks[i + 1].recalculate = true;
            }
        }
    }
}

fn planner_reverse_pass(blocks: &mut [Block]) {
    let n = blocks.len();
    for i in (1..n).rev() {
        let (entry, max_entry_speed, nominal, accel, distance) = (
            blocks[i - 1].entry,
            blocks[i - 1].max_entry_speed,
            blocks[i - 1].nominal,
            blocks[i - 1].accel,
            blocks[i - 1].distance,
        );
        let nxt_entry = blocks[i].entry;
        if entry != max_entry_speed {
            if !nominal && max_entry_speed > nxt_entry {
                blocks[i - 1].entry =
                    max_entry_speed.min(max_allowable_speed(nxt_entry, -accel, distance));
            } else {
                blocks[i - 1].entry = max_entry_speed;
            }
            blocks[i - 1].recalculate = true;
        }
    }
}

fn recalculate_trapezoids(blocks: &mut [Block]) {
    let n = blocks.len();
    for i in 0..n {
        if i > 0 {
            let (prev_recalc, b_recalc) = (blocks[i - 1].recalculate, blocks[i].recalculate);
            if prev_recalc || b_recalc {
                let entry = blocks[i].entry;
                blocks[i - 1].exit = entry;
                blocks[i - 1].recalculate = false;
            }
        }
        if i == n - 1 {
            blocks[i].exit = blocks[i].safe_feedrate;
        }
    }
}

// ---- 分类（classify.go） ----

/// `type:` 值 → 类名（Go 表逐条；`None` = 没命中）。
///
/// 在 parse 阶段对**每一行 `type:`** 调用一次（几千次），而不是在逐段求和里
/// 对每个 block 调用（几十万次）。判定面与原 `classify` 的前半段一字不差。
fn classify_type(type_tag: &str) -> Option<&'static str> {
    // Go 表逐条（大小写不敏感：原实现是 `to_lowercase` 后全等 match，对 ASCII 值等价）
    let t = type_tag.trim();
    let c = if t.eq_ignore_ascii_case("wall-outer")
        || t.eq_ignore_ascii_case("externalperimeter")
        || t.eq_ignore_ascii_case("outer wall")
    {
        "outer-wall"
    } else if t.eq_ignore_ascii_case("wall-inner")
        || t.eq_ignore_ascii_case("perimeter")
        || t.eq_ignore_ascii_case("inner wall")
    {
        "inner-wall"
    } else if t.eq_ignore_ascii_case("skin")
        || t.eq_ignore_ascii_case("solidinfill")
        || t.eq_ignore_ascii_case("topsolidinfill")
        || t.eq_ignore_ascii_case("bottomsolidinfill")
        || t.eq_ignore_ascii_case("top surface")
    {
        "skin"
    } else if t.eq_ignore_ascii_case("fill")
        || t.eq_ignore_ascii_case("internalinfill")
        || t.eq_ignore_ascii_case("infill")
    {
        "infill"
    } else if t.eq_ignore_ascii_case("support")
        || t.eq_ignore_ascii_case("support-interface")
        || t.eq_ignore_ascii_case("supportinterface")
    {
        "support"
    } else if t.eq_ignore_ascii_case("skirt") || t.eq_ignore_ascii_case("brim") {
        "skirt-brim"
    } else if t.eq_ignore_ascii_case("gapfill") || t.eq_ignore_ascii_case("gap fill") {
        "gap-fill"
    } else if t.eq_ignore_ascii_case("priming") {
        "priming"
    } else if t.eq_ignore_ascii_case("wipe")
        || t.eq_ignore_ascii_case("wipe tower")
        || t.eq_ignore_ascii_case("prime tower")
    {
        "wipe-tower"
    } else {
        return None;
    };
    Some(c)
}

/// type 表没命中时按运动类别分类（原 `classify` 的后半段，逐条同 Go 表）。
fn classify_kind(kind: &str) -> &'static str {
    match kind {
        "retract" => "retract",
        "travel" => "travel",
        "extrude" => "other-extrude",
        _ => "other",
    }
}

/// `; FEATURE: <name>`（Bambu/Orca 的写法）→ 区域。
/// 支撑类全名（Support / Support interface / Support transition…）以 `Support` 开头；
/// 切片软件擦料塔是 `Prime tower`；其余（Outer wall / Internal solid infill …）算模型。
fn classify_feature(name: &str) -> Area {
    if name.starts_with("Support") {
        Area::Support
    } else if name == "Prime tower" {
        Area::TowerSlicer
    } else {
        Area::Model
    }
}

// ---- 头部元数据（meta.go，内容版） ----

const PREP_OVERHEAD_KEYS: &[&str] = &[
    "machine_prepare_compensation_time",
    "machine_unload_filament_time",
    "machine_load_filament_time",
    "pre_start_fan_time",
    "slow_down_layer_time",
    "fan_cooling_layer_time",
];

/// **切片器自报的预估总时长**（秒）：G-code 头 `; total estimated time: 3h 22m 55s` 那一行。
///
/// 开场就能给（不用跑管线）—— 界面上「切片与预估」那一栏的「预估打印时间」用它；
/// 跑完之后那一格换成内核自己重算的（含后增设，见 [`Result::total_seconds`]）。
/// 两个数不一样是正常的：**这是切片器说的、那是内核说的**（报告页也是两个都摆）。
/// 头里没有这一行（不是 Bambu 的切片器 / 被裁过头）⇒ `None`（界面不摆那一格）。
pub fn slicer_estimated_seconds(content: &str) -> Option<f64> {
    parse_header_meta(content).1
}

/// `ParseHeaderMeta`（内容版）：返回 (prep_overhead 秒, Bambu 锚点秒)。
fn parse_header_meta(content: &str) -> (f64, Option<f64>) {
    let mut prep = 0.0;
    let mut anchor: Option<f64> = None;

    for raw in content.lines() {
        let s = raw.trim();
        if strip_prefix_ascii_ci(s, "; config_block_end").is_some() {
            break;
        }
        if !s.starts_with(';') {
            continue;
        }
        let low = s[1..].trim().to_lowercase();
        for k in PREP_OVERHEAD_KEYS {
            if low.starts_with(k)
                && let Some(eq) = low.find('=')
                && let Ok(v) = low[eq + 1..].trim().parse::<f64>()
            {
                prep += v;
            }
        }
        // anchorRE: total estimated time: (\d+h)? (\d+m)? (\d+s)?
        if let Some(idx) = low.find("total estimated time") {
            let rest = low[idx + "total estimated time".len()..].trim_start_matches([':', ' ']);
            anchor = Some(parse_hms(rest));
        }
    }
    (prep, anchor)
}

fn parse_hms(s: &str) -> f64 {
    let mut seconds = 0.0;
    let mut num = String::new();
    let mut found = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else if matches!(c, 'h' | 'm' | 's') {
            if let Ok(v) = num.parse::<f64>() {
                found = true;
                seconds += match c {
                    'h' => v * SECONDS_PER_HOUR,
                    'm' => v * SECONDS_PER_MINUTE,
                    _ => v,
                };
            }
            num.clear();
        } else if c == ' ' {
            num.clear(); // "16m 48s" 的组分隔空格：继续扫
        } else {
            break; // 其他字符（; 等）终止，与 Go 正则的最左匹配边界一致
        }
    }
    let _ = found;
    seconds
}

// ---- 结果与入口（estimate.go） ----

/// 为什么带 `Serialize`：这份估算要原样进历史档案（`gcode_history/*_meta.json`
/// 的 `detail.printTime`）。让 `src-tauri` 手写一遍字段映射等于把同一组键名写两处，
/// 而漏掉一个字段是静默的（JSON 里少个键没人会报错）。
/// **只加 `Serialize`，不加 `Deserialize`**：档案是只写的出口，
/// 读回来的一侧用 `serde_json::Value` 就够（历史档案不需要还原成计算结构）。
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub seconds: f64,
    pub count: i64,
    pub percent: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Options {
    /// Go 的 ComputeDelta 需要路径域的 `_original` 兄弟文件检查，留给 CLI 层；
    /// 本模块恒不计算 delta（参考输出该项为 null）。
    pub compute_delta: bool,
    pub startup_overhead_seconds: f64,
}

/// `Serialize` 的理由同 [`CategoryStat`]。
///
/// `by_type` 的键是 [`classify_type`] / [`classify_kind`] 给的 **ASCII 类别键**
/// （`outer-wall` / `non-motion-wait` …）—— 它们会原样落进 `_meta.json` 的
/// `detail.printTime.byType`，属于**归档契约**，不是给人读的句子：
/// 显示名要在界面那一侧翻译（2026-11-08 作者：「那就用英文，ascii 也可以」）。
/// 改键 = 改归档格式，别顺手动。
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Result {
    pub total_seconds: f64,
    pub tool_movement_seconds: f64,
    pub prep_overhead_seconds: f64,
    pub startup_overhead_seconds: f64,
    pub bambu_anchor_seconds: Option<f64>,
    pub post_process_delta_seconds: Option<f64>,
    pub segments: i64,
    /// 键是 [`classify_type`] / [`classify_kind`] 给的中文类别名（两者都返回 `&'static str`，
    /// 集合有限 —— 用字面量做键，逐段求和里不再为每一段分配一个 String）。
    pub by_type: BTreeMap<&'static str, CategoryStat>,
    /// MKP 切换笔运动耗时（`;MKP_BEGIN swap`..`;MKP_END swap` 里的运动段梯形时间之和）。
    pub pen_switch_seconds: f64,
    /// MKP 涂胶运动耗时（`;MKP_BEGIN paint`..`;MKP_END paint` 里的运动段梯形时间之和）。
    pub glue_seconds: f64,
    /// 等待总耗时（全部 `G4`/`M400` 停留，与 `byType["non-motion-wait"]` 同源）。
    ///
    /// 这三项与 `total_seconds` 同口径、彼此不重叠：运动段与 `G4/M400` 在解析期分开，
    /// 所以 `pen_switch_seconds + glue_seconds + wait_seconds <= total_seconds`。
    pub wait_seconds: f64,
    /// 模型运动耗时（不在塔、支撑、切换笔、涂胶区间里的所有运动段，含空驶与回抽）。
    pub model_seconds: f64,
    /// 支撑运动耗时（`; FEATURE: Support*` 区间）。
    pub support_seconds: f64,
    /// MKP 擦料塔运动耗时（塔层 / 塔底 / 护套 / 斜肋成对标记区间）。
    pub tower_mkp_seconds: f64,
    /// 切片软件擦料塔运动耗时（`; FEATURE: Prime tower` 区间）。
    pub tower_slicer_seconds: f64,
    /// 等待细分：涂胶组静置（`;MKP_BEGIN paint` 区间内的 `G4`）。
    pub wait_glue_seconds: f64,
    /// 等待细分：换料擦嘴（`M400` 等待，来自切片器 `change_filament` / 校准流程）。
    pub wait_filament_seconds: f64,
    /// 等待细分：其它等待（`wait_seconds` 减去上面两项）。
    pub wait_other_seconds: f64,
}

/// `Estimate`（内容版）：options.startup_overhead_seconds 即 CLI 的 240。
pub fn estimate(content: &str, opts: &Options) -> Result {
    let (limits, _) = detect_limits_from_gcode(content);

    let (mut blocks, overhead) = parse_gcode(content, &limits, false);
    planner_forward_pass(&mut blocks);
    planner_reverse_pass(&mut blocks);
    recalculate_trapezoids(&mut blocks);

    let mut total = 0.0;
    let mut by_type: BTreeMap<&'static str, CategoryStat> = BTreeMap::new();
    let mut pen_switch_seconds = 0.0;
    let mut glue_seconds = 0.0;
    let mut model_seconds = 0.0;
    let mut support_seconds = 0.0;
    let mut tower_mkp_seconds = 0.0;
    let mut tower_slicer_seconds = 0.0;
    for b in &blocks {
        let t = trapezoid_time(b.entry, b.cruise, b.exit, b.distance, b.accel);
        total += t;
        /* 运动段互斥分类：MKP 动作区间（切笔 / 涂胶）优先于区域（塔 / 支撑 / 模型） */
        match b.zone {
            MkpZone::Swap => pen_switch_seconds += t,
            MkpZone::Paint => glue_seconds += t,
            MkpZone::None => match b.area {
                Area::Model => model_seconds += t,
                Area::Support => support_seconds += t,
                Area::TowerMkp => tower_mkp_seconds += t,
                Area::TowerSlicer => tower_slicer_seconds += t,
            },
        }
        // 命中 type 表就用 parse 阶段算好的类名，不中才按 kind 分类（逐段零分配）
        let cat = b.type_class.unwrap_or_else(|| classify_kind(b.kind));
        let d = by_type.entry(cat).or_default();
        d.seconds += t;
        d.count += 1;
    }

    let non_motion = overhead.g4_dwell + overhead.m400_wait;
    total += non_motion;
    if non_motion > 0.0 {
        let d = by_type.entry("non-motion-wait").or_default();
        d.seconds = non_motion;
        d.count = (overhead.g4_dwell > 0.0) as i64 + (overhead.m400_wait > 0.0) as i64;
    }

    /* 等待细分三项与 wait_seconds 同一口径、互不重叠：
       - 涂胶组静置：涂胶区间内的 G4；
       - 换料擦嘴：M400 等待（切片器换料 / 校准流程里的 S/P 秒数）；
       - 其它：剩余的 G4。 */
    let wait_glue = overhead.glue_wait.min(non_motion);
    let wait_filament = overhead.m400_wait.min(non_motion - wait_glue);
    let wait_other = (non_motion - wait_glue - wait_filament).max(0.0);

    let base = total;
    for d in by_type.values_mut() {
        d.percent = d.seconds / base * 100.0;
    }

    let (prep, anchor) = parse_header_meta(content);
    let mut total = total + prep;
    let delta: Option<f64> = None; // 内容域无兄弟文件（见 Options 文档）

    let startup = opts.startup_overhead_seconds;
    total += startup;

    Result {
        total_seconds: total,
        tool_movement_seconds: total - prep - startup,
        prep_overhead_seconds: prep,
        startup_overhead_seconds: startup,
        bambu_anchor_seconds: anchor,
        post_process_delta_seconds: delta,
        segments: blocks.len() as i64,
        by_type,
        pen_switch_seconds,
        glue_seconds,
        wait_seconds: non_motion,
        model_seconds,
        support_seconds,
        tower_mkp_seconds,
        tower_slicer_seconds,
        wait_glue_seconds: wait_glue,
        wait_filament_seconds: wait_filament,
        wait_other_seconds: wait_other,
    }
}

#[cfg(test)]
mod serialize_tests {
    use super::*;

    /// 档案（`gcode_history/*_meta.json` 的 `detail.printTime`）咬着这 18 个键。
    ///
    /// 为什么要专门钉：`None` 在 serde 默认行为下落成 `null`（**不是缺键**），
    /// 而「缺键」与「值为 null」对读侧是两件事 —— 缺键会让人以为版本不对，
    /// null 才表达「这一项本来就算不出来」（`postProcessDeltaSeconds` 恒 null，见 [`Options`]）。
    #[test]
    fn the_archive_gets_all_eighteen_keys_in_camel_case() {
        let mut by_type = BTreeMap::new();
        by_type.insert(
            "outer-wall",
            CategoryStat {
                seconds: 12.5,
                count: 3,
                percent: 25.0,
            },
        );
        let r = Result {
            total_seconds: 1474.89,
            tool_movement_seconds: 1200.0,
            prep_overhead_seconds: 34.89,
            startup_overhead_seconds: 240.0,
            bambu_anchor_seconds: None,
            post_process_delta_seconds: None,
            segments: 12345,
            by_type,
            pen_switch_seconds: 3.2,
            glue_seconds: 41.5,
            wait_seconds: 6.0,
            model_seconds: 900.0,
            support_seconds: 100.0,
            tower_mkp_seconds: 80.0,
            tower_slicer_seconds: 50.0,
            wait_glue_seconds: 4.0,
            wait_filament_seconds: 1.5,
            wait_other_seconds: 0.5,
        };
        let v: serde_json::Value = serde_json::to_value(&r).expect("序列化");
        let obj = v.as_object().expect("必须是对象");
        let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "bambuAnchorSeconds",
                "byType",
                "glueSeconds",
                "modelSeconds",
                "penSwitchSeconds",
                "postProcessDeltaSeconds",
                "prepOverheadSeconds",
                "segments",
                "startupOverheadSeconds",
                "supportSeconds",
                "toolMovementSeconds",
                "totalSeconds",
                "towerMkpSeconds",
                "towerSlicerSeconds",
                "waitFilamentSeconds",
                "waitGlueSeconds",
                "waitOtherSeconds",
                "waitSeconds",
            ],
            "档案里的键集变了 —— 读侧与前端都咬着这 18 个"
        );
        assert!(
            obj["bambuAnchorSeconds"].is_null(),
            "算不出来要落 null，不许缺键"
        );
        // 类别键是 **ASCII 契约**（`outer-wall` 之类）：原样做对象键，不转义、不改名
        assert_eq!(v["byType"]["outer-wall"]["count"], serde_json::json!(3));
        assert_eq!(
            v["byType"]["outer-wall"]["percent"],
            serde_json::json!(25.0)
        );
    }

    /// MKP 三项耗时按 `;MKP_BEGIN/END swap|paint` 与 `G4` 拆，彼此不重叠、之和不超总时长。
    #[test]
    fn mkp_breakdown_is_disjoint_and_within_total() {
        let gcode = "\
G90
;MKP_BEGIN swap ev=1 to=pen z=0.7
G1 X10 Y0 F6000
;MKP_END swap
;MKP_BEGIN paint ev=1 z=0.7
G1 X20 Y0 F6000
;MKP_END paint
G4 P2000
G1 X30 Y0 F6000
";
        let got = estimate(
            gcode,
            &Options {
                compute_delta: false,
                startup_overhead_seconds: 0.0,
            },
        );
        assert!(got.pen_switch_seconds > 0.0, "切换笔区间应有运动耗时");
        assert!(got.glue_seconds > 0.0, "涂胶区间应有运动耗时");
        assert!((got.wait_seconds - 2.0).abs() < 1e-9, "G4 P2000 = 2 秒");
        assert!(
            got.pen_switch_seconds + got.glue_seconds + got.wait_seconds <= got.total_seconds + 1e-9,
            "三项之和不得超过总时长"
        );
        assert_eq!(
            got.by_type["non-motion-wait"].seconds, got.wait_seconds,
            "等待耗时与 byType 的 non-motion-wait 同源"
        );
    }

    /// 没有 MKP 标记的普通 G-code（旧记录 / 未后处理文件）三项为 0，不影响总时长。
    #[test]
    fn mkp_breakdown_zero_without_markers() {
        let got = estimate(
            "G90\nG1 X10 Y0 F6000\nG4 P500\n",
            &Options {
                compute_delta: false,
                startup_overhead_seconds: 0.0,
            },
        );
        assert_eq!(got.pen_switch_seconds, 0.0);
        assert_eq!(got.glue_seconds, 0.0);
        assert!((got.wait_seconds - 0.5).abs() < 1e-9);
        assert!(got.total_seconds > 0.0);
    }

    /// 区域分类：模型 / 支撑 / 双塔互斥且并集 = 全部运动时间；等待三项相加 = waitSeconds。
    #[test]
    fn area_breakdown_is_a_partition_and_waits_sum() {
        let gcode = "\
G90
; FEATURE: Outer wall
G1 X10 Y0 F6000
; FEATURE: Support
G1 X20 Y0 F6000
; FEATURE: Prime tower
G1 X30 Y0 F6000
;Tower_Layer_Gcode
G1 X40 Y0 F6000
;Tower_Layer_Gcode Finished
;MKP_BEGIN swap ev=1 to=pen z=0.7
G1 X50 Y0 F6000
;MKP_END swap
;MKP_BEGIN paint ev=1 z=0.7
G1 X60 Y0 F6000
G4 P2000
;MKP_END paint
G4 P1000
M400 S3
";
        let got = estimate(
            gcode,
            &Options {
                compute_delta: false,
                startup_overhead_seconds: 0.0,
            },
        );
        assert!(got.model_seconds > 0.0, "模型段");
        assert!(got.support_seconds > 0.0, "支撑段");
        assert!(got.tower_slicer_seconds > 0.0, "切片器塔段");
        assert!(got.tower_mkp_seconds > 0.0, "MKP 塔段");
        assert!(got.pen_switch_seconds > 0.0, "切笔段");
        assert!(got.glue_seconds > 0.0, "涂胶段");
        let motion = got.model_seconds
            + got.support_seconds
            + got.tower_mkp_seconds
            + got.tower_slicer_seconds
            + got.pen_switch_seconds
            + got.glue_seconds;
        assert!(
            (motion - (got.tool_movement_seconds - got.wait_seconds)).abs() < 1e-6,
            "分类之和必须等于运动总时长（toolMovement - wait）"
        );
        assert!((got.wait_glue_seconds - 2.0).abs() < 1e-9, "涂胶区间 G4 归涂胶静置");
        assert!((got.wait_filament_seconds - 3.0).abs() < 1e-9, "M400 S3 归换料擦嘴");
        assert!((got.wait_other_seconds - 1.0).abs() < 1e-9, "涂胶区间外的 G4 归其它");
        assert!(
            (got.wait_glue_seconds + got.wait_filament_seconds + got.wait_other_seconds
                - got.wait_seconds)
                .abs()
                < 1e-9,
            "等待三项之和必须等于 waitSeconds"
        );
    }
}
