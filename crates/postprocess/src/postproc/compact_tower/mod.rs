//! **无稀疏层压缩塔**（`wiping.tower_no_sparse_layers`）—— 独立于原版碰撞检测。
//!
//! 三个子模块：
//!
//! - [`schedule`]：只根据 pass1 输出规划「哪些层保留塔片 / 每层压缩塔顶」，纯函数；
//! - [`clearance`]：从 G-code 头部读工具头净空参数、按层扫描模型几何并判定碰撞；
//! - [`relocate`]：按新净空规则找最近的另一处塔位（只读，不动 IR）。
//!
//! 开关关闭时本模块的产出一律不参与 pass2 的输出；原版 `disk::collision` 一字不动。

pub mod clearance;
pub mod head_profile;
pub mod relocate;
pub mod schedule;

use crate::ir::Ir;

pub use clearance::{
    ClearanceState, CompactClearanceParams, CompactCollisionDetail, CompactHeadLayer,
    CompactLayerSample, CompactOffender, CompactRelocationGrid, CompactTowerCollisionFacts,
    CompactTowerGeometry, build_clearance_state, evaluate_at, evaluate_collision,
    parse_header_clearance, tower_geometry, tower_geometry_at,
};
pub use relocate::{PlacementCandidate, find_safe_position, search_safe_positions};
pub use schedule::{CompactGate, CompactLayer, CompactSchedule, plan_compact_schedule};

/// 从原始 G-code 估算无稀疏层的压缩塔顶（mm）；不适用时返回 `None`。
///
/// 只用来给旧碰撞检测 / 自动摆塔换塔高：原始文件里还没有 pass1 插的涂胶标记，
/// 这里按「支撑界面层会换笔」的既有口径补一份临时标记，再走同一个纯规划器；
/// 不复制 pass1 的路径生成逻辑，也不改 `disk::collision` 的原版判定。
pub fn estimate_compact_top_z(content: &[String], ir: &Ir) -> Option<f64> {
    use crate::gcode::match_slicer_comment;
    use crate::ir::num_strip;

    if !ir.tower.no_sparse_layers
        || !ir.tower.use_towers
        || ir.safety.is_calibration_mode
        || ir.debug.is_some()
    {
        return None;
    }
    let mut synthetic: Vec<String> = Vec::with_capacity(content.len());
    let mut layer_z: Option<f64> = None;
    for line in content {
        let t = line.trim();
        if match_slicer_comment(t, "Z_HEIGHT: ") {
            layer_z = num_strip(t).first().copied();
        }
        if layer_z.is_some()
            && crate::gcode::has_slicer_comment_prefix(t, "FEATURE: Support interface")
        {
            synthetic.push(format!(";MKP_BEGIN paint ev=0 z={}", layer_z?));
            synthetic.push(";MKP_END paint".to_string());
        }
        synthetic.push(line.clone());
    }
    if !matches!(schedule::compact_gate(&synthetic, ir), CompactGate::Ok) {
        return None;
    }
    let sched = schedule::plan_compact_schedule(&synthetic, ir);
    if sched.has_glue_event && sched.final_top_z > 0.0 {
        Some(sched.final_top_z)
    } else {
        None
    }
}

/// 把头部 `; max_z_height:` 换成压缩塔顶，不改 `disk::collision` 的任何一行。
/// `max_z_of` 先认这一行，所以塔框外扩会按压缩塔高算；没有这一行就插在实体 G-code 之前。
fn with_max_z_height(content: &[String], height: f64) -> Vec<String> {
    let mut out = content.to_vec();
    let marker = format!("; max_z_height: {height}");
    if let Some(line) = out
        .iter_mut()
        .find(|l| l.trim_start().starts_with("; max_z_height:"))
    {
        *line = marker;
    } else {
        let at = out
            .iter()
            .position(|l| !l.trim().is_empty() && !l.trim_start().starts_with(';'))
            .unwrap_or(out.len());
        out.insert(at, marker);
    }
    out
}

/// 旧碰撞检测 / 自动摆塔入口：无稀疏层适用时用压缩塔顶算塔框与候选，
/// 其它情形逐字走原来的 `disk::detect_tower_collision`。
pub fn detect_tower_collision_for_compact(
    content: &[String],
    ir: &Ir,
) -> crate::postproc::disk::collision::CollisionResult {
    match estimate_compact_top_z(content, ir) {
        Some(height) => {
            let adjusted = with_max_z_height(content, height);
            crate::postproc::disk::detect_tower_collision(&adjusted, ir)
        }
        None => crate::postproc::disk::detect_tower_collision(content, ir),
    }
}

/// 把 pass1 预生成的塔位定位行随挪塔一起平移。
///
/// pass1 在每条 `;Prepare for next tower` 之前按当时的 `wiper_x/y` 写好一行塔位定位运动；
/// 挪塔只改 `ir.wiping`，不会回头重写已经生成好的行。这里按相邻关系找到这些锚点行，
/// 只平移它们出现过的 X/Y 轴，保留原小数位数与行尾注释，其它行一字不动。
/// 返回实际改写的行数（没有可平移的锚点时为 0）。
pub fn rebase_tower_anchors(lines: &mut [String], dx: f64, dy: f64) -> usize {
    if dx == 0.0 && dy == 0.0 {
        return 0;
    }
    let mut changed = 0usize;
    for i in 0..lines.len() {
        if !lines[i]
            .trim()
            .contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER)
        {
            continue;
        }
        /* 紧邻前（跳过空行）的那一行才是锚点；不是 G1 定位行就什么都不改。 */
        let mut j = i;
        while j > 0 {
            j -= 1;
            if lines[j].trim().is_empty() {
                continue;
            }
            if let Some(shifted) = shift_anchor_line(&lines[j], dx, dy) {
                lines[j] = shifted;
                changed += 1;
            }
            break;
        }
    }
    changed
}

/// 短涂胶跳过塔片的层：删掉 pass1 为该层写出的塔位定位锚点行（紧邻 `;Prepare for next tower` 前）。
///
/// 只删纯 `G1 X.. Y..`（无 E/Z/F 业务载荷），其它行、非跳过层、`use_towers=false` 时一字不动。
/// 返回实际删除的行数。必须在挪塔 `rebase_tower_anchors` 之前调用。
pub fn strip_skipped_tower_anchors(lines: &mut Vec<String>, schedule: &CompactSchedule) -> usize {
    let mut layer_seq = 0usize;
    let mut cur_layer: Option<usize> = None;
    let mut remove: Vec<usize> = Vec::new();
    for i in 0..lines.len() {
        let t = lines[i].trim();
        if crate::gcode::match_slicer_comment(t, "Z_HEIGHT: ") {
            cur_layer = Some(layer_seq);
            layer_seq += 1;
            continue;
        }
        if !t.contains(crate::gcode::MARKER_PREPARE_NEXT_TOWER) {
            continue;
        }
        let Some(idx) = cur_layer else { continue };
        if !schedule.layer(idx).is_some_and(|l| l.short_glue_skip) {
            continue;
        }
        let mut j = i;
        while j > 0 {
            j -= 1;
            if lines[j].trim().is_empty() {
                continue;
            }
            if is_tower_anchor_line(&lines[j]) {
                remove.push(j);
            }
            break;
        }
    }
    remove.sort_unstable();
    remove.dedup();
    let removed = remove.len();
    for &j in remove.iter().rev() {
        lines.remove(j);
    }
    removed
}

/// 是否纯 `G1 X/Y` 定位锚点：不带 E / Z / F 等载荷，必须有 X 或 Y 数值。
fn is_tower_anchor_line(line: &str) -> bool {
    let code = line.split(';').next().unwrap_or("").trim();
    let Some(rest) = code.strip_prefix("G1") else {
        return false;
    };
    if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut has_xy = false;
    for tok in rest.split_whitespace() {
        let (axis, val) = tok.split_at(tok.len().min(1));
        if !matches!(axis, "X" | "Y") {
            return false;
        }
        if val.parse::<f64>().ok().is_none_or(|v| !v.is_finite()) {
            return false;
        }
        has_xy = true;
    }
    has_xy
}

/// 解析一行 `G1` 定位运动并平移 X/Y；带 E、缺 X/Y、或不是 G1 时返回 `None`。
fn shift_anchor_line(line: &str, dx: f64, dy: f64) -> Option<String> {
    let (head, tail) = match line.find(';') {
        Some(idx) => (&line[..idx], &line[idx..]),
        None => (line, ""),
    };
    let trimmed = head.trim_start();
    let rest = trimmed.strip_prefix("G1")?;
    let next = rest.chars().next()?;
    if next.is_ascii_digit() {
        return None;
    }
    struct AxisToken {
        num_start: usize,
        num_end: usize,
        axis: char,
        text: String,
    }
    let bytes = head.as_bytes();
    let mut tokens: Vec<AxisToken> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'X' || b == b'Y' || b == b'E')
            && !(i > 0 && (bytes[i - 1] as char).is_ascii_alphabetic())
            && i + 1 < bytes.len()
        {
            let mut k = i + 1;
            if bytes[k] == b'+' || bytes[k] == b'-' {
                k += 1;
            }
            let digits_start = k;
            while k < bytes.len() && (bytes[k].is_ascii_digit() || bytes[k] == b'.') {
                k += 1;
            }
            let text = &head[i + 1..k];
            let has_digit = head[digits_start..k].bytes().any(|c| c.is_ascii_digit());
            let dot_count = text.bytes().filter(|c| *c == b'.').count();
            if has_digit
                && dot_count <= 1
                && text.parse::<f64>().map(|v| v.is_finite()).unwrap_or(false)
            {
                tokens.push(AxisToken {
                    num_start: i + 1,
                    num_end: k,
                    axis: b as char,
                    text: text.to_string(),
                });
                i = k;
                continue;
            }
        }
        i += 1;
    }
    if tokens.iter().any(|t| t.axis == 'E') {
        return None;
    }
    if !tokens.iter().any(|t| t.axis == 'X' || t.axis == 'Y') {
        return None;
    }
    let mut out = head.to_string();
    let mut any = false;
    for t in tokens.iter().rev() {
        let delta = match t.axis {
            'X' => dx,
            'Y' => dy,
            _ => continue,
        };
        if delta == 0.0 {
            continue;
        }
        let value: f64 = t.text.parse().ok()?;
        let decimals = match t.text.find('.') {
            Some(d) => t.text.len() - d - 1,
            None => 0,
        };
        let formatted = format_fixed(value + delta, decimals);
        out.replace_range(t.num_start..t.num_end, &formatted);
        any = true;
    }
    if !any {
        return None;
    }
    Some(
        format!("{out}{tail}")
            .trim_start_matches([' ', '\t'])
            .to_string(),
    )
}

/// 按原小数位数格式化，避免 `-0.00` 这种负零尾巴。
fn format_fixed(v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v);
    if let Some(stripped) = s.strip_prefix('-')
        && stripped.chars().all(|c| c == '0' || c == '.')
    {
        return stripped.to_string();
    }
    s
}

use serde::{Deserialize, Serialize};

/// 无稀疏层碰撞时问人的窄接口（与原版 [`crate::postproc::disk::TowerAsk`] 平行，互不替代）。
pub trait CompactTowerAsk {
    /// 问一次。`candidate` 为 `None` = 板上找不到安全位置。
    fn ask(
        &mut self,
        facts: &CompactTowerCollisionFacts,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
    ) -> CompactTowerAskOutcome;

    /// 复检回告：`after = None` 干净；`Some(facts)` 挪完仍撞。
    fn verified(&mut self, _after: Option<&CompactTowerCollisionFacts>) {}
}

/// 那一问的答复（四值，不许把取消/失败压成 None）。
#[derive(Debug, Clone, PartialEq)]
pub enum CompactTowerAskOutcome {
    Moved([f64; 2]),
    Declined,
    TimedOut,
    Cancelled,
    Failed { message: String },
}

/// 无稀疏层这一趟的归档记录（`_meta.json` 顶层 `noSparseTower`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTowerRecord {
    /// 开关是否开着。
    pub enabled: bool,
    /// 这一趟是否真的执行了压缩调度。
    pub applied: bool,
    /// `applied == false` 的原因（稳定串，界面按它取文案）。
    pub skip_reason: Option<String>,
    pub layers_total: usize,
    pub layers_retained: usize,
    pub layers_skipped: usize,
    pub first_layer_z: f64,
    pub compacted_top_z: f64,
    /// 保留层的压缩高度采样（按层序升序，封顶).
    pub layers: Vec<CompactLayerSample>,
    /// 碰撞事实（`None` = 没撞）。
    pub collision: Option<CompactTowerCollisionFacts>,
    /// 撞了之后怎么处理的（`None` = 没撞）。
    pub relocation: Option<CompactTowerRelocation>,
    /// 因短涂胶跳过塔片的层数（不参与碰撞判定）。
    #[serde(default)]
    pub skipped_tower_layers: usize,
    /// 最终落位（原地或挪后）的完整图示事实；成功趟用它画新位置。
    #[serde(default)]
    pub final_facts: Option<CompactTowerCollisionFacts>,
    /// 最终落位复检仍撞的事实（候选均被拒绝时的失败诊断）。
    #[serde(default)]
    pub final_collision: Option<CompactTowerCollisionFacts>,
    /// 最终复检结论：`None` 未复检、`Some(true)` 干净、`Some(false)` 仍撞。
    #[serde(default)]
    pub verified: Option<bool>,
}

/// 无稀疏层碰撞的挪塔记录。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTowerRelocation {
    /// `auto` / `relocate` / `model` / `timeout` / `unavailable` / `off`
    pub choice: String,
    pub from: [f64; 2],
    pub to: Option<[f64; 2]>,
    pub moved_mm: f64,
    pub verified: Option<bool>,
    pub before: Option<CompactTowerCollisionFacts>,
    /// 当时搜到的安全候选（即使没挪，如超时/用户选自己挪，界面也要显示"建议塔位"）。
    #[serde(default)]
    pub candidate: Option<[f64; 2]>,
}
