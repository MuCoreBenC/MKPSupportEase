//! MKP 标记协议 v1 —— 发射端。
//!
//! 判据不在这里，在 `machine-motion/protocol/mkp-marks.v1.json`（SSOT）。
//! 本模块做三件事：
//!   ① 提供 `;MKP_BEGIN` / `;MKP_END` 的构造器（供 pass1 的涂胶块调用）；
//!   ② [`finalize`] —— 落盘前的收尾：`ev` 重编号 + 文件头 `;MKP_INFO` + 文件尾 `;MKP_STATS`；
//!   ③ [`finalize`] 同时把**层数声明**改成与文件内容一致（见 `reconciled_line`）。
//!
//! 与 `pass1::stages` 里那套 `;MKP_STAGE:` 的关系：**并存，互不干涉**。
//! 那套是历史的人读注释，不参与配对，观看端归 `LEGACY_MARK`（只报数）。
//! 所以 [`is_mark_line`] **刻意不认** `;MKP_STAGE:`。
//!
//! 为什么 `ev` 要在最后重编号，而不是发射时就编好：底面涂胶块由 pass1 存进
//! `ir.state.bottom_glue_entries`、由 pass2 在命中 `target_z` 时才落地，落点可能
//! **早于**同一轮先内联写出的主块，于是发射顺序 ≠ 最终行序，`EV_MONO` 会红。
//! 重编号只改 `ev=` 的数值，不插入 / 不移动 / 不删除任何标记行。

use std::collections::HashMap;

use crate::diag::PostprocError;
use crate::gcode::format_z;

/// 协议版本。加 kind / 加 key 都不动它，只有语法本身变了才 +1。
pub const VERSION: i64 = 1;

/// `tool=` 的值：出现在 `;MKP_INFO` 里，纯排查用。
const TOOL: &str = "mkp-ssr";

const BEGIN_PREFIX: &str = ";MKP_BEGIN ";
const END_PREFIX: &str = ";MKP_END ";
const INFO_PREFIX: &str = ";MKP_INFO ";
const STATS_PREFIX: &str = ";MKP_STATS ";

/// 参与协议语法校验的五个 op。`;MKP_STAGE:` 等历史标记不在其中。
const OPS: [&str; 5] = [
    ";MKP_INFO",
    ";MKP_STATS",
    ";MKP_BEGIN",
    ";MKP_END",
    ";MKP_POINT",
];

/// 配置块结束行 —— `;MKP_INFO` 插在它后面（切片器产物里都有这一行）。
const CONFIG_BLOCK_END: &str = "CONFIG_BLOCK_END";

/// 头部块结束行 —— 补写的层数声明插在它前面（切片器产物里都有这一行）。
const HEADER_BLOCK_END: &str = "HEADER_BLOCK_END";

/// 是否是协议标记行（五个 op 之一，且 `;` 顶格独占一行）。
///
/// 传入的应当是 `trim()` 过的行。pass2 的跳段穿透靠它放行标记。
pub fn is_mark_line(trimmed: &str) -> bool {
    OPS.iter().any(|op| {
        trimmed
            .strip_prefix(op)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    })
}

/// `;MKP_BEGIN swap ev=<ev> to=<to> z=<z>`（`to` 取 `pen` / `print`）。
pub fn swap_begin(ev: i64, to: &str, z: f64) -> String {
    format!("{BEGIN_PREFIX}swap ev={ev} to={to} z={}", format_z(z))
}

/// `;MKP_BEGIN paint ev=<ev> z=<z>`。
pub fn paint_begin(ev: i64, z: f64) -> String {
    format!("{BEGIN_PREFIX}paint ev={ev} z={}", format_z(z))
}

/// 从 `;MKP_BEGIN paint ev=<ev> z=<z>` 取涂胶层的层顶；不是这一行 ⇒ `None`。
///
/// 塔停在哪一层要靠它（见 `tower::plan::prints_at_layer`）。
pub fn paint_z(trimmed: &str) -> Option<f64> {
    let rest = trimmed.strip_prefix(BEGIN_PREFIX)?.strip_prefix("paint ")?;
    rest.split_whitespace()
        .find_map(|tok| tok.strip_prefix("z="))
        .and_then(|v| v.parse::<f64>().ok())
}

/// `;MKP_END <kind>`。
pub fn end(kind: &str) -> String {
    format!("{END_PREFIX}{kind}")
}

/// `;MKP_GROUP_BEGIN v=1 id=<id> occ=<n> of=<total> run=<a>-<b> len=<mm> feed=<mm/min> wait_ms=<n>`。
///
/// 这是**涂胶组事务协议 v1**，与 `;MKP_STAGE: GlueGroup` 并存：后者给人读，
/// 这行给后处理读。`id` 是逻辑组号，`occ` 是这一组在发射顺序里的第几次出现 ——
/// 同一个组可能被别的组插开，于是同一个 `id` 会有多个 `occ` 区间。
#[allow(clippy::too_many_arguments)]
pub fn group_begin(
    id: usize,
    occ: usize,
    total: usize,
    run_start: usize,
    run_end: usize,
    length_mm: f64,
    feed_mm_min: f64,
    wait_ms: i64,
) -> String {
    format!(
        ";MKP_GROUP_BEGIN v=1 id={id} occ={occ} of={total} run={run_start}-{run_end} len={length_mm:.3} feed={feed_mm_min:.3} wait_ms={wait_ms}"
    )
}

/// `;MKP_GROUP_END v=1 id=<id> occ=<n>`。
pub fn group_end(id: usize, occ: usize) -> String {
    format!(";MKP_GROUP_END v=1 id={id} occ={occ}")
}

/// 落盘前的收尾。**必须是最后一道行变换** —— STATS 数的就是落盘的那份，
/// `STATS_MATCH` 靠这个保证。
///
/// `preset` 写进 `;MKP_INFO preset=`（一般是机型串）；为空则该键省略。
pub fn finalize(mut lines: Vec<String>, preset: &str) -> Result<Finalized, PostprocError> {
    let counts = scan_and_renumber(&mut lines);
    let declared = reconcile_layer_declarations(&mut lines)?;

    let info = info_line(preset);
    match lines
        .iter()
        .position(|l| l.trim_start().starts_with(';') && l.contains(CONFIG_BLOCK_END))
    {
        Some(idx) => lines.insert(idx + 1, info),
        None => lines.insert(0, info),
    }

    lines.push(counts.stats_line());
    Ok(Finalized {
        lines,
        layers: declared.layers as i64,
        header_added: declared.header_added,
        scarf_flattened: declared.scarf_flattened,
    })
}

/// `finalize` 的产物：要落盘的行 + 实测层数的对账结果。
#[derive(Debug)]
pub struct Finalized {
    pub lines: Vec<String>,
    /// 成品真实的层数（`; CHANGE_LAYER` 条数）。报告里的 `totalLayerNumber` 用它。
    pub layers: i64,
    /// 输入原本没有 `; total layer number:` 这一行，是按实测值补写的。
    pub header_added: bool,
    /// 把 `; has_scarf_joint_seam` 从非 0 改成了 0（观看端层表兼容）。
    pub scarf_flattened: bool,
}

/// 层数**声明**的两种形态。`; CHANGE_LAYER` / `; Z_HEIGHT:` 是内容锚，不在这里改。
const TOTAL_LAYER_PREFIX: &str = "; total layer number:";
const LAYER_NUM_PREFIX: &str = "; layer num/total_layer_count:";
/// 内容锚之一：一层开始的标记。
const CHANGE_LAYER_MARKER: &str = "; CHANGE_LAYER";
/// 内容锚之二：该层的 Z 高度。
const Z_HEIGHT_PREFIX: &str = "; Z_HEIGHT:";
/// 观看端（Bambu Studio）选哪种口径定层的开关，见 [`flatten_scarf_seam`]。
const HAS_SCARF_JOINT_SEAM_PREFIX: &str = "; has_scarf_joint_seam =";

/// 把 `; has_scarf_joint_seam` 压成 0，让观看端按 **Z 平台段** 定层。
///
/// Bambu Studio 的层表由 `m_detect_layer_based_on_tag` 二选一（`GCodeProcessor.cpp:2052-2056`）：
///
/// - `; spiral_vase = 1` 或 **`; has_scarf_joint_seam = 1`** ⇒ 每个 `; CHANGE_LAYER` 一层、
///   层 Z 取层内挤出 Z 的最大值（`:3524-3536` / `:4409-4421`）；
/// - 两者都 0 ⇒ 按挤出移动的 Z 平台段数层（`AdvancedRenderer.cpp:947-960`，容差 `1e-4`）。
///
/// 开了斜接缝的文件里，同一层的挤出 Z 是一条斜坡。tag 口径下每条 `; CHANGE_LAYER` 只留
/// 一个层 Z，而那串 Z 与层内的实际几何对不上 —— 实测预览会把模型与擦料塔的上半截整个画不出来
/// （层滑块已拉满，图上却只到三分之一高）。压成 0 之后它按平台段数层：层数会变多
/// （斜坡被逐段数开，实测 627 层 → 约 1218 段），但每一段都对得上实际几何，画得全。
///
/// 代价写在明处：这一格本来是切片器的设置记录，成品里它与你切片的真实设置不再一致。
/// 调用方要把这件事报进 `ir.warnings`，不能悄悄改。
fn flatten_scarf_seam(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let value = trimmed.strip_prefix(HAS_SCARF_JOINT_SEAM_PREFIX)?;
    let parsed = value.trim().parse::<f64>().ok()?;
    if parsed == 0.0 {
        return None;
    }
    Some(format!(
        "{}{HAS_SCARF_JOINT_SEAM_PREFIX} 0",
        indent_of(line)
    ))
}

fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// 若这一行是层数声明，返回它**应当**写成的样子；不是则 `None`。
///
/// 两种声明各有各的错法：头部 `; total layer number:` 是切片器按别的算法算出来的，
/// 逐层 `; layer num/total_layer_count: k/M` 的分母来自 `layer_change_gcode` 模板里的
/// `[total_layer_count]`。后处理会往层间插抬笔落笔，两者都可能与成品内容对不上 ——
/// 采集端（Bambu Studio 的预览）遇到互相矛盾的声明会自己挑一个信，同一个文件于是
/// 能显示成两个层数。这里让它们只可能等于内容：`total` 由 [`reconcile_layer_declarations`]
/// 从 `; CHANGE_LAYER` 数出来，`layer_no` 是按出现顺序重编的序号。
fn reconciled_line(line: &str, layer_no: usize, total: usize) -> Option<String> {
    let trimmed = line.trim_start();
    let indent = indent_of(line);
    if trimmed.starts_with(TOTAL_LAYER_PREFIX) {
        return Some(format!("{indent}{TOTAL_LAYER_PREFIX} {total}"));
    }
    if trimmed.starts_with(LAYER_NUM_PREFIX) {
        return Some(format!("{indent}{LAYER_NUM_PREFIX} {layer_no}/{total}"));
    }
    None
}

/// 层数声明与内容的对账结果。
struct Declared {
    layers: usize,
    header_added: bool,
    scarf_flattened: bool,
}

/// 把层数声明改成与文件内容一致。
///
/// 口径只有一个：`; CHANGE_LAYER` 的条数。`; Z_HEIGHT:` 是**另一条**独立的锚，
/// 两者本该一层一行 —— 都出现了却不等，说明管线里有一层被丢或被复制了，这时直接失败
/// （「缺字段就报错，不许兜底」）：凑出来的层数会把真正的问题盖住。
///
/// 没有 `; CHANGE_LAYER` 的文件（校准片段、判据里手写的几行、非 Bambu 系的切片器）
/// 没有层结构可对账，原样返回 0。
fn reconcile_layer_declarations(lines: &mut Vec<String>) -> Result<Declared, PostprocError> {
    let mut scarf_flattened = false;
    for line in lines.iter_mut() {
        if let Some(rebuilt) = flatten_scarf_seam(line) {
            *line = rebuilt;
            scarf_flattened = true;
        }
    }

    let mut layers = 0usize;
    let mut z_heights = 0usize;
    for line in lines.iter() {
        let trimmed = line.trim_start();
        if trimmed.starts_with(CHANGE_LAYER_MARKER) {
            layers += 1;
        } else if trimmed.starts_with(Z_HEIGHT_PREFIX) {
            z_heights += 1;
        }
    }

    if layers == 0 {
        return Ok(Declared {
            layers: 0,
            header_added: false,
            scarf_flattened,
        });
    }

    if z_heights > 0 && layers != z_heights {
        return Err(PostprocError::Processing {
            message: format!(
                "层数声明与内容对不上：`{CHANGE_LAYER_MARKER}` {layers} 条、\
                 `{Z_HEIGHT_PREFIX}` {z_heights} 条。两者应当一层一条，\
                 不等说明有一层在管线里被丢了或被复制了 —— 拒绝写出层数无法自洽的 G-code。"
            ),
        });
    }

    let mut seen = 0usize;
    for line in lines.iter_mut() {
        if line.trim_start().starts_with(CHANGE_LAYER_MARKER) {
            seen += 1;
            continue;
        }
        if let Some(rebuilt) = reconciled_line(line, seen, layers) {
            *line = rebuilt;
        }
    }

    check_tower_prints_at_layer_z(lines)?;

    let header_added = !lines
        .iter()
        .any(|l| l.trim_start().starts_with(TOTAL_LAYER_PREFIX));
    if header_added {
        let header = format!("{TOTAL_LAYER_PREFIX} {layers}");
        match lines
            .iter()
            .position(|l| l.trim_start().starts_with(';') && l.contains(HEADER_BLOCK_END))
        {
            Some(idx) => lines.insert(idx, header),
            None => lines.insert(0, header),
        }
    }

    Ok(Declared {
        layers,
        header_added,
        scarf_flattened,
    })
}

/// 塔片的 Z 必须**从下往上、不越过本层层顶**；**涂胶层**最后一片必须正好落在层顶。
///
/// 为什么非要管这两条：塔顶越过层顶就是把喷嘴塞进还没打的材料里；而涂胶层要
/// 落笔 / 涂胶 / 收笔 / 打塔，喷嘴必须在同一个高度上把这一串走完，差一点就会
/// 多一次 Z 往返，料也会抹在塔的侧壁上。
///
/// 为什么不再要求「每层收尾都落在层顶」：快速档的塔会把没有涂胶的几层合成一片
/// （见 `tower::plan::plan_converge`），中间那些片的 Z 本来就落在两层之间。
/// Bambu Studio 的层表只认「挤出移动的 Z」（`AdvancedRenderer.cpp:947-960`，
/// 层表按 Z 平台段数数与斜接缝无关；有斜接缝取每层挤出 Z 的最大值
/// `GCodeProcessor.cpp:4409-4421`），所以这些中间 Z 会在预览里多出几行 ——
/// 换来的是塔片变粗、收口对得齐。旧口径（每层都落层顶）是塔按自己的记账高度
/// 推进、每层偏 0.04~0.47mm 时的补丁，那时的偏差是**每层都有**，627 层被显示成
/// 1215 层；现在只出现在没有涂胶的那几层之间，且每个涂胶层都重新对齐。
///
/// 认的是塔自己写的两条注释：`G1 Z<x>;Tower Z` 与 `G1 Z<x> ;Print Z`。
/// 容差见 [`TOWER_LAYER_Z_TOLERANCE`] —— 只容忍注释精度。
fn check_tower_prints_at_layer_z(lines: &[String]) -> Result<(), PostprocError> {
    let mut layer_z: Option<f64> = None;
    let mut layer_no: usize = 0;
    let mut prev_tower: Option<f64> = None;
    let mut last_in_layer: Option<f64> = None;
    /* 涂胶层的层顶：只有这些层要求塔顶与之齐平（见函数头）。 */
    let mut glue_tops: Vec<f64> = Vec::new();

    let close = |no: usize,
                 top: Option<f64>,
                 last: Option<f64>,
                 glue: &[f64]|
     -> Result<(), PostprocError> {
        let (Some(top), Some(last)) = (top, last) else {
            return Ok(());
        };
        // 只有涂胶层硬性要求齐平；其余层只要不越过层顶（逐片那道检查已经管了）。
        if glue
            .iter()
            .any(|g| (g - top).abs() <= TOWER_LAYER_Z_TOLERANCE)
            && (last - top).abs() > TOWER_LAYER_Z_TOLERANCE
        {
            return Err(PostprocError::Processing {
                message: format!(
                    "第 {no} 层有涂胶，塔最后一片却在 Z={last}，本层层顶是 {top}                     （允许差 {TOWER_LAYER_Z_TOLERANCE}）—— 涂胶层的塔顶必须齐平，\
                     否则落笔/涂胶/收笔/打塔这一串会在两个高度上走。"
                ),
            });
        }
        Ok(())
    };

    for line in lines {
        let trimmed = line.trim();
        if let Some(z) = paint_z(trimmed) {
            glue_tops.push(z);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(Z_HEIGHT_PREFIX) {
            close(layer_no, layer_z, last_in_layer, &glue_tops)?;
            layer_z = rest.trim().parse::<f64>().ok();
            layer_no += 1;
            last_in_layer = None;
            continue;
        }
        let Some(top) = layer_z else {
            continue;
        };
        let is_tower_z = trimmed.contains(";Tower Z") || trimmed.contains(";Print Z");
        if !is_tower_z {
            continue;
        }
        // 取 `;` 之前的那段：注释是紧贴着数字写的（`Z0.48;Tower Z`），连注释一起切会解析不出来。
        let code = trimmed.split(';').next().unwrap_or("");
        let Some(z) = code
            .split_whitespace()
            .find_map(|tok| tok.strip_prefix('Z'))
            .and_then(|v| v.parse::<f64>().ok())
        else {
            continue;
        };
        if z > top + TOWER_LAYER_Z_TOLERANCE {
            return Err(PostprocError::Processing {
                message: format!(
                    "第 {layer_no} 层的塔打到了 Z={z}，比本层层顶 {top} 还高                     （允许差 {TOWER_LAYER_Z_TOLERANCE}）—— 塔片不能越过模型层。"
                ),
            });
        }
        // 同一片会写两条带标记的 Z（塔身的 `;Tower Z` 与斜肋的 `;Print Z`），
        // 所以只拦"往回走"，不拦相等。
        if let Some(prev) = prev_tower.filter(|&prev| z + 1e-9 < prev) {
            return Err(PostprocError::Processing {
                message: format!(
                    "塔片 Z 往回走了：{prev} 之后又打了 Z={z}                     —— 塔只能一层层往上长。"
                ),
            });
        }
        prev_tower = Some(z);
        last_in_layer = Some(z);
    }
    close(layer_no, layer_z, last_in_layer, &glue_tops)?;
    Ok(())
}

/// 塔 Z 与本层 Z 之间允许的差：**0.01mm**。
///
/// 两边夹出来的数：`; Z_HEIGHT:` 只印 4~5 位小数、塔那几行印 3 位，
/// 同一层本来就可能差到 `5e-4`（实测 `1.07273` vs `1.073`）；而真正"各打各的"至少偏
/// 一整个安全高度（实测 0.04~0.47mm）。0.01 落在这两段之间，离两边各有一个数量级。
const TOWER_LAYER_Z_TOLERANCE: f64 = 1e-2;

/// 观看端「别名表」里的塔区间：**它认现有的成对注释，所以本仓一行没为它改过**。
/// 这里只是为了把条数报进 `;MKP_STATS` 与它对账。
///
/// **必须整行精确相等**，不能 `starts_with` —— `;Tower_Layer_Gcode` 是
/// `;Tower_Layer_Gcode Finished` 的前缀，用前缀匹配会把结束行也当成开始行，
/// 计数翻倍还错位。
const TOWER_ALIASES: &[(&str, &str)] = &[
    (";Tower_Base_Layer_Gcode", ";Tower Base Layer Finished"),
    (";Tower_Layer_Gcode", ";Tower_Layer_Gcode Finished"),
];

/// 区间条数（`;MKP_STATS` 的内容）。
#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    events: usize,
    swaps: usize,
    paints: usize,
    /// 别名认下来的塔区间数（两种写法各算一段，与观看端口径一致）。
    towers: usize,
}

impl Counts {
    fn stats_line(&self) -> String {
        format!(
            "{STATS_PREFIX}events={} swaps={} paints={} towers={}",
            self.events, self.swaps, self.paints, self.towers
        )
    }
}

/// 一次遍历干两件事：把 `ev` 按**当前行序**重编号，同时数出各类区间的条数。
///
/// `ev` 重编号：按 `;MKP_BEGIN` 首次出现映射成 1,2,3…。同一次事件的三个区间共享
/// 同一个旧 `ev`，所以映射后仍共享同一个新 `ev`，`EV_SHAPE` 不受影响。
/// `;MKP_END` 不带 `ev`，无需回写。
///
/// 塔计数：**只在看到配对的结束行时 +1** —— 与观看端 lint 的口径一致
/// （它也是在 END 处才把 span 收进结果）。孤立的开始行不计数，
/// 这样「塔块被管线丢了一半」会如实反映成少一段，而不是被我们悄悄补上。
fn scan_and_renumber(lines: &mut [String]) -> Counts {
    let mut remap: HashMap<String, i64> = HashMap::new();
    let mut next_ev = 1i64;
    let mut counts = Counts::default();
    // 别名区间不嵌套，所以「当前开着哪一种」用一个下标就够。
    let mut open_alias: Option<usize> = None;

    for line in lines.iter_mut() {
        let trimmed = line.trim();

        match open_alias {
            Some(i) if trimmed == TOWER_ALIASES[i].1 => {
                counts.towers += 1;
                open_alias = None;
            }
            None => {
                if let Some(i) = TOWER_ALIASES.iter().position(|(b, _)| trimmed == *b) {
                    open_alias = Some(i);
                }
            }
            _ => {}
        }

        let Some(kind) = begin_kind(line) else {
            continue;
        };
        match kind.as_str() {
            "swap" => counts.swaps += 1,
            "paint" => counts.paints += 1,
            _ => {}
        }
        if let Some(old_ev) = kv_value(line, "ev") {
            let new_ev = *remap.entry(old_ev).or_insert_with(|| {
                let v = next_ev;
                next_ev += 1;
                v
            });
            *line = replace_kv(line, "ev", &new_ev.to_string());
        }
    }

    counts.events = remap.len();
    counts
}

/// `;MKP_BEGIN <kind> …` → `Some(kind)`。
fn begin_kind(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix(BEGIN_PREFIX)?;
    let kind = rest.split_whitespace().next()?;
    Some(kind.to_string())
}

/// 取 `key=value` 的值（值里不含空格，协议规定）。
fn kv_value(line: &str, key: &str) -> Option<String> {
    let needle = format!(" {key}=");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    let end = rest.find(' ').unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// 就地替换 `key=value` 的值；找不到该键时原样返回。
fn replace_kv(line: &str, key: &str, value: &str) -> String {
    let needle = format!(" {key}=");
    let Some(pos) = line.find(&needle) else {
        return line.to_string();
    };
    let start = pos + needle.len();
    let rest = &line[start..];
    let end = rest.find(' ').unwrap_or(rest.len());
    format!("{}{}{}", &line[..start], value, &rest[end..])
}

fn info_line(preset: &str) -> String {
    if preset.is_empty() {
        format!("{INFO_PREFIX}version={VERSION} tool={TOOL}")
    } else {
        format!("{INFO_PREFIX}version={VERSION} tool={TOOL} preset={preset}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn begin_end_format() {
        assert_eq!(
            swap_begin(3, "pen", 2.6),
            ";MKP_BEGIN swap ev=3 to=pen z=2.6"
        );
        assert_eq!(paint_begin(3, 2.6), ";MKP_BEGIN paint ev=3 z=2.6");
        assert_eq!(end("swap"), ";MKP_END swap");
    }

    #[test]
    fn paint_z_reads_only_paint_begins() {
        assert_eq!(paint_z(";MKP_BEGIN paint ev=24 z=6.52"), Some(6.52));
        assert_eq!(paint_z(";MKP_BEGIN swap ev=24 to=print z=6.52"), None);
        assert_eq!(paint_z(";MKP_END paint"), None);
        assert_eq!(paint_z(";MKP_BEGIN paint ev=1"), None);
    }

    #[test]
    fn is_mark_line_rejects_legacy_stage() {
        assert!(is_mark_line(";MKP_BEGIN swap ev=1"));
        assert!(is_mark_line(";MKP_END swap"));
        assert!(is_mark_line(";MKP_POINT trigger ev=1"));
        assert!(is_mark_line(";MKP_INFO version=1"));
        assert!(is_mark_line(";MKP_STATS events=1"));
        // 历史标记不参与配对，不该被穿透逻辑放行
        assert!(!is_mark_line(";MKP_STAGE: GlueStart ; 涂胶开始"));
        assert!(!is_mark_line(";Pre-glue preparation"));
        assert!(!is_mark_line("G1 X10 Y10"));
    }

    /// 发射顺序 ≠ 最终行序时（底面涂胶块被 pass2 提前落地），重编号必须把
    /// 最终行序上的第一块编成 ev=1。
    #[test]
    fn renumber_follows_final_line_order() {
        let mut lines = v(&[
            ";MKP_BEGIN swap ev=2 to=pen z=1.0",
            ";MKP_END swap",
            ";MKP_BEGIN paint ev=2 z=1.0",
            ";MKP_END paint",
            ";MKP_BEGIN swap ev=2 to=print z=1.0",
            ";MKP_END swap",
            ";MKP_BEGIN swap ev=1 to=pen z=1.2",
            ";MKP_END swap",
            ";MKP_BEGIN paint ev=1 z=1.2",
            ";MKP_END paint",
            ";MKP_BEGIN swap ev=1 to=print z=1.2",
            ";MKP_END swap",
        ]);
        let counts = scan_and_renumber(&mut lines);

        assert_eq!(lines[0], ";MKP_BEGIN swap ev=1 to=pen z=1.0");
        assert_eq!(lines[2], ";MKP_BEGIN paint ev=1 z=1.0");
        assert_eq!(lines[4], ";MKP_BEGIN swap ev=1 to=print z=1.0");
        assert_eq!(lines[6], ";MKP_BEGIN swap ev=2 to=pen z=1.2");
        assert_eq!(lines[8], ";MKP_BEGIN paint ev=2 z=1.2");
        assert_eq!(lines[10], ";MKP_BEGIN swap ev=2 to=print z=1.2");
        assert_eq!(
            counts,
            Counts {
                events: 2,
                swaps: 4,
                paints: 2,
                towers: 0
            }
        );
    }

    fn fin(lines: &[&str], preset: &str) -> Vec<String> {
        finalize(v(lines), preset).expect("finalize").lines
    }

    #[test]
    fn finalize_puts_info_after_config_block_end() {
        let out = fin(
            &[
                "; HEADER_BLOCK_END",
                "; CONFIG_BLOCK_END",
                ";MKP_BEGIN swap ev=1 to=pen z=1.0",
                ";MKP_END swap",
                ";MKP_BEGIN paint ev=1 z=1.0",
                ";MKP_END paint",
                ";MKP_BEGIN swap ev=1 to=print z=1.0",
                ";MKP_END swap",
            ],
            "A1MF",
        );
        assert_eq!(out[2], ";MKP_INFO version=1 tool=mkp-ssr preset=A1MF");
        assert_eq!(
            out[out.len() - 1],
            ";MKP_STATS events=1 swaps=2 paints=1 towers=0"
        );
    }

    #[test]
    fn finalize_falls_back_to_file_head() {
        let out = fin(&["G1 X0 Y0", "G1 X1 Y1"], "");
        assert_eq!(out[0], ";MKP_INFO version=1 tool=mkp-ssr");
        assert_eq!(
            out[out.len() - 1],
            ";MKP_STATS events=0 swaps=0 paints=0 towers=0"
        );
    }

    /// 塔按**别名的成对注释**数，两种写法各算一段 —— 与观看端 lint 同一个口径。
    #[test]
    fn tower_alias_spans_are_counted_per_pair() {
        let mut lines = v(&[
            ";Tower_Base_Layer_Gcode",
            "G1 X1 Y1 E1",
            ";Tower Base Layer Finished",
            ";Tower_Layer_Gcode",
            "G1 X2 Y2 E1",
            ";Tower_Layer_Gcode Finished",
            ";Tower_Layer_Gcode",
            "G1 X3 Y3 E1",
            ";Tower_Layer_Gcode Finished",
        ]);
        assert_eq!(scan_and_renumber(&mut lines).towers, 3);
    }

    /// 只在**闭合**时 +1：塔块被管线丢了一半，就该如实少一段，不许我们悄悄补上。
    #[test]
    fn an_unclosed_tower_span_is_not_counted() {
        let mut lines = v(&[
            ";Tower_Layer_Gcode",
            "G1 X1 Y1 E1",
            ";Tower_Layer_Gcode Finished",
            ";Tower_Layer_Gcode", // 结束行被丢了
            "G1 X2 Y2 E1",
        ]);
        assert_eq!(scan_and_renumber(&mut lines).towers, 1);
    }

    /// `;Tower_Layer_Gcode` 是结束行的**前缀** —— 用 `starts_with` 会把结束行当成开始行，
    /// 计数翻倍还错位。这条判据钉住「整行精确相等」。
    #[test]
    fn the_finished_line_is_not_mistaken_for_a_start() {
        // 只有结束行、没有开始行 ⇒ 一段都不算
        let mut only_end = v(&[";Tower_Layer_Gcode Finished"]);
        assert_eq!(scan_and_renumber(&mut only_end).towers, 0);

        // 正常一对 ⇒ 恰好一段（若前缀误判，这里会数成 0 或 2）
        let mut one_pair = v(&[";Tower_Layer_Gcode", ";Tower_Layer_Gcode Finished"]);
        assert_eq!(scan_and_renumber(&mut one_pair).towers, 1);
    }

    #[test]
    fn finalize_leaves_legacy_stage_untouched() {
        let out = fin(&[";MKP_STAGE: GlueStart ; 涂胶开始"], "");
        assert!(out.iter().any(|l| l == ";MKP_STAGE: GlueStart ; 涂胶开始"));
    }

    /// 三层文件：头部声明错、逐层分母错，两层都能被改成内容那一个数。
    const THREE_LAYERS: &[&str] = &[
        "; HEADER_BLOCK_START",
        "; BambuStudio 02.08.02.60",
        "; total layer number: 1323",
        "; HEADER_BLOCK_END",
        "; CONFIG_BLOCK_END",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.2",
        "; layer num/total_layer_count: 1/1323",
        "G1 X1 Y1 E1",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.4",
        "; layer num/total_layer_count: 2/1323",
        "G1 X2 Y2 E1",
        "; CHANGE_LAYER",
        "; Z_HEIGHT: 0.6",
        "; layer num/total_layer_count: 3/1323",
        "G1 X3 Y3 E1",
    ];

    /// 声明只有一个来源：`; CHANGE_LAYER` 的条数。头部与逐层分母都必须落到它上面。
    #[test]
    fn declarations_are_rewritten_to_the_real_layer_count() {
        let out = fin(THREE_LAYERS, "");
        assert_eq!(out[2], "; total layer number: 3");
        let per_layer: Vec<&String> = out
            .iter()
            .filter(|l| l.starts_with("; layer num/total_layer_count:"))
            .collect();
        assert_eq!(
            per_layer,
            vec![
                "; layer num/total_layer_count: 1/3",
                "; layer num/total_layer_count: 2/3",
                "; layer num/total_layer_count: 3/3",
            ]
        );
    }

    #[test]
    fn finalize_reports_the_layer_count_it_wrote() {
        let out = finalize(v(THREE_LAYERS), "").expect("finalize");
        assert_eq!(out.layers, 3);
        assert!(!out.header_added);
    }

    /// 只改声明行：任何一条移动指令都不许被碰。
    #[test]
    fn only_declaration_lines_change() {
        let out = fin(THREE_LAYERS, "");
        let moved: Vec<&String> = out.iter().filter(|l| l.starts_with("G1 ")).collect();
        assert_eq!(moved, vec!["G1 X1 Y1 E1", "G1 X2 Y2 E1", "G1 X3 Y3 E1"]);
        for keep in ["; Z_HEIGHT: 0.2", "; Z_HEIGHT: 0.4", "; Z_HEIGHT: 0.6"] {
            assert!(out.iter().any(|l| l == keep), "{keep} 被改了");
        }
    }

    /// 已经自洽的文件再跑一遍，声明逐字节不变（幂等）。
    ///
    /// `;MKP_INFO` / `;MKP_STATS` 每跑一次都会多一条，所以只比声明与内容。
    #[test]
    fn rewriting_layer_declarations_is_idempotent() {
        let once = fin(THREE_LAYERS, "");
        let twice = fin(&once.iter().map(String::as_str).collect::<Vec<_>>(), "");
        let body = |v: &[String]| {
            v.iter()
                .filter(|l| !is_mark_line(l.trim()))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(body(&once), body(&twice));
    }

    /// 一层有一条 `; CHANGE_LAYER`、也有一条 `; Z_HEIGHT:`；不等就是管线丢了层，必须报错。
    #[test]
    fn a_layer_count_mismatch_is_an_error() {
        let err = finalize(
            v(&[
                "; total layer number: 5",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.2",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.4",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.6",
                "; CHANGE_LAYER",
                "; CHANGE_LAYER",
            ]),
            "",
        )
        .expect_err("层数不等必须失败");
        assert_eq!(err.code(), "E_GCODE_FAILED_001");
        let text = err.body();
        assert!(
            text.contains("5") && text.contains("3"),
            "错误里要带两个数：{text}"
        );
    }

    /// 头部声明缺失时补写，并且报出来 —— 不许悄悄少一行。
    #[test]
    fn a_missing_header_is_written_and_reported() {
        let out = finalize(
            v(&[
                "; HEADER_BLOCK_START",
                "; BambuStudio 02.08.02.60",
                "; HEADER_BLOCK_END",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.2",
            ]),
            "",
        )
        .expect("finalize");
        assert!(out.header_added);
        let end = out
            .lines
            .iter()
            .position(|l| l == "; HEADER_BLOCK_END")
            .expect("头部块没被破坏");
        assert_eq!(out.lines[end - 1], "; total layer number: 1");
    }

    /// **涂胶层**的塔顶没落在层顶 ⇒ 落笔/涂胶/收笔/打塔要跨两个高度，必须失败。
    #[test]
    fn a_tower_that_misses_the_glue_layer_top_is_an_error() {
        let err = finalize(
            v(&[
                "; total layer number: 2",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.6",
                "G1 Z0.6",
                "G1 X1 Y1 E1",
                ";MKP_BEGIN paint ev=1 z=0.6",
                ";Tower_Layer_Gcode",
                "G1 Z0.48;Tower Z", // 塔顶没到本层 0.6
                "G1 X2 Y2 E1",
            ]),
            "",
        )
        .expect_err("涂胶层的塔顶没齐平必须失败");
        assert_eq!(err.code(), "E_GCODE_FAILED_001");
        let text = err.body();
        assert!(
            text.contains("0.48") && text.contains("0.6"),
            "要带两个 Z：{text}"
        );
        assert!(text.contains("第 1 层"), "要带层号：{text}");
    }

    /// 没有涂胶的层允许塔顶低于层顶：快速档会把几层合成一片
    /// （见 `tower::plan::plan_converge`），中间那些片本来就落在两层之间。
    #[test]
    fn a_non_glue_layer_may_print_below_the_layer_top() {
        finalize(
            v(&[
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.6",
                "G1 Z0.6",
                "G1 X1 Y1 E1",
                ";Tower_Layer_Gcode",
                "G1 Z0.48;Tower Z",
                "G1 X2 Y2 E1",
            ]),
            "",
        )
        .expect("没有涂胶的层不该被这条拦");
    }

    /// 越过层顶仍然一律是错，与有没有涂胶无关。
    #[test]
    fn a_tower_above_the_layer_top_is_always_an_error() {
        let err = finalize(
            v(&[
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.6",
                "G1 Z0.6",
                "G1 X1 Y1 E1",
                ";Tower_Layer_Gcode",
                "G1 Z0.68;Tower Z",
                "G1 X2 Y2 E1",
            ]),
            "",
        )
        .expect_err("塔高过层顶必须失败");
        assert_eq!(err.code(), "E_GCODE_FAILED_001");
    }

    /// 注释精度造成的同层小差（`; Z_HEIGHT: 1.07273` vs 塔那行 `Z1.073`）不算错。
    #[test]
    fn a_comment_precision_difference_is_not_an_error() {
        finalize(
            v(&[
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 1.07273",
                "G1 X1 Y1 E1",
                "G1 Z1.073;Tower Z",
                "G1 X2 Y2 E1",
            ]),
            "",
        )
        .expect("0.0003 的差是注释精度，不该报错");
    }

    /// 塔之外的 Z 一律不管：涂胶笔的喷嘴高度本来就在层顶之上（笔长 + 净空），
    /// 抬笔 / 回抽 / 补料也都在别的 Z 上，它们都不是「塔压错层」。
    #[test]
    fn only_tower_z_lines_are_checked() {
        finalize(
            v(&[
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.4",
                "G1 Z0.4",
                "G1 X1 Y1 E1",
                "G1 Z4.35",  // 涂胶笔抬起后的喷嘴高度
                "G1 X2 Y2",  // 空走
                "G1 Z-0.05", // 落笔（笔尖压进上一层）
                "G1 X3 Y3",  // 涂胶
                "G1 E-5",    // 回抽
                "G1 E5.5",   // 补料
                "G1 Z0.4",
                "G1 X4 Y4 E1",
            ]),
            "",
        )
        .expect("塔以外的 Z 不该被这条拦");
    }

    /// 开了斜接缝 ⇒ 把观看端选口径的那一格压成 0（否则它按 `; CHANGE_LAYER` 定层、
    /// 层 Z 与层内几何对不上，预览会把上半截画不出来）。
    #[test]
    fn a_scarf_seam_config_is_flattened_to_zero() {
        let out = finalize(
            v(&[
                "; has_scarf_joint_seam = 1",
                "; CONFIG_BLOCK_END",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.2",
                "G1 Z0.2",
                "G1 X1 Y1 E1",
            ]),
            "",
        )
        .expect("finalize");
        assert!(out.scarf_flattened);
        assert!(out.lines.iter().any(|l| l == "; has_scarf_joint_seam = 0"));
        assert!(!out.lines.iter().any(|l| l == "; has_scarf_joint_seam = 1"));
    }

    /// 本来就 0（没开斜接缝）⇒ 一个字节都不动，也不报「改过」。
    #[test]
    fn a_zero_scarf_seam_config_is_left_alone() {
        let out = finalize(
            v(&[
                "; has_scarf_joint_seam = 0",
                "; CHANGE_LAYER",
                "; Z_HEIGHT: 0.2",
                "G1 X1 Y1 E1",
            ]),
            "",
        )
        .expect("finalize");
        assert!(!out.scarf_flattened);
        assert!(out.lines.iter().any(|l| l == "; has_scarf_joint_seam = 0"));
    }

    /// 没有这一格（非 Bambu 系产物）⇒ 不凭空造一行。
    #[test]
    fn a_missing_scarf_seam_config_is_not_invented() {
        let out = finalize(v(&["; CHANGE_LAYER", "; Z_HEIGHT: 0.2", "G1 X1 Y1 E1"]), "")
            .expect("finalize");
        assert!(!out.scarf_flattened);
        assert!(!out.lines.iter().any(|l| l.contains("has_scarf_joint_seam")));
    }

    /// 没有 `; CHANGE_LAYER` 的文件（校准片段）不参与对账，也不许被写成 0 层。
    #[test]
    fn a_file_without_layer_markers_is_left_alone() {
        let out = finalize(v(&["G1 X0 Y0", "; Z_HEIGHT: 0.2"]), "").expect("finalize");
        assert_eq!(out.layers, 0);
        assert!(!out.header_added);
        assert_eq!(out.lines[0], ";MKP_INFO version=1 tool=mkp-ssr");
    }
}
