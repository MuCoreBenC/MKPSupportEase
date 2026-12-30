//! 校准 G-code 生成（对照 disk/generator.go 的经典三生成器 + calibeSing +
//! zOffsetSingLines，以及 generator_new.go 的两个 New 变体）。
//!
//! 经典分支拿机型固定坐标（`machine_dims` 的 `calibration.*`）；New 变体拿
//! 模型 BBox 左下角 + 图案基准偏移，即「固定模板 + 动态原点」，图案跟着模型走。
//!
//! **这些几何（标称外形、基准偏移、方块间距/数量、质心期望）2026-10-18 起住在
//! `presets/calibration_models.toml`** —— 见 [`model_profiles`] 与
//! [`crate::postproc::calib_models`]。同一台机器换一块校准板 = 往那份表加一条。

use crate::diag::PostprocError;
use crate::gcode::{
    OffsetMode, filter_e_moves, format_e_value, format_float, format_speed, format_z,
};
use crate::ir::Ir;
use crate::postproc::calib_models::{
    self, ModelProfile, ProfileMatch, RectGlue, RingGrid, RingOrder, RingStart, XyPattern,
};
use crate::postproc::calibration::CalibrationReceipt;
use crate::postproc::machine_dims::{self, get_machine_dimensions};
use crate::postproc::offset::{MM_PER_MINUTE, process_gcode_offset};
use crate::postproc::path_role::{PathFact, PathOrigin};

/// 校准「切笔」安全抬升量的量程（mm）。
///
/// 值本身是用户偏好（`ir.prefs.calibration_safe_lift_mm`，出厂值在
/// `presets/client-defaults.toml`）；量程在这一侧也要有一份：手写 IR / 老档案里的
/// 越界值不许把工具头顶到行程外。与客户端 `runtime::app_state::CALIBRATION_SAFE_LIFT_MM_*`
/// 一一对应（判据 `the_calibration_lift_range_agrees_with_the_kernel` 咬着）。
pub const CALIBRATION_SAFE_LIFT_MIN_MM: f64 = 6.0;
pub const CALIBRATION_SAFE_LIFT_MAX_MM: f64 = 20.0;

/// 校准块的统一安全高度（喷嘴坐标）：**挂笔前、收笔前、进块前**那三次抬升都用它。
///
/// 公式是 `first_layer_height + toolhead.z_offset + 抬升量`。减掉 `z_offset`
/// 之后，笔尖离板面恒等于抬升量，与笔伸多长无关 —— 与正常涂胶的
/// `extended_travel_z` 同一个基准，差别只在**校准这条线读的是自己的偏好**
/// （`glue_z_lift_height` 是涂胶那趟的账，不许拿来管校准）。
///
/// XY / ZOffset / Repetition 三种校准共用这一个值，不许再按模式分化。
pub(crate) fn calibration_safe_z(ir_data: &Ir) -> f64 {
    let lift = ir_data
        .prefs
        .calibration_safe_lift_mm
        .clamp(CALIBRATION_SAFE_LIFT_MIN_MM, CALIBRATION_SAFE_LIFT_MAX_MM);
    round3(ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + lift)
}

/// 抬到安全高度：挂笔前、收笔前各一次。
fn push_safe_z(output: &mut Vec<String>, ir_data: &Ir) {
    output.push(format!("G1 Z{}", format_z(calibration_safe_z(ir_data))));
}

/// 校准块收尾的抬高行（卸笔 + 音乐之后）与它抬到的高度。
///
/// 插入层认这一行做 `TailRaise`：闸 B 从它之后检查不许再低于这个高度。
pub(crate) const TAIL_RAISE_LINE: &str = "G1 X100 Y100 Z100";
pub(crate) const TAIL_RAISE_Z: f64 = 100.0;

/// 校准块的入口三步：抬 Z → 空走到锚点 → 走 0.1mm 的虚拟挤出。**顺序不可合并、不可颠倒**。
///
/// 为什么必须先抬 Z：`G1 Z…` 与平移分成两句，打印机才不会按线性插值把「从当前 Z 平移
/// 200mm 到 (100,100)」当成贴着板面拖过去。直接校准（不打印模型）时尤其明显：模型路径
/// 被删光之后喷嘴停在 Z0.2～0.3，真机上就是喷嘴在板上刮一道。入口高度与切笔同档，
/// 走 [`calibration_safe_z`]，不写死绝对 Z。
///
/// 为什么长的那一段是空走：`G1 X100 Y100 … E0.001` 会把「从上一个挤出点斜拉到锚点」
/// 整段都写在挤出里，报告页 / 试验台按 `FEATURE` 读角色时就成了「多出来的一段外墙」。
/// BBS 要的只是**一条非 Custom 角色下的挤出**（它建路径包围盒时排除 `erCustom`），
/// 所以把这条假挤出缩到 0.1mm 就够，锚点仍落在 (100,100)。
fn push_calibration_home(output: &mut Vec<String>, ir_data: &Ir) {
    let safe_z = calibration_safe_z(ir_data);
    output.push(format!("G1 Z{} F1200", format_z(safe_z)));
    output.push("; FEATURE: Outer wall".to_string());
    /* 真空驶到锚点：这一行没有 E，不再是一段"外墙" */
    output.push("G1 X100 Y100 F3000".to_string());
    /* 到位后往外走 0.1mm —— 长度不能是 0，BBS 算不出线宽就不参与包围盒 */
    output.push(crate::gcode::virtual_extrude::line(
        &format!("X100.1 Y100 Z{}", format_z(safe_z)),
        "3000",
    ));
    output.push("; FEATURE: Custom".to_string());
}

/// 一块校准的「外壳装饰」。
///
/// 同盘两块连续跑（Z + XY）时只保留最外层一次：第一块带落笔与开始音乐，最后一块带
/// 收笔、结束音乐与抬到 Z100；中间的块两头都关掉，笔一直挂着。
///
/// **定位动作不在这里**（`push_calibration_home` / `push_safe_z` 永远输出）——
/// 上一块收尾被裁掉之后，下一块必须自己把 Z 放回工作高度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockOrnaments {
    /// 落笔 + 开始音乐
    pub head: bool,
    /// 收笔 + 结束音乐 + 抬到 Z100
    pub tail: bool,
}

impl BlockOrnaments {
    /// 单块校准：两头都要。
    pub const FULL: Self = Self {
        head: true,
        tail: true,
    };
    /// 多块中间的块：只留校准动作。
    pub const NONE: Self = Self {
        head: false,
        tail: false,
    };
}

const CALIBE_SING: &str = "\
;Calibration Start Music
M17
M400 S1
M1006 S1
M1006 L70 M70 N99
M1006 A53 B19 L38 C0 D20 E53 F19 N69
M1006 A0 B1 C0 D1 E0 F1
M1006 A52 B19 L52 C0 D19 E52 F19 N69
M1006 A53 B19 L38 C0 D20 E53 F19 N69
M1006 A52 B1 L52 C0 D1 E0 F1
M1006 A52 B18 L52 C0 D19 E52 F19 N69
M1006 A53 B1 L38 C0 D1 E52 F1 N69
M1006 A53 B18 L38 C0 D19 E53 F19 N69
;Tick 103, Time 1 sec
M73 P0 R2
M1006 A48 B19 L69 C0 D20 E48 F19 N31
M1006 A0 B1 C0 D1 E0 F1
M1006 A51 B19 L69 C0 D19 E51 F19 N69
M1006 A51 B1 L69 C0 D1 E51 F1 N69
M1006 A49 B19 L69 C0 D19 E49 F19 N31
M1006 A46 B1 L69 C22 D1 M42 E49 F1 N31
M1006 A46 B19 L69 C22 D18 M42 E46 F19 N45
M1006 A46 B1 L69 C0 D1 E46 F1 N45
M1006 A46 B18 L69 C29 D19 M10 E46 F19 N45
;Tick 203, Time 2 sec
M73 P1 R2
M1006 A0 B1 C29 D1 M10 E46 F1 N45
M1006 A0 B19 C34 D19 M62 E0 F19
M1006 A37 B1 L53 C34 D1 M62 E0 F1
M1006 A37 B18 L53 C0 D19 E37 F19 N31
M1006 A0 B1 C0 D1 E37 F1 N31
M1006 A41 B19 L57 C0 D19 E41 F19 N38
M1006 A41 B1 L57 C0 D1 E46 F1 N45
M1006 A46 B19 L69 C0 D19 E46 F18 N45
M1006 A48 B20 L69 C17 D19 M37 E48 F20 N31
;Tick 303, Time 3 sec
M73 P2 R2
M1006 A48 B1 L69 C0 D1 E48 F1 N31
M1006 A48 B18 L69 C29 D19 M10 E48 F18 N31
M1006 A0 B20 C33 D19 M45 E0 F20
M1006 A0 B1 C0 D1 E41 F1 N38
M1006 A41 B19 L57 C0 D19 E41 F18 N38
M1006 A41 B1 L57 C0 D1 E45 F1 N45
M1006 A45 B19 L69 C0 D19 E45 F18 N45
M1006 A48 B1 L69 C0 D1 E0 F1
M1006 A48 B18 L69 C0 D19 E48 F19 N31
;Tick 403, Time 4 sec";

const Z_OFFSET_SING_LINES: &[&str] = &[
    "G1 X8.757 Y9.583 E.03587",
    "G1 X8.224 Y9.583",
    "G1 X9.583 Y8.224 E.05904",
    "G1 X9.583 Y7.691",
    "G1 X7.691 Y9.583 E.08221",
    "G1 X7.157 Y9.583",
    "G1 X9.583 Y7.158 E.10538",
    "G1 X9.583 Y6.624",
    "G1 X6.624 Y9.583 E.12856",
    "G1 X6.091 Y9.583",
    "G1 X9.583 Y6.091 E.15173",
    "G1 X9.583 Y5.558",
    "G1 X5.558 Y9.583 E.1749",
    "G1 X5.024 Y9.583",
    "G1 X9.583 Y5.024 E.19807",
    "G1 X9.583 Y4.491",
    "G1 X4.491 Y9.583 E.22125",
    "G1 X3.958 Y9.583",
    "G1 X9.583 Y3.958 E.24442",
    "G1 X9.583 Y3.425",
    "G1 X3.425 Y9.583 E.26759",
    "G1 X2.891 Y9.583",
    "G1 X9.583 Y2.891 E.29076",
    "G1 X9.583 Y2.358",
    "G1 X2.358 Y9.583 E.31394",
    "G1 X1.825 Y9.583",
    "G1 X9.583 Y1.825 E.33711",
    "G1 X9.583 Y1.292",
    "G1 X1.292 Y9.583 E.36028",
    "G1 X.758 Y9.583",
    "G1 X9.583 Y.758 E.38345",
    "G1 X9.38 Y.428",
    "G1 X.431 Y9.377 E.38886",
    "G1 X.417 Y8.857",
    "G1 X8.847 Y.428 E.36631",
    "G1 X8.314 Y.427",
    "G1 X.417 Y8.324 E.34316",
    "G1 X.417 Y7.791",
    "G1 X7.782 Y.426 E.32002",
    "G1 X7.249 Y.426",
    "G1 X.417 Y7.257 E.29688",
    "G1 X.417 Y6.724",
    "G1 X6.717 Y.425 E.27373",
    "G1 X6.184 Y.424",
    "G1 X.417 Y6.191 E.25059",
    "G1 X.417 Y5.658",
    "G1 X5.651 Y.424 E.22744",
    "G1 X5.119 Y.423",
    "G1 X.417 Y5.124 E.2043",
    "G1 X.417 Y4.591",
    "G1 X4.586 Y.422 E.18116",
    "G1 X4.054 Y.422",
    "G1 X.417 Y4.058 E.15801",
    "G1 X.417 Y3.525",
    "G1 X3.521 Y.421 E.13487",
    "G1 X2.988 Y.42",
    "G1 X.417 Y2.991 E.11172",
    "G1 X.417 Y2.458",
    "G1 X2.456 Y.42 E.08858",
    "G1 X1.923 Y.419",
    "G1 X.417 Y1.925 E.06544",
    "G1 X.417 Y1.392",
    "G1 X1.391 Y.418 E.04229",
    "G1 X.858 Y.418",
    "G1 X.417 Y.858 E.01915",
];

/// 校准模型档 —— 尺寸、图案基准、方块梯子、质心期望，全在
/// `presets/calibration_models.toml`（2026-10-18 从这一片常量搬走：原来是
/// `Z_PATTERN_*` / `XY_PATTERN_*` / `Z_SQUARE_*` 一组，加一块板就得改代码）。
///
/// 这里只留一个取表的口子，读的是**进程级那张机型表**（`machine_dims::tables()`，
/// 由进程入口显式装进来；库内没有备用数据源）。
///
/// 表缺失 = 配置/构建坏了，不是用户能修的东西 ⇒ 报 `E_CAL_FAILED_001`
/// （「校准代码没有生成出来：…」），**不 panic、也不静默退化成"没有校准图案"**。
fn model_profiles() -> Result<&'static [ModelProfile], PostprocError> {
    machine_dims::tables()
        .calibration_models()
        .ok_or_else(|| PostprocError::Calibration {
            message: "没有校准模型档：程序随包的数据不完整".to_string(),
        })
}

/// 校准模式动态定位用的 2D 包围盒（disk.BBox）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BBox {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CentroidResult {
    pub centroid_x: f64,
    pub centroid_y: f64,
    pub valid: bool,
}

/// 机型字符串 → Canonical Machine ID（对照 ParseMachineType）。
pub fn parse_machine_type(raw: &str) -> &'static str {
    let raw = raw.trim();
    match raw {
        "A1_MINI" | "A1 mini" | "A1mini" | "A1Mini" | "A1MINI" => "A1_MINI",
        "P1" | "P1S" | "P1SC" | "P1C" => "P1S",
        "X1" | "X1C" | "X1E" | "X1 Carbon" => "X1C",
        "A1" => "A1",
        _ => {
            if raw.contains("A1 mini") || raw.contains("A1mini") || raw.contains("A1Mini") {
                "A1_MINI"
            } else if raw.contains("X1") {
                "X1C"
            } else if raw.contains("P1") {
                "P1S"
            } else {
                ""
            }
        }
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn append_calibe_sing(mut output: Vec<String>, mt: &str) -> Vec<String> {
    if mt != "A1" && mt != "A1_MINI" {
        return output;
    }
    for line in CALIBE_SING.split('\n') {
        if !line.trim().is_empty() {
            output.push(line.to_string());
        }
    }
    output
}

/// `GenerateCalibrationGCodeWithCentroid`（template_dir 恒空 —— Rust 侧无运行时
/// 模板目录，走内嵌回退，与参考导出同一分支）。
///
/// 四模式分派。`Precise/Rough/ZOffset` 三个模式各有经典与 New 两条路：
/// **IR 里写着 `"new"` 且拿到了模型 BBox 才走 New**。缺 BBox 就落经典 ——
/// 那是非动态路径（`is_dynamic` 为假时上游传 `None`），不是错误。
#[allow(clippy::too_many_arguments)]
pub fn generate_calibration_gcode_with_centroid(
    mode: &str,
    machine_type_str: &str,
    ir_data: &Ir,
    model_bbox: Option<&BBox>,
    centroid: CentroidResult,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
    ornaments: BlockOrnaments,
) -> Result<Option<Vec<String>>, PostprocError> {
    generate_calibration_gcode_with_centroid_rec(
        mode,
        machine_type_str,
        ir_data,
        model_bbox,
        centroid,
        z_dwell_sec,
        xy_dwell_sec,
        ornaments,
        None,
    )
}

/// 同 [`generate_calibration_gcode_with_centroid`]，外加把「认到的档」写进 `receipt`。
///
/// 回执**只在认档成功那一支**（`*_new` 与 Repetition）有值：经典分支按机型固定坐标走，
/// 根本没有档可言。`receipt = None` 时与旧函数逐字节相同。
#[allow(clippy::too_many_arguments)]
pub fn generate_calibration_gcode_with_centroid_rec(
    mode: &str,
    machine_type_str: &str,
    ir_data: &Ir,
    model_bbox: Option<&BBox>,
    centroid: CentroidResult,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
    ornaments: BlockOrnaments,
    receipt: Option<&mut CalibrationReceipt>,
) -> Result<Option<Vec<String>>, PostprocError> {
    let mt = parse_machine_type(machine_type_str);
    let z_dwell_ms = z_dwell_sec * 1000;
    let xy_dwell_ms = xy_dwell_sec * 1000;
    match mode {
        "Precise" | "Rough" => {
            if ir_data.safety.xy_calibration == "new"
                && let Some(bbox) = model_bbox
            {
                return generate_xy_calibration_new(
                    mode,
                    mt,
                    ir_data,
                    bbox,
                    centroid,
                    xy_dwell_ms,
                    receipt,
                    ornaments,
                );
            }
            generate_xy_calibration(mode, mt, ir_data, xy_dwell_ms, ornaments)
        }
        "ZOffset" => {
            if ir_data.safety.z_calibration == "new"
                && let Some(bbox) = model_bbox
            {
                return generate_z_offset_calibration_new(
                    mt, ir_data, bbox, centroid, z_dwell_ms, receipt, ornaments,
                );
            }
            generate_z_offset_calibration(mt, ir_data, z_dwell_ms, ornaments)
        }
        "XOffset" => {
            if let Some(bbox) = model_bbox {
                return generate_xy_calibration_new(
                    mode,
                    mt,
                    ir_data,
                    bbox,
                    centroid,
                    xy_dwell_ms,
                    receipt,
                    ornaments,
                );
            }
            Ok(None)
        }
        "Repetition" => generate_repetition_calibration(mt, ir_data, model_bbox, receipt),
        _ => Ok(None),
    }
}

fn mount_unmount_lines(ir_data: &Ir) -> (Vec<String>, Vec<String>) {
    let mount = ir_data
        .toolhead
        .custom_mount_gcode
        .iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let unmount = ir_data
        .toolhead
        .custom_unmount_gcode
        .iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    (mount, unmount)
}

fn generate_xy_calibration(
    mode: &str,
    mt: &str,
    ir_data: &Ir,
    _xy_dwell_ms: i64,
    ornaments: BlockOrnaments,
) -> Result<Option<Vec<String>>, PostprocError> {
    let mut output: Vec<String> = Vec::new();

    let dims = get_machine_dimensions(mt);
    if dims.calibration.y_line_x == 0.0 {
        return Ok(None);
    }

    output.push("; XY Offset Calibration".to_string());
    push_calibration_home(&mut output, ir_data);
    output.push(";Rising nozzle to avoid collision".to_string());
    push_safe_z(&mut output, ir_data);
    let (mount, unmount) = mount_unmount_lines(ir_data);
    if ornaments.head {
        output.push(";Mounting Toolhead".to_string());
        output.extend(mount);
        output.push(";Toolhead Mounted".to_string());
        output = append_calibe_sing(output, mt);
    }

    let mut cali_accumulate = match mode {
        "Precise" => -1.0,
        "Rough" => -2.5,
        _ => 0.0,
    };

    let mut offset_accumulate = 0.0f64;
    for _ in 0..11 {
        output.push(format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
        ));
        let origin_cali_line = format!(
            "G1 X{} Y{}",
            format_float(round3(dims.calibration.y_line_x)),
            format_float(round3(dims.calibration.y_line_y + offset_accumulate))
        );
        let offset_result = process_gcode_offset(
            &origin_cali_line,
            PathFact::glue_travel(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset + cali_accumulate,
            ir_data.toolhead.z_offset + ir_data.glue.z_offset,
            OffsetMode::Calibration,
            ir_data,
        )?;
        output.push(offset_result);
        output.push(format!(
            "G1 Z{}",
            format_z(round3(
                ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + 3.0
            ))
        ));
        if ir_data.toolhead.max_speed > 10.0 {
            output.push("G1 F300".to_string());
        } else {
            output.push(format!("G1 F{}", format_speed(ir_data.toolhead.max_speed)));
        }
        let draw_line = format!(
            "G1 X{} Y{} Z{}",
            format_float(round3(dims.calibration.y_line_x_end)),
            format_float(round3(dims.calibration.y_line_y + offset_accumulate)),
            format_z(round3(
                ir_data.machine.first_layer_height
                    + ir_data.toolhead.z_offset
                    + ir_data.glue.z_offset
            ))
        );
        let offset_result = process_gcode_offset(
            &draw_line,
            PathFact::glue_stroke(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset + cali_accumulate,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?;
        output.push(offset_result);
        offset_accumulate += 4.0;
        match mode {
            "Precise" => cali_accumulate += 0.2,
            "Rough" => cali_accumulate += 0.5,
            _ => {}
        }
        output.push(format!(
            "G1 Z{}",
            format_z(round3(
                ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + 3.0
            ))
        ));
    }

    let mut offset_accumulate = 0.0f64;
    let mut cali_accumulate = match mode {
        "Precise" => -1.0,
        "Rough" => -2.5,
        _ => 0.0,
    };

    for _ in 0..11 {
        output.push(format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
        ));
        let origin_cali_line = format!(
            "G1 X{} Y{}",
            format_float(round3(dims.calibration.x_line_x + offset_accumulate)),
            format_float(round3(dims.calibration.x_line_y))
        );
        let offset_result = process_gcode_offset(
            &origin_cali_line,
            PathFact::glue_travel(PathOrigin::Calibration),
            ir_data.toolhead.x_offset + cali_accumulate,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset + ir_data.glue.z_offset,
            OffsetMode::Calibration,
            ir_data,
        )?;
        output.push(offset_result);
        output.push(format!(
            "G1 Z{}",
            format_z(round3(
                ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + 3.0
            ))
        ));
        if ir_data.toolhead.max_speed > 10.0 {
            output.push("G1 F300".to_string());
        } else {
            output.push(format!("G1 F{}", format_speed(ir_data.toolhead.max_speed)));
        }
        let draw_line = format!(
            "G1 X{} Y{} Z{}",
            format_float(round3(dims.calibration.x_line_x + offset_accumulate)),
            format_float(round3(dims.calibration.x_line_y_end)),
            format_z(round3(
                ir_data.machine.first_layer_height
                    + ir_data.toolhead.z_offset
                    + ir_data.glue.z_offset
            ))
        );
        let offset_result = process_gcode_offset(
            &draw_line,
            PathFact::glue_stroke(PathOrigin::Calibration),
            ir_data.toolhead.x_offset + cali_accumulate,
            ir_data.toolhead.y_offset,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?;
        output.push(offset_result);
        offset_accumulate += 4.0;
        match mode {
            "Precise" => cali_accumulate += 0.2,
            "Rough" => cali_accumulate += 0.5,
            _ => {}
        }
        output.push(format!(
            "G1 Z{}",
            format_z(round3(
                ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + 3.0
            ))
        ));
    }

    if ornaments.tail {
        push_safe_z(&mut output, ir_data);
        output.push(";Unmounting Toolhead".to_string());
        output.extend(unmount);
        output.push(";Toolhead Unmounted".to_string());
        output = append_calibe_sing(output, mt);
        output.push(TAIL_RAISE_LINE.to_string());
    }

    Ok(Some(output))
}

fn generate_z_offset_calibration(
    mt: &str,
    ir_data: &Ir,
    z_dwell_ms: i64,
    ornaments: BlockOrnaments,
) -> Result<Option<Vec<String>>, PostprocError> {
    let mut output: Vec<String> = Vec::new();

    let sing_lines: Vec<&str> = Z_OFFSET_SING_LINES.to_vec();

    let dims = get_machine_dimensions(mt);
    if dims.calibration.z_start_x == 0.0 {
        return Ok(None);
    }
    let fr_calibe_x_start = dims.calibration.z_start_x;
    let fr_calibe_y_start = dims.calibration.z_start_y;

    output.push("; ZOffset Calibration".to_string());
    push_calibration_home(&mut output, ir_data);
    output.push(";Rising nozzle to avoid collision".to_string());
    push_safe_z(&mut output, ir_data);
    let (mount, unmount) = mount_unmount_lines(ir_data);
    if ornaments.head {
        output.push(";Mounting Toolhead".to_string());
        output.extend(mount);
        output.push(";Toolhead Mounted".to_string());
        output = append_calibe_sing(output, mt);
    }

    if mt == "A1_MINI" || mt == "A1" {
        output.push(";Floating Z Calibration".to_string());
        output.push(format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
        ));
        let align_point = format!(
            "G1 X{} Y{}",
            format_float(round3(fr_calibe_x_start + 5.0)),
            format_float(round3(fr_calibe_y_start + 5.0))
        );
        let offset_result = process_gcode_offset(
            &align_point,
            PathFact::glue_travel(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset + ir_data.glue.z_offset,
            OffsetMode::Calibration,
            ir_data,
        )?;
        output.push(offset_result);
        for _ in 0..5 {
            output.push("G1 Z3.4".to_string());
            output.push("G1 Z5".to_string());
        }
    }

    let mut z_accumulate = 0.5f64;
    let mut offset_accumulate = 0.0f64;

    for _ in 0..11 {
        output.push(format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
        ));
        if sing_lines.len() > 1 {
            let offset_result = process_gcode_offset(
                sing_lines[1],
                PathFact::glue_travel(PathOrigin::Calibration),
                ir_data.toolhead.x_offset + offset_accumulate + fr_calibe_x_start,
                ir_data.toolhead.y_offset + fr_calibe_y_start,
                0.0,
                OffsetMode::Calibration,
                ir_data,
            )?;
            output.push(offset_result);
        }
        output.push(format!("G1 F{}", format_speed(ir_data.toolhead.max_speed)));
        output.push(format!(
            "G1 Z{}",
            format_z(round3(
                0.4 + ir_data.toolhead.z_offset + ir_data.glue.z_offset + z_accumulate
            ))
        ));
        for sing_line in &sing_lines {
            let offset_result = process_gcode_offset(
                sing_line,
                PathFact::glue_stroke(PathOrigin::Calibration),
                ir_data.toolhead.x_offset + offset_accumulate + fr_calibe_x_start,
                ir_data.toolhead.y_offset + fr_calibe_y_start,
                0.0,
                OffsetMode::Calibration,
                ir_data,
            )?;
            output.push(offset_result);
        }
        z_accumulate -= 0.1;
        offset_accumulate += 11.0;
        output.push(format!(
            "G1 Z{}",
            format_z(round3(ir_data.toolhead.z_offset + 6.0))
        ));
        output.push(format!("G4 P{z_dwell_ms}"));
    }

    if ornaments.tail {
        push_safe_z(&mut output, ir_data);
        output.push(";Unmounting Toolhead".to_string());
        output.extend(unmount);
        output.push(";Toolhead Unmounted".to_string());
        output = append_calibe_sing(output, mt);
        output.push(TAIL_RAISE_LINE.to_string());
    }

    Ok(Some(output))
}

fn generate_l_shape_template(base_x: f64, base_y: f64) -> Vec<String> {
    let seg_len = 10.0;
    let mut lines = Vec::new();
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x)),
        format_float(round3(base_y))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x)),
        format_float(round3(base_y + seg_len * 3.0))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x + seg_len)),
        format_float(round3(base_y + seg_len * 3.0))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x + seg_len)),
        format_float(round3(base_y + seg_len * 2.0))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x + seg_len * 2.0)),
        format_float(round3(base_y + seg_len * 2.0))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x + seg_len * 2.0)),
        format_float(round3(base_y + seg_len))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x + seg_len * 3.0)),
        format_float(round3(base_y + seg_len))
    ));
    lines.push(format!(
        "G1 X{} Y{}",
        format_float(round3(base_x + seg_len * 3.0)),
        format_float(round3(base_y))
    ));
    lines
}

fn generate_repetition_calibration(
    mt: &str,
    ir_data: &Ir,
    model_bbox: Option<&BBox>,
    receipt: Option<&mut CalibrationReceipt>,
) -> Result<Option<Vec<String>>, PostprocError> {
    let mut output: Vec<String> = Vec::new();

    output.push("; LShape Repetition Calibration".to_string());
    push_calibration_home(&mut output, ir_data);
    output.push(";Rising nozzle to avoid collision".to_string());
    push_safe_z(&mut output, ir_data);
    output.push(";Mounting Toolhead".to_string());
    let (mount, unmount) = mount_unmount_lines(ir_data);
    output.extend(mount);
    output.push(";Toolhead Mounted".to_string());
    output = append_calibe_sing(output, mt);
    output.push(format!(
        "G1 Z{}",
        format_z(round3(
            ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + ir_data.glue.z_offset
        ))
    ));

    let (origin_x, origin_y) = if let Some(b) = model_bbox {
        /* 基准从**档**里取（原来是 `Z_PATTERN_OFFSET_*` 两个常量，Z 那边共用）——
        Repetition 的 L 形件没有标称外形，所以认档不看尺寸，只看 mode。 */
        let profile = resolve_profile("Repetition", b, "generate_repetition_calibration")?;
        if profile.datum_x == 0.0 || profile.datum_y == 0.0 {
            return Err(pattern_missing(profile, "datumX/datumY"));
        }
        if let Some(r) = receipt {
            *r = CalibrationReceipt::with_profile(b, profile);
        }
        (b.x_min + profile.datum_x, b.y_min + profile.datum_y)
    } else {
        let dims = get_machine_dimensions(mt);
        if dims.calibration.l_shape_base_x == 0.0 {
            return Ok(None);
        }
        (
            dims.calibration.l_shape_base_x,
            dims.calibration.l_shape_base_y,
        )
    };

    let l_shape_lines = generate_l_shape_template(origin_x, origin_y);

    output.push(format!("G1 F{}", format_speed(ir_data.toolhead.max_speed)));
    for l_line in &l_shape_lines {
        if l_line.contains("G1 ") && !l_line.contains("G1 E") && !l_line.contains("G1 F") {
            let y_adjust = if mt == "A1_MINI" || mt == "A1" {
                ir_data.toolhead.y_offset
            } else {
                ir_data.toolhead.y_offset - 2.0
            };
            let offset_result = process_gcode_offset(
                l_line,
                PathFact::glue_stroke(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                y_adjust,
                ir_data.toolhead.z_offset + ir_data.glue.z_offset,
                OffsetMode::Calibration,
                ir_data,
            )?;
            output.push(offset_result);
        }
    }

    push_safe_z(&mut output, ir_data);
    output.push(";Unmounting Toolhead".to_string());
    output.extend(unmount);
    output.push(";Toolhead Unmounted".to_string());
    output = append_calibe_sing(output, mt);
    output.push(TAIL_RAISE_LINE.to_string());

    Ok(Some(output))
}

/// mount / unmount 行：trim、去空行，然后**逐行过 `filter_e_moves`**。
///
/// 与经典分支的 `mount_unmount_lines` 差一步过滤（generator_new.go:107-116 /
/// :205-214）：New 变体不许挂载脚本里的真实挤出动作混进校准图案。
fn filtered_mount_unmount_lines(ir_data: &Ir) -> (Vec<String>, Vec<String>) {
    let keep = |lines: &[String]| -> Vec<String> {
        lines
            .iter()
            .filter_map(|l| {
                let trimmed = l.trim();
                if trimmed.is_empty() {
                    return None;
                }
                filter_e_moves(&[trimmed.to_string()]).into_iter().next()
            })
            .collect()
    };
    (
        keep(&ir_data.toolhead.custom_mount_gcode),
        keep(&ir_data.toolhead.custom_unmount_gcode),
    )
}

/// 按实测包围盒**认档** —— `generator_new.go:50-84` 与 `:241-275` 那两道尺寸检测
/// （宽高互换 / 尺寸不符）的泛化版：不再对着**一个**写死的标称尺寸比，而是在
/// **已知档位**里找一档（档来自 `presets/calibration_models.toml`）。
///
/// 判定顺序**不可重排**（与 `calib_models::find_profile` 同一口径）：
/// 1. 同一朝向命中 ⇒ 通过，用这一档的基准与判据；
/// 2. 宽高互换命中 ⇒ `E_CAL_MISMATCH_001`（疑似把板转了 90°）；
/// 3. 都不命中 ⇒ `E_CAL_MISMATCH_002`（被缩放 / 还没登记的板），
///    正文把**已知档位的外形尺寸**列出来。
///
/// 「都不命中」这一档是 2026-10-18 泛化时唯一放宽的地方：原来容差 0.5 是硬卡在一个
/// 标称尺寸上的，现在等于「有没有哪一档能容下你」；认不出来时报的话里带上清单，
/// 用户自己就能看出是缩放还是该换档。
fn resolve_profile<'a>(
    mode: &str,
    bbox: &BBox,
    error_source: &str,
) -> Result<&'a ModelProfile, PostprocError> {
    let profiles = model_profiles()?;
    let width = bbox.x_max - bbox.x_min;
    let height = bbox.y_max - bbox.y_min;
    let known = calib_models::known_footprints(profiles, mode);
    match calib_models::find_profile(profiles, mode, width, height) {
        Some(ProfileMatch::Direct(p)) => Ok(p),
        Some(ProfileMatch::Swapped(p)) => Err(PostprocError::CalibrationMismatch {
            code: "E_CAL_MISMATCH_001",
            message: mismatch_context(
                bbox,
                mode,
                error_source,
                Some((&p.id, p.footprint_w, p.footprint_h)),
                &known,
            ),
        }),
        None => Err(PostprocError::CalibrationMismatch {
            code: "E_CAL_MISMATCH_002",
            message: mismatch_context(bbox, mode, error_source, None, &known),
        }),
    }
}

/// 命中档的「打印中途插入」层高阈值（`insertBeforeZ`）；没命中档 / 该档不是中途插入 → `None`。
///
/// 认档失败返回 `None` 而不是报错：调用方（校准块插入那一步）的生成器自己就会在认档
/// 失败时报 `E_CAL_MISMATCH_002`，这里只看档上有没有那个开关。
pub fn insert_before_z_of(mode: &str, bbox: Option<&BBox>) -> Option<f64> {
    let bbox = bbox?;
    let profiles = model_profiles().ok()?;
    let width = bbox.x_max - bbox.x_min;
    let height = bbox.y_max - bbox.y_min;
    match calib_models::find_profile(profiles, mode, width, height) {
        Some(ProfileMatch::Direct(p)) => p.insert_before_z,
        _ => None,
    }
}

/// 认档失败的正文 = **机器判据**（「检测到…请勿缩放校准模型」那两句在 `messages.toml`
/// 里，切片器那一面还会把数值再精简掉）。
///
/// `known` 那一截是 2026-10-18 泛化时加的：认档失败只有两种可能 —— 模型被缩放，
/// 或者这是一块我们还没登记的板；把已知档位摆出来，两种都能自己看出来。
fn mismatch_context(
    bbox: &BBox,
    calibration_mode: &str,
    error_source: &str,
    expected: Option<(&str, f64, f64)>,
    known: &str,
) -> String {
    let actual_width = bbox.x_max - bbox.x_min;
    let actual_height = bbox.y_max - bbox.y_min;
    let head = match expected {
        Some((id, w, h)) => format!("expected={w}x{h} matched={id}"),
        None => format!("expected=未登记的档位 known={known}"),
    };
    format!(
        "{head} actual={actual_width:.4}x{actual_height:.4} \
         bbox=[{:.4},{:.4}]x[{:.4},{:.4}] calibration_mode={calibration_mode} \
         source={error_source} bbox_source=original_gcode bbox_stage=before_pass2",
        bbox.x_min, bbox.x_max, bbox.y_min, bbox.y_max,
    )
}

/// Z 档的图案参数：基准 (x, y) 与方块梯子 (间距, 个数)。
///
/// 缺任何一个都要报出来 —— 装载期（`calib_models::load`）已经逐档校验过一遍，
/// 这里兜的是"有人 `install` 了一张没校验过的表"那一种。**不许退化成 0.0**：
/// 基准是 0 意味着图案落在包围盒角上，看不出错、但一定印歪。
fn z_pattern(profile: &ModelProfile) -> Result<(f64, f64, f64, usize), PostprocError> {
    if profile.datum_x == 0.0 || profile.datum_y == 0.0 {
        return Err(pattern_missing(profile, "datumX/datumY"));
    }
    if profile.square_count == 0 || profile.square_spacing <= 0.0 {
        return Err(pattern_missing(profile, "squareSpacing/squareCount"));
    }
    Ok((
        profile.datum_x,
        profile.datum_y,
        profile.square_spacing,
        profile.square_count,
    ))
}

/// 「档里缺图案参数」那一句。说清**哪一档缺哪个键** —— 与校验期同口径。
fn pattern_missing(profile: &ModelProfile, keys: &str) -> PostprocError {
    PostprocError::Calibration {
        message: format!(
            "档 '{}' 缺 {keys}（presets/calibration_models.toml）",
            profile.id
        ),
    }
}

/// 圆环阵列规划出的一环（坐标已是切片物理坐标，相对 model_bbox 左下角 + datum）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedRing {
    pub col: usize,
    pub row: usize,
    /// 圆片基中心（未加校准偏移）。
    pub base_x: f64,
    pub base_y: f64,
    /// 该环的偏移量（最中间环为 0）。
    pub offset_x: f64,
    pub offset_y: f64,
    /// 胶圈圆心 = 基中心 + 偏移。
    pub cx: f64,
    pub cy: f64,
    /// 圆上起点（朝向前后相邻环中心中点；最后一环朝上一环）。
    pub sx: f64,
    pub sy: f64,
}

fn dist2_xy(a: &PlannedRing, b: &PlannedRing) -> f64 {
    let dx = a.cx - b.cx;
    let dy = a.cy - b.cy;
    dx * dx + dy * dy
}

fn dist_xy(a: &PlannedRing, b: &PlannedRing) -> f64 {
    dist2_xy(a, b).sqrt()
}

/// 圆环访问顺序：`row`/`col` 为固定顺序，`shortest` 为起点固定后最近邻 + 2-opt。
fn ring_order_indices(rings: &[PlannedRing], rg: &RingGrid) -> Vec<usize> {
    let cols = rg.columns;
    let rows = rg.rows;
    let n = rings.len();
    match rg.order {
        RingOrder::Row => (0..n).collect(),
        RingOrder::Col => {
            let mut out = Vec::with_capacity(n);
            for col in 0..cols {
                for row in 0..rows {
                    out.push(row * cols + col);
                }
            }
            out
        }
        RingOrder::Shortest => {
            let start_idx = match rg.start {
                RingStart::Center => (rows / 2) * cols + (cols / 2),
                RingStart::First => 0,
            };
            let mut visited = vec![false; n];
            let mut order = Vec::with_capacity(n);
            let mut cur = start_idx.min(n.saturating_sub(1));
            visited[cur] = true;
            order.push(cur);
            while order.len() < n {
                let mut best: Option<usize> = None;
                let mut best_d = f64::INFINITY;
                for (i, r) in rings.iter().enumerate() {
                    if visited[i] {
                        continue;
                    }
                    let d = dist2_xy(&rings[cur], r);
                    if d < best_d {
                        best_d = d;
                        best = Some(i);
                    }
                }
                let Some(next) = best else { break };
                visited[next] = true;
                order.push(next);
                cur = next;
            }
            /* 2-opt：固定起点，反复反转 [i..=j] 直到无改进。 */
            let mut improved = true;
            let mut guard = 0usize;
            while improved && guard < 200 {
                improved = false;
                guard += 1;
                for i in 1..n.saturating_sub(1) {
                    for j in (i + 1)..n {
                        let a = order[i - 1];
                        let b = order[i];
                        let c = order[j];
                        let next = order.get(j + 1).copied();
                        let old = dist_xy(&rings[a], &rings[b])
                            + next.map_or(0.0, |d| dist_xy(&rings[c], &rings[d]));
                        let new = dist_xy(&rings[a], &rings[c])
                            + next.map_or(0.0, |d| dist_xy(&rings[b], &rings[d]));
                        if new + 1e-9 < old {
                            order[i..=j].reverse();
                            improved = true;
                        }
                    }
                }
            }
            order
        }
    }
}

/// 按档里的 `ringGrid` 规划 81（或任意列×行）个胶圈：基中心、偏移、最短顺序与圆上起点。
pub(crate) fn plan_ring_grid(
    rg: &RingGrid,
    model_bbox: &BBox,
    datum_x: f64,
    datum_y: f64,
) -> Vec<PlannedRing> {
    /* 顺序与起点方向先在「板局部坐标」算，最后再平移到物理坐标：
     * 这样排布顺序不随板在热床上的位置/浮点舍入改变，且与工作台 TS 逐位一致。 */
    let origin_x = model_bbox.x_min + datum_x;
    let origin_y = model_bbox.y_min + datum_y;
    let cols = rg.columns;
    let rows = rg.rows;
    let mid_c = (cols as f64 - 1.0) / 2.0;
    let mid_r = (rows as f64 - 1.0) / 2.0;
    let mut rings = Vec::with_capacity(cols.saturating_mul(rows));
    for row in 0..rows {
        for col in 0..cols {
            let base_x = rg.center_x + (col as f64 - mid_c) * rg.spacing;
            let base_y = rg.center_y + (row as f64 - mid_r) * rg.spacing;
            let offset_x = (col as f64 - mid_c) * rg.offset_step_x;
            let offset_y = (row as f64 - mid_r) * rg.offset_step_y;
            rings.push(PlannedRing {
                col,
                row,
                base_x,
                base_y,
                offset_x,
                offset_y,
                cx: base_x + offset_x,
                cy: base_y + offset_y,
                sx: 0.0,
                sy: 0.0,
            });
        }
    }
    let order = ring_order_indices(&rings, rg);
    let n = order.len();
    let mut planned: Vec<PlannedRing> = Vec::with_capacity(n);
    for (pos, &idx) in order.iter().enumerate() {
        let mut ring = rings[idx].clone();
        let prev = pos.checked_sub(1).map(|p| order[p]);
        let next = order.get(pos + 1).copied();
        /* 目标方向：前后相邻环中心的中点；首/尾用唯一相邻环；无邻居用 +X。 */
        let target = match (prev, next) {
            (Some(p), Some(nx)) => Some((
                (rings[p].cx + rings[nx].cx) / 2.0,
                (rings[p].cy + rings[nx].cy) / 2.0,
            )),
            (None, Some(nx)) => Some((rings[nx].cx, rings[nx].cy)),
            (Some(p), None) => Some((rings[p].cx, rings[p].cy)),
            (None, None) => None,
        };
        let mut dx = target.map_or(1.0, |(tx, _)| tx - ring.cx);
        let mut dy = target.map_or(0.0, |(_, ty)| ty - ring.cy);
        let mut len = (dx * dx + dy * dy).sqrt();
        if len < 1e-9 {
            /* 共线时中点与圆心重合：退化为朝下一环（末环朝上一环）。 */
            let fallback = next.or(prev);
            if let Some(fb) = fallback {
                dx = rings[fb].cx - ring.cx;
                dy = rings[fb].cy - ring.cy;
                len = (dx * dx + dy * dy).sqrt();
            }
        }
        if len < 1e-9 {
            dx = 1.0;
            dy = 0.0;
            len = 1.0;
        }
        ring.sx = ring.cx + rg.radius * dx / len;
        ring.sy = ring.cy + rg.radius * dy / len;
        planned.push(ring);
    }
    for ring in &mut planned {
        ring.base_x += origin_x;
        ring.base_y += origin_y;
        ring.cx += origin_x;
        ring.cy += origin_y;
        ring.sx += origin_x;
        ring.sy += origin_y;
    }
    planned
}

/// 单环涂胶轨迹点（与工作台 TS `ringGluePoints` 同一算法）：
/// - `fill_gap <= 0`：只画闭合外圈（起点 + `segments` 段回到起点）；
/// - `fill_gap > 0`：先画一圈精确半径 `radius` 的闭合外圈，再从 `radius - fill_gap` 连续向内
///   螺线收进圆心（相邻圈径向间距 = `fill_gap`），像实心胶点，最后一点为圆心 `(cx, cy)`。
///
/// 若 `fill_gap >= radius`（内圈放不下），只画外圈。
pub(crate) fn ring_glue_points(
    ring: &PlannedRing,
    radius: f64,
    segments: usize,
    fill_gap: f64,
) -> Vec<(f64, f64)> {
    let start_angle = (ring.sy - ring.cy).atan2(ring.sx - ring.cx);
    let mut pts = Vec::with_capacity(segments + 1);
    pts.push((ring.sx, ring.sy));
    for k in 1..segments {
        let a = start_angle + std::f64::consts::TAU * (k as f64) / (segments as f64);
        pts.push((ring.cx + radius * a.cos(), ring.cy + radius * a.sin()));
    }
    pts.push((ring.sx, ring.sy));

    let r_inner = radius - fill_gap;
    if fill_gap > 0.0 && r_inner > 1e-9 {
        let turns_inner = r_inner / fill_gap;
        let n_steps = ((turns_inner * (segments as f64)).ceil() as usize).max(1);
        for k in 1..n_steps {
            let t = (k as f64) / (n_steps as f64);
            let r_k = r_inner * (1.0 - t);
            let a = start_angle + std::f64::consts::TAU * turns_inner * t;
            pts.push((ring.cx + r_k * a.cos(), ring.cy + r_k * a.sin()));
        }
        pts.push((ring.cx, ring.cy));
    }
    pts
}

/// 按圆环阵列输出胶圈 G-code（与 `strokes` 分支同口径：直落、同胶面 Z、同速度、抬笔空驶）。
#[allow(clippy::too_many_arguments)]
fn emit_ring_grid_glue(
    output: &mut Vec<String>,
    ir_data: &Ir,
    profile: &ModelProfile,
    pattern: &XyPattern,
    rg: &RingGrid,
    rings: &[PlannedRing],
    xy_dwell_ms: i64,
) -> Result<(), PostprocError> {
    let base_z = profile.insert_before_z.unwrap_or(0.4);
    let glue_z = round3(base_z + ir_data.toolhead.z_offset - 0.1);
    let lift_z = round3(base_z + ir_data.toolhead.z_offset + pattern.lift_z);
    let travel_f = format!(
        "G1 F{}",
        format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
    );
    let stroke_f = format!("G1 F{}", format_speed(ir_data.toolhead.max_speed));
    let xy = |x: f64, y: f64| -> String {
        format!(
            "G1 X{} Y{}",
            format_float(round3(x)),
            format_float(round3(y))
        )
    };
    let travel_to = |x: f64, y: f64, out: &mut Vec<String>| -> Result<(), PostprocError> {
        out.push(travel_f.clone());
        out.push(process_gcode_offset(
            &xy(x, y),
            PathFact::glue_travel(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset,
            OffsetMode::Calibration,
            ir_data,
        )?);
        Ok(())
    };
    let glue_to = |x: f64, y: f64, out: &mut Vec<String>| -> Result<(), PostprocError> {
        out.push(process_gcode_offset(
            &xy(x, y),
            PathFact::glue_stroke(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?);
        Ok(())
    };
    let plunge = |out: &mut Vec<String>| -> Result<(), PostprocError> {
        out.push(process_gcode_offset(
            &format!("G1 Z{}", format_z(glue_z)),
            PathFact::glue_stroke(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?);
        Ok(())
    };
    for ring in rings {
        let pts = ring_glue_points(ring, rg.radius, rg.segments, rg.fill_gap);
        travel_to(ring.sx, ring.sy, output)?;
        output.push(format!("G1 Z{}", format_z(lift_z)));
        output.push(stroke_f.clone());
        if pattern.plunge_right_angle || pts.len() < 2 {
            plunge(output)?;
            for &(px, py) in pts.iter().skip(1) {
                glue_to(px, py, output)?;
            }
        } else {
            let draw = format!(
                "G1 X{} Y{} Z{}",
                format_float(round3(pts[1].0)),
                format_float(round3(pts[1].1)),
                format_z(glue_z)
            );
            output.push(process_gcode_offset(
                &draw,
                PathFact::glue_stroke(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                0.0,
                OffsetMode::Calibration,
                ir_data,
            )?);
            for &(px, py) in pts.iter().skip(2) {
                glue_to(px, py, output)?;
            }
        }
        if !profile.no_dwell {
            output.push(format!("G4 P{xy_dwell_ms}"));
        }
        output.push(format!("G1 Z{}", format_z(lift_z)));
    }
    Ok(())
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

/// 单个矩形的局部轨迹模板（相对矩形左下角 0,0）：内圈 → 外圈 → 45° 之字填充。
/// 只生成一份，所有矩形都按各自主点平移复用，不重复生成。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RectGlueTemplate {
    pub w: f64,
    pub h: f64,
    /// 内圈闭环（右上 → 左上 → 左下 → 右下 → 右上，局部坐标）。
    pub inner: Vec<(f64, f64)>,
    /// 外圈闭环（路径外框本身，同序，局部坐标）。
    pub outer: Vec<(f64, f64)>,
    /// 45° 之字填充连续折线（y−x=c 交替方向、边界短接，局部坐标）。
    pub fill: Vec<(f64, f64)>,
}

/// 一个矩形在板上的摆放（仅位置/外框，坐标已是物理 mm：`model_bbox.min + datum + 局部`）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlannedRect {
    pub index: usize,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub cx: f64,
    pub cy: f64,
    /// 最右预留在槽位里占位但不生成涂胶路径（0.2 精度的最右格）。
    pub reserved: bool,
}

/// 矩形涂胶规划结果：唯一一份模板 + 各矩形摆放。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RectGluePlan {
    pub template: RectGlueTemplate,
    pub rects: Vec<PlannedRect>,
}

/// 矩形内 45° 之字填充点（与工作台 TS `rectZigzagPoints` 同算法）。
fn rect_zigzag_points(x0: f64, y0: f64, x1: f64, y1: f64, step: f64) -> Vec<(f64, f64)> {
    if !(x1 - x0 > 1e-6 && y1 - y0 > 1e-6 && step > 1e-6) {
        return Vec::new();
    }
    let c_min = y0 - x1;
    let c_max = y1 - x0;
    let eps = 1e-9;
    let mut cs = Vec::new();
    let mut c = c_min + step * 0.5;
    while c < c_max - eps {
        cs.push(c);
        c += step;
    }
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for (k, &c) in cs.iter().enumerate() {
        let ax = x0.max(y0 - c);
        let ay = ax + c;
        let bx = x1.min(y1 - c);
        let by = bx + c;
        if bx - ax <= 1e-6 {
            continue;
        }
        let a = (round3(ax), round3(ay));
        let b = (round3(bx), round3(by));
        let (s, e) = if k % 2 == 0 { (a, b) } else { (b, a) };
        if pts.last().is_none_or(|last| {
            let dx = last.0 - s.0;
            let dy = last.1 - s.1;
            dx * dx + dy * dy > 1e-12
        }) {
            pts.push(s);
        }
        pts.push(e);
    }
    pts
}

/// 生成唯一一份矩形轨迹模板（相对左下角 0,0；内圈 / 填充相对外框内缩）。
pub(crate) fn build_rect_glue_template(rg: &RectGlue) -> RectGlueTemplate {
    let w = round4(rg.rect_w);
    let h = round4(rg.rect_h);
    let li = round4(rg.loop_inset);
    let ix1 = round4(w - li);
    let iy1 = round4(h - li);
    let inner = if ix1 - li > 1e-6 && iy1 - li > 1e-6 {
        vec![(ix1, iy1), (li, iy1), (li, li), (ix1, li), (ix1, iy1)]
    } else {
        Vec::new()
    };
    let outer = vec![(w, h), (0.0, h), (0.0, 0.0), (w, 0.0), (w, h)];
    let fi = round4(rg.fill_inset);
    let fill = rect_zigzag_points(fi, fi, round4(w - fi), round4(h - fi), rg.fill_step);
    RectGlueTemplate {
        w,
        h,
        inner,
        outer,
        fill,
    }
}

/// 按档里的 `rectGlue` 规划全部矩形：模板只生成一次，各矩形仅记录摆放位置。
/// `centerX` 是**中位锚点 / 中间矩形的左缘**（对齐中间垫块中心，按参照 STL：
/// 矩形左缘落在中位上）；`centerY` 是矩形中心 Y。左右按
/// `(i − 中心下标) × (pitch + offsetStep)` 展开左缘（`pitch` 是垫块中心距，
/// `offsetStep` 是每列相对垫块的偏移步距）。
pub(crate) fn plan_rect_glue(
    rg: &RectGlue,
    model_bbox: &BBox,
    datum_x: f64,
    datum_y: f64,
) -> RectGluePlan {
    let template = build_rect_glue_template(rg);
    let origin_x = model_bbox.x_min + datum_x;
    let origin_y = model_bbox.y_min + datum_y;
    let count = rg.count.min(64);
    let center_idx = (count as f64 - 1.0) / 2.0;
    let spacing = rg.pitch + rg.offset_step;
    let mut rects = Vec::with_capacity(count);
    for i in 0..count {
        let x0_local = round4(rg.center_x + (i as f64 - center_idx) * spacing);
        let x1_local = round4(x0_local + template.w);
        let cy_local = round4(rg.center_y);
        let y0_local = round4(cy_local - template.h / 2.0);
        let y1_local = round4(y0_local + template.h);
        rects.push(PlannedRect {
            index: i,
            x0: x0_local + origin_x,
            y0: y0_local + origin_y,
            x1: x1_local + origin_x,
            y1: y1_local + origin_y,
            cx: round4((x0_local + x1_local) / 2.0) + origin_x,
            cy: round4((y0_local + y1_local) / 2.0) + origin_y,
            reserved: rg.reserve_right && i + 1 == count,
        });
    }
    RectGluePlan { template, rects }
}

/// 按矩形涂胶档输出 G-code（胶笔口径：不写 E；`noDwell` 时不写 G4）。
#[allow(clippy::too_many_arguments)]
fn emit_rect_glue(
    output: &mut Vec<String>,
    ir_data: &Ir,
    profile: &ModelProfile,
    pattern: &XyPattern,
    plan: &RectGluePlan,
    xy_dwell_ms: i64,
) -> Result<(), PostprocError> {
    let base_z = profile.insert_before_z.unwrap_or(0.4);
    let glue_z = round3(base_z + ir_data.toolhead.z_offset - 0.1);
    let lift_z = round3(base_z + ir_data.toolhead.z_offset + pattern.lift_z);
    let travel_f = format!(
        "G1 F{}",
        format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
    );
    let stroke_f = format!("G1 F{}", format_speed(ir_data.toolhead.max_speed));
    let xy = |x: f64, y: f64| -> String {
        format!(
            "G1 X{} Y{}",
            format_float(round3(x)),
            format_float(round3(y))
        )
    };
    let travel_to = |x: f64, y: f64, out: &mut Vec<String>| -> Result<(), PostprocError> {
        out.push(travel_f.clone());
        out.push(process_gcode_offset(
            &xy(x, y),
            PathFact::glue_travel(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset,
            OffsetMode::Calibration,
            ir_data,
        )?);
        Ok(())
    };
    let glue_to = |x: f64, y: f64, out: &mut Vec<String>| -> Result<(), PostprocError> {
        out.push(process_gcode_offset(
            &xy(x, y),
            PathFact::glue_stroke(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?);
        Ok(())
    };
    let plunge = |out: &mut Vec<String>| -> Result<(), PostprocError> {
        out.push(process_gcode_offset(
            &format!("G1 Z{}", format_z(glue_z)),
            PathFact::glue_stroke(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?);
        Ok(())
    };
    let lanes = [
        &plan.template.inner,
        &plan.template.outer,
        &plan.template.fill,
    ];
    for rect in &plan.rects {
        if rect.reserved {
            continue;
        }
        let at = |(lx, ly): (f64, f64)| -> (f64, f64) { (rect.x0 + lx, rect.y0 + ly) };
        for local in lanes {
            if local.len() < 2 {
                continue;
            }
            let start = at(local[0]);
            travel_to(start.0, start.1, output)?;
            output.push(format!("G1 Z{}", format_z(lift_z)));
            output.push(stroke_f.clone());
            if pattern.plunge_right_angle || local.len() < 2 {
                plunge(output)?;
                for &lp in local.iter().skip(1) {
                    let (px, py) = at(lp);
                    glue_to(px, py, output)?;
                }
            } else {
                let (px, py) = at(local[1]);
                let draw = format!(
                    "G1 X{} Y{} Z{}",
                    format_float(round3(px)),
                    format_float(round3(py)),
                    format_z(glue_z)
                );
                output.push(process_gcode_offset(
                    &draw,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                for &lp in local.iter().skip(2) {
                    let (px, py) = at(lp);
                    glue_to(px, py, output)?;
                }
            }
            if !profile.no_dwell {
                output.push(format!("G4 P{xy_dwell_ms}"));
            }
            output.push(format!("G1 Z{}", format_z(lift_z)));
        }
    }
    Ok(())
}

/// `generateXYCalibrationNew`（generator_new.go:47-220）：BBox 感知的 XY 校准。
///
/// 与经典 `generate_xy_calibration` 的差异（四处，都容易漏）：
/// 1. 坐标相对 `model_bbox` 左下角，**不读机型固定坐标**，因此也没有
///    「机型维度缺失就返回 `Ok(None)`」那道早退；
/// 2. 每轮末尾有 `G4 P{xy_dwell_ms}` —— 经典分支根本不消费 dwell 参数；
/// 3. 先横线（H）11 轮再竖线（V）11 轮，经典分支是先 Y 线再 X 线；
/// 4. mount/unmount 行逐行过 `filter_e_moves`。
#[allow(clippy::too_many_arguments)]
fn generate_xy_calibration_new(
    mode: &str,
    mt: &str,
    ir_data: &Ir,
    model_bbox: &BBox,
    centroid: CentroidResult,
    xy_dwell_ms: i64,
    receipt: Option<&mut CalibrationReceipt>,
    ornaments: BlockOrnaments,
) -> Result<Option<Vec<String>>, PostprocError> {
    let profile = resolve_profile(mode, model_bbox, "generate_xy_calibration_new")?;
    if let Some(r) = receipt {
        *r = CalibrationReceipt::with_profile(model_bbox, profile);
    }
    let expect = profile.centroid;
    let pattern = profile.pattern.as_ref().ok_or_else(|| {
        pattern_missing(profile, "[models.pattern] —— XY 图案那七个偏移没有别的来源")
    })?;

    if centroid.valid {
        check_rotation_by_centroid(
            centroid,
            model_bbox,
            expect.dx_sign,
            expect.dy_sign,
            mode,
            expect.min_ratio,
            "generate_xy_calibration_new",
            expect.square,
            0,
        )?;
    }

    let mut output: Vec<String> = Vec::new();
    output.push(
        if mode == "XOffset" {
            "; X Offset Calibration"
        } else {
            "; XY Offset Calibration"
        }
        .to_string(),
    );
    push_calibration_home(&mut output, ir_data);
    output.push(";Rising nozzle to avoid collision".to_string());
    push_safe_z(&mut output, ir_data);
    let (mount, unmount) = filtered_mount_unmount_lines(ir_data);
    if ornaments.head {
        output.push(";Mounting Toolhead".to_string());
        output.extend(mount);
        output.push(";Toolhead Mounted".to_string());
        output = append_calibe_sing(output, mt);
    }

    /* ★ 2026-12-25：`strokes` 非空（xy-ease 的 20 条线）⇒ 走新分支：
     *  - 中途插入层 `insertBeforeZ`（0.4）就是画线板面
     *  - 胶面 Z（喷嘴）= insertBeforeZ + 用户笔偏移 Z − 0.1（所有线同高；笔尖离板面 0.3、压板面 0.1）
     *  - 涂胶速度 = 用户「涂胶移动速度」toolhead.max_speed；空驶 = machine.travel_speed
     *  - 不走 cali 阶梯：清单里就是绝对坐标（相对 3MF 网格归零坐标左下角，需叠加 datumX/datumY
     *    才是切片实测挤出包围盒口径；datum 缺省 0 = 旧口径）
     *  - 抬笔高度 = insertBeforeZ + toolhead.z_offset + pattern.liftZ（默认 3.0）
     */
    if let Some(rgl) = &pattern.rect_glue {
        /* 2026-12-27：第 7 盘独立 X 校准（xoffset-rect）：路径外框 = 给定矩形尺寸本身
         * （不按线宽放大/内缩），每矩形 内圈 → 外圈 → 45° 之字填充，子路径间抬笔空驶；
         * 后处理前用户选的精度（0.2/0.5/1.0/2.0）覆盖档里的槽位数与最右预留；
         * 胶面 Z = insertBeforeZ + toolhead.z_offset − 0.1，抬笔 Z = insertBeforeZ +
         * toolhead.z_offset + liftZ；不写 E，noDwell 不写 G4。 */
        let effective = rgl.effective_for_precision(ir_data.safety.x_calibration_precision);
        let plan = plan_rect_glue(&effective, model_bbox, pattern.datum_x, pattern.datum_y);
        emit_rect_glue(&mut output, ir_data, profile, pattern, &plan, xy_dwell_ms)?;
    } else if let Some(rg) = &pattern.ring_grid {
        /* ★ 2026-12-26：圆环阵列（xy-ring，9×9 圆环一次性 XY 校准）：
         *  - 胶圈中心 = 基中心 + 偏移（中心环 0，其余按 offsetStep 每格偏移）；
         *  - 顺序按 ringGrid.order（默认 shortest：中心环起步，最近邻 + 2-opt）；
         *  - 每环圆上起点朝向前后相邻环中心中点，环间抬笔空驶；
         *  - 其余走法（直落、胶面 Z、抬笔高度、速度、noDwell）与 strokes 分支同口径。 */
        let rings = plan_ring_grid(rg, model_bbox, pattern.datum_x, pattern.datum_y);
        emit_ring_grid_glue(
            &mut output,
            ir_data,
            profile,
            pattern,
            rg,
            &rings,
            xy_dwell_ms,
        )?;
    } else if !pattern.strokes.is_empty() {
        let base_z = profile.insert_before_z.unwrap_or(0.4);
        let glue_z = round3(base_z + ir_data.toolhead.z_offset - 0.1);
        let lift_z = round3(base_z + ir_data.toolhead.z_offset + pattern.lift_z);
        let travel_f = format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
        );
        let stroke_f = format!("G1 F{}", format_speed(ir_data.toolhead.max_speed));
        let xy = |x: f64, y: f64| -> String {
            format!(
                "G1 X{} Y{}",
                format_float(round3(x)),
                format_float(round3(y))
            )
        };
        let travel_to = |x: f64, y: f64, out: &mut Vec<String>| -> Result<(), PostprocError> {
            out.push(travel_f.clone());
            out.push(process_gcode_offset(
                &xy(x, y),
                PathFact::glue_travel(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                ir_data.toolhead.z_offset,
                OffsetMode::Calibration,
                ir_data,
            )?);
            Ok(())
        };
        let glue_to = |x: f64, y: f64, out: &mut Vec<String>| -> Result<(), PostprocError> {
            out.push(process_gcode_offset(
                &xy(x, y),
                PathFact::glue_stroke(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                0.0,
                OffsetMode::Calibration,
                ir_data,
            )?);
            Ok(())
        };
        let plunge = |out: &mut Vec<String>| -> Result<(), PostprocError> {
            out.push(process_gcode_offset(
                &format!("G1 Z{}", format_z(glue_z)),
                PathFact::glue_stroke(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                0.0,
                OffsetMode::Calibration,
                ir_data,
            )?);
            Ok(())
        };
        for s in &pattern.strokes {
            let sx = model_bbox.x_min + pattern.datum_x + s.x1;
            let sy = model_bbox.y_min + pattern.datum_y + s.y1;
            let ex = model_bbox.x_min + pattern.datum_x + s.x2;
            let ey = model_bbox.y_min + pattern.datum_y + s.y2;
            if !pattern.stroke_offsets.is_empty() {
                /* 多趟偏移：原线留空，按 stroke_offsets 逐趟画平行线，偶数沿原线方向、
                 * 奇数反向，趟与趟之间落笔衔接（0.05mm 横向短接），整条线结束抬笔一次。 */
                let len = ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt();
                let nx = if len > 1e-9 { (ey - sy) / len } else { 0.0 };
                let ny = if len > 1e-9 { -(ex - sx) / len } else { 0.0 };
                let segs: Vec<(f64, f64, f64, f64)> = pattern
                    .stroke_offsets
                    .iter()
                    .enumerate()
                    .map(|(i, &o)| {
                        let ax = round3(sx + o * nx);
                        let ay = round3(sy + o * ny);
                        let bx = round3(ex + o * nx);
                        let by = round3(ey + o * ny);
                        if i % 2 == 0 {
                            (ax, ay, bx, by)
                        } else {
                            (bx, by, ax, ay)
                        }
                    })
                    .collect();
                let first = segs[0];
                travel_to(first.0, first.1, &mut output)?;
                output.push(format!("G1 Z{}", format_z(lift_z)));
                output.push(stroke_f.clone());
                if pattern.plunge_right_angle {
                    plunge(&mut output)?;
                    glue_to(first.2, first.3, &mut output)?;
                } else {
                    let draw = format!(
                        "G1 X{} Y{} Z{}",
                        format_float(first.2),
                        format_float(first.3),
                        format_z(glue_z)
                    );
                    output.push(process_gcode_offset(
                        &draw,
                        PathFact::glue_stroke(PathOrigin::Calibration),
                        ir_data.toolhead.x_offset,
                        ir_data.toolhead.y_offset,
                        0.0,
                        OffsetMode::Calibration,
                        ir_data,
                    )?);
                }
                for &seg in segs.iter().skip(1) {
                    glue_to(seg.0, seg.1, &mut output)?;
                    glue_to(seg.2, seg.3, &mut output)?;
                }
                if !profile.no_dwell {
                    output.push(format!("G4 P{xy_dwell_ms}"));
                }
                output.push(format!("G1 Z{}", format_z(lift_z)));
                continue;
            }
            output.push(travel_f.clone());
            output.push(process_gcode_offset(
                &xy(sx, sy),
                PathFact::glue_travel(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset,
                ir_data.toolhead.z_offset,
                OffsetMode::Calibration,
                ir_data,
            )?);
            output.push(format!("G1 Z{}", format_z(lift_z)));
            output.push(stroke_f.clone());
            if pattern.plunge_right_angle {
                output.push(process_gcode_offset(
                    &format!("G1 Z{}", format_z(glue_z)),
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                output.push(process_gcode_offset(
                    &xy(ex, ey),
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                if pattern.round_trip {
                    output.push(process_gcode_offset(
                        &xy(sx, sy),
                        PathFact::glue_stroke(PathOrigin::Calibration),
                        ir_data.toolhead.x_offset,
                        ir_data.toolhead.y_offset,
                        0.0,
                        OffsetMode::Calibration,
                        ir_data,
                    )?);
                }
            } else {
                /* 斜降：X/Y 与 Z 同句（与旧模板的 `!plunge_right_angle` 同口径） */
                let draw = format!(
                    "G1 X{} Y{} Z{}",
                    format_float(round3(ex)),
                    format_float(round3(ey)),
                    format_z(glue_z)
                );
                output.push(process_gcode_offset(
                    &draw,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
            }
            if !profile.no_dwell {
                output.push(format!("G4 P{xy_dwell_ms}"));
            }
            output.push(format!("G1 Z{}", format_z(lift_z)));
        }
    } else {
        let line_spacing = pattern
            .line_spacing
            .expect("validate 已保证旧模板七偏移齐全（lineSpacing）");
        let h_line_offset_y = pattern
            .h_line_offset_y
            .expect("validate 已保证旧模板七偏移齐全（hLineOffsetY）");
        let h_line_start_x = pattern
            .h_line_start_x
            .expect("validate 已保证旧模板七偏移齐全（hLineStartX）");
        let h_line_end_x = pattern
            .h_line_end_x
            .expect("validate 已保证旧模板七偏移齐全（hLineEndX）");
        let v_line_offset_x = pattern
            .v_line_offset_x
            .expect("validate 已保证旧模板七偏移齐全（vLineOffsetX）");
        let v_line_start_y = pattern
            .v_line_start_y
            .expect("validate 已保证旧模板七偏移齐全（vLineStartY）");
        let v_line_end_y = pattern
            .v_line_end_y
            .expect("validate 已保证旧模板七偏移齐全（vLineEndY）");
        let cali_start = match mode {
            "Precise" => -1.0,
            "Rough" => -2.5,
            _ => 0.0,
        };
        let cali_step = match mode {
            "Precise" => 0.2,
            "Rough" => 0.5,
            _ => 0.0,
        };
        let glue_z = round3(
            ir_data.machine.first_layer_height
                + ir_data.toolhead.z_offset
                + ir_data.glue.z_offset
                + pattern.stroke_z_offset,
        );
        let lift_z = round3(ir_data.machine.first_layer_height + ir_data.toolhead.z_offset + 3.0);
        let stroke_f = if pattern.stroke_speed_mm_s > 0.0 {
            format!(
                "G1 F{}",
                format_speed(pattern.stroke_speed_mm_s * MM_PER_MINUTE)
            )
        } else if ir_data.toolhead.max_speed > 10.0 {
            "G1 F300".to_string()
        } else {
            format!("G1 F{}", format_speed(ir_data.toolhead.max_speed))
        };

        // 第一段：11 条横线，Y 逐轮上移，Y 方向叠加待校准偏移。
        let mut cali_accumulate = cali_start;
        let mut offset_accumulate = 0.0f64;
        for _ in 0..11 {
            let line_y = model_bbox.y_min + h_line_offset_y + offset_accumulate;
            let start_x = model_bbox.x_min + h_line_start_x;
            let end_x = model_bbox.x_min + h_line_end_x;

            output.push(format!(
                "G1 F{}",
                format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
            ));
            let origin_cali_line = format!(
                "G1 X{} Y{}",
                format_float(round3(start_x)),
                format_float(round3(line_y))
            );
            output.push(process_gcode_offset(
                &origin_cali_line,
                PathFact::glue_travel(PathOrigin::Calibration),
                ir_data.toolhead.x_offset,
                ir_data.toolhead.y_offset + cali_accumulate,
                ir_data.toolhead.z_offset + ir_data.glue.z_offset,
                OffsetMode::Calibration,
                ir_data,
            )?);
            output.push(format!("G1 Z{}", format_z(lift_z)));
            output.push(stroke_f.clone());
            if pattern.plunge_right_angle {
                let plunge = format!("G1 Z{}", format_z(glue_z));
                output.push(process_gcode_offset(
                    &plunge,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset + cali_accumulate,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                let draw_line = format!(
                    "G1 X{} Y{}",
                    format_float(round3(end_x)),
                    format_float(round3(line_y))
                );
                output.push(process_gcode_offset(
                    &draw_line,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset + cali_accumulate,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                if pattern.round_trip {
                    let back_line = format!(
                        "G1 X{} Y{}",
                        format_float(round3(start_x)),
                        format_float(round3(line_y))
                    );
                    output.push(process_gcode_offset(
                        &back_line,
                        PathFact::glue_stroke(PathOrigin::Calibration),
                        ir_data.toolhead.x_offset,
                        ir_data.toolhead.y_offset + cali_accumulate,
                        0.0,
                        OffsetMode::Calibration,
                        ir_data,
                    )?);
                }
            } else {
                let draw_line = format!(
                    "G1 X{} Y{} Z{}",
                    format_float(round3(end_x)),
                    format_float(round3(line_y)),
                    format_z(round3(
                        ir_data.machine.first_layer_height
                            + ir_data.toolhead.z_offset
                            + ir_data.glue.z_offset
                    ))
                );
                output.push(process_gcode_offset(
                    &draw_line,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset,
                    ir_data.toolhead.y_offset + cali_accumulate,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
            }
            if !profile.no_dwell {
                output.push(format!("G4 P{xy_dwell_ms}"));
            }
            offset_accumulate += line_spacing;
            cali_accumulate += cali_step;
            output.push(format!("G1 Z{}", format_z(lift_z)));
        }

        // 第二段：11 条竖线，X 逐轮右移，X 方向叠加待校准偏移。
        let mut cali_accumulate = cali_start;
        let mut offset_accumulate = 0.0f64;
        for _ in 0..11 {
            let line_x = model_bbox.x_min + v_line_offset_x + offset_accumulate;
            let start_y = model_bbox.y_min + v_line_start_y;
            let end_y = model_bbox.y_min + v_line_end_y;

            output.push(format!(
                "G1 F{}",
                format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
            ));
            let origin_cali_line = format!(
                "G1 X{} Y{}",
                format_float(round3(line_x)),
                format_float(round3(start_y))
            );
            output.push(process_gcode_offset(
                &origin_cali_line,
                PathFact::glue_travel(PathOrigin::Calibration),
                ir_data.toolhead.x_offset + cali_accumulate,
                ir_data.toolhead.y_offset,
                ir_data.toolhead.z_offset + ir_data.glue.z_offset,
                OffsetMode::Calibration,
                ir_data,
            )?);
            output.push(format!("G1 Z{}", format_z(lift_z)));
            output.push(stroke_f.clone());
            if pattern.plunge_right_angle {
                let plunge = format!("G1 Z{}", format_z(glue_z));
                output.push(process_gcode_offset(
                    &plunge,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset + cali_accumulate,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                let draw_line = format!(
                    "G1 X{} Y{}",
                    format_float(round3(line_x)),
                    format_float(round3(end_y))
                );
                output.push(process_gcode_offset(
                    &draw_line,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset + cali_accumulate,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
                if pattern.round_trip {
                    let back_line = format!(
                        "G1 X{} Y{}",
                        format_float(round3(line_x)),
                        format_float(round3(start_y))
                    );
                    output.push(process_gcode_offset(
                        &back_line,
                        PathFact::glue_stroke(PathOrigin::Calibration),
                        ir_data.toolhead.x_offset + cali_accumulate,
                        ir_data.toolhead.y_offset,
                        0.0,
                        OffsetMode::Calibration,
                        ir_data,
                    )?);
                }
            } else {
                let draw_line = format!(
                    "G1 X{} Y{} Z{}",
                    format_float(round3(line_x)),
                    format_float(round3(end_y)),
                    format_z(round3(
                        ir_data.machine.first_layer_height
                            + ir_data.toolhead.z_offset
                            + ir_data.glue.z_offset
                    ))
                );
                output.push(process_gcode_offset(
                    &draw_line,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset + cali_accumulate,
                    ir_data.toolhead.y_offset,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
            }
            if !profile.no_dwell {
                output.push(format!("G4 P{xy_dwell_ms}"));
            }
            offset_accumulate += line_spacing;
            cali_accumulate += cali_step;
            output.push(format!("G1 Z{}", format_z(lift_z)));
        }
    }

    if ornaments.tail {
        push_safe_z(&mut output, ir_data);
        output.push(";Unmounting Toolhead".to_string());
        output.extend(unmount);
        output.push(";Toolhead Unmounted".to_string());
        output = append_calibe_sing(output, mt);
        output.push(TAIL_RAISE_LINE.to_string());
    }

    Ok(Some(output))
}

/// `generateZOffsetCalibrationNew`（generator_new.go:233-372）：BBox 感知的 Z 偏移校准。
///
/// 与经典 `generate_z_offset_calibration` 只差原点：经典读机型 `z_start_x/y`，
/// 这里用 `bbox` 左下角 + 档里的 `datumX/datumY`（现行档 0.079 / 3.755，
/// 2026-10-18 的延长版 0.079 / 4.755）。方块个数与间距也从同一档取。
/// 其余（`z_accumulate` 每轮 −0.1、A1 家族的 Floating Z、每轮尾部停留）逐行一致。
///
/// `loadCalibrationTemplate(template_dir, "z_offset_path_new.gcode")` 无 Rust 对位：
/// 本项目没有运行时模板目录，原口径 `template_dir` 为空时也回落到内嵌 `zOffsetSingLines`，
/// 所以这里直接用 `Z_OFFSET_SING_LINES`，与经典分支同源。
#[allow(clippy::too_many_arguments)]
fn generate_z_offset_calibration_new(
    mt: &str,
    ir_data: &Ir,
    model_bbox: &BBox,
    centroid: CentroidResult,
    z_dwell_ms: i64,
    receipt: Option<&mut CalibrationReceipt>,
    ornaments: BlockOrnaments,
) -> Result<Option<Vec<String>>, PostprocError> {
    let profile = resolve_profile("ZOffset", model_bbox, "generate_z_offset_calibration_new")?;
    if let Some(r) = receipt {
        *r = CalibrationReceipt::with_profile(model_bbox, profile);
    }
    let expect = profile.centroid;
    /* 新式可参数化涂胶（EASE2）：多排、逐格高度由 offsets 决定；
    旧档（无 glue）仍走 datumX/datumY + 单排 count 的老逻辑，输出逐字节不变。 */
    let glue_cfg = profile.glue.as_ref();
    let legacy_pattern = match glue_cfg {
        None => Some(z_pattern(profile)?),
        Some(_) => None,
    };
    let (datum_x, datum_y, spacing, count) = legacy_pattern.unwrap_or((0.0, 0.0, 0.0, 0));

    if centroid.valid {
        check_rotation_by_centroid(
            centroid,
            model_bbox,
            expect.dx_sign,
            expect.dy_sign,
            "ZOffset",
            expect.min_ratio,
            "generate_z_offset_calibration_new",
            expect.square,
            0,
        )?;
    }

    let sing_lines: Vec<&str> = Z_OFFSET_SING_LINES.to_vec();
    let (fr_calibe_x_start, fr_calibe_y_start) = match glue_cfg {
        Some(g) => (
            model_bbox.x_min + g.shift_x + g.rows[0].x,
            model_bbox.y_min + g.shift_y + g.rows[0].y,
        ),
        None => (model_bbox.x_min + datum_x, model_bbox.y_min + datum_y),
    };

    let mut output: Vec<String> = Vec::new();
    output.push("; ZOffset Calibration".to_string());
    push_calibration_home(&mut output, ir_data);
    output.push(";Rising nozzle to avoid collision".to_string());
    push_safe_z(&mut output, ir_data);
    let (mount, unmount) = filtered_mount_unmount_lines(ir_data);
    if ornaments.head {
        output.push(";Mounting Toolhead".to_string());
        output.extend(mount);
        output.push(";Toolhead Mounted".to_string());
        output = append_calibe_sing(output, mt);
    }

    if mt == "A1_MINI" || mt == "A1" {
        output.push(";Floating Z Calibration".to_string());
        output.push(format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
        ));
        let align_point = format!(
            "G1 X{} Y{}",
            format_float(round3(fr_calibe_x_start + 5.0)),
            format_float(round3(fr_calibe_y_start + 5.0))
        );
        output.push(process_gcode_offset(
            &align_point,
            PathFact::glue_travel(PathOrigin::Calibration),
            ir_data.toolhead.x_offset,
            ir_data.toolhead.y_offset,
            ir_data.toolhead.z_offset + ir_data.glue.z_offset,
            OffsetMode::Calibration,
            ir_data,
        )?);
        for _ in 0..5 {
            output.push("G1 Z3.4".to_string());
            output.push("G1 Z5".to_string());
        }
    }

    if let Some(g) = glue_cfg {
        let base_z = profile.insert_before_z.unwrap_or(0.4);
        let path = scale_glue_template(g.square_w, g.square_h);
        for row in &g.rows {
            for ci in 0..row.count {
                let cell_x = model_bbox.x_min + g.shift_x + row.x + ci as f64 * row.spacing;
                let cell_y = model_bbox.y_min + g.shift_y + row.y;
                let offset = row.offsets[ci];
                let z_nozzle =
                    round3(base_z + ir_data.toolhead.z_offset + ir_data.glue.z_offset + offset);
                emit_parametric_glue_round(
                    &mut output,
                    ir_data,
                    &path,
                    cell_x,
                    cell_y,
                    z_nozzle,
                    profile.no_dwell,
                    z_dwell_ms,
                )?;
            }
        }
    } else {
        let mut z_accumulate = 0.5f64;
        let mut offset_accumulate = 0.0f64;

        for _ in 0..count {
            output.push(format!(
                "G1 F{}",
                format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
            ));
            if sing_lines.len() > 1 {
                output.push(process_gcode_offset(
                    sing_lines[1],
                    PathFact::glue_travel(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset + offset_accumulate + fr_calibe_x_start,
                    ir_data.toolhead.y_offset + fr_calibe_y_start,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
            }
            output.push(format!("G1 F{}", format_speed(ir_data.toolhead.max_speed)));
            output.push(format!(
                "G1 Z{}",
                format_z(round3(
                    0.4 + ir_data.toolhead.z_offset + ir_data.glue.z_offset + z_accumulate
                ))
            ));
            for sing_line in &sing_lines {
                output.push(process_gcode_offset(
                    sing_line,
                    PathFact::glue_stroke(PathOrigin::Calibration),
                    ir_data.toolhead.x_offset + offset_accumulate + fr_calibe_x_start,
                    ir_data.toolhead.y_offset + fr_calibe_y_start,
                    0.0,
                    OffsetMode::Calibration,
                    ir_data,
                )?);
            }
            z_accumulate -= 0.1;
            offset_accumulate += spacing;
            output.push(format!(
                "G1 Z{}",
                format_z(round3(ir_data.toolhead.z_offset + 6.0))
            ));
            if !profile.no_dwell {
                output.push(format!("G4 P{z_dwell_ms}"));
            }
        }
    }

    if ornaments.tail {
        push_safe_z(&mut output, ir_data);
        output.push(";Unmounting Toolhead".to_string());
        output.extend(unmount);
        output.push(";Toolhead Unmounted".to_string());
        output = append_calibe_sing(output, mt);
        output.push(TAIL_RAISE_LINE.to_string());
    }

    Ok(Some(output))
}

/// 旧 `Z_OFFSET_SING_LINES` 模板的坐标范围：x/y 都在 `[0.417, 9.583]`（边长 9.166）。
const GLUE_TEMPLATE_ORIGIN: f64 = 0.417;
const GLUE_TEMPLATE_SIZE: f64 = 9.166;

/// 按目标方块尺寸等比缩放旧斜向蛇形模板：宽 `w`、高 `h` 的方块内铺满同风格涂胶路径。
/// 坐标改成相对方块左下角（0..w / 0..h），E 值同步按比例缩放（默认尺寸时与原值一致）。
fn scale_glue_template(w: f64, h: f64) -> Vec<String> {
    let sx = w / GLUE_TEMPLATE_SIZE;
    let sy = h / GLUE_TEMPLATE_SIZE;
    let se = (sx + sy) / 2.0;
    Z_OFFSET_SING_LINES
        .iter()
        .map(|line| {
            let mut x = GLUE_TEMPLATE_ORIGIN;
            let mut y = GLUE_TEMPLATE_ORIGIN;
            let mut e: Option<f64> = None;
            if let Some(rest) = line.strip_prefix("G1 ") {
                for tok in rest.split_whitespace() {
                    if let Some(v) = tok.strip_prefix('X').and_then(|s| s.parse::<f64>().ok()) {
                        x = v;
                    } else if let Some(v) =
                        tok.strip_prefix('Y').and_then(|s| s.parse::<f64>().ok())
                    {
                        y = v;
                    } else if let Some(v) =
                        tok.strip_prefix('E').and_then(|s| s.parse::<f64>().ok())
                    {
                        e = Some(v);
                    }
                }
            }
            let nx = round3((x - GLUE_TEMPLATE_ORIGIN) * sx);
            let ny = round3((y - GLUE_TEMPLATE_ORIGIN) * sy);
            match e {
                Some(ev) => format!(
                    "G1 X{} Y{} E{}",
                    format_float(nx),
                    format_float(ny),
                    format_e_value(round3(ev * se))
                ),
                None => format!("G1 X{} Y{}", format_float(nx), format_float(ny)),
            }
        })
        .collect()
}

/// 发射一轮参数化涂胶（一个方块）：抬笔横移到起笔点 → 降 Z → 蛇形笔画 → 抬回安全 Z。
#[allow(clippy::too_many_arguments)]
fn emit_parametric_glue_round(
    output: &mut Vec<String>,
    ir_data: &Ir,
    path: &[String],
    cell_x: f64,
    cell_y: f64,
    z_nozzle: f64,
    no_dwell: bool,
    z_dwell_ms: i64,
) -> Result<(), PostprocError> {
    let x_off = ir_data.toolhead.x_offset + cell_x;
    let y_off = ir_data.toolhead.y_offset + cell_y;
    output.push(format!(
        "G1 F{}",
        format_speed(ir_data.machine.travel_speed * MM_PER_MINUTE)
    ));
    if path.len() > 1 {
        output.push(process_gcode_offset(
            &path[1],
            PathFact::glue_travel(PathOrigin::Calibration),
            x_off,
            y_off,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?);
    }
    output.push(format!("G1 F{}", format_speed(ir_data.toolhead.max_speed)));
    output.push(format!("G1 Z{}", format_z(round3(z_nozzle))));
    for line in path {
        output.push(process_gcode_offset(
            line,
            PathFact::glue_stroke(PathOrigin::Calibration),
            x_off,
            y_off,
            0.0,
            OffsetMode::Calibration,
            ir_data,
        )?);
    }
    output.push(format!(
        "G1 Z{}",
        format_z(round3(ir_data.toolhead.z_offset + 6.0))
    ));
    if !no_dwell {
        output.push(format!("G4 P{z_dwell_ms}"));
    }
    Ok(())
}

/// `checkRotationByCentroid`（generator_new.go:374-529）：拿挤出质心相对 BBox 中心的
/// 偏移方向判断校准模型是否被旋转。
///
/// 为什么需要它：BBox 只能看出「尺寸变了」。正方形模型（XY 图案 50.5×50.5）转 90°、
/// 任何模型转 180°，BBox 都一模一样 —— 只有质心方向会反。
///
/// **四步判定顺序不可重排**：先放过（退化 BBox / 偏移太小），再依次判双轴 180°、
/// 长条 180°、正方形 90°。把「放过」挪到后面会让退化输入走进除法；把 90° 挪到
/// 180° 前面会把双轴反向误报成 90°。
///
/// 原口径用 `errdiag.WithContext` 挂了 ~20 个结构化字段。Rust 侧没有 errdiag 这一层，
/// **登记偏差**：上下文拼进 message 文本 —— 消费方只有弹窗一行和日志一行，
/// 没有读结构化字段的人。
#[allow(clippy::too_many_arguments)]
fn check_rotation_by_centroid(
    centroid: CentroidResult,
    bbox: &BBox,
    expected_dx_sign: i32,
    expected_dy_sign: i32,
    calibration_mode: &str,
    min_offset_ratio: f64,
    error_source: &str,
    is_square_model: bool,
    // 原口径两个调用方都传 0，此时 `magnitude_ok` 恒为 true。参数保留是为了与
    // 参考实现同形，不是为了将来某个假想需求。
    expected_relative_magnitude: i32,
) -> Result<(), PostprocError> {
    let center_x = (bbox.x_min + bbox.x_max) / 2.0;
    let center_y = (bbox.y_min + bbox.y_max) / 2.0;
    let width = bbox.x_max - bbox.x_min;
    let height = bbox.y_max - bbox.y_min;

    if width <= 0.0 || height <= 0.0 {
        return Ok(());
    }

    let dx = centroid.centroid_x - center_x;
    let dy = centroid.centroid_y - center_y;
    let dx_ratio = dx / width;
    let dy_ratio = dy / height;

    let aspect_ratio = if width / height < 1.0 {
        height / width
    } else {
        width / height
    };
    let is_long_strip = aspect_ratio >= 3.0;

    let sign_of = |v: f64| -> i32 {
        if v > 0.0 {
            1
        } else if v < 0.0 {
            -1
        } else {
            0
        }
    };
    let dx_sign = sign_of(dx);
    let dy_sign = sign_of(dy);

    // 期望符号为 0 表示「这一轴没有期望」，不参与反向判定。
    let dx_reversed = dx_sign != 0 && expected_dx_sign != 0 && dx_sign == -expected_dx_sign;
    let dy_reversed = dy_sign != 0 && expected_dy_sign != 0 && dy_sign == -expected_dy_sign;

    let dx_large_enough = dx_ratio.abs() >= min_offset_ratio;
    let dy_large_enough = dy_ratio.abs() >= min_offset_ratio;

    if !dx_large_enough && !dy_large_enough {
        // 判不出来就不判：模型太对称时宁可漏报，也不误报把人挡住。
        return Ok(());
    }

    let context = format!(
        "expected_dx_sign={expected_dx_sign} expected_dy_sign={expected_dy_sign} \
         actual_dx={dx:.4} actual_dy={dy:.4} dx_ratio={dx_ratio:.5} dy_ratio={dy_ratio:.5} \
         centroid=({:.4},{:.4}) center=({center_x:.4},{center_y:.4}) \
         bbox=[{:.4},{:.4}]x[{:.4},{:.4}] calibration_mode={calibration_mode} \
         aspect_ratio={aspect_ratio:.4} is_long_strip={is_long_strip} \
         source={error_source} bbox_source=original_gcode bbox_stage=before_pass2",
        centroid.centroid_x, centroid.centroid_y, bbox.x_min, bbox.x_max, bbox.y_min, bbox.y_max,
    );

    // 正文 = 机器判据（那两句"请勿旋转"的话在表里，切片器那一面还会再精简一次）
    let diag_180 = |rotation_type: &str| PostprocError::CalibrationMismatch {
        code: "E_CAL_MISMATCH_001",
        message: format!("{context} rotation_type={rotation_type}"),
    };

    if dx_reversed && dy_reversed && dx_large_enough && dy_large_enough {
        return Err(diag_180("180_degree_both_axes"));
    }

    if is_long_strip {
        // 长条模型的短轴方向噪声大，只信长轴。
        let (long_axis_reversed, long_axis_large_enough) = if width >= height {
            (dx_reversed, dx_large_enough)
        } else {
            (dy_reversed, dy_large_enough)
        };
        if long_axis_reversed && long_axis_large_enough {
            return Err(diag_180("180_degree_long_strip"));
        }
    }

    if is_square_model && dx_reversed != dy_reversed && dx_large_enough && dy_large_enough {
        let magnitude_ok = if expected_relative_magnitude == 0 {
            true
        } else {
            let actual_magnitude = if dx.abs() > dy.abs() {
                1
            } else if dy.abs() > dx.abs() {
                -1
            } else {
                0
            };
            actual_magnitude == -expected_relative_magnitude
        };
        if magnitude_ok {
            return Err(PostprocError::CalibrationMismatch {
                code: "E_CAL_MISMATCH_001",
                message: format!("{context} is_square_model=true rotation_type=90_degree"),
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真机 XY 样例的 BBox（doc.md 第二节实测）。
    fn xy_sample_bbox() -> BBox {
        BBox {
            x_min: 66.023,
            x_max: 116.523,
            y_min: 66.340,
            y_max: 116.840,
        }
    }

    /// 判据用 IR：数值取自 `tests/reference/calibration/Precise.input.json`
    /// （travel 150、max_speed 12000、边界 ±999），这样本文件的手写判据与那份
    /// 参考夹具处在同一个数值语境里，两边对不上时能直接对照。
    fn test_ir() -> Ir {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        let mut ir = Ir::default();
        ir.machine.min_x = -999.0;
        ir.machine.max_x = 999.0;
        ir.machine.min_y = -999.0;
        ir.machine.max_y = 999.0;
        ir.machine.first_layer_height = 0.2;
        ir.machine.travel_speed = 150.0;
        ir.toolhead.max_speed = 12000.0;
        ir.safety.xy_calibration = "new".to_string();
        ir.safety.z_calibration = "new".to_string();
        ir
    }

    fn xy_new(mode: &str, mt: &str, ir: &Ir, bbox: &BBox) -> Vec<String> {
        generate_xy_calibration_new(
            mode,
            mt,
            ir,
            bbox,
            CentroidResult::default(),
            3000,
            None,
            BlockOrnaments::FULL,
        )
        .expect("生成失败")
        .expect("New 变体不该返回空")
    }

    /// 结构与坐标：22 轮（11 横 + 11 竖），每轮 7 行，头 6 尾 4。
    /// 坐标全部相对 `bbox` 左下角，不碰机型固定坐标。
    #[test]
    fn xy_new_structure_and_coordinates() {
        let ir = test_ir();
        let b = xy_sample_bbox();
        // P1S 没有 CALIBE_SING，行数干净好数
        let out = xy_new("Precise", "P1S", &ir, &b);

        assert_eq!(out.len(), 10 + 22 * 7 + 4, "行数不对: {}", out.len());
        assert_eq!(out[0], "; XY Offset Calibration");
        // 先单独抬 Z，再平移 —— 同一句里带 Z 会贴着板面拖过去（见 calibration_safe_z）
        assert_eq!(out[1], "G1 Z10.2 F1200");
        assert_eq!(
            out[2], "; FEATURE: Outer wall",
            "虚拟挤出必须挂在非 Custom 的角色下"
        );
        assert_eq!(
            out[3], "G1 X100 Y100 F3000",
            "长的那一段是空走，没有 E，不该被读成外墙"
        );
        assert_eq!(
            out[4],
            "G1 X100.1 Y100 Z10.2 E0.001 F3000 ; MKPSE: virtual extrusion for BBS G-code viewer compatibility",
            "锚点上留一条 0.1mm 的假挤出（BBS 包围盒要用；长度不能是 0）"
        );
        assert_eq!(out[5], "; FEATURE: Custom", "探针之后角色换回来");
        assert_eq!(out[6], ";Rising nozzle to avoid collision");
        assert_eq!(out[7], "G1 Z10.2"); // 0.2 + 0 + 10
        assert_eq!(out[8], ";Mounting Toolhead");
        assert_eq!(out[9], ";Toolhead Mounted");

        // 第一轮横线：起点 X = x_min + 0.5，Y = y_min + 10.49 + cali(-1.0)
        assert_eq!(out[10], "G1 F9000.0"); // travel 150 * 60
        assert_eq!(out[11], "G1 X66.523 Y75.83");
        assert_eq!(out[12], "G1 Z3.2"); // 0.2 + 0 + 3
        assert_eq!(out[13], "G1 F300"); // max_speed > 10 走这条
        assert_eq!(out[14], "G1 X76.523 Y75.83 Z0.2"); // 终点 X = x_min + 10.5
        assert_eq!(out[15], "G4 P3000");
        assert_eq!(out[16], "G1 Z3.2");

        // 第二轮：Y 再 +4.0（图案间距），cali 再 +0.2 ⇒ 净 +4.2
        assert_eq!(out[18], "G1 X66.523 Y80.03");

        // 第一轮竖线（第 12 轮，索引 8 + 11*7 = 85）：X = x_min + 10.5 + cali(-1.0)
        assert_eq!(out[88], "G1 X75.523 Y66.83"); // Y = y_min + 0.49
        assert_eq!(out[91], "G1 X75.523 Y76.83 Z0.2"); // 终点 Y = y_min + 10.49

        // 每轮都有停留 —— 这是 New 与经典分支最容易漏的差异（经典分支根本没有 G4）
        assert_eq!(out.iter().filter(|l| l.as_str() == "G4 P3000").count(), 22);

        // 收笔前必须再抬一次到安全高度（三种校准同一档，见 calibration_safe_z）
        assert_eq!(out[out.len() - 4], "G1 Z10.2");
        assert_eq!(out[out.len() - 3], ";Unmounting Toolhead");
        assert_eq!(out[out.len() - 2], ";Toolhead Unmounted");
        assert_eq!(out[out.len() - 1], "G1 X100 Y100 Z100");
    }

    /// Rough 的起始偏移是 −2.5、步进 +0.5（Precise 是 −1.0 / +0.2）。
    #[test]
    fn xy_new_rough_uses_coarser_steps() {
        let ir = test_ir();
        let b = xy_sample_bbox();
        let out = xy_new("Rough", "P1S", &ir, &b);
        assert_eq!(out[11], "G1 X66.523 Y74.33"); // 76.83 − 2.5
        assert_eq!(out[18], "G1 X66.523 Y78.83"); // +4.0 −0.5 ⇒ +3.5
    }

    /// 第四盘 `xy-ease`（一次性 XY 偏移校准，2026-12-25 起照第三盘中途插）：
    /// - 命中档 `insertBeforeZ = 0.4`（中途插入，先打底板到 0.4、画完续打上层）
    /// - 20 条线条清单（11 横 + 9 竖）按 `strokeOffsets` 四条偏移逐条画：
    ///   直落 + 4 趟偏移（3 段横向衔接，落笔不断）+ 抬笔
    /// - 胶面 Z = 0.4 + 用户偏移(0) − 0.1 = 0.3（所有线同高）；抬笔 = 0.4 + 0 + 3.0 = 3.4
    /// - 涂胶 F = `toolhead.max_speed`（12000）；空驶 F = 9000；noDwell ⇒ 无 G4
    /// - Precise 与 Rough 同输出（线条清单里就是绝对坐标，不走 cali 阶梯）
    #[test]
    fn xy_ease_strokes_midprint_glue_z_and_speed() {
        let ir = test_ir();
        let mut b = xy_sample_bbox();
        b.x_max = b.x_min + 53.5; // 命中 xy-ease（53.5×53.5），与 50.5 / 55.5 都不串
        b.y_max = b.y_min + 53.5;
        assert_eq!(insert_before_z_of("Precise", Some(&b)), Some(0.4));
        assert_eq!(insert_before_z_of("Rough", Some(&b)), Some(0.4));

        let out = xy_new("Precise", "P1S", &ir, &b);

        assert!(
            !out.iter().any(|l| l.starts_with("G4 P")),
            "xy-ease 档不该有任何 G4 停留"
        );
        let diagonal_plunge = |l: &str| {
            l.starts_with("G1 ")
                && l.contains('X')
                && l.contains('Z')
                && !l.contains("E0.001")
                && l != "G1 X100 Y100 Z100"
        };
        assert!(
            !out.iter().any(|l| diagonal_plunge(l)),
            "落笔不该在同一行同时插值 X 与 Z（斜降楔形）"
        );

        // 从当前档表读偏移趟次：调参后测试跟着算期望坐标，仍严格校验 4 趟走法
        let offsets = &profile_of("xy-ease")
            .pattern
            .as_ref()
            .unwrap()
            .stroke_offsets;
        assert_eq!(offsets.len(), 4, "当前档表应为 4 趟偏移");
        let pt = |x: f64, y: f64| format!("G1 X{} Y{}", format_float(x), format_float(y));

        // 第一条横线：(10, 12.9) → (19, 12.9)（相对 3MF 网格归零坐标左下角）
        // xy-ease 的 datumX/datumY = -4.795 / -5.43：网格原点相对切片实测挤出 bbox 左下角
        // 横线自左向右，右手法线 n=(0,-1)：y = 73.81 − offset
        let hy = |o: f64| round3(73.81 - o);
        assert_eq!(out[10], "G1 F9000.0"); // 空驶 = machine.travel_speed × 60
        assert_eq!(out[11], pt(71.228, hy(offsets[0]))); // 第 1 趟起点
        assert_eq!(out[12], "G1 Z3.4"); // 0.4 + 0 + 3.0（抬笔）
        assert_eq!(out[13], "G1 F12000.0"); // 涂胶 = toolhead.max_speed（用户的涂胶移动速度）
        assert_eq!(out[14], "G1 Z0.3"); // 0.4 + 0 − 0.1（直角落笔）
        assert_eq!(out[15], pt(80.228, hy(offsets[0]))); // 第 1 趟过去
        assert_eq!(out[16], pt(80.228, hy(offsets[1]))); // 横向衔接
        assert_eq!(out[17], pt(71.228, hy(offsets[1]))); // 第 2 趟回来
        assert_eq!(out[18], pt(71.228, hy(offsets[2]))); // 衔接
        assert_eq!(out[19], pt(80.228, hy(offsets[2]))); // 第 3 趟过去
        assert_eq!(out[20], pt(80.228, hy(offsets[3]))); // 衔接
        assert_eq!(out[21], pt(71.228, hy(offsets[3]))); // 第 4 趟回来
        assert_eq!(out[22], "G1 Z3.4"); // 抬笔

        // 每线 13 行 × 20 条线（11 横 + 9 竖）；20 条线同高 Z0.3，涂胶 F 都是 max_speed
        let per_line = 2 * offsets.len() + 5;
        assert_eq!(
            out.len(),
            10 + 20 * per_line + 4,
            "每条线 {per_line} 行，共 20 条"
        );
        assert_eq!(
            out.iter().filter(|l| l.as_str() == "G1 Z0.3").count(),
            20,
            "20 条线同高（0.4 + offset_z − 0.1），每线只落笔一次"
        );
        assert_eq!(
            out.iter().filter(|l| l.as_str() == "G1 F12000.0").count(),
            20,
            "每条线的涂胶 F 都取 user max_speed"
        );

        // 第 12 条（第一条竖线）：(20.7, 10) → (20.7, 20.5)
        // 竖线自下而上，右手法线 n=(1,0)：x = 81.928 + offset（−0.75 即最左侧）
        let vx = |o: f64| round3(81.928 + o);
        let i = 10 + 11 * per_line;
        assert_eq!(out[i + 1], pt(vx(offsets[0]), 70.91));
        assert_eq!(out[i + 5], pt(vx(offsets[0]), 81.41)); // 第 1 趟过去到顶
        assert_eq!(out[i + 6], pt(vx(offsets[1]), 81.41)); // 衔接
        assert_eq!(out[i + 7], pt(vx(offsets[1]), 70.91)); // 第 2 趟回来到底
        assert_eq!(out[i + 11], pt(vx(offsets[3]), 70.91)); // 第 4 趟回来

        // 第 20 条（最后一条竖线）：(54.3, 10) → (54.3, 19.5)
        let j = 10 + 19 * per_line;
        assert_eq!(out[j + 1], pt(round3(115.528 + offsets[0]), 70.91));
        assert_eq!(out[j + 5], pt(round3(115.528 + offsets[0]), 80.41));

        // 收尾：抬安全高度 + 卸笔 + TAIL 抬高
        assert_eq!(out[out.len() - 4], "G1 Z10.2");
        assert_eq!(out[out.len() - 3], ";Unmounting Toolhead");
        assert_eq!(out[out.len() - 1], "G1 X100 Y100 Z100");

        // Rough 与 Precise 输出一致（线条清单里已经是绝对坐标，不叠 cali 阶梯）
        assert_eq!(xy_new("Rough", "P1S", &ir, &b), out);
    }

    /// 圆环阵列 `xy-ring`（wPlane.005，9×9 圆片，2026-12-26）：
    /// - 命中 54.5×54.5 档（不串 xy-ease 53.5），insertBeforeZ = 0.4；
    /// - 81 个圆环，中心环偏移 0，X/Y 极值 ±0.8；
    /// - 默认 shortest：中心环起步、最近邻 + 2-opt，总行程小于按行顺序；
    /// - 每环直落 → 闭合外圈 + 向内螺旋填到圆心（实心胶点）→ 抬笔；无 G4；胶面 Z 0.3 / 抬笔 3.4；
    /// - Rough 与 Precise 输出一致。
    #[test]
    fn xy_ring_grid_offsets_order_and_midprint() {
        let ir = test_ir();
        let mut b = xy_sample_bbox();
        b.x_max = b.x_min + 54.5;
        b.y_max = b.y_min + 54.5;
        assert_eq!(insert_before_z_of("Precise", Some(&b)), Some(0.4));
        assert_eq!(insert_before_z_of("Rough", Some(&b)), Some(0.4));

        let profile = profile_of("xy-ring");
        let pat = profile.pattern.as_ref().expect("xy-ring 应有 pattern");
        let rg = pat.ring_grid.as_ref().expect("xy-ring 应有 ringGrid");
        assert_eq!((rg.columns, rg.rows), (9, 9));
        assert_eq!(rg.segments, 24);
        assert!(rg.fill_gap > 0.0, "默认应开内部填充");
        assert_eq!((rg.offset_step_x, rg.offset_step_y), (0.2, 0.2));

        let rings = plan_ring_grid(rg, &b, pat.datum_x, pat.datum_y);
        assert_eq!(rings.len(), 81);
        // 中心环 (4,4) 偏移 0；极值 ±0.8
        let center = rings
            .iter()
            .find(|r| r.col == 4 && r.row == 4)
            .expect("应有中心环");
        assert!(center.offset_x.abs() < 1e-12 && center.offset_y.abs() < 1e-12);
        let max_off = rings
            .iter()
            .map(|r| r.offset_x.max(r.offset_y))
            .fold(f64::MIN, f64::max);
        let min_off = rings
            .iter()
            .map(|r| r.offset_x.min(r.offset_y))
            .fold(f64::MAX, f64::min);
        assert!((max_off - 0.8).abs() < 1e-12);
        assert!((min_off + 0.8).abs() < 1e-12);
        // 每个环的胶圈圆心 = 基中心 + 偏移；起点在圆上（距圆心 = radius）
        for r in &rings {
            assert!((r.cx - (r.base_x + r.offset_x)).abs() < 1e-12);
            assert!((r.cy - (r.base_y + r.offset_y)).abs() < 1e-12);
            let d = ((r.sx - r.cx).powi(2) + (r.sy - r.cy).powi(2)).sqrt();
            assert!((d - rg.radius).abs() < 1e-9, "起点不在圆上: {d}");
        }
        // 默认起点是中心环
        assert_eq!((rings[0].col, rings[0].row), (4, 4));
        // 总行程比按行顺序短（2-opt 有效）
        let total = |rs: &[PlannedRing]| -> f64 {
            rs.windows(2)
                .map(|w| ((w[1].sx - w[0].sx).powi(2) + (w[1].sy - w[0].sy).powi(2)).sqrt())
                .sum()
        };
        let mut row_order = rings.clone();
        row_order.sort_by_key(|r| (r.row, r.col));
        assert!(
            total(&rings) < total(&row_order),
            "shortest 顺序应比按行顺序短: {} vs {}",
            total(&rings),
            total(&row_order)
        );
        // 所有 81 个环都恰好访问一次
        let mut seen = std::collections::HashSet::new();
        for r in &rings {
            assert!(seen.insert((r.col, r.row)), "重复访问 {:?}", (r.col, r.row));
        }
        assert_eq!(seen.len(), 81);

        let out = xy_new("Precise", "P1S", &ir, &b);
        assert!(
            !out.iter().any(|l| l.starts_with("G4 P")),
            "noDwell ⇒ 无 G4"
        );
        assert_eq!(
            out.iter().filter(|l| l.as_str() == "G1 Z0.3").count(),
            81,
            "每环直落一次"
        );
        assert_eq!(
            out.iter().filter(|l| l.as_str() == "G1 F12000.0").count(),
            81,
            "每环涂胶 F"
        );
        // 轨迹点：外圈闭合 + 向内螺线收到圆心；fillGap=0 退化为单圈闭合圆
        let first = &rings[0];
        let pts = ring_glue_points(first, rg.radius, rg.segments, rg.fill_gap);
        let single = ring_glue_points(first, rg.radius, rg.segments, 0.0);
        assert_eq!(single.len(), rg.segments + 1);
        assert_eq!(single[single.len() - 1], (first.sx, first.sy));
        assert!(pts.len() > single.len(), "开启填充后点数应多于单圈");
        let last_pt = pts[pts.len() - 1];
        assert!(
            (last_pt.0 - first.cx).abs() < 1e-12 && (last_pt.1 - first.cy).abs() < 1e-12,
            "填充最后一点应落在圆心"
        );
        // 外圈 segments 段点距圆心都是 radius
        for &(px, py) in &pts[..=rg.segments] {
            let d = ((px - first.cx).powi(2) + (py - first.cy).powi(2)).sqrt();
            assert!((d - rg.radius).abs() < 1e-9, "外圈半径不对: {d}");
        }

        // 结构：10 行头 + 每环 (travel F + XY + lift Z + stroke F + plunge Z + (pts.len()-1) 段胶 + lift Z) + 收尾
        let glue_n = pts.len() - 1;
        let per_ring = 6 + glue_n;
        assert_eq!(out.len(), 10 + 81 * per_ring + 4, "行数不对: {}", out.len());
        // 第一环是中心环
        let pt = |x: f64, y: f64| {
            format!(
                "G1 X{} Y{}",
                format_float(round3(x)),
                format_float(round3(y))
            )
        };
        assert_eq!(out[10], "G1 F9000.0");
        assert_eq!(out[11], pt(first.sx, first.sy));
        assert_eq!(out[12], "G1 Z3.4");
        assert_eq!(out[13], "G1 F12000.0");
        assert_eq!(out[14], "G1 Z0.3");
        assert_eq!(out[15], pt(pts[1].0, pts[1].1));
        let last_glue = 15 + glue_n - 1;
        assert_eq!(
            out[last_glue],
            pt(first.cx, first.cy),
            "每环最后一笔胶落在圆心"
        );
        assert_eq!(out[last_glue + 1], "G1 Z3.4");
        // 收尾
        assert_eq!(out[out.len() - 4], "G1 Z10.2");
        assert_eq!(out[out.len() - 3], ";Unmounting Toolhead");
        assert_eq!(out[out.len() - 1], "G1 X100 Y100 Z100");
        // Rough 同输出
        assert_eq!(xy_new("Rough", "P1S", &ir, &b), out);
    }

    #[test]
    fn ring_grid_plan_snapshot() {
        let profile = profile_of("xy-ring");
        let pat = profile.pattern.as_ref().unwrap();
        let rg = pat.ring_grid.as_ref().unwrap();
        let mut b = xy_sample_bbox();
        b.x_max = b.x_min + 54.5;
        b.y_max = b.y_min + 54.5;
        let rings = plan_ring_grid(rg, &b, pat.datum_x, pat.datum_y);
        let seq: Vec<(usize, usize)> = rings.iter().take(12).map(|r| (r.col, r.row)).collect();
        assert_eq!(
            seq,
            vec![
                (4, 4),
                (5, 4),
                (6, 4),
                (6, 3),
                (5, 3),
                (5, 2),
                (5, 1),
                (6, 1),
                (6, 2),
                (7, 3),
                (7, 4),
                (8, 4)
            ],
            "与工作台 TS 算法共用同一最短路径快照"
        );
        let travel: f64 = rings
            .windows(2)
            .map(|w| ((w[1].sx - w[0].sx).powi(2) + (w[1].sy - w[0].sy).powi(2)).sqrt())
            .sum();
        assert!((travel - 313.950153).abs() < 1e-5, "travel={travel:.6}");
        let first = &rings[0];
        assert!((first.cx - 93.273).abs() < 1e-9);
        assert!((first.cy - 93.590).abs() < 1e-9);
        assert!((first.sx - 94.773).abs() < 1e-9);
        assert!((first.sy - 93.590).abs() < 1e-9);
    }

    /// **XY 板有两档了**（2026-10-19：加长版把打印区右侧 / 上侧各加 5mm，50.5 → 55.5）。
    ///
    /// 钉三件事：
    /// 1. 两块板各自按包围盒认到对的那一档（差 5mm、容差 0.5 ⇒ 不会互相串），
    ///    且回执里写的就是命中的档 id；
    /// 2. 两档的**梯子几何**一致（`lineSpacing`；刻度槽相对板子左下角逐位未动）；
    /// 3. 唯一的差异是加长版的 **+0.05 / +0.05 打印形貌补偿**（实心板上的凹槽，肉眼
    ///    中心比几何中心偏左偏下，作者 2026-10-19 打出来比对后加的）—— 谁要再动这
    ///    一组数，这条判据会把差额算给你看。
    #[test]
    fn xy_extended_board_hits_its_own_profile_with_the_same_ladder() {
        let narrow = profile_of("xy-square-50");
        let wide = profile_of("xy-square-55");
        assert_eq!((narrow.footprint_w, narrow.footprint_h), (50.5, 50.5));
        assert_eq!((wide.footprint_w, wide.footprint_h), (55.5, 55.5));
        assert_eq!(narrow.centroid, wide.centroid, "两档的质心期望必须一致");
        assert!(wide.serves("Precise") && wide.serves("Rough"));

        let n = narrow.pattern.as_ref().expect("50 档要有 pattern");
        let w = wide.pattern.as_ref().expect("55 档要有 pattern");
        assert_eq!(n.line_spacing, w.line_spacing, "槽间距不能跟着补偿变");
        const TRIM: f64 = 0.05;
        let near = |got: f64, want: f64| {
            assert!(
                (got - want).abs() < 1e-9,
                "补偿额应是 {want}，实测差额 {got}"
            );
        };
        let val = |v: Option<f64>| v.expect("旧 XY 档的七个偏移必须齐全");
        near(val(w.h_line_offset_y) - val(n.h_line_offset_y), TRIM);
        near(val(w.h_line_start_x) - val(n.h_line_start_x), TRIM);
        near(val(w.h_line_end_x) - val(n.h_line_end_x), TRIM);
        near(val(w.v_line_offset_x) - val(n.v_line_offset_x), TRIM);
        near(val(w.v_line_start_y) - val(n.v_line_start_y), TRIM);
        near(val(w.v_line_end_y) - val(n.v_line_end_y), TRIM);

        // 同一个左下角：50 档按老数走，55 档整体右/上 0.05
        let ir = test_ir();
        let small = BBox {
            x_min: 66.023,
            x_max: 66.023 + 50.5,
            y_min: 66.340,
            y_max: 66.340 + 50.5,
        };
        let big = BBox {
            x_min: 66.023,
            x_max: 66.023 + 55.5,
            y_min: 66.340,
            y_max: 66.340 + 55.5,
        };
        let out_small = xy_new("Precise", "P1S", &ir, &small);
        let out_big = xy_new("Precise", "P1S", &ir, &big);
        assert_eq!(out_small[11], "G1 X66.523 Y75.83", "旧档的落点不许动");
        assert_eq!(out_small[88], "G1 X75.523 Y66.83", "旧档的落点不许动");
        assert_eq!(
            out_big[11], "G1 X66.573 Y75.88",
            "加长版 = 旧档 + 0.05 / +0.05"
        );
        assert_eq!(out_big[88], "G1 X75.573 Y66.88");

        let mut receipt = CalibrationReceipt::default();
        generate_xy_calibration_new(
            "Precise",
            "P1S",
            &ir,
            &big,
            CentroidResult::default(),
            3000,
            Some(&mut receipt),
            BlockOrnaments::FULL,
        )
        .expect("生成失败")
        .expect("New 变体不该返回空");
        assert_eq!(receipt.profile_id.as_deref(), Some("xy-square-55"));
    }

    /// **交叉验证**：真机样例正好摆在机型默认校准位（bbox.x_min + 0.5 = A1_MINI 的
    /// `y_line_x`），所以 New 分支的输出应当与经典分支**逐行相同，只多出 G4 停留行**。
    ///
    /// 这条判据的价值在于：它用一份已经逐字节钉住的参考（Precise.expected.gcode）
    /// 反过来验证「固定图案偏移常量」是对的 —— 10.49 / 0.5 / 10.5 / 0.49 这些数
    /// 本来就是从机型默认坐标反推出来的。
    #[test]
    fn xy_new_equals_classic_plus_dwell_when_model_sits_at_default_spot() {
        let mut ir = test_ir();
        let b = xy_sample_bbox();
        let new_out = xy_new("Precise", "A1_MINI", &ir, &b);

        ir.safety.xy_calibration = String::new();
        let classic = generate_calibration_gcode_with_centroid(
            "Precise",
            "A1_MINI",
            &ir,
            None,
            CentroidResult::default(),
            2,
            3,
            BlockOrnaments::FULL,
        )
        .expect("经典分支生成失败")
        .expect("经典分支返回空");

        let new_without_dwell: Vec<&String> =
            new_out.iter().filter(|l| !l.starts_with("G4 P")).collect();
        assert_eq!(
            new_without_dwell.len(),
            classic.len(),
            "去掉 G4 后行数应与经典分支一致"
        );
        for (i, (n, c)) in new_without_dwell.iter().zip(classic.iter()).enumerate() {
            assert_eq!(n.as_str(), c.as_str(), "第 {} 行与经典分支不一致", i + 1);
        }
    }

    /// 模型被缩放 ⇒ `E_CAL_MISMATCH_002`，且文案说的是人能照做的事。
    #[test]
    fn xy_new_rejects_scaled_model() {
        let ir = test_ir();
        let scaled = BBox {
            x_min: 66.023,
            x_max: 66.023 + 60.0, // 50.5 → 60.0
            y_min: 66.340,
            y_max: 66.340 + 60.0,
        };
        let err = generate_xy_calibration_new(
            "Precise",
            "P1S",
            &ir,
            &scaled,
            CentroidResult::default(),
            3000,
            None,
            BlockOrnaments::FULL,
        )
        .unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_002");
        assert!(err.to_string().contains("请勿缩放校准模型"), "{err}");
    }

    /// 0.5 mm 以内的尺寸误差不算缩放（切片器的挤出宽度会让 BBox 有零点几毫米抖动）。
    #[test]
    fn xy_new_tolerates_half_mm_size_noise() {
        let ir = test_ir();
        let noisy = BBox {
            x_min: 66.023,
            x_max: 66.023 + 50.9, // +0.4，仍在 0.5 容差内
            y_min: 66.340,
            y_max: 66.340 + 50.2,
        };
        assert!(
            generate_xy_calibration_new(
                "Precise",
                "P1S",
                &ir,
                &noisy,
                CentroidResult::default(),
                3000,
                None,
                BlockOrnaments::FULL,
            )
            .is_ok()
        );
    }

    /// 质心判定接进来了：整体旋转 180° 的质心必须让生成失败。
    #[test]
    fn xy_new_wires_up_the_centroid_check() {
        let ir = test_ir();
        let b = xy_sample_bbox();
        let cx = (b.x_min + b.x_max) / 2.0;
        let cy = (b.y_min + b.y_max) / 2.0;
        let mirrored = CentroidResult {
            centroid_x: cx + (cx - 87.7831),
            centroid_y: cy + (cy - 82.5736),
            valid: true,
        };
        let err = generate_xy_calibration_new(
            "Precise",
            "P1S",
            &ir,
            &b,
            mirrored,
            3000,
            None,
            BlockOrnaments::FULL,
        )
        .unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");

        // valid=false 时不判（调用方语义）
        let ignored = CentroidResult {
            centroid_x: mirrored.centroid_x,
            centroid_y: mirrored.centroid_y,
            valid: false,
        };
        assert!(
            generate_xy_calibration_new(
                "Precise",
                "P1S",
                &ir,
                &b,
                ignored,
                3000,
                None,
                BlockOrnaments::FULL
            )
            .is_ok(),
            "valid=false 的质心不该参与判定"
        );
    }

    /// New 变体对 mount/unmount 行**逐行过 `filter_e_moves`**（经典分支不做）。
    /// 带真实挤出的行会被整行丢掉，虚拟挤出行留着。
    #[test]
    fn xy_new_filters_e_moves_from_mount_gcode() {
        let mut ir = test_ir();
        ir.toolhead.custom_mount_gcode = vec![
            "M104 S200".to_string(),
            "G1 X10 Y10 E5".to_string(),
            "   ".to_string(),
        ];
        ir.toolhead.custom_unmount_gcode = vec!["G1 E-2".to_string(), "M104 S0".to_string()];
        let out = xy_new("Precise", "P1S", &ir, &xy_sample_bbox());

        let mounted = out.iter().position(|l| l == ";Toolhead Mounted").unwrap();
        let mount_block = &out[9..mounted];
        assert_eq!(mount_block, ["M104 S200"], "带 E 的挂载行没被过滤掉");

        let unmounting = out
            .iter()
            .position(|l| l == ";Unmounting Toolhead")
            .unwrap();
        let unmounted = out.iter().position(|l| l == ";Toolhead Unmounted").unwrap();
        assert_eq!(&out[unmounting + 1..unmounted], ["M104 S0"]);
    }

    /// 造一个 BBox：左下角 (x, y) + 宽高。
    fn bbox_at(x: f64, y: f64, w: f64, h: f64) -> BBox {
        BBox {
            x_min: x,
            x_max: x + w,
            y_min: y,
            y_max: y + h,
        }
    }

    /// 造一个相对 BBox 中心偏移 (dx, dy) 的质心。
    fn centroid_offset(b: &BBox, dx: f64, dy: f64) -> CentroidResult {
        CentroidResult {
            centroid_x: (b.x_min + b.x_max) / 2.0 + dx,
            centroid_y: (b.y_min + b.y_max) / 2.0 + dy,
            valid: true,
        }
    }

    fn xy_check(b: &BBox, c: CentroidResult) -> Result<(), PostprocError> {
        check_rotation_by_centroid(
            c,
            b,
            -1,
            -1,
            "Precise",
            0.02,
            "generate_xy_calibration_new",
            true,
            0,
        )
    }

    fn z_check(b: &BBox, c: CentroidResult) -> Result<(), PostprocError> {
        check_rotation_by_centroid(
            c,
            b,
            1,
            0,
            "ZOffset",
            0.01,
            "generate_z_offset_calibration_new",
            false,
            0,
        )
    }

    /// 从生产档位表取一档 —— 判据看的必须是 `presets/calibration_models.toml` 的真内容
    /// （档名或数值被改坏时，这里先红）。
    fn profile_of(id: &str) -> &'static ModelProfile {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        model_profiles()
            .expect("presets/calibration_models.toml 读不到")
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("档 '{id}' 不在 presets/calibration_models.toml 里"))
    }

    /// 现行出厂那一档（ZOffset）。
    fn z_profile() -> &'static ModelProfile {
        profile_of("zoffset")
    }

    /// 真机 Z 样例的 BBox（doc.md 第二节实测）。
    fn z_sample_bbox() -> BBox {
        BBox {
            x_min: 30.131,
            x_max: 149.711,
            y_min: 84.618,
            y_max: 97.681,
        }
    }

    fn z_new(mt: &str, ir: &Ir, bbox: &BBox) -> Vec<String> {
        generate_z_offset_calibration_new(
            mt,
            ir,
            bbox,
            CentroidResult::default(),
            2000,
            None,
            BlockOrnaments::FULL,
        )
        .expect("生成失败")
        .expect("New 变体不该返回空")
    }

    /// 结构与原点：11 个方块，原点 = bbox 左下角 + (0.079, 3.755)。
    #[test]
    fn z_new_structure_and_origin() {
        let ir = test_ir();
        let out = z_new("P1S", &ir, &z_sample_bbox()); // P1S 没有 Floating Z、没有音乐

        let per_round = Z_OFFSET_SING_LINES.len() + 6;
        assert_eq!(
            out.len(),
            10 + z_profile().square_count * per_round + 4,
            "行数不对: {}",
            out.len()
        );
        assert_eq!(out[0], "; ZOffset Calibration");
        assert_eq!(out[1], "G1 Z10.2 F1200", "进块之前必须先单独抬 Z");
        assert_eq!(out[7], "G1 Z10.2");
        assert_eq!(out[9], ";Toolhead Mounted");
        assert!(
            !out.iter().any(|l| l == ";Floating Z Calibration"),
            "P1S 不该有 Floating Z"
        );

        // 每个方块一次停留
        assert_eq!(
            out.iter().filter(|l| l.as_str() == "G4 P2000").count(),
            z_profile().square_count
        );
        // 第一个方块的层高：0.4 + z_offset + glue + z_accumulate(0.5) = 0.9
        assert_eq!(out[13], "G1 Z0.9");
        // 第二个方块：z_accumulate 降到 0.4 ⇒ 0.8
        assert_eq!(out[13 + per_round], "G1 Z0.8");
        // 每轮抬回 z_offset + 6（`format_z` 对整数补 `.0`，所以是 `Z6.0` 不是 `Z6`）
        assert_eq!(out[10 + per_round - 2], "G1 Z6.0");

        assert_eq!(out[out.len() - 1], "G1 X100 Y100 Z100");
    }

    /// **切笔只有一个安全高度**：挂笔前、收笔前都抬到
    /// `首层 + z_offset + prefs.calibration_safe_lift_mm`，XY / ZOffset / Repetition 不许分化。
    ///
    /// 三种校准各走一遍经典分支（New 变体由 `*_new_structure_and_*` 那两条钉住，
    /// 参考夹具另外逐字节兜底）；A1_MINI 才有 `lShapeBase`，所以机型固定用它。
    #[test]
    fn every_calibration_lifts_to_the_same_safe_z_around_the_pen_swap() {
        let mut ir = test_ir();
        // 关掉 new ⇒ 走经典生成器（XY / ZOffset），Repetition 本来就只有一条路
        ir.safety.xy_calibration = String::new();
        ir.safety.z_calibration = String::new();

        let safe = format!("G1 Z{}", format_z(calibration_safe_z(&ir)));
        assert_eq!(safe, "G1 Z10.2", "首层 0.2 + 笔偏移 0 + 10");

        for mode in ["Precise", "ZOffset", "Repetition"] {
            let bbox = xy_sample_bbox();
            let out = generate_calibration_gcode_with_centroid(
                mode,
                "A1_MINI",
                &ir,
                Some(&bbox),
                CentroidResult::default(),
                2,
                3,
                BlockOrnaments::FULL,
            )
            .expect("生成失败")
            .expect("参考机型不该返回空");

            let mount = out
                .iter()
                .position(|l| l == ";Mounting Toolhead")
                .unwrap_or_else(|| panic!("{mode}: 缺挂笔段"));
            assert_eq!(out[mount - 1], safe, "{mode}: 挂笔前没抬到安全高度");

            let unmount = out
                .iter()
                .position(|l| l == ";Unmounting Toolhead")
                .unwrap_or_else(|| panic!("{mode}: 缺收笔段"));
            assert_eq!(out[unmount - 1], safe, "{mode}: 收笔前没抬到安全高度");
        }
    }

    /// 这一格是**用户偏好**：填 20 就抬 20；越界值由内核夹回量程 ——
    /// 手写 IR / 老档案里的 0 或 99 不许把工具头顶到行程外。
    #[test]
    fn the_lift_comes_from_prefs_and_is_clamped() {
        let mut ir = test_ir();
        ir.safety.z_calibration = String::new();

        let mut mount_z = |lift: f64| -> String {
            ir.prefs.calibration_safe_lift_mm = lift;
            let out = generate_calibration_gcode_with_centroid(
                "ZOffset",
                "A1_MINI",
                &ir,
                None,
                CentroidResult::default(),
                2,
                3,
                BlockOrnaments::FULL,
            )
            .expect("生成失败")
            .expect("A1_MINI 有 Z 校准位");
            out[7].clone()
        };

        assert_eq!(mount_z(10.0), "G1 Z10.2", "出厂档：0.2 + 0 + 10");
        assert_eq!(mount_z(20.0), "G1 Z20.2", "用户填多少就是多少");
        assert_eq!(mount_z(0.0), "G1 Z6.2", "低于下限按 6 算");
        assert_eq!(mount_z(99.0), "G1 Z20.2", "高于上限按 20 算");
    }

    /// 把一行里的 X / Y 数值各整体平移 `dx` / `dy`（其余字符原样）——
    /// 让"两个分支只差 datum 实调量"这件事可以逐行断言。
    fn shift_xy(line: &str, dx: f64, dy: f64) -> String {
        let shift = |tok: &str, axis: char, delta: f64| -> String {
            match tok.strip_prefix(axis).and_then(|v| v.parse::<f64>().ok()) {
                Some(v) => format!("{axis}{}", format_float(round3(v + delta))),
                None => tok.to_string(),
            }
        };
        line.split(' ')
            .map(|tok| {
                if tok.starts_with('X') {
                    shift(tok, 'X', dx)
                } else if tok.starts_with('Y') {
                    shift(tok, 'Y', dy)
                } else {
                    tok.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// **交叉验证**：真机样例正好摆在机型默认校准位 —— A1_MINI 的 `zStartX/zStartY` 是
    /// 30.21 / 88.373，而 `bbox.x_min + 0.079` / `bbox.y_min + 3.755` 也正是这两个数。
    ///
    /// ★ 2026-10-19 起这一档的 datum 被作者实调了（X −0.35 → −0.271、Y −0.5 → 3.255），
    ///   所以 New 与经典分支不再逐行相同：**图案整体平移，固定坐标行（home / 回原点）
    ///   一个字不变**。判据就按这个口径比：每行要么原样相同，要么正好等于把经典那行
    ///   平移实调量。
    #[test]
    fn z_new_matches_classic_up_to_the_datum_trim() {
        let trim_x = z_profile().datum_x - 0.079; // 现行档相对 Go 常量的实调量（X）
        let trim_y = z_profile().datum_y - 3.755; // 同上（Y）
        assert!(
            (trim_x + 0.35).abs() < 1e-9,
            "这条判据是按 X −0.35 的实调写的；表里改成别的数就一起改这里"
        );
        assert!(
            (trim_y + 0.5).abs() < 1e-9,
            "这条判据是按 Y −0.5 的实调写的；表里改成别的数就一起改这里"
        );

        let mut ir = test_ir();
        let new_out = z_new("A1_MINI", &ir, &z_sample_bbox());

        ir.safety.z_calibration = String::new();
        let classic = generate_calibration_gcode_with_centroid(
            "ZOffset",
            "A1_MINI",
            &ir,
            None,
            CentroidResult::default(),
            2,
            3,
            BlockOrnaments::FULL,
        )
        .expect("经典分支生成失败")
        .expect("经典分支返回空");

        assert_eq!(new_out.len(), classic.len(), "行数应与经典分支一致");
        for (i, (n, c)) in new_out.iter().zip(classic.iter()).enumerate() {
            assert!(
                n == c || *n == shift_xy(c, trim_x, trim_y),
                "第 {} 行既不是原样、也不是整体平移实调量（X {trim_x} / Y {trim_y}）\n  new: {n}\n  cls: {c}",
                i + 1
            );
        }
    }

    /// Z 图案非正方形（119.58×13.063），宽高互换 ⇒ 检测一命中，报旋转。
    /// 这条是 XY 拿不到的能力（XY 是正方形，检测一恒不触发）。
    #[test]
    fn z_new_detects_swapped_dimensions_as_rotation() {
        let ir = test_ir();
        let rotated = BBox {
            x_min: 30.131,
            x_max: 30.131 + z_profile().footprint_h,
            y_min: 84.618,
            y_max: 84.618 + z_profile().footprint_w,
        };
        let err = generate_z_offset_calibration_new(
            "P1S",
            &ir,
            &rotated,
            CentroidResult::default(),
            2000,
            None,
            BlockOrnaments::FULL,
        )
        .unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
        assert!(err.to_string().contains("请勿旋转校准模型"), "{err}");
    }

    /// 模型被缩放 ⇒ `E_CAL_MISMATCH_002`。
    #[test]
    fn z_new_rejects_scaled_model() {
        let ir = test_ir();
        let scaled = BBox {
            x_min: 30.131,
            x_max: 30.131 + 100.0,
            y_min: 84.618,
            y_max: 84.618 + z_profile().footprint_h,
        };
        let err = generate_z_offset_calibration_new(
            "P1S",
            &ir,
            &scaled,
            CentroidResult::default(),
            2000,
            None,
            BlockOrnaments::FULL,
        )
        .unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_002");
    }

    /// 加长版模型（2026-10-20 换成 v2 之后实测 119.5110 × 15.2720）要认到它自己那一档，
    /// 并且**用那一档的基准**：原点 = 包围盒左下角 + (datumX, datumY)。
    ///
    /// 这条判据盯的是「同一个身份下多块板各用各的基准」：认得出、却用了基本版的 3.255，
    /// 图案就会整体印偏 1mm。
    #[test]
    fn z_new_breaks_the_extended_model_into_its_own_datum() {
        let ir = test_ir();
        // 真机那份 gcode 的实测值：119.5110 × 15.2720（v2 模型）
        let ext = BBox {
            x_min: 30.0,
            x_max: 30.0 + 119.5110,
            y_min: 84.0,
            y_max: 84.0 + 15.2720,
        };
        let out = z_new("P1S", &ir, &ext);
        // `Z_OFFSET_SING_LINES[1]` = `G1 X8.224 Y9.583`，加原点 (30 − 0.271, 84 + 4.255)
        assert!(
            out.iter().any(|l| l == "G1 X37.953 Y97.838"),
            "延长版档的基准没生效（该是 30 − 0.271 + 8.224 / 84 + 4.255 + 9.583）"
        );
    }

    /// 认不出来的尺寸 ⇒ `E_CAL_MISMATCH_002`，正文要列出**已知档位**的外形尺寸
    /// （用户自己就能看出是缩放，还是该换一块板）。
    #[test]
    fn unknown_z_model_lists_the_known_profiles() {
        let ir = test_ir();
        let weird = BBox {
            x_min: 0.0,
            x_max: 90.0,
            y_min: 0.0,
            y_max: 16.0,
        };
        let err = generate_z_offset_calibration_new(
            "P1S",
            &ir,
            &weird,
            CentroidResult::default(),
            2000,
            None,
            BlockOrnaments::FULL,
        )
        .unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_002");
        assert!(
            err.to_string().contains("zoffset=119.58x13.063")
                && err.to_string().contains("zoffset-ext=119.58x15.272"),
            "正文该列出已知档位: {err}"
        );
    }

    /// Floating Z 只给 A1 / A1_MINI，且对齐点是原点 +5/+5。
    #[test]
    fn z_new_floating_z_is_a1_family_only() {
        let ir = test_ir();
        let a1 = z_new("A1", &ir, &z_sample_bbox());
        let idx = a1
            .iter()
            .position(|l| l == ";Floating Z Calibration")
            .expect("A1 应有 Floating Z");
        // 原点 (30.131 − 0.271, 84.618 + 3.255) + 5 ⇒ (34.86, 92.873)
        assert_eq!(a1[idx + 2], "G1 X34.86 Y92.873");
        assert_eq!(
            a1.iter().filter(|l| l.as_str() == "G1 Z3.4").count(),
            5,
            "Floating Z 应是 5 组 Z3.4/Z5"
        );

        let p1s = z_new("P1S", &ir, &z_sample_bbox());
        assert!(!p1s.iter().any(|l| l == ";Floating Z Calibration"));
    }

    /// Z 的质心判定用的是 `(dx>0, dy 无期望)` + 0.01 阈值 + 非正方形。
    #[test]
    fn z_new_wires_up_the_centroid_check() {
        let ir = test_ir();
        let b = z_sample_bbox();
        let cx = (b.x_min + b.x_max) / 2.0;
        let cy = (b.y_min + b.y_max) / 2.0;
        let mirrored = CentroidResult {
            centroid_x: cx + (cx - 93.4280),
            centroid_y: cy + (cy - 91.0501),
            valid: true,
        };
        let err = generate_z_offset_calibration_new(
            "P1S",
            &ir,
            &b,
            mirrored,
            2000,
            None,
            BlockOrnaments::FULL,
        )
        .unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
    }

    /// 分派：`xy_calibration == "new"` 且有 BBox ⇒ 走 New 变体（特征是每轮 `G4` 停留）。
    /// 这条曾经是「响亮报错」的位置，现在必须产出 G-code。
    #[test]
    fn dispatch_routes_new_flag_with_bbox_to_new_variant() {
        let ir = test_ir();
        let xy = generate_calibration_gcode_with_centroid(
            "Precise",
            "P1S",
            &ir,
            Some(&xy_sample_bbox()),
            CentroidResult::default(),
            2,
            3,
            BlockOrnaments::FULL,
        )
        .expect("XY New 分派仍在报错")
        .expect("XY New 分派返回空");
        assert_eq!(
            xy.iter().filter(|l| l.as_str() == "G4 P3000").count(),
            22,
            "没走到 New 分支"
        );

        let z = generate_calibration_gcode_with_centroid(
            "ZOffset",
            "P1S",
            &ir,
            Some(&z_sample_bbox()),
            CentroidResult::default(),
            2,
            3,
            BlockOrnaments::FULL,
        )
        .expect("Z New 分派仍在报错")
        .expect("Z New 分派返回空");
        assert_eq!(
            z.iter().filter(|l| l.as_str() == "G4 P2000").count(),
            z_profile().square_count
        );
    }

    /// 没有 BBox（非动态路径）⇒ 落经典分支，即便 IR 里写着 `"new"`。
    /// XY 经典分支不消费 dwell，所以「没有 G4」正是它的指纹。
    #[test]
    fn dispatch_falls_back_to_classic_without_bbox() {
        let ir = test_ir();
        let xy = generate_calibration_gcode_with_centroid(
            "Precise",
            "A1_MINI",
            &ir,
            None,
            CentroidResult::default(),
            2,
            3,
            BlockOrnaments::FULL,
        )
        .expect("经典分支报错")
        .expect("经典分支返回空");
        assert!(
            !xy.iter().any(|l| l.starts_with("G4 P")),
            "无 BBox 时不该走 New 分支"
        );
    }

    /// 宽或高 ≤ 0 直接放过（generator_new.go:390-392）——退化 BBox 上判方向没有意义。
    #[test]
    fn degenerate_bbox_passes() {
        let b = bbox_at(10.0, 10.0, 0.0, 50.0);
        let c = CentroidResult {
            centroid_x: 999.0,
            centroid_y: 999.0,
            valid: true,
        };
        assert!(xy_check(&b, c).is_ok());
    }

    /// 两轴偏移比都不够大 ⇒ 放过（generator_new.go:426-429）。
    /// 立场是「判不出来就不判」：宁可漏报，也不因为模型本身对称就拦住用户。
    #[test]
    fn tiny_offsets_pass_even_when_reversed() {
        let b = bbox_at(0.0, 0.0, 50.5, 50.5);
        // 期望 (-1,-1)，这里给 (+,+) 即两轴都反向，但比值只有 0.0099 < 0.02
        let c = centroid_offset(&b, 0.5, 0.5);
        assert!(xy_check(&b, c).is_ok());
    }

    /// 双轴都反向且都够大 ⇒ 180°（generator_new.go:461-465）。
    #[test]
    fn both_axes_reversed_is_180() {
        let b = bbox_at(0.0, 0.0, 50.5, 50.5);
        let c = centroid_offset(&b, 5.0, 5.0);
        let err = xy_check(&b, c).unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
        assert!(err.to_string().contains("180"), "文案未提 180 度: {err}");
        assert!(
            err.to_string().contains("180_degree_both_axes"),
            "缺 rotation_type 上下文: {err}"
        );
    }

    /// 长条模型（长宽比 ≥ 3.0）只看长轴（generator_new.go:467-482）。
    /// Z 校准模型 119.58×13.063 长宽比 9.15，短轴的方向噪声很大，不能拿来判。
    #[test]
    fn long_strip_judges_only_the_long_axis() {
        let b = bbox_at(0.0, 0.0, 119.58, 13.063);
        // 期望 dx>0，这里给 dx<0（长轴反向），比值 0.042 > 0.01
        let c = centroid_offset(&b, -5.0, 0.0);
        let err = z_check(&b, c).unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
        assert!(
            err.to_string().contains("180_degree_long_strip"),
            "应判为长条 180°: {err}"
        );
    }

    /// 正方形模型的单轴反向 ⇒ 90°（generator_new.go:484-526）。
    /// XY 图案是 50.5×50.5，转 90° 后 BBox 一模一样，只有质心方向能看出来。
    #[test]
    fn square_model_single_axis_reversed_is_90() {
        let b = bbox_at(0.0, 0.0, 50.5, 50.5);
        // 期望 (-1,-1)：dx 反向（+）、dy 不反向（−），两轴比值都 > 0.02
        let c = centroid_offset(&b, 5.0, -5.0);
        let err = xy_check(&b, c).unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
        assert!(err.to_string().contains("90_degree"), "应判为 90°: {err}");
    }

    /// 非正方形、非长条模型的单轴反向**不判** —— `is_square_model` 为 false
    /// 时那条支路整块跳过（generator_new.go:484）。
    #[test]
    fn non_square_single_axis_reversed_passes() {
        let b = bbox_at(0.0, 0.0, 40.0, 30.0);
        // 长宽比 1.33 < 3.0，不是长条；dy 期望符号为 0（无期望）⇒ dy 不算反向
        let c = centroid_offset(&b, -5.0, 5.0);
        assert!(z_check(&b, c).is_ok());
    }

    /// 本函数不看 `valid` 字段（那是调用方的判断），真调进来也必须不 panic。
    #[test]
    fn invalid_centroid_is_the_callers_business() {
        let b = bbox_at(0.0, 0.0, 50.5, 50.5);
        let c = CentroidResult {
            centroid_x: (b.x_min + b.x_max) / 2.0 - 5.0,
            centroid_y: (b.y_min + b.y_max) / 2.0 - 5.0,
            valid: false,
        };
        // dx/dy 都与期望同向 ⇒ 放过
        assert!(xy_check(&b, c).is_ok());
    }

    /// 真机实测值（2026-09-08，doc.md 第二节）必须放过 —— 摆放正确的模型不许被拦。
    #[test]
    fn real_machine_samples_pass() {
        // XY_PLA_6m48s.gcode：bbox x[66.023,116.523] y[66.340,116.840]，质心 (87.7831, 82.5736)
        let xy = BBox {
            x_min: 66.023,
            x_max: 116.523,
            y_min: 66.340,
            y_max: 116.840,
        };
        let xy_centroid = CentroidResult {
            centroid_x: 87.7831,
            centroid_y: 82.5736,
            valid: true,
        };
        assert!(
            xy_check(&xy, xy_centroid).is_ok(),
            "实测 XY 样例被误判为旋转"
        );

        // ZOffset Calibration_PLA_9m11s.gcode：bbox x[30.131,149.711] y[84.618,97.681]，
        // 质心 (93.4280, 91.0501)
        let z = BBox {
            x_min: 30.131,
            x_max: 149.711,
            y_min: 84.618,
            y_max: 97.681,
        };
        let z_centroid = CentroidResult {
            centroid_x: 93.4280,
            centroid_y: 91.0501,
            valid: true,
        };
        assert!(z_check(&z, z_centroid).is_ok(), "实测 Z 样例被误判为旋转");
    }

    /// 实测样例整体旋转 180°（绕 BBox 中心镜像质心）必须被抓住 ——
    /// 正例放过不等于反例能抓，两头都要钉。
    #[test]
    fn real_machine_samples_rotated_180_are_caught() {
        let xy = BBox {
            x_min: 66.023,
            x_max: 116.523,
            y_min: 66.340,
            y_max: 116.840,
        };
        let cx = (xy.x_min + xy.x_max) / 2.0;
        let cy = (xy.y_min + xy.y_max) / 2.0;
        let mirrored = CentroidResult {
            centroid_x: cx + (cx - 87.7831),
            centroid_y: cy + (cy - 82.5736),
            valid: true,
        };
        let err = xy_check(&xy, mirrored).unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
        assert!(err.to_string().contains("180_degree_both_axes"), "{err}");

        let z = BBox {
            x_min: 30.131,
            x_max: 149.711,
            y_min: 84.618,
            y_max: 97.681,
        };
        let zcx = (z.x_min + z.x_max) / 2.0;
        let zcy = (z.y_min + z.y_max) / 2.0;
        let z_mirrored = CentroidResult {
            centroid_x: zcx + (zcx - 93.4280),
            centroid_y: zcy + (zcy - 91.0501),
            valid: true,
        };
        let err = z_check(&z, z_mirrored).unwrap_err();
        assert_eq!(err.code(), "E_CAL_MISMATCH_001");
    }

    /// 真表里的 EASE 档（v2 模型）：实测包围盒 129.244×16.983 命中 `zoffset-ease`
    /// （旧两档仍各认各的），并带「0.4 层之后途中插」开关；旧两档没有该开关。
    #[test]
    fn ease_profile_selects_on_model_footprint_and_requests_midprint_insert() {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        let ease = BBox {
            x_min: 30.42,
            x_max: 30.42 + 129.244,
            y_min: 90.96,
            y_max: 90.96 + 16.983,
        };
        let profiles = model_profiles().expect("读不到档表");
        let hit = |w, h| match calib_models::find_profile(profiles, "ZOffset", w, h) {
            Some(ProfileMatch::Direct(p)) => p.id.clone(),
            other => panic!("认档失败: {other:?}"),
        };
        assert_eq!(hit(119.511, 13.055), "zoffset");
        assert_eq!(hit(119.511, 15.272), "zoffset-ext");
        assert_eq!(hit(129.244, 16.983), "zoffset-ease");
        assert_eq!(hit(133.779, 25.5), "zoffset-ease2");
        assert_eq!(insert_before_z_of("ZOffset", Some(&ease)), Some(0.4));
        let ext = BBox {
            x_min: 30.0,
            x_max: 30.0 + 119.511,
            y_min: 84.0,
            y_max: 84.0 + 15.272,
        };
        assert_eq!(insert_before_z_of("ZOffset", Some(&ext)), None);
    }

    /// EASE2（大范围 Z 偏移校准，2026-12-24）：10 列 × 2 排 = 20 格，
    /// 上排 +1.1→+0.2、下排 +0.1→-0.8；每格 Z = 0.4 + offsets（test_ir 偏移为 0）。
    #[test]
    fn ease2_glue_emits_20_cells_with_label_offsets() {
        let ir = test_ir();
        let bbox = BBox {
            x_min: 30.0,
            x_max: 30.0 + 133.779,
            y_min: 80.0,
            y_max: 80.0 + 25.5,
        };
        let out = z_new("P1S", &ir, &bbox);
        let mut heights: Vec<f64> = Vec::new();
        let mut takeoff: Vec<(f64, f64)> = Vec::new();
        let mut prev_xy: Option<(f64, f64)> = None;
        for l in &out {
            if let Some(rest) = l.strip_prefix("G1 X")
                && let Some((x, y)) = rest.split_once(" Y")
            {
                let x = x.parse::<f64>().ok();
                let y = y
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    prev_xy = Some((x, y));
                }
            } else if let Some(z) = l.strip_prefix("G1 Z").and_then(|z| z.parse::<f64>().ok())
                && z < 5.0
            {
                heights.push(z);
                if let Some(xy) = prev_xy.take() {
                    takeoff.push(xy);
                }
            }
        }
        let expected: Vec<f64> = (0..20)
            .map(|i| {
                let off = if i < 10 {
                    1.1 - 0.1 * i as f64
                } else {
                    0.1 - 0.1 * (i - 10) as f64
                };
                round3(0.4 + off)
            })
            .collect();
        assert_eq!(heights, expected, "20 格高度必须按标签 +1.1…-0.8 递减");
        assert!(!out.iter().any(|l| l.starts_with("G4 P")), "EASE2 无停留");
        assert_eq!(takeoff.len(), 20, "应有 20 个落笔点: {takeoff:?}");
        assert!(
            takeoff
                .windows(2)
                .take(9)
                .all(|w| ((w[1].0 - w[0].0) - 11.0).abs() < 0.01),
            "上排 10 格 x 间距应为 11: {takeoff:?}"
        );
        assert!(
            takeoff[10..]
                .windows(2)
                .all(|w| ((w[1].0 - w[0].0) - 11.0).abs() < 0.01),
            "下排 10 格 x 间距应为 11: {takeoff:?}"
        );
        assert!(
            takeoff[10].1 < takeoff[0].1,
            "下排 y 应低于上排: {takeoff:?}"
        );
    }

    /// V6 粗略校准板（2026-12-30）：认档命中 `v6-rough`（115.38×81.94），
    /// 两排各 7 格 = 14 格，上排 +0.7→+0.1、下排 0.0→-0.6（0.0 在左下角），
    /// 每格 Z = insertBeforeZ(0.8) + offset，中途插在 Z_HEIGHT > 0.8 的层前。
    #[test]
    fn v6_rough_glue_emits_14_cells_with_0_at_bottom_left() {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        let ir = test_ir();
        let bbox = BBox {
            x_min: 70.31,
            x_max: 70.31 + 115.38,
            y_min: 85.5,
            y_max: 85.5 + 81.94,
        };
        let profiles = model_profiles().expect("读不到档表");
        assert!(matches!(
            calib_models::find_profile(profiles, "ZOffset", 115.38, 81.94),
            Some(ProfileMatch::Direct(p)) if p.id == "v6-rough"
        ));
        assert_eq!(insert_before_z_of("ZOffset", Some(&bbox)), Some(0.8));

        let out = z_new("P1S", &ir, &bbox);
        let mut heights: Vec<f64> = Vec::new();
        let mut takeoff: Vec<(f64, f64)> = Vec::new();
        let mut prev_xy: Option<(f64, f64)> = None;
        for l in &out {
            if let Some(rest) = l.strip_prefix("G1 X")
                && let Some((x, y)) = rest.split_once(" Y")
            {
                let x = x.parse::<f64>().ok();
                let y = y
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    prev_xy = Some((x, y));
                }
            } else if let Some(z) = l.strip_prefix("G1 Z").and_then(|z| z.parse::<f64>().ok())
                && z < 5.0
            {
                heights.push(z);
                if let Some(xy) = prev_xy.take() {
                    takeoff.push(xy);
                }
            }
        }
        let expected: Vec<f64> = [
            0.7, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1, 0.0, -0.1, -0.2, -0.3, -0.4, -0.5, -0.6,
        ]
        .iter()
        .map(|off| round3(0.8 + off))
        .collect();
        assert_eq!(heights, expected, "14 格高度须按标签 +0.7…-0.6 递减");
        assert_eq!(takeoff.len(), 14, "应有 14 个落笔点");
        assert!(takeoff[7].1 < takeoff[0].1, "下排 y 应低于上排");
        assert!(takeoff[7].0 < takeoff[13].0, "0.0 应在下排最左（左下角）");
        assert!(!out.iter().any(|l| l.starts_with("G4 P")), "V6 档无停留");
    }

    /// EASE 档 `noDwell = true`：各轮之间不写 `G4` 停留（旧档照样按设置停留）。
    #[test]
    fn ease_profile_skips_the_dwell_g4_between_squares() {
        let ir = test_ir();
        let ease = BBox {
            x_min: 30.42,
            x_max: 30.42 + 129.244,
            y_min: 90.96,
            y_max: 90.96 + 16.983,
        };
        let out = z_new("P1S", &ir, &ease);
        assert!(
            !out.iter().any(|l| l.starts_with("G4 P")),
            "EASE 档不该有 G4 停留"
        );
        let old = z_new("P1S", &ir, &z_sample_bbox());
        assert!(
            old.iter().any(|l| l.starts_with("G4 P")),
            "旧档仍按设置停留"
        );
    }

    fn xrect_sample_bbox() -> BBox {
        BBox {
            x_min: 18.5,
            x_max: 161.5,
            y_min: 76.719,
            y_max: 103.281,
        }
    }

    /// 第 7 盘独立 X 校准（xoffset-rect）：路径外框就是给定 10.679×21.674（不额外放大），
    /// 按四份参照 STL 四档统一 9 槽位（左4+中+右4），centerX=71.75 是中间矩形左缘
    /// （对齐中间垫块中心），矩形中心 = centerX + 半宽 = 77.0895；
    /// 0.2 / 0.5 九格全画，1.0 / 2.0 最右格预留（实际 8 格）。
    /// 双圈 + 45° 之字；胶面 Z 0.3、抬笔 3.4、无 E、noDwell 无 G4；insertBeforeZ = 0.4。
    #[test]
    fn xoffset_rect_plan_and_glue_gcode() {
        let ir = test_ir();
        let b = xrect_sample_bbox();
        assert_eq!(insert_before_z_of("XOffset", Some(&b)), Some(0.4));
        let profile = profile_of("xoffset-rect");
        assert!(profile.serves("XOffset"));
        let pat = profile.pattern.as_ref().expect("xoffset-rect 应有 pattern");
        let rg = pat.rect_glue.as_ref().expect("xoffset-rect 应有 rectGlue");
        assert_eq!(rg.pitch, 15.0);
        assert_eq!(rg.offset_step, 0.2);
        assert_eq!(rg.count, 9);
        assert_eq!(rg.center_x, 71.75);
        assert!(!rg.reserve_right);
        let plan = plan_rect_glue(rg, &b, pat.datum_x, pat.datum_y);
        let rects = &plan.rects;
        let tpl = &plan.template;
        assert_eq!(rects.len(), 9);
        assert!(rects.iter().all(|r| !r.reserved));
        // 模板只生成一份（局部坐标 0,0 起，10.679×21.674），各矩形只平移复用
        assert!((tpl.w - 10.679).abs() < 1e-9);
        assert!((tpl.h - 21.674).abs() < 1e-9);
        assert_eq!(tpl.inner.len(), 5);
        assert_eq!(tpl.outer.len(), 5);
        assert!(
            (tpl.inner[0].0 - 10.222).abs() < 1e-9,
            "局部内圈右上: {:?}",
            tpl.inner[0]
        );
        assert!(
            (tpl.inner[0].1 - 21.217).abs() < 1e-9,
            "局部内圈右上: {:?}",
            tpl.inner[0]
        );
        assert_eq!(tpl.outer[0], (10.679, 21.674));
        assert_eq!(tpl.outer[1], (0.0, 21.674));
        assert_eq!(tpl.outer[2], (0.0, 0.0));
        assert_eq!(tpl.outer[4], tpl.outer[0]);
        assert!(tpl.fill.len() > 20);
        let fx0 = 0.846;
        let fx1 = 10.679 - 0.846;
        let fy0 = 0.846;
        let fy1 = 21.674 - 0.846;
        for &(x, y) in &tpl.fill {
            assert!(x >= fx0 - 1e-3 && x <= fx1 + 1e-3, "填充 x 越界: {x}");
            assert!(y >= fy0 - 1e-3 && y <= fy1 + 1e-3, "填充 y 越界: {y}");
        }
        let origin_x = b.x_min + pat.datum_x;
        let origin_y = b.y_min + pat.datum_y;
        // 中间槽位（index 4）：左缘 = 中位锚点 origin + 71.75，中心 = 左缘 + 半宽 5.3395
        assert!(
            (rects[4].x0 - (origin_x + 71.75)).abs() < 1e-9,
            "中位左缘 X"
        );
        assert!(
            (rects[4].cx - (origin_x + 77.0895)).abs() < 1e-9,
            "中位矩形中心 X"
        );
        assert!((rects[4].cy - 90.0).abs() < 1e-3, "中位矩形中心 Y");
        assert!((rects[0].x0 - (origin_x + 10.95)).abs() < 1e-9);
        assert!((rects[0].y0 - (origin_y + 2.6936)).abs() < 1e-9);
        assert!((rects[0].x1 - (origin_x + 21.629)).abs() < 1e-9);
        assert!((rects[0].y1 - (origin_y + 24.3676)).abs() < 1e-9);
        assert!((rects[8].x1 - (origin_x + 143.229)).abs() < 1e-9);
        for pair in rects.windows(2) {
            assert!(
                (pair[1].x0 - pair[0].x0 - 15.2).abs() < 1e-9,
                "默认每列中心距 = 15 + 0.2 = 15.2"
            );
            assert!((pair[1].y0 - pair[0].y0).abs() < 1e-9);
            assert!((pair[1].x1 - pair[0].x1 - 15.2).abs() < 1e-9);
        }
        // 外圈右上角 = 摆放位置 + 模板外圈右上角
        assert!(
            ((rects[0].x0 + tpl.outer[0].0) - (origin_x + 21.629)).abs() < 1e-9,
            "第 1 个矩形外圈右上"
        );
        assert!(
            ((rects[0].y0 + tpl.outer[0].1) - (origin_y + 24.3676)).abs() < 1e-9,
            "第 1 个矩形外圈右上"
        );
        // 精度 2.0：9 槽位、最右格预留（实际 8 格），中心距 17
        let p2 = rg.effective_for_precision(Some(2.0));
        let plan2 = plan_rect_glue(&p2, &b, pat.datum_x, pat.datum_y);
        assert_eq!(plan2.rects.len(), 9);
        assert_eq!(plan2.rects.iter().filter(|r| !r.reserved).count(), 8);
        assert!(plan2.rects[8].reserved);
        assert!(
            (plan2.rects[4].cx - rects[4].cx).abs() < 1e-9,
            "2.0 档中位锚点不动"
        );
        assert!(
            (plan2.rects[1].cx - plan2.rects[0].cx - 17.0).abs() < 1e-9,
            "精度 2.0 ⇒ 中心距 15+2=17"
        );
        assert!(
            (plan2.rects[0].cx - (origin_x + 9.0895)).abs() < 1e-9,
            "精度 2.0 最左格中心"
        );
        // 精度 1.0 / 0.5：1.0 最右预留，0.5 全画
        let eff1 = rg.effective_for_precision(Some(1.0));
        let plan1 = plan_rect_glue(&eff1, &b, pat.datum_x, pat.datum_y);
        assert_eq!(plan1.rects.len(), 9);
        assert_eq!(plan1.rects.iter().filter(|r| !r.reserved).count(), 8);
        assert!((plan1.rects[4].cx - rects[4].cx).abs() < 1e-9);
        assert!((plan1.rects[1].cx - plan1.rects[0].cx - 16.0).abs() < 1e-9);
        let eff05 = rg.effective_for_precision(Some(0.5));
        let plan05 = plan_rect_glue(&eff05, &b, pat.datum_x, pat.datum_y);
        assert_eq!(plan05.rects.len(), 9);
        assert!(plan05.rects.iter().all(|r| !r.reserved));
        assert!((plan05.rects[4].cx - rects[4].cx).abs() < 1e-9);
        assert!((plan05.rects[1].cx - plan05.rects[0].cx - 15.5).abs() < 1e-9);

        let out = xy_new("XOffset", "P1S", &ir, &b);
        assert_eq!(out[0], "; X Offset Calibration");
        assert!(!out.iter().any(|l| l.contains("G4 P")), "noDwell 时不写 G4");
        assert!(
            !out.iter().any(|l| {
                let code = l.split(';').next().unwrap_or("").trim();
                code.starts_with("G1 ")
                    && code.contains(" E")
                    && !l.contains("MKPSE: virtual extrusion")
            }),
            "胶笔轨迹不输出 E"
        );
        assert!(out.iter().any(|l| l == "G1 Z0.3"), "胶面 Z = 0.4 - 0.1");
        assert!(out.iter().any(|l| l == "G1 Z3.4"), "抬笔 Z = 0.4 + 3.0");
        let at = |r: &PlannedRect, p: (f64, f64)| {
            format!(
                "G1 X{} Y{}",
                format_float(round3(r.x0 + p.0)),
                format_float(round3(r.y0 + p.1))
            )
        };
        assert!(
            out.iter().any(|l| *l == at(&rects[0], tpl.inner[0])),
            "第 1 个矩形内圈右上口起点: {out:?}"
        );
        assert!(
            out.iter().any(|l| *l == at(&rects[0], tpl.outer[0])),
            "第 1 个矩形外圈右上角 = 给定外框: {out:?}"
        );
        assert!(
            out.iter().any(|l| *l == at(&rects[8], tpl.outer[0])),
            "0.2 第 9 格（最右）也生成涂胶路径: {out:?}"
        );
        assert!(
            out.iter().any(|l| *l == at(&rects[4], tpl.outer[0])),
            "中间矩形外圈右上角: {out:?}"
        );

        // 管线通过 IR 的 x_calibration_precision 覆盖档表：选 2.0 → 9 槽位、最右预留（8 格）
        let mut ir2 = ir.clone();
        ir2.safety.x_calibration_precision = Some(2.0);
        let out2 = xy_new("XOffset", "P1S", &ir2, &b);
        assert!(
            out2.iter().any(|l| *l == at(&plan2.rects[0], tpl.inner[0])),
            "精度 2.0 时最左格应出现在 G-code: {out2:?}"
        );
        assert!(
            out2.iter().any(|l| *l == at(&plan2.rects[7], tpl.outer[0])),
            "精度 2.0 时第 8 格（最右实际）应出现在 G-code: {out2:?}"
        );
        assert!(
            !out2.iter().any(|l| *l == at(&plan2.rects[8], tpl.outer[0])),
            "精度 2.0 最右预留格不生成涂胶路径: {out2:?}"
        );
    }
}
