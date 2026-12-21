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
pub mod relocate;
pub mod schedule;

pub use clearance::{
    ClearanceState, CompactClearanceParams, CompactCollisionDetail, CompactLayerSample,
    CompactOffender, CompactRelocationGrid, CompactTowerCollisionFacts, CompactTowerGeometry,
    build_clearance_state, evaluate_collision, parse_header_clearance, tower_geometry,
};
pub use relocate::find_safe_position;
pub use schedule::{CompactGate, CompactLayer, CompactSchedule, plan_compact_schedule};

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
}
