//! 校准模型档 —— 校准图案的几何与判据口径，由 `presets/calibration_models.toml`
//! 一份数据文件驱动。
//!
//! # 为什么要有它
//!
//! 这些数原来写死在 `postproc/disk/calibration.rs` 的常量里（`Z_PATTERN_MODEL_WIDTH`
//! = 119.58、`Z_PATTERN_MODEL_HEIGHT` = 13.063、`Z_PATTERN_OFFSET_X/Y` = 0.079 / 3.755、
//! 方块间距 11.0、XY 图案那七个偏移……）。于是「同一台机器换一块校准板」= 改代码重发版。
//! 现在：**加模型 = 往 `presets/calibration_models.toml` 加一条**，代码一行不动。
//!
//! # 谁读它
//!
//! 后处理那一趟（[`crate::postproc::disk::calibration`]）：尺寸校验的标称外形、
//! 图案基准偏移、XY 模板偏移、质心旋转判据的期望，四处都从这里取。
//!
//! 装载跟着机型表走：`load_presets_dir` 顺手读它，随
//! [`crate::postproc::machine_dims::install`] 一起进程级装一次。不另造一份路径依赖，
//! 也不另开一个进程级 `OnceLock`。
//!
//! # 坏了会怎样
//!
//! `deny_unknown_fields` + 逐档校验：字段名敲错、mode 不认识、该 mode 要用的数缺了
//! （ZOffset 缺 `datumY`、XY 缺 `pattern`……）= 装载期**硬错**，带文件名与档 id。
//! 不静默退化成 0.0 —— 那会让一个错尺寸混进认档，把「模型被缩放」这种真问题盖掉
//! （口径与 `diag/messages.rs` 那条一致：坏就让它看得见）。

use serde::Deserialize;
use std::path::Path;

/// 默认容差（mm）。切片器的挤出宽度会让包围盒有零点几毫米抖动，
/// 卡太死会把正常模型拦下来 —— 与 `generator_new.go` 的两道检测同值。
const DEFAULT_TOLERANCE: f64 = 0.5;

fn default_tolerance() -> f64 {
    DEFAULT_TOLERANCE
}

/// 一档校准模型。字段名与表里的键一一对应（camelCase）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelProfile {
    /// 档位 id（唯一）。报错、判据、前端选版都用它。
    pub id: String,
    /// **这一档服务哪些身份**（`ZOffset` / `Precise` / `Rough` / `Repetition`）。
    ///
    /// 2026-10-18 从单个分组字符串改成数组，理由有两条：
    /// 1. `Precise` 与 `Rough` 是**两种不同的校准模式**，只是碰巧共用同一块 50.5×50.5
    ///    的板。原来把它们归并成 `XY` 之后，身份层就没法区分这两种校准了；
    /// 2. 将来某一档可能服务多个身份（同一块板做两种校准），也可能同一个身份挂多档
    ///    （Z 校准已有旧版与加长版）—— 两个方向都只需要动这份表。
    ///
    /// 值必须能被 [`crate::postproc::calibration::parse_mode_id`] 认出来，装载期校验。
    pub mode: Vec<String>,
    /// catalog 里的模型资产 id（`presets/assets.toml` 那条）。可缺省。
    #[serde(default)]
    pub asset: Option<String>,
    /// 标称外形宽 / 高（**切片后实测**口径，即打印区网格 − 一个挤出宽度内缩）。
    /// `0.0` = 这一档不参与尺寸校验（Repetition）。
    #[serde(default)]
    pub footprint_w: f64,
    #[serde(default)]
    pub footprint_h: f64,
    /// 尺寸匹配容差：两轴各自比，都落在容差内才算命中。
    #[serde(default = "default_tolerance")]
    pub tolerance: f64,
    /// 图案基准（相对打印区包围盒**左下角**的毫米偏移）。
    #[serde(default)]
    pub datum_x: f64,
    #[serde(default)]
    pub datum_y: f64,
    /// 3MF 网格最小角 → 打印区包围盒左下角的偏移（Δ = model_bbox.min − mesh_min）。
    /// 后处理运行时从 G-code 量 `model_bbox`，不需要这两项；工作台顶视用它把档表坐标
    /// 换算到网格归零坐标系，使显示的涂胶格子与后处理实际落点逐毫米一致。
    #[serde(default)]
    pub mesh_datum_x: f64,
    #[serde(default)]
    pub mesh_datum_y: f64,
    /// Z 方块梯子的间距 / 个数。
    #[serde(default)]
    pub square_spacing: f64,
    #[serde(default)]
    pub square_count: usize,
    /// XY 图案的七个模板偏移（只有 `XY` 档要写）。
    #[serde(default)]
    pub pattern: Option<XyPattern>,
    /// 可参数化涂胶布局（2026-12-24，EASE2 用）。缺省 = 沿用旧固定
    /// `Z_OFFSET_SING_LINES` 单排逻辑（旧 ZOffset / EASE1 逐字节不变）。
    #[serde(default)]
    pub glue: Option<GlueConfig>,
    /// 质心旋转判据的期望。**必填**：缺了它这一档就没法判旋转，
    /// 而"悄悄不判"比"报一条看不太懂的错"更坏。
    pub centroid: CentroidExpect,
    /// 打印中途插校准块的层高阈值：首个 `; Z_HEIGHT: > 该值` 的层之前插。
    ///
    /// `None`（默认）= 现行口径：校准块插在文件尾（退料段之后 / `; filament end` 处）。
    /// 有值 = 这一档的模型要先打完前半截（比如支撑/底板到该高度），
    /// 原地执行一次涂胶校准，再继续打剩下的层。
    #[serde(default)]
    pub insert_before_z: Option<f64>,
    /// 涂胶校准各轮之间不写 `G4` 停留（连续涂）。默认 `false` = 按停留秒数设置。
    #[serde(default)]
    pub no_dwell: bool,
    /// **运行时来源标签**（2026-12-24，档表历史池）：这一档来自哪一份档表。
    ///
    /// `#[serde(skip)]` —— 不进 TOML、不参与解析，不影响 `deny_unknown_fields`；
    /// 由宿主在把多份档表装进候选池时注入，`find_profile` 命中的档自带此标签，
    /// 于是「这一趟认的是哪一版档表」随命中结果一路带出。出厂解析恒为 `None`。
    #[serde(skip, default)]
    pub table_tag: Option<TableTag>,
}

/// 档表里某一档的**运行时来源**（不写进 TOML）。
///
/// `source` 取值：`bundled` = 出厂份、`ota-latest` = 当前 OTA 最新份、
/// `ota-history` = 历史 OTA 份。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableTag {
    pub source: &'static str,
    /// 这份档表的 sha256（用于报告与日志核对）。
    pub sha256: String,
    /// 取回日期时间标签（本地时间，出厂份为 `None`）。
    pub date_label: Option<String>,
    /// 候选池排序：0 = 最新，越大越旧；同分命中时小的优先。
    pub order: usize,
}

impl ModelProfile {
    /// 这一档要不要参与尺寸认档。`Repetition` 的 L 形件没有标称外形 ⇒ 不参与。
    pub fn has_footprint(&self) -> bool {
        self.footprint_w > 0.0 && self.footprint_h > 0.0
    }

    /// 这一档服务 `identity` 这个身份吗（身份串是 `mode_to_calibration_string` 那四个）。
    ///
    /// 这就是原先 `mode_group()` 干的事，但**只做包含判断、不做归并**：
    /// 一块板服务 `Precise` 与 `Rough` 两个身份时，在表里写
    /// `mode = ['Precise', 'Rough']` —— 谁服务谁写在数据里，代码里没有那张对照表。
    pub fn serves(&self, identity: &str) -> bool {
        self.mode.iter().any(|m| m.eq_ignore_ascii_case(identity))
    }

    /// 这一档是否**不做尺寸校验**（`Repetition`：L 形件没有标称外形）。
    ///
    /// 判断依据仍然是"没有外形"，不靠身份名 —— 免得将来某个身份既没有外形又要校验。
    pub fn skips_size_check(&self) -> bool {
        !self.has_footprint()
    }

    /// 这一档是不是「打印中途插校准」：`insertBeforeZ` 有值。
    pub fn inserts_midprint(&self) -> bool {
        self.insert_before_z.is_some()
    }
}

/// XY 图案模板（原 `XY_PATTERN_*` 七个常量）。全部是相对包围盒左下角的偏移。
///
/// 下面四个可选走法字段全部带默认值：不写就是旧口径，旧档逐字节不变。
///
/// ★ 2026-12-25：`strokes` 非空时按逐条线清单画（xy-ease 的 20 条线）；此时旧的
/// 七个偏移模板（`lineSpacing` 等）可不写，也不再参与生成。旧档（`xy-square-50/55`）
/// 仍写那七个偏移、不写 `strokes`，走原模板分支（输出逐字节不变）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct XyPattern {
    /// 旧模板：线间距（`strokes` 非空时不写）。
    #[serde(default)]
    pub line_spacing: Option<f64>,
    #[serde(default)]
    pub h_line_offset_y: Option<f64>,
    #[serde(default)]
    pub h_line_start_x: Option<f64>,
    #[serde(default)]
    pub h_line_end_x: Option<f64>,
    #[serde(default)]
    pub v_line_offset_x: Option<f64>,
    #[serde(default)]
    pub v_line_start_y: Option<f64>,
    #[serde(default)]
    pub v_line_end_y: Option<f64>,
    /// 线条清单（相对模型包围盒左下角，mm）。非空 ⇒ 按它逐条画，不走旧七偏移模板。
    #[serde(default)]
    pub strokes: Vec<XyStroke>,
    /// 圆环阵列（9×9 一次性 XY 校准）。有值 ⇒ 按圆环阵列画，`strokes` 必须为空。
    #[serde(default)]
    pub ring_grid: Option<RingGrid>,
    /// 矩形涂胶（第 7 盘独立 X 校准：双周圈 + 45° 之字填充）。与 `strokes` / `ringGrid` 互斥。
    #[serde(default)]
    pub rect_glue: Option<RectGlue>,
    /// 抬笔高度（mm，叠加在 `insertBeforeZ + toolhead.z_offset` 之上）。默认 3.0。
    ///
    /// 只看 `strokes` 分支；旧模板分支仍用写死的 `first_layer_height + 3.0`（逐字节不变）。
    #[serde(default = "default_xy_lift_z")]
    pub lift_z: f64,
    /// 落笔先竖直下到涂胶高度、再水平画，取代「X/Y 与 Z 同时插值」的斜降落笔。
    #[serde(default)]
    pub plunge_right_angle: bool,
    /// 每笔水平画到终点后再沿原线画回起点（一个来回），抬笔高度仍保在胶面上方。
    /// `stroke_offsets` 非空时忽略本字段，改由偏移列表展开多趟。
    #[serde(default)]
    pub round_trip: bool,
    /// 相对每条标准线的垂直偏移列表（mm），有序；元素个数即趟数。
    ///
    /// 垂直方向取行进方向的右手法线 `n = ((y2−y1)/L, −(x2−x1)/L)`：偶数下标沿原线
    /// 方向（过去）、奇数下标反向（回来），每趟端点 = 原端点 + `offset × n`，各趟之间
    /// 保持落笔衔接。空列表 ⇒ 回退到既有 `round_trip` 单线来回口径（旧档逐字节不变）。
    #[serde(default)]
    pub stroke_offsets: Vec<f64>,
    /// 落笔/涂胶进给速度（mm/s）。`0.0` = 沿用旧口径（`maxSpeed > 10` 时 `F300`）。
    ///
    /// `strokes` 分支不看这个：涂胶速度直接用用户「涂胶移动速度」（`toolhead.max_speed`）。
    #[serde(default)]
    pub stroke_speed_mm_s: f64,
    /// 涂胶 Z 的额外偏移（mm，正值抬笔、负值压低），叠加在首层 + toolhead + glue 之上。
    ///
    /// 仅旧模板分支使用；`strokes` 分支的胶面 Z 固定是 `insertBeforeZ + toolhead.z_offset − 0.1`。
    #[serde(default)]
    pub stroke_z_offset: f64,
    /// 线条清单坐标原点的基准偏移 X/Y（mm），相对 kernel 的 `model_bbox` 左下角。
    ///
    /// `strokes` 清单由工作台按 3MF 网格归零坐标编辑（原点=网格包围盒左下角），
    /// 而 `model_bbox` 是切片实测**挤出**包围盒左下角（几何再内缩半个线宽），
    /// 两者原点可能整体错开（EASE1 盘就是 -4.795 / -5.43）。落点公式：
    /// `model_bbox.min + datum + stroke`。缺省 0 = 旧口径，不影响旧档。
    #[serde(default)]
    pub datum_x: f64,
    #[serde(default)]
    pub datum_y: f64,
}

/// XY 线条清单里的一条线（相对模型包围盒左下角，mm；`x` 向右、`y` 向上）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct XyStroke {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

fn default_xy_lift_z() -> f64 {
    3.0
}

fn default_ring_offset_step() -> f64 {
    0.2
}

fn default_ring_segments() -> usize {
    24
}

fn default_ring_fill_gap() -> f64 {
    0.4
}

/// 圆环阵列（XY 一次性圆环校准）的排列顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingOrder {
    /// 最短路径：从起点最近邻 + 2-opt。
    #[default]
    Shortest,
    /// 逐行（row 0 → rows-1，每行 col 0 → columns-1）。
    Row,
    /// 逐列（col 0 → columns-1，每列 row 0 → rows-1）。
    Col,
}

/// 圆环阵列的起点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingStart {
    /// 最中间圆环（零偏移环）。
    #[default]
    Center,
    /// 第一个圆环（col 0, row 0）。
    First,
}

/// 圆环阵列参数（2026-12-26，wPlane.005 9×9 圆环 XY 校准）。
///
/// 坐标相对**模型包围盒左下角**（mm）；`centerX/centerY` 是阵列中心，
/// 圆环基中心 = 中心 + `(col - mid) * spacing` / `(row - mid) * spacing`；
/// 每个圆环的胶圈中心再叠加 `(col - mid) * offsetStepX` / `(row - mid) * offsetStepY`
/// （最中间圆环偏移为 0，其余按步距偏移）。`radius` 是胶圈半径（可调）。
/// `fillGap` 是内部填充间距（相邻螺旋圈之间的径向间距 mm）：`> 0` 时从外圈向内连续螺线填到圆心
/// （像实心胶点，而不是空圆环）；`fillGap = 0` 表示只画外圈一圈。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RingGrid {
    pub center_x: f64,
    pub center_y: f64,
    pub columns: usize,
    pub rows: usize,
    pub spacing: f64,
    pub radius: f64,
    #[serde(default = "default_ring_fill_gap")]
    pub fill_gap: f64,
    #[serde(default = "default_ring_offset_step")]
    pub offset_step_x: f64,
    #[serde(default = "default_ring_offset_step")]
    pub offset_step_y: f64,
    #[serde(default = "default_ring_segments")]
    pub segments: usize,
    #[serde(default)]
    pub order: RingOrder,
    #[serde(default)]
    pub start: RingStart,
}

/// 矩形涂胶参数（2026-12-27，第 7 盘独立 X 校准 `xoffset-rect`）。
///
/// 坐标为**模型网格归零后的局部 mm**。**中间矩形为基准**：`centerX/centerY` 是中间
/// 那颗矩形的中心（默认 71.75 / 13.5306，对齐模型/垫块中心）；左右按
/// `(i - 中心下标) × (pitch + offsetStep)` 对称展开，`pitch = 15` 是垫块中心距、
/// `offsetStep` 是每列相对垫块的偏移步距（后处理前由用户选择 0.2/0.5/1.0/2.0）。
/// `count` 是总槽位数（四档统一 9 格：中间 + 左 4 + 右 4）；`reserveRight` 为真时
/// 最右槽位先预留（只占位、不生成涂胶路径；按参照 STL：1.0/2.0 为 true）。
/// `rectW/rectH` 就是路径外框本身（10.679×21.674，不额外放大、不按线宽补偿）。
/// 内圈、填充区相对外框按 `loopInset` / `fillInset` 内缩，45° 之字填充沿边界步进 `fillStep`。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RectGlue {
    pub rect_w: f64,
    pub rect_h: f64,
    pub count: usize,
    pub center_x: f64,
    pub center_y: f64,
    pub pitch: f64,
    pub offset_step: f64,
    /// 最右槽位是否先预留（0.2 精度为 true：9 格布局只实际涂前 8 格）。
    #[serde(default)]
    pub reserve_right: bool,
    pub loop_inset: f64,
    pub fill_inset: f64,
    pub fill_step: f64,
}

/// 第 7 盘 X 校准的可选精度档（后处理问句与工作台共用同一套规则）。
///
/// 四档共用 9 槽位布局（中间 + 左 4 + 右 4），中位锚点固定；按四份参照 STL
/// (`带涂胶{0.5,1.0,2.0}.stl`)：0.2 / 0.5 九格全画；1.0 / 2.0 最右格预留不画。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XCalibrationLayout {
    pub precision: f64,
    /// 总槽位数（中间 + 左 4 + 右 4）：四档统一 9 格。
    pub slots: usize,
    /// 最右一格是否预留（1.0 / 2.0 为 true）。
    pub reserve_right: bool,
}

impl XCalibrationLayout {
    pub fn center_index(self) -> usize {
        self.slots.saturating_sub(1) / 2
    }

    /// 实际会生成涂胶路径的槽位数（预留的最右一格不计）。
    pub fn active_count(self) -> usize {
        self.slots.saturating_sub(usize::from(self.reserve_right))
    }

    /// 最左实际格相对中位的距离（mm）。
    pub fn max_left_offset(self) -> f64 {
        self.center_index() as f64 * self.precision
    }

    /// 最右实际格相对中位的距离（mm；预留时比左边少一格）。
    pub fn max_right_offset(self) -> f64 {
        (self.slots.saturating_sub(1 + self.center_index()) - usize::from(self.reserve_right))
            as f64
            * self.precision
    }

    /// 预留槽位相对中位的距离（mm）；不留时 None。
    pub fn reserved_offset(self) -> Option<f64> {
        self.reserve_right
            .then(|| (self.slots.saturating_sub(1 + self.center_index())) as f64 * self.precision)
    }
}

/// 精度档表（选项顺序：0.2 / 0.5 / 1.0 / 2.0）。
pub const X_CALIBRATION_LAYOUTS: [XCalibrationLayout; 4] = [
    XCalibrationLayout {
        precision: 0.2,
        slots: 9,
        reserve_right: false,
    },
    XCalibrationLayout {
        precision: 0.5,
        slots: 9,
        reserve_right: false,
    },
    XCalibrationLayout {
        precision: 1.0,
        slots: 9,
        reserve_right: true,
    },
    XCalibrationLayout {
        precision: 2.0,
        slots: 9,
        reserve_right: true,
    },
];

/// 按精度值取布局档；不是四档之一则 None。
pub fn x_calibration_layout(precision: f64) -> Option<XCalibrationLayout> {
    X_CALIBRATION_LAYOUTS
        .iter()
        .copied()
        .find(|l| (l.precision - precision).abs() < 1e-9)
}

/// 按用户选择的选项 id（"0.2" / "0.5" / "1.0" / "2.0"）取布局档。
pub fn x_calibration_layout_from_choice(id: &str) -> Option<XCalibrationLayout> {
    let p: f64 = id.trim().parse().ok()?;
    x_calibration_layout(p)
}

impl RectGlue {
    /// 把当前矩形参数套上用户所选的 X 校准精度（未选则用档里原值）。
    pub fn effective_for_precision(&self, precision: Option<f64>) -> Self {
        let mut out = self.clone();
        if let Some(layout) = precision.and_then(x_calibration_layout) {
            out.offset_step = layout.precision;
            out.count = layout.slots;
            out.reserve_right = layout.reserve_right;
        }
        out
    }
}

/// `strokeOffsets` 允许的趟数上限，防止异常输入把 G-code 放大到失控。
pub const MAX_STROKE_OFFSETS: usize = 16;

/// 可参数化涂胶布局（2026-12-24）。
///
/// 坐标全部相对**模型包围盒左下角**（mm）；Y 向上为正。
/// 每个方块内部按旧 `Z_OFFSET_SING_LINES` 的斜向蛇形模板等比填充到 `squareW × squareH`。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GlueConfig {
    /// 单个涂胶方块宽 / 高（正数，mm）。
    pub square_w: f64,
    pub square_h: f64,
    /// 全部排整体平移（mm）；`shift_y > 0` = 上移。
    #[serde(default)]
    pub shift_x: f64,
    #[serde(default)]
    pub shift_y: f64,
    /// 多排布局（EASE2：上排 +1.1..+0.2，下排 +0.1..-0.8）。
    pub rows: Vec<GlueRow>,
}

/// 一排涂胶方块：`count` 个方块沿 X 等距 `spacing`，每格高度偏移由 `offsets` 给出。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GlueRow {
    /// 第一个方块左下角（未加 `shiftX/shiftY`）。
    pub x: f64,
    pub y: f64,
    pub spacing: f64,
    pub count: usize,
    /// 逐格高度偏移值（长度必须 == `count`）。
    pub offsets: Vec<f64>,
}

/// 质心旋转判据的期望（原 `check_rotation_by_centroid` 的那四个入参）。
///
/// 期望符号为 `0` 表示「这一轴没有期望」，不参与反向判定。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CentroidExpect {
    pub dx_sign: i32,
    pub dy_sign: i32,
    /// 偏移比（偏移 / 该轴尺寸）低于它就"判不出来就不判"。
    pub min_ratio: f64,
    /// 正方形模型（XY 板）：转 90° 的 BBox 看不出来，只有质心方向能判。
    pub square: bool,
}

/// 档表格式版本（OTA 用）：**本客户端能读到的最高版本**。
///
/// OTA 档表可以声明 `schemaVersion = N`；高于这个值就解析失败、整份回落出厂份，
/// 让旧客户端遇到新格式时不会静默按旧口径算错几何。出厂份不写这一格（= 1）。
pub const SCHEMA_VERSION: u32 = 1;

/// 表根：一个 `[[models]]` 数组，外加可选的 `schemaVersion`。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelsFile {
    #[serde(default)]
    schema_version: Option<u32>,
    #[serde(default)]
    models: Vec<ModelProfile>,
}

/// 认档结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProfileMatch<'a> {
    /// 同一朝向命中：尺寸对得上，用这一档的基准与判据。
    Direct(&'a ModelProfile),
    /// 宽高互换命中：疑似把板转了 90°。只有非正方形板看得出来
    /// （正方形板转 90° 的包围盒一模一样，得靠质心 —— 见 `CentroidExpect::square`）。
    Swapped(&'a ModelProfile),
}

/// 按实测包围盒认档 —— 把 `generator_new.go` 那两道尺寸检测（宽高互换 / 尺寸不符）
/// 泛化成「在已知档位里找一档」。
///
/// 判定顺序**不可重排**：先试同一朝向（命中就用它），再试宽高互换（命中即旋转）。
/// 顺序反了会把「摆放正确的另一种模型」误判成旋转。
///
/// 命中判定：两轴偏差都在该档 `tolerance` 内；多档同时命中时取偏差和最小的那一档。
/// 都不命中返回 `None` —— 由调用方报「尺寸已变化」并把已知档位列出来。
pub fn find_profile<'a>(
    profiles: &'a [ModelProfile],
    mode: &str,
    width: f64,
    height: f64,
) -> Option<ProfileMatch<'a>> {
    // `mode` 是身份串（`ZOffset` / `Precise` / `Rough` / `Repetition`）。
    // 空串 = 没有身份（普通模型）⇒ 一档都不参与，**不许按尺寸猜**。
    if mode.trim().is_empty() {
        return None;
    }

    // 没有标称外形的那一档不做尺寸校验 ⇒ 直接命中（Repetition 的 L 形件）。
    if let Some(p) = profiles
        .iter()
        .find(|p| p.serves(mode) && p.skips_size_check())
    {
        return Some(ProfileMatch::Direct(p));
    }

    let mut direct: Option<(f64, &ModelProfile)> = None;
    let mut swapped: Option<(f64, &ModelProfile)> = None;
    for p in profiles.iter().filter(|p| p.serves(mode)) {
        if !p.has_footprint() {
            continue;
        }
        let dw = (width - p.footprint_w).abs();
        let dh = (height - p.footprint_h).abs();
        if dw <= p.tolerance && dh <= p.tolerance {
            let score = dw + dh;
            if direct.is_none_or(|(s, _)| score < s) {
                direct = Some((score, p));
            }
        }
        if p.footprint_w != p.footprint_h {
            let sw = (width - p.footprint_h).abs();
            let sh = (height - p.footprint_w).abs();
            if sw <= p.tolerance && sh <= p.tolerance {
                let score = sw + sh;
                if swapped.is_none_or(|(s, _)| score < s) {
                    swapped = Some((score, p));
                }
            }
        }
    }

    direct
        .map(|(_, p)| ProfileMatch::Direct(p))
        .or_else(|| swapped.map(|(_, p)| ProfileMatch::Swapped(p)))
}

/// 认不出档时给用户看的清单：这一组我们认识哪些外形。
///
/// 认档失败只有两种可能 —— 模型被缩放，或者这是一块我们还没登记的板；
/// 把已知尺寸摆出来，两种都能自己看出来。
pub fn known_footprints(profiles: &[ModelProfile], mode: &str) -> String {
    let list: Vec<String> = profiles
        .iter()
        .filter(|p| p.serves(mode) && p.has_footprint())
        .map(|p| format!("{}={}x{}", p.id, p.footprint_w, p.footprint_h))
        .collect();
    if list.is_empty() {
        "（这个身份没有登记任何档位）".to_string()
    } else {
        list.join(" ")
    }
}

/// 按**实测外形**反推这是哪一块校准板（合并 3MF 之后用）。
///
/// 一个 3MF 只有**一条** `MKPSE:Calibration`（模型级 metadata）。把 Z 板与 XY 板
/// 合成一个文件之后，另一块板会读到错的身份 —— 实测外形能把它们分回来：
/// Z 板是 119.58×13.06 的长条、XY 板是 50.5×50.5 的方块，容差内不会串。
///
/// ★ **只在「3MF 已经说是校准件」时调**。普通模型永远不走这条 —— 否则一块
///   50.5×50.5 的普通方块就会被当成校准板，那正是本表头一直不许「按尺寸猜」的原因。
///
/// ★ **只分得开板型，分不开同板的两档**：`xy-square-50` 同时服务 `Precise` 与
///   `Rough`，命中它时给 `mode` 数组里排在最前面的那个。
pub fn detect_mode_by_size(
    profiles: &[ModelProfile],
    width: f64,
    height: f64,
) -> Option<crate::postproc::calibration::Mode> {
    find_profile_by_size(profiles, width, height)?
        .mode
        .first()
        .and_then(|m| crate::postproc::calibration::parse_mode_id(m))
}

/// 按实测外形找命中的那一档（宽高互换也算）。
///
/// 与 [`detect_mode_by_size`] 同一判据，区别是连档一起返回 —— 认板之后还要知道
/// 这一档的 id 与容差写进回执。
pub fn find_profile_by_size(
    profiles: &[ModelProfile],
    width: f64,
    height: f64,
) -> Option<&ModelProfile> {
    /* 宽高互换也算命中：板子在切片器里转 90° 时实测出来就是转过来的
     * （与 `find_profile` 的 `ProfileMatch::Swapped` 同一条规矩） */
    let hit = |p: &&ModelProfile, w: f64, h: f64| {
        p.has_footprint()
            && (p.footprint_w - w).abs() <= p.tolerance
            && (p.footprint_h - h).abs() <= p.tolerance
    };
    profiles
        .iter()
        .find(|p| hit(p, width, height) || hit(p, height, width))
}

/// 「这一盘是什么校准件」的判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibVerdict {
    /// 普通模型 —— 按正常后处理跑，弹不出校准问句。
    NotCalibration,
    /// 是校准件，按这一档跑。
    Calibration(crate::postproc::calibration::Mode),
    /// **强制校准模式开着、但外形对不上任何一块板** —— 调用方必须停下（不许静默降级成普通模型）。
    Unrecognized,
    /// **3MF 带着校准身份、但这一盘外形不是任何一块校准板** —— 调用方问用户要不要按普通模型继续。
    NotCalibrationModel,
}

/// 盘中认出来的一块校准板：模式 + 它自己的包围盒与质心。
///
/// 包围盒必须是**这一块自己的** —— 第 7 步的形变检测与第 10 步的图案落点都按它算，
/// 拿整盘的合并盒子会让两块都报 `E_CAL_MISMATCH_002`。
#[derive(Debug, Clone, PartialEq)]
pub struct PlateMatch {
    pub mode: crate::postproc::calibration::Mode,
    pub label: String,
    pub bbox: crate::postproc::disk::BBox,
    pub centroid: crate::postproc::disk::CentroidResult,
    pub profile_id: String,
    pub tolerance: f64,
    /// 实测外形（宽, 高），写回执用。
    pub measured: (f64, f64),
    /// 命中档所属那份档表的运行时来源（档表历史池，2026-12-24）；出厂解析为 `None`。
    pub table_tag: Option<TableTag>,
}

/// 逐段认板：命中档的留下，按 **Z → XY → 其他** 排序；同一模式只留第一块。
///
/// 一块都没命中 ⇒ 空列表，由 [`decide_calibrations`] 决定是「不是校准件」还是
/// 「校准文件里不是校准板」。
pub fn detect_plates(lines: &[String], profiles: &[ModelProfile]) -> Vec<PlateMatch> {
    use crate::postproc::calibration::{Mode, mode_to_calibration_string};

    let mut out: Vec<PlateMatch> = Vec::new();
    for seg in crate::postproc::disk::segment_objects(lines) {
        let w = seg.bbox.x_max - seg.bbox.x_min;
        let h = seg.bbox.y_max - seg.bbox.y_min;
        let Some(profile) = find_profile_by_size(profiles, w, h) else {
            continue;
        };
        let Some(mode) = profile
            .mode
            .first()
            .and_then(|m| crate::postproc::calibration::parse_mode_id(m))
        else {
            continue;
        };
        if out.iter().any(|x| x.mode == mode) {
            tracing::warn!(
                label = %seg.label,
                mode = mode_to_calibration_string(mode),
                "同一盘里两块同型校准板，只跑第一块"
            );
            continue;
        }
        out.push(PlateMatch {
            mode,
            label: seg.label,
            bbox: seg.bbox,
            centroid: seg.centroid,
            profile_id: profile.id.clone(),
            tolerance: profile.tolerance,
            measured: (w, h),
            table_tag: profile.table_tag.clone(),
        });
    }
    out.sort_by_key(|m| match m.mode {
        Mode::ZOffset => 0,
        Mode::XOffset => 1,
        Mode::XyPrecise | Mode::XyRough => 2,
        _ => 3,
    });
    out
}

/// 多块定案的结果（[`CalibVerdict`] 的列表版）。
#[derive(Debug, Clone, PartialEq)]
pub enum CalibVerdicts {
    /// 普通模型 —— 按正常后处理跑。
    NotCalibration,
    /// 是校准件，按这些模式**依次**跑（顺序已排好：Z 先、XY 后）。
    Calibrations(Vec<crate::postproc::calibration::Mode>),
    /// 强制校准模式开着、但外形对不上任何一块板 —— 调用方必须停下。
    Unrecognized,
    /// 3MF 带着校准身份、但没有一块外形是校准板 —— 调用方问用户。
    NotCalibrationModel,
}

impl CalibVerdicts {
    /// 定案的模式列表（只有 [`CalibVerdicts::Calibrations`] 非空）。
    pub fn modes(&self) -> &[crate::postproc::calibration::Mode] {
        match self {
            CalibVerdicts::Calibrations(list) => list,
            _ => &[],
        }
    }
}

/// 身份 + 分段外形一起定案（多块版）。
///
/// - `force`：不看身份，只看分段外形；一块都没命中 ⇒ [`CalibVerdicts::Unrecognized`]。
/// - 身份 `Combined`：这一盘可能是多块校准件；命中 ≥1 块就按列表跑，一块都没命中 ⇒
///   [`CalibVerdicts::NotCalibrationModel`]（继续问「要不要强制打印」）。
/// - 身份是具体某一档：有分段就按分段（`Precise` / `Rough` 用身份定），没有分段就退回
///   整盘外形纠正，与原单值口径一致。
/// - 没有身份：普通模型，分段再像也不认。
pub fn decide_calibrations(
    force: bool,
    marker: crate::postproc::calibration::Mode,
    plates: &[PlateMatch],
    overall: Option<(f64, f64)>,
    profiles: &[ModelProfile],
) -> CalibVerdicts {
    use crate::postproc::calibration::{Mode, is_any};

    let modes = |plates: &[PlateMatch]| -> Vec<Mode> { plates.iter().map(|p| p.mode).collect() };
    /* 单块盘**没有**按对象分段标记：Bambu 单对象切片不写
     * `; start printing object`，这时只能退回整盘外形（旧口径）。 */
    let by_overall = || overall.and_then(|(w, h)| detect_mode_by_size(profiles, w, h));

    if force {
        if !plates.is_empty() {
            return CalibVerdicts::Calibrations(modes(plates));
        }
        return match by_overall() {
            Some(m) => CalibVerdicts::Calibrations(vec![m]),
            None => CalibVerdicts::Unrecognized,
        };
    }
    if marker == Mode::Combined {
        if !plates.is_empty() {
            return CalibVerdicts::Calibrations(modes(plates));
        }
        return match by_overall() {
            Some(m) => CalibVerdicts::Calibrations(vec![m]),
            None => CalibVerdicts::NotCalibrationModel,
        };
    }
    if !is_any(marker) {
        return CalibVerdicts::NotCalibration;
    }
    if plates.is_empty() {
        let by_shape = overall.and_then(|(w, h)| detect_mode_by_size(profiles, w, h));
        return CalibVerdicts::Calibrations(vec![by_shape.unwrap_or(marker)]);
    }
    /* 身份只带「精度 / 粗」这一层信息：外形定「是不是 XY 板」，身份定是哪一档。 */
    let mut list = modes(plates);
    if matches!(marker, Mode::XyPrecise | Mode::XyRough) {
        for m in list.iter_mut() {
            if matches!(m, Mode::XyPrecise | Mode::XyRough) {
                *m = marker;
            }
        }
    }
    CalibVerdicts::Calibrations(list)
}

/// 身份定案：**强制开关 + 3MF 身份 + 实测外形** 三者一起说。
///
/// - `force == false`（出厂）：3MF 没有身份 ⇒ 普通模型；有具体身份 ⇒ 能按外形纠就纠，
///   纠不上就保持原判；身份是 `Combined` 而外形认不出档 ⇒ [`CalibVerdict::NotCalibrationModel`]。
/// - `force == true`：**不看身份**，只按外形；对不上任何一块板 ⇒ [`CalibVerdict::Unrecognized`]。
///
/// `size` 是 `(宽, 高)`（`disk::compute_bbox` 的实测值）。算不出来（`None`）在强制模式下
/// 与"对不上"同一条路 —— 没有外形就没有依据，不许猜。
pub fn decide_calibration(
    force: bool,
    marker: crate::postproc::calibration::Mode,
    size: Option<(f64, f64)>,
    profiles: &[ModelProfile],
) -> CalibVerdict {
    use crate::postproc::calibration::{Mode, is_any};

    let by_shape = size.and_then(|(w, h)| detect_mode_by_size(profiles, w, h));

    if force {
        return match by_shape {
            Some(m) => CalibVerdict::Calibration(m),
            None => CalibVerdict::Unrecognized,
        };
    }
    /* 合体文件（`Combined`）只说"这一盘是校准件"，具体哪一盘**必须**靠外形 ——
     * 认不出来时不许把 `Combined` 带进管线，也不静默当普通模型跑；由调用方问用户。 */
    if marker == Mode::Combined {
        return match by_shape {
            Some(m) => CalibVerdict::Calibration(m),
            None => CalibVerdict::NotCalibrationModel,
        };
    }
    if !is_any(marker) {
        return CalibVerdict::NotCalibration;
    }
    CalibVerdict::Calibration(by_shape.unwrap_or(marker))
}

/// 读 `presets/calibration_models.toml`。
///
/// 文件不存在由调用方决定（`machine_dims` 那边给 `None`）—— 这里只管这份文件本身
/// 能不能用：解析不了、一条都没有、字段缺、id 撞名，都是硬错，消息里带文件名与档 id。
pub fn load(path: &Path) -> Result<Vec<ModelProfile>, String> {
    let raw =
        std::fs::read_to_string(path).map_err(|e| format!("读不到 {}（{e}）", path.display()))?;
    parse(&raw, &path.display().to_string())
}

/// 从 TOML 正文解析档表；`where` 只用于报错，不参与解析。
///
/// 发布物把 `presets/calibration_models.toml` 编进二进制后走这一条——磁盘上没有 presets/。
pub fn parse(raw: &str, where_: &str) -> Result<Vec<ModelProfile>, String> {
    let file: ModelsFile = toml::from_str(raw).map_err(|e| format!("{where_} 解析失败：{e}"))?;
    if let Some(v) = file.schema_version
        && v > SCHEMA_VERSION
    {
        return Err(format!(
            "{where_} 的 schemaVersion={v} 高于本客户端支持的 {SCHEMA_VERSION} —— 整份不采用"
        ));
    }
    if file.models.is_empty() {
        return Err(format!(
            "{where_} 里一条 [[models]] 都没有 —— 这张表就是校准图案的来源，空表等于没有校准能力"
        ));
    }
    for p in &file.models {
        validate(p).map_err(|e| format!("{where_}：{e}"))?;
    }
    for (i, p) in file.models.iter().enumerate() {
        if file.models[..i].iter().any(|q| q.id == p.id) {
            return Err(format!(
                "{where_}：档 id '{}' 撞名 —— 报错与认档都靠 id 区分",
                p.id
            ));
        }
    }
    Ok(file.models)
}

/// 逐档校验：该 mode 要用的数必须在。
///
/// 「必填」不写进类型（那些字段跨 mode 共用），所以在这里逐 mode 点名 ——
/// 报出来的话必须直接说清是**哪一档缺哪个键**，否则改表的人得自己猜。
fn validate(p: &ModelProfile) -> Result<(), String> {
    if p.mode.is_empty() {
        return Err(format!(
            "档 '{}' 的 mode 是空数组 —— 至少要写一个身份（ZOffset / Precise / Rough / Repetition）",
            p.id
        ));
    }
    for m in &p.mode {
        if crate::postproc::calibration::parse_mode_id(m).is_none() {
            return Err(format!(
                "档 '{}' 的 mode '{}' 不认识 —— 只有 ZOffset / XOffset / Precise / Rough / Repetition \
                 （旧写法 'XY' 已废：Precise 与 Rough 是两个身份，同一块板就写 \
                 mode = ['Precise', 'Rough']）",
                p.id, m
            ));
        }
    }
    if !p.has_footprint() && !p.mode.iter().any(|m| m.eq_ignore_ascii_case("Repetition")) {
        return Err(format!(
            "档 '{}' 缺 footprintW/footprintH —— 只有 Repetition（L 形件）才可以没有标称外形",
            p.id
        ));
    }
    // XOffset 与 XY 档一样靠 footprint 认盘，不能缺外形。
    if p.mode.iter().any(|m| m.eq_ignore_ascii_case("XOffset")) && !p.has_footprint() {
        return Err(format!(
            "档 '{}' 缺 footprintW/footprintH —— X 校准档必须声明标称外形",
            p.id
        ));
    }
    if let Some(z) = p.insert_before_z
        && !(z.is_finite() && z > 0.0)
    {
        return Err(format!(
            "档 '{}' 的 insertBeforeZ 必须是正数（拿到 {z}）",
            p.id
        ));
    }
    // 逐身份点名要用的数：一块板服务两个身份时，两个身份要的键都得在。
    for m in &p.mode {
        let id = crate::postproc::calibration::parse_mode_id(m);
        match id {
            Some(crate::postproc::calibration::Mode::ZOffset) => {
                if p.glue.is_none() {
                    if p.datum_x == 0.0 || p.datum_y == 0.0 {
                        return Err(format!("档 '{}' 缺 datumX/datumY", p.id));
                    }
                    if p.square_count == 0 || p.square_spacing <= 0.0 {
                        return Err(format!("档 '{}' 缺 squareSpacing/squareCount", p.id));
                    }
                }
            }
            Some(crate::postproc::calibration::Mode::XOffset)
            | Some(crate::postproc::calibration::Mode::XyPrecise)
            | Some(crate::postproc::calibration::Mode::XyRough)
                if p.pattern.is_none() =>
            {
                return Err(format!(
                    "档 '{}' 缺 [models.pattern] —— 图案参数没有别的来源",
                    p.id
                ));
            }
            Some(crate::postproc::calibration::Mode::Repetition)
                if p.datum_x == 0.0 || p.datum_y == 0.0 =>
            {
                return Err(format!("档 '{}' 缺 datumX/datumY", p.id));
            }
            _ => {}
        }
    }
    if let Some(pat) = &p.pattern {
        validate_xy_pattern(p, pat)?;
    }
    if let Some(g) = &p.glue {
        validate_glue(p, g)?;
    }
    Ok(())
}

/// 校验 XY 图案：
/// - `strokes` 非空 ⇒ 逐条查有限数 / 起终点不重合；
/// - `strokes` 为空 ⇒ 旧模板的七个偏移一个都不能少，且都要有限数。
fn validate_xy_pattern(p: &ModelProfile, pat: &XyPattern) -> Result<(), String> {
    if !(pat.stroke_speed_mm_s.is_finite() && pat.stroke_speed_mm_s >= 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.strokeSpeedMmS 必须是非负有限数（拿到 {}）",
            p.id, pat.stroke_speed_mm_s
        ));
    }
    if !pat.stroke_z_offset.is_finite() {
        return Err(format!(
            "档 '{}' 的 pattern.strokeZOffset 必须是有限数（拿到 {}）",
            p.id, pat.stroke_z_offset
        ));
    }
    if !(pat.lift_z.is_finite() && pat.lift_z > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.liftZ 必须是正有限数（拿到 {}）",
            p.id, pat.lift_z
        ));
    }
    if !(pat.datum_x.is_finite() && pat.datum_y.is_finite()) {
        return Err(format!(
            "档 '{}' 的 pattern.datumX/datumY 必须是有限数（拿到 {}, {}）",
            p.id, pat.datum_x, pat.datum_y
        ));
    }
    if pat.stroke_offsets.len() > MAX_STROKE_OFFSETS {
        return Err(format!(
            "档 '{}' 的 pattern.strokeOffsets 最多 {} 趟（拿到 {}）",
            p.id,
            MAX_STROKE_OFFSETS,
            pat.stroke_offsets.len()
        ));
    }
    for (i, o) in pat.stroke_offsets.iter().enumerate() {
        if !o.is_finite() {
            return Err(format!(
                "档 '{}' 的 pattern.strokeOffsets[{i}] 必须是有限数（拿到 {o}）",
                p.id
            ));
        }
    }
    if let Some(rg) = &pat.ring_grid {
        validate_ring_grid(p, rg)?;
        if !pat.strokes.is_empty() {
            return Err(format!(
                "档 '{}' 同时写了 pattern.strokes 与 pattern.ringGrid —— 只能二选一",
                p.id
            ));
        }
    }
    if let Some(rgl) = &pat.rect_glue {
        validate_rect_glue(p, rgl)?;
        if !pat.strokes.is_empty() || pat.ring_grid.is_some() {
            return Err(format!(
                "档 '{}' 的 pattern.rectGlue 与 strokes / ringGrid 互斥 —— 只能选一种",
                p.id
            ));
        }
    }
    if pat.strokes.is_empty() {
        if pat.ring_grid.is_some() || pat.rect_glue.is_some() {
            return Ok(());
        }
        let old = [
            ("lineSpacing", pat.line_spacing),
            ("hLineOffsetY", pat.h_line_offset_y),
            ("hLineStartX", pat.h_line_start_x),
            ("hLineEndX", pat.h_line_end_x),
            ("vLineOffsetX", pat.v_line_offset_x),
            ("vLineStartY", pat.v_line_start_y),
            ("vLineEndY", pat.v_line_end_y),
        ];
        let missing: Vec<&str> = old
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| *k)
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "档 '{}' 缺 [models.pattern] 的 {} —— 不写 strokes 时旧七偏移一个都不能少",
                p.id,
                missing.join("/")
            ));
        }
        for (k, v) in old {
            let Some(v) = v else {
                unreachable!("上面已查过 None")
            };
            if !v.is_finite() {
                return Err(format!(
                    "档 '{}' 的 pattern.{k} 必须是有限数（拿到 {v}）",
                    p.id
                ));
            }
        }
    } else {
        for (i, s) in pat.strokes.iter().enumerate() {
            if !(s.x1.is_finite() && s.y1.is_finite() && s.x2.is_finite() && s.y2.is_finite()) {
                return Err(format!(
                    "档 '{}' 的 pattern.strokes[{i}] 坐标必须是有限数（拿到 {}, {}, {}, {}）",
                    p.id, s.x1, s.y1, s.x2, s.y2
                ));
            }
            if (s.x1 - s.x2).abs() < 1e-9 && (s.y1 - s.y2).abs() < 1e-9 {
                return Err(format!(
                    "档 '{}' 的 pattern.strokes[{i}] 起终点重合（({}, {})）—— 长度不能为 0",
                    p.id, s.x1, s.y1
                ));
            }
        }
    }
    Ok(())
}

/// 校验圆环阵列参数：字段坏必须硬错并点出档 id + 字段名。
fn validate_ring_grid(p: &ModelProfile, rg: &RingGrid) -> Result<(), String> {
    if !(rg.center_x.is_finite() && rg.center_y.is_finite()) {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.centerX/centerY 必须是有限数（拿到 {}, {}）",
            p.id, rg.center_x, rg.center_y
        ));
    }
    if rg.columns == 0 || rg.rows == 0 {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.columns/rows 必须是正整数（拿到 {}, {}）",
            p.id, rg.columns, rg.rows
        ));
    }
    if rg.columns > 64 || rg.rows > 64 {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.columns/rows 最多 64（拿到 {}, {}）",
            p.id, rg.columns, rg.rows
        ));
    }
    if !(rg.spacing.is_finite() && rg.spacing > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.spacing 必须是正数（拿到 {}）",
            p.id, rg.spacing
        ));
    }
    if !(rg.radius.is_finite() && rg.radius > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.radius 必须是正数（拿到 {}）",
            p.id, rg.radius
        ));
    }
    if !(rg.offset_step_x.is_finite() && rg.offset_step_y.is_finite()) {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.offsetStepX/offsetStepY 必须是有限数（拿到 {}, {}）",
            p.id, rg.offset_step_x, rg.offset_step_y
        ));
    }
    if !(3..=256).contains(&rg.segments) {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.segments 必须在 3..=256 之间（拿到 {}）",
            p.id, rg.segments
        ));
    }
    if !(rg.fill_gap.is_finite() && rg.fill_gap >= 0.0 && rg.fill_gap <= 50.0) {
        return Err(format!(
            "档 '{}' 的 pattern.ringGrid.fillGap 必须在 0..=50 之间（0 = 只画外圈；拿到 {}）",
            p.id, rg.fill_gap
        ));
    }
    Ok(())
}

/// 校验矩形涂胶配置：字段坏必须硬错并点出档 id + 字段名。
fn validate_rect_glue(p: &ModelProfile, g: &RectGlue) -> Result<(), String> {
    if !(g.rect_w.is_finite() && g.rect_w > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.rectW 必须是正数（拿到 {}）",
            p.id, g.rect_w
        ));
    }
    if !(g.rect_h.is_finite() && g.rect_h > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.rectH 必须是正数（拿到 {}）",
            p.id, g.rect_h
        ));
    }
    if g.count == 0 || g.count > 64 {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.count 必须在 1..=64（拿到 {}）",
            p.id, g.count
        ));
    }
    if !(g.center_x.is_finite() && g.center_y.is_finite()) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.centerX/centerY 必须是有限数（拿到 {}, {}）",
            p.id, g.center_x, g.center_y
        ));
    }
    if !(g.pitch.is_finite() && g.pitch > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.pitch 必须是正数（拿到 {}）",
            p.id, g.pitch
        ));
    }
    if !(g.offset_step.is_finite() && g.offset_step >= 0.0 && g.offset_step < 10.0) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.offsetStep 必须在 0..10 之间（拿到 {}）",
            p.id, g.offset_step
        ));
    }
    let half_min = g.rect_w.min(g.rect_h) / 2.0;
    if !(g.loop_inset.is_finite() && g.loop_inset >= 0.0 && g.loop_inset < half_min) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.loopInset 必须在 0..{half_min} 之间（拿到 {}）",
            p.id, g.loop_inset
        ));
    }
    if !(g.fill_inset.is_finite() && g.fill_inset >= 0.0 && g.fill_inset < half_min) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.fillInset 必须在 0..{half_min} 之间（拿到 {}）",
            p.id, g.fill_inset
        ));
    }
    if !(g.fill_step.is_finite() && g.fill_step > 0.0) {
        return Err(format!(
            "档 '{}' 的 pattern.rectGlue.fillStep 必须是正数（拿到 {}）",
            p.id, g.fill_step
        ));
    }
    Ok(())
}

/// 校验可参数化涂胶配置：字段坏必须硬错并点出档 id + 字段名。
fn validate_glue(p: &ModelProfile, g: &GlueConfig) -> Result<(), String> {
    if !(g.square_w.is_finite() && g.square_w > 0.0) {
        return Err(format!(
            "档 '{}' 的 glue.squareW 必须是正数（拿到 {}）",
            p.id, g.square_w
        ));
    }
    if !(g.square_h.is_finite() && g.square_h > 0.0) {
        return Err(format!(
            "档 '{}' 的 glue.squareH 必须是正数（拿到 {}）",
            p.id, g.square_h
        ));
    }
    if !(g.shift_x.is_finite() && g.shift_y.is_finite()) {
        return Err(format!(
            "档 '{}' 的 glue.shiftX/shiftY 必须是有限数（拿到 {}, {}）",
            p.id, g.shift_x, g.shift_y
        ));
    }
    if g.rows.is_empty() {
        return Err(format!(
            "档 '{}' 的 glue.rows 为空 —— 至少写一排涂胶方块",
            p.id
        ));
    }
    for (ri, row) in g.rows.iter().enumerate() {
        if !(row.x.is_finite() && row.y.is_finite()) {
            return Err(format!(
                "档 '{}' 的 glue.rows[{ri}].x/y 必须是有限数（拿到 {}, {}）",
                p.id, row.x, row.y
            ));
        }
        if !(row.spacing.is_finite() && row.spacing > 0.0) {
            return Err(format!(
                "档 '{}' 的 glue.rows[{ri}].spacing 必须是正数（拿到 {}）",
                p.id, row.spacing
            ));
        }
        if row.count == 0 {
            return Err(format!(
                "档 '{}' 的 glue.rows[{ri}].count 必须是正整数",
                p.id
            ));
        }
        if row.offsets.len() != row.count {
            return Err(format!(
                "档 '{}' 的 glue.rows[{ri}] count={} 与 offsets 个数 {} 不一致",
                p.id,
                row.count,
                row.offsets.len()
            ));
        }
        if let Some((ci, v)) = row.offsets.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(format!(
                "档 '{}' 的 glue.rows[{ri}].offsets[{ci}] 必须是有限数（拿到 {v}）",
                p.id
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, mode: &[&str], w: f64, h: f64) -> ModelProfile {
        ModelProfile {
            id: id.to_string(),
            mode: mode.iter().map(|m| m.to_string()).collect(),
            asset: None,
            footprint_w: w,
            footprint_h: h,
            tolerance: DEFAULT_TOLERANCE,
            datum_x: 0.079,
            datum_y: 3.755,
            mesh_datum_x: 0.0,
            mesh_datum_y: 0.0,
            square_spacing: 11.0,
            square_count: 11,
            pattern: None,
            glue: None,
            centroid: CentroidExpect {
                dx_sign: 1,
                dy_sign: 0,
                min_ratio: 0.01,
                square: false,
            },
            insert_before_z: None,
            no_dwell: false,
            table_tag: None,
        }
    }

    /// 生产清单那两档：同一个身份下按尺寸分得开。
    fn two_z_offsets() -> Vec<ModelProfile> {
        vec![
            profile("zoffset", &["ZOffset"], 119.58, 13.063),
            profile("zoffset-ext", &["ZOffset"], 119.58, 16.063),
        ]
    }

    /// 合并 3MF 之后靠**外形**把两块板分开：Z 板是长条、XY 板是方块。
    #[test]
    fn detect_mode_by_size_tells_the_plates_apart() {
        use crate::postproc::calibration::Mode;
        let ps = vec![
            profile("zoffset", &["ZOffset"], 119.58, 13.063),
            profile("xy-square-50", &["Precise", "Rough"], 50.5, 50.5),
        ];
        assert_eq!(detect_mode_by_size(&ps, 119.51, 13.06), Some(Mode::ZOffset));
        assert_eq!(
            detect_mode_by_size(&ps, 50.52, 50.49),
            Some(Mode::XyPrecise),
            "同板两档取表里排在前面的那个"
        );
        /* 板子转 90°：宽高互换也要认出来 */
        assert_eq!(detect_mode_by_size(&ps, 13.06, 119.51), Some(Mode::ZOffset));
        /* 都不像 ⇒ 不猜（普通模型、或一块没登记的板） */
        assert_eq!(detect_mode_by_size(&ps, 60.0, 60.0), None);
    }

    /// 身份定案的四种口径：关着不猜、开着只看外形、认不出与校准文件里不是校准模型分开报。
    #[test]
    fn decide_calibration_covers_all_four_verdicts() {
        use crate::postproc::calibration::Mode;
        let ps = vec![
            profile("zoffset", &["ZOffset"], 119.58, 13.063),
            profile("xy-square-50", &["Precise", "Rough"], 50.5, 50.5),
        ];
        let z = Some((119.58, 13.063));
        let xy = Some((50.5, 50.5));
        let unknown = Some((60.0, 60.0));

        /* 关着：没有身份 ⇒ 普通模型，外形再像也不认 */
        assert_eq!(
            decide_calibration(false, Mode::None, z, &ps),
            CalibVerdict::NotCalibration
        );
        /* 关着：有身份 ⇒ 外形能纠正（合并 3MF 里读到错身份的那一盘） */
        assert_eq!(
            decide_calibration(false, Mode::XyPrecise, z, &ps),
            CalibVerdict::Calibration(Mode::ZOffset)
        );
        /* 关着：外形纠不上 ⇒ 保持 3MF 那条原判 */
        assert_eq!(
            decide_calibration(false, Mode::XyPrecise, unknown, &ps),
            CalibVerdict::Calibration(Mode::XyPrecise)
        );
        /* 开着：不看身份，只看外形 */
        assert_eq!(
            decide_calibration(true, Mode::None, z, &ps),
            CalibVerdict::Calibration(Mode::ZOffset)
        );
        assert_eq!(
            decide_calibration(true, Mode::ZOffset, xy, &ps),
            CalibVerdict::Calibration(Mode::XyPrecise),
            "开着时连 3MF 那条也不看"
        );
        /* 开着：对不上 / 量不出外形 ⇒ 「不是校准件」，调用方停下 */
        assert_eq!(
            decide_calibration(true, Mode::None, unknown, &ps),
            CalibVerdict::Unrecognized
        );
        assert_eq!(
            decide_calibration(true, Mode::None, None, &ps),
            CalibVerdict::Unrecognized
        );

        /* 合体文件（`Combined`）：身份只说"这是校准件"，哪一盘**必须**靠外形 */
        assert_eq!(
            decide_calibration(false, Mode::Combined, z, &ps),
            CalibVerdict::Calibration(Mode::ZOffset)
        );
        assert_eq!(
            decide_calibration(false, Mode::Combined, xy, &ps),
            CalibVerdict::Calibration(Mode::XyPrecise)
        );
        assert_eq!(
            decide_calibration(false, Mode::Combined, unknown, &ps),
            CalibVerdict::NotCalibrationModel,
            "合体文件里不是校准模型 ⇒ 由调用方问用户按不按普通模型跑"
        );
        assert_eq!(
            decide_calibration(true, Mode::Combined, unknown, &ps),
            CalibVerdict::Unrecognized,
            "开着时认不出 ⇒ 停下，与 3MF 身份无关"
        );
    }

    #[test]
    fn old_model_hits_the_old_profile() {
        let ps = two_z_offsets();
        match find_profile(&ps, "ZOffset", 119.511, 13.055) {
            Some(ProfileMatch::Direct(p)) => assert_eq!(p.id, "zoffset"),
            other => panic!("旧模型没认到旧档: {other:?}"),
        }
    }

    /// 2026-10-18 真机那份：119.5111 × 16.0630 —— 必须落到延长版那一档。
    #[test]
    fn extended_model_hits_the_extended_profile() {
        let ps = two_z_offsets();
        match find_profile(&ps, "ZOffset", 119.5111, 16.0630) {
            Some(ProfileMatch::Direct(p)) => assert_eq!(p.id, "zoffset-ext"),
            other => panic!("新模型没认到新档: {other:?}"),
        }
    }

    /// 未知尺寸 ⇒ 不认档（调用方据此报「尺寸已变化」），清单要把两档都列出来。
    #[test]
    fn unknown_size_matches_nothing_and_lists_both() {
        let ps = two_z_offsets();
        assert!(find_profile(&ps, "ZOffset", 100.0, 16.0).is_none());
        let list = known_footprints(&ps, "ZOffset");
        assert!(list.contains("zoffset=119.58x13.063"), "{list}");
        assert!(list.contains("zoffset-ext=119.58x16.063"), "{list}");
    }

    /// 宽高互换 ⇒ `Swapped`（报旋转），而不是「尺寸已变化」。
    #[test]
    fn swapped_dimensions_are_reported_as_rotation() {
        let ps = vec![profile("zoffset", &["ZOffset"], 119.58, 13.063)];
        match find_profile(&ps, "ZOffset", 13.063, 119.58) {
            Some(ProfileMatch::Swapped(p)) => assert_eq!(p.id, "zoffset"),
            other => panic!("互换尺寸应判成旋转: {other:?}"),
        }
    }

    /// 正方形板（XY 50.5×50.5）看不出互换 —— 两条检测都不能命中，
    /// 方向只能靠质心（与 `generator_new.go` 同口径）。
    #[test]
    fn square_profile_never_matches_swapped() {
        let ps = vec![profile("xy-square-50", &["Precise", "Rough"], 50.5, 50.5)];
        assert!(matches!(
            find_profile(&ps, "Precise", 50.5, 50.5),
            Some(ProfileMatch::Direct(_))
        ));
        assert!(find_profile(&ps, "Rough", 50.5, 50.5).is_some());
        assert!(find_profile(&ps, "Rough", 40.0, 30.0).is_none());
    }

    /// 身份不串门：ZOffset 的档不会被 XY 的两个身份认走，空身份（普通模型）一档都不认。
    #[test]
    fn identities_do_not_cross() {
        let ps = two_z_offsets();
        assert!(find_profile(&ps, "Precise", 119.58, 13.063).is_none());
        assert!(find_profile(&ps, "Rough", 119.58, 13.063).is_none());
        assert!(find_profile(&ps, "", 119.58, 13.063).is_none());
        assert!(find_profile(&ps, "None", 119.58, 13.063).is_none());
    }

    /// **两个身份可以共用一个档**：`Precise` 与 `Rough` 是两种校准，但同一块板。
    /// 这就是原来 `mode_group()` 那张硬编码对照表被数据取代的地方。
    #[test]
    fn one_profile_can_serve_two_identities() {
        let ps = vec![profile("xy-square-50", &["Precise", "Rough"], 50.5, 50.5)];
        for identity in ["Precise", "Rough"] {
            match find_profile(&ps, identity, 50.5, 50.5) {
                Some(ProfileMatch::Direct(p)) => assert_eq!(p.id, "xy-square-50"),
                other => panic!("{identity} 应认到共用那块板: {other:?}"),
            }
        }
    }

    /// **一个身份可以挂多档**：Z 校准已有旧版与加长版，将来再加第三块也只是加一行。
    #[test]
    fn one_identity_can_have_many_profiles() {
        let mut ps = two_z_offsets();
        ps.push(profile("zoffset-v3", &["ZOffset"], 119.58, 19.0));
        for (h, want) in [
            (13.063, "zoffset"),
            (16.063, "zoffset-ext"),
            (19.0, "zoffset-v3"),
        ] {
            match find_profile(&ps, "ZOffset", 119.58, h) {
                Some(ProfileMatch::Direct(p)) => assert_eq!(p.id, want),
                other => panic!("高度 {h} 应认到 {want}: {other:?}"),
            }
        }
    }

    /// Repetition 没有标称外形 ⇒ 不做尺寸校验，无视尺寸直接命中。
    #[test]
    fn repetition_matches_without_size_check() {
        let ps = vec![profile("repetition", &["Repetition"], 0.0, 0.0)];
        match find_profile(&ps, "Repetition", 12.0, 34.0) {
            Some(ProfileMatch::Direct(p)) => assert_eq!(p.id, "repetition"),
            other => panic!("Repetition 应无视尺寸命中: {other:?}"),
        }
    }

    /// 旧写法 `mode = ['XY']` 必须被装载期拦住，并且说清该怎么改 ——
    /// 悄悄放行会让身份层重新长出 `XY` 这个不存在的模式。
    #[test]
    fn legacy_xy_mode_is_rejected_with_a_hint() {
        let p = profile("precise", &["XY"], 50.5, 50.5);
        let err = validate(&p).unwrap_err();
        assert!(err.contains("XY"), "{err}");
        assert!(err.contains("Precise"), "{err}");
    }

    /// 一块板服务两个身份时，**两个身份要的键都得在**：漏了 pattern 就算坏档。
    #[test]
    fn shared_profile_needs_the_keys_of_every_identity() {
        let p = profile("xy-square-50", &["Precise", "Rough"], 50.5, 50.5);
        let err = validate(&p).unwrap_err();
        assert!(err.contains("pattern"), "{err}");
    }

    /// 造一段对象区间：只给矩形四角的挤出点，包围盒就是这块板的实测外形。
    fn object_segment(label: &str, x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
        vec![
            format!("; start printing object, unique label id: {label}"),
            format!("G1 X{x:.3} Y{y:.3} E0.1"),
            format!("G1 X{:.3} Y{y:.3} E0.2", x + w),
            format!("G1 X{:.3} Y{:.3} E0.3", x + w, y + h),
            format!("G1 X{x:.3} Y{:.3} E0.4", y + h),
            format!("; stop printing object, unique label id: {label}"),
        ]
    }

    fn dual_plate_profiles() -> Vec<ModelProfile> {
        vec![
            profile("zoffset-ext", &["ZOffset"], 119.58, 15.272),
            profile("xy-square-55", &["Precise", "Rough"], 55.5, 55.5),
        ]
    }

    /// 一盘两块：按对象分段各认一块，Z 排在 XY 前面。
    #[test]
    fn detect_plates_reads_two_plates_apart() {
        use crate::postproc::calibration::Mode;

        let mut lines = vec!["G90".to_string()];
        lines.extend(object_segment("105", 30.2, 121.0, 119.5, 15.2));
        lines.extend(object_segment("94", 63.4, 42.7, 55.5, 55.5));

        let plates = detect_plates(&lines, &dual_plate_profiles());
        assert_eq!(plates.len(), 2, "{plates:?}");
        assert_eq!(plates[0].mode, Mode::ZOffset);
        assert_eq!(plates[0].label, "105");
        assert_eq!(plates[1].mode, Mode::XyPrecise);
        assert_eq!(plates[1].label, "94");
    }

    /// 两块贴在一起也分得开：边界是标签，不是间距。
    #[test]
    fn detect_plates_does_not_depend_on_the_gap() {
        let mut lines = vec!["G90".to_string()];
        lines.extend(object_segment("1", 0.0, 0.0, 119.5, 15.2));
        lines.extend(object_segment("2", 119.6, 0.0, 55.5, 55.5));

        let plates = detect_plates(&lines, &dual_plate_profiles());
        assert_eq!(plates.len(), 2, "{plates:?}");
    }

    /// 缺 `stop` 的那一段整个丢掉，不把两段算成一块。
    #[test]
    fn detect_plates_drops_an_unclosed_segment() {
        let mut lines = vec!["G90".to_string()];
        lines.extend(object_segment("1", 0.0, 0.0, 119.5, 15.2));
        lines.push("; start printing object, unique label id: 2".to_string());
        lines.push("G1 X200.0 Y200.0 E1.0".to_string());

        let plates = detect_plates(&lines, &dual_plate_profiles());
        assert_eq!(plates.len(), 1, "{plates:?}");
    }

    /// 定案：`Combined` + 两块 ⇒ 两块都跑；一块都认不出 ⇒ 仍走「问用户」那条路。
    #[test]
    fn decide_calibrations_handles_combined() {
        use crate::postproc::calibration::Mode;

        let ps = dual_plate_profiles();
        let mut lines = vec!["G90".to_string()];
        lines.extend(object_segment("105", 30.2, 121.0, 119.5, 15.2));
        lines.extend(object_segment("94", 63.4, 42.7, 55.5, 55.5));
        let plates = detect_plates(&lines, &ps);

        assert_eq!(
            decide_calibrations(false, Mode::Combined, &plates, None, &ps),
            CalibVerdicts::Calibrations(vec![Mode::ZOffset, Mode::XyPrecise])
        );
        assert_eq!(
            decide_calibrations(false, Mode::Combined, &[], None, &ps),
            CalibVerdicts::NotCalibrationModel
        );
        /* 没有身份就是普通模型：分段再像也不认 */
        assert_eq!(
            decide_calibrations(false, Mode::None, &plates, None, &ps),
            CalibVerdicts::NotCalibration
        );
    }

    /// 单块盘没有对象分段标记（Bambu 单对象切片不写 `start printing object`）：
    /// 退回整盘外形，单 Z / 单 XY 都照样认得出。
    #[test]
    fn decide_calibrations_falls_back_to_the_whole_plate_for_a_single_part() {
        use crate::postproc::calibration::Mode;

        let ps = dual_plate_profiles();
        assert_eq!(
            decide_calibrations(false, Mode::Combined, &[], Some((119.51, 15.27)), &ps),
            CalibVerdicts::Calibrations(vec![Mode::ZOffset])
        );
        assert_eq!(
            decide_calibrations(false, Mode::Combined, &[], Some((55.58, 55.58)), &ps),
            CalibVerdicts::Calibrations(vec![Mode::XyPrecise])
        );
        /* 整盘也对不上任何一档：仍然走「问用户要不要强制打印」 */
        assert_eq!(
            decide_calibrations(false, Mode::Combined, &[], Some((80.0, 80.0)), &ps),
            CalibVerdicts::NotCalibrationModel
        );
    }

    /// 新增可选项 `insertBeforeZ` / `noDwell`：缺省是「文件尾插 + 按设置停留」；
    /// 写了就解析出来；`insertBeforeZ <= 0` 在装载期硬错（不静默当没写）。
    #[test]
    fn optional_midprint_fields_parse_and_validate() {
        let raw = r#"
[[models]]
id = 'ease'
mode = ['ZOffset']
footprintW = 126.53
footprintH = 14.07
datumX = -0.271
datumY = 3.255
squareSpacing = 11.0
squareCount = 11
insertBeforeZ = 0.4
noDwell = true

[models.centroid]
dxSign = 1
dySign = 0
minRatio = 0.01
square = false
"#;
        let ps = parse(raw, "test").expect("解析失败");
        assert_eq!(ps[0].insert_before_z, Some(0.4));
        assert!(ps[0].no_dwell);
        assert!(ps[0].inserts_midprint());

        /* 缺省：两格都不填 ⇒ None / false（旧档一个字段都不用改） */
        let old_raw = raw
            .replace("insertBeforeZ = 0.4\n", "")
            .replace("noDwell = true\n", "");
        let old = parse(&old_raw, "test").expect("旧档解析失败");
        assert_eq!(old[0].insert_before_z, None);
        assert!(!old[0].no_dwell);
        assert!(!old[0].inserts_midprint());

        /* insertBeforeZ <= 0 装载期就报 */
        let bad = raw.replace("insertBeforeZ = 0.4", "insertBeforeZ = 0");
        let err = parse(&bad, "test").expect_err("insertBeforeZ=0 应当报错");
        assert!(err.contains("insertBeforeZ"), "{err}");
    }

    /// 可参数化涂胶配置（2026-12-24）：种子里两个排、20 格；缺省/非法值装载期硬错。
    #[test]
    fn glue_config_parses_and_validates() {
        let raw = r#"
[[models]]
id = 'ease2'
mode = ['ZOffset']
footprintW = 115.6
footprintH = 23.5
insertBeforeZ = 0.4
noDwell = true

[models.glue]
squareW = 9.166
squareH = 9.166
shiftX = 0.0
shiftY = 0.5

rows = [
    { x = 0.32, y = 12.63, spacing = 11.0, count = 2, offsets = [1.1, 1.0] },
    { x = 0.32, y = 1.80, spacing = 11.0, count = 2, offsets = [0.1, 0.0] },
]

[models.centroid]
dxSign = 1
dySign = 0
minRatio = 0.01
square = false
"#;
        let ps = parse(raw, "test").expect("glue 档解析失败");
        let g = ps[0].glue.as_ref().expect("应有 glue 配置");
        assert_eq!(g.square_w, 9.166);
        assert_eq!(g.rows.len(), 2);
        assert_eq!(g.rows[0].offsets, vec![1.1, 1.0]);
        assert_eq!(g.shift_y, 0.5);

        /* 删掉 glue 又没有 datum ⇒ 旧 ZOffset 校验继续拦截（glue 不能空着兜底） */
        let old_raw = raw.replace(
            "[models.glue]\nsquareW = 9.166\nsquareH = 9.166\nshiftX = 0.0\nshiftY = 0.5\n\nrows = [\n    { x = 0.32, y = 12.63, spacing = 11.0, count = 2, offsets = [1.1, 1.0] },\n    { x = 0.32, y = 1.80, spacing = 11.0, count = 2, offsets = [0.1, 0.0] },\n]\n",
            "",
        );
        let err = parse(&old_raw, "test").expect_err("缺 glue 又缺 datum 应报错");
        assert!(err.contains("datumX/datumY"), "{err}");

        let bad_count = raw.replace(
            "count = 2, offsets = [1.1, 1.0]",
            "count = 3, offsets = [1.1, 1.0]",
        );
        let err = parse(&bad_count, "test").expect_err("count/offsets 不一致应报错");
        assert!(err.contains("offsets"), "{err}");

        let bad_w = raw.replace("squareW = 9.166", "squareW = 0");
        let err = parse(&bad_w, "test").expect_err("squareW=0 应报错");
        assert!(err.contains("squareW"), "{err}");

        let bad_rows = raw.replace(
            "rows = [\n    { x = 0.32, y = 12.63, spacing = 11.0, count = 2, offsets = [1.1, 1.0] },\n    { x = 0.32, y = 1.80, spacing = 11.0, count = 2, offsets = [0.1, 0.0] },\n]",
            "rows = []",
        );
        let err = parse(&bad_rows, "test").expect_err("glue.rows 为空应报错");
        assert!(err.contains("glue.rows"), "{err}");
    }

    /// XY 走法可选字段：缺省全关（旧档逐字节不变），写全了能解析，非法值装载期硬错。
    #[test]
    fn xy_pattern_walk_fields_parse_and_validate() {
        let raw = r#"
[[models]]
id = 'xy-ease'
mode = ['Precise', 'Rough']
footprintW = 53.5
footprintH = 53.5
noDwell = true

[models.pattern]
lineSpacing = 4.0
hLineOffsetY = 10.54
hLineStartX = 0.55
hLineEndX = 10.55
vLineOffsetX = 10.55
vLineStartY = 0.54
vLineEndY = 10.54
plungeRightAngle = true
roundTrip = true
strokeSpeedMmS = 5.0
strokeZOffset = -0.1

[models.centroid]
dxSign = -1
dySign = -1
minRatio = 0.02
square = true
"#;
        let ps = parse(raw, "test").expect("xy-ease 档解析失败");
        let pat = ps[0].pattern.as_ref().expect("应有 pattern");
        assert!(ps[0].no_dwell);
        assert!(pat.plunge_right_angle);
        assert!(pat.round_trip);
        assert_eq!(pat.stroke_speed_mm_s, 5.0);
        assert_eq!(pat.stroke_z_offset, -0.1);

        /* 不写这四个字段 ⇒ 全默认（旧档逐字节不变） */
        let old_raw = raw
            .replace("plungeRightAngle = true\n", "")
            .replace("roundTrip = true\n", "")
            .replace("strokeSpeedMmS = 5.0\n", "")
            .replace("strokeZOffset = -0.1\n", "");
        let old = parse(&old_raw, "test").expect("旧 XY 档解析失败");
        let old_pat = old[0].pattern.as_ref().expect("应有 pattern");
        assert!(!old_pat.plunge_right_angle);
        assert!(!old_pat.round_trip);
        assert_eq!(old_pat.stroke_speed_mm_s, 0.0);
        assert_eq!(old_pat.stroke_z_offset, 0.0);

        let bad_speed = raw.replace("strokeSpeedMmS = 5.0", "strokeSpeedMmS = -1.0");
        let err = parse(&bad_speed, "test").expect_err("负速度应报错");
        assert!(err.contains("strokeSpeedMmS"), "{err}");

        let bad_z = raw.replace("strokeZOffset = -0.1", "strokeZOffset = nan");
        let err = parse(&bad_z, "test").expect_err("非有限 Z 偏移应报错");
        assert!(err.contains("strokeZOffset"), "{err}");
    }

    /// `strokes` 线清单（xy-ease 的 20 条线）：不写旧七偏移也能解析；`liftZ` 默认 3.0；
    /// 非法（非有限 / 起点=终点 / 缺旧七偏移又没 strokes）装载期硬错。
    #[test]
    fn xy_pattern_strokes_parse_and_validate() {
        let raw = r#"
[[models]]
id = 'xy-ease'
mode = ['Precise', 'Rough']
footprintW = 53.5
footprintH = 53.5
noDwell = true

[models.pattern]
plungeRightAngle = true
roundTrip = true
liftZ = 3.0
strokes = [
    { x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 },
    { x1 = 20.7, y1 = 10.0, x2 = 20.7, y2 = 20.5 },
]

[models.centroid]
dxSign = -1
dySign = -1
minRatio = 0.02
square = true
"#;
        let ps = parse(raw, "test").expect("strokes 档解析失败");
        let pat = ps[0].pattern.as_ref().expect("应有 pattern");
        assert_eq!(pat.strokes.len(), 2);
        assert_eq!(pat.strokes[0].x2, 19.0);
        assert_eq!(pat.lift_z, 3.0);
        assert!(pat.line_spacing.is_none(), "没写旧七偏移应是 None");
        assert!(pat.plunge_right_angle && pat.round_trip);

        /* liftZ 不写 ⇒ 默认 3.0；strokes 仍有效；datum 缺省 0（旧口径） */
        let no_lift = raw.replace("liftZ = 3.0\n", "");
        let old = parse(&no_lift, "test").expect("缺 liftZ 应取默认");
        assert_eq!(old[0].pattern.as_ref().unwrap().lift_z, 3.0);
        assert_eq!(old[0].pattern.as_ref().unwrap().datum_x, 0.0);
        assert_eq!(old[0].pattern.as_ref().unwrap().datum_y, 0.0);

        /* datum 写了就解析出来；非有限 ⇒ 硬错 */
        let with_datum = raw.replace(
            "liftZ = 3.0\n",
            "liftZ = 3.0\ndatumX = -4.795\ndatumY = -5.43\n",
        );
        let shifted = parse(&with_datum, "test").expect("带 datum 的档应能解析");
        assert_eq!(shifted[0].pattern.as_ref().unwrap().datum_x, -4.795);
        assert_eq!(shifted[0].pattern.as_ref().unwrap().datum_y, -5.43);
        let bad_datum = raw.replace("liftZ = 3.0\n", "liftZ = 3.0\ndatumX = nan\n");
        let err = parse(&bad_datum, "test").expect_err("nan datum 应报错");
        assert!(err.contains("datum"), "{err}");

        /* 非有限坐标 ⇒ 硬错 */
        let bad_coord = raw.replace("x1 = 10.0", "x1 = nan");
        let err = parse(&bad_coord, "test").expect_err("nan 坐标应报错");
        assert!(err.contains("strokes"), "{err}");

        /* 起终点重合（长度 0）⇒ 硬错 */
        let zero_len = raw.replace(
            "{ x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 }",
            "{ x1 = 10.0, y1 = 12.9, x2 = 10.0, y2 = 12.9 }",
        );
        let err = parse(&zero_len, "test").expect_err("长度 0 应报错");
        assert!(err.contains("起终点重合"), "{err}");

        /* 既不写 strokes 又缺旧七偏移 ⇒ 硬错（旧档缺键不再静默 0） */
        let no_old = raw.replace(
            "strokes = [\n    { x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 },\n    { x1 = 20.7, y1 = 10.0, x2 = 20.7, y2 = 20.5 },\n]\n",
            "",
        );
        let err = parse(&no_old, "test").expect_err("缺旧七偏移应报错");
        assert!(err.contains("lineSpacing"), "{err}");
    }

    #[test]
    fn xy_pattern_stroke_offsets_parse_and_validate() {
        let raw = r#"
[[models]]
id = 'xy-ease'
mode = ['Precise', 'Rough']
footprintW = 53.5
footprintH = 53.5
noDwell = true

[models.pattern]
plungeRightAngle = true
roundTrip = true
strokeOffsets = [-0.075, -0.025, 0.025, 0.075]
strokes = [
    { x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 },
]

[models.centroid]
dxSign = -1
dySign = -1
minRatio = 0.02
square = true
"#;
        let ps = parse(raw, "test").expect("偏移档解析失败");
        assert_eq!(
            ps[0].pattern.as_ref().unwrap().stroke_offsets,
            vec![-0.075, -0.025, 0.025, 0.075]
        );

        /* 不写 strokeOffsets ⇒ 空列表，回退 roundTrip 单线来回 */
        let old = parse(
            &raw.replace("strokeOffsets = [-0.075, -0.025, 0.025, 0.075]\n", ""),
            "test",
        )
        .expect("旧档应能解析");
        assert!(old[0].pattern.as_ref().unwrap().stroke_offsets.is_empty());

        /* 非有限偏移 ⇒ 硬错 */
        let bad = raw.replace(
            "strokeOffsets = [-0.075, -0.025, 0.025, 0.075]",
            "strokeOffsets = [0.0, nan]",
        );
        let err = parse(&bad, "test").expect_err("nan 偏移应报错");
        assert!(err.contains("strokeOffsets"), "{err}");

        /* 超出趟数上限 ⇒ 硬错 */
        let many = format!("strokeOffsets = [{}]", vec!["0.0"; 17].join(", "));
        let err = parse(
            &raw.replace("strokeOffsets = [-0.075, -0.025, 0.025, 0.075]", &many),
            "test",
        )
        .expect_err("超上限应报错");
        assert!(err.contains("strokeOffsets"), "{err}");
    }

    #[test]
    fn xy_pattern_ring_grid_parse_and_validate() {
        let raw = r#"
[[models]]
id = 'xy-ring'
mode = ['Precise', 'Rough']
footprintW = 54.5
footprintH = 54.5
insertBeforeZ = 0.4
noDwell = true

[models.pattern]
plungeRightAngle = true
liftZ = 3.0
datumX = -0.25
datumY = -0.25

[models.pattern.ringGrid]
centerX = 27.5
centerY = 27.5
columns = 9
rows = 9
spacing = 5.0
radius = 1.5
fillGap = 0.4
offsetStepX = 0.2
offsetStepY = 0.2
segments = 24
order = 'shortest'
start = 'center'

[models.centroid]
dxSign = 0
dySign = 0
minRatio = 0.0
square = true
"#;
        let ps = parse(raw, "test").expect("圆环档解析失败");
        let pat = ps[0].pattern.as_ref().expect("应有 pattern");
        let rg = pat.ring_grid.as_ref().expect("应有 ringGrid");
        assert_eq!(rg.columns, 9);
        assert_eq!(rg.rows, 9);
        assert_eq!(rg.spacing, 5.0);
        assert_eq!(rg.radius, 1.5);
        assert_eq!(rg.fill_gap, 0.4);
        assert_eq!(rg.offset_step_x, 0.2);
        assert_eq!(rg.offset_step_y, 0.2);
        assert_eq!(rg.segments, 24);
        assert_eq!(rg.order, RingOrder::Shortest);
        assert_eq!(rg.start, RingStart::Center);

        /* 缺省偏移步距/分段数/顺序/起点/填充间距 ⇒ 取默认 */
        let defaults = raw
            .replace("offsetStepX = 0.2\n", "")
            .replace("offsetStepY = 0.2\n", "")
            .replace("segments = 24\n", "")
            .replace("order = 'shortest'\n", "")
            .replace("start = 'center'\n", "")
            .replace("fillGap = 0.4\n", "");
        let d = parse(&defaults, "test").expect("缺省 ringGrid 字段应取默认");
        let rg = d[0].pattern.as_ref().unwrap().ring_grid.as_ref().unwrap();
        assert_eq!(rg.offset_step_x, 0.2);
        assert_eq!(rg.offset_step_y, 0.2);
        assert_eq!(rg.segments, 24);
        assert_eq!(rg.order, RingOrder::Shortest);
        assert_eq!(rg.start, RingStart::Center);
        assert_eq!(rg.fill_gap, 0.4);

        /* 与 strokes 同时写 ⇒ 硬错 */
        let both = raw.replace(
            "[models.pattern.ringGrid]",
            "strokes = [\n    { x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 },\n]\n\n[models.pattern.ringGrid]",
        );
        let err = parse(&both, "test").expect_err("ringGrid 与 strokes 并存应报错");
        assert!(err.contains("二选一"), "{err}");

        /* 非法值硬错并带字段名 */
        for (from, to, key) in [
            ("radius = 1.5", "radius = 0", "radius"),
            ("spacing = 5.0", "spacing = -1.0", "spacing"),
            ("columns = 9", "columns = 0", "columns"),
            ("segments = 24", "segments = 2", "segments"),
            ("offsetStepX = 0.2", "offsetStepX = nan", "offsetStepX"),
            ("centerX = 27.5", "centerX = nan", "centerX"),
            ("fillGap = 0.4", "fillGap = -0.1", "fillGap"),
            ("fillGap = 0.4", "fillGap = nan", "fillGap"),
        ] {
            let bad = raw.replace(from, to);
            let err = parse(&bad, "test").expect_err(&format!("{key} 非法应报错"));
            assert!(err.contains(key), "{err}");
        }
    }

    #[test]
    fn rect_glue_parses_validates_and_is_exclusive() {
        let raw = r#"
[[models]]
id = 'xoffset-rect'
mode = ['XOffset']
footprintW = 150.85
footprintH = 26.412
tolerance = 0.5
insertBeforeZ = 0.4
noDwell = true

[models.pattern]
plungeRightAngle = true
liftZ = 3.0
datumX = 2.675
datumY = -0.3246

[models.pattern.rectGlue]
rectW = 10.679
rectH = 21.674
count = 9
centerX = 71.75
centerY = 13.5306
pitch = 15.0
offsetStep = 0.2
reserveRight = false
loopInset = 0.457
fillInset = 0.846
fillStep = 0.656

[models.centroid]
dxSign = 0
dySign = 0
minRatio = 0.0
square = false
"#;
        let ps = parse(raw, "test").expect("xoffset-rect 解析失败");
        assert!(ps[0].serves("XOffset"));
        let pat = ps[0].pattern.as_ref().expect("应有 pattern");
        let rgl = pat.rect_glue.as_ref().expect("应有 rectGlue");
        assert_eq!(rgl.rect_w, 10.679);
        assert_eq!(rgl.rect_h, 21.674);
        assert_eq!(rgl.center_x, 71.75);
        assert_eq!(rgl.center_y, 13.5306);
        assert_eq!(rgl.pitch, 15.0);
        assert_eq!(rgl.offset_step, 0.2);
        assert_eq!(rgl.count, 9);
        assert!(!rgl.reserve_right);
        assert_eq!(rgl.fill_step, 0.656);
        assert_eq!(x_calibration_layout(0.2).unwrap().active_count(), 9);
        let p2 = rgl.effective_for_precision(Some(2.0));
        assert_eq!((p2.count, p2.reserve_right, p2.offset_step), (9, true, 2.0));
        assert_eq!(x_calibration_layout(0.5).unwrap().active_count(), 9);
        assert_eq!(x_calibration_layout(1.0).unwrap().active_count(), 8);
        assert_eq!(x_calibration_layout(2.0).unwrap().active_count(), 8);
        assert!(x_calibration_layout(3.0).is_none());
        assert_eq!(
            x_calibration_layout_from_choice("0.5").map(|l| l.slots),
            Some(9)
        );

        for (from, to, key) in [
            ("rectW = 10.679", "rectW = 0", "rectW"),
            ("rectH = 21.674", "rectH = -1", "rectH"),
            ("count = 9", "count = 0", "count"),
            ("pitch = 15.0", "pitch = 0", "pitch"),
            ("offsetStep = 0.2", "offsetStep = -0.1", "offsetStep"),
            ("offsetStep = 0.2", "offsetStep = nan", "offsetStep"),
            ("centerX = 71.75", "centerX = nan", "centerX"),
            ("loopInset = 0.457", "loopInset = 6.0", "loopInset"),
            ("fillInset = 0.846", "fillInset = -0.1", "fillInset"),
            ("fillStep = 0.656", "fillStep = 0", "fillStep"),
        ] {
            let bad = raw.replace(from, to);
            let err = parse(&bad, "test").expect_err(&format!("{key} 非法应报错"));
            assert!(err.contains(key), "{err}");
        }

        let with_strokes = raw.replace(
            "[models.pattern.rectGlue]",
            "strokes = [\n    { x1 = 10.0, y1 = 12.9, x2 = 19.0, y2 = 12.9 },\n]\n\n[models.pattern.rectGlue]",
        );
        let err = parse(&with_strokes, "test").expect_err("rectGlue 与 strokes 应互斥");
        assert!(err.contains("互斥"), "{err}");
    }
}
