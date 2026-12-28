//! 涂胶高度判定诊断记录（2026-12-20）。
//!
//! 每次处理的输入 G-code 与参数都已存在 `_meta.json` 里；这里补的是**判断过程**：
//! 哪个涂胶块、每条涂胶移动为什么落在 `Land` / `Middle`、沿曲线每个局部位置看到了什么材料、
//! 是否被拆成子段、对应最终输出的哪一行。
//!
//! 采集是线程局部、按需开启的：管线只在请求带 [`TraceOptions`] 时开始采集，
//! 库调用 / 单元测试默认关闭（输出逐字节不变）。`embed_diag` 打开时还会向 G-code
//! 里发 `;SupportEase ...` 注释（独立命名空间，不参与 `MKP` 标记配对）。

use std::cell::RefCell;
use std::collections::HashMap;

use super::arc_geom::{Curve, Pt, parse_motion};
use super::contact_region::{CapsuleHit, GlueRun};

pub const SCHEMA_VERSION: u32 = 1;
/// 诊断注释命名空间：避开 `MKP`，且整行以 `;` 开头（纯注释，不影响打印）。
pub const COMMENT_PREFIX: &str = ";SupportEase ";
/// 移动注释的稳定前缀；管线用它把移动映射到最终输出行号。
pub const COMMENT_MOVE_PREFIX: &str = ";SupportEase move=";

/// 请求里带的记录身份（由钩子/调用方给）。
#[derive(Debug, Clone, Default)]
pub struct TraceOptions {
    pub record_id: String,
    pub kernel_version: String,
    pub kernel_commit: String,
    pub kernel_snapshot_id: String,
    pub param_snapshot_id: Option<String>,
    /// 往输出 G-code 里写 `;SupportEase ...` 注释。
    pub embed_diag: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlueDiagDoc {
    pub schema_version: u32,
    pub status: String,
    pub record_id: String,
    pub kernel: DiagKernel,
    pub input_sha256: String,
    pub param_snapshot_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub totals: DiagTotals,
    pub blocks: Vec<GlueBlockDiag>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagKernel {
    pub version: String,
    pub commit: String,
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagTotals {
    pub blocks: u64,
    pub moves: u64,
    pub split_moves: u64,
    /// 只统计 `target == "Middle"`（压模型/中间抬升档）；边缘抬笔档 `target == "Edge"` 不计入这里。
    pub middle_moves: u64,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlueBlockDiag {
    pub block_id: u64,
    pub ev: u64,
    pub layer_z: f64,
    pub support_z: f64,
    pub land_z: f64,
    pub middle_z: f64,
    pub travel_z: f64,
    pub moves: Vec<GlueMoveDiag>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlueMoveDiag {
    /// `<block_id>.<move_index>`（同一份写在注释与 JSON 里）。
    pub move_id: String,
    /// 原始 G-code 行号（1 基；几何匹配不到为 `None`）。
    pub orig_line: Option<u64>,
    /// `SupportInterface` / `SupportIroning` / `Fallback` / `Other`
    pub source: String,
    /// `line` / `arc`
    pub curve: String,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub length_mm: f64,
    /// 最终生效的目标档：`Land` / `Middle`
    pub target: String,
    /// 最终生效理由（材料关系、熨烫豁免、边缘带……）
    pub reason: String,
    /// 是否被拆成多个子段（本行是拆分产物之一）。
    pub split: bool,
    pub local_runs: Vec<LocalRunDiag>,
    /// 最终产物中的行号（1 基；按 `;SupportEase move=` 注释回填）。
    pub output_lines: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRunDiag {
    pub t0: f64,
    pub t1: f64,
    pub target: String,
    pub reason: String,
    pub sample_count: usize,
    pub support_same: bool,
    pub model_same: bool,
    pub model_below: bool,
    pub support_below: bool,
    pub model_above: bool,
    pub near_model_inflated: bool,
    pub nearest_model: Option<MaterialHitDiag>,
    pub nearest_support: Option<MaterialHitDiag>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialHitDiag {
    pub layer_z: f64,
    pub feature: String,
    pub source_line: u32,
    pub distance_mm: f64,
    pub half_width_mm: f64,
}

fn hit_diag(h: Option<CapsuleHit>) -> Option<MaterialHitDiag> {
    h.map(|h| MaterialHitDiag {
        layer_z: h.layer_z,
        feature: h.feature.to_owned(),
        source_line: h.source_line,
        distance_mm: h.distance,
        half_width_mm: h.half_width,
    })
}

fn run_diag(r: &GlueRun) -> LocalRunDiag {
    LocalRunDiag {
        t0: r.t0,
        t1: r.t1,
        target: if r.conflict { "Middle" } else { "Land" }.to_owned(),
        reason: r.reason.to_owned(),
        sample_count: r.sample_count,
        support_same: r.relation.support_same,
        model_same: r.relation.model_same,
        model_below: r.relation.model_below,
        support_below: r.relation.support_below,
        model_above: r.relation.model_above,
        near_model_inflated: r.relation.near_model_inflated,
        nearest_model: hit_diag(r.relation.nearest_model),
        nearest_support: hit_diag(r.relation.nearest_support),
    }
}

/// 一条涂胶移动被记录时的输入。
pub(crate) struct MoveRecordInput<'a> {
    pub source: &'a str,
    pub curve: Curve,
    pub target: &'static str,
    pub reason: &'static str,
    pub runs: &'a [GlueRun],
}

/// 原始 G-code 里的支撑/熨烫挤出曲线，用来给输出的（可能被裁剪/拆分的）移动找原行号。
struct OrigIndex {
    by_z: HashMap<i64, Vec<OrigCurve>>,
}

struct OrigCurve {
    line: u64,
    curve: Curve,
}

fn z_key(z: f64) -> i64 {
    (z * 1000.0).round() as i64
}

fn curve_contains(curve: &Curve, p: Pt, tol: f64) -> bool {
    match curve {
        Curve::Line { from, to } => {
            let vx = to.0 - from.0;
            let vy = to.1 - from.1;
            let l2 = vx * vx + vy * vy;
            let dist = if l2 < 1e-12 {
                ((p.0 - from.0).powi(2) + (p.1 - from.1).powi(2)).sqrt()
            } else {
                let t = (((p.0 - from.0) * vx + (p.1 - from.1) * vy) / l2).clamp(0.0, 1.0);
                ((p.0 - (from.0 + t * vx)).powi(2) + (p.1 - (from.1 + t * vy)).powi(2)).sqrt()
            };
            dist <= tol
        }
        Curve::Arc(a) => {
            let d = ((p.0 - a.center.0).powi(2) + (p.1 - a.center.1).powi(2)).sqrt();
            if (d - a.radius).abs() > tol {
                return false;
            }
            if a.sweep.abs() >= std::f64::consts::TAU - 1e-6 {
                return true;
            }
            let ang = (p.1 - a.center.1).atan2(p.0 - a.center.0);
            let mut delta = ang - a.start_angle;
            if a.sweep >= 0.0 {
                while delta < -1e-9 {
                    delta += std::f64::consts::TAU;
                }
                delta <= a.sweep + 1e-6
            } else {
                while delta > 1e-9 {
                    delta -= std::f64::consts::TAU;
                }
                delta >= a.sweep - 1e-6
            }
        }
    }
}

impl OrigIndex {
    fn build(content: &[String]) -> Self {
        let mut by_z: HashMap<i64, Vec<OrigCurve>> = HashMap::new();
        let mut z = 0.0f64;
        let mut in_support_feature = false;
        let mut pen: Option<Pt> = None;
        for (idx, line) in content.iter().enumerate() {
            let t = line.trim();
            if crate::gcode::has_slicer_comment_prefix(t, "Z_HEIGHT: ") {
                if let Some(v) = t
                    .rsplit(':')
                    .next()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                {
                    z = v;
                    pen = None;
                }
                continue;
            }
            if crate::gcode::has_slicer_comment_prefix(t, "FEATURE: ") {
                in_support_feature = crate::gcode::is_support_material_feature(t);
                continue;
            }
            let Some(pm) = parse_motion(pen, t) else {
                continue;
            };
            pen = Some(pm.to);
            if pm.arc_parse_failed {
                continue;
            }
            let has_e = pm.e.is_some_and(|e| e >= 0.0);
            if has_e && in_support_feature {
                by_z.entry(z_key(z)).or_default().push(OrigCurve {
                    line: idx as u64 + 1,
                    curve: pm.curve,
                });
            }
        }
        Self { by_z }
    }

    fn find_line(&self, support_z: f64, curve: &Curve) -> Option<u64> {
        let target = self.by_z.get(&z_key(support_z))?;
        let probes = [curve.from(), curve.point_at(0.5), curve.to()];
        for oc in target {
            if probes.iter().all(|p| curve_contains(&oc.curve, *p, 0.02)) {
                return Some(oc.line);
            }
        }
        None
    }
}

struct BlockDraft {
    block_id: u64,
    ev: u64,
    layer_z: f64,
    support_z: f64,
    land_z: f64,
    middle_z: f64,
    travel_z: f64,
    moves: Vec<GlueMoveDiag>,
    move_seq: u64,
}

struct Capture {
    options: TraceOptions,
    orig: OrigIndex,
    doc: GlueDiagDoc,
    current: Option<BlockDraft>,
    completed: Vec<GlueBlockDiag>,
    block_seq: u64,
    /// 被 `split_segments_for_local_heights` 拆出来的子曲线（匹配输出移动 → `split=true`）。
    split_curves: Vec<Curve>,
}

thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

/// 采集守卫：离开作用域自动清空（异常/提前返回不残留）。
pub struct CaptureGuard {
    active: bool,
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        if self.active {
            CAPTURE.with(|c| {
                *c.borrow_mut() = None;
            });
        }
    }
}

/// 开始一次诊断采集（管线在读完输入之后、pass1 之前调用）。
pub fn start_capture(options: TraceOptions, content: &[String]) -> CaptureGuard {
    let orig = OrigIndex::build(content);
    let doc = GlueDiagDoc {
        schema_version: SCHEMA_VERSION,
        status: "ok".to_owned(),
        record_id: options.record_id.clone(),
        kernel: DiagKernel {
            version: options.kernel_version.clone(),
            commit: options.kernel_commit.clone(),
            snapshot_id: options.kernel_snapshot_id.clone(),
        },
        input_sha256: String::new(),
        param_snapshot_id: options.param_snapshot_id.clone(),
        error: None,
        totals: DiagTotals::default(),
        blocks: Vec::new(),
    };
    CAPTURE.with(|c| {
        *c.borrow_mut() = Some(Capture {
            options,
            orig,
            doc,
            current: None,
            completed: Vec::new(),
            block_seq: 0,
            split_curves: Vec::new(),
        });
    });
    CaptureGuard { active: true }
}

pub fn is_active() -> bool {
    CAPTURE.with(|c| c.borrow().is_some())
}

pub fn embed_enabled() -> bool {
    CAPTURE.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|cap| cap.options.embed_diag)
    })
}

/// 开始一个涂胶块，返回 block id（未采集时返回 0）。
#[allow(clippy::too_many_arguments)]
pub fn begin_block(
    ev: u64,
    layer_z: f64,
    support_z: f64,
    land_z: f64,
    middle_z: f64,
    travel_z: f64,
) -> u64 {
    CAPTURE.with(|c| {
        let mut guard = c.borrow_mut();
        let Some(cap) = guard.as_mut() else {
            return 0;
        };
        cap.block_seq += 1;
        let block_id = cap.block_seq;
        cap.current = Some(BlockDraft {
            block_id,
            ev,
            layer_z,
            support_z,
            land_z,
            middle_z,
            travel_z,
            moves: Vec::new(),
            move_seq: 0,
        });
        block_id
    })
}

/// 登记一条被局部材料关系拆出来的子曲线（未采集时 no-op）。
pub(crate) fn mark_split_curve(curve: Curve) {
    CAPTURE.with(|c| {
        let mut guard = c.borrow_mut();
        let Some(cap) = guard.as_mut() else {
            return;
        };
        if cap.current.is_some() {
            cap.split_curves.push(curve);
        }
    });
}

fn curves_close(a: &Curve, b: &Curve) -> bool {
    let near = |x: (f64, f64), y: (f64, f64)| (x.0 - y.0).abs() < 0.01 && (x.1 - y.1).abs() < 0.01;
    a.is_arc() == b.is_arc()
        && near(a.from(), b.from())
        && near(a.to(), b.to())
        && near(a.point_at(0.5), b.point_at(0.5))
}

/// 结束当前块并归档。
pub fn end_block() {
    CAPTURE.with(|c| {
        let mut guard = c.borrow_mut();
        let Some(cap) = guard.as_mut() else {
            return;
        };
        let Some(b) = cap.current.take() else {
            return;
        };
        cap.completed.push(GlueBlockDiag {
            block_id: b.block_id,
            ev: b.ev,
            layer_z: b.layer_z,
            support_z: b.support_z,
            land_z: b.land_z,
            middle_z: b.middle_z,
            travel_z: b.travel_z,
            moves: b.moves,
        });
    });
}

/// 记录一条涂胶移动，返回它的 `move_id`（未采集时返回空串）。
pub(crate) fn record_move(input: MoveRecordInput<'_>) -> String {
    CAPTURE.with(|c| {
        let mut guard = c.borrow_mut();
        let Some(cap) = guard.as_mut() else {
            return String::new();
        };
        let Some(block) = cap.current.as_mut() else {
            return String::new();
        };
        block.move_seq += 1;
        let move_id = format!("{}.{}", block.block_id, block.move_seq);
        let orig_line = cap.orig.find_line(block.support_z, &input.curve);
        let split = cap
            .split_curves
            .iter()
            .any(|c| curves_close(c, &input.curve));
        let local_runs = input.runs.iter().map(run_diag).collect();
        block.moves.push(GlueMoveDiag {
            move_id: move_id.clone(),
            orig_line,
            source: input.source.to_owned(),
            curve: if input.curve.is_arc() { "arc" } else { "line" }.to_owned(),
            from: [input.curve.from().0, input.curve.from().1],
            to: [input.curve.to().0, input.curve.to().1],
            length_mm: input.curve.length(),
            target: input.target.to_owned(),
            reason: input.reason.to_owned(),
            split,
            local_runs,
            output_lines: Vec::new(),
        });
        move_id
    })
}

/// 结束采集：回填输入哈希、按注释映射最终输出行号，返回完整文档。
pub fn finish_capture(input_sha256: &str) -> Option<GlueDiagDoc> {
    end_block();
    CAPTURE.with(|c| {
        let mut guard = c.borrow_mut();
        let cap = guard.as_mut()?;
        let mut doc = cap.doc.clone();
        doc.input_sha256 = input_sha256.to_owned();
        doc.blocks = cap.completed.clone();
        let blocks = cap.completed.iter();
        let totals = DiagTotals {
            blocks: doc.blocks.len() as u64,
            moves: blocks.clone().map(|b| b.moves.len() as u64).sum(),
            split_moves: blocks
                .clone()
                .flat_map(|b| b.moves.iter())
                .filter(|m| m.split)
                .count() as u64,
            middle_moves: blocks
                .flat_map(|b| b.moves.iter())
                .filter(|m| m.target == "Middle")
                .count() as u64,
        };
        doc.totals = totals;
        Some(doc)
    })
}

/// 按最终产物里的 `;SupportEase move=<id>` 注释回填每个移动的输出行号（1 基）。
pub fn map_output_lines(doc: &mut GlueDiagDoc, out_lines: &[String]) {
    let mut map: HashMap<String, u64> = HashMap::new();
    let mut pending: Option<String> = None;
    for (idx, line) in out_lines.iter().enumerate() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix(COMMENT_MOVE_PREFIX) {
            let id = rest.split_whitespace().next().unwrap_or("").to_owned();
            if !id.is_empty() {
                pending = Some(id);
            }
            continue;
        }
        if let Some(id) = pending.as_ref() {
            let is_motion = (t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
                && (t.contains('X') || t.contains('Y'))
                && !t.starts_with("G1 F");
            if is_motion {
                map.insert(id.clone(), idx as u64 + 1);
                pending = None;
            }
        }
    }
    for b in &mut doc.blocks {
        for m in &mut b.moves {
            if let Some(line) = map.get(&m.move_id) {
                m.output_lines = vec![*line];
            }
        }
    }
}

/// 失败 / 取消那一条出口用的最小文档（没有采集到块）。
pub fn failure_doc(
    options: &TraceOptions,
    input_sha256: &str,
    status: &str,
    error: Option<&str>,
) -> GlueDiagDoc {
    GlueDiagDoc {
        schema_version: SCHEMA_VERSION,
        status: status.to_owned(),
        record_id: options.record_id.clone(),
        kernel: DiagKernel {
            version: options.kernel_version.clone(),
            commit: options.kernel_commit.clone(),
            snapshot_id: options.kernel_snapshot_id.clone(),
        },
        input_sha256: input_sha256.to_owned(),
        param_snapshot_id: options.param_snapshot_id.clone(),
        error: error.map(str::to_owned),
        totals: DiagTotals::default(),
        blocks: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_doc_is_serializable_and_keeps_identity() {
        let opts = TraceOptions {
            record_id: "51968.5_20261220_154505".into(),
            kernel_version: "1.2.3".into(),
            kernel_commit: "abc".into(),
            kernel_snapshot_id: "snap".into(),
            param_snapshot_id: Some("param".into()),
            embed_diag: true,
        };
        let doc = failure_doc(&opts, "sha", "failed", Some("boom"));
        let json = serde_json::to_value(&doc).unwrap();
        assert_eq!(json["schemaVersion"], SCHEMA_VERSION);
        assert_eq!(json["status"], "failed");
        assert_eq!(json["recordId"], "51968.5_20261220_154505");
        assert_eq!(json["totals"]["moves"], 0);
    }

    #[test]
    fn map_output_lines_matches_comment_to_next_xy_move() {
        let mut doc = GlueDocTestBuilder::sample();
        let out = vec![
            ";SupportEase move=1.1 target=Land reason=on_support".to_string(),
            "G1 F3000.0".to_string(),
            "G1 Z57.3".to_string(),
            "G1 X1 Y2".to_string(),
        ];
        map_output_lines(&mut doc, &out);
        assert_eq!(doc.blocks[0].moves[0].output_lines, vec![4]);
    }

    struct GlueDocTestBuilder;
    impl GlueDocTestBuilder {
        fn sample() -> GlueDiagDoc {
            GlueDiagDoc {
                schema_version: 1,
                status: "ok".into(),
                record_id: "r".into(),
                kernel: DiagKernel {
                    version: "v".into(),
                    commit: "c".into(),
                    snapshot_id: "s".into(),
                },
                input_sha256: "sha".into(),
                param_snapshot_id: None,
                error: None,
                totals: DiagTotals::default(),
                blocks: vec![GlueBlockDiag {
                    block_id: 1,
                    ev: 1,
                    layer_z: 1.0,
                    support_z: 0.8,
                    land_z: 2.0,
                    middle_z: 4.0,
                    travel_z: 8.0,
                    moves: vec![GlueMoveDiag {
                        move_id: "1.1".into(),
                        orig_line: None,
                        source: "SupportInterface".into(),
                        curve: "line".into(),
                        from: [0.0, 0.0],
                        to: [1.0, 2.0],
                        length_mm: 2.0,
                        target: "Land".into(),
                        reason: "on_support".into(),
                        split: false,
                        local_runs: vec![],
                        output_lines: vec![],
                    }],
                }],
            }
        }
    }
}
