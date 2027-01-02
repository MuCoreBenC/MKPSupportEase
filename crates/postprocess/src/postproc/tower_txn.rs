//! 擦料塔统一事务：调度/净空/碰撞判定/挪塔决策/复检/应用只有这一条链。
//!
//! 同一份派生结果贯穿压缩与非压缩两种塔形态：
//! - 压缩（`tower.no_sparse_layers` 开启且门控通过）：按压缩调度逐保留层判净空，
//!   跳过塔片的层不产生回塔运动，不参与碰撞判定；
//! - 非压缩：沿用原版塔框/占用/禁区判据，但同样在一次事务里完成询问与复检；
//! - 挪塔候选、复检与应用共用同一判据；`tower_no_sparse_support_purge`、
//!   `skip_tower` 及秒数等开关只在这一处参与派生。

use serde::{Deserialize, Serialize};

use crate::diag::{CancelToken, PostprocError};
use crate::ir::{Ir, TowerRelocateModeIr};
use crate::postproc::compact_tower::clearance::{
    build_clearance_state, collision_detail, evaluate_at, layer_samples_for_record,
    parse_header_clearance, printable_of, tower_geometry, tower_geometry_at,
};
use crate::postproc::compact_tower::relocate::search_safe_positions;
use crate::postproc::compact_tower::schedule::{CompactGate, compact_gate, plan_compact_schedule};
use crate::postproc::compact_tower::{
    CompactLayerSample, CompactSchedule, CompactTowerCollisionFacts, CompactTowerRecord,
    CompactTowerRelocation,
};
use crate::postproc::disk::collision::{
    Box4, CollisionFacts, ModelFootprint, auto_tower_position_for_facts, detect_tower_collision,
    model_footprint_with_projections, occupancy_of,
};

/// 一趟擦料塔事务的统一记录（归档顶层 `towerTxn` / 报告只读这一份）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TowerTxnRecord {
    pub enabled: bool,
    pub applied: bool,
    pub compression: bool,
    #[serde(default)]
    pub skip_reason: Option<String>,
    pub layers_total: usize,
    pub layers_retained: usize,
    pub layers_skipped: usize,
    /// 因“短涂胶跳过塔片”而不产生塔运动的层数（不参与碰撞判定）。
    #[serde(default)]
    pub skipped_tower_layers: usize,
    pub first_layer_z: f64,
    pub compacted_top_z: f64,
    #[serde(default)]
    pub layers: Vec<CompactLayerSample>,
    #[serde(default)]
    pub collision: Option<TowerTxnCollision>,
    #[serde(default)]
    pub relocation: Option<TowerTxnRelocation>,
    /// 最终落位（原地或挪后）的完整图示事实；成功趟用它画新位置。
    #[serde(default)]
    pub final_facts: Option<CompactTowerCollisionFacts>,
    /// 最终落位复检仍撞的事实（候选均被拒绝时的失败诊断）。
    #[serde(default)]
    pub final_collision: Option<TowerTxnCollision>,
    /// 最终复检结论：`None` 未复检、`Some(true)` 干净、`Some(false)` 仍撞。
    #[serde(default)]
    pub verified: Option<bool>,
}

/// 统一碰撞事实：压缩档带三视角净空事实，非压缩档带原版俯视碰撞事实。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TowerTxnCollision {
    /// `compact` / `legacy` / `compressed`（同一趟压缩模式失败时的普通事实）
    pub mode: String,
    #[serde(default)]
    pub compact: Option<CompactTowerCollisionFacts>,
    #[serde(default)]
    pub legacy: Option<CollisionFacts>,
    #[serde(default)]
    pub candidate: Option<[f64; 2]>,
    #[serde(default)]
    pub current: [f64; 2],
    #[serde(default)]
    pub tower_height: f64,
    #[serde(default)]
    pub conflict_count: i64,
}

/// 挪塔记录（统一从 / 到 / 复检结果）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TowerTxnRelocation {
    /// `auto` / `relocate` / `model` / `timeout` / `unavailable` / `off`
    pub choice: String,
    pub from: [f64; 2],
    pub to: Option<[f64; 2]>,
    pub moved_mm: f64,
    pub verified: Option<bool>,
    #[serde(default)]
    pub before: Option<TowerTxnCollision>,
}

/// 统一问句回调：一条通道承载压缩/非压缩两档。
pub trait TowerTxnAsk {
    fn ask(
        &mut self,
        record: &TowerTxnRecord,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
        tower_height: f64,
    ) -> TowerTxnAskOutcome;

    /// 复检回告：`after = None` 干净；`Some(record)` 挪完仍撞。
    fn verified(&mut self, _after: Option<&TowerTxnRecord>) {}
}

#[derive(Debug, Clone, PartialEq)]
pub enum TowerTxnAskOutcome {
    Moved([f64; 2]),
    Declined,
    TimedOut,
    Cancelled,
    Failed { message: String },
}

/// 事务产物：`schedule` 只在压缩模式需要交给 pass2；`record` 供结果/归档/界面统一消费。
pub struct TowerTxnOutcome {
    pub schedule: Option<CompactSchedule>,
    pub record: Option<TowerTxnRecord>,
    /// 压缩事务这一趟算好的模型俯视几何；报告页直接复用，不再二次扫描。
    pub model_footprint: Option<ModelFootprint>,
    /// 这一阶段里等用户作答（挪塔/压缩询问）的毫秒数；没问过就是 0。
    pub wait_ms: u64,
}

/// 包装真实问答回调并计下等待墙钟时间（报告「避让检查」要拆处理/等待）。
struct TimedAsk<'a> {
    inner: &'a mut dyn TowerTxnAsk,
    wait_ms: std::rc::Rc<std::cell::Cell<u64>>,
}

impl TowerTxnAsk for TimedAsk<'_> {
    fn ask(
        &mut self,
        record: &TowerTxnRecord,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
        tower_height: f64,
    ) -> TowerTxnAskOutcome {
        let started = std::time::Instant::now();
        let outcome = self.inner.ask(record, candidate, current, tower_height);
        let spent = started.elapsed().as_millis() as u64;
        self.wait_ms.set(self.wait_ms.get().saturating_add(spent));
        outcome
    }

    fn verified(&mut self, after: Option<&TowerTxnRecord>) {
        self.inner.verified(after);
    }
}

/// 把同一份真实模型几何灌进事实（与报告 `modelMap` 同源）。
fn attach_model_geometry(facts: &mut CompactTowerCollisionFacts, foot: &ModelFootprint) {
    facts.model_polygons = foot.polygons.clone();
    facts.model_outlines = foot.outlines.clone();
    facts.model_boxes = foot
        .boxes
        .iter()
        .map(|b| Box4 {
            x_min: b.x_min,
            x_max: b.x_max,
            y_min: b.y_min,
            y_max: b.y_max,
        })
        .collect();
    facts.model_raster = foot.raster.clone();
    facts.front_raster = foot.front_raster.clone();
    facts.side_raster = foot.side_raster.clone();
}

impl TowerTxnRecord {
    pub fn from_compact(old: &CompactTowerRecord) -> Self {
        Self {
            enabled: old.enabled,
            applied: old.applied,
            compression: old.enabled && old.applied,
            skip_reason: old.skip_reason.clone(),
            layers_total: old.layers_total,
            layers_retained: old.layers_retained,
            layers_skipped: old.layers_skipped,
            skipped_tower_layers: old.skipped_tower_layers,
            first_layer_z: old.first_layer_z,
            compacted_top_z: old.compacted_top_z,
            layers: old.layers.clone(),
            collision: old.collision.as_ref().map(|c| TowerTxnCollision {
                mode: "compact".to_string(),
                compact: Some(c.clone()),
                legacy: None,
                /* 挪塔当时搜到的候选与当前塔位：超时/选自己挪时也要画得出"建议塔位"，
                且「当前」不许退回 [0,0]（见 `from_compact` 的调用方） */
                candidate: old.relocation.as_ref().and_then(|r| r.candidate),
                current: old
                    .relocation
                    .as_ref()
                    .map(|r| r.from)
                    .unwrap_or([c.tower_bbox.x_min, c.tower_bbox.y_min]),
                tower_height: old.compacted_top_z,
                conflict_count: c.worst.cell_count as i64,
            }),
            relocation: old.relocation.as_ref().map(|r| TowerTxnRelocation {
                choice: r.choice.clone(),
                from: r.from,
                to: r.to,
                moved_mm: r.moved_mm,
                verified: r.verified,
                before: r.before.as_ref().map(|c| TowerTxnCollision {
                    mode: "compact".to_string(),
                    compact: Some(c.clone()),
                    legacy: None,
                    candidate: r.candidate,
                    current: r.from,
                    tower_height: old.compacted_top_z,
                    conflict_count: 0,
                }),
            }),
            final_facts: old.final_facts.clone(),
            final_collision: old.final_collision.as_ref().map(|c| TowerTxnCollision {
                mode: "compact".to_string(),
                compact: Some(c.clone()),
                legacy: None,
                candidate: None,
                current: [0.0, 0.0],
                tower_height: old.compacted_top_z,
                conflict_count: c.worst.cell_count as i64,
            }),
            verified: old.verified,
        }
    }

    /// 兼容旧结果字段 `noSparseTower`: 仅压缩模式产出旧结构。
    pub fn to_compact_record(&self) -> Option<CompactTowerRecord> {
        if !self.compression && self.skip_reason.is_none() {
            return None;
        }
        Some(CompactTowerRecord {
            enabled: self.enabled,
            applied: self.applied,
            skip_reason: self.skip_reason.clone(),
            layers_total: self.layers_total,
            layers_retained: self.layers_retained,
            layers_skipped: self.layers_skipped,
            first_layer_z: self.first_layer_z,
            compacted_top_z: self.compacted_top_z,
            layers: self.layers.clone(),
            collision: self.collision.as_ref().and_then(|c| c.compact.clone()),
            relocation: self.relocation.as_ref().map(|r| CompactTowerRelocation {
                choice: r.choice.clone(),
                from: r.from,
                to: r.to,
                moved_mm: r.moved_mm,
                verified: r.verified,
                before: r.before.as_ref().and_then(|b| b.compact.clone()),
                candidate: self
                    .collision
                    .as_ref()
                    .and_then(|c| c.candidate)
                    .or_else(|| r.before.as_ref().and_then(|b| b.candidate)),
            }),
            skipped_tower_layers: self.skipped_tower_layers,
            final_facts: self.final_facts.clone(),
            final_collision: self
                .final_collision
                .as_ref()
                .and_then(|c| c.compact.clone()),
            verified: self.verified,
        })
    }
}

/// 旧错误（`NoSparseCollision` / `Collision`）→ 统一记录，供失败归档使用。
pub fn record_from_error(err: &PostprocError) -> Option<TowerTxnRecord> {
    if let Some(old) = err.no_sparse_record() {
        return Some(TowerTxnRecord::from_compact(old));
    }
    if let Some(facts) = err.collision_facts() {
        return Some(TowerTxnRecord {
            enabled: false,
            applied: false,
            compression: false,
            skip_reason: None,
            layers_total: 0,
            layers_retained: 0,
            layers_skipped: 0,
            skipped_tower_layers: 0,
            first_layer_z: 0.0,
            compacted_top_z: 0.0,
            layers: Vec::new(),
            collision: Some(TowerTxnCollision {
                mode: "legacy".to_string(),
                compact: None,
                legacy: Some(facts.clone()),
                candidate: None,
                current: [0.0, 0.0],
                tower_height: 0.0,
                conflict_count: facts.conflict_count,
            }),
            relocation: None,
            final_facts: None,
            final_collision: None,
            verified: None,
        });
    }
    None
}

fn record_from_schedule(
    schedule: &CompactSchedule,
    layers: Vec<CompactLayerSample>,
) -> TowerTxnRecord {
    let skipped_tower_layers = schedule.layers.iter().filter(|l| l.short_glue_skip).count();
    TowerTxnRecord {
        enabled: true,
        applied: true,
        compression: true,
        skip_reason: None,
        layers_total: schedule.layers.len(),
        layers_retained: schedule.retained_layers.saturating_sub(1),
        layers_skipped: schedule.skipped_layers,
        skipped_tower_layers,
        first_layer_z: schedule.first_layer_z,
        compacted_top_z: schedule.final_top_z,
        layers,
        collision: None,
        relocation: None,
        final_facts: None,
        final_collision: None,
        verified: None,
    }
}

fn skipped_compact_record(reason: &str) -> TowerTxnRecord {
    TowerTxnRecord {
        enabled: true,
        applied: false,
        compression: false,
        skip_reason: Some(reason.to_string()),
        ..Default::default()
    }
}

/// 执行一次统一擦料塔事务。返回的 `schedule` 只在压缩模式交给 pass2；
/// 错误保持既有稳定码（无稀疏层 `E_NO_SPARSE_TOWER_*` / 原版 `E_GCODE_COLLISION_001`）。
pub fn execute(
    content: &[String],
    pass1_lines: &mut Vec<String>,
    ir: &mut Ir,
    ask: Option<&mut dyn TowerTxnAsk>,
    cancel: &CancelToken,
) -> Result<TowerTxnOutcome, PostprocError> {
    let wait_ms = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let mut timed = ask.map(|inner| TimedAsk {
        inner,
        wait_ms: std::rc::Rc::clone(&wait_ms),
    });
    let ask = timed
        .as_mut()
        .map(|t| t as &mut dyn TowerTxnAsk);
    execute_impl(content, pass1_lines, ir, ask, cancel).map(|mut out| {
        out.wait_ms = wait_ms.get();
        out
    })
}

fn execute_impl(
    content: &[String],
    pass1_lines: &mut Vec<String>,
    ir: &mut Ir,
    ask: Option<&mut dyn TowerTxnAsk>,
    cancel: &CancelToken,
) -> Result<TowerTxnOutcome, PostprocError> {
    if ir.tower.no_sparse_layers {
        match compact_gate(pass1_lines.as_slice(), ir) {
            CompactGate::Skip(reason) => {
                let mut rec = skipped_compact_record(reason);
                let legacy = execute_legacy(content, pass1_lines, ir, ask, cancel)?;
                if let Some(l) = legacy.record {
                    rec.collision = l.collision;
                    rec.relocation = l.relocation;
                }
                return Ok(TowerTxnOutcome {
                    schedule: None,
                    record: Some(rec),
                    model_footprint: None,
                    wait_ms: 0,
                });
            }
            CompactGate::Ok => {}
        }
        let schedule = plan_compact_schedule(pass1_lines.as_slice(), ir);
        if schedule.layers.is_empty() {
            let rec = skipped_compact_record("no-layers");
            return Ok(TowerTxnOutcome {
                schedule: None,
                record: Some(rec),
                model_footprint: None,
                wait_ms: 0,
            });
        }
        return execute_compact(content, pass1_lines, ir, schedule, ask, cancel);
    }
    let legacy = execute_legacy(content, pass1_lines, ir, ask, cancel)?;
    Ok(TowerTxnOutcome {
        schedule: None,
        record: legacy.record,
        model_footprint: None,
        wait_ms: 0,
    })
}

fn execute_compact(
    content: &[String],
    pass1_lines: &mut Vec<String>,
    ir: &mut Ir,
    schedule: CompactSchedule,
    mut ask: Option<&mut dyn TowerTxnAsk>,
    cancel: &CancelToken,
) -> Result<TowerTxnOutcome, PostprocError> {
    let params = parse_header_clearance(content, ir)
        .map_err(|missing| PostprocError::NoSparseHeader { missing })?;
    let printable = printable_of(content, ir);
    /* 短涂胶跳过塔片的层不保留塔位定位移动：先剔掉 pass1 写出的锚点行，
     * 再构建净空状态（此后的挪塔重定位只作用于保留下来的锚点）。 */
    crate::postproc::compact_tower::strip_skipped_tower_anchors(pass1_lines, &schedule);
    let state = build_clearance_state(pass1_lines.as_slice(), &schedule, printable);
    let compact_height = schedule.final_top_z;
    let geometry = tower_geometry(ir, compact_height, &params, printable);
    /* 同一趟只算一次真实模型几何：压缩事实与报告 `modelMap` 共用这份几何。 */
    let foot = model_footprint_with_projections(content, ir);
    let (has_collision, mut initial_facts) =
        evaluate_at(&state, &geometry, &params, &schedule, printable);
    attach_model_geometry(&mut initial_facts, &foot);
    let current = [ir.wiping.wiper_x, ir.wiping.wiper_y];
    let layers = layer_samples_for_record(&state, has_collision.then_some(&initial_facts));
    let mut record = record_from_schedule(&schedule, layers);
    if !has_collision {
        record.final_facts = Some(initial_facts);
        record.verified = Some(true);
        return Ok(TowerTxnOutcome {
            schedule: Some(schedule),
            record: Some(record),
            model_footprint: Some(foot),
            wait_ms: 0,
        });
    }

    let facts = initial_facts;
    let detail = collision_detail(&facts);
    let occupancy = occupancy_of(content, &printable);
    let candidates: Vec<[f64; 2]> = search_safe_positions(
        ir,
        &state,
        &occupancy,
        compact_height,
        &params,
        printable,
        64,
    )
    .into_iter()
    .map(|c| c.pos)
    .collect();
    let first_candidate = candidates.first().copied();
    let collision_meta = TowerTxnCollision {
        mode: "compact".to_string(),
        compact: Some(facts.clone()),
        legacy: None,
        candidate: first_candidate,
        current,
        tower_height: compact_height,
        conflict_count: facts.worst.cell_count as i64,
    };
    record.collision = Some(collision_meta.clone());

    let mode = ir.prefs.auto_tower_position;
    let outcome = match mode {
        TowerRelocateModeIr::Off => {
            record.relocation = Some(TowerTxnRelocation {
                choice: "off".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            });
            return Err(no_sparse_error("E_NO_SPARSE_TOWER_002", detail, record));
        }
        TowerRelocateModeIr::Auto => match first_candidate {
            Some(pos) => TowerTxnAskOutcome::Moved(pos),
            None => {
                record.relocation = Some(TowerTxnRelocation {
                    choice: "unavailable".to_string(),
                    from: current,
                    to: None,
                    moved_mm: 0.0,
                    verified: None,
                    before: Some(collision_meta),
                });
                return Err(no_sparse_error("E_NO_SPARSE_TOWER_003", detail, record));
            }
        },
        TowerRelocateModeIr::Ask => {
            let Some(asker) = ask.as_deref_mut() else {
                record.relocation = Some(TowerTxnRelocation {
                    choice: "unavailable".to_string(),
                    from: current,
                    to: None,
                    moved_mm: 0.0,
                    verified: None,
                    before: Some(collision_meta),
                });
                return Err(no_sparse_error("E_NO_SPARSE_TOWER_002", detail, record));
            };
            if cancel.is_cancelled() {
                return Err(PostprocError::Cancelled {
                    message: "用户已取消后处理".to_string(),
                });
            }
            asker.ask(&record, first_candidate, current, compact_height)
        }
    };

    match outcome {
        TowerTxnAskOutcome::Declined => {
            record.relocation = Some(TowerTxnRelocation {
                choice: "model".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            });
            Err(no_sparse_error("E_NO_SPARSE_TOWER_002", detail, record))
        }
        TowerTxnAskOutcome::TimedOut => {
            record.relocation = Some(TowerTxnRelocation {
                choice: "timeout".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            });
            Err(no_sparse_error("E_NO_SPARSE_TOWER_002", detail, record))
        }
        TowerTxnAskOutcome::Cancelled => Err(PostprocError::Cancelled {
            message: "用户已取消后处理".to_string(),
        }),
        TowerTxnAskOutcome::Failed { message } => Err(PostprocError::Processing { message }),
        TowerTxnAskOutcome::Moved(moved) => {
            let mut order: Vec<[f64; 2]> = vec![moved];
            for pos in &candidates {
                if (pos[0] - moved[0]).abs() > 1e-9 || (pos[1] - moved[1]).abs() > 1e-9 {
                    order.push(*pos);
                }
            }
            let mut last_reject: Option<([f64; 2], CompactTowerCollisionFacts)> = None;
            for pos in order {
                // 先用当前场景与目标位置的同一判据快速预判；再在真实工作副本上
                // 改位/rebase/重建净空状态完整复检，通过才提交。
                let trial_geom = tower_geometry_at(ir, pos, compact_height, &params, printable);
                let (pre_hit, _) = evaluate_at(&state, &trial_geom, &params, &schedule, printable);
                if pre_hit {
                    continue;
                }
                let dx = pos[0] - current[0];
                let dy = pos[1] - current[1];
                let mut trial_lines = pass1_lines.clone();
                if dx != 0.0 || dy != 0.0 {
                    crate::postproc::compact_tower::rebase_tower_anchors(&mut trial_lines, dx, dy);
                }
                let trial_state = build_clearance_state(&trial_lines, &schedule, printable);
                let (after_hit, mut after_facts) =
                    evaluate_at(&trial_state, &trial_geom, &params, &schedule, printable);
                attach_model_geometry(&mut after_facts, &foot);
                if after_hit {
                    last_reject = Some((pos, after_facts));
                    continue;
                }
                // 提交：写回工作副本（IR 塔位、pass1 行与底面涂胶锚点）。
                ir.wiping.wiper_x = pos[0];
                ir.wiping.wiper_y = pos[1];
                if dx != 0.0 || dy != 0.0 {
                    *pass1_lines = trial_lines;
                    for entry in &mut ir.state.bottom_glue_entries {
                        crate::postproc::compact_tower::rebase_tower_anchors(
                            &mut entry.lines,
                            dx,
                            dy,
                        );
                    }
                }
                let moved_mm = (dx * dx + dy * dy).sqrt();
                record.relocation = Some(TowerTxnRelocation {
                    choice: match mode {
                        TowerRelocateModeIr::Auto => "auto".to_string(),
                        _ => "relocate".to_string(),
                    },
                    from: current,
                    to: Some(pos),
                    moved_mm,
                    verified: Some(true),
                    before: Some(collision_meta),
                });
                record.final_facts = Some(after_facts);
                record.final_collision = None;
                record.verified = Some(true);
                if let Some(a) = ask {
                    a.verified(None);
                }
                return Ok(TowerTxnOutcome {
                    schedule: Some(schedule),
                    record: Some(record),
                    model_footprint: Some(foot),
                    wait_ms: 0,
                });
            }

            // 全部候选复检仍撞：不落位、不改工作副本，按无可用位置收场。
            if let Some(meta) = record.collision.as_mut() {
                meta.candidate = None;
            }
            record.relocation = Some(TowerTxnRelocation {
                choice: "unavailable".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: Some(false),
                before: Some(collision_meta.clone()),
            });
            record.verified = Some(false);
            if let Some((pos, after_facts)) = last_reject {
                record.layers = layer_samples_for_record(&state, Some(&after_facts));
                record.final_collision = Some(TowerTxnCollision {
                    mode: "compact".to_string(),
                    compact: Some(after_facts.clone()),
                    legacy: None,
                    candidate: None,
                    current: pos,
                    tower_height: compact_height,
                    conflict_count: after_facts.worst.cell_count as i64,
                });
                let after_detail = collision_detail(&after_facts);
                if let Some(a) = ask {
                    let mut after_rec = record.clone();
                    let mut meta = collision_meta;
                    meta.compact = Some(after_facts);
                    meta.candidate = Some(pos);
                    after_rec.collision = Some(meta);
                    a.verified(Some(&after_rec));
                }
                Err(no_sparse_error(
                    "E_NO_SPARSE_TOWER_003",
                    after_detail,
                    record,
                ))
            } else {
                Err(no_sparse_error("E_NO_SPARSE_TOWER_003", detail, record))
            }
        }
    }
}

fn no_sparse_error(code: &'static str, message: String, record: TowerTxnRecord) -> PostprocError {
    let compact = record.to_compact_record().unwrap_or_default();
    PostprocError::NoSparseCollision {
        code,
        message,
        record: Box::new(compact),
    }
}

struct LegacyOutcome {
    record: Option<TowerTxnRecord>,
}

fn execute_legacy(
    content: &[String],
    pass1_lines: &mut [String],
    ir: &mut Ir,
    mut ask: Option<&mut dyn TowerTxnAsk>,
    cancel: &CancelToken,
) -> Result<LegacyOutcome, PostprocError> {
    if !ir.tower.use_towers {
        return Ok(LegacyOutcome { record: None });
    }
    let collision = detect_tower_collision(content, ir);
    if !collision.has_collision {
        return Ok(LegacyOutcome { record: None });
    }
    let facts = collision.facts(ir);
    let current = [ir.wiping.wiper_x, ir.wiping.wiper_y];
    let candidate =
        auto_tower_position_for_facts(ir, &facts, &collision.occupancy, collision.tower_height);
    let collision_meta = TowerTxnCollision {
        mode: "legacy".to_string(),
        compact: None,
        legacy: Some(facts.clone()),
        candidate,
        current,
        tower_height: collision.tower_height,
        conflict_count: facts.conflict_count,
    };
    let mut record = TowerTxnRecord {
        enabled: ir.tower.no_sparse_layers,
        applied: false,
        compression: false,
        skip_reason: None,
        layers_total: 0,
        layers_retained: 0,
        layers_skipped: 0,
        skipped_tower_layers: 0,
        first_layer_z: 0.0,
        compacted_top_z: 0.0,
        layers: Vec::new(),
        collision: Some(collision_meta.clone()),
        relocation: None,
        final_facts: None,
        final_collision: None,
        verified: None,
    };
    let mode = ir.prefs.auto_tower_position;
    let choice;
    let outcome = match (mode, candidate) {
        (TowerRelocateModeIr::Off, _) => {
            record.relocation = Some(TowerTxnRelocation {
                choice: "off".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            });
            return Err(PostprocError::Collision {
                facts: Box::new(facts),
            });
        }
        (TowerRelocateModeIr::Auto, Some(pos)) => {
            choice = "auto";
            TowerTxnAskOutcome::Moved(pos)
        }
        (TowerRelocateModeIr::Auto, None) => {
            record.relocation = Some(TowerTxnRelocation {
                choice: "unavailable".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            });
            return Err(PostprocError::Collision {
                facts: Box::new(facts),
            });
        }
        (_, _) => {
            let Some(asker) = ask.as_deref_mut() else {
                return Err(PostprocError::Collision {
                    facts: Box::new(facts),
                });
            };
            if cancel.is_cancelled() {
                return Err(PostprocError::Cancelled {
                    message: "用户已取消后处理".to_string(),
                });
            }
            choice = "relocate";
            asker.ask(&record, candidate, current, collision.tower_height)
        }
    };
    match outcome {
        TowerTxnAskOutcome::Declined => Err(PostprocError::Collision {
            facts: Box::new(facts),
        }),
        TowerTxnAskOutcome::TimedOut => Err(PostprocError::Collision {
            facts: Box::new(facts),
        }),
        TowerTxnAskOutcome::Cancelled => Err(PostprocError::Cancelled {
            message: "用户已取消后处理".to_string(),
        }),
        TowerTxnAskOutcome::Failed { message } => Err(PostprocError::Processing { message }),
        TowerTxnAskOutcome::Moved(moved) => {
            let moved_mm =
                ((moved[0] - current[0]).powi(2) + (moved[1] - current[1]).powi(2)).sqrt();
            ir.wiping.wiper_x = moved[0];
            ir.wiping.wiper_y = moved[1];
            let after = detect_tower_collision(content, ir);
            if after.has_collision {
                let after_facts = after.facts(ir);
                // 复检失败：撤销临时落位，不把工作副本留在仍撞位置。
                ir.wiping.wiper_x = current[0];
                ir.wiping.wiper_y = current[1];
                let rel = TowerTxnRelocation {
                    choice: choice.to_string(),
                    from: current,
                    to: Some(moved),
                    moved_mm,
                    verified: Some(false),
                    before: Some(collision_meta.clone()),
                };
                let mut after_rec = record.clone();
                let mut after_meta = collision_meta;
                after_meta.legacy = Some(after_facts.clone());
                after_meta.conflict_count = after_facts.conflict_count;
                after_meta.candidate = Some(moved);
                after_rec.collision = Some(after_meta);
                after_rec.relocation = Some(rel);
                after_rec.verified = Some(false);
                record.final_collision = Some(TowerTxnCollision {
                    mode: "legacy".to_string(),
                    compact: None,
                    legacy: Some(after_facts.clone()),
                    candidate: None,
                    current: moved,
                    tower_height: collision.tower_height,
                    conflict_count: after_facts.conflict_count,
                });
                if let Some(a) = ask.as_deref_mut() {
                    a.verified(Some(&after_rec));
                }
                return Err(PostprocError::Collision {
                    facts: Box::new(after_facts),
                });
            }
            if let Some(a) = ask {
                a.verified(None);
            }
            let dx = moved[0] - current[0];
            let dy = moved[1] - current[1];
            if dx != 0.0 || dy != 0.0 {
                crate::postproc::compact_tower::rebase_tower_anchors(pass1_lines, dx, dy);
                for entry in &mut ir.state.bottom_glue_entries {
                    crate::postproc::compact_tower::rebase_tower_anchors(&mut entry.lines, dx, dy);
                }
            }
            let rel = TowerTxnRelocation {
                choice: choice.to_string(),
                from: current,
                to: Some(moved),
                moved_mm,
                verified: Some(true),
                before: Some(collision_meta.clone()),
            };
            // 成功趟没有当前碰撞；碰前事实留在 relocation.before。
            record.collision = None;
            record.relocation = Some(rel);
            record.verified = Some(true);
            Ok(LegacyOutcome {
                record: Some(record),
            })
        }
    }
}

/// 供测试/界面用：从旧 `CompactTowerRecord` 或错误构造统一记录。
pub fn record_for_legacy_facts(
    facts: CollisionFacts,
    candidate: Option<[f64; 2]>,
    current: [f64; 2],
    tower_height: f64,
) -> TowerTxnRecord {
    TowerTxnRecord {
        enabled: false,
        applied: false,
        compression: false,
        skip_reason: None,
        layers_total: 0,
        layers_retained: 0,
        layers_skipped: 0,
        skipped_tower_layers: 0,
        first_layer_z: 0.0,
        compacted_top_z: 0.0,
        layers: Vec::new(),
        collision: Some(TowerTxnCollision {
            mode: "legacy".to_string(),
            compact: None,
            legacy: Some(facts.clone()),
            candidate,
            current,
            tower_height,
            conflict_count: facts.conflict_count,
        }),
        relocation: None,
        final_facts: None,
        final_collision: None,
        verified: None,
    }
}

/// 从记录中取兼容用的 `Box4`（不存在时给默认框）。
pub fn printable_of_record(record: &TowerTxnRecord) -> Option<Box4> {
    record
        .collision
        .as_ref()
        .and_then(|c| c.compact.as_ref())
        .map(|c| c.printable)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn compact_facts() -> CompactTowerCollisionFacts {
        serde_json::from_str(
            r#"{"towerBbox":{"xMin":68.0,"xMax":102.08,"yMin":27.0,"yMax":61.08},"towerHull":[],"nozzleRing":[],"bodyRing":[],"rodBand":{"xMin":0,"xMax":256,"yMin":52,"yMax":114},"printable":{"xMin":0,"xMax":256,"yMin":0,"yMax":256},"clearance":{"nozzleConeRadius":4,"bodyRadius":73,"rodHeight":20,"rodDistance":56.5,"lidHeight":256,"nozzleHeight":4.76,"spiralReach":2,"zHop":0.4,"frontExtra":0},"worst":{"part":"toolhead","layerIndex":666,"layerZ":139.4,"towerZ":3.7,"allowedRise":20,"maxRise":132.3,"excess":112.3,"cellCount":14},"offenders":[],"modelPolygons":[],"conflictPoints":[[70,30]],"totalLayers":705,"modelMaxZ":141,"compactedTopZ":3.7,"layers":[]}"#,
        )
        .expect("facts JSON 合法")
    }

    #[test]
    fn timeout_keeps_candidate_and_current_through_compact_roundtrip() {
        let facts = compact_facts();
        let old = CompactTowerRecord {
            enabled: true,
            applied: true,
            layers_total: 705,
            layers_retained: 180,
            layers_skipped: 524,
            first_layer_z: 0.2,
            compacted_top_z: 3.7,
            layers: vec![],
            collision: Some(facts.clone()),
            relocation: Some(CompactTowerRelocation {
                choice: "timeout".to_string(),
                from: [68.0, 27.0],
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(facts.clone()),
                candidate: Some([25.5, 48.6]),
            }),
            ..Default::default()
        };
        let txn = TowerTxnRecord::from_compact(&old);
        let col = txn.collision.as_ref().expect("带碰撞事实");
        assert_eq!(col.candidate, Some([25.5, 48.6]));
        assert_eq!(col.current, [68.0, 27.0]);
        assert_eq!(
            txn.relocation
                .as_ref()
                .and_then(|r| r.before.as_ref())
                .and_then(|b| b.candidate),
            Some([25.5, 48.6])
        );
        /* 再折回旧记录也不丢候选 */
        let back = txn.to_compact_record().expect("压缩记录");
        assert_eq!(
            back.relocation.and_then(|r| r.candidate),
            Some([25.5, 48.6])
        );
    }

    #[test]
    fn timed_ask_accumulates_wait_ms_for_collision_question() {
        struct SlowAsk;
        impl TowerTxnAsk for SlowAsk {
            fn ask(
                &mut self,
                _record: &TowerTxnRecord,
                _candidate: Option<[f64; 2]>,
                _current: [f64; 2],
                _tower_height: f64,
            ) -> TowerTxnAskOutcome {
                std::thread::sleep(std::time::Duration::from_millis(25));
                TowerTxnAskOutcome::Declined
            }
        }
        let wait = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let mut inner = SlowAsk;
        let mut timed = TimedAsk {
            inner: &mut inner,
            wait_ms: std::rc::Rc::clone(&wait),
        };
        let record = TowerTxnRecord::default();
        let _ = timed.ask(&record, None, [0.0, 0.0], 10.0);
        let _ = timed.ask(&record, None, [0.0, 0.0], 10.0);
        assert!(
            wait.get() >= 40,
            "两次等待要累计，实际 {} ms",
            wait.get()
        );
    }
}
