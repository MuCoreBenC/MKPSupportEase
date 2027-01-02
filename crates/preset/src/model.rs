//! serde 读面 —— 键名与 `dto/config.go` 的 toml 标签逐字一致。
//!
//! `deny_unknown_fields`：真实预设里出现结构体没有的键 = 解析失败。
//! 这把 tasks.md 6.1 的「键名逐字对照」从人工核对变成机械判据。

use serde::{Deserialize, Serialize};

/// `tower_wipe_speed` 的 Go 类型是 `any`（弃用字段，int 或 float 都要接受，
/// 迁移逻辑在 ir/build.go:976-992，Rust 侧由 Task 7 处理）。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum IntOrFloat {
    I64(i64),
    F64(f64),
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolheadConfig {
    pub speed_limit: f64,
    /*
     * 笔尖偏移三轴：**三个独立字段**（2026-10-02 从内联表 `offset = { x, y, z }` 拆出来）。
     *
     * 旧形状要在客户端侧养一套"多条参数共享一个 tomlKey、再靠 jsonKey 区分子字段"的机制 ——
     * 而真实语义就是三个独立参数，那套机制等于为一份历史文件在**新项目**里留兼容层。
     * 现在没有存量用户、文件全部自动生成，所以直接定成一项一字段：
     * 参数 key `toolhead.offset.x` ↔ TOML `offset_x`，一一对应，没有中间层。
     */
    #[serde(default)]
    pub offset_x: f64,
    #[serde(default)]
    pub offset_y: f64,
    #[serde(default)]
    pub offset_z: f64,
    /// 大小写混排键名（不是 snake_case），逐字对照 dto 标签。
    #[serde(rename = "MKP_retract", default)]
    pub mkp_retract: f64,
    /// 收笔时回填的挤出量。`0` = 按 `|回抽| + 0.5` 自动，非 0 = 用它（联动关闭）。
    #[serde(rename = "MKP_extrude", default)]
    pub mkp_extrude: f64,
    /// 回抽那一笔的进给速度（mm/s）。`0` = 没配，用内核默认 25。
    #[serde(rename = "MKP_retract_speed", default)]
    pub mkp_retract_speed: f64,
    /// 回填那一笔的进给速度（mm/s）。`0` = 没配，用内核默认 25。
    #[serde(rename = "MKP_extrude_speed", default)]
    pub mkp_extrude_speed: f64,
    /// 回抽插在换笔的哪一刻：`model` / `wait` / `after_dock`。认不出就报错，不兜底。
    #[serde(rename = "MKP_retract_at", default)]
    pub mkp_retract_at: String,
    /// 回填量分摊到塔上的擦料移动里（一次挤完 vs 分摊）。
    #[serde(rename = "MKP_extrude_spread", default)]
    pub mkp_extrude_spread: bool,
    #[serde(default)]
    pub custom_mount_gcode: String,
    #[serde(default)]
    pub custom_unmount_gcode: String,
    /// 落笔的等待位 X（落笔骨架里的 `{wait}`）。
    #[serde(default)]
    pub pen_mount_wait_x: f64,
    /// 落笔的等待位 Y（骨架里的 `{wait_y}`）。A 系列不用，留 0。
    #[serde(default)]
    pub pen_mount_wait_y: f64,
    /// 落笔位 X（落笔骨架里的 `{target}`）。
    #[serde(default)]
    pub pen_mount_x: f64,
    /// 落笔动作行的速度（`{speed}`，mm/min）。
    #[serde(default)]
    pub pen_mount_speed: f64,
    /// 收笔的等待位 X（收笔骨架里的 `{wait}`）。
    #[serde(default)]
    pub pen_unmount_wait_x: f64,
    /// 收笔的等待位 Y（`{wait_y}`）。A 系列不用，留 0。
    #[serde(default)]
    pub pen_unmount_wait_y: f64,
    /// 收笔位 X（收笔骨架里的 `{target}`）。
    #[serde(default)]
    pub pen_unmount_x: f64,
    /// 收笔动作行的速度（`{speed}`，mm/min）。
    #[serde(default)]
    pub pen_unmount_speed: f64,
    #[serde(default)]
    pub first_pen_revitalization_flag: bool,
    #[serde(default)]
    pub l803_leak_prevent_flag: bool,
    /// **已退役**：旧“涂胶高度微调/额外下压”。保留只为老预设能读入，不再参与高度计算或写出。
    #[serde(default)]
    pub glue_z_offset: f64,
    #[serde(default)]
    pub prime_length: f64,
    /*
     * 兼容夹具探针（A–G）。夹具第 2 批起会写这些键，客户端必须**真能解析**它们，
     * 否则 `[compat_probe]` 段会被 `deny_unknown_fields` 拒掉（旧夹具的毛病）。
     * 放在 `[toolhead]` 段里，与 manifest 的 `toolhead.compatProbeX` 一致。
     */
    #[serde(rename = "compatProbeA")]
    pub compat_probe_a: Option<f64>,
    #[serde(rename = "compatProbeB")]
    pub compat_probe_b: Option<bool>,
    #[serde(rename = "compatProbeC")]
    pub compat_probe_c: Option<String>,
    #[serde(rename = "compatProbeD")]
    pub compat_probe_d: Option<f64>,
    #[serde(rename = "compatProbeE")]
    pub compat_probe_e: Option<f64>,
    #[serde(rename = "compatProbeF")]
    pub compat_probe_f: Option<bool>,
    #[serde(rename = "compatProbeG")]
    pub compat_probe_g: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WipingConfig {
    pub have_wiping_components: String,
    pub wiper_x: f64,
    pub wiper_y: f64,
    pub wipetower_speed: f64,
    pub nozzle_cooling_flag: bool,
    /// 保留字段：旧预设可能带这一格；已并入「涂胶后等待」，不再参与计算或写出。
    #[serde(default)]
    pub user_dry_time: i64,
    pub support_extrusion_multiplier: f64,
    #[serde(default)]
    pub tower_extrude_ratio: f64,
    pub interface_ironing_flag: bool,
    #[serde(default)]
    pub fan_speed: f64,
    #[serde(default)]
    pub small_feature_factor: f64,
    #[serde(default)]
    pub sheath_base_expand: f64,
    #[serde(default)]
    pub sheath_wall_width: f64,
    #[serde(default)]
    pub sheath_enable_height: f64,
    #[serde(default)]
    pub sheath_converge_layers: i64,
    /// 单块熨烫的挤出上限：超过就移除这块熨烫（自动模式）。`0` = 任何挤出都算超过。
    /// 缺键时取注册表默认值（7.9）；填 0 就按 0 判，不再兜回默认值。
    #[serde(
        default = "default_ironing_e_sum_limit",
        alias = "ironing_e_sum_threshold"
    )]
    pub ironing_e_sum_limit: f64,
    #[serde(default)]
    pub ironing_mode: String,
    #[serde(default)]
    pub use_ironing_path: bool,
    #[serde(default)]
    pub ironing_coverage_threshold: f64,
    #[serde(default, alias = "ironing_suppress_expand")]
    pub ironing_keepout: f64,
    #[serde(default, alias = "ironing_suppress_expand_mode")]
    pub ironing_keepout_mode: String,
    /// 边缘抬笔：启用（`None` = 旧预设没有这一格，由旧键推导，见 `build`）。
    ///
    /// 新预设由它统一门控边缘抬笔与支撑免抬；关闭时不抬边缘。
    #[serde(default)]
    pub glue_edge_enabled: Option<bool>,
    /// 边缘抬笔：高度（mm，比涂胶高度高多少），仅在边缘抬笔启用时生效。
    ///
    /// `None` = 缺键取注册表默认（2.0）；旧预设没有这一格时沿用中间抬升高度。
    #[serde(default)]
    pub glue_edge_lift_height: Option<f64>,
    /// **边缘带**：这张涂胶面里最靠外的几圈涂胶线。`0` = 不抬。
    ///
    /// 带宽 = 圈数 × 这一层实测的线距，最多半张面 —— 见 `postproc::pass1::edge_band`。
    /// 换喷嘴 / 稀疏比就是换预设，各自给圈数。
    #[serde(default)]
    pub glue_edge_lines: i64,
    /// **已退役**：旧口径「占涂胶面短边的百分比」。
    ///
    /// 保留这一格只为**老预设文件读得进来**（`glue_edge_percent = 10` 不会变成未知键报错），
    /// 它的值不再参与任何计算，也不会被写出。
    #[serde(default)]
    pub glue_edge_percent: f64,
    /// **已退役**：旧边缘抬高高度（mm）。保留只为老预设能读入，不再参与高度计算或写出；
    /// 现行高度用 `glue_edge_lift_height`（旧预设缺该键时沿用中间抬升高度）。
    #[serde(default)]
    pub glue_edge_lift: f64,
    /// 旧版边缘带支撑免抬开关：新预设不再写出这一格，只在读旧预设时参与兼容推导。
    #[serde(default)]
    pub glue_edge_skip_enabled: Option<bool>,
    /// 边缘抬笔：最小余量（mm）。边缘抬笔启用时生效；`0` = 全部不抬，是合法值。
    #[serde(default)]
    pub glue_edge_skip_margin: f64,
    /// 仅在模型接触区域涂胶。开启后以支撑面层向上第一个有材料的层逐点判定：模型→涂，支撑叠支撑或无材料→不涂。
    #[serde(default)]
    pub glue_contact_region_only: bool,
    /// **已退役**（2026-11-16）：旧的「涂胶面四周向内收 mm」。
    ///
    /// 保留这一格只为**老预设文件读得进来**（`glue_inset = …` 不会变成未知键报错），
    /// 它的值不再参与任何计算，也不会被写出。
    #[serde(default)]
    pub glue_inset: f64,
    /// **已退役**：旧「润笔总开关」。保留只为读旧预设推导 `prime_mode`，不再写出。
    #[serde(default)]
    pub prime_enabled: bool,
    /// **已退役**：旧「触发间隔层数」。保留只为读旧预设，不再参与计算或写出。
    #[serde(default)]
    pub prime_trigger_layers: i64,
    /// 润笔方式：`off` / `repeat` / `tower`。空串按旧 `prime_enabled` 推导。
    #[serde(default)]
    pub prime_mode: String,
    /// 润笔触发间隔高度（mm）；0 时由 `build.rs` 回落到注册表默认。
    #[serde(default)]
    pub prime_trigger_height: f64,
    /// 塔上润笔提前层数（1~5）；0 时由 `build.rs` 回落到注册表默认。
    #[serde(default)]
    pub prime_advance_layers: i64,
    #[serde(default)]
    pub disk_stagger_mode: String,
    #[serde(default)]
    pub disk_stagger_angle: f64,
    #[serde(default)]
    pub disk_stagger_max_angle: f64,
    #[serde(default)]
    pub disk_stagger_swing_mode: String,
    #[serde(default)]
    pub glue_pass_count: i64,
    /// 涂胶段分组模式（`global` / `kernel`）；空串按 `global`。
    #[serde(default)]
    pub glue_group_mode: String,
    /// 全局聚类的 bbox 间隙阈值（mm）；`0` 取注册表默认 1.0。
    #[serde(default)]
    pub glue_group_gap: f64,
    /// 组速度模式：`off` / `threshold` / `linear`；空串按 `off`。
    #[serde(default)]
    pub glue_group_speed_mode: String,
    /// 组速度的两档阈值与线性起点（mm）；`0` 取注册表默认。
    #[serde(default)]
    pub glue_group_speed_threshold: f64,
    /// 线性满速长度（mm）；`0` 取注册表默认。
    #[serde(default)]
    pub glue_group_speed_linear_end: f64,
    /// 长组速度（mm/s）；`0` 取注册表默认。
    #[serde(default)]
    pub glue_group_speed_long: f64,
    /// 旧的组末等待档位：保留只为旧预设能读入；新预设用显式开关。
    #[serde(default)]
    pub glue_group_wait_mode: String,
    /// 涂胶后等待总开关。缺字段（None）时按旧 `glue_group_wait_mode` 推导。
    #[serde(default)]
    pub glue_group_wait_enabled: Option<bool>,
    /// 固定秒数；旧预设按组长范围时也作为短组 / 最小秒数的回落值。
    #[serde(default)]
    pub glue_group_wait_seconds: f64,
    /// 按组长范围：开关（旧预设兼容；新预设用 `glue_group_wait_style`）。
    /// 缺字段（None）时按旧 `glue_group_wait_mode == "auto"` 推导。
    #[serde(default)]
    pub glue_group_wait_by_length_enabled: Option<bool>,
    /// 按组长范围时的算法：`threshold` / `linear`（旧预设兼容）；空串按 `threshold`。
    #[serde(default)]
    pub glue_group_wait_by_length_mode: String,
    /// 等待阈值与线性起点（mm）；`0` 取注册表默认。
    #[serde(default)]
    pub glue_group_wait_threshold: f64,
    /// 线性满等待长度（mm）；`0` 取注册表默认。
    #[serde(default)]
    pub glue_group_wait_linear_end: f64,
    /// 两档方式的长组秒数；旧预设在两档 / 线性方式下也作为长 / 最大秒数的回落值。
    #[serde(default)]
    pub glue_group_wait_long_seconds: f64,
    /// 涂胶后等待方式：`fixed` / `threshold` / `linear`；空串 = 旧预设，按旧开关组合推导。
    #[serde(default)]
    pub glue_group_wait_style: String,
    /// 两档方式的短组秒数（s）。缺字段（None）时回落 `glue_group_wait_seconds`。
    #[serde(default)]
    pub glue_group_wait_short_seconds: Option<f64>,
    /// 线性方式的最小秒数（s）。缺字段（None）时回落 `glue_group_wait_seconds`。
    #[serde(default)]
    pub glue_group_wait_min_seconds: Option<f64>,
    /// 线性方式的最大秒数（s）。缺字段（None）时回落 `glue_group_wait_long_seconds`。
    #[serde(default)]
    pub glue_group_wait_max_seconds: Option<f64>,
    /// 小面积涂胶段低位停留秒数（0 = 关）。
    #[serde(default)]
    pub glue_small_area_dwell_seconds: f64,
    /// 小面积段低位长度上限（mm，0 回落默认 2.0）。
    #[serde(default)]
    pub glue_small_area_dwell_max_length: f64,
    #[serde(default)]
    pub min_hop_distance: f64,
    #[serde(default)]
    pub prime_min_path_length: f64,
    #[serde(default)]
    pub prime_per_model: bool,
    #[serde(default)]
    pub prime_every_layer: bool,
    #[serde(default)]
    pub glue_z_lift_height: f64,
    #[serde(default)]
    pub glue_z_lift_height_first_layers: f64,
    #[serde(default)]
    pub glue_inter_model_lift_height: f64,
    /// 离开支撑面向上的抬起速度（mm/s）；0 回落默认 70。
    #[serde(default)]
    pub glue_z_lift_speed: f64,
    /// 下降到支撑面的 Z 速度（mm/s）；0 回落默认 50。
    #[serde(default)]
    pub glue_z_descend_speed: f64,
    /* ---- 预涂胶（旧预设兼容字段）---- */
    /// 保留字段：旧预设的预涂胶速度档；设置页已接管走笔速度。
    #[serde(default)]
    pub bed_glue_speed_mode: String,
    /// 保留字段：旧预设的预涂胶自定义速度。
    #[serde(default)]
    pub bed_glue_speed: f64,
    /// 保留字段：旧预设的段间横移速度档。
    #[serde(default)]
    pub glue_travel_speed_mode: String,
    /// 保留字段：旧预设的段间横移自定义速度。
    #[serde(default)]
    pub glue_travel_speed: f64,
    /// 保留字段：旧预设的预涂胶预热温度；设置页已接管。
    #[serde(default)]
    pub bed_glue_preheat_temp: f64,
    /// 保留字段：旧预设的预涂胶后等待时间；设置页已接管。
    #[serde(default)]
    pub bed_glue_wait_seconds: f64,
    /// **已退役**：旧预留的塔上擦笔模式。保留只为读旧预设，不再写出也不参与计算。
    #[serde(default)]
    pub tower_pen_wipe_mode: String,
    /// **已退役**：旧预留的塔上擦笔间隔。保留只为读旧预设，不再写出也不参与计算。
    #[serde(default)]
    pub tower_pen_wipe_interval: i64,
    /// 换笔脱层（z-hop）高度；0 时由 `build.rs` 回落到注册表默认 1.0。
    #[serde(default)]
    pub swap_hop_height: f64,
    #[serde(default)]
    pub outer_structure: String,
    #[serde(default)]
    pub rib_extra_length: f64,
    #[serde(default)]
    pub rib_width: f64,
    #[serde(default)]
    pub rib_fillet_wall: bool,
    #[serde(default)]
    pub disable_front_cover_alarm: bool,
    /// 键名 `disable_3rd_layer_clog_detect` 以数字开头段，逐字对照。
    #[serde(rename = "disable_3rd_layer_clog_detect", default)]
    pub disable_3rd_layer_clog_detect: bool,
    #[serde(default)]
    pub disable_timelapse: bool,
    #[serde(default)]
    pub xy_calibration_mode: String,
    #[serde(default)]
    pub z_calibration_mode: String,
    #[serde(default)]
    pub calibration_execution_mode: String,
    #[serde(default)]
    pub min_support_interface_enabled: bool,
    #[serde(default)]
    pub glue_sparse_ratio: f64,
    #[serde(rename = "glue_z_compensation_enabled", default)]
    pub glue_z_comp_enabled: bool,
    #[serde(rename = "glue_z_compensation_mode", default)]
    pub glue_z_comp_mode: String,
    #[serde(rename = "glue_z_compensation_bed_fl", default)]
    pub glue_z_comp_bed_fl: f64,
    #[serde(rename = "glue_z_compensation_bed_fr", default)]
    pub glue_z_comp_bed_fr: f64,
    #[serde(rename = "glue_z_compensation_bed_bl", default)]
    pub glue_z_comp_bed_bl: f64,
    #[serde(rename = "glue_z_compensation_bed_br", default)]
    pub glue_z_comp_bed_br: f64,
    #[serde(rename = "glue_z_compensation_patch_fl", default)]
    pub glue_z_comp_patch_fl: f64,
    #[serde(rename = "glue_z_compensation_patch_fr", default)]
    pub glue_z_comp_patch_fr: f64,
    #[serde(rename = "glue_z_compensation_patch_bl", default)]
    pub glue_z_comp_patch_bl: f64,
    #[serde(rename = "glue_z_compensation_patch_br", default)]
    pub glue_z_comp_patch_br: f64,
    #[serde(default)]
    pub fast_tower_mode: String,
    /// 擦料塔塔片样式（`cross` / `slicer`）。缺键按 `cross`。
    #[serde(default = "default_tower_style")]
    pub tower_style: String,
    /// 十字塔每层随机起点。缺键默认关。
    #[serde(default)]
    pub tower_cross_random_start: bool,
    /// 十字塔回塔后的塔上擦嘴开关。缺键默认开。
    #[serde(default = "default_true")]
    pub tower_wipe_enabled: bool,
    /// 切片器式塔换笔密打块提速开关（BBS WipeSpeedMap）。缺键默认开。
    #[serde(default = "default_true")]
    pub tower_speed_ramp: bool,
    #[serde(default)]
    pub tower_glue_layer_speed: f64,
    #[serde(default)]
    pub tower_wipe_speed: Option<IntOrFloat>,
    #[serde(default)]
    pub tower_sheath_speed: f64,
    #[serde(default)]
    pub tower_rib_speed: String,
    #[serde(default)]
    pub tower_rib_speed_value: f64,
    #[serde(default)]
    pub tower_custom_layer_height: String,
    /// 塔片层高逐级过渡。**缺这一行（老预设）= 开** —— 它在注册表里的默认值就是
    /// 打开，参数页也是这么显示的；预设没写就只能按默认读，两处才说同一句话。
    #[serde(default = "default_tower_smooth_transition")]
    pub tower_smooth_transition: bool,
    /// 擦料塔无稀疏层（实验性）。缺这一行（老预设）= 关。
    #[serde(default)]
    pub tower_no_sparse_layers: bool,
    /// 无稀疏层挪塔时模型四周的统一安全余量（mm）。缺键默认 5.0。
    #[serde(default = "default_tower_no_sparse_clearance_margin")]
    pub tower_no_sparse_clearance_margin: f64,
    /// 无稀疏层离塔落点优化（实验性）。缺这一行（老预设）= 关。
    #[serde(default)]
    pub tower_no_sparse_support_purge: bool,
    /// 无稀疏层离塔落点：是否在离塔层下方叠小阳台。缺键默认开。
    #[serde(default = "default_true")]
    pub tower_no_sparse_support_balcony: bool,
    /// 小阳台向下叠的层数（2~5）。缺键默认 5。
    #[serde(default = "default_tower_no_sparse_support_balcony_layers")]
    pub tower_no_sparse_support_balcony_layers: i64,
    /// 小阳台最顶层外伸长度（mm）。缺键默认 2.0。
    #[serde(default = "default_tower_no_sparse_support_balcony_length")]
    pub tower_no_sparse_support_balcony_length: f64,
    /// 小阳台每条径向臂向支撑内起笔长度（mm）。缺键默认 0.3。
    #[serde(default = "default_tower_no_sparse_support_balcony_inside")]
    pub tower_no_sparse_support_balcony_inside: f64,
    /// 离塔单条回擦线向外长度（mm）。缺键默认 2.0。
    #[serde(default = "default_tower_no_sparse_support_wipe_length")]
    pub tower_no_sparse_support_wipe_length: f64,
    /// 离塔单条回擦线向支撑内起笔长度（mm）。缺键默认 0.3。
    #[serde(default = "default_tower_no_sparse_support_wipe_inside")]
    pub tower_no_sparse_support_wipe_inside: f64,
    /// 目标层高出当前压缩擦料塔顶多少 mm 才插入阳台/回擦。缺键默认 20.0。
    #[serde(default = "default_tower_no_sparse_support_min_height")]
    pub tower_no_sparse_support_min_height: f64,
    /// 离塔回擦选点方式（实验性）。缺这一行（老预设）= 空串，按默认近塔大块。
    #[serde(default)]
    pub tower_no_sparse_support_wipe_pick: String,
    /// 小阳台台阶挤出速度（mm/s）。缺键默认 30.0。
    #[serde(default = "default_tower_no_sparse_support_balcony_speed")]
    pub tower_no_sparse_support_balcony_speed: f64,
    /// 离塔擦料线挤出速度（mm/s）。缺键默认 30.0。
    #[serde(default = "default_tower_no_sparse_support_wipe_speed")]
    pub tower_no_sparse_support_wipe_speed: f64,
    /// 离塔擦料线形状：`i` 单线 / `u` 蛇形折返。缺键默认 `i`。
    #[serde(default = "default_tower_no_sparse_support_wipe_shape")]
    pub tower_no_sparse_support_wipe_shape: String,
    /// U 型擦料线横向宽度（mm）。缺键默认 1.6。
    #[serde(default = "default_tower_no_sparse_support_wipe_width")]
    pub tower_no_sparse_support_wipe_width: f64,
    /// 并排臂线距（mm）。缺键默认 0.38。
    #[serde(default = "default_tower_no_sparse_support_line_spacing")]
    pub tower_no_sparse_support_line_spacing: f64,
    /// 小阳台/擦料线挤出倍率。缺键默认 1.0。
    #[serde(default = "default_tower_no_sparse_support_extrude_scale")]
    pub tower_no_sparse_support_extrude_scale: f64,
    /// 小面积涂胶不打塔开关。缺键默认 false。
    #[serde(default)]
    pub tower_no_sparse_support_skip_tower: bool,
    /// 短涂胶跳过塔片的时间阈值（秒）。缺键默认 5.0。
    #[serde(default = "default_tower_no_sparse_support_skip_tower_seconds")]
    pub tower_no_sparse_support_skip_tower_seconds: f64,
    /// 跳过塔时回抽/回补口径：`follow` / `custom`。缺键默认 `follow`。
    #[serde(default = "default_tower_no_sparse_support_skip_retract_mode")]
    pub tower_no_sparse_support_skip_retract_mode: String,
    /// 跳过塔时自定义回抽量（mm，负值回抽、越负抽得越多）。缺键默认 -0.5。
    #[serde(default = "default_tower_no_sparse_support_skip_retract")]
    pub tower_no_sparse_support_skip_retract: f64,
    /// 跳过塔时自定义回补量（mm）。缺键默认 1.0。
    #[serde(default = "default_tower_no_sparse_support_skip_prime")]
    pub tower_no_sparse_support_skip_prime: f64,
    #[serde(default)]
    pub tower_wipe_mode: String,
    #[serde(default)]
    pub tower_safe_z_offset: f64,
    #[serde(default)]
    pub tower_leave_wipe_speed: f64,
    #[serde(default)]
    pub tower_travel_speed: f64,
    #[serde(default)]
    pub tower_first_layer_flow: f64,
    /// 离塔螺旋进给（mm/s）。缺键走 registry 默认 90（切片器原版 F5400）。
    #[serde(default)]
    pub tower_spiral_lift_speed: f64,
    /// 离塔中转速度（mm/s）。缺键走 registry 默认 700（= F42000）。
    #[serde(default)]
    pub tower_leave_transfer_speed: f64,
    /// 离塔后横跨加速度下限（mm/s²）。缺键走 registry 默认 10000。
    #[serde(default)]
    pub tower_travel_accel_floor: f64,
    /// 换笔小螺旋加速度（mm/s²）。缺键走 registry 默认 10000。
    #[serde(default)]
    pub swap_spiral_accel: f64,
    /// 换笔小螺旋弧几何 I / J。缺键走 registry 默认 .706 / .991。
    #[serde(default)]
    pub swap_spiral_i: f64,
    #[serde(default)]
    pub swap_spiral_j: f64,
    /// 离塔 wipe 回抽形态（slicer2 / proportional）。缺键走 registry 默认 slicer2。
    #[serde(default)]
    pub wipe_retract_mode: String,
    /// slicer2 模式总回抽量。缺键走 registry 默认 0.38。
    #[serde(default)]
    pub wipe_retract_amount: f64,
}

/// **一条来源版本**：某一个云端版本在哪、什么时候发的、内容摘要是什么。
///
/// 同一个形状两处用：`origin`（我从哪来）与 `history[]`（我经历过哪几版）。
///
/// 各项都是 `Option`：**不知道就不写**，绝不拿相邻的字段顶
/// （`AGENTS.md` §6 的「两格不许互相顶替」在这里是硬规矩）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct SourceRef {
    /// 怎么来的：`download`（下载）/ `duplicate`（用户手动复制）/ `copy`（内部拷贝）/
    /// `import`（导入）/ `builtin`（随包）。**只有 `duplicate` 带 `mother`。**
    pub kind: Option<String>,
    /// 用户手动复制时的母本（相对用户根）。内部自动拷贝**不写**。
    pub mother: Option<String>,
    /// 云端文件路径（`mkp/presets/A1-fast.toml`），不写绝对路径。
    pub file: Option<String>,
    /// 平台短名（`github` / `gitee` / 自建源主机名）。
    pub platform: Option<String>,
    /// `owner/repo`。
    pub repo: Option<String>,
    /// 分支 / ref（`main`）。
    pub branch: Option<String>,
    /// **这一版的发布时间**（目录 `catalog.publishedAt`）。这是「来源版本时间」的唯一来源。
    pub at: Option<String>,
    /// 这一版云端原文的 sha256（判「云端后来变了没有」）。
    pub sha256: Option<String>,
    /// 这一版产物**写出来**的时刻（内核产物头 `# generated_at`，随目录下发）。
    /// 与 `at`（发布时刻）是两件事，不互相顶替。
    pub generated_at: Option<String>,
    /// 发布线（`catalogId`）。
    pub catalog: Option<String>,
    /// 目录指纹。
    pub revision: Option<String>,
    /// 数据源通道（`official` / `development`）。与地址/分支无关，由数据源显式声明。
    pub channel: Option<String>,
    /// 实际使用的正式 Tag（`preset-v*` / `slicer-v*`）；开发快照留空。
    pub release_tag: Option<String>,
    /// 实际使用的资产版本号（`0.19.1.8` / `3`）。
    pub release_version: Option<String>,
    /// 资产类型（`mkp` / `slicer`）。
    pub asset_kind: Option<String>,
    /// 资产身份（`machine_id/version_id` 或切片器 id）。
    pub asset_key: Option<String>,
    /// 本次落盘字节的 SHA-256（与 `sha256` 同源，供套餐逐资产追溯）。
    pub content_digest: Option<String>,
    /// 发布身份类型：`mkp-formal` / `mkp-dev` / `mkp-test` /
    /// `slicer-formal` / `slicer-test`。缺省按旧正式身份读。
    pub identity_kind: Option<String>,
    /// 开发快照身份 `dev-rev-<完整 commit SHA>`；正式发布留空。
    pub dev_rev: Option<String>,
    /// 开发快照的完整 commit SHA。短 SHA 只用于展示，不写这一格。
    pub snapshot_sha: Option<String>,
}

impl SourceRef {
    /// 三样齐了才能判身份：发布线 + 正式 Tag + 内容摘要。旧序号不再参与。
    pub fn has_release_baseline(&self) -> bool {
        self.catalog.is_some() && self.release_tag.is_some() && self.sha256.is_some()
    }

    /// 开发快照身份是否自洽。
    ///
    /// 身份串 `dev_rev` 必须是完整的 40/64 位 commit SHA，不接受内容摘要前缀。
    /// 新快照同时写 `snapshot_sha`，必须与身份串里的 SHA 逐字相符；
    /// 老快照没有 `snapshot_sha` 时仍认身份串自身，但它必须是完整 SHA。
    pub fn has_dev_rev_baseline(&self) -> bool {
        let Some(rev) = self.dev_rev.as_deref() else {
            return false;
        };
        let Some(digest) = rev.strip_prefix("dev-rev-") else {
            return false;
        };
        let is_full =
            |s: &str| (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_full(digest) {
            return false;
        }
        match self.snapshot_sha.as_deref() {
            Some(sha) => is_full(sha) && sha == digest,
            None => true,
        }
    }
}

/// 一份预设的**溯源记录**（文件尾部 `[mkp_source]`）。
///
/// - `origin`：我从哪来；
/// - `history`：只追加的履历，每接受 / 下载一版云端就多一条，**旧条目不改**；
/// - `own_attribution`：用户改过机型 / 版本后永久脱离云端，**改回原值也不清除**；
/// - `source_machine` / `source_variant`：原始云端归属（首次认领时定格，之后不改）。
///   当前归属读文件头 `# machine:` / `# variant:`，不在这里重复存。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct SourceProvenance {
    /// 结构版本（今天只有 1）。
    pub schema: u32,
    /// 稳定身份锚点：`pid_<uuid v7>`，与内容哈希/路径无关。
    /// 旧文件没有 ⇒ `None`，由 `runtime::identity` 惰性登记后补发。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_id: Option<String>,
    pub origin: Option<SourceRef>,
    #[serde(default)]
    pub history: Vec<SourceRef>,
    #[serde(default)]
    pub own_attribution: bool,
    #[serde(default)]
    pub source_machine: Option<String>,
    #[serde(default)]
    pub source_variant: Option<String>,
    /// 这份字节的**下载事务**：谁下的、什么时候下的、对应流水哪一条。
    ///
    /// 与 [`SourceRef::at`]（那一版的**发布**时刻）是两件事，不许互相顶替。
    /// 旧文件没有这一块 ⇒ `None`，界面写「历史记录缺失」，不按当前客户端反推。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<DownloadStamp>,
}

/// 文件尾记录里的下载事务（`[mkp_source.download]`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct DownloadStamp {
    /// 对应 `run/download-records.json` 的条目 id
    pub record_id: Option<String>,
    /// 下载那一刻的客户端版本
    pub client_version: Option<String>,
    /// 下载那一刻的构建类型：`dev` / `installed` / `portable`
    pub client_build: Option<String>,
    /// 下载时刻（UTC epoch 秒）
    pub at: Option<u64>,
}

impl SourceProvenance {
    /// 一条都没有 = 这份文件没有来源记录（手工拖进来 / 老文件）。
    /// 只有永久脱离标记 / 两格归属时也算有记录 —— 否则那几格会被当成空记录丢掉。
    pub fn is_empty(&self) -> bool {
        !self.own_attribution
            && self.identity_id.is_none()
            && self.origin.is_none()
            && self.history.is_empty()
            && self.source_machine.is_none()
            && self.source_variant.is_none()
            && self.download.is_none()
    }

    /// **来源版本**：履历最后一条（最新接受的那一版）。
    ///
    /// 判「我这份基于哪一版」用它 —— 不是 `origin`（那是「我从哪来」，
    /// 复制出来的文件两者可能不同）。
    pub fn latest_version(&self) -> Option<&SourceRef> {
        self.history.last().or(self.origin.as_ref())
    }
}

/// **一份预设的身份**：哪台机器的哪个变体。
///
/// # 为什么需要一把「钥匙」
///
/// 同一台机器的同一个变体，在用户机器上可能有**三份文件**：
/// `mkp/A1MF.toml`（云端下发）、`builtin/A1_MINI-fast.toml`（我们随版本带的）、
/// `local/…`（他自己的副本）。实测前两者**内容完全相同**（sha 都是 `115e061f…`），
/// 只有文件名不同 —— 而用户脑子里的单位是「A1 mini 的 fast 预设」，不是「三个文件」。
///
/// 所以：**文件名与路径是实现细节，`(机型, 变体)` 才是身份。**
/// 列表归一、来源回退、副本命名三处都用这一把钥匙，绝不各写一遍
/// （上一轮的教训：`offset` 的 x/y/z 共用 `tomlKey`，按错的键索引会静默拿到别人的量程）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PresetKey {
    /// 规范机型名（`A1_MINI` / `P1S`…）。归一不出来时**保留原样**，
    /// 绝不折成空串 —— 那会把两台不认识的机器混成一把钥匙。
    pub machine: String,
    /// 变体，小写。**缺失就是缺失**：老预设没有 `# variant:` 时是 `None`，
    /// 而 `None` 与 `Some("standard")` 是**两把不同的钥匙**（不猜它属于哪个变体，
    /// 猜错会把两台机器的参数混成一条）。
    pub variant: Option<String>,
}

impl PresetKey {
    pub fn of(file: &PresetFile) -> Self {
        Self::new(&file.machine, file.variant.as_deref())
    }

    pub fn new(machine: &str, variant: Option<&str>) -> Self {
        let raw = machine.trim();
        let canonical = postprocess::postproc::machine_dims::normalize_to_canonical(raw);
        Self {
            machine: if canonical.is_empty() {
                raw.to_string()
            } else {
                canonical
            },
            variant: variant
                .map(|v| v.trim().to_ascii_lowercase())
                .filter(|v| !v.is_empty()),
        }
    }

    /// 这把钥匙对应的文件名：`A1_MINI-fast.toml`（无变体 ⇒ `A1_MINI.toml`）。
    ///
    /// 与内置产物同一套命名 —— **语义即钥匙即文件名**，于是「同一个变体的副本」
    /// 在磁盘上也只会有一个名字，不会出现 `A1MF.toml` 与 `A1_MINI-fast.toml` 两份同参数副本。
    ///
    /// **有变体那一档转调 [`crate::generate::file_name`]**（b05 Task 5）：
    /// 以前这里自己拼一遍，而拼出来的东西要和产物同名 —— 那是两份独立实现，
    /// 中间没有编译器（`docs/ARCHITECTURE.md` §10.3 要求五个使用点共用一个函数）。
    /// 无变体那一档是本函数自己的形状：老预设没有 `# variant:`，规则（身份 → 名字）
    /// 在这一档上不成立，所以它是显式写出来的例外，不是漏掉。
    pub fn file_name(&self) -> String {
        match &self.variant {
            Some(v) => crate::generate::file_name(&self.machine, v),
            None => format!("{}.toml", self.machine),
        }
    }

    /// 给人看的一行：`A1_MINI fast`。
    pub fn label(&self) -> String {
        match &self.variant {
            Some(v) => format!("{} {}", self.machine, v),
            None => self.machine.clone(),
        }
    }
}

/// 读入结果：serde 面 + 头注释两个非 TOML 字段 + 原文（写回保注释的底）。
#[derive(Debug, Clone, PartialEq)]
pub struct PresetFile {
    pub config: TomlConfig,

    /// `# release_time: <v>` 头注释（可能缺失）—— **配方自己写的版本标记**。
    ///
    /// 新产物只写 `generated_at` 不写这一行 ⇒ `None`（不知道就是不知道，
    /// 不拿写盘时刻顶，见 `AGENTS.md` §6）。
    pub release_time: Option<String>,
    /// `# generated_at: <v>` 头注释（可能缺失）—— **这份字节什么时候落盘**。
    ///
    /// 它不是发布时刻、也不是配方版本时间；单独成一个字段，禁止拿去顶 `release_time`。
    pub generated_at: Option<String>,
    /// `# machine: <v>` 头注释；缺失即硬错误（见 lib.rs 文档）。
    pub machine: String,
    /// `# variant: <v>` 头注释（可能缺失）。
    ///
    /// **缺失不是错误**：老预设可能没有这一行，那时按机型/变体的区间覆盖直接回落全局。
    /// 值保持文件里的原样（实测是小写，如 `fastv3.3`），大小写归一在查表那一侧做
    /// （`Registry::lookup_range_for`）—— 这里不改用户文件里的字。
    pub variant: Option<String>,
    /// 文件尾部 `[mkp_source]` 溯源记录（可能缺失）。
    ///
    /// **详情页显示的来源信息一律以它为准**（2026-11-04 作者裁定）：
    /// 不再用 `run/` 下的账去顶。没有记录 ⇒ `None`，界面照实「未知」
    /// （用户手动拖进来的文件只有落地时间，来源就是未知）。
    pub provenance: Option<SourceProvenance>,
    /// 原始文本（CRLF 未归一的形态，供写回）。
    pub raw: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct TomlConfig {
    pub toolhead: ToolheadConfig,
    pub wiping: WipingConfig,
}

/// `ironing_e_sum_limit` 缺键时的取值。与注册表 `defaultValue` 同源（7.9）；
/// 字段级默认值让「缺键」与「填 0」分开：只有缺键才回落到这里。
fn default_ironing_e_sum_limit() -> f64 {
    7.9
}

/// `tower_smooth_transition` 缺键时的取值：**开**（与注册表 `defaultValue` 同源）。
///
/// 老预设里没有这一行，按默认读成「开」——参数页显示的也是注册表默认值，
/// 两边必须是同一个数，否则开关写着开、内核按关跑。
fn default_tower_smooth_transition() -> bool {
    true
}

fn default_tower_style() -> String {
    "cross".to_string()
}

fn default_true() -> bool {
    true
}

fn default_tower_no_sparse_clearance_margin() -> f64 {
    5.0
}

fn default_tower_no_sparse_support_balcony_layers() -> i64 {
    5
}

fn default_tower_no_sparse_support_balcony_length() -> f64 {
    2.0
}

fn default_tower_no_sparse_support_balcony_inside() -> f64 {
    0.3
}

fn default_tower_no_sparse_support_wipe_length() -> f64 {
    2.0
}

fn default_tower_no_sparse_support_wipe_inside() -> f64 {
    0.3
}

fn default_tower_no_sparse_support_min_height() -> f64 {
    20.0
}

fn default_tower_no_sparse_support_balcony_speed() -> f64 {
    30.0
}

fn default_tower_no_sparse_support_wipe_speed() -> f64 {
    30.0
}

fn default_tower_no_sparse_support_wipe_shape() -> String {
    "i".to_string()
}

fn default_tower_no_sparse_support_wipe_width() -> f64 {
    1.6
}

fn default_tower_no_sparse_support_line_spacing() -> f64 {
    0.38
}

fn default_tower_no_sparse_support_extrude_scale() -> f64 {
    1.0
}

fn default_tower_no_sparse_support_skip_tower_seconds() -> f64 {
    5.0
}

fn default_tower_no_sparse_support_skip_retract_mode() -> String {
    "follow".to_string()
}

fn default_tower_no_sparse_support_skip_retract() -> f64 {
    -0.5
}

fn default_tower_no_sparse_support_skip_prime() -> f64 {
    1.0
}

/// 客户端**能够解析**的字段路径（`toolhead.MKP_retract` / `wiping.wiper_x`）。
///
/// 来源是解析结构体自身（`Serialize` 反射），不是另写一份清单：
///
/// - `#[serde(rename = "MKP_retract")]` 生效，拿到的是 TOML 里的真键名；
/// - `deny_unknown_fields` 是同一件事的另一面：清单之外 = 解析失败。
///
/// 当前结构是两层（`[toolhead]` / `[wiping]` + 键）；出现第三层时这里要改成递归，
/// 测试 `parsed_fields_cover_every_section_key` 会先红。
pub fn parsed_fields() -> Vec<String> {
    let value = serde_json::to_value(TomlConfig::default()).unwrap_or(serde_json::Value::Null);
    let mut out = Vec::new();
    if let serde_json::Value::Object(sections) = value {
        for (section, body) in sections {
            if let serde_json::Value::Object(fields) = body {
                for key in fields.keys() {
                    let path = format!("{section}.{key}");
                    /* 受限构建：探针字段从**编译进二进制的能力清单**里真的消失。 */
                    if cfg!(feature = "compat-probe-limited")
                        && path.starts_with("toolhead.compatProbe")
                    {
                        continue;
                    }
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod parse_surface_tests {
    use super::*;

    fn toml_line(key: &str, value: &serde_json::Value) -> Option<String> {
        match value {
            /* `Option::None` 的字段默认不写；解析靠 `default` 补 */
            serde_json::Value::Null => None,
            serde_json::Value::String(s) => Some(format!("{key} = {s:?}")),
            serde_json::Value::Bool(b) => Some(format!("{key} = {b}")),
            serde_json::Value::Number(n) => Some(format!("{key} = {n}")),
            _ => None,
        }
    }

    /// 清单必须覆盖结构体的每个 section 键，rename 要生效，且全部是两层路径。
    #[test]
    fn parsed_fields_cover_every_section_key() {
        let fields = parsed_fields();
        assert!(fields.len() > 100, "解析面太小：{}", fields.len());
        assert!(
            fields
                .iter()
                .all(|f| f.split_once('.').is_some() && !f.ends_with('.')),
            "必须是 section.field 两层路径"
        );
        assert!(
            fields.contains(&"toolhead.MKP_retract".to_owned()),
            "serde rename 必须生效（拿到的是 TOML 真键名）"
        );
        assert!(fields.contains(&"wiping.wiper_x".to_owned()));

        let value = serde_json::to_value(TomlConfig::default()).unwrap();
        for (section, body) in value.as_object().unwrap() {
            for key in body.as_object().unwrap().keys() {
                let path = format!("{section}.{key}");
                #[cfg(feature = "compat-probe-limited")]
                if path.starts_with("toolhead.compatProbe") {
                    continue;
                }
                assert!(fields.contains(&path), "清单漏了 {path}");
            }
        }
    }

    #[test]
    fn tower_no_sparse_support_params_defaults_match_registry() {
        let cfg: TomlConfig = toml::from_str("[wiping]\n").expect("空 wiping 段应使用默认值");
        let w = &cfg.wiping;
        assert_eq!(w.tower_no_sparse_clearance_margin, 5.0);
        assert!(w.tower_no_sparse_support_balcony);
        assert_eq!(w.tower_no_sparse_support_balcony_layers, 5);
        assert_eq!(w.tower_no_sparse_support_balcony_length, 2.0);
        assert_eq!(w.tower_no_sparse_support_balcony_inside, 0.3);
        assert_eq!(w.tower_no_sparse_support_wipe_length, 2.0);
        assert_eq!(w.tower_no_sparse_support_wipe_inside, 0.3);
        assert_eq!(w.tower_no_sparse_support_min_height, 20.0);
        assert_eq!(w.tower_no_sparse_support_balcony_speed, 30.0);
        assert_eq!(w.tower_no_sparse_support_wipe_speed, 30.0);
        assert_eq!(w.tower_no_sparse_support_wipe_shape, "i");
        assert_eq!(w.tower_no_sparse_support_wipe_width, 1.6);
        assert_eq!(w.tower_no_sparse_support_line_spacing, 0.38);
        assert_eq!(w.tower_no_sparse_support_extrude_scale, 1.0);
        assert!(!w.tower_no_sparse_support_skip_tower);
        assert_eq!(w.tower_no_sparse_support_skip_tower_seconds, 5.0);
        assert_eq!(w.tower_no_sparse_support_skip_retract_mode, "follow");
        assert_eq!(w.tower_no_sparse_support_skip_retract, -0.5);
        assert_eq!(w.tower_no_sparse_support_skip_prime, 1.0);
        let custom: TomlConfig = toml::from_str(
            "[wiping]\ntower_no_sparse_support_balcony = false\n\
             tower_no_sparse_clearance_margin = 8.5\n\
             tower_no_sparse_support_balcony_layers = 3\n\
             tower_no_sparse_support_balcony_length = 1.5\n\
             tower_no_sparse_support_balcony_inside = 0\n\
             tower_no_sparse_support_wipe_length = 1.2\n\
             tower_no_sparse_support_wipe_inside = 0.4\n\
             tower_no_sparse_support_min_height = 12.5\n\
             tower_no_sparse_support_balcony_speed = 20\n\
             tower_no_sparse_support_wipe_speed = 25\n\
             tower_no_sparse_support_wipe_shape = \"u\"\n\
             tower_no_sparse_support_wipe_width = 2.4\n\
             tower_no_sparse_support_line_spacing = 0.5\n\
             tower_no_sparse_support_extrude_scale = 1.5\n\
             tower_no_sparse_support_skip_tower = true\n\
             tower_no_sparse_support_skip_tower_seconds = 3.5\n\
             tower_no_sparse_support_skip_retract_mode = \"custom\"\n\
             tower_no_sparse_support_skip_retract = -0.6\n\
             tower_no_sparse_support_skip_prime = 1.4\n",
        )
        .expect("显式值可解析");
        assert!(!custom.wiping.tower_no_sparse_support_balcony);
        assert_eq!(custom.wiping.tower_no_sparse_clearance_margin, 8.5);
        assert_eq!(custom.wiping.tower_no_sparse_support_balcony_layers, 3);
        assert_eq!(custom.wiping.tower_no_sparse_support_balcony_length, 1.5);
        assert_eq!(custom.wiping.tower_no_sparse_support_balcony_inside, 0.0);
        assert_eq!(custom.wiping.tower_no_sparse_support_wipe_length, 1.2);
        assert_eq!(custom.wiping.tower_no_sparse_support_wipe_inside, 0.4);
        assert_eq!(custom.wiping.tower_no_sparse_support_min_height, 12.5);
        assert_eq!(custom.wiping.tower_no_sparse_support_balcony_speed, 20.0);
        assert_eq!(custom.wiping.tower_no_sparse_support_wipe_speed, 25.0);
        assert_eq!(custom.wiping.tower_no_sparse_support_wipe_shape, "u");
        assert_eq!(custom.wiping.tower_no_sparse_support_wipe_width, 2.4);
        assert_eq!(custom.wiping.tower_no_sparse_support_line_spacing, 0.5);
        assert_eq!(custom.wiping.tower_no_sparse_support_extrude_scale, 1.5);
        assert!(custom.wiping.tower_no_sparse_support_skip_tower);
        assert_eq!(
            custom.wiping.tower_no_sparse_support_skip_tower_seconds,
            3.5
        );
        assert_eq!(
            custom.wiping.tower_no_sparse_support_skip_retract_mode,
            "custom"
        );
        assert_eq!(custom.wiping.tower_no_sparse_support_skip_retract, -0.6);
        assert_eq!(custom.wiping.tower_no_sparse_support_skip_prime, 1.4);
    }

    /// 清单里的每个键都能被解析器接受；清单外的键必须被拒。
    #[test]
    fn every_parsed_field_is_accepted_and_unknown_is_rejected() {
        let value = serde_json::to_value(TomlConfig::default()).unwrap();
        let mut checked = 0usize;
        for (section, body) in value.as_object().unwrap() {
            for (key, v) in body.as_object().unwrap() {
                let Some(line) = toml_line(key, v) else {
                    continue;
                };
                let text = format!("[{section}]\n{line}\n");
                toml::from_str::<TomlConfig>(&text)
                    .unwrap_or_else(|e| panic!("{section}.{key} 解不了：{e}"));
                checked += 1;
            }
        }
        assert!(checked > 100, "实际验证的键太少：{checked}");

        let bad: Result<TomlConfig, _> = toml::from_str("[toolhead]\nzz_unknown = 1\n");
        assert!(bad.is_err(), "未知键必须被拒（deny_unknown_fields）");
    }
    /// 兼容探针字段必须真能解析（类型各不同），且清单里是 `toolhead.<键>`。
    #[cfg(not(feature = "compat-probe-limited"))]
    #[test]
    fn compat_probe_fields_parse_in_toolhead() {
        let text = r#"[toolhead]
compatProbeA = 1.5
compatProbeB = true
compatProbeC = "balanced"
compatProbeD = 7
compatProbeE = 30
compatProbeF = false
compatProbeG = "auto"
"#;
        let parsed: TomlConfig = toml::from_str(text).expect("兼容探针必须能解析");
        assert_eq!(parsed.toolhead.compat_probe_a, Some(1.5));
        assert_eq!(parsed.toolhead.compat_probe_b, Some(true));
        assert_eq!(parsed.toolhead.compat_probe_c.as_deref(), Some("balanced"));
        assert_eq!(parsed.toolhead.compat_probe_d, Some(7.0));
        assert_eq!(parsed.toolhead.compat_probe_f, Some(false));

        let fields = parsed_fields();
        for k in [
            "toolhead.compatProbeA",
            "toolhead.compatProbeB",
            "toolhead.compatProbeC",
            "toolhead.compatProbeD",
            "toolhead.compatProbeE",
            "toolhead.compatProbeF",
            "toolhead.compatProbeG",
        ] {
            assert!(fields.contains(&k.to_owned()), "解析清单漏了 {k}");
        }
    }
}
/// 受限构建：探针字段仍能被解析器认识（结构体没删），但**不进能力清单**。
#[cfg(feature = "compat-probe-limited")]
#[test]
fn limited_build_drops_probe_fields_from_the_capability_list() {
    let fields = parsed_fields();
    assert!(
        fields
            .iter()
            .all(|p| !p.starts_with("toolhead.compatProbe")),
        "能力清单不该包含探针字段"
    );
    let parsed: TomlConfig = toml::from_str("[toolhead]\ncompatProbeA = 1.5\ncompatProbeD = 7\n")
        .expect("结构体里仍有字段，解析器依然认识它");
    assert_eq!(parsed.toolhead.compat_probe_a, Some(1.5));
}
