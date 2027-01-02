//! `build()` —— TomlConfig → Ir 的唯一翻译点。
//!
//! 顺序：弃用检查 → 零值→注册表默认 → 逐字段映射 → 兼容迁移 →
//! 派生/回退 → 范围校验（fail fast）→ 零值兜底 clamp → 枚举归一化。
//!
//! 口径要点：
//! - **无 sink 参数**：校验不设跳过开关，一律走完整检查。
//! - **单位换算 `* 60.0` 只发生在此文件**（gatecheck `speed_unit_conversion_only_in_ir`）。
//! - 弃用检查的 cfg 取值不走反射：快照里 deprecated 的 8 个 configKey 逐一
//!   手写 arm；无 arm 的 key 视同「未登记 → 跳过」。
//! - `fill_defaults` 与 `num_strip` 由 `crates/postprocess/src/ir/defaults.rs` 统一提供；
//!   同一个函数留两份 = 同一个换算在两处发生（AGENTS.md §1.1），迟早漂移。

use crate::registry::Registry;
use crate::{IntOrFloat, TomlConfig};
use postprocess::diag::PostprocError;
use postprocess::ir::types::*;
// `num_strip` 从内核拿（本文件原来那份已删）。
// **`fill_defaults` 刻意不 import**：`build()` 不调它 —— 时机是「G-code 元数据提取之后」，
// 那是编排层（pipeline）的事。import 进来只会得到一条 unused 警告，
// 而警告在 -D warnings 下就是错误。
use postprocess::ir::num_strip;
use postprocess::postproc::pen_template::{PenVars, render};
use std::collections::HashMap;

/// 旧口径（`glue_edge_percent`）开着、新键又没写时接过来的条数。
///
/// 0.8mm 左右（按 0.4 线距算），与作者当时用的 10% 在常见面上是同一个量级。
const DEFAULT_EDGE_LINES: i64 = 2;

/// 把「骨架 + 字段」渲染成最终 G-code。
///
/// 结构不对（未知占位符、没闭合、行首不是 G/M/L）就是预设内容非法，硬错误 ——
/// 不静默放行，否则用户会拿到一段半截动作。
fn render_pen_skeleton(
    skeleton: &str,
    vars: PenVars,
    field: &str,
) -> Result<String, PostprocError> {
    render(skeleton, &vars).map_err(|e| PostprocError::InvalidConfig {
        message: format!("{field}: {e}"),
    })
}

/// exec_mode 三值（`""` = CLI 回退读 TOML，process.go:219 语义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalibrationExecMode {
    /// `""`：回退读 TOML 的 calibration_execution_mode。
    #[default]
    Fallback,
    PrintThenCalibrate,
    DirectCalibrate,
}

impl CalibrationExecMode {
    pub fn from_cli(s: &str) -> Self {
        match s {
            "print_then_calibrate" => Self::PrintThenCalibrate,
            "direct_calibrate" => Self::DirectCalibrate,
            // 空串与非法值都走回退（CLI 透传层已限三值）
            _ => Self::Fallback,
        }
    }
}

/// 单一翻译点。`registry` 传 [`None`] 时退回硬编码默认（与既有口径 nil registry
/// 分支逐字一致）；Phase 1 的 CLI 恒传 [`Some`]（嵌入快照）。
pub fn build(
    cfg: &TomlConfig,
    registry: Option<&Registry>,
    exec_mode: CalibrationExecMode,
) -> Result<Ir, PostprocError> {
    if let Some(reg) = registry {
        check_deprecated_params(reg, cfg)?;
    }
    // checkZeroDefaults：Go 在 sink==nil 时直接返回 nil —— 本实现无 sink，等价跳过。
    let defaults: Option<HashMap<String, toml::Value>> = registry.map(|r| r.defaults_index());

    let mut ir = new_default_ir();

    // ---- Toolhead ----
    ir.toolhead.max_speed = cfg.toolhead.speed_limit * 60.0;
    ir.toolhead.x_offset = cfg.toolhead.offset_x;
    ir.toolhead.y_offset = cfg.toolhead.offset_y;
    ir.toolhead.z_offset = cfg.toolhead.offset_z;
    ir.toolhead.custom_mount_gcode = split_gcode_lines(&render_pen_skeleton(
        &cfg.toolhead.custom_mount_gcode,
        PenVars {
            wait: cfg.toolhead.pen_mount_wait_x,
            wait_y: cfg.toolhead.pen_mount_wait_y,
            target: cfg.toolhead.pen_mount_x,
            speed: cfg.toolhead.pen_mount_speed,
        },
        "custom_mount_gcode",
    )?);
    ir.toolhead.custom_unmount_gcode = split_gcode_lines(&render_pen_skeleton(
        &cfg.toolhead.custom_unmount_gcode,
        PenVars {
            wait: cfg.toolhead.pen_unmount_wait_x,
            wait_y: cfg.toolhead.pen_unmount_wait_y,
            target: cfg.toolhead.pen_unmount_x,
            speed: cfg.toolhead.pen_unmount_speed,
        },
        "custom_unmount_gcode",
    )?);
    // 源 G-code 里的 `; nozzle_temperature = …` 由 pass1 刮取覆盖这里；
    // 预置阶段先置 0 是占位，不是最终温度。
    ir.toolhead.nozzle_switch_temperature = 0.0;
    ir.toolhead.glue_z_offset = 0.0;
    ir.toolhead.prime_length = cfg.toolhead.prime_length;
    if ir.toolhead.prime_length == 0.0 {
        ir.toolhead.prime_length = reg_float(&defaults, "PrimeLength", 100.0);
    }
    ir.toolhead.mkp_retract = cfg.toolhead.mkp_retract;
    ir.toolhead.first_pen_revitalization_flag = cfg.toolhead.first_pen_revitalization_flag;

    // ---- Wiping ----
    ir.wiping.preferred_mode = cfg.wiping.have_wiping_components.clone();
    ir.wiping.wiper_x = cfg.wiping.wiper_x;
    ir.wiping.wiper_y = cfg.wiping.wiper_y;
    ir.wiping.tower_print_speed = cfg.wiping.wipetower_speed;
    ir.wiping.nozzle_cooling = cfg.wiping.nozzle_cooling_flag;
    ir.wiping.fan_speed = cfg.wiping.fan_speed;
    ir.wiping.small_feature_factor = cfg.wiping.small_feature_factor;
    ir.wiping.tower_extrude_ratio = cfg.wiping.tower_extrude_ratio;
    ir.wiping.user_dry_time = cfg.wiping.user_dry_time;
    ir.wiping.support_extrusion_multiplier = cfg.wiping.support_extrusion_multiplier;

    // ---- Tower ----
    ir.tower.extrude_ratio = cfg.wiping.tower_extrude_ratio;
    ir.tower.leave_wipe_speed = cfg.wiping.tower_leave_wipe_speed;
    if ir.tower.leave_wipe_speed == 0.0 {
        ir.tower.leave_wipe_speed = reg_float(&defaults, "TowerLeaveWipeSpeed", 80.0);
    }
    ir.tower.safe_z_offset = cfg.wiping.tower_safe_z_offset;
    if ir.tower.safe_z_offset == 0.0 {
        ir.tower.safe_z_offset = reg_float(&defaults, "TowerSafeZOffset", 0.7);
    }
    ir.tower.travel_speed = cfg.wiping.tower_travel_speed;
    if ir.tower.travel_speed == 0.0 {
        ir.tower.travel_speed = reg_float(&defaults, "TowerTravelSpeed", 300.0);
    }
    // 离塔动作：源 TOML 缺键时走 registry 默认（= 切片器原版值）。
    ir.tower.spiral_lift_speed = cfg.wiping.tower_spiral_lift_speed;
    if ir.tower.spiral_lift_speed == 0.0 {
        ir.tower.spiral_lift_speed = reg_float(&defaults, "TowerSpiralLiftSpeed", 90.0);
    }
    ir.tower.leave_transfer_speed = cfg.wiping.tower_leave_transfer_speed;
    if ir.tower.leave_transfer_speed == 0.0 {
        ir.tower.leave_transfer_speed = reg_float(&defaults, "TowerLeaveTransferSpeed", 700.0);
    }
    ir.tower.travel_accel_floor = cfg.wiping.tower_travel_accel_floor;
    if ir.tower.travel_accel_floor == 0.0 {
        ir.tower.travel_accel_floor = reg_float(&defaults, "TowerTravelAccelFloor", 10000.0);
    }
    ir.tower.swap_spiral_accel = cfg.wiping.swap_spiral_accel;
    if ir.tower.swap_spiral_accel == 0.0 {
        ir.tower.swap_spiral_accel = reg_float(&defaults, "SwapSpiralAccel", 10000.0);
    }
    ir.tower.swap_spiral_i = cfg.wiping.swap_spiral_i;
    if ir.tower.swap_spiral_i == 0.0 {
        ir.tower.swap_spiral_i = reg_float(&defaults, "SwapSpiralI", 0.706);
    }
    ir.tower.swap_spiral_j = cfg.wiping.swap_spiral_j;
    if ir.tower.swap_spiral_j == 0.0 {
        ir.tower.swap_spiral_j = reg_float(&defaults, "SwapSpiralJ", 0.991);
    }
    ir.tower.wipe_retract_mode = cfg.wiping.wipe_retract_mode.clone();
    if ir.tower.wipe_retract_mode.is_empty() {
        ir.tower.wipe_retract_mode = reg_string(&defaults, "TowerWipeRetractMode", "slicer2");
    }
    ir.tower.wipe_retract_amount = cfg.wiping.wipe_retract_amount;
    if ir.tower.wipe_retract_amount == 0.0 {
        ir.tower.wipe_retract_amount = reg_float(&defaults, "TowerWipeRetractAmount", 0.38);
    }
    ir.tower.fast_mode = normalize_fast_tower_mode(&cfg.wiping.fast_tower_mode).to_string();
    ir.tower.glue_layer_speed = cfg.wiping.tower_glue_layer_speed;
    if ir.tower.glue_layer_speed == 0.0 {
        ir.tower.glue_layer_speed = reg_float(&defaults, "TowerGlueLayerSpeed", 35.0);
    }
    ir.tower.sheath_speed = cfg.wiping.tower_sheath_speed;
    if ir.tower.sheath_speed == 0.0 {
        if let Some(v) = tower_wipe_speed_float(cfg.wiping.tower_wipe_speed) {
            ir.tower.sheath_speed = v;
        } else {
            ir.tower.sheath_speed = reg_float(&defaults, "TowerSheathSpeed", 40.0);
        }
    }
    let mut rib_speed_mode = cfg.wiping.tower_rib_speed.clone();
    if rib_speed_mode.is_empty() {
        if let Some(v) = tower_wipe_speed_float(cfg.wiping.tower_wipe_speed)
            && v > 0.0
        {
            rib_speed_mode = "custom".to_string();
        }
        if rib_speed_mode.is_empty() {
            rib_speed_mode = reg_string(&defaults, "TowerRibSpeed", "follow");
        }
    }
    if rib_speed_mode != "follow" && rib_speed_mode != "custom" {
        rib_speed_mode = "follow".to_string();
    }
    ir.tower.rib_speed_mode = rib_speed_mode;
    ir.tower.rib_speed_value = cfg.wiping.tower_rib_speed_value;
    if ir.tower.rib_speed_value == 0.0 {
        if let Some(v) = tower_wipe_speed_float(cfg.wiping.tower_wipe_speed) {
            ir.tower.rib_speed_value = v;
        } else {
            ir.tower.rib_speed_value = reg_float(&defaults, "TowerRibSpeedValue", 40.0);
        }
    }
    ir.tower.custom_layer_height =
        normalize_tower_custom_layer_height(&cfg.wiping.tower_custom_layer_height).to_string();
    ir.tower.smooth_transition = cfg.wiping.tower_smooth_transition;
    ir.tower.no_sparse_layers = cfg.wiping.tower_no_sparse_layers;
    ir.tower.no_sparse_clearance_margin = cfg.wiping.tower_no_sparse_clearance_margin;
    ir.tower.no_sparse_support_purge = cfg.wiping.tower_no_sparse_support_purge;
    ir.tower.no_sparse_support_balcony = cfg.wiping.tower_no_sparse_support_balcony;
    ir.tower.no_sparse_support_balcony_layers = cfg.wiping.tower_no_sparse_support_balcony_layers;
    ir.tower.no_sparse_support_balcony_length = cfg.wiping.tower_no_sparse_support_balcony_length;
    ir.tower.no_sparse_support_balcony_inside = cfg.wiping.tower_no_sparse_support_balcony_inside;
    ir.tower.no_sparse_support_wipe_length = cfg.wiping.tower_no_sparse_support_wipe_length;
    ir.tower.no_sparse_support_wipe_inside = cfg.wiping.tower_no_sparse_support_wipe_inside;
    ir.tower.no_sparse_support_min_height = cfg.wiping.tower_no_sparse_support_min_height;
    ir.tower.no_sparse_support_wipe_pick = cfg.wiping.tower_no_sparse_support_wipe_pick.clone();
    ir.tower.no_sparse_support_balcony_speed = cfg.wiping.tower_no_sparse_support_balcony_speed;
    ir.tower.no_sparse_support_wipe_speed = cfg.wiping.tower_no_sparse_support_wipe_speed;
    ir.tower.no_sparse_support_wipe_shape = cfg.wiping.tower_no_sparse_support_wipe_shape.clone();
    ir.tower.no_sparse_support_wipe_width = cfg.wiping.tower_no_sparse_support_wipe_width;
    ir.tower.no_sparse_support_line_spacing = cfg.wiping.tower_no_sparse_support_line_spacing;
    ir.tower.no_sparse_support_extrude_scale = cfg.wiping.tower_no_sparse_support_extrude_scale;
    ir.tower.no_sparse_support_skip_tower = cfg.wiping.tower_no_sparse_support_skip_tower;
    ir.tower.no_sparse_support_skip_tower_seconds =
        cfg.wiping.tower_no_sparse_support_skip_tower_seconds;
    ir.tower.no_sparse_support_skip_retract_mode =
        cfg.wiping.tower_no_sparse_support_skip_retract_mode.clone();
    let raw_skip_retract = cfg.wiping.tower_no_sparse_support_skip_retract;
    ir.tower.no_sparse_support_skip_retract = if raw_skip_retract > 0.0 {
        -raw_skip_retract
    } else {
        raw_skip_retract
    };
    ir.tower.no_sparse_support_skip_prime = cfg.wiping.tower_no_sparse_support_skip_prime;
    let mut tower_wipe_mode = cfg.wiping.tower_wipe_mode.clone();
    if tower_wipe_mode.is_empty() {
        tower_wipe_mode = reg_string(&defaults, "TowerWipeMode", "auto");
    }
    ir.tower.wipe_mode = tower_wipe_mode;
    ir.tower.tower_style = normalize_tower_style(&cfg.wiping.tower_style).to_string();
    ir.tower.cross_random_start = cfg.wiping.tower_cross_random_start;
    ir.tower.tower_wipe_disabled = !cfg.wiping.tower_wipe_enabled;
    ir.tower.tower_speed_ramp = cfg.wiping.tower_speed_ramp;
    ir.tower.first_layer_flow = cfg.wiping.tower_first_layer_flow;
    if ir.tower.first_layer_flow == 0.0 {
        ir.tower.first_layer_flow = reg_float(&defaults, "TowerFirstLayerFlow", 1.0);
    }

    // ---- Disk ----
    ir.disk.stagger_mode = normalize_disk_stagger_mode(&cfg.wiping.disk_stagger_mode).to_string();
    ir.disk.stagger_angle = cfg.wiping.disk_stagger_angle;
    if ir.disk.stagger_angle == 0.0 {
        ir.disk.stagger_angle = reg_float(&defaults, "DiskStaggerAngle", 5.0);
    }
    ir.disk.stagger_max_angle = cfg.wiping.disk_stagger_max_angle;
    if ir.disk.stagger_max_angle == 0.0 {
        ir.disk.stagger_max_angle = reg_float(&defaults, "DiskStaggerMaxAngle", 45.0);
    }
    ir.disk.swing_mode =
        normalize_disk_stagger_swing_mode(&cfg.wiping.disk_stagger_swing_mode).to_string();

    // ---- Ironing ----
    let mut ironing_mode = cfg.wiping.ironing_mode.clone();
    if ironing_mode.is_empty() {
        ironing_mode = if cfg.wiping.interface_ironing_flag {
            "auto".to_string()
        } else {
            "off".to_string()
        };
    }
    ir.ironing.mode = ironing_mode;
    ir.ironing.use_path = cfg.wiping.use_ironing_path;
    ir.ironing.coverage_threshold = cfg.wiping.ironing_coverage_threshold;
    if ir.ironing.coverage_threshold > 0.0 && ir.ironing.coverage_threshold <= 1.0 {
        ir.ironing.coverage_threshold *= 100.0;
    }
    ir.ironing.suppress_expand = cfg.wiping.ironing_keepout;
    ir.ironing.suppress_expand_mode =
        normalize_ironing_keepout_mode(&cfg.wiping.ironing_keepout_mode).to_string();
    // 缺键已在 serde 侧回落默认值，这里原样传：填 0 就是 0（任何挤出都算超过上限）。
    ir.ironing.e_sum_threshold = cfg.wiping.ironing_e_sum_limit;
    ir.ironing.extrude_ratio = 0.0;

    // ---- Outer structure SSOT ----
    ir.wiping.outer_structure = cfg.wiping.outer_structure.clone();
    if ir.wiping.outer_structure.is_empty() || ir.wiping.outer_structure == "none" {
        ir.wiping.outer_structure = "brim".to_string();
    }
    ir.sheath.base_expand = cfg.wiping.sheath_base_expand;
    if ir.sheath.base_expand == 0.0 {
        ir.sheath.base_expand = reg_float(&defaults, "SheathBaseExpand", 5.0);
    }
    ir.sheath.wall_width = cfg.wiping.sheath_wall_width;
    if ir.sheath.wall_width == 0.0 {
        ir.sheath.wall_width = reg_float(&defaults, "SheathWallWidth", 0.8);
    }
    ir.sheath.enable_height = cfg.wiping.sheath_enable_height;
    if ir.sheath.enable_height == 0.0 {
        ir.sheath.enable_height = reg_float(&defaults, "SheathEnableHeight", 70.0);
    }
    ir.sheath.converge_layers = cfg.wiping.sheath_converge_layers;
    if ir.sheath.converge_layers == 0 {
        ir.sheath.converge_layers = reg_int(&defaults, "SheathConvergeLayers", 50);
    }

    // ---- Glue ----
    /* 已退役的「涂胶 Z 微调」不再生效：涂胶高度直接用工具头 ZOffset */
    ir.glue.z_offset = 0.0;
    /*
     * 边缘带：新键是「靠外几条」，旧键是「占短边的百分比」，已退役。
     *
     * 旧键在用户手上那份预设里可能正开着（10%）—— 直接丢掉等于把人家的功能悄悄关掉，
     * 所以「新键没写而旧键开着」时按默认条数接过来；两个都是 0 才算关。
     */
    ir.glue.edge_lines = if cfg.wiping.glue_edge_lines > 0 {
        cfg.wiping.glue_edge_lines
    } else if cfg.wiping.glue_edge_percent > 0.0 {
        DEFAULT_EDGE_LINES
    } else {
        0
    };
    ir.glue.edge_skip_margin = cfg.wiping.glue_edge_skip_margin;
    ir.glue.contact_region_only = cfg.wiping.glue_contact_region_only;
    ir.glue.sparse_ratio = cfg.wiping.glue_sparse_ratio;
    ir.glue.pass_count = cfg.wiping.glue_pass_count;
    if ir.glue.pass_count == 0 {
        ir.glue.pass_count = reg_int(&defaults, "GluePassCount", 1);
    }
    /* 空串按 global：老预设没有这个键时行为与 lab 的默认档一致 */
    ir.glue.group_mode = if cfg.wiping.glue_group_mode.is_empty() {
        "global".to_string()
    } else {
        cfg.wiping.glue_group_mode.clone()
    };
    ir.glue.group_gap = cfg.wiping.glue_group_gap;
    if ir.glue.group_gap <= 0.0 {
        ir.glue.group_gap = reg_float(&defaults, "GlueGroupGap", 1.0);
    }
    /* 组速度：空串按 off，显式 0 秒保持 0；阈值类 0 才折回注册表默认 */
    ir.glue.group_speed_mode = if cfg.wiping.glue_group_speed_mode.is_empty() {
        "off".to_string()
    } else {
        cfg.wiping.glue_group_speed_mode.clone()
    };
    ir.glue.group_speed_threshold = cfg.wiping.glue_group_speed_threshold;
    if ir.glue.group_speed_threshold <= 0.0 {
        ir.glue.group_speed_threshold = reg_float(&defaults, "GlueGroupSpeedThreshold", 50.0);
    }
    ir.glue.group_speed_linear_end = cfg.wiping.glue_group_speed_linear_end;
    if ir.glue.group_speed_linear_end <= 0.0 {
        ir.glue.group_speed_linear_end = reg_float(&defaults, "GlueGroupSpeedLinearEnd", 200.0);
    }
    ir.glue.group_speed_long = cfg.wiping.glue_group_speed_long;
    if ir.glue.group_speed_long <= 0.0 {
        ir.glue.group_speed_long = reg_float(&defaults, "GlueGroupSpeedLong", 90.0);
    }
    /*
     * 组等待：新预设走显式 `glue_group_wait_style`（fixed / threshold / linear）；
     * 旧预设没有这一格时按旧的「总开关 + 按组长范围开关 + 计算方式」推导，行为不变。
     */
    let wait_enabled = cfg.wiping.glue_group_wait_enabled.unwrap_or(matches!(
        cfg.wiping.glue_group_wait_mode.as_str(),
        "on" | "auto"
    ));
    let wait_by_length = cfg
        .wiping
        .glue_group_wait_by_length_enabled
        .unwrap_or(cfg.wiping.glue_group_wait_mode == "auto");
    let legacy_style = if !wait_by_length {
        "fixed"
    } else if cfg.wiping.glue_group_wait_by_length_mode == "linear" {
        "linear"
    } else {
        "threshold"
    };
    let wait_style = if cfg.wiping.glue_group_wait_style.is_empty() {
        legacy_style
    } else {
        match cfg.wiping.glue_group_wait_style.as_str() {
            "threshold" => "threshold",
            "linear" => "linear",
            _ => "fixed",
        }
    };
    ir.glue.group_wait_mode = if !wait_enabled {
        "off".to_string()
    } else if wait_style == "fixed" {
        "on".to_string()
    } else {
        "auto".to_string()
    };
    ir.glue.group_wait_by_length_mode = if wait_style == "linear" {
        "linear".to_string()
    } else {
        "threshold".to_string()
    };
    /*
     * 秒数按方式取：固定用 `glue_group_wait_seconds`；两档用短组/长组秒数；
     * 线性用最小/最大秒数。新字段缺省（旧预设）时回落到旧的固定/最长两格。
     */
    let wait_fixed_seconds = cfg.wiping.glue_group_wait_seconds.max(0.0);
    let wait_long_seconds = cfg.wiping.glue_group_wait_long_seconds.max(0.0);
    match wait_style {
        "threshold" => {
            ir.glue.group_wait_seconds = cfg
                .wiping
                .glue_group_wait_short_seconds
                .map(|s| s.max(0.0))
                .unwrap_or(wait_fixed_seconds);
            ir.glue.group_wait_long_seconds = wait_long_seconds;
        }
        "linear" => {
            ir.glue.group_wait_seconds = cfg
                .wiping
                .glue_group_wait_min_seconds
                .map(|s| s.max(0.0))
                .unwrap_or(wait_fixed_seconds);
            ir.glue.group_wait_long_seconds = cfg
                .wiping
                .glue_group_wait_max_seconds
                .map(|s| s.max(0.0))
                .unwrap_or(wait_long_seconds);
        }
        _ => {
            ir.glue.group_wait_seconds = wait_fixed_seconds;
            ir.glue.group_wait_long_seconds = wait_long_seconds;
        }
    }
    ir.glue.group_wait_threshold = cfg.wiping.glue_group_wait_threshold;
    if ir.glue.group_wait_threshold <= 0.0 {
        ir.glue.group_wait_threshold = reg_float(&defaults, "GlueGroupWaitThreshold", 100.0);
    }
    ir.glue.group_wait_linear_end = cfg.wiping.glue_group_wait_linear_end;
    if ir.glue.group_wait_linear_end <= 0.0 {
        ir.glue.group_wait_linear_end = reg_float(&defaults, "GlueGroupWaitLinearEnd", 250.0);
    }
    /* 小面积低位停留：秒数 0 = 关；长度上限 0 回落注册表默认 2.0 */
    ir.glue.small_area_dwell_seconds = cfg.wiping.glue_small_area_dwell_seconds.max(0.0);
    ir.glue.small_area_dwell_max_length = cfg.wiping.glue_small_area_dwell_max_length;
    if ir.glue.small_area_dwell_max_length <= 0.0 {
        ir.glue.small_area_dwell_max_length =
            reg_float(&defaults, "GlueSmallAreaDwellMaxLength", 2.0);
    }
    ir.glue.z_lift_height = cfg.wiping.glue_z_lift_height;
    ir.glue.z_lift_height_first_layers = cfg.wiping.glue_z_lift_height_first_layers;
    if ir.glue.z_lift_height_first_layers == 0.0 {
        ir.glue.z_lift_height_first_layers =
            reg_float(&defaults, "GlueZLiftHeightFirstLayers", 6.0);
    }
    ir.glue.inter_model_lift_height = cfg.wiping.glue_inter_model_lift_height;
    if ir.glue.inter_model_lift_height == 0.0 {
        ir.glue.inter_model_lift_height = reg_float(&defaults, "GlueInterModelLiftHeight", 2.0);
    }
    /*
     * 边缘抬笔有效值：
     * - 新预设写了 `glue_edge_enabled` 时它是唯一判据：关 ⇒ 不抬（edge_lift = 0）；
     *   开 ⇒ 高度取 `glue_edge_lift_height`（缺键取注册表默认 2.0），且支撑免抬随组一起生效。
     * - 旧预设没有这一格时保持原语义：有圈数就抬到中间抬升高度，免抬开关沿用旧字段。
     */
    match cfg.wiping.glue_edge_enabled {
        Some(enabled) => {
            ir.glue.edge_skip_enabled = Some(enabled);
            ir.glue.edge_lift = if enabled {
                cfg.wiping
                    .glue_edge_lift_height
                    .unwrap_or_else(|| reg_float(&defaults, "GlueEdgeLiftHeight", 2.0))
                    .max(0.0)
            } else {
                0.0
            };
        }
        None => {
            ir.glue.edge_skip_enabled = cfg.wiping.glue_edge_skip_enabled;
            ir.glue.edge_lift = if ir.glue.edge_lines > 0 {
                ir.glue.inter_model_lift_height
            } else {
                0.0
            };
        }
    }
    ir.glue.z_lift_speed = cfg.wiping.glue_z_lift_speed;
    if ir.glue.z_lift_speed <= 0.0 {
        ir.glue.z_lift_speed = reg_float(&defaults, "GlueZLiftSpeed", 70.0);
    }
    ir.glue.z_descend_speed = cfg.wiping.glue_z_descend_speed;
    if ir.glue.z_descend_speed <= 0.0 {
        ir.glue.z_descend_speed = reg_float(&defaults, "GlueZDescendSpeed", 50.0);
    }
    /* 换笔脱层高度：0 当「没写」处理，回落注册表默认 1.0 —— 与上面三条同一条规矩 */
    ir.glue.swap_hop_height = cfg.wiping.swap_hop_height;
    if ir.glue.swap_hop_height <= 0.0 {
        ir.glue.swap_hop_height = reg_float(&defaults, "SwapHopHeight", 1.0);
    }
    ir.glue.swap_hop_height = clamp_float(ir.glue.swap_hop_height, 0.2, 3.0);

    /* ---- 预涂胶（2026-11-05）---- */
    /* 三档速度：空串 / 未知值一律按 follow（老预设没有这两格时行为不变）。
    注意不在这里把 mode 归一成某个值 —— 归一在 `bed_glue::glue_feed_of` 里，
    一处解析、两格共用，避免两个地方各写一套 if-else。 */
    ir.glue.bed_glue_speed_mode = cfg.wiping.bed_glue_speed_mode.clone();
    ir.glue.bed_glue_speed = cfg.wiping.bed_glue_speed;
    if ir.glue.bed_glue_speed <= 0.0 {
        ir.glue.bed_glue_speed = reg_float(&defaults, "BedGlueSpeed", 70.0);
    }
    ir.glue.glue_travel_speed_mode = cfg.wiping.glue_travel_speed_mode.clone();
    ir.glue.glue_travel_speed = cfg.wiping.glue_travel_speed;
    if ir.glue.glue_travel_speed <= 0.0 {
        ir.glue.glue_travel_speed = reg_float(&defaults, "GlueTravelSpeed", 70.0);
    }
    /* 预热温度：写死过 50，现在可调。0 = 没写 ⇒ 回落默认 50 */
    ir.glue.bed_glue_preheat_temp = cfg.wiping.bed_glue_preheat_temp;
    if ir.glue.bed_glue_preheat_temp <= 0.0 {
        ir.glue.bed_glue_preheat_temp = reg_float(&defaults, "BedGluePreheatTemp", 50.0);
    }
    /* 等待时间 0 是合法值（= 不等），所以只在负数时回落 */
    ir.glue.bed_glue_wait_seconds = cfg.wiping.bed_glue_wait_seconds.max(0.0);
    // MinHopDistance 兼容迁移 → GlueZLiftHeight
    if ir.glue.z_lift_height == 0.0 && cfg.wiping.min_hop_distance > 0.0 {
        ir.glue.z_lift_height = cfg.wiping.min_hop_distance;
    }
    ir.glue.z_comp_enabled = cfg.wiping.glue_z_comp_enabled;
    ir.glue.z_comp_mode = cfg.wiping.glue_z_comp_mode.clone();
    if ir.glue.z_comp_mode.is_empty() {
        ir.glue.z_comp_mode = "bed".to_string();
    }
    ir.glue.z_comp_bed = ZCompCorners {
        front_left: cfg.wiping.glue_z_comp_bed_fl,
        front_right: cfg.wiping.glue_z_comp_bed_fr,
        back_left: cfg.wiping.glue_z_comp_bed_bl,
        back_right: cfg.wiping.glue_z_comp_bed_br,
    };
    ir.glue.z_comp_patch = ZCompCorners {
        front_left: cfg.wiping.glue_z_comp_patch_fl,
        front_right: cfg.wiping.glue_z_comp_patch_fr,
        back_left: cfg.wiping.glue_z_comp_patch_bl,
        back_right: cfg.wiping.glue_z_comp_patch_br,
    };

    // ---- Prime ----
    ir.prime.length = ir.toolhead.prime_length;
    ir.prime.mode = if cfg.wiping.prime_mode.is_empty() {
        /* 旧预设没有 prime_mode：按旧 prime_enabled 推导 */
        if cfg.wiping.prime_enabled {
            "repeat".to_string()
        } else {
            "off".to_string()
        }
    } else {
        cfg.wiping.prime_mode.clone()
    };
    ir.prime.trigger_height = cfg.wiping.prime_trigger_height;
    if ir.prime.trigger_height <= 0.0 {
        ir.prime.trigger_height = reg_float(&defaults, "PrimeTriggerHeight", 10.0);
    }
    ir.prime.min_path_length = cfg.wiping.prime_min_path_length;
    if ir.prime.min_path_length == 0.0 {
        ir.prime.min_path_length = reg_float(&defaults, "PrimeMinPathLength", 5.0);
    }
    ir.prime.per_model = cfg.wiping.prime_per_model;
    ir.prime.every_layer = cfg.wiping.prime_every_layer;
    ir.prime.advance_layers = cfg.wiping.prime_advance_layers;
    if ir.prime.advance_layers <= 0 {
        ir.prime.advance_layers = reg_int(&defaults, "PrimeAdvanceLayers", 5);
    }

    // ---- Rib ----
    ir.rib.extra_length = cfg.wiping.rib_extra_length;
    ir.rib.width = cfg.wiping.rib_width;
    ir.rib.fillet_wall = cfg.wiping.rib_fillet_wall;

    // ---- Machine / Filament ----
    ir.machine.min_support_interface_enabled = cfg.wiping.min_support_interface_enabled;
    /* 耗材由 G-code 事实在 `load_ir` 里补；这里不写死 PETG。 */
    ir.filament.filament_type = String::new();
    ir.filament.slicer = "BambuStudio".to_string();

    // ---- Safety ----
    ir.safety.l803_leak_prevent = cfg.toolhead.l803_leak_prevent_flag;
    ir.safety.disable_front_cover_alarm = cfg.wiping.disable_front_cover_alarm;
    ir.safety.disable_3rd_layer_clog_detect = cfg.wiping.disable_3rd_layer_clog_detect;
    ir.safety.disable_timelapse = cfg.wiping.disable_timelapse;
    ir.safety.unsafe_close = true;
    ir.safety.allow_proceed = false;
    ir.safety.xy_calibration =
        normalize_xy_calibration_mode(&cfg.wiping.xy_calibration_mode).to_string();
    ir.safety.z_calibration =
        normalize_z_calibration_mode(&cfg.wiping.z_calibration_mode).to_string();
    let exec_str = match exec_mode {
        CalibrationExecMode::Fallback => {
            normalize_calibration_execution_mode(&cfg.wiping.calibration_execution_mode).to_string()
        }
        CalibrationExecMode::PrintThenCalibrate => "print_then_calibrate".to_string(),
        CalibrationExecMode::DirectCalibrate => "direct_calibrate".to_string(),
    };
    ir.safety.calibration_execution_mode = exec_str;

    ir.meta.current_selected_preset = "X1".to_string();

    // ---- G-code 回退派生 ----
    if !ir.safety.l803_leak_prevent
        && ir
            .toolhead
            .custom_mount_gcode
            .iter()
            .any(|l| l.contains(";L803") || l.contains("L803"))
    {
        ir.safety.l803_leak_prevent = true;
    }
    for line in &ir.toolhead.custom_unmount_gcode {
        if line.contains("G4") {
            ir.gcode.wait_for_drying_command = line.trim().to_string();
            break;
        }
    }

    let original_mkp_retract = ir.toolhead.mkp_retract;
    let mut mkp_retract = original_mkp_retract;
    if mkp_retract == 0.0 {
        for line in &ir.toolhead.custom_mount_gcode {
            if line.contains("G1 E") {
                let nums = num_strip(line);
                if nums.len() >= 2 {
                    mkp_retract = nums[1];
                    break;
                }
            }
        }
    }
    if mkp_retract > 0.0 {
        mkp_retract = -mkp_retract;
    }
    ir.toolhead.mkp_retract = mkp_retract;
    ir.gcode.mkp_retract = mkp_retract;
    ir.gcode.custom_gcode_e_ownership = original_mkp_retract == 0.0;

    /* 挤出：TOML 显式填了就用它（联动关闭），填 0 才走 `|回抽| + 0.5`。
     * 用户要的是「可以比回抽多 0.5，也可以自己定」—— 一个 0 就把两件事分开。 */
    let mut mkp_extrude = if cfg.toolhead.mkp_extrude != 0.0 {
        cfg.toolhead.mkp_extrude
    } else {
        ((mkp_retract.abs() + 0.5) * 100.0).round() / 100.0
    };
    if ir.gcode.custom_gcode_e_ownership {
        for line in &ir.toolhead.custom_unmount_gcode {
            if line.contains("G1 E") {
                let nums = num_strip(line);
                if nums.len() >= 2 && nums[1] > 0.0 && mkp_extrude != 0.0 {
                    mkp_extrude = nums[1];
                }
                break;
            }
        }
    }
    ir.gcode.mkp_extrude = mkp_extrude;

    /* 回抽 / 回填的速度与位置（2026-11-13）。
     *
     * 速度为 0 = 老预设没有这一格 ⇒ 用默认 25 mm/s（正好是原来硬编码的 F1500），
     * 所以老文件出来的字节不变。位置只认三档：认不出就报错，不拿默认值把它圆过去。 */
    ir.gcode.mkp_retract_speed = if cfg.toolhead.mkp_retract_speed > 0.0 {
        cfg.toolhead.mkp_retract_speed
    } else {
        DEFAULT_E_SPEED_MM_PER_S
    };
    ir.gcode.mkp_extrude_speed = if cfg.toolhead.mkp_extrude_speed > 0.0 {
        cfg.toolhead.mkp_extrude_speed
    } else {
        DEFAULT_E_SPEED_MM_PER_S
    };
    let retract_at = cfg.toolhead.mkp_retract_at.trim();
    ir.gcode.mkp_retract_at = match retract_at {
        "" => "model".to_string(),
        "model" | "wait" | "after_dock" => retract_at.to_string(),
        other => {
            return Err(PostprocError::InvalidConfig {
                message: format!(
                    "参数 toolhead.MKP_retract_at 的值 {other} 认不出：只能是 model / wait / after_dock"
                ),
            });
        }
    };
    ir.gcode.mkp_extrude_spread = cfg.toolhead.mkp_extrude_spread;

    for line in &ir.toolhead.custom_unmount_gcode {
        if line.contains("G1 E") && !line.contains("Wipe") {
            ir.gcode.refill_extrude_command = line.trim().to_string();
            break;
        }
    }

    validate_ranges(&ir, registry)?;

    // B 类零值兜底 clamp（仅 2 处，见 build.go 尾部分类注释）
    ir.wiping.tower_extrude_ratio = clamp_float(ir.wiping.tower_extrude_ratio, 0.1, 3.0);
    ir.glue.z_lift_height = clamp_float(ir.glue.z_lift_height, 5.0, 10.0);
    ir.safety.xy_calibration = normalize_xy_calibration_mode(&ir.safety.xy_calibration).to_string();
    ir.safety.z_calibration = normalize_z_calibration_mode(&ir.safety.z_calibration).to_string();
    ir.safety.calibration_execution_mode =
        normalize_calibration_execution_mode(&ir.safety.calibration_execution_mode).to_string();
    ir.tower.extrude_ratio = ir.wiping.tower_extrude_ratio;

    Ok(ir)
}

// `fill_defaults` **在这里被删掉了**（同上）：内核 `crates/postprocess/src/ir/defaults.rs`
// 有逐字相同的一份（实测 `diff` 退 0、各 24 行）。它刻意不在 `build()` 内调用 ——
// 时机是「G-code 元数据提取之后」，那是编排层的事。

fn new_default_ir() -> Ir {
    Ir {
        schema_version: SCHEMA_VERSION as i64,
        wiping: WipingIr {
            small_feature_factor: 1.0,
            support_extrusion_multiplier: 1.0,
            ..Default::default()
        },
        tower: TowerIr {
            safe_z_offset: 0.7,
            travel_speed: 300.0,
            fast_mode: FAST_TOWER_MODE_FAST.to_string(),
            rib_speed_mode: TOWER_RIB_SPEED_FOLLOW.to_string(),
            custom_layer_height: TOWER_CUSTOM_LAYER_HEIGHT_AUTO.to_string(),
            // 默认开：预设里缺这一行时 `Wiping` 的字段默认也读 true，两处同源；
            // 新生成的预设会把这个值原样写进 TOML。
            smooth_transition: true,
            wipe_mode: TOWER_WIPE_MODE_OFF.to_string(),
            tower_style: "cross".to_string(),
            first_layer_flow: 1.0,
            ..Default::default()
        },
        ironing: IroningIr {
            e_sum_threshold: 7.9,
            mode: IRONING_MODE_OFF.to_string(),
            suppress_expand_mode: IRONING_SUPPRESS_EXPAND_MODE_BBOX.to_string(),
            ..Default::default()
        },
        sheath: SheathIr {
            base_expand: 5.0,
            wall_width: 0.8,
            enable_height: 70.0,
            converge_layers: 50,
        },
        disk: DiskIr {
            stagger_mode: DISK_STAGGER_MODE_OFF.to_string(),
            stagger_angle: 5.0,
            stagger_max_angle: 45.0,
            swing_mode: DISK_STAGGER_SWING_MODE_SPIRAL.to_string(),
        },
        rib: RibIr {
            width: 8.0,
            fillet_wall: true,
            bottom_fill_style: RIB_BOTTOM_FILL_GRID.to_string(),
            ..Default::default()
        },
        glue: GlueIr {
            sparse_ratio: 50.0,
            ..Default::default()
        },
        prime: PrimeIr {
            mode: "repeat".to_string(),
            length: 100.0,
            trigger_height: 10.0,
            advance_layers: 5,
            ..Default::default()
        },
        safety: SafetyIr {
            unsafe_close: true,
            ..Default::default()
        },
        meta: MetaIr {
            current_selected_preset: "X1".to_string(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ---- 注册表默认 helpers（regFloat/regInt/regString 逐字对照） ----

fn reg_float(defaults: &Option<HashMap<String, toml::Value>>, key: &str, fallback: f64) -> f64 {
    let Some(d) = defaults else { return fallback };
    match d.get(key) {
        Some(toml::Value::Float(f)) => *f,
        Some(toml::Value::Integer(i)) => *i as f64,
        _ => fallback,
    }
}

fn reg_int(defaults: &Option<HashMap<String, toml::Value>>, key: &str, fallback: i64) -> i64 {
    let Some(d) = defaults else { return fallback };
    match d.get(key) {
        Some(toml::Value::Float(f)) => *f as i64,
        Some(toml::Value::Integer(i)) => *i,
        _ => fallback,
    }
}

fn reg_string(
    defaults: &Option<HashMap<String, toml::Value>>,
    key: &str,
    fallback: &str,
) -> String {
    let Some(d) = defaults else {
        return fallback.to_string();
    };
    match d.get(key) {
        Some(toml::Value::String(s)) => s.clone(),
        _ => fallback.to_string(),
    }
}

// ---- 弃用检查 ----

/// cfg 值的 Go-%v 字符串面（弃用比较用）。
fn go_sprint(cfg: &TomlConfig, config_key: &str) -> Option<String> {
    let w = &cfg.wiping;
    Some(match config_key {
        "DisableFrontCoverAlarm" => w.disable_front_cover_alarm.to_string(),
        "GlueZCompensationEnabled" => w.glue_z_comp_enabled.to_string(),
        "OuterStructure" => w.outer_structure.clone(),
        "SheathBaseExpand" => go_float_str(w.sheath_base_expand),
        "SheathConvergeLayers" => w.sheath_converge_layers.to_string(),
        "SheathEnableHeight" => go_float_str(w.sheath_enable_height),
        "SheathWallWidth" => go_float_str(w.sheath_wall_width),
        "TowerSheathSpeed" => go_float_str(w.tower_sheath_speed),
        _ => return None, // 无 arm = 反射找不到 → 跳过（Go 同）
    })
}

/// Go fmt 的 %v 对 float64 用 'g' 最短形式：5.0→"5"、0.8→"0.8"。
/// Rust `{}` 对 f64 同为最短定点（无指数），值域内逐字一致。
fn go_float_str(v: f64) -> String {
    format!("{v}")
}

fn value_go_sprint(v: &toml::Value) -> String {
    match v {
        toml::Value::Float(f) => go_float_str(*f),
        toml::Value::Integer(i) => i.to_string(),
        toml::Value::String(s) => s.clone(),
        toml::Value::Boolean(b) => b.to_string(),
        other => format!("{other:?}"),
    }
}

fn check_deprecated_params(registry: &Registry, cfg: &TomlConfig) -> Result<(), PostprocError> {
    for entry in &registry.params {
        if entry.config_key.is_empty() {
            continue;
        }
        let Some(cfg_str) = go_sprint(cfg, &entry.config_key) else {
            continue;
        };
        if entry.deprecated {
            // 零值（未显式设置）跳过：bool false / 数值 0 / 空串
            let is_zero = cfg_str == "false"
                || cfg_str == "0"
                || (cfg_str == "0.0" && !cfg_str.is_empty() && cfg_str.parse::<f64>() == Ok(0.0))
                || cfg_str.is_empty();
            if is_zero {
                continue;
            }
            if cfg_str != value_go_sprint(&entry.default_value) {
                return Err(PostprocError::InvalidConfig {
                    message: format!(
                        "参数 {} 使用了已弃用的值 {}（默认值 {}）。请从 TOML 中移除该参数或改为有效值",
                        entry.param_key,
                        cfg_str,
                        value_go_sprint(&entry.default_value)
                    ),
                });
            }
            continue;
        }
        for choice in &entry.choices {
            if choice.deprecated && cfg_str == value_go_sprint(&choice.value) {
                return Err(PostprocError::InvalidConfig {
                    message: format!(
                        "参数 {} 使用了已弃用的选项值 {}。请从 TOML 中移除该参数或改为有效值",
                        entry.param_key,
                        value_go_sprint(&choice.value)
                    ),
                });
            }
        }
    }
    Ok(())
}

// ---- 范围校验（validateRanges 逐条对照，35 float + 4 int + 枚举） ----

fn validate_ranges(ir: &Ir, registry: Option<&Registry>) -> Result<(), PostprocError> {
    struct FloatCheck {
        name: &'static str,
        val: f64,
        config_key: &'static str,
        hard_min: f64,
        hard_max: f64,
    }
    let float_checks: Vec<FloatCheck> = vec![
        FloatCheck {
            name: "IroningESumLimit",
            val: ir.ironing.e_sum_threshold,
            config_key: "IroningESumLimit",
            hard_min: 0.0,
            hard_max: 100.0,
        },
        FloatCheck {
            name: "IroningCoverageThreshold",
            val: ir.ironing.coverage_threshold,
            config_key: "IroningCoverageThreshold",
            hard_min: 0.0,
            hard_max: 100.0,
        },
        FloatCheck {
            name: "IroningKeepout",
            val: ir.ironing.suppress_expand,
            config_key: "IroningKeepout",
            hard_min: 0.0,
            hard_max: 20.0,
        },
        FloatCheck {
            name: "GlueEdgeLiftHeight",
            val: ir.glue.edge_lift,
            config_key: "GlueEdgeLiftHeight",
            hard_min: 0.1,
            hard_max: 20.0,
        },
        FloatCheck {
            name: "GlueZOffset",
            val: ir.glue.z_offset,
            config_key: "GlueZOffset",
            hard_min: -5.0,
            hard_max: 2.0,
        },
        FloatCheck {
            name: "PrimeLength",
            val: ir.prime.length,
            config_key: "PrimeLength",
            hard_min: 0.0,
            hard_max: 500.0,
        },
        FloatCheck {
            name: "GlueZLiftHeight",
            val: ir.glue.z_lift_height,
            config_key: "GlueZLiftHeight",
            hard_min: 5.0,
            hard_max: 10.0,
        },
        FloatCheck {
            name: "GlueZLiftHeightFirstLayers",
            val: ir.glue.z_lift_height_first_layers,
            config_key: "GlueZLiftHeightFirstLayers",
            hard_min: 6.0,
            hard_max: 10.0,
        },
        FloatCheck {
            name: "GlueInterModelLiftHeight",
            val: ir.glue.inter_model_lift_height,
            config_key: "GlueInterModelLiftHeight",
            hard_min: 2.0,
            hard_max: 5.0,
        },
        FloatCheck {
            name: "PrimeMinPathLength",
            val: ir.prime.min_path_length,
            config_key: "PrimeMinPathLength",
            hard_min: 0.0,
            hard_max: 100.0,
        },
        FloatCheck {
            name: "PrimeTriggerHeight",
            val: ir.prime.trigger_height,
            config_key: "PrimeTriggerHeight",
            hard_min: 1.0,
            hard_max: 200.0,
        },
        FloatCheck {
            name: "GlueZCompBedFL",
            val: ir.glue.z_comp_bed.front_left,
            config_key: "GlueZCompBedFL",
            hard_min: -0.2,
            hard_max: 0.2,
        },
        FloatCheck {
            name: "GlueZCompBedFR",
            val: ir.glue.z_comp_bed.front_right,
            config_key: "GlueZCompBedFR",
            hard_min: -0.2,
            hard_max: 0.2,
        },
        FloatCheck {
            name: "GlueZCompBedBL",
            val: ir.glue.z_comp_bed.back_left,
            config_key: "GlueZCompBedBL",
            hard_min: -0.2,
            hard_max: 0.2,
        },
        FloatCheck {
            name: "GlueZCompBedBR",
            val: ir.glue.z_comp_bed.back_right,
            config_key: "GlueZCompBedBR",
            hard_min: -0.2,
            hard_max: 0.2,
        },
        FloatCheck {
            name: "GlueZCompPatchFL",
            val: ir.glue.z_comp_patch.front_left,
            config_key: "GlueZCompPatchFL",
            hard_min: -0.1,
            hard_max: 0.1,
        },
        FloatCheck {
            name: "GlueZCompPatchFR",
            val: ir.glue.z_comp_patch.front_right,
            config_key: "GlueZCompPatchFR",
            hard_min: -0.1,
            hard_max: 0.1,
        },
        FloatCheck {
            name: "GlueZCompPatchBL",
            val: ir.glue.z_comp_patch.back_left,
            config_key: "GlueZCompPatchBL",
            hard_min: -0.1,
            hard_max: 0.1,
        },
        FloatCheck {
            name: "GlueZCompPatchBR",
            val: ir.glue.z_comp_patch.back_right,
            config_key: "GlueZCompPatchBR",
            hard_min: -0.1,
            hard_max: 0.1,
        },
        FloatCheck {
            name: "FanSpeed",
            val: ir.wiping.fan_speed,
            config_key: "FanSpeed",
            hard_min: 0.0,
            hard_max: 255.0,
        },
        FloatCheck {
            name: "SmallFeatureFactor",
            val: ir.wiping.small_feature_factor,
            config_key: "SmallFeatureFactor",
            hard_min: 0.0,
            hard_max: 2.0,
        },
        FloatCheck {
            name: "TowerExtrudeRatio",
            val: ir.wiping.tower_extrude_ratio,
            config_key: "TowerExtrudeRatio",
            hard_min: 0.1,
            hard_max: 3.0,
        },
        FloatCheck {
            name: "SheathBaseExpand",
            val: ir.sheath.base_expand,
            config_key: "SheathBaseExpand",
            hard_min: 0.0,
            hard_max: 20.0,
        },
        FloatCheck {
            name: "SheathWallWidth",
            val: ir.sheath.wall_width,
            config_key: "SheathWallWidth",
            hard_min: 0.2,
            hard_max: 3.0,
        },
        FloatCheck {
            name: "SheathEnableHeight",
            val: ir.sheath.enable_height,
            config_key: "SheathEnableHeight",
            hard_min: 0.0,
            hard_max: 300.0,
        },
        FloatCheck {
            name: "DiskStaggerAngle",
            val: ir.disk.stagger_angle,
            config_key: "DiskStaggerAngle",
            hard_min: 0.0,
            hard_max: 30.0,
        },
        FloatCheck {
            name: "DiskStaggerMaxAngle",
            val: ir.disk.stagger_max_angle,
            config_key: "DiskStaggerMaxAngle",
            hard_min: 10.0,
            hard_max: 90.0,
        },
        FloatCheck {
            name: "MaxSpeed",
            val: ir.toolhead.max_speed,
            config_key: "",
            hard_min: 0.0,
            hard_max: 200.0 * 60.0,
        },
        FloatCheck {
            name: "TowerLeaveWipeSpeed",
            val: ir.tower.leave_wipe_speed,
            config_key: "TowerLeaveWipeSpeed",
            hard_min: 5.0,
            hard_max: 200.0,
        },
        FloatCheck {
            name: "TowerSafeZOffset",
            val: ir.tower.safe_z_offset,
            config_key: "TowerSafeZOffset",
            hard_min: 0.3,
            hard_max: 5.0,
        },
        FloatCheck {
            name: "TowerTravelSpeed",
            val: ir.tower.travel_speed,
            config_key: "TowerTravelSpeed",
            hard_min: 50.0,
            hard_max: 500.0,
        },
        FloatCheck {
            name: "TowerSheathSpeed",
            val: ir.tower.sheath_speed,
            config_key: "TowerSheathSpeed",
            hard_min: 5.0,
            hard_max: 200.0,
        },
        FloatCheck {
            name: "TowerRibSpeedValue",
            val: ir.tower.rib_speed_value,
            config_key: "TowerRibSpeedValue",
            hard_min: 5.0,
            hard_max: 200.0,
        },
        FloatCheck {
            name: "RibExtraLength",
            val: ir.rib.extra_length,
            config_key: "RibExtraLength",
            hard_min: 0.0,
            hard_max: 300.0,
        },
        FloatCheck {
            name: "RibWidth",
            val: ir.rib.width,
            config_key: "RibWidth",
            hard_min: 0.0,
            hard_max: 300.0,
        },
        FloatCheck {
            name: "TowerFirstLayerFlow",
            val: ir.tower.first_layer_flow,
            config_key: "TowerFirstLayerFlow",
            hard_min: 0.5,
            hard_max: 2.0,
        },
    ];
    for c in &float_checks {
        if c.val == 0.0 {
            continue; // 零值=未设置，豁免
        }
        let (min_v, max_v) = match (registry, !c.config_key.is_empty()) {
            (Some(reg), true) => reg
                .lookup_range(c.config_key)
                .unwrap_or((c.hard_min, c.hard_max)),
            _ => (c.hard_min, c.hard_max),
        };
        if c.val < min_v || c.val > max_v {
            return Err(range_error(c.name, c.val, min_v, max_v));
        }
    }

    struct IntCheck {
        name: &'static str,
        val: i64,
        config_key: &'static str,
        hard_min: i64,
        hard_max: i64,
    }
    let int_checks = [
        IntCheck {
            name: "PrimeAdvanceLayers",
            val: ir.prime.advance_layers,
            config_key: "PrimeAdvanceLayers",
            hard_min: 1,
            hard_max: 5,
        },
        IntCheck {
            name: "GluePassCount",
            val: ir.glue.pass_count,
            config_key: "GluePassCount",
            hard_min: 1,
            hard_max: 10,
        },
        IntCheck {
            name: "GlueEdgeLines",
            val: ir.glue.edge_lines,
            config_key: "GlueEdgeLines",
            hard_min: 0,
            hard_max: 6,
        },
        IntCheck {
            name: "UserDryTime",
            val: ir.wiping.user_dry_time,
            config_key: "UserDryTime",
            hard_min: 0,
            hard_max: 30,
        },
        IntCheck {
            name: "SheathConvergeLayers",
            val: ir.sheath.converge_layers,
            config_key: "SheathConvergeLayers",
            hard_min: 1,
            hard_max: 200,
        },
    ];
    for c in &int_checks {
        if c.val == 0 {
            continue;
        }
        let (min_v, max_v) = match (registry, !c.config_key.is_empty()) {
            (Some(reg), true) => {
                let (a, b) = reg
                    .lookup_range(c.config_key)
                    .unwrap_or((c.hard_min as f64, c.hard_max as f64));
                (a as i64, b as i64)
            }
            _ => (c.hard_min, c.hard_max),
        };
        if c.val < min_v || c.val > max_v {
            return Err(range_error(
                c.name,
                c.val as f64,
                min_v as f64,
                max_v as f64,
            ));
        }
    }

    if ir.rib.bottom_fill_style != RIB_BOTTOM_FILL_GRID
        && ir.rib.bottom_fill_style != RIB_BOTTOM_FILL_SPIRAL
    {
        return Err(PostprocError::InvalidConfig {
            message: format!(
                "param RibBottomFillStyle value {:?} is not in allowed choices [grid, spiral]",
                ir.rib.bottom_fill_style
            ),
        });
    }
    Ok(())
}

/// preset.ParamRangeError 的消息格式逐字对照（E_CFG_INVALID_001）。
fn range_error(key: &str, value: f64, min_v: f64, max_v: f64) -> PostprocError {
    PostprocError::InvalidConfig {
        message: format!(
            "param {} value {} is out of range [{}, {}]",
            key,
            go_float_str(value),
            go_float_str(min_v),
            go_float_str(max_v)
        ),
    }
}

// ---- 纯 helpers（逐字对照 build.go 尾部） ----

pub(crate) fn split_gcode_lines(s: &str) -> Vec<String> {
    s.split('\n')
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect()
}

// `num_strip` 统一由 `crates/postprocess/src/ir/defaults.rs` 提供（见本文件顶部 use），
// postproc 的元数据扫描也调那一份。

fn clamp_float(v: f64, min: f64, max: f64) -> f64 {
    if v < min {
        return min;
    }
    if v > max {
        return max;
    }
    v
}

pub(crate) fn normalize_fast_tower_mode(v: &str) -> &str {
    if v.is_empty() { "fast" } else { v }
}

pub(crate) fn normalize_tower_style(v: &str) -> &str {
    match v {
        "slicer" => "slicer",
        _ => "cross",
    }
}

pub(crate) fn normalize_tower_custom_layer_height(v: &str) -> &str {
    match v {
        "min" | "max" | "auto" => v,
        _ => "auto",
    }
}

pub(crate) fn normalize_disk_stagger_mode(v: &str) -> &str {
    if v.is_empty() { "off" } else { v }
}

pub(crate) fn normalize_disk_stagger_swing_mode(v: &str) -> &str {
    if v.is_empty() { "spiral" } else { v }
}

pub(crate) fn normalize_ironing_keepout_mode(v: &str) -> &str {
    if v.is_empty() { "bbox" } else { v }
}

/// 注册表把「原版」写成 `original`（2026-10-20 从 `default` 改名）；IR 里的正统字面量
/// 仍是 `default` —— 后处理只认 `== "new"` 分新老路径，所以这里归一到 `default`，
/// 旧数据里写着 `default` 的一并认。
pub(crate) fn normalize_xy_calibration_mode(v: &str) -> &str {
    match v {
        "original" | "default" => "default",
        "new" => "new",
        _ => "default",
    }
}

/// 同 [`normalize_xy_calibration_mode`]：`original` / `default` 都是「原版」。
pub(crate) fn normalize_z_calibration_mode(v: &str) -> &str {
    match v {
        "original" | "default" => "default",
        "new" => "new",
        _ => "default",
    }
}

pub(crate) fn normalize_calibration_execution_mode(v: &str) -> &str {
    match v {
        "print_then_calibrate" | "direct_calibrate" => v,
        _ => "print_then_calibrate",
    }
}

pub(crate) fn tower_wipe_speed_float(v: Option<IntOrFloat>) -> Option<f64> {
    match v {
        Some(IntOrFloat::F64(f)) => Some(f),
        Some(IntOrFloat::I64(i)) => Some(i as f64),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TomlConfig;

    fn minimal_cfg() -> TomlConfig {
        TomlConfig::default()
    }

    /// 7.3：速度换算只发生在这里（speed_limit * 60）。
    #[test]
    fn max_speed_is_speed_limit_times_60() {
        let mut cfg = minimal_cfg();
        cfg.toolhead.speed_limit = 70.0;
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.toolhead.max_speed, 4200.0);
    }

    /// 7.4：splitGcodeLines —— 按 \n 切、去尾 \r、保留空行（尾串产生尾部空元素）。
    #[test]
    fn split_gcode_lines_semantics() {
        assert_eq!(
            split_gcode_lines("G92 E0\r\nG1 E-5\r\n"),
            vec!["G92 E0", "G1 E-5", ""]
        );
        assert_eq!(split_gcode_lines(""), vec![""]);
    }

    /// 7.5：零值→注册表默认（nil registry 走硬编码兜底，与既有口径 同分支）。
    #[test]
    fn zero_values_get_defaults() {
        let ir = build(&minimal_cfg(), None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.toolhead.prime_length, 100.0);
        assert!((ir.tower.safe_z_offset - 0.7).abs() < f64::EPSILON);
        assert_eq!(ir.tower.travel_speed, 300.0);
        assert_eq!(ir.tower.glue_layer_speed, 35.0);
        assert_eq!(ir.tower.sheath_speed, 40.0);
        assert_eq!(ir.tower.rib_speed_value, 40.0);
        assert!((ir.tower.first_layer_flow - 1.0).abs() < f64::EPSILON);
        assert!((ir.disk.stagger_angle - 5.0).abs() < f64::EPSILON);
        assert!((ir.disk.stagger_max_angle - 45.0).abs() < f64::EPSILON);
        // 这一项不参与零值兜底：0 就是「任何挤出都算超上限」，缺键才回落 7.9。
        assert_eq!(ir.ironing.e_sum_threshold, 0.0);
        assert!((ir.sheath.base_expand - 5.0).abs() < f64::EPSILON);
        assert!((ir.sheath.wall_width - 0.8).abs() < f64::EPSILON);
        assert_eq!(ir.glue.pass_count, 1);
        assert!(
            (ir.wiping.tower_extrude_ratio - 0.1).abs() < f64::EPSILON,
            "B 类零值兜底 clamp 0→0.1"
        );
        assert!(
            (ir.glue.z_lift_height - 5.0).abs() < f64::EPSILON,
            "B 类零值兜底 clamp 0→5"
        );
    }

    #[test]
    fn glue_edge_band_reaches_ir() {
        let cfg: TomlConfig = toml::from_str(
            "[wiping]\nglue_edge_lines = 3\nglue_edge_lift = 1.5\nglue_edge_skip_enabled = true\nglue_edge_skip_margin = 0.75\n",
        )
        .unwrap();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.glue.edge_lines, 3);
        assert!(
            (ir.glue.edge_lift - 2.0).abs() < f64::EPSILON,
            "旧预设没有新开关：有圈数就抬到中间抬升高度（默认 2.0），旧的 glue_edge_lift 不生效"
        );
        assert_eq!(ir.glue.edge_skip_enabled, Some(true));
        assert!((ir.glue.edge_skip_margin - 0.75).abs() < f64::EPSILON);
    }

    /// 新参数组：开关是唯一判据（关 = 不抬），高度可独立调整（缺键取 2.0），免抬随组开关生效。
    #[test]
    fn glue_edge_group_switch_and_height_drive_edge_lift() {
        let cfg: TomlConfig = toml::from_str(
            "[wiping]\nglue_edge_enabled = true\nglue_edge_lift_height = 1.5\nglue_edge_lines = 2\nglue_edge_skip_margin = 0.5\n",
        )
        .unwrap();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.glue.edge_lines, 2);
        assert!((ir.glue.edge_lift - 1.5).abs() < f64::EPSILON);
        assert_eq!(ir.glue.edge_skip_enabled, Some(true));
        assert!((ir.glue.edge_skip_margin - 0.5).abs() < f64::EPSILON);

        let default_height: TomlConfig =
            toml::from_str("[wiping]\nglue_edge_enabled = true\nglue_edge_lines = 2\n").unwrap();
        let ir = build(&default_height, None, CalibrationExecMode::Fallback).unwrap();
        assert!(
            (ir.glue.edge_lift - 2.0).abs() < f64::EPSILON,
            "高度缺键取注册表默认 2.0"
        );

        let off: TomlConfig = toml::from_str(
            "[wiping]\nglue_edge_enabled = false\nglue_edge_lift_height = 1.5\nglue_edge_lines = 2\n",
        )
        .unwrap();
        let ir = build(&off, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.glue.edge_lines, 2, "关开关不改写圈数配置值");
        assert!(ir.glue.edge_lift.abs() < f64::EPSILON, "关闭后不抬边缘");
        assert_eq!(ir.glue.edge_skip_enabled, Some(false));
    }

    /// 老预设没写开关 ⇒ `None`，由 pass1 用旧设置推导；显式 false 不能被当成缺字段。
    #[test]
    fn glue_edge_skip_switch_distinguishes_absent_from_false() {
        let old: TomlConfig = toml::from_str("[wiping]\nglue_edge_skip_margin = 0.5\n").unwrap();
        assert_eq!(
            build(&old, None, CalibrationExecMode::Fallback)
                .unwrap()
                .glue
                .edge_skip_enabled,
            None
        );
        let off: TomlConfig = toml::from_str(
            "[wiping]\nglue_edge_skip_enabled = false\nglue_edge_skip_margin = 0.5\n",
        )
        .unwrap();
        assert_eq!(
            build(&off, None, CalibrationExecMode::Fallback)
                .unwrap()
                .glue
                .edge_skip_enabled,
            Some(false)
        );
    }

    /// 组等待开关：新预设走显式开关；旧预设没有开关时按旧 mode 推导。
    #[test]
    fn group_wait_switch_replaces_legacy_mode() {
        let wait_of = |text: &str| {
            let cfg: TomlConfig = toml::from_str(text).unwrap();
            build(&cfg, None, CalibrationExecMode::Fallback)
                .unwrap()
                .glue
                .group_wait_mode
        };
        assert_eq!(wait_of("[wiping]\nglue_group_wait_mode = \"on\"\n"), "on");
        assert_eq!(
            wait_of("[wiping]\nglue_group_wait_mode = \"auto\"\n"),
            "auto"
        );
        assert_eq!(wait_of("[wiping]\nglue_group_wait_mode = \"off\"\n"), "off");
        assert_eq!(
            wait_of("[wiping]\nglue_group_wait_enabled = false\nglue_group_wait_mode = \"on\"\n"),
            "off",
            "新开关显式关闭时不许被旧档拉起"
        );
        assert_eq!(
            wait_of("[wiping]\nglue_group_wait_enabled = true\n"),
            "on",
            "开关开、按组长范围关 ⇒ 所有组固定秒数"
        );
        assert_eq!(
            wait_of(
                "[wiping]\nglue_group_wait_enabled = true\nglue_group_wait_by_length_enabled = true\n"
            ),
            "auto"
        );
    }

    /// 涂胶后等待方式：`glue_group_wait_style` 三选一 + 各方式自己的秒数字段；旧键仍按旧口径推导。
    #[test]
    fn group_wait_style_drives_fields_and_legacy_still_maps() {
        let glue_of = |text: &str| {
            let cfg: TomlConfig = toml::from_str(text).unwrap();
            build(&cfg, None, CalibrationExecMode::Fallback)
                .unwrap()
                .glue
        };

        // 固定：只用固定秒数
        let fixed = glue_of(
            "[wiping]\nglue_group_wait_enabled = true\nglue_group_wait_style = \"fixed\"\nglue_group_wait_seconds = 2.5\n",
        );
        assert_eq!(fixed.group_wait_mode, "on");
        assert!((fixed.group_wait_seconds - 2.5).abs() < f64::EPSILON);

        // 两档：短组 / 长组秒数分别进门
        let two = glue_of(
            "[wiping]\nglue_group_wait_enabled = true\nglue_group_wait_style = \"threshold\"\nglue_group_wait_seconds = 2\nglue_group_wait_short_seconds = 0\nglue_group_wait_long_seconds = 5\nglue_group_wait_threshold = 120\n",
        );
        assert_eq!(two.group_wait_mode, "auto");
        assert_eq!(two.group_wait_by_length_mode, "threshold");
        assert!((two.group_wait_seconds - 0.0).abs() < f64::EPSILON);
        assert!((two.group_wait_long_seconds - 5.0).abs() < f64::EPSILON);
        assert!((two.group_wait_threshold - 120.0).abs() < f64::EPSILON);

        // 线性：最小 / 最大秒数分别进门
        let linear = glue_of(
            "[wiping]\nglue_group_wait_enabled = true\nglue_group_wait_style = \"linear\"\nglue_group_wait_seconds = 2\nglue_group_wait_long_seconds = 5\nglue_group_wait_min_seconds = 0\nglue_group_wait_max_seconds = 6\nglue_group_wait_linear_end = 250\n",
        );
        assert_eq!(linear.group_wait_mode, "auto");
        assert_eq!(linear.group_wait_by_length_mode, "linear");
        assert!((linear.group_wait_seconds - 0.0).abs() < f64::EPSILON);
        assert!((linear.group_wait_long_seconds - 6.0).abs() < f64::EPSILON);

        // 旧预设没有方式与新数值字段：按旧开关组合推导；短 / 最小回落旧固定秒数，长 / 最大回落旧最长秒数
        let legacy = glue_of(
            "[wiping]\nglue_group_wait_enabled = true\nglue_group_wait_by_length_enabled = true\nglue_group_wait_by_length_mode = \"linear\"\nglue_group_wait_seconds = 2\nglue_group_wait_long_seconds = 5\n",
        );
        assert_eq!(legacy.group_wait_mode, "auto");
        assert_eq!(legacy.group_wait_by_length_mode, "linear");
        assert!((legacy.group_wait_seconds - 2.0).abs() < f64::EPSILON);
        assert!((legacy.group_wait_long_seconds - 5.0).abs() < f64::EPSILON);
    }

    /// 旧口径开着（10%）而新键没写：按默认条数接过来，不许把人家正开着的功能悄悄关掉。
    #[test]
    fn retired_percent_carries_over_to_default_lines() {
        let cfg: TomlConfig =
            toml::from_str("[wiping]\nglue_edge_percent = 10\nglue_edge_lift = 0.5\n").unwrap();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.glue.edge_lines, DEFAULT_EDGE_LINES);
        assert!(
            (ir.glue.edge_lift - 2.0).abs() < f64::EPSILON,
            "旧预设有圈数就抬到中间抬升高度（旧的 glue_edge_lift 不再生效）"
        );
    }

    /// 两个都是 0（出厂那 9 份预设就是这样）：关。
    #[test]
    fn both_edge_keys_zero_stays_off() {
        let cfg: TomlConfig =
            toml::from_str("[wiping]\nglue_edge_percent = 0\nglue_edge_lift = 0\n").unwrap();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.glue.edge_lines, 0);
    }

    /// 老预设文件里还带着已退役的 `glue_inset`：读得进来、**不再影响任何 IR 值**。
    #[test]
    fn retired_glue_inset_is_accepted_but_ignored() {
        let cfg: TomlConfig = toml::from_str("[wiping]\nglue_inset = 5\n").unwrap();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.glue.edge_lines, 0);
        assert!((ir.glue.edge_lift).abs() < f64::EPSILON);
    }

    /// 缺键回落注册表默认值，填 0 就是 0：两者不许再被同一段兜底揉在一起。
    #[test]
    fn e_sum_limit_distinguishes_missing_from_zero() {
        let missing: TomlConfig = toml::from_str("[toolhead]\n[wiping]\n\n").unwrap();
        assert!((missing.wiping.ironing_e_sum_limit - 7.9).abs() < f64::EPSILON);

        let zero: TomlConfig = toml::from_str("[wiping]\nironing_e_sum_limit = 0\n").unwrap();
        assert_eq!(zero.wiping.ironing_e_sum_limit, 0.0);
    }

    /// tower_wipe_speed 兼容迁移（int/float 双形态 → SheathSpeed/RibSpeedValue/RibMode）。
    #[test]
    fn tower_wipe_speed_migrates() {
        let mut cfg = minimal_cfg();
        cfg.wiping.tower_wipe_speed = Some(IntOrFloat::I64(40));
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.tower.sheath_speed, 40.0);
        assert_eq!(ir.tower.rib_speed_value, 40.0);
        assert_eq!(ir.tower.rib_speed_mode, "custom");
    }

    /// MKP_retract 派生链：TOML 0 + mount G1 E-5 → -5、ownership=true、
    /// unmount 正向 E 5.5 覆盖 extrude；TOML 2 → -2、ownership=false、extrude=2.5。
    #[test]
    fn mkp_retract_derivation_chain() {
        let mut cfg = minimal_cfg();
        cfg.toolhead.custom_mount_gcode = "G92 E0\nG1 E-5 F1800".into();
        cfg.toolhead.custom_unmount_gcode = "G92 E0\nG1 E5.5 F1000".into();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.toolhead.mkp_retract, -5.0);
        assert!(ir.gcode.custom_gcode_e_ownership);
        assert_eq!(ir.gcode.mkp_extrude, 5.5);
        assert_eq!(ir.gcode.refill_extrude_command, "G1 E5.5 F1000");

        let mut cfg2 = minimal_cfg();
        cfg2.toolhead.mkp_retract = 2.0;
        cfg2.toolhead.custom_unmount_gcode = "G1 E9 F1000".into();
        let ir2 = build(&cfg2, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir2.toolhead.mkp_retract, -2.0, "正值符号归一化");
        assert!(!ir2.gcode.custom_gcode_e_ownership);
        assert_eq!(
            ir2.gcode.mkp_extrude, 2.5,
            "|−2|+0.5，system ownership 不被覆盖"
        );
    }

    /// 7.7：exec_mode 三值——显式覆盖与空值回退 TOML。
    #[test]
    fn exec_mode_three_values() {
        let mut cfg = minimal_cfg();
        cfg.wiping.calibration_execution_mode = "direct_calibrate".into();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.safety.calibration_execution_mode, "direct_calibrate");
        let ir = build(&cfg, None, CalibrationExecMode::PrintThenCalibrate).unwrap();
        assert_eq!(ir.safety.calibration_execution_mode, "print_then_calibrate");

        let mut cfg2 = minimal_cfg();
        cfg2.wiping.calibration_execution_mode = "garbage".into();
        let ir2 = build(&cfg2, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(
            ir2.safety.calibration_execution_mode, "print_then_calibrate",
            "非法值归一化"
        );
    }

    /// 弃用检查：outer_structure="sheath"（弃用选项）→ E_CFG_INVALID_001。
    /// 注意 registry=None 时检查整体跳过（Go nil registry 同）——必须传注册表。
    #[test]
    fn deprecated_choice_fails_loudly() {
        let reg = crate::load_param_registry();
        let mut cfg = minimal_cfg();
        cfg.wiping.outer_structure = "sheath".into();
        let err = build(&cfg, Some(&reg), CalibrationExecMode::Fallback).unwrap_err();
        assert!(matches!(err, PostprocError::InvalidConfig { .. }));
        assert!(err.to_string().contains("已弃用"));
    }

    /// 范围校验 fail fast：fan_speed 300 越界 → E_CFG_INVALID_001，零值豁免。
    #[test]
    fn range_validation_fails_fast() {
        let mut cfg = minimal_cfg();
        cfg.wiping.fan_speed = 300.0;
        let err = build(&cfg, None, CalibrationExecMode::Fallback).unwrap_err();
        assert!(err.to_string().contains("out of range"), "实际: {err}");
        // 零值豁免（0=未设置）
        cfg.wiping.fan_speed = 0.0;
        assert!(build(&cfg, None, CalibrationExecMode::Fallback).is_ok());
    }

    /// 覆盖率阈值 0~1 → 0~100 的兼容放大。
    #[test]
    fn coverage_threshold_scales_0_1_to_0_100() {
        let mut cfg = minimal_cfg();
        cfg.wiping.ironing_coverage_threshold = 0.5;
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert!((ir.ironing.coverage_threshold - 50.0).abs() < f64::EPSILON);
        cfg.wiping.ironing_coverage_threshold = 55.0; // >1 不放大
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert!((ir.ironing.coverage_threshold - 55.0).abs() < f64::EPSILON);
    }

    /// 冻结的 IR 判据预设在**嵌入注册表**分支下 build 也必须成功（弃用/范围不误伤）。
    ///
    /// 2026-11-12：输入从 `fixtures/ir/presets/` 取，那是与 `ir/build9/*.json`
    /// 一对一冻结的资产；`generate::fixtures_dir()` 是工作台产物的对照基线，
    /// 会随版本 id 改名而增删，不该拿来当这条判据的输入。
    /// 名单改成遍历目录：新增预设自动进入覆盖面，删掉一份也不会悄悄少测。
    #[test]
    fn nine_presets_build_with_embedded_registry() {
        let reg = crate::load_param_registry();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../postprocess/tests/fixtures/ir/presets");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir)
            .expect("IR 判据预设目录应存在")
            .flatten()
        {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let file = crate::read_preset(&path).unwrap();
            build(&file.config, Some(&reg), CalibrationExecMode::Fallback)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            seen += 1;
        }
        assert!(seen >= 9, "反空转：IR 判据预设被读漏了，实测 {seen} 份");
    }

    #[test]
    fn tower_style_and_wipe_switch_map_to_ir() {
        let mut cfg = minimal_cfg();
        cfg.wiping.tower_wipe_enabled = true;
        cfg.wiping.tower_speed_ramp = true;
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.tower.tower_style, "cross");
        assert!(!ir.tower.cross_random_start);
        assert!(!ir.tower.tower_wipe_disabled);
        assert!(ir.tower.tower_speed_ramp);

        cfg.wiping.tower_style = "slicer".into();
        cfg.wiping.tower_cross_random_start = true;
        cfg.wiping.tower_wipe_enabled = false;
        cfg.wiping.tower_speed_ramp = false;
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.tower.tower_style, "slicer");
        assert!(ir.tower.cross_random_start);
        assert!(ir.tower.tower_wipe_disabled);
        assert!(!ir.tower.tower_speed_ramp);

        cfg.wiping.tower_style = "bogus".into();
        let ir = build(&cfg, None, CalibrationExecMode::Fallback).unwrap();
        assert_eq!(ir.tower.tower_style, "cross");
    }

    /// NumStrip：孤立 -/. 不算、多数字提取按序。
    #[test]
    fn num_strip_semantics() {
        assert_eq!(num_strip("G1 E-5 F1800"), vec![1.0, -5.0, 1800.0]);
        // "E.5" 的点在缓冲空时被丢弃（Go：'.' 需 bufLen>0）→ 提取到 5
        assert_eq!(num_strip("G1 E.5 F1.2.3"), vec![1.0, 5.0, 1.2, 3.0]);
        assert!(num_strip("- . -").is_empty());
    }
}
