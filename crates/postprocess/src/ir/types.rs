//! IR 数据结构 —— 对照 `ir/types.go`（15 个子结构 + 顶层 IR）。
//!
//! JSON 键 = Go 字段名（PascalCase，无 json tag 的 MarshalIndent 输出）。
//! 刻意**不加 serde default**：Task 7.2 的闸门要求「原口径 IR JSON 的每个字段
//! 都必须能被这组结构吃下，缺一个即失败」。唯一的宽松点是 Go 的 nil 切片/
//! map 会序列化成 `null`——`null_to_empty` 只接受**存在但为 null** 的字段，
//! 字段缺失依旧报错。

use crate::diag::Diagnostic;
use crate::diag::messages::MessageRef;
use serde::{Deserialize, Serialize};

/// Go 的 nil 切片/map 序列化为 `null`；Rust 侧收成空集合（字段缺失仍报错）。
fn null_to_empty<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let opt: Option<Vec<T>> = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

fn null_to_empty_map<'de, D, K, V>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<K, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: Deserialize<'de> + Ord,
    V: Deserialize<'de>,
{
    let opt: Option<std::collections::BTreeMap<K, V>> = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

// ---- 枚举词汇（typed string；IR 存原始串，取值集合见常量） ----

pub const WIPING_MODE_NONE: &str = "none";
pub const WIPING_MODE_TOWER: &str = "tower";
pub const WIPING_MODE_DISK: &str = "disk";
pub const WIPING_MODE_FALSE: &str = "false";

pub const IRONING_MODE_OFF: &str = "off";
pub const IRONING_MODE_AUTO: &str = "auto";

pub const IRONING_SUPPRESS_EXPAND_MODE_BBOX: &str = "bbox";

pub const DISK_STAGGER_MODE_OFF: &str = "off";
pub const DISK_STAGGER_MODE_ON: &str = "on";
pub const DISK_STAGGER_MODE_AUTO: &str = "auto";

pub const DISK_STAGGER_SWING_MODE_SPIRAL: &str = "spiral";
pub const DISK_STAGGER_SWING_MODE_OSCILLATE: &str = "oscillate";

pub const FAST_TOWER_MODE_FAST: &str = "fast";
pub const FAST_TOWER_MODE_FOLLOW: &str = "follow";
pub const FAST_TOWER_MODE_CUSTOM: &str = "custom";

pub const TOWER_RIB_SPEED_FOLLOW: &str = "follow";
pub const TOWER_RIB_SPEED_CUSTOM: &str = "custom";

pub const TOWER_CUSTOM_LAYER_HEIGHT_MIN: &str = "min";
pub const TOWER_CUSTOM_LAYER_HEIGHT_MAX: &str = "max";
pub const TOWER_CUSTOM_LAYER_HEIGHT_AUTO: &str = "auto";

pub const TOWER_WIPE_MODE_OFF: &str = "off";
pub const TOWER_WIPE_MODE_ON: &str = "on";
pub const TOWER_WIPE_MODE_AUTO: &str = "auto";

pub const XY_CALIBRATION_DEFAULT: &str = "default";
pub const XY_CALIBRATION_NEW: &str = "new";

pub const Z_CALIBRATION_DEFAULT: &str = "default";
pub const Z_CALIBRATION_NEW: &str = "new";

pub const CALIBRATION_EXEC_PRINT_THEN_CALIBRATE: &str = "print_then_calibrate";
pub const CALIBRATION_EXEC_DIRECT_CALIBRATE: &str = "direct_calibrate";

pub const RIB_BOTTOM_FILL_GRID: &str = "grid";
pub const RIB_BOTTOM_FILL_SPIRAL: &str = "spiral";

pub const SCHEMA_VERSION: i32 = 1;

/// 禁区多边形（对照 geometry.Polygon = [][]float64）。
pub type Polygon = Vec<Vec<f64>>;

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ToolheadIr {
    pub x_offset: f64,
    pub y_offset: f64,
    pub z_offset: f64,
    /// = speed_limit * 60（mm/s → mm/min，全仓唯一换算点，gatecheck 钉住）
    pub max_speed: f64,
    #[serde(deserialize_with = "null_to_empty")]
    pub custom_mount_gcode: Vec<String>,
    #[serde(deserialize_with = "null_to_empty")]
    pub custom_unmount_gcode: Vec<String>,
    pub nozzle_switch_temperature: f64,
    pub glue_z_offset: f64,
    pub prime_length: f64,
    #[serde(rename = "MKPRetract")]
    pub mkp_retract: f64,
    pub first_pen_revitalization_flag: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct WipingIr {
    pub preferred_mode: String,
    pub needed: bool,
    pub mode: String,
    pub wiper_x: f64,
    pub wiper_y: f64,
    pub tower_print_speed: f64,
    pub nozzle_cooling: bool,
    pub fan_speed: f64,
    pub small_feature_factor: f64,
    pub tower_extrude_ratio: f64,
    pub user_dry_time: i64,
    pub support_extrusion_multiplier: f64,
    pub outer_structure: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct TowerIr {
    pub use_towers: bool,
    pub extrude_ratio: f64,
    pub safe_z_offset: f64,
    pub travel_speed: f64,
    pub fast_mode: String,
    pub glue_layer_speed: f64,
    pub sheath_speed: f64,
    pub rib_speed_mode: String,
    pub rib_speed_value: f64,
    pub custom_layer_height: String,
    /// 离塔前 wipe 段的速度（mm/s）。这一段同时承担回抽，太快的话熔池来不及泄压，
    /// 喷嘴抬走时会把最后一点料拖成一根丝。
    pub leave_wipe_speed: f64,
    pub wipe_mode: String,
    pub first_layer_flow: f64,
    pub layer_count: i64,
    /// 塔片层高逐级过渡（`wiping.tower_smooth_transition`）：相邻两片只差一档，
    /// 见 `tower::plan::plan_smooth`。只在合片档（快速 / 自定义·自适应或最大）里生效。
    pub smooth_transition: bool,
    /// 擦料塔无稀疏层（`wiping.tower_no_sparse_layers`）：只在换笔/涂胶层打印塔片，
    /// 塔高按保留层累加压缩；旧 IR 缺键 = 关。
    #[serde(default)]
    pub no_sparse_layers: bool,
    /// 无稀疏层挪塔时模型四周统一安全余量（mm，`wiping.tower_no_sparse_clearance_margin`）。
    /// 旧 IR 缺键 = 5.0。
    #[serde(default = "default_no_sparse_clearance_margin")]
    pub no_sparse_clearance_margin: f64,
    /// 无稀疏层离塔落点优化（实验性，`wiping.tower_no_sparse_support_purge`）：
    /// 离塔回模型前在当前层支撑体外缘做一段外伸回擦，清掉喷嘴残留；
    /// 只在 `no_sparse_layers` 开启时生效，旧 IR 缺键 = 关。
    #[serde(default)]
    pub no_sparse_support_purge: bool,
    /// 是否在离塔层下方叠小阳台（`wiping.tower_no_sparse_support_balcony`）；
    /// 关闭时只保留离塔单线。旧 IR 缺键 = 开。
    #[serde(default = "default_no_sparse_support_balcony")]
    pub no_sparse_support_balcony: bool,
    /// 小阳台向下叠的层数（2~5）。旧 IR 缺键 = 5。
    #[serde(default = "default_no_sparse_support_balcony_layers")]
    pub no_sparse_support_balcony_layers: i64,
    /// 小阳台最顶层外伸长度（mm）。旧 IR 缺键 = 2.0。
    #[serde(default = "default_no_sparse_support_balcony_length")]
    pub no_sparse_support_balcony_length: f64,
    /// 小阳台每条径向臂向支撑内起笔长度（mm）。旧 IR 缺键 = 0.3。
    #[serde(default = "default_no_sparse_support_balcony_inside")]
    pub no_sparse_support_balcony_inside: f64,
    /// 离塔单条回擦线向外长度（mm）。旧 IR 缺键 = 2.0。
    #[serde(default = "default_no_sparse_support_wipe_length")]
    pub no_sparse_support_wipe_length: f64,
    /// 离塔单条回擦线向支撑内起笔长度（mm）。旧 IR 缺键 = 0.3。
    #[serde(default = "default_no_sparse_support_wipe_inside")]
    pub no_sparse_support_wipe_inside: f64,
    /// 目标层高出当前压缩擦料塔顶多少 mm 才插入（默认 20.0）。
    #[serde(default = "default_no_sparse_support_min_height")]
    pub no_sparse_support_min_height: f64,
    /// 离塔回擦选点方式（`wiping.tower_no_sparse_support_wipe_pick`）：
    /// `near_large`（默认）/ `largest_outer` / `nearest`；旧 IR 缺键 = 默认。
    #[serde(default)]
    pub no_sparse_support_wipe_pick: String,
    /// 小阳台台阶的挤出速度（mm/s）。旧 IR 缺键 = 30.0。
    #[serde(default = "default_no_sparse_support_balcony_speed")]
    pub no_sparse_support_balcony_speed: f64,
    /// 离塔擦料线的挤出速度（mm/s）。旧 IR 缺键 = 30.0。
    #[serde(default = "default_no_sparse_support_wipe_speed")]
    pub no_sparse_support_wipe_speed: f64,
    /// 离塔擦料线形状：`i` 单线 / `u` 蛇形折返（W 形来回）。旧 IR 缺键 = `i`。
    #[serde(default = "default_no_sparse_support_wipe_shape")]
    pub no_sparse_support_wipe_shape: String,
    /// U 型擦料线横向宽度（mm）。旧 IR 缺键 = 1.6。
    #[serde(default = "default_no_sparse_support_wipe_width")]
    pub no_sparse_support_wipe_width: f64,
    /// 小阳台/擦料线并排线距（mm）。旧 IR 缺键 = 0.38。
    #[serde(default = "default_no_sparse_support_line_spacing")]
    pub no_sparse_support_line_spacing: f64,
    /// 小阳台/擦料线的挤出量倍率（乘在自动支撑挤出 E/mm 上）。旧 IR 缺键 = 1.0。
    #[serde(default = "default_no_sparse_support_extrude_scale")]
    pub no_sparse_support_extrude_scale: f64,
    /// 小面积涂胶不打塔：涂胶估算时长短于阈值的保留层跳过该层塔片。
    /// 旧 IR 缺键 = 关。
    #[serde(default)]
    pub no_sparse_support_skip_tower: bool,
    /// 小面积涂胶不打塔的时长阈值（秒）；0 表示不跳过。旧 IR 缺键 = 5.0。
    #[serde(default = "default_no_sparse_support_skip_tower_seconds")]
    pub no_sparse_support_skip_tower_seconds: f64,
    /// 跳过塔时的回抽/回补口径：`follow` 跟随支撑接近段 / `custom` 用下面两项。
    /// 旧 IR 缺键 = `follow`。
    #[serde(default = "default_no_sparse_support_skip_retract_mode")]
    pub no_sparse_support_skip_retract_mode: String,
    /// 跳过塔时自定义回抽量（mm，负值回抽、越负抽得越多）。旧 IR 缺键 = -0.5。
    #[serde(default = "default_no_sparse_support_skip_retract")]
    pub no_sparse_support_skip_retract: f64,
    /// 跳过塔时自定义回补量（mm）。旧 IR 缺键 = 1.0。
    #[serde(default = "default_no_sparse_support_skip_prime")]
    pub no_sparse_support_skip_prime: f64,
    /// 离塔螺旋的进给（mm/s）。原版切片器是 90（F5400），本程序旧值 700（F42000）。
    #[serde(default = "default_spiral_lift_speed")]
    pub spiral_lift_speed: f64,
    /// 离塔后横跨回模型的加速度下限（mm/s²）。低于此值抬到本值。
    #[serde(default = "default_travel_accel_floor")]
    pub travel_accel_floor: f64,
    /// 离塔中转速度（mm/s）：螺旋抬升后、横跨模型前的那一段。
    #[serde(default = "default_leave_transfer_speed")]
    pub leave_transfer_speed: f64,
    /// 到模型后的第一笔挤出（mm）。
    #[serde(default = "default_return_prime")]
    pub return_prime: f64,
    /// 换笔 / 塔块小螺旋的加速度（mm/s²）。
    #[serde(default = "default_swap_spiral_accel")]
    pub swap_spiral_accel: f64,
    /// 换笔小螺旋的弧几何（I/J）。只把数值暴露给开发者参数，普通用户不显示。
    #[serde(default = "default_swap_spiral_i")]
    pub swap_spiral_i: f64,
    #[serde(default = "default_swap_spiral_j")]
    pub swap_spiral_j: f64,
    /// 离塔 wipe 回抽形态：`slicer2` 两段固定值（切片器口径），`proportional` 按路径长度分摊。
    #[serde(default = "default_wipe_retract_mode")]
    pub wipe_retract_mode: String,
    /// `slicer2` 模式的总回抽量（mm）。切片器是 0.38。
    #[serde(default = "default_wipe_retract_amount")]
    pub wipe_retract_amount: f64,
    /// 喷嘴 / 层高分档预留：键形如 `0.4@0.2`，值覆盖上面几项。查表顺序
    /// 精确档 → 喷嘴档（`0.4@*`）→ 空档（`*`）→ 标量字段。现在只放空表。
    #[serde(default)]
    pub leave_profiles: std::collections::HashMap<String, LeaveProfile>,
    /// 塔片样式（`wiping.tower_style`）：空 / `cross` = 十字模板，`slicer` = 切片器式。
    /// 旧 IR 缺键 = 空串，按 `cross` 处理。
    #[serde(default)]
    pub tower_style: String,
    /// 十字塔每层随机起点（`wiping.tower_cross_random_start`）。旧 IR 缺键 = 关。
    #[serde(default)]
    pub cross_random_start: bool,
    /// 关闭回塔后的塔上擦嘴（`wiping.tower_wipe_enabled = false`）。旧 IR 缺键 = 开。
    #[serde(default)]
    pub tower_wipe_disabled: bool,
    /// 切片器式塔换笔密打块提速开关（`wiping.tower_speed_ramp`）。旧 IR 缺键 = 开。
    #[serde(default = "default_tower_speed_ramp")]
    pub tower_speed_ramp: bool,
}

fn default_tower_speed_ramp() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct LeaveProfile {
    pub spiral_lift_speed: Option<f64>,
    pub travel_accel_floor: Option<f64>,
    pub leave_transfer_speed: Option<f64>,
    pub return_prime: Option<f64>,
    pub swap_spiral_accel: Option<f64>,
    pub swap_spiral_i: Option<f64>,
    pub swap_spiral_j: Option<f64>,
    /// 塔模板里两条固定 E（小回抽 / 补回），原样 0.21 / 0.3。
    pub tower_small_retract: Option<f64>,
    pub tower_small_restore: Option<f64>,
    /// 换笔后首片的额外挤出（`;MoreExtrusion`），原样 0.34。
    pub more_extrude_e: Option<f64>,
    /// 离塔 wipe 回抽形态与总量，见 `Tower.wipe_retract_mode`。
    pub wipe_retract_mode: Option<String>,
    pub wipe_retract_amount: Option<f64>,
}

/// 切片器原版离塔螺旋是 `F5400` = 90mm/s；离塔横跨后紧接的加速度原版就是 10000。
fn default_spiral_lift_speed() -> f64 {
    90.0
}
fn default_travel_accel_floor() -> f64 {
    10000.0
}
fn default_leave_transfer_speed() -> f64 {
    700.0
}
fn default_return_prime() -> f64 {
    0.4
}
fn default_no_sparse_clearance_margin() -> f64 {
    5.0
}
fn default_no_sparse_support_balcony() -> bool {
    true
}
fn default_no_sparse_support_balcony_layers() -> i64 {
    5
}
fn default_no_sparse_support_balcony_length() -> f64 {
    2.0
}
fn default_no_sparse_support_balcony_inside() -> f64 {
    0.3
}
fn default_no_sparse_support_wipe_length() -> f64 {
    2.0
}
fn default_no_sparse_support_wipe_inside() -> f64 {
    0.3
}
fn default_no_sparse_support_min_height() -> f64 {
    20.0
}
fn default_no_sparse_support_balcony_speed() -> f64 {
    30.0
}
fn default_no_sparse_support_wipe_speed() -> f64 {
    30.0
}
fn default_no_sparse_support_wipe_shape() -> String {
    "i".to_string()
}
fn default_no_sparse_support_wipe_width() -> f64 {
    1.6
}
fn default_no_sparse_support_line_spacing() -> f64 {
    0.38
}
fn default_no_sparse_support_extrude_scale() -> f64 {
    1.0
}
fn default_no_sparse_support_skip_tower_seconds() -> f64 {
    5.0
}
fn default_no_sparse_support_skip_retract_mode() -> String {
    "follow".to_string()
}
fn default_no_sparse_support_skip_retract() -> f64 {
    -0.5
}
fn default_no_sparse_support_skip_prime() -> f64 {
    1.0
}
fn default_swap_spiral_accel() -> f64 {
    10000.0
}
fn default_swap_spiral_i() -> f64 {
    0.706
}
fn default_swap_spiral_j() -> f64 {
    0.991
}
fn default_wipe_retract_mode() -> String {
    "slicer2".to_string()
}
fn default_wipe_retract_amount() -> f64 {
    0.38
}

impl TowerIr {
    /// 按 `(喷嘴直径, 层高)` 取一档离塔参数：精确档 → 喷嘴档 → 空档 → 标量。
    /// 三档都缺就用标量字段（它们已带原版默认值），不报错也不臆造。
    pub fn leave(&self, nozzle: f64, layer: f64) -> LeaveProfile {
        let exact = format!("{nozzle}@{layer}");
        let nozzle_only = format!("{nozzle}@*");
        let mut out = LeaveProfile {
            spiral_lift_speed: Some(self.spiral_lift_speed),
            travel_accel_floor: Some(self.travel_accel_floor),
            leave_transfer_speed: Some(self.leave_transfer_speed),
            return_prime: Some(self.return_prime),
            swap_spiral_accel: Some(self.swap_spiral_accel),
            swap_spiral_i: Some(self.swap_spiral_i),
            swap_spiral_j: Some(self.swap_spiral_j),
            tower_small_retract: Some(0.21),
            tower_small_restore: Some(0.3),
            more_extrude_e: Some(0.34),
            wipe_retract_mode: Some(if self.wipe_retract_mode.is_empty() {
                default_wipe_retract_mode()
            } else {
                self.wipe_retract_mode.clone()
            }),
            wipe_retract_amount: Some(if self.wipe_retract_amount == 0.0 {
                default_wipe_retract_amount()
            } else {
                self.wipe_retract_amount
            }),
        };
        // 老配置（还没有这些字段）反序列化得到 0 / 空串：这里兜到切片器口径，
        // 不让 0 漏进 G3 的加速度或把回抽按比例算成天文数字。
        if out.swap_spiral_accel == Some(0.0) {
            out.swap_spiral_accel = Some(default_swap_spiral_accel());
        }
        if out.leave_transfer_speed == Some(0.0) {
            out.leave_transfer_speed = Some(default_leave_transfer_speed());
        }
        if out.spiral_lift_speed == Some(0.0) {
            out.spiral_lift_speed = Some(default_spiral_lift_speed());
        }
        for key in [&*exact, &*nozzle_only, "*"] {
            let Some(p) = self.leave_profiles.get(key) else {
                continue;
            };
            macro_rules! over {
                ($f:ident) => {
                    if let Some(v) = &p.$f {
                        out.$f = Some(v.clone());
                    }
                };
            }
            over!(spiral_lift_speed);
            over!(travel_accel_floor);
            over!(leave_transfer_speed);
            over!(return_prime);
            over!(swap_spiral_accel);
            over!(swap_spiral_i);
            over!(swap_spiral_j);
            over!(tower_small_retract);
            over!(tower_small_restore);
            over!(more_extrude_e);
            over!(wipe_retract_mode);
            over!(wipe_retract_amount);
        }
        out
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DiskIr {
    pub stagger_mode: String,
    pub stagger_angle: f64,
    pub stagger_max_angle: f64,
    pub swing_mode: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct IroningIr {
    pub mode: String,
    pub use_path: bool,
    #[serde(rename = "ESumThreshold")]
    pub e_sum_threshold: f64,
    pub coverage_threshold: f64,
    pub suppress_expand: f64,
    pub suppress_expand_mode: String,
    pub extrude_ratio: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ZCompCorners {
    pub front_left: f64,
    pub front_right: f64,
    pub back_left: f64,
    pub back_right: f64,
}

/// 旧 IR / TOML 里没有 `SwapHopHeight` 时按 1.0 处理 —— 与加参数之前的硬编码一致，
/// 这样用户手上那些老预设文件不会被判成 Corrupted。
/// 小面积段低位长度上限默认值（mm）。
fn default_small_area_dwell_max_length() -> f64 {
    2.0
}

fn default_glue_z_lift_speed() -> f64 {
    70.0
}

fn default_swap_hop_height() -> f64 {
    1.0
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct GlueIr {
    pub z_offset: f64,
    /// **边缘带**的宽度：这张涂胶面里**最靠外的几圈**涂胶线。`0` = 不抬。
    ///
    /// 带宽 = 圈数 × **这一层实测的线距**（并排涂胶线的垂直间距），最多半张面。
    /// 用圈数而不是面尺寸的百分比：要防的是 XY/Z 偏差，那是绝对量，跟面多大无关；
    /// 而线距会随喷嘴与稀疏比变，所以换机器靠各自的预设给圈数。
    #[serde(default)]
    pub edge_lines: i64,
    /// 边缘抬笔的**有效落笔高度**（mm，比涂胶高度高多少）。`0` = 不抬。
    ///
    /// 由预设的 `glue_edge_enabled` / `glue_edge_lift_height` 解析得到；旧预设没有新开关时
    /// 有圈数就沿用中间抬升高度。作用不是"少涂"，而是让笔在贴近边界时离面更高 —— XY/Z
    /// 校准有偏差时，笔跑出支撑面再回来不会刮到模型。见 `postproc::pass1::edge_band`。
    #[serde(default)]
    pub edge_lift: f64,
    /// 边缘带支撑免抬开关：新预设随「边缘抬笔：启用」同开同关（`Some(enabled)`）；
    /// 旧预设没有新开关时沿用旧字段，`None` 由旧设置推导（见 `pass1::edge_skip_params`）。
    #[serde(default)]
    pub edge_skip_enabled: Option<bool>,
    /// 边缘抬笔：最小余量（mm），仅在边缘抬笔启用时生效；`0` 是合法值（全部不抬）。
    #[serde(default)]
    pub edge_skip_margin: f64,
    /// 仅在模型接触区域涂胶。开启后以支撑面层为基准向上找第一个有材料的层（逐点）：
    /// 模型→按带线宽接触区保留，支撑（支撑叠支撑）或无材料→不涂（模型与支撑两侧都含
    /// G2/G3 圆弧）；关闭时涂胶段原样输出。
    #[serde(default)]
    pub contact_region_only: bool,
    pub sparse_ratio: f64,
    pub pass_count: i64,
    /// 涂胶段分组模式：`global`（默认，组 bbox 迭代）/ `kernel`（顺序合并）。
    #[serde(default)]
    pub group_mode: String,
    /// 全局聚类的 bbox 间隙阈值（mm）；`0` 在 `build` 里已折回注册表默认。
    #[serde(default)]
    pub group_gap: f64,
    /// 组速度模式：`off` / `threshold` / `linear`。
    #[serde(default)]
    pub group_speed_mode: String,
    /// 组速度的两档阈值与线性起点（mm）。
    #[serde(default)]
    pub group_speed_threshold: f64,
    /// 线性满速长度（mm）。
    #[serde(default)]
    pub group_speed_linear_end: f64,
    /// 长组速度（mm/s），允许高于基础涂胶速度。
    #[serde(default)]
    pub group_speed_long: f64,
    /// 组等待模式：`off` / `on` / `auto`。
    #[serde(default)]
    pub group_wait_mode: String,
    /// `on` 档的固定秒数。
    #[serde(default)]
    pub group_wait_seconds: f64,
    /// `auto` 档的算法：`threshold` / `linear`。
    #[serde(default)]
    pub group_wait_by_length_mode: String,
    /// 等待阈值与线性起点（mm）。
    #[serde(default)]
    pub group_wait_threshold: f64,
    /// 线性满等待长度（mm）。
    #[serde(default)]
    pub group_wait_linear_end: f64,
    /// 长组等待与线性最大值（s）。
    #[serde(default)]
    pub group_wait_long_seconds: f64,
    /// 小面积涂胶段在低位（正常落笔高度）停留的秒数；`0` = 关（不输出 G4）。
    #[serde(default)]
    pub small_area_dwell_seconds: f64,
    /// 判「小面积段」的低位涂胶长度上限（mm）；`0` 按默认 2.0 处理。
    #[serde(default = "default_small_area_dwell_max_length")]
    pub small_area_dwell_max_length: f64,
    pub z_lift_height: f64,
    pub z_lift_height_first_layers: f64,
    pub inter_model_lift_height: f64,
    /// 向上抬升（离开支撑面）的 Z 速度（mm/s）；`0` 回落默认 70。
    #[serde(default = "default_glue_z_lift_speed")]
    pub z_lift_speed: f64,
    /// 下降到支撑面的 Z 速度（mm/s）；`0` = 跟随涂胶速度（兼容老 IR）。
    #[serde(default)]
    pub z_descend_speed: f64,
    /* ---- 预涂胶（2026-11-05）---- */
    /// 预涂胶速度档：`follow` / `glue` / `custom`（空串按 `follow`，见 `bed_glue::glue_feed_of`）。
    #[serde(default)]
    pub bed_glue_speed_mode: String,
    /// `custom` 档的速度（mm/s）。
    #[serde(default)]
    pub bed_glue_speed: f64,
    /// 段间横移速度档：同上三档。
    #[serde(default)]
    pub glue_travel_speed_mode: String,
    /// `custom` 档的段间横移速度（mm/s）。
    #[serde(default)]
    pub glue_travel_speed: f64,
    /// 涂胶前热床预热温度（°C）。
    #[serde(default)]
    pub bed_glue_preheat_temp: f64,
    /// 涂胶结束后等待秒数（0 = 不停）。
    #[serde(default)]
    pub bed_glue_wait_seconds: f64,
    /// 换笔脱层（z-hop）高度：只负责「离开刚打完的表面」，不是抬笔高度。
    #[serde(default = "default_swap_hop_height")]
    pub swap_hop_height: f64,
    pub z_comp_enabled: bool,
    pub z_comp_mode: String,
    pub z_comp_bed: ZCompCorners,
    pub z_comp_patch: ZCompCorners,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PrimeIr {
    /// 润笔方式：`off` / `repeat` / `tower`。
    pub mode: String,
    pub length: f64,
    /// 触发间隔高度（mm）：距上次涂胶累计高度达到此值，下一次涂胶触发润笔。
    pub trigger_height: f64,
    pub min_path_length: f64,
    pub per_model: bool,
    pub every_layer: bool,
    /// 塔上润笔提前层数（1~5）。
    pub advance_layers: i64,
    /// 旧归档 IR 的 `TriggerLayers`：只用于读旧 IR JSON 保留旧口径，不写出。
    #[serde(skip_serializing)]
    pub legacy_trigger_layers: i64,
}

impl<'de> Deserialize<'de> for PrimeIr {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error as _;
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct RawPrimeIr {
            #[serde(default)]
            mode: Option<String>,
            length: Option<f64>,
            #[serde(default)]
            trigger_height: Option<f64>,
            #[serde(default)]
            min_path_length: Option<f64>,
            #[serde(default)]
            per_model: Option<bool>,
            #[serde(default)]
            every_layer: Option<bool>,
            #[serde(default)]
            advance_layers: Option<i64>,
            #[serde(default)]
            enabled: Option<bool>,
            #[serde(default)]
            trigger_layers: Option<i64>,
        }
        let raw = RawPrimeIr::deserialize(deserializer)?;
        let length = raw.length.ok_or_else(|| D::Error::missing_field("Length"))?;
        let min_path_length = raw
            .min_path_length
            .ok_or_else(|| D::Error::missing_field("MinPathLength"))?;
        let per_model = raw
            .per_model
            .ok_or_else(|| D::Error::missing_field("PerModel"))?;
        let every_layer = raw
            .every_layer
            .ok_or_else(|| D::Error::missing_field("EveryLayer"))?;
        if let Some(mode) = raw.mode {
            Ok(PrimeIr {
                mode,
                length,
                trigger_height: raw
                    .trigger_height
                    .ok_or_else(|| D::Error::missing_field("TriggerHeight"))?,
                min_path_length,
                per_model,
                every_layer,
                advance_layers: raw
                    .advance_layers
                    .ok_or_else(|| D::Error::missing_field("AdvanceLayers"))?,
                legacy_trigger_layers: 0,
            })
        } else if let Some(enabled) = raw.enabled {
            Ok(PrimeIr {
                mode: if enabled { "repeat".into() } else { "off".into() },
                length,
                trigger_height: 0.0,
                min_path_length,
                per_model,
                every_layer,
                advance_layers: raw.advance_layers.unwrap_or(5),
                legacy_trigger_layers: raw.trigger_layers.unwrap_or(0),
            })
        } else {
            Err(D::Error::missing_field("Mode"))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SheathIr {
    pub base_expand: f64,
    pub wall_width: f64,
    pub enable_height: f64,
    pub converge_layers: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RibIr {
    pub extra_length: f64,
    pub width: f64,
    pub fillet_wall: bool,
    pub bottom_fill_style: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MachineIr {
    pub max_x: f64,
    pub min_x: f64,
    pub max_y: f64,
    pub min_y: f64,
    pub glue_max_y: f64,
    pub glue_min_y: f64,
    pub glue_max_x: f64,
    pub glue_min_x: f64,
    pub first_layer_height: f64,
    pub typical_layer_height: f64,
    pub nozzle_diameter: f64,
    pub travel_speed: f64,
    pub first_layer_speed: f64,
    pub wall_print_speed: f64,
    pub retract_length: f64,
    pub support_interface_speed: f64,
    pub tree_support: bool,
    pub min_support_interface_enabled: bool,
    pub machine_type: String,
    pub gcode_machine_type: String,
    #[serde(deserialize_with = "null_to_empty")]
    pub forbidden_zones: Vec<Polygon>,
}

/// 回抽 / 回填的默认进给速度（mm/s）。25 等于原来那句硬编码的 `F1500`。
pub const DEFAULT_E_SPEED_MM_PER_S: f64 = 25.0;

fn default_e_speed_mm_per_s() -> f64 {
    DEFAULT_E_SPEED_MM_PER_S
}

fn default_retract_at() -> String {
    "model".to_string()
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct GCodeIr {
    #[serde(rename = "MKPRetract")]
    pub mkp_retract: f64,
    #[serde(rename = "MKPExtrude")]
    pub mkp_extrude: f64,
    /// 回抽那一笔的进给速度（mm/s）。鼠标点在轴上：太快挤出机会咬料，太慢会挂丝。
    #[serde(rename = "MKPRetractSpeed", default = "default_e_speed_mm_per_s")]
    pub mkp_retract_speed: f64,
    /// 回填那一笔的进给速度（mm/s）。
    #[serde(rename = "MKPExtrudeSpeed", default = "default_e_speed_mm_per_s")]
    pub mkp_extrude_speed: f64,
    /// 回抽插在换笔的哪一刻：`model`（起飞前）/ `wait`（到达等待位、推入之前）/ `after_dock`。
    #[serde(rename = "MKPRetractAt", default = "default_retract_at")]
    pub mkp_retract_at: String,
    /// 回填量分摊到塔上的擦料移动里（一次挤完 vs 分摊）。
    #[serde(rename = "MKPExtrudeSpread", default)]
    pub mkp_extrude_spread: bool,
    pub refill_extrude_command: String,
    pub wait_for_drying_command: String,
    pub custom_gcode_e_ownership: bool,
}

impl Default for GCodeIr {
    fn default() -> Self {
        Self {
            mkp_retract: 0.0,
            mkp_extrude: 0.0,
            mkp_retract_speed: DEFAULT_E_SPEED_MM_PER_S,
            mkp_extrude_speed: DEFAULT_E_SPEED_MM_PER_S,
            mkp_retract_at: default_retract_at(),
            mkp_extrude_spread: false,
            refill_extrude_command: String::new(),
            wait_for_drying_command: String::new(),
            custom_gcode_e_ownership: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct FilamentIr {
    #[serde(rename = "Type")]
    pub filament_type: String,
    pub slicer: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SafetyIr {
    #[serde(rename = "L803LeakPrevent")]
    pub l803_leak_prevent: bool,
    pub disable_front_cover_alarm: bool,
    #[serde(rename = "Disable3rdLayerClogDetect")]
    pub disable_3rd_layer_clog_detect: bool,
    pub disable_timelapse: bool,
    pub unsafe_close: bool,
    pub allow_proceed: bool,
    #[serde(rename = "XYCalibration")]
    pub xy_calibration: String,
    #[serde(rename = "ZCalibration")]
    pub z_calibration: String,
    pub calibration_execution_mode: String,
    /// 第 7 盘独立 X 校准的精度选择（mm：0.2 / 0.5 / 1.0 / 2.0）；未选为 None（走档表默认）。
    /// 由钩子在用户选择后写入，生成器与结果说明都读它。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_calibration_precision: Option<f64>,
    /// V6 粗略校准板是否顺便测 Z 偏移（二选一问句的回答）：
    /// `Some(true)` = 测 Z（完整打完 + 中途插 Z 校准格子 + 擦料塔）；
    /// `Some(false)` = 仅粗略 XY 校准（打到 0.6mm 截断，走正常结束流程）；
    /// `None` = 未经此问句（非 V6 板 / 无人值守路径），既有行为不变。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v6_z_calibration: Option<bool>,
    pub is_calibration_mode: bool,
    /// **校准件按普通模型生成擦料塔**（2026-12-25）：这一趟是「中途插入」的一次性校准
    /// （`insertBeforeZ` 非空：`zoffset-ease` / `zoffset-ease2` / `xy-ease` / `xy-ring`）且开关
    /// `PrefsIr::calibration_tower_wipe_enabled` 开着时由 pipeline 置位 —— pass2 据此把
    /// 校准件当成普通模型走塔的生成链路（首层塔底 + 每层塔片）；常规校准恒为 `false`。
    #[serde(default)]
    pub calibration_tower: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MetaIr {
    pub preset_name: String,
    pub new_preset_name: String,
    pub update_date: String,
    pub current_selected_preset: String,
    pub mail: String,
    pub temp_z_offset_calibr: f64,
    pub temp_x_offset_calibr: f64,
    pub temp_y_offset_calibr: f64,
}

/// 底面涂胶块（pass1 生成、pass2 插入）。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct BottomGlueEntry {
    pub target_z: f64,
    #[serde(deserialize_with = "null_to_empty")]
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct StateIr {
    pub inconsistent_count: i64,
    pub this_layer_revitalization: bool,
    /// 距上一次涂胶累计的层高（mm）：达到润笔触发高度后的下一次涂胶做润笔。
    #[serde(skip)]
    pub prime_height_acc: f64,
    /// 当前模型层序号（`; Z_HEIGHT:` 计数 - 1，与 pass2 `layer_seq` 同口径）。
    #[serde(skip)]
    pub prime_layer_seq: usize,
    pub glue_bottom_enabled: bool,
    pub glue_bottom_dedup_mode: String,
    #[serde(deserialize_with = "null_to_empty")]
    pub bottom_glue_entries: Vec<BottomGlueEntry>,
    /// 原口径 map[float64]bool（JSON 字符串键）；导出时刻必为空，见
    /// tests/reference/README.md 的影子结构说明。
    #[serde(deserialize_with = "null_to_empty_map")]
    pub support_layer_z_set: std::collections::BTreeMap<String, bool>,
    pub current_fan_speed: f64,
    pub current_fan_speed_set: bool,
}

/// 顶层 IR —— 唯一业务真相源。`build()` 返回后即已合法、已归一化、已换算。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Ir {
    pub schema_version: i64,
    pub toolhead: ToolheadIr,
    pub wiping: WipingIr,
    pub tower: TowerIr,
    pub disk: DiskIr,
    pub ironing: IroningIr,
    pub glue: GlueIr,
    pub prime: PrimeIr,
    pub sheath: SheathIr,
    pub rib: RibIr,
    pub machine: MachineIr,
    #[serde(rename = "GCode")]
    pub gcode: GCodeIr,
    pub filament: FilamentIr,
    pub safety: SafetyIr,
    pub meta: MetaIr,
    pub state: StateIr,
    /// **警告的指代**（键 + 参数），不是渲好的句子：语言到了**读它的人**手上才定。
    ///
    /// 与 `_meta.json` 的 `errorKey` 同一条口径：存事实不存句子。老的做法是在
    /// 管线里就渲成字符串，于是执行记录里那句永远是写入那一刻的语言 —— 钩子由
    /// 切片器拉起、默认简体，日文 / 英文界面上翻旧记录就会冒中文。
    ///
    /// ★ 每一条都要在 `messages.toml` 里登记：渲的时候查不到会渲成
    ///   `［未登记的文案 …］`，一眼看得见（不返回空串）。
    #[serde(deserialize_with = "null_to_empty")]
    pub warnings: Vec<MessageRef>,
    #[serde(deserialize_with = "null_to_empty")]
    pub warning_diagnostics: Vec<Diagnostic>,
    /// **用户在设置页里点出来的那几档**（2026-10-17）。
    ///
    /// 与预设（`presets-local/*.toml`）分开：那一份说的是"这台机器的工艺"，
    /// 这一格说的是"用户想额外怎么做"（跳不跳震动检测、热床涂不涂胶……）。
    /// 预设里没有这个字段 ⇒ `default()`（全按出厂），旧预设照读。
    ///
    /// ★ 它是**应用偏好写进 IR 的落点**，不是预设的一部分：
    /// `runtime::postproc_prefs::apply_to_ir` 是唯一写入点。
    /// 名字带 `prefs` 是为了在 IR 里一眼看出"这不是工艺参数"。
    #[serde(default)]
    pub prefs: PrefsIr,

    /// **调试模式那一趟的动作参数**（2026-11-11）。
    ///
    /// `None` = 正常后处理。有值时 `pipeline::run` 在 Parse 之后直接走
    /// [`crate::pipeline::debug`]，只产出「文件头 → 抬 Z 段 → 落笔/收笔动作 → 文件尾」，
    /// 不预热、不清嘴、不打印模型。
    ///
    /// 它不来自预设：是切片时用户在那扇弹框里填的，只对本次生效，
    /// 所以带着 `skip_serializing_if` —— 正常那一趟的 IR 里连这个键都不出现。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug: Option<DebugIr>,
}

/// 一次调试运行的动作参数（见 [`Ir::debug`]）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct DebugIr {
    /// 驻点位：调试循环从这里出发，收口也回到这里。
    pub wait_x: f64,
    /// 驻点位的 Y。A 系列不用，留 0。
    pub wait_y: f64,
    /// 落笔等待位 X。`None` = 跟随驻点位。
    #[serde(default)]
    pub mount_wait_x: Option<f64>,
    /// 落笔等待位 Y。`None` = 跟随驻点位。
    #[serde(default)]
    pub mount_wait_y: Option<f64>,
    /// 落笔位。
    pub mount_x: f64,
    /// 收笔等待位 X。`None` = 跟随驻点位。
    #[serde(default)]
    pub unmount_wait_x: Option<f64>,
    /// 收笔等待位 Y。`None` = 跟随驻点位。
    #[serde(default)]
    pub unmount_wait_y: Option<f64>,
    /// 收笔位。
    pub unmount_x: f64,
    /// 动作行的移动速度（mm/min）。
    pub speed: f64,
    /// 要不要测落笔。
    pub test_mount: bool,
    /// 要不要测收笔。
    pub test_unmount: bool,
    /// 落笔位的 Y。`None` = 跟随落笔等待位（它又跟随驻点位）。
    #[serde(default)]
    pub mount_y: Option<f64>,
    /// 收笔位的 Y。`None` = 跟随收笔等待位。
    #[serde(default)]
    pub unmount_y: Option<f64>,
    /// **高级模式：整段动作块直接由用户写**（2026-11-11 作者：
    /// 「我有时候希望最后落点不是 20，而是我自己想要的落点」）。
    ///
    /// `Some` 且非空 ⇒ **完全替代** `action_block` 生成的那一段（含 `G28`）；
    /// `None` 或空白 ⇒ 按上面那些字段算。空行会被丢掉。
    #[serde(default)]
    pub custom_gcode: Option<String>,
    /// **到驻点 / 回驻点那一趟的速度**（mm/min）。只在 `use_travel_speed` 为真时用它。
    ///
    /// 原版模板里到驻点是 `F42000`、落笔是 `F{speed}` —— 两档本来就不一样
    /// （作者：「到驻点的速度和落笔收笔的速度不一样，模仿得一模一样」）。
    #[serde(default)]
    pub travel_speed: f64,
    /// 要不要用上面那个单独的驻点速度。`false` = 全用 `speed`（与改造前一致）。
    #[serde(default)]
    pub use_travel_speed: bool,
    /// **这一趟把「落笔→驻点→收笔→驻点」重复几遍**（2026-11-11 作者：「想多测几遍」）。
    ///
    /// `0` 与 `1` 等价（至少跑一遍）。头尾那两个驻点不参与重复 ——
    /// 那是"到位"与"回位"，不是被测的动作。
    #[serde(default)]
    pub repeat: u32,
    /// **每个动作到位后停几秒**：落笔位、收笔位各停一次（`G4 S<n>`）。
    ///
    /// `None` 或 `0` = 不停。开关与数值合成一格：拆成 bool + 数就会出现
    /// 「关着但记着 3 秒」这种要猜的状态。
    #[serde(default)]
    pub dwell_sec: Option<f64>,
    /// **要不要动 Y 轴**（2026-11-11）。
    ///
    /// A 系列的笔动作只走 X，Y 应当停在原地；P 系列要站到 `wait_y` 才有得撞。
    /// 所以不按机型猜（猜错就是把工具头横甩），交给用户显式勾：
    /// `false` = 全程不出现 Y，`true` = 到驻点时连 Y 一起去 `wait_y`。
    #[serde(default)]
    pub move_y: bool,
}

/// 用户偏好落到 IR 上的那几个开关（见 [`Ir::prefs`]）。
///
/// **全是"真改变切出来 G-code"的那几项**；界面形态（静默/GUI）与系统通知不在这里 ——
/// 它们不影响产物，只归客户端管。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PrefsIr {
    /// 支撑面下方一层也涂胶。
    pub glue_bottom_enabled: bool,
    /// **下方支撑余量（实验）**：涂胶段离笔下方支撑边界够远时就不抬高。
    #[serde(default)]
    pub under_support_enabled: bool,
    /// 下方支撑余量的阈值（mm），量程 0–2、出厂 0.5。
    #[serde(default)]
    pub under_support_mm: f64,
    /// 跳过 G-code 里的震动补偿校准检测（M970/M974）。
    pub skip_vibration_calibration: bool,
    /// **是否屏蔽收尾退料**（AMS / AMS lite / BMCU）：`true`（出厂）时收尾的退料与切丝段整段不写。
    ///
    /// 退料那一段是「切料 → 挤出 → 回抽」，要在热态喷嘴下才走得完。校准件为了不让
    /// 喷嘴滴料，会先把目标温度压到 30 °C，紧接着机器自己那段退料就会卡在加热等待上；
    /// 所以这一格为 `false` 时，校准块会被挪到退料之后，让退料趁热先跑完。
    pub suppress_ams_unload: bool,
    /// **直接校准不装料**：`direct_calibrate` 那一趟不打模型、校准全程不出料，
    /// 起始段那段「从 AMS 装料」（`M620 S<n>A` ~ `M621 S<n>A`）整段不写。
    ///
    /// 那一段含耗材判断、切料换号、加热到 250 与两次 50 mm 挤料，一到两分钟；
    /// 关掉这一档就按切片器原样装料。
    pub direct_skip_load: bool,
    /// **直接校准跳过调平**：`direct_calibrate` 时删掉起始段的 `;===== bed leveling =====`。
    ///
    /// 校准靠归零定位（`G28` / `G380` 一律保留），不用热床网格；省一次触板扫描。
    /// 关掉就保留调平。
    pub direct_skip_bed_leveling: bool,
    /// **收尾再收一次笔**：全部动作、打印、校准都做完，关电机之前把笔送回笔架。
    ///
    /// 复用开头那一块的机型表，只横移、**不归零、不碰 Z** —— 那时 Z 已在校准收尾的
    /// 高处，再动 Z 没有意义。另有一处抬 Z 在收尾最前（横移之前），见 `hooks`。
    pub end_stage_retract_enabled: bool,
    /// 开头插入收笔序列。
    pub begin_stage_retract_enabled: bool,
    /// 收笔时在原版抬 Z 之上再补抬的相对高度（mm）。
    pub begin_stage_retract_z_lift_mm: i64,
    /// **校准「切笔」的安全抬升量**（mm，量程 6–20、出厂 10）。
    ///
    /// 校准块的挂笔前 / 收笔前 / 进块前都抬到
    /// `first_layer_height + toolhead.z_offset + 这一格`，笔尖离板面恒等于它。
    /// 校准这条线**不接** `glue_z_lift_height` —— 那是涂胶那趟的账。
    pub calibration_safe_lift_mm: f64,
    /// Z 轴校准停留秒数。
    pub z_calibration_dwell_sec: i64,
    /// XY 轴校准停留秒数。
    pub xy_calibration_dwell_sec: i64,
    /// 热床预涂胶（危险，出厂关）。
    pub bed_glue_enabled: bool,
    /// 热床涂胶是只涂擦料塔位置（false）还是所有模型首层（true）。
    pub bed_glue_all_models: bool,
    /// 预涂胶走笔速度（mm/s，量程 5–100、出厂 30），始终生效。
    #[serde(default)]
    pub bed_glue_speed_mm_s: f64,
    /// 涂胶前热床预热温度（°C，量程 1–70、出厂 30），始终生效。
    #[serde(default)]
    pub bed_glue_preheat_temp_c: f64,
    /// 预涂胶完成后等待多久再开始第一层（秒）；0 = 不等待。
    #[serde(default)]
    pub bed_glue_wait_seconds: f64,
    /// **智能塔位置**（2026-11-04 换成三档）：模型与擦料塔相撞时怎么办。
    ///
    /// - [`TowerRelocateModeIr::Ask`]（**出厂档**，2026-11-04 作者定：软件装好就是"问"）：
    ///   停下来问一句（界面侧才有"问"这件事，无界面时与 `Off` 等价）；
    /// - [`TowerRelocateModeIr::Auto`]：直接挪到自动摆出来的位置、复检、跑完这一趟；
    /// - [`TowerRelocateModeIr::Off`]：撞了就按碰撞停下 —— 塔摆哪儿是用户 / 套餐定的，
    ///   内核不自作主张挪。
    ///
    /// **只改这一趟，不落盘**。
    ///
    /// ★ `#[serde(default)]`（2026-11-04）：这一格是**客户端偏好**，不是 `.toml`
    ///   结构的一部分 —— 本仓真预设与 `preset` 解析器都没有这个键，手写的测试夹具
    ///   也不该被迫带上它。缺键 ⇒ 出厂 `Ask`（与 [`PrefsIr::default`] 同一个值，
    ///   不在这里另写一份字面量）。
    #[serde(default)]
    pub auto_tower_position: TowerRelocateModeIr,
    /// **校准打擦料塔**：中途插入式一次性校准（`insertBeforeZ` 档：`zoffset-ease` /
    /// `zoffset-ease2` / `xy-ease` / `xy-ring`）是否照普通模型从第一层起生成擦料塔（塔底 + 各层塔片）。
    /// 出厂 `true`（`presets/client-defaults.toml` 的 `CalibrationTowerWipeEnabled`）；
    /// 常规独立校准档（无 `insertBeforeZ`）不受这一格影响。
    ///
    /// ★ `#[serde(default = "default_calibration_tower_wipe_enabled")]`：这一格是
    ///   客户端偏好，不是预设 `.toml` 结构的一部分 —— 旧 IR 夹具 / 手写配置不带这一格时
    ///   按出厂（开）解析，缺键不许当关。
    #[serde(default = "default_calibration_tower_wipe_enabled")]
    pub calibration_tower_wipe_enabled: bool,
}

/// `PrefsIr::calibration_tower_wipe_enabled` 的缺键缺省：出厂**开**
/// （与 `presets/client-defaults.toml` 的 `CalibrationTowerWipeEnabled = true` 同值，
/// 判据 `postproc_prefs::tests::the_two_default_sets_agree` 咬着两边）。
fn default_calibration_tower_wipe_enabled() -> bool {
    true
}

impl Default for PrefsIr {
    /// 出厂档 —— 来自 [`client_prefs_default`]（`presets/client-defaults.toml`）。
    ///
    /// 客户端 `runtime::app_state` 读的是同一份，所以两处不会再各写一套字面量；
    /// 判据 `default_prefs_match_the_client_defaults` 仍留着，咬住「别有人又写回去」。
    fn default() -> Self {
        *client_prefs_default()
    }
}

/// `presets/client-defaults.toml` → 出厂偏好（进程内只解析一次）。
///
/// 缺字段 / 语法错直接 panic：出厂值读不出来时**不许**拿别的值顶上 ——
/// 那会让「设置页写着 A、切出来是 B」变成没人能解释的事。
///
/// 文件随源码进二进制（`include_str!`），改了重编即可生效。
pub fn client_prefs_default() -> &'static PrefsIr {
    static CELL: std::sync::OnceLock<PrefsIr> = std::sync::OnceLock::new();
    CELL.get_or_init(|| {
        /// 配置文件外形（`[Prefs]` 段与 `mkpse-pp` 的配置同一套键名）
        #[derive(Deserialize)]
        struct DefaultsFile {
            #[serde(rename = "Prefs")]
            prefs: PrefsIr,
        }
        const RAW: &str = include_str!("../../../../presets/client-defaults.toml");
        let file: DefaultsFile = toml::from_str(RAW)
            .expect("presets/client-defaults.toml 必须能解析（客户端偏好出厂值的唯一源）");
        file.prefs
    })
}

/// 「模型与擦料塔相撞时怎么办」三档 —— 内核这一侧的镜像。
///
/// ★ 与客户端 `runtime::app_state::TowerRelocateMode` **一一对应、默认一致**
///   （判据 `postproc_prefs::tests::the_two_default_sets_agree` 咬着）。
///   内核不许反向依赖客户端，所以两份 + 一条判据 —— 与 [`PrefsIr`] 其它格同一条理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TowerRelocateModeIr {
    /// 关：撞了就按碰撞停下
    Off,
    /// 开：直接挪塔、复检、跑完（**不问**）
    Auto,
    /// 问：停下来问人（那件事住在界面侧）—— **出厂档**（2026-11-04 作者：装好就是"问"）
    #[default]
    Ask,
}

#[cfg(test)]
mod prime_ir_compat_tests {
    use super::*;

    #[test]
    fn legacy_priming_ir_keeps_layer_trigger() {
        let raw = r#"{
            "Enabled": true,
            "Length": 100,
            "TriggerLayers": 30,
            "MinPathLength": 5,
            "PerModel": false,
            "EveryLayer": false
        }"#;
        let ir: PrimeIr = serde_json::from_str(raw).expect("旧归档 IR 必须可读");
        assert_eq!(ir.mode, "repeat");
        assert_eq!(ir.legacy_trigger_layers, 30);
        assert_eq!(ir.trigger_height, 0.0);
        assert_eq!(ir.advance_layers, 5);

        let off: PrimeIr = serde_json::from_str(
            r#"{"Enabled":false,"Length":100,"TriggerLayers":30,"MinPathLength":5,"PerModel":false,"EveryLayer":false}"#,
        )
        .unwrap();
        assert_eq!(off.mode, "off");
    }

    #[test]
    fn new_priming_ir_round_trips_without_legacy_keys() {
        let ir = PrimeIr {
            mode: "tower".into(),
            length: 80.0,
            trigger_height: 10.0,
            min_path_length: 5.0,
            per_model: false,
            every_layer: false,
            advance_layers: 4,
            legacy_trigger_layers: 30,
        };
        let out = serde_json::to_string(&ir).unwrap();
        assert!(!out.contains("Enabled"));
        assert!(!out.contains("TriggerLayers"));
        assert!(out.contains("\"Mode\":\"tower\""));
        assert!(out.contains("\"TriggerHeight\":10.0"));
        assert!(out.contains("\"AdvanceLayers\":4"));
        let back: PrimeIr = serde_json::from_str(&out).unwrap();
        assert_eq!(back.mode, "tower");
        assert_eq!(back.trigger_height, 10.0);
        assert_eq!(back.advance_layers, 4);
        assert_eq!(back.legacy_trigger_layers, 0);
    }

    #[test]
    fn missing_priming_keys_still_fail() {
        let err = serde_json::from_str::<PrimeIr>(
            r#"{"Length":100,"MinPathLength":5,"PerModel":false,"EveryLayer":false}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("Mode"), "{err}");
        let err = serde_json::from_str::<PrimeIr>(
            r#"{"Mode":"repeat","Length":100,"MinPathLength":5,"PerModel":false,"EveryLayer":false}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("TriggerHeight"), "{err}");
    }
}
