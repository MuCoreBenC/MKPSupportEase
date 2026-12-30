// 校准检测与插入（对照 internal/calibration/mode.go + engine/helpers.go 的
// InsertCalibrationGcode / filterModelMotionPaths / MinimizeStartupGcode 家族）。
//
// 偏离登记（tasks.md 13.3）：原口径 InsertCalibrationGcode 会**再读一次输出文件**
// 再原子写回；Rust 改为在内存行序列上插入后返回，落盘由 engine write 步统一
// 执行 —— 行为等价、少两次 IO。
//
// Go 里这些函数挂在 Engine（helpers.go），但它们是纯内容变换、无编排逻辑，
// 按「算法全下沉 postproc」原则落在本模块；engine 只调用。
//
// **校准身份从哪来（2026-10-18 定案）**：只有一个地方 —— 原始 3MF 的
// `MKPSE:Calibration`（`gcode::model_identity`），由钩子顺着 `origin.txt` 读出来，
// 经 [`crate::pipeline::IrProcessRequest::calibration`] 传进管线。
//
// 那条 `DetectMode`（mode.go:23，按 G-code 里的标记串认校准模式）**已整条删除**。
// 删的理由不是简化，是**它会给出错答案**：标记住在 `Metadata/custom_gcode_per_layer.xml`
// 里，某些版本的 Bambu Studio 存一次就把这个条目丢掉（真机核对：原件
// `BambuStudio-02.05.00.66` 有、被 `02.08.02.60` 存过一遍的那份没有）。于是同一份模型
// 换个版本另存一遍，G-code 里就一个字都没有，管线便把校准件当普通模型跑。
//
// **G-code 里即便还留着旧注释，也一律忽略。** 几何只参与认档
// （`calib_models::find_profile`），永远不能决定"是不是校准件"。
#![allow(
    clippy::collapsible_if,
    clippy::needless_range_loop,
    clippy::too_many_lines,
    clippy::if_same_then_else
)]

use crate::diag::PostprocError;
use crate::gcode::{
    MARKER_FILAMENT_END, MARKER_GLUE_FINISHED, MARKER_PREPARE_NEXT_TOWER, MARKER_WIPE_END,
    MARKER_WIPE_START, command_has_s, extract_coord, format_float, format_speed, format_z,
    has_slicer_comment_prefix, is_z_height_line, match_slicer_comment,
};
use crate::ir::{CALIBRATION_EXEC_DIRECT_CALIBRATE, Ir};
use crate::pipeline::origin::OutLines;

use crate::postproc::disk::calibration::calibration_safe_z;
use crate::postproc::disk::{BBox, CentroidResult, generate_calibration_gcode_with_centroid_rec};

/// `Mode`（calibration/mode.go:11）。
///
/// 缺省是 `None`（普通模型）—— 与"没查到身份"是同一件事，所以让 `Default` 取它，
/// 调用点不用写 `Mode::None` 这种重复。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    None,
    ZOffset,
    /// 独立 X 校准（第 7 盘矩形涂胶，只测 X，不测 Y）。
    XOffset,
    XyPrecise,
    XyRough,
    Repetition,
    /// **合体校准文件**（2026-11-12）：一个 3MF 里同时装着 Z 板与 XY 板。
    ///
    /// 它本身**不是**一种可执行的校准：哪一盘要按哪种跑，由那一盘的实测外形定
    /// （`calib_models::decide_calibration`）。所以它**永远不会进管线** ——
    /// 定案那一步会把它换成 `ZOffset` / `XOffset` / `XyPrecise`，换不出来就停下报错。
    Combined,
}

/// Z 校准的涂胶总长常量（mode.go:21）。
pub const Z_CALIBRATION_GLUE_TOTAL_LENGTH: f64 = 2431.32;

/// 身份串 → `Mode`。**全仓唯一的解析出口**。
///
/// 认的是 `mode_to_calibration_string` 那四个稳定 id（`ZOffset` / `Precise` / `Rough` /
/// `Repetition`）。3MF 的 `MKPSE:Calibration` 与档位表的 `mode` 数组都只写这几个字，
/// 也只经这里变成 `Mode` —— 前端与存档不许自己拼。
///
/// 不认 `XY`：那是几何分组的旧口径（一块板服务 Precise / Rough 两个身份），
/// 身份层面从来没有 `XY` 这个模式。大小写不敏感、首尾空白忽略。
pub fn parse_mode_id(id: &str) -> Option<Mode> {
    let t = id.trim();
    if t.eq_ignore_ascii_case("ZOffset") {
        return Some(Mode::ZOffset);
    }
    if t.eq_ignore_ascii_case("XOffset") {
        return Some(Mode::XOffset);
    }
    if t.eq_ignore_ascii_case("Precise") {
        return Some(Mode::XyPrecise);
    }
    if t.eq_ignore_ascii_case("Rough") {
        return Some(Mode::XyRough);
    }
    if t.eq_ignore_ascii_case("Repetition") {
        return Some(Mode::Repetition);
    }
    if t.eq_ignore_ascii_case("Combined") {
        return Some(Mode::Combined);
    }
    None
}

pub fn is_any(m: Mode) -> bool {
    m != Mode::None
}

/// 校准件的人类可读名字（`Z 偏移校准` / `XY 精度校准` / `XY 粗校准` / `重复性校准`）。
///
/// 与 [`mode_to_calibration_string`] 分工不同：那个是**给内核与报告用的稳定 id**
/// （`ZOffset` / `Precise` …），这个只是**问句正文里那一小截字**。
pub fn mode_display_name(m: Mode) -> &'static str {
    match m {
        Mode::ZOffset => "Z 偏移校准",
        Mode::XOffset => "X 偏移校准",
        Mode::XyPrecise => "XY 精度校准",
        Mode::XyRough => "XY 粗校准",
        Mode::Repetition => "重复性校准",
        /* 合体文件本身不跑校准，这个名字只出现在"这一盘是什么"的说明里 */
        Mode::Combined => "整体校准",
        Mode::None => "",
    }
}

pub fn need_collision_check(m: Mode) -> bool {
    m == Mode::None
}

pub fn need_glue_boundary(m: Mode) -> bool {
    m == Mode::None
}

/// `IsDynamic`（mode.go:47）：动态校准（PresetExec 路径）判定。
pub fn is_dynamic(m: Mode, ir_data: &Ir) -> bool {
    match m {
        Mode::ZOffset => ir_data.safety.z_calibration == "new",
        /* 独立 X 校准（xoffset-rect）只有按实测 BBox 认档这一条实现，必须列入动态校准，
         * 否则管线不会给它算 BBox，生成器拿不到 model_bbox 直接报「无输出，mode=XOffset」。 */
        Mode::XOffset => true,
        Mode::XyPrecise | Mode::XyRough => ir_data.safety.xy_calibration == "new",
        Mode::Repetition => true,
        /* 合体文件永远进不到管线（定案那一步就换成具体档了） */
        Mode::Combined => false,
        Mode::None => false,
    }
}

/// `ModeToCalibrationString`（helpers.go:57）。
pub fn mode_to_calibration_string(m: Mode) -> &'static str {
    match m {
        Mode::ZOffset => "ZOffset",
        Mode::XOffset => "XOffset",
        Mode::XyPrecise => "Precise",
        Mode::XyRough => "Rough",
        Mode::Repetition => "Repetition",
        Mode::Combined => "Combined",
        Mode::None => "",
    }
}

const CALIBRATION_RETRACT_MM: f64 = 2.0;

/// 预估涂胶时长 ≤ 这个秒数就不降温：图形面特别小（笔只走 1~3 秒）时一降一升只会
/// 反复折腾喷嘴，不值当。
pub(crate) const CALIBRATION_COOLING_MIN_SECONDS: f64 = 10.0;
/// 降温后提前回温的提前量：预估剩余 ≈ 这个秒数时发一句不阻断的 `M104 S{打印温度}`。
pub(crate) const CALIBRATION_REHEAT_LEAD_SECONDS: f64 = 10.0;

/// A1 启动段里 `G28` 之后、第一次平移之前插入的抬 Z。
///
/// 真机口径：归零结束时 Z 就在 0（喷嘴贴着板），而下一条 `G1 X108 Y-0.5 F30000`
/// 是从板中心横穿到前缘 —— 在 Z0 上做这段平移，喷嘴（以及本项目的笔架）会直接刮板。
/// 用户 2026-10-20 的录像里那一道擦痕就是它，预览逐帧也对得上。
/// 抬到 10mm 之后紧跟着的 `G1 Z0.300` 会立刻落回去，不影响后续任何动作。
const HOME_AFTER_G28_LIFT: &str = "G1 Z10 F1200";

/// 这一行是不是 `G28`（含 `G28 X` / `G28 Z P0 T140` 这类带参数的写法）。
fn is_g28_command(trimmed: &str) -> bool {
    let code = code_before_comment(trimmed);
    code.len() >= 3 && code.as_bytes()[..3].eq_ignore_ascii_case(b"G28")
}

fn is_new_calibration_mode(mode_str: &str, model_bbox: Option<&BBox>) -> bool {
    if model_bbox.is_none() {
        return false;
    }
    matches!(mode_str, "Precise" | "Rough" | "ZOffset" | "XOffset")
}

/// **校准这一趟「用了什么」的回执**（2026-10-18，执行记录用）。
///
/// 为什么需要它：`resolve_profile` 认出的档、实测尺寸、容差全都在
/// [`insert_calibration_gcode`] **内部**就被消费掉了，成功那趟一个字都不出门 ——
/// 于是"为什么这次用了加长版的基准"永远无法解释。这个结构把那几个事实**带出来**，
/// 但它**不参与任何计算**：里面每个值都是同一次调用里已经在手的东西。
///
/// 全字段可空：经典分支（按机型固定坐标走）根本不认档 ⇒ `profile_id` 为 `None`；
/// 认档失败 ⇒ 三个 geometry 字段都是 `None`（错误本身照旧报出去）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CalibrationReceipt {
    /// 实测挤出包围盒（只有 New 变体与 Repetition 拿得到；经典分支没有）。
    pub measured: Option<BBox>,
    /// 命中的档 id（`presets/calibration_models.toml` 的 `[[models]] id`）。
    pub profile_id: Option<String>,
    /// 该档的尺寸容差（mm）。
    pub tolerance: Option<f64>,
    /// 该档声明的标称外形（宽, 高）。
    pub footprint: Option<(f64, f64)>,
}

impl CalibrationReceipt {
    /// 从认出来的那一档填一次（认档成功才有）。
    pub(crate) fn with_profile(
        measured: &BBox,
        profile: &crate::postproc::calib_models::ModelProfile,
    ) -> Self {
        Self {
            measured: Some(*measured),
            profile_id: Some(profile.id.clone()),
            tolerance: Some(profile.tolerance),
            footprint: Some((profile.footprint_w, profile.footprint_h)),
        }
    }
}

/// `InsertCalibrationGcode`（helpers.go:162）——内存行序列版（13.3 偏离）。
/// 返回插入后的行序列；落盘（.part + rename）由 engine write 步执行。
///
/// 不关心回执的调用方（CLI / 判据）走这一张脸：与
/// [`insert_calibration_gcode_with_receipt`] 传 `None` **完全等价**。
#[allow(clippy::too_many_arguments)]
pub fn insert_calibration_gcode(
    content: Vec<String>,
    mode: Mode,
    ir_data: &mut Ir,
    original_bbox: Option<BBox>,
    centroid: CentroidResult,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
) -> Result<Vec<String>, PostprocError> {
    insert_calibration_gcode_with_receipt(
        content,
        mode,
        ir_data,
        original_bbox,
        centroid,
        z_dwell_sec,
        xy_dwell_sec,
        None,
    )
}

/// 同 [`insert_calibration_gcode`]，但把「用了什么」写进 `receipt`。
///
/// 回执里的值全是同一次调用里已经在手的事实，**不新增任何计算**；
/// `receipt = None` 时行为与旧入口逐字节相同（reference 判据因此不受影响）。
#[allow(clippy::too_many_arguments)]
pub fn insert_calibration_gcode_with_receipt(
    content: Vec<String>,
    mode: Mode,
    ir_data: &mut Ir,
    original_bbox: Option<BBox>,
    centroid: CentroidResult,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
    receipt: Option<&mut CalibrationReceipt>,
) -> Result<Vec<String>, PostprocError> {
    insert_calibration_gcode_with_receipt_tracked(
        OutLines::from_slicer(content),
        mode,
        ir_data,
        original_bbox,
        centroid,
        z_dwell_sec,
        xy_dwell_sec,
        receipt,
        None,
    )
    .map(OutLines::into_lines)
}

/// 带来源的 [`insert_calibration_gcode_with_receipt`]：校准块标 `Generated`，
/// 块尾的收尾抬高行登记 `TailRaise`（闸 B 的锚点）。
///
/// 预处理（直接校准删模型路径 / 跳过震动检测）只动切片器原始行，所以预处理
/// 之后重新从 `Slicer` 起算来源 —— 此时还没有任何后处理生成行。
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert_calibration_gcode_with_receipt_tracked(
    input: OutLines,
    mode: Mode,
    ir_data: &mut Ir,
    original_bbox: Option<BBox>,
    centroid: CentroidResult,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
    receipt: Option<&mut CalibrationReceipt>,
    tower_bbox: Option<crate::postproc::tower::TowerBBox>,
) -> Result<OutLines, PostprocError> {
    crate::ir::fill_defaults(ir_data);
    let machine_type_str = ir_data.machine.machine_type.clone();

    let model_bbox = original_bbox;

    let mode_str = mode_to_calibration_string(mode);
    let generated = generate_calibration_gcode_with_centroid_rec(
        mode_str,
        &machine_type_str,
        ir_data,
        model_bbox.as_ref(),
        centroid,
        z_dwell_sec,
        xy_dwell_sec,
        crate::postproc::disk::BlockOrnaments::FULL,
        receipt,
    );
    let calibration_lines = generated
        .map_err(|e| match e {
            PostprocError::CalibrationMismatch { .. } => e,
            other => PostprocError::Calibration {
                message: format!("mode={mode_str}：{other}"),
            },
        })?
        .ok_or_else(|| PostprocError::Calibration {
            message: format!("无输出，mode={mode_str}"),
        })?;

    /* 这一档要不要「打印中途插」：`insertBeforeZ` 有值 ⇒ 不是收尾插，而是打到该高度时
     * 原地插一次校准（EASE 这类：先打支撑、插校准、再续打上层）。 */
    let insert_before_z =
        crate::postproc::disk::calibration::insert_before_z_of(mode_str, model_bbox.as_ref());
    /* 途中插校准的档不走「直接校准」：那一趟要把模型路径删光，而这一档恰恰要打完前半截再插。 */
    let is_direct_calibrate = insert_before_z.is_none()
        && ir_data.safety.calibration_execution_mode == CALIBRATION_EXEC_DIRECT_CALIBRATE;
    let is_new_mode = is_new_calibration_mode(mode_str, model_bbox.as_ref());

    let content = input.into_lines();
    let output = if is_direct_calibrate {
        let preserve =
            machine_type_str == "P1S" || machine_type_str == "A1" || machine_type_str == "A1_MINI";
        let filtered = filter_model_motion_paths(&content, preserve);
        let loaded = if ir_data.prefs.direct_skip_load {
            drop_load_filament(&filtered)
        } else {
            filtered
        };
        minimize_startup_gcode(
            loaded,
            &machine_type_str,
            ir_data.prefs.direct_skip_bed_leveling,
        )
    } else if ir_data.prefs.skip_vibration_calibration {
        remove_vibration_detection_from_mech_mode(&content)
    } else {
        content
    };
    let mut out = OutLines::from_slicer(output);

    /* 打印中途插入：插到首个 `Z_HEIGHT > insertBeforeZ` 的层之前，收笔后续打。 */
    if let Some(limit) = insert_before_z {
        let Some(anchor) = find_midprint_anchor(out.lines(), limit) else {
            return Err(PostprocError::Calibration {
                message: format!(
                    "mode={mode_str}：找不到 Z_HEIGHT > {limit} 的层边界，无法在打印中途插入校准块"
                ),
            });
        };
        let mut mid_lines = calibration_lines;
        /* 收尾那句 `G1 X100 Y100 Z100` 是给「文件尾插」收场用的：途中插要换成续打恢复行，
         * 否则工具头被抬到 Z100 再接着走下一条层起点的 `G3 Z…` 会变成从 100mm 高空猛降。 */
        if mid_lines
            .last()
            .is_some_and(|l| l.trim() == crate::postproc::disk::calibration::TAIL_RAISE_LINE)
        {
            mid_lines.pop();
        }

        /* 带塔的一次性校准：整趟照普通模型换笔那一套走（切笔回抽按 `MKP_*` 设置、
         * 收笔后上塔擦嘴 + 补料、续打不回上一层最后点）；无塔时仍走原来的固定 ±2mm 口径。 */
        let with_tower = ir_data.safety.calibration_tower;

        /* 降温/回温：总闸是 `wiping.nozzle_cooling`（预设「涂胶期间是否降温」）；开着也只在
         * 预估涂胶时长超过阈值时才降；降了就在预估剩余 ≈ 回温提前量处发一句不阻断的
         * `M104 S{打印温度}`，续打处 `M109 S{打印温度}` 阻断兜底。 */
        let mut do_cool = false;
        let mut preheat: Option<(usize, String)> = None;
        if is_new_mode && ir_data.wiping.nozzle_cooling {
            let initial_feed =
                ir_data.machine.travel_speed * crate::postproc::offset::MM_PER_MINUTE;
            let cum = calibration_line_times(&mid_lines, initial_feed);
            let est_secs = cum.last().copied().unwrap_or(0.0);
            if est_secs > CALIBRATION_COOLING_MIN_SECONDS {
                do_cool = true;
                let temp = ir_data.toolhead.nozzle_switch_temperature;
                if temp > 0.0 {
                    let lead = CALIBRATION_REHEAT_LEAD_SECONDS.min(est_secs * 0.5);
                    let at = preheat_insert_index(&cum, est_secs - lead, mid_lines.len());
                    preheat = Some((at, format!("M104 S{temp:.0}")));
                }
            }
        }
        if let Some((at, line)) = preheat {
            mid_lines.insert(at, line);
        }

        /* 切笔回抽：带塔才按 `MKP_retract` / `MKP_retract_speed` / `MKP_retract_at` 走；
         * `wait` / `after_dock` 档落在挂载块里（与普通模型 `mount_toolhead` 同一落点）。 */
        let (head_retract, mount_retract) = if with_tower {
            tower_retract_plan(ir_data, &mid_lines)
        } else {
            (None, None)
        };
        if let Some((at, line)) = mount_retract {
            let at = at.min(mid_lines.len());
            mid_lines.insert(at, line);
        }

        if with_tower {
            let Some(bbox) = tower_bbox else {
                return Err(PostprocError::Calibration {
                    message: format!(
                        "mode={mode_str}：带塔校准块要用的塔框没有传进来（tower_bbox）"
                    ),
                });
            };
            /* 收笔（音乐之后）照普通模型上塔擦嘴：回位 → `;Prepare for next tower` →
             * 阻断回温（降过温时到点已基本到温）→ 擦嘴移动 + 补料。 */
            mid_lines.push("; Calibration Runtime: resume printing".to_string());
            mid_lines.push(crate::postproc::tower::wipe::tower_entry_line(
                ir_data,
                &bbox,
                anchor.prev_z + 3.0,
            )?);
            mid_lines.push(";Prepare for next tower".to_string());
            mid_lines.push(format!(
                "M109 S{:.0}",
                ir_data.toolhead.nozzle_switch_temperature
            ));
            let wipe = crate::postproc::tower::wipe::TowerWipe::build(
                ir_data,
                &bbox,
                anchor.prev_z,
                /* 收笔之后：换笔补料照普通模型发 */
                true,
            )?;
            mid_lines.extend(wipe.into_lines());
        } else {
            mid_lines.extend(midprint_resume_lines(
                ir_data,
                anchor.prev_z,
                anchor.last_xy,
            ));
        }

        let mut new_lines: Vec<String> = Vec::new();
        if is_new_mode {
            new_lines.push("; Calibration Runtime: retract and cool down".to_string());
            if with_tower {
                if let Some(line) = head_retract {
                    new_lines.push("G92 E0".to_string());
                    new_lines.push(line);
                    new_lines.push("G92 E0".to_string());
                }
            } else {
                new_lines.push("G92 E0".to_string());
                new_lines.push(format!("G1 E-{CALIBRATION_RETRACT_MM:.1} F1800"));
                new_lines.push("G92 E0".to_string());
            }
            if do_cool {
                new_lines.push("M104 S30".to_string());
            }
        }
        new_lines.extend(mid_lines);
        /* 全部标 `Generated`；没有 `TailRaise`（收尾抬高行已换成续打行），
         * 也不做文件尾低 Z 清理与 direct 过滤。 */
        out.splice_generated(anchor.index, new_lines);
        return Ok(out);
    }

    /* 插入点：收尾还会退料（没被屏蔽）时，整块挪到退料段**之后**。
     * 退料那一段是「切料 → 挤出 → 回抽」，要热态喷嘴才走得完；而这套校准为了让
     * 喷嘴不滴料会把目标温度压到 30 °C。趁模型刚打完把退料走完，就不用它自己在
     * 收尾里等加热。认不出 `M621 S255` 时退回原位。 */
    let unload_idx = if is_new_mode && !ir_data.prefs.suppress_ams_unload {
        out.lines()
            .iter()
            .position(|l| command_has_s(l, "M621", "255"))
    } else {
        None
    };
    let resume_after_unload = unload_idx.is_some();
    let insert_idx = unload_idx.or_else(|| {
        out.lines()
            .iter()
            .position(|l| l.contains(MARKER_FILAMENT_END) && !l.contains('='))
    });

    let mut block: Vec<String> = Vec::new();
    if is_new_mode {
        if insert_idx.is_some() && resume_after_unload {
            /* 退料段收尾时工具头停在右侧切料位、Z 也还是最后一层的高度：
             * 先抬到校准安全高度，再只归 XY（归 Z 会重新触板），挂笔才够得着。 */
            block.push(format!(
                "G1 Z{} F1200",
                format_z(calibration_safe_z(ir_data))
            ));
            block.push("G28 X Y".to_string());
        }
        block.push("; Calibration Runtime: retract and cool down".to_string());
        block.push("G92 E0".to_string());
        block.push(format!("G1 E-{CALIBRATION_RETRACT_MM:.1} F1800"));
        block.push("G92 E0".to_string());
        block.push("M104 S30".to_string());
    }
    block.extend(calibration_lines);

    let at = match insert_idx {
        Some(idx) => idx + 1,
        None => out.len(),
    };
    let inserted = out.splice_generated(at, block.clone());
    register_block_tail_raise(&mut out, inserted.start, &block);

    if is_new_mode {
        out = remove_final_lower_z_tracked(out);
    }

    if is_direct_calibrate {
        out.retain(|line, _| {
            !(crate::gcode::has_e_param(line) && !crate::gcode::virtual_extrude::is_tagged(line))
        });
    }

    Ok(out)
}

/// 校准块里认 `TailRaise`：块尾（卸笔 + 音乐之后）那条 `G1 X100 Y100 Z100`。
pub(crate) fn register_block_tail_raise(out: &mut OutLines, block_start: usize, block: &[String]) {
    if let Some(rel) = block
        .iter()
        .rposition(|l| l.trim() == crate::postproc::disk::calibration::TAIL_RAISE_LINE)
    {
        out.register_tail_raise(
            block_start + rel,
            crate::postproc::disk::calibration::TAIL_RAISE_Z,
        );
    }
}

/// 尾部低 Z 清理（保留来源）：以**最后一条 `TailRaise`** 为锚，只处理它之后的行；
/// 阈值取锚点高度，规则与旧 `filter_lower_z_tail` 一致（`; lower z a little` 危险区、
/// 带 XY 的降 Z 剥 Z、纯 Z 降丢弃）。单块/多块、屏蔽/保留退料共用这一套作用域，
/// 不再把第一块校准的收尾抬高当锚误删后面块入口的 Z。
pub(crate) fn remove_final_lower_z_tracked(out: OutLines) -> OutLines {
    use crate::gcode::postprocess::{extract_code_part, parse_g_code, remove_param_from_line};
    use crate::pipeline::origin::LineMeta;

    let (lines, meta) = out.into_parts();
    let Some(anchor_idx) = meta
        .iter()
        .rposition(|m| matches!(m, LineMeta::TailRaise { .. }))
    else {
        return OutLines::from_parts(lines, meta);
    };
    let threshold = match meta[anchor_idx] {
        LineMeta::TailRaise { z } => z,
        _ => return OutLines::from_parts(lines, meta),
    };
    let mut kept_lines: Vec<String> = Vec::with_capacity(lines.len());
    let mut kept_meta = Vec::with_capacity(meta.len());
    kept_lines.extend_from_slice(&lines[..=anchor_idx]);
    kept_meta.extend_from_slice(&meta[..=anchor_idx]);
    let mut in_danger_zone = false;
    for idx in anchor_idx + 1..lines.len() {
        let line = &lines[idx];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            kept_lines.push(line.clone());
            kept_meta.push(meta[idx]);
            continue;
        }
        if trimmed.starts_with(';') {
            if trimmed.contains("; lower z a little") {
                in_danger_zone = true;
            }
            kept_lines.push(line.clone());
            kept_meta.push(meta[idx]);
            continue;
        }
        let (code, params) = parse_g_code(line);
        if !crate::gcode::postprocess::is_motion_command(&code) {
            kept_lines.push(line.clone());
            kept_meta.push(meta[idx]);
            continue;
        }
        let z_val = params.get("Z").copied();
        let has_z = z_val.is_some();
        let has_xy = params.contains_key("X")
            || params.contains_key("Y")
            || params.contains_key("I")
            || params.contains_key("J");
        let should_filter = in_danger_zone || (has_z && z_val.is_some_and(|z| z < threshold));
        if should_filter && has_z {
            let z = z_val.unwrap();
            if z >= threshold {
                kept_lines.push(line.clone());
                kept_meta.push(meta[idx]);
                continue;
            }
            if has_xy {
                let stripped = remove_param_from_line(line, "Z");
                if extract_code_part(&stripped).trim().is_empty() {
                    continue;
                }
                kept_lines.push(stripped);
                kept_meta.push(meta[idx]);
                continue;
            }
            continue;
        }
        kept_lines.push(line.clone());
        kept_meta.push(meta[idx]);
    }
    OutLines::from_parts(kept_lines, kept_meta)
}

/// 打印中途插校准块的锚点（`insertBeforeZ` 档用）。
struct MidprintAnchor {
    /// 插入下标：指向首个 `Z_HEIGHT > limit` 的层那一行 `; CHANGE_LAYER`。
    index: usize,
    /// 上一个已完成层的层高（喷头停在的 Z，恢复时降回这里）。
    prev_z: f64,
    /// 插入点前最后一次 G1 X/Y 的坐标（续打时回到这里，原层的 wipe 从它附近起步）。
    last_xy: Option<(f64, f64)>,
}

/// 在 `lines` 里找首个 `; Z_HEIGHT: z`（z > `limit + 1e-9`）的层边界（`; CHANGE_LAYER` 那行）。
///
/// 同时带上「上一层 Z」（之前最近的 `; Z_HEIGHT:`）与「插入点前最后 X/Y」：续打恢复行要用。
fn find_midprint_anchor(lines: &[String], limit: f64) -> Option<MidprintAnchor> {
    let mut prev_z: Option<f64> = None;
    let mut last_xy: Option<(f64, f64)> = None;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(z) = is_z_height_line(trimmed) {
            prev_z = Some(z);
            continue;
        }
        if match_slicer_comment(trimmed, "CHANGE_LAYER") {
            /* 层高紧跟在 CHANGE_LAYER 后面（`; Z_HEIGHT: …`）；隔得远就不算这一层的。 */
            let next = (i + 1).min(lines.len());
            let end = (i + 8).min(lines.len());
            if let Some(z) = lines[next..end]
                .iter()
                .find_map(|l| is_z_height_line(l.trim()))
                && z > limit + 1e-9
            {
                return Some(MidprintAnchor {
                    index: i,
                    prev_z: prev_z.unwrap_or(0.0),
                    last_xy,
                });
            }
        }
        if line.starts_with("G1 ") {
            let x = extract_coord(line.as_bytes(), b'X');
            let y = extract_coord(line.as_bytes(), b'Y');
            if let (Some(x), Some(y)) = (x, y) {
                last_xy = Some((x, y));
            }
        }
    }
    None
}

/// V6 粗略校准板「仅粗略 XY 校准（不测 Z）」的按层高截断：
/// 保留到 `limit_z`（0.6mm，第 3 层完成）为止的模型行，删掉其后所有层
/// （样板第 4~6 层的支撑面与齿），再无缝接上切片器原有的结束段
/// （`; MACHINE_END_GCODE_START` / `; filament end gcode` 起），交给正常结束钩子收尾。
///
/// 判据只用层高语义（首个 `; Z_HEIGHT: > limit_z` 的 `; CHANGE_LAYER`），
/// 不绑定 17385 这类行号；切不出边界时返回 `None`（调用方报错，绝不静默打完整模型）。
/// V6 板本体厚度（3 层 × 0.2mm）：仅粗略 XY 校准时打到这里即停。
pub(crate) const V6_ROUGH_XY_ONLY_Z: f64 = 0.6;

pub(crate) fn truncate_v6_rough_after_z(content: &[String], limit_z: f64) -> Option<Vec<String>> {
    let cut_from = find_midprint_anchor(content, limit_z)?.index;
    let end_from = content
        .iter()
        .position(|l| {
            let t = l.trim();
            t.contains("MACHINE_END_GCODE_START")
                || (t.contains(MARKER_FILAMENT_END) && !t.contains('='))
        })
        .filter(|idx| *idx > cut_from)?;
    let mut out = Vec::with_capacity(cut_from + (content.len() - end_from));
    out.extend_from_slice(&content[..cut_from]);
    out.extend_from_slice(&content[end_from..]);
    Some(out)
}

/// 估算校准块每一行执行完时累计花了多少秒（只看走位与 `G4 P<毫秒>` 停留）：
/// 音乐（`M1006`）、回抽 / 补料等纯 E 行、温控 / 注释都不计 —— 判「值不值得降温」
/// 看的是笔真正在走的时间，不是整块墙钟。
fn calibration_line_times(lines: &[String], initial_feed_mm_per_min: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::with_capacity(lines.len());
    let mut total = 0.0_f64;
    let mut f = initial_feed_mm_per_min;
    let mut x: Option<f64> = None;
    let mut y: Option<f64> = None;
    let mut z: Option<f64> = None;
    for line in lines {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with(';') {
            let code = trimmed.split(';').next().unwrap_or("").trim();
            let mut tokens = code.split_whitespace();
            if let Some(cmd) = tokens.next() {
                let cmd = cmd.to_ascii_uppercase();
                if cmd == "G4" {
                    for t in tokens {
                        let v = t.strip_prefix('P').or_else(|| t.strip_prefix('p'));
                        if let Some(ms) = v.and_then(|v| v.parse::<f64>().ok()) {
                            total += ms / 1000.0;
                        }
                    }
                } else if cmd == "G0" || cmd == "G1" {
                    let (mut nx, mut ny, mut nz) = (x, y, z);
                    for t in tokens {
                        let mut chars = t.chars();
                        let Some(axis) = chars.next().map(|c| c.to_ascii_uppercase()) else {
                            continue;
                        };
                        let Ok(val) = chars.as_str().parse::<f64>() else {
                            continue;
                        };
                        match axis {
                            'X' => nx = Some(val),
                            'Y' => ny = Some(val),
                            'Z' => nz = Some(val),
                            'F' if val > 0.0 => f = val,
                            _ => {}
                        }
                    }
                    let d_xy = match (x, y, nx, ny) {
                        (Some(x0), Some(y0), Some(x1), Some(y1)) => {
                            ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt()
                        }
                        _ => 0.0,
                    };
                    let d_z = match (z, nz) {
                        (Some(z0), Some(z1)) => (z1 - z0).abs(),
                        _ => 0.0,
                    };
                    let dist = (d_xy * d_xy + d_z * d_z).sqrt();
                    if f > 0.0 {
                        total += dist / (f / 60.0);
                    }
                    x = nx;
                    y = ny;
                    z = nz;
                }
            }
        }
        out.push(total);
    }
    out
}

/// 提前回温的插行下标：累计时长第一次达到 `target_secs` 的那一行之后。
fn preheat_insert_index(cum: &[f64], target_secs: f64, line_count: usize) -> usize {
    match cum.iter().position(|&t| t >= target_secs) {
        Some(i) => (i + 1).min(line_count),
        None => line_count,
    }
}

/// 校准块里 `;Mounting Toolhead` … `;Toolhead Mounted` 两行标记的下标。
fn mount_section(lines: &[String]) -> Option<(usize, usize)> {
    let start = lines
        .iter()
        .position(|l| l.trim() == ";Mounting Toolhead")?;
    let rel = lines[start + 1..]
        .iter()
        .position(|l| l.trim() == ";Toolhead Mounted")?;
    Some((start, start + 1 + rel))
}

/// 挂载块里的「带 X 的 G1 移动」行：`wait` 档回抽插在它后面（同 `mount_toolhead` 的口径）。
fn is_x_move_line(line: &str) -> bool {
    let code = line.split(';').next().unwrap_or("").trim();
    code.starts_with("G1") && code.contains('X')
}

/// 带塔校准件（`safety.calibration_tower`）的切笔回抽：数值 / 速度 / 位置全照普通模型
/// 那套设置（`MKP_retract` / `MKP_retract_speed` / `MKP_retract_at`）。
/// 返回 `(块头那笔, mid_lines 里插的行)`；`MKP_retract == 0` 或挂载模板自带回抽时不发。
fn tower_retract_plan(
    ir_data: &Ir,
    mid_lines: &[String],
) -> (Option<String>, Option<(usize, String)>) {
    use crate::postproc::pass1::{RetractAt, retract_at, swap_retract};
    let Some(r) = swap_retract(ir_data) else {
        return (None, None);
    };
    let line = r.line();
    match retract_at(ir_data) {
        RetractAt::Model => (Some(line), None),
        RetractAt::Wait => {
            let at = mount_section(mid_lines)
                .and_then(|(start, end)| (start + 1..end).find(|&i| is_x_move_line(&mid_lines[i])));
            match at {
                Some(i) => (None, Some((i + 1, line))),
                None => (Some(line), None),
            }
        }
        RetractAt::AfterDock => match mount_section(mid_lines) {
            Some((_, end)) => (None, Some((end, line))),
            None => (Some(line), None),
        },
    }
}

/// 打印中途插完校准、收笔之后的续打恢复行：
/// 回插入点前的 X/Y（仍在安全 Z 上）→ 复温等喷嘴回到打印温度 → 补回进给（块头回抽过 2mm）
/// → 降到上一个已完成层的 Z；随后原层的 `; CHANGE_LAYER` 起照原样继续。
fn midprint_resume_lines(ir_data: &Ir, prev_z: f64, last_xy: Option<(f64, f64)>) -> Vec<String> {
    let mut out: Vec<String> = vec!["; Calibration Runtime: resume printing".to_string()];
    if let Some((x, y)) = last_xy {
        out.push(format!(
            "G1 F{}",
            format_speed(ir_data.machine.travel_speed * crate::postproc::offset::MM_PER_MINUTE)
        ));
        out.push(format!("G1 X{} Y{}", format_float(x), format_float(y)));
    }
    out.push(format!(
        "M109 S{:.0}",
        ir_data.toolhead.nozzle_switch_temperature
    ));
    out.push(format!("G1 E{CALIBRATION_RETRACT_MM:.1} F1800"));
    out.push(format!("G1 Z{} F1200", format_z(prev_z)));
    out
}

/// 一盘里要跑的一块校准。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalibrationTarget {
    pub mode: Mode,
    /// **这一块自己的**包围盒：形变检测与图案落点都按它算。
    /// 传整盘的合并盒子会让两块都报 `E_CAL_MISMATCH_002`。
    pub bbox: Option<BBox>,
    pub centroid: CentroidResult,
}

/// 一次插多块校准，顺序**就是 `targets` 的顺序**（调用方已按 Z → XY 排好）。
///
/// 单块时与 [`insert_calibration_gcode_with_receipt`] 逐字节等价；多块时：
/// - 第一块仍带「退料后抬 Z + 归零」那段，后面的块直接接在上一块之后；
/// - `remove_final_lower_z` 这类全局后处理只做一次；
/// - 每块用自己的包围盒。
///
/// `direct_calibrate`（去掉打印件只留校准）对多块没有意义 —— 两块本来就都是校准模型，
/// 这一支按普通路径走，不做模型路径过滤。
pub fn insert_calibration_blocks(
    content: Vec<String>,
    targets: &[CalibrationTarget],
    ir_data: &mut Ir,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
) -> Result<(Vec<String>, Vec<CalibrationReceipt>), PostprocError> {
    insert_calibration_blocks_tracked(
        OutLines::from_slicer(content),
        targets,
        ir_data,
        z_dwell_sec,
        xy_dwell_sec,
        None,
    )
    .map(|(out, receipts)| (out.into_lines(), receipts))
}

/// 带来源的 [`insert_calibration_blocks`]：每块标 `Generated`，末块收尾抬高登记
/// `TailRaise`，并统一按「末块抬高之后」的作用域清尾部低 Z（多块不再跳过清理）。
pub(crate) fn insert_calibration_blocks_tracked(
    input: OutLines,
    targets: &[CalibrationTarget],
    ir_data: &mut Ir,
    z_dwell_sec: i64,
    xy_dwell_sec: i64,
    tower_bbox: Option<crate::postproc::tower::TowerBBox>,
) -> Result<(OutLines, Vec<CalibrationReceipt>), PostprocError> {
    if targets.is_empty() {
        return Ok((input, Vec::new()));
    }
    if targets.len() == 1 {
        let mut receipt = CalibrationReceipt::default();
        let out = insert_calibration_gcode_with_receipt_tracked(
            input,
            targets[0].mode,
            ir_data,
            targets[0].bbox,
            targets[0].centroid,
            z_dwell_sec,
            xy_dwell_sec,
            Some(&mut receipt),
            tower_bbox,
        )?;
        return Ok((out, vec![receipt]));
    }
    /* 多块盘只有文件尾插（中途插入的 EASE 盘都是单块）；塔框参数只给单块中途插用。 */
    let _ = tower_bbox;

    crate::ir::fill_defaults(ir_data);
    let machine_type_str = ir_data.machine.machine_type.clone();

    let is_direct_calibrate =
        ir_data.safety.calibration_execution_mode == CALIBRATION_EXEC_DIRECT_CALIBRATE;

    let content = input.into_lines();
    let output = if is_direct_calibrate {
        let preserve =
            machine_type_str == "P1S" || machine_type_str == "A1" || machine_type_str == "A1_MINI";
        let filtered = filter_model_motion_paths(&content, preserve);
        let loaded = if ir_data.prefs.direct_skip_load {
            drop_load_filament(&filtered)
        } else {
            filtered
        };
        minimize_startup_gcode(
            loaded,
            &machine_type_str,
            ir_data.prefs.direct_skip_bed_leveling,
        )
    } else if ir_data.prefs.skip_vibration_calibration {
        remove_vibration_detection_from_mech_mode(&content)
    } else {
        content
    };
    let mut out = OutLines::from_slicer(output);

    /* 锚点只算一次：第一块插在退料段之后（或 `; filament end gcode` 之后），
     * 后面的块接着上一块的尾巴插 —— 不能都用同一个锚点，那样顺序会反过来。 */
    let unload_idx = out
        .lines()
        .iter()
        .position(|l| command_has_s(l, "M621", "255"));
    let resume_after_unload = unload_idx.is_some();
    let mut cursor = unload_idx
        .or_else(|| {
            out.lines()
                .iter()
                .position(|l| l.contains(MARKER_FILAMENT_END) && !l.contains('='))
        })
        .map(|i| i + 1)
        .unwrap_or(out.len());

    let last = targets.len() - 1;
    let mut receipts = Vec::with_capacity(targets.len());

    for (i, target) in targets.iter().enumerate() {
        let mode_str = mode_to_calibration_string(target.mode);
        let mut receipt = CalibrationReceipt::default();
        /* 装饰只给最外层：第一块落笔 + 开始音乐，最后一块收笔 + 结束音乐 + 抬到 Z100。
         * 中间的块两头都关掉 —— 笔一直挂着，Z 只回到各自的校准安全高度。 */
        let ornaments = crate::postproc::disk::BlockOrnaments {
            head: i == 0,
            tail: i == last,
        };
        let generated = generate_calibration_gcode_with_centroid_rec(
            mode_str,
            &machine_type_str,
            ir_data,
            target.bbox.as_ref(),
            target.centroid,
            z_dwell_sec,
            xy_dwell_sec,
            ornaments,
            Some(&mut receipt),
        )
        .map_err(|e| match e {
            PostprocError::CalibrationMismatch { .. } => e,
            other => PostprocError::Calibration {
                message: format!("mode={mode_str}：{other}"),
            },
        })?
        .ok_or_else(|| PostprocError::Calibration {
            message: format!("无输出，mode={mode_str}"),
        })?;

        let mut block: Vec<String> = Vec::new();
        /* 退料段收尾时工具头停在切料位、Z 还是最后一层的高度 —— 只有**第一块**需要
         * 先抬到校准安全高度再只归 XY；后面的块接在上一块之后，位置已经对了。 */
        if i == 0 && resume_after_unload {
            block.push(format!(
                "G1 Z{} F1200",
                format_z(calibration_safe_z(ir_data))
            ));
            block.push("G28 X Y".to_string());
        }
        /* 「从收尾状态重开一次校准」：回抽 + 降温。只给第一块 —— 第二块接着跑时
         * 笔还挂在工具头上、喷嘴已经在 30 °C，再做一遍纯属多余。 */
        if i == 0 {
            block.push("; Calibration Runtime: retract and cool down".to_string());
            block.push("G92 E0".to_string());
            block.push(format!("G1 E-{CALIBRATION_RETRACT_MM:.1} F1800"));
            block.push("G92 E0".to_string());
            block.push("M104 S30".to_string());
        }
        block.extend(generated);

        let at = cursor.min(out.len());
        let inserted = out.splice_generated(at, block.clone());
        register_block_tail_raise(&mut out, inserted.start, &block);
        cursor = inserted.end;
        receipts.push(receipt);
    }

    /* 作用域清理：只从**最后一块的收尾抬高（Z100）**往后清，第一块收尾的抬高
     * 不会再把第二块入口的 `G1 Z<safe>` 当“最终降 Z”删掉。 */
    out = remove_final_lower_z_tracked(out);

    if is_direct_calibrate {
        out.retain(|line, _| {
            !(crate::gcode::has_e_param(line) && !crate::gcode::virtual_extrude::is_tagged(line))
        });
    }
    Ok((out, receipts))
}

/// 删掉「从 AMS 装料」那一段（`M620 S<n>A` 起、`M621 S<n>A` 止）。
///
/// 只给**直接校准**用：那一趟不打模型，校准动作全程不出料（块里先 `M104 S30`，
/// 后面只有挂笔与探针/视觉），而装料段要加热到 250、挤 100 mm、再擦嘴降温 ——
/// 纯等一两分钟。
///
/// 起止任一认不出来就原样返回：只删半边会把起始段改坏。
pub fn drop_load_filament(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut skipping = false;
    for line in lines {
        if !skipping && is_load_filament_start(line) {
            skipping = true;
            continue;
        }
        if skipping {
            if is_load_filament_end(line) {
                skipping = false;
            }
            continue;
        }
        out.push(line.clone());
    }
    /* 没闭合 ⇒ 判据认错了（只找到起点没有终点），整段回滚，别把后半份文件吃掉。 */
    if skipping {
        return lines.to_vec();
    }
    out
}

/// 装料起点：`M620 S0A` / `M620 S1A`（带 `A` 后缀 = 装载；`M620 S255` 是退料）。
fn is_load_filament_start(line: &str) -> bool {
    load_filament_command(line, "M620")
}

/// 装料终点：`M621 S0A`。
fn is_load_filament_end(line: &str) -> bool {
    load_filament_command(line, "M621")
}

fn load_filament_command(line: &str, command: &str) -> bool {
    let code = code_before_comment(line.trim()).to_ascii_uppercase();
    let mut fields = code.split_whitespace();
    if !fields.next().is_some_and(|c| c == command) {
        return false;
    }
    fields
        .next()
        .is_some_and(|arg| arg.starts_with('S') && arg.ends_with('A'))
}

// ---- filterModelMotionPaths（helpers.go:526） ----

/// 删除模型区域的移动命令（direct_calibrate 模式），保留涂胶/活化/擦拭/收尾段。
pub fn filter_model_motion_paths(
    content: &[String],
    preserve_nozzle_load_line: bool,
) -> Vec<String> {
    let mut filtered: Vec<String> = Vec::with_capacity(content.len());
    let mut in_glue_region = false;
    let mut in_gluepen_region = false;
    let mut in_wipe_region = false;
    let mut in_model_region = false;
    let mut in_end_region = false;
    let mut in_nozzle_load_region = false;
    let mut in_config_block = false;
    let mut in_skippable_region = false;
    let mut found_first_non_custom_feature = false;

    for line in content {
        let trimmed = line.trim();

        if trimmed.contains("; CONFIG_BLOCK_START") {
            in_config_block = true;
            filtered.push(line.clone());
            continue;
        }
        if trimmed.contains("; CONFIG_BLOCK_END") {
            in_config_block = false;
            filtered.push(line.clone());
            continue;
        }
        if in_config_block {
            filtered.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== nozzle load line") {
            in_nozzle_load_region = true;
            if preserve_nozzle_load_line {
                filtered.push(line.clone());
            }
            continue;
        }

        if in_nozzle_load_region {
            if trimmed.starts_with(";=====") {
                in_nozzle_load_region = false;
            } else {
                if preserve_nozzle_load_line {
                    let (processed_line, keep) = should_preserve_nozzle_load_line_line(line);
                    if keep {
                        filtered.push(processed_line);
                    }
                }
                continue;
            }
        }

        if trimmed.contains(MARKER_PREPARE_NEXT_TOWER) {
            in_glue_region = true;
        }
        if trimmed.contains(";Glueing Started") {
            in_glue_region = true;
        }
        if trimmed.contains(MARKER_GLUE_FINISHED) {
            in_glue_region = false;
        }
        if trimmed.contains(";Gluepen Revitalization Start") {
            in_gluepen_region = true;
        }
        if trimmed.contains(";Gluepen Revitalization End") {
            in_gluepen_region = false;
        }
        if trimmed.contains(MARKER_WIPE_START) {
            in_wipe_region = true;
        }
        if trimmed.contains(MARKER_WIPE_END) {
            in_wipe_region = false;
        }
        if trimmed.contains(MARKER_FILAMENT_END) && !trimmed.contains('=') {
            in_end_region = true;
        }

        if !in_glue_region
            && !in_gluepen_region
            && !in_wipe_region
            && !in_end_region
            && !in_model_region
            && !found_first_non_custom_feature
            && has_slicer_comment_prefix(trimmed, "FEATURE:")
            && !trimmed.starts_with("; FEATURE: Custom")
        {
            found_first_non_custom_feature = true;
            in_model_region = true;
        }

        if in_model_region
            && has_slicer_comment_prefix(trimmed, "FEATURE:")
            && trimmed.starts_with("; FEATURE: Custom")
        {
            in_model_region = false;
        }

        /* `; CUSTOM_GCODE` 也是模型区的起点 —— 两个理由是同一件事的两半：
         *   1) Bambu 把它发在**对象几何之前**（每个对象一段自己的 custom gcode），
         *      所以从这里到下一个 `; FEATURE: Custom` 之间就是那个对象的全部内容；
         *   2) 本仓实拍的 ZOffset 校准件里，这一段只剩对象起点空驶
         *      （`G1 X127.693 Y124.368 F42000` → `G1 Z.4` → `G1 Z.2`）：模型路径被删光之后，
         *      它变成「跑到板子正中、把喷嘴压到 0.2」的一次空点。用户 2026-10-20 报的
         *      「切换前后在中间点点点、Z 太低刮板」就是它。
         * 只进不出：出口仍然是上面那条 `; FEATURE: Custom`。 */
        if has_slicer_comment_prefix(trimmed, "CUSTOM_GCODE") {
            in_model_region = true;
        }

        if in_glue_region || in_gluepen_region || in_wipe_region || in_end_region {
            filtered.push(line.clone());
            continue;
        }

        if in_model_region {
            if has_slicer_comment_prefix(trimmed, "SKIPPABLE_START") {
                in_skippable_region = true;
            }
            if has_slicer_comment_prefix(trimmed, "SKIPPABLE_END") {
                in_skippable_region = false;
            }
            if !in_skippable_region {
                if is_model_skeleton_line(trimmed) {
                    continue;
                }
                if is_speed_only_line(trimmed) {
                    continue;
                }
                if is_model_motion_line(line) {
                    continue;
                }
            }
        }

        filtered.push(line.clone());
    }
    filtered
}

// ---- removeVibrationDetectionFromMechMode（helpers.go:645） ----

pub fn remove_vibration_detection_from_mech_mode(lines: &[String]) -> Vec<String> {
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_mech_mode = false;
    /* 振动测量用的定位移动：`M970`/`M974` 被删之后，这些 `G0`/`G1` 就只剩「跑到中间空等」
     * （用户 2026-10-20 在 A1 mini 的预览里看到的那几条居中路径）。
     * 判据用「第一次 G28 之后」：`G0 X25 Y175 ; find a soft place to home` 与 `G28 Z` 本身
     * 是**给 Z 归零找一块软地**，必须留；`G28 Z` 之后的一切移动都只是给测量摆位。 */
    let mut after_home = false;

    for line in lines {
        let trimmed = line.trim();

        if trimmed.contains(";===== mech mode fast check") {
            in_mech_mode = true;
            after_home = false;
            result.push(line.clone());
            continue;
        }

        if in_mech_mode
            && (trimmed.starts_with(";=====") || trimmed.contains("; MACHINE_START_GCODE_END"))
        {
            in_mech_mode = false;
        }

        if in_mech_mode {
            let code_part = code_before_comment(trimmed);
            if !code_part.is_empty() {
                let mut fields = code_part.split_whitespace();
                if let Some(cmd) = fields.next() {
                    let cmd = cmd.to_uppercase();
                    if cmd.starts_with("M970") || cmd == "M974" {
                        continue;
                    }
                    if cmd.starts_with("G28") {
                        after_home = true;
                    } else if after_home
                        && matches!(
                            cmd.as_str(),
                            "G0" | "G1" | "G00" | "G01" | "G2" | "G3" | "G02" | "G03"
                        )
                    {
                        continue;
                    }
                }
            }
        }

        result.push(line.clone());
    }
    result
}

// ---- 启动段最小化（helpers.go:684-1000） ----

pub fn minimize_startup_gcode(
    lines: Vec<String>,
    machine_type: &str,
    skip_bed_leveling: bool,
) -> Vec<String> {
    match machine_type {
        "P1S" => minimize_startup_gcode_p1(lines, skip_bed_leveling),
        "A1" | "A1_MINI" => minimize_startup_gcode_a1(lines, skip_bed_leveling),
        "X1C" => minimize_startup_gcode_p1(lines, skip_bed_leveling), // X1 复用 P1（helpers.go:991）
        _ => lines,
    }
}

fn minimize_startup_gcode_p1(lines: Vec<String>, skip_bed_leveling: bool) -> Vec<String> {
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_startup_region = false;
    let mut in_prepare_region = false;
    let mut in_wipe_region = false;
    let mut in_bed_leveling_region = false;
    let mut in_home_after_wipe_region = false;
    let mut in_post_home_region = false;
    let mut in_config_block = false;

    for line in lines {
        let trimmed = line.trim();

        if trimmed.contains("; CONFIG_BLOCK_START") {
            in_config_block = true;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains("; CONFIG_BLOCK_END") {
            in_config_block = false;
            result.push(line.clone());
            continue;
        }
        if in_config_block {
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== machine:") {
            in_startup_region = true;
            result.push(line.clone());
            continue;
        }

        if trimmed.contains("; MACHINE_START_GCODE_END") {
            in_startup_region = false;
            in_prepare_region = false;
            in_wipe_region = false;
            in_bed_leveling_region = false;
            in_home_after_wipe_region = false;
            result.push(line.clone());
            continue;
        }

        if !in_startup_region {
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== prepare print temperature and material ==========") {
            in_prepare_region = true;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains(";===== prepare print temperature and material end =====") {
            in_prepare_region = false;
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== wipe nozzle =====") {
            in_wipe_region = true;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains(";===== wipe nozzle end ====") {
            in_wipe_region = false;
            result.push(line.clone());
            result.push("M104 S1".to_string());
            continue;
        }

        if in_wipe_region {
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== bed leveling =====") {
            in_bed_leveling_region = true;
            continue;
        }
        if trimmed.contains(";===== bed leveling end =====") {
            in_bed_leveling_region = false;
            continue;
        }
        if in_bed_leveling_region {
            if skip_bed_leveling {
                continue;
            }
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== home after wipe mouth =====")
            || trimmed.contains(";===== home after wipe mouth=====")
        {
            in_home_after_wipe_region = true;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains(";===== home after wipe mouth end =====")
            || trimmed.contains(";===== home after wipe mouth end=====")
        {
            in_home_after_wipe_region = false;
            in_post_home_region = true;
            result.push(line.clone());
            continue;
        }

        if in_post_home_region {
            /* P1 的擦嘴后这一段在**直接校准**下同样没有意义，而且比 A1 更"空"：
             *   `M106 P2 S100`                 开大风扇（只是给工具头降温）
             *   `M104 S245`                    提前升到打印温度 —— 我们根本不打印
             *   `G1 X128 Y128 Z10` ×2          mech mode 自检的两次空跑
             *   `G28 X ; re-home XY`           自检之后的重回零
             * 一直到 `;===== nozzle load line` 才是后面真正要处理的段（清洗线已经被
             * 启动段最小化削成 `M104 S30`）。这一段整块跳过，别让机器白热、白跑。 */
            /* 出口给三个标记：X1C 走的是同一条 P1 分支，但它的
             * `preserve_nozzle_load_line` 是 false（见 `insert_calibration_gcode_with_receipt`
             * 里那一串机型判断），清洗线那一段连**标记本身**都会被更早删掉 ——
             * 只认一个标记的话，跳过区会一路吃到 `MACHINE_START_GCODE_END`。 */
            let boundary = trimmed.contains(";===== nozzle load line")
                || trimmed.contains("turn off light and wait extrude temperature")
                || trimmed.contains("; MACHINE_START_GCODE_END");
            if !boundary {
                continue;
            }
            in_post_home_region = false;
        }
        if in_home_after_wipe_region {
            if is_judge_flag_line(trimmed) || is_m622_line(trimmed) || is_m623_line(trimmed) {
                continue;
            }
            result.push(line.clone());
            continue;
        }

        if let Some(processed) = minimize_startup_line(&line, trimmed, in_prepare_region) {
            result.push(processed);
        }
    }

    let result = remove_judge_flag_blocks(result, &["extrude_cali_flag"]);
    remove_vibration_detection_from_mech_mode(&result)
}

fn minimize_startup_gcode_a1(lines: Vec<String>, skip_bed_leveling: bool) -> Vec<String> {
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_startup_region = false;
    let mut in_prepare_region = false;
    let mut in_wipe_region = false;
    let mut in_bed_leveling_region = false;
    let mut in_home_after_wipe_region = false;
    let mut in_post_home_region = false;
    let mut in_extrude_cali_region = false;
    let mut in_config_block = false;

    for line in lines {
        let trimmed = line.trim();

        if trimmed.contains("; CONFIG_BLOCK_START") {
            in_config_block = true;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains("; CONFIG_BLOCK_END") {
            in_config_block = false;
            result.push(line.clone());
            continue;
        }
        if in_config_block {
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== machine:") {
            let lower = trimmed.to_lowercase();
            if lower.contains("a1") {
                in_startup_region = true;
                result.push(line.clone());
                continue;
            }
        }

        if trimmed.contains("; MACHINE_START_GCODE_END") {
            in_startup_region = false;
            in_prepare_region = false;
            in_wipe_region = false;
            in_bed_leveling_region = false;
            in_home_after_wipe_region = false;
            in_extrude_cali_region = false;
            result.push(line.clone());
            continue;
        }

        if !in_startup_region {
            result.push(line.clone());
            continue;
        }

        if in_extrude_cali_region {
            if trimmed.starts_with(";=====")
                && !trimmed.contains("extrude cali test")
                && !trimmed.contains("nozzle load line")
            {
                in_extrude_cali_region = false;
            } else {
                let (processed_line, keep) = should_preserve_nozzle_load_line_line(&line);
                if keep {
                    result.push(processed_line);
                }
                continue;
            }
        }

        if trimmed.contains(";===== prepare print temperature and material end") {
            in_prepare_region = false;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains(";===== prepare print temperature and material") {
            in_prepare_region = true;
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== wipe nozzle end") {
            in_wipe_region = false;
            result.push(line.clone());
            result.push("M104 S1".to_string());
            continue;
        }
        if trimmed.contains(";===== wipe nozzle") {
            in_wipe_region = true;
            result.push(line.clone());
            continue;
        }

        if in_wipe_region {
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== bed leveling end") {
            in_bed_leveling_region = false;
            continue;
        }
        if trimmed.contains(";===== bed leveling") {
            in_bed_leveling_region = true;
            continue;
        }
        if in_bed_leveling_region {
            if skip_bed_leveling {
                continue;
            }
            result.push(line.clone());
            continue;
        }

        if trimmed.contains(";===== home after wipe mouth end") {
            in_home_after_wipe_region = false;
            in_post_home_region = true;
            result.push(line.clone());
            continue;
        }
        if trimmed.contains(";===== home after wipe mouth") {
            in_home_after_wipe_region = true;
            result.push(line.clone());
            continue;
        }
        if in_home_after_wipe_region {
            if is_judge_flag_line(trimmed) || is_m622_line(trimmed) || is_m623_line(trimmed) {
                continue;
            }
            result.push(line.clone());
            /* `G28` 之后紧跟的那条 `G1 X108 Y-0.5 F30000` 是**在 Z0 上平移**：
             * 归零把 Z 压到 0（喷嘴贴板），这一段横穿板面 → 真机上直接刮过去
             * （用户 2026-10-20 的录像与预览逐帧对上）。先抬 Z 再让它走。 */
            if is_g28_command(trimmed) {
                result.push(HOME_AFTER_G28_LIFT.to_string());
            }
            continue;
        }

        if in_post_home_region {
            /* 直接校准**不打印模型**，归零之后这一整段就没有意义：
             *   `G1 X108.000 Y-0.500 F30000`  去板前沿的「清洗线入口」
             *   `G1 Z0.300 F1200`             落到首层高度
             *   `M400` / `G2814 Z0.32`        等运动 + Z 微调
             *   `M104 S245 ; prepare to print` 升到打印温度
             * 原厂是靠紧接着的 nozzle load line 吐料把喷嘴清干净的，而那一整段在模板里
             * 本来就是注释掉的（用户 2026-10-20 确认：直接校准不需要吐料/升温）。
             * 于是这些行只剩下「跑到板前沿再干等」的作用，一并删掉。
             * 交界处交给下面的 nozzle load line / extrude cali test 分支继续处理。 */
            if !(trimmed.contains(";===== nozzle load line")
                || trimmed.contains(";===== extrude cali test"))
            {
                continue;
            }
            in_post_home_region = false;
        }

        if trimmed.contains(";===== extrude cali test")
            || trimmed.contains(";===== nozzle load line")
        {
            in_extrude_cali_region = true;
            result.push(line.clone());
            continue;
        }

        if let Some(processed) = minimize_startup_line(&line, trimmed, in_prepare_region) {
            result.push(processed);
        }
    }

    let result = remove_judge_flag_blocks(result, &["extrude_cali_flag"]);
    remove_vibration_detection_from_mech_mode(&result)
}

fn minimize_startup_line(line: &str, trimmed: &str, in_prepare_region: bool) -> Option<String> {
    if is_m140_command(trimmed) {
        return Some(replace_m140_temp(line, 1));
    }
    if is_m190_command(trimmed) {
        return None;
    }
    if in_prepare_region
        && (is_m104_or_m109_with_high_temp(trimmed) || is_pure_e_extrusion(trimmed))
    {
        return None;
    }
    Some(line.to_string())
}

// ---- 小工具（helpers.go:996-1177 + 317-524） ----

fn code_before_comment(trimmed: &str) -> &str {
    match trimmed.find(';') {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    }
}

fn is_judge_flag_line(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    let mut fields = code_part.split_whitespace();
    let Some(cmd) = fields.next() else {
        return false;
    };
    match fields.next() {
        Some(second) => {
            cmd.eq_ignore_ascii_case("M1002") && second.eq_ignore_ascii_case("judge_flag")
        }
        None => false,
    }
}

fn is_m622_line(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    code_part
        .split_whitespace()
        .next()
        .is_some_and(|c| c.eq_ignore_ascii_case("M622"))
}

fn is_m623_line(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    code_part
        .split_whitespace()
        .next()
        .is_some_and(|c| c.eq_ignore_ascii_case("M623"))
}

fn extract_judge_flag_name(trimmed: &str) -> &str {
    let code_part = code_before_comment(trimmed);
    let mut fields = code_part.split_whitespace();
    fields.next();
    fields.next();
    fields.next().unwrap_or("")
}

fn remove_judge_flag_blocks(lines: Vec<String>, flag_names: &[&str]) -> Vec<String> {
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        let trimmed = line.trim();

        if is_judge_flag_line(trimmed) && flag_names.contains(&extract_judge_flag_name(trimmed)) {
            i += 1;
            while i < lines.len() && !is_m622_line(lines[i].trim()) {
                i += 1;
            }
            if i >= lines.len() {
                break;
            }
            i += 1;
            let mut depth = 1;
            while i < lines.len() && depth > 0 {
                let trimmed_inner = lines[i].trim();
                if is_m622_line(trimmed_inner) {
                    depth += 1;
                } else if is_m623_line(trimmed_inner) {
                    depth -= 1;
                }
                i += 1;
            }
            continue;
        }

        result.push(line.clone());
        i += 1;
    }
    result
}

fn is_m140_command(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    code_part
        .split_whitespace()
        .next()
        .is_some_and(|c| c.eq_ignore_ascii_case("M140"))
}

fn is_m190_command(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    code_part
        .split_whitespace()
        .next()
        .is_some_and(|c| c.eq_ignore_ascii_case("M190"))
}

fn is_m104_or_m109_with_high_temp(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    let mut fields = code_part.split_whitespace();
    let Some(cmd) = fields.next() else {
        return false;
    };
    if !cmd.eq_ignore_ascii_case("M104") && !cmd.eq_ignore_ascii_case("M109") {
        return false;
    }
    for f in fields {
        let f_upper = f.to_uppercase();
        if let Some(temp_str) = f_upper.strip_prefix('S') {
            let mut temp: i64 = 0;
            for c in temp_str.chars() {
                if let Some(d) = c.to_digit(10) {
                    temp = temp * 10 + d as i64;
                } else {
                    break;
                }
            }
            if temp > 200 {
                return true;
            }
        }
    }
    false
}

fn is_pure_e_extrusion(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    let mut fields = code_part.split_whitespace();
    let Some(cmd) = fields.next() else {
        return false;
    };
    if !cmd.eq_ignore_ascii_case("G0") && !cmd.eq_ignore_ascii_case("G1") {
        return false;
    }
    let mut has_e = false;
    let mut has_xyz = false;
    for f in fields {
        let f_upper = f.to_uppercase();
        if f_upper.starts_with('E') {
            has_e = true;
        } else if f_upper.starts_with('X') || f_upper.starts_with('Y') || f_upper.starts_with('Z') {
            has_xyz = true;
        }
    }
    has_e && !has_xyz
}

/// `replaceM140Temp`：把行内所有 `(?i)S\d+` 替换为 `S<newTemp>`。
fn replace_m140_temp(line: &str, new_temp: i64) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'S' || bytes[i] == b's' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 {
                out.push_str(&format!("S{new_temp}"));
                i = j;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

/// `ShouldPreserveNozzleLoadLineLine`（helpers.go:474）。
fn should_preserve_nozzle_load_line_line(line: &str) -> (String, bool) {
    let trimmed = line.trim();
    if trimmed.starts_with(';') {
        return (line.to_string(), true);
    }
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return (line.to_string(), true);
    }
    let mut fields = code_part.split_whitespace();
    let Some(cmd) = fields.next() else {
        return (line.to_string(), true);
    };
    if cmd.eq_ignore_ascii_case("M109") {
        let modified = replace_cmd_prefix(line, "M109", "M104");
        let modified = replace_s_numbers(&modified, 30);
        return (modified, true);
    }
    if cmd.eq_ignore_ascii_case("M104") {
        let modified = replace_s_numbers(line, 30);
        return (modified, true);
    }
    if cmd.eq_ignore_ascii_case("G0")
        || cmd.eq_ignore_ascii_case("G1")
        || cmd.eq_ignore_ascii_case("G00")
        || cmd.eq_ignore_ascii_case("G01")
    {
        for f in fields {
            let f_upper = f.to_uppercase();
            if f_upper.starts_with('X')
                || f_upper.starts_with('Y')
                || f_upper.starts_with('Z')
                || f_upper.starts_with('E')
            {
                if f_upper.len() > 1 {
                    let c = f_upper.as_bytes()[1];
                    if c == b'-' || c == b'.' || c.is_ascii_digit() {
                        return (String::new(), false);
                    }
                }
            }
        }
        return (line.to_string(), true);
    }
    (line.to_string(), true)
}

/// 行首（允许前导空白）M109 → M104（大小写不敏感）。
///
/// 2026-10-19：原来只匹配第 0 个字符，A1 的 `;===== extrude cali test` 段里
/// M109 带 4 个空格缩进 ⇒ 命令没改掉、却仍被 `replace_s_numbers` 把 S245
/// 改成 S30，输出成**阻塞式** `M109 S30`，直接校准会停在那里等喷嘴降温。
/// 缩进必须一起看待，替换后原缩进保留。
fn replace_cmd_prefix(line: &str, from: &str, to: &str) -> String {
    let body = line.trim_start();
    let indent = &line[..line.len() - body.len()];
    if body.len() >= from.len() && body[..from.len()].eq_ignore_ascii_case(from) {
        format!("{indent}{to}{}", &body[from.len()..])
    } else {
        line.to_string()
    }
}

/// 行内所有 `(?i)S\d+` → `S<n>`（与 replaceM140Temp 同一正则的手写扫描器）。
fn replace_s_numbers(line: &str, new_val: i64) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'S' || bytes[i] == b's' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 {
                out.push_str(&format!("S{new_val}"));
                i = j;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn is_model_skeleton_line(trimmed: &str) -> bool {
    if has_slicer_comment_prefix(trimmed, "FEATURE:") && !trimmed.starts_with("; FEATURE: Custom") {
        return true;
    }
    if has_slicer_comment_prefix(trimmed, "LINE_WIDTH:") {
        return true;
    }
    if trimmed.starts_with(";WIPE_START")
        || trimmed.starts_with("; WIPE_START")
        || trimmed.starts_with(";WIPE_END")
        || trimmed.starts_with("; WIPE_END")
    {
        return true;
    }
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    let mut fields = code_part.split_whitespace();
    let Some(cmd) = fields.next() else {
        return false;
    };
    let cmd = cmd.to_uppercase();
    if cmd == "M204" || cmd == "G17" || cmd == "G017" {
        return true;
    }
    if cmd == "M73" {
        let mut has_p = false;
        let mut has_l = false;
        for f in fields {
            let f_up = f.to_uppercase();
            if f_up.starts_with('P') {
                has_p = true;
            }
            if f_up.starts_with('L') {
                has_l = true;
            }
        }
        if has_p && !has_l {
            return true;
        }
    }
    false
}

/// 「只改速度、不动位置」的 G 行：`G1 F10342.643`、`G0 F15000`、`G1 F3000`。
///
/// 它们在模型区里是**被删掉的移动**留下的速度提示：移动没了，速度提示就是纯垃圾
/// （2026-10-20 用户报障：直接校准的成品里 1167-1211 行全是 `G1 F10342.643` 这种行）。
/// `is_model_motion_line` 抓不住它们 —— 那个谓词要「带轴参数」才算运动，而 F 不是轴。
///
/// 只在**模型区**调用：区外的 `G1 F…` 会改后续移动的模态进给，删掉就改了真机速度。
/// 判据：G0/G1/G2/G3 + 有 F + **没有**任何轴参数（X/Y/Z/E，弧的 I/J，以及 R）。
fn is_speed_only_line(trimmed: &str) -> bool {
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    let upper = code_part.to_uppercase();
    if !(upper.starts_with("G0")
        || upper.starts_with("G1")
        || upper.starts_with("G2")
        || upper.starts_with("G3"))
    {
        return false;
    }
    let mut has_feed = false;
    for f in code_part.split_whitespace().skip(1) {
        let Some(b) = f.as_bytes().first() else {
            continue;
        };
        match b.to_ascii_uppercase() {
            b'F' => has_feed = true,
            b'X' | b'Y' | b'Z' | b'E' | b'I' | b'J' | b'R' => return false,
            _ => {}
        }
    }
    has_feed
}

/// `isModelMotionLine`（helpers.go:317）：G0-G3 且带 X/Y/Z/E(/I/J) 数值参数。
fn is_model_motion_line(line: &str) -> bool {
    let trimmed = line.trim();
    let code_part = code_before_comment(trimmed);
    if code_part.is_empty() {
        return false;
    }
    let upper: String = code_part.to_uppercase();
    let (g_code, params_start): (String, usize) = if upper.starts_with("G0") {
        split_g_code(code_part, &upper, 0)
    } else if upper.starts_with("G1") {
        split_g_code(code_part, &upper, 1)
    } else if upper.starts_with("G2") {
        split_g_code(code_part, &upper, 2)
    } else if upper.starts_with("G3") {
        split_g_code(code_part, &upper, 3)
    } else {
        return false;
    };
    let is_g0g1 = g_code == "G0" || g_code == "G1" || g_code == "G00" || g_code == "G01";
    let is_g2g3 = g_code == "G2" || g_code == "G3" || g_code == "G02" || g_code == "G03";
    if !is_g0g1 && !is_g2g3 {
        return false;
    }
    let params = &code_part[params_start..];
    let pb = params.as_bytes();
    for i in 0..pb.len() {
        let c = pb[i].to_ascii_uppercase() as char;
        let motion_axis = c == 'X' || c == 'Y' || c == 'Z' || c == 'E';
        let arc_axis = is_g2g3 && (c == 'I' || c == 'J');
        if motion_axis || arc_axis {
            if i + 1 < pb.len() {
                let next = pb[i + 1];
                if next == b'-' || next == b'.' || next.is_ascii_digit() {
                    return true;
                }
            }
        }
    }
    false
}

fn split_g_code(code_part: &str, upper: &str, digit: u8) -> (String, usize) {
    let cb = code_part.as_bytes();
    let ch = char::from(digit + b'0');
    if cb.len() >= 3 && cb[2].is_ascii_digit() {
        // "G" + 两位数字码（如 G01 → "G01"）
        (format!("G{}", &upper[1..3]), 3)
    } else {
        (format!("G{ch}"), 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// V6 粗略校准「不测 Z」按 0.6mm 层高截断：保留前 3 层、删掉支撑面与上层、
    /// 无缝接回切片器结束段；判据按 `; Z_HEIGHT:` 语义，与具体行号无关。
    #[test]
    fn truncate_v6_rough_after_z_keeps_three_layers_and_end_sequence() {
        let mut lines: Vec<String> = vec![
            "; HEADER".into(),
            "; CHANGE_LAYER".into(),
            "; Z_HEIGHT: 0.2".into(),
            "G1 X10 Y10 E1".into(),
            "; CHANGE_LAYER".into(),
            "; Z_HEIGHT: 0.4".into(),
            "G1 X11 Y10 E1".into(),
            "; CHANGE_LAYER".into(),
            "; Z_HEIGHT: 0.6".into(),
            "G1 X12 Y10 E1".into(),
            "; CHANGE_LAYER".into(),
            "; Z_HEIGHT: 0.8".into(),
            "; FEATURE: Support interface".into(),
            "G1 E.4 F1800".into(),
            "; CHANGE_LAYER".into(),
            "; Z_HEIGHT: 1.0".into(),
            "G1 X99 Y165 E1".into(),
            "; MACHINE_END_GCODE_START".into(),
            "; filament end gcode".into(),
            "G1 Z1.6 F900".into(),
            "G1 X0 Y126 F18000".into(),
            "M621 S255".into(),
        ];
        /* 在前面垫若干无关行，确认判据不依赖行号 */
        let mut padded: Vec<String> = (0..137).map(|i| format!("; pad {i}")).collect();
        padded.append(&mut lines);
        let out = truncate_v6_rough_after_z(&padded, V6_ROUGH_XY_ONLY_Z).expect("应能截断");
        assert!(out.contains(&"G1 X12 Y10 E1".to_string()));
        assert!(!out.iter().any(|l| l.contains("Support interface")));
        assert!(!out.iter().any(|l| l == "G1 E.4 F1800"));
        assert!(!out.iter().any(|l| l.contains("Z_HEIGHT: 0.8")));
        assert!(!out.iter().any(|l| l.contains("X99 Y165")));
        assert!(out.contains(&"; MACHINE_END_GCODE_START".to_string()));
        assert!(out.contains(&"M621 S255".to_string()));
        let end_pos = out
            .iter()
            .position(|l| l.contains("MACHINE_END_GCODE_START"))
            .unwrap();
        let last_layer = out.iter().position(|l| l == "G1 X12 Y10 E1").unwrap();
        assert!(last_layer < end_pos);
    }

    /// 预估时长：按 G0/G1 位移 ÷ 模态 F，加 G4 P<毫秒>；音乐/温控/纯 E 行不计。
    /// 起点坐标未知：第一笔定 XY / 定 Z 的移动不计（块首那点位移忽略不计）。
    #[test]
    fn calibration_line_times_estimates_moves_and_dwell() {
        let lines = [
            "; XY Offset Calibration",
            "G1 Z10 F1200",     // 起点 Z 未知：不计
            "G1 X100 Y0 F6000", // 起点 X/Y 未知：不计
            "G4 P2000",         // +2.0s
            "M104 S30",
            "G1 E0.4",           // 纯 E：0
            "G1 X100 Y10 F600",  // 10mm / 10mm/s = 1.0s
            "G1 X50 Y10 F12000", // 50mm / 200mm/s = 0.25s
        ]
        .map(|s| s.to_string());
        let cum = calibration_line_times(&lines, 6000.0);
        assert_eq!(cum.len(), lines.len());
        assert!((cum[0] - 0.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[1] - 0.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[2] - 0.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[3] - 2.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[4] - 2.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[5] - 2.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[6] - 3.0).abs() < 1e-9, "{cum:?}");
        assert!((cum[7] - 3.25).abs() < 1e-9, "{cum:?}");
    }

    /// 提前回温插行：落在累计时长第一次达到目标的那一行之后。
    #[test]
    fn preheat_insert_index_picks_the_line_after_target_elapsed() {
        let cum = [0.0, 0.5, 1.5, 2.5, 3.0];
        assert_eq!(preheat_insert_index(&cum, 1.0, 5), 3);
        assert_eq!(preheat_insert_index(&cum, 3.0, 5), 5);
        assert_eq!(preheat_insert_index(&cum, 9.0, 5), 5);
    }

    /// A1 的 `;===== extrude cali test` 段里 M109 带 4 个空格缩进。
    /// 最小化必须把它改成**不阻塞**的 `M104 S30`；只改 S 不改命令会留下
    /// `M109 S30`，机器会停在那里等喷嘴降到 30°C（2026-10-19 真机）。
    #[test]
    fn indented_m109_in_extrude_cali_becomes_non_blocking_m104() {
        let (line, keep) = should_preserve_nozzle_load_line_line("    M109 S245");
        assert!(keep);
        assert_eq!(line, "    M104 S30");
    }

    /// 缩进要保留，温度照旧改 30。
    #[test]
    fn indented_m104_is_normalized_without_losing_indent() {
        let (line, keep) = should_preserve_nozzle_load_line_line("\tM104 S220");
        assert!(keep);
        assert_eq!(line, "\tM104 S30");
    }

    fn ls(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// 装料段整段去掉，前后原样。
    #[test]
    fn drop_load_filament_removes_the_whole_segment() {
        let lines = ls(&[
            "M620 M ;enable remap",
            "M620 S0A   ; switch material if AMS exist",
            "    M109 S245",
            "    G1 E50 F200",
            "M621 S0A",
            "M400",
        ]);
        assert_eq!(
            drop_load_filament(&lines),
            ls(&["M620 M ;enable remap", "M400"])
        );
    }

    /// 只认带 `A` 后缀的装载；`M620 S255` 是退料，不许动它。
    #[test]
    fn drop_load_filament_keeps_the_unload_segment() {
        let lines = ls(&[
            "; pull back filament to AMS",
            "M620 S255",
            "T255",
            "M621 S255",
        ]);
        assert_eq!(drop_load_filament(&lines), lines);
    }

    /// 只找到起点、没有终点 ⇒ 整体回滚，别把后半份文件吃掉。
    #[test]
    fn drop_load_filament_rolls_back_without_the_end() {
        let lines = ls(&["M620 S0A", "    M109 S245", "M400"]);
        assert_eq!(drop_load_filament(&lines), lines);
    }

    /// 跳过调平那一档关掉时，调平段原样保留。
    #[test]
    fn minimize_startup_keeps_bed_leveling_when_switch_is_off() {
        let lines = ls(&[
            ";===== machine: A1 mini =====",
            ";===== bed leveling =====",
            "G29 ; probe",
            ";===== bed leveling end =====",
            "M400",
        ]);
        let skipped = minimize_startup_gcode(lines.clone(), "A1_MINI", true);
        assert!(
            !skipped.iter().any(|l| l.contains("G29")),
            "开着就该删干净: {skipped:?}"
        );
        let kept = minimize_startup_gcode(lines, "A1_MINI", false);
        assert!(
            kept.iter().any(|l| l.contains("G29")),
            "关掉就该原样保留: {kept:?}"
        );
    }

    /// 独立 X 校准（xoffset-rect）必须走动态校准：管线只对 dynamic 模式算并传
    /// `model_bbox`，否则生成器拿不到包围盒会报「无输出，mode=XOffset」。
    #[test]
    fn xoffset_is_dynamic_so_pipeline_supplies_its_bbox() {
        let ir = Ir::default();
        assert!(is_dynamic(Mode::XOffset, &ir));
        assert!(is_dynamic(Mode::Repetition, &ir));
        assert!(!is_dynamic(Mode::None, &ir));
        assert!(is_any(Mode::XOffset));
    }
}
