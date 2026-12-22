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
    build_clearance_state, collision_detail, evaluate_collision, layer_samples_for_record,
    parse_header_clearance, printable_of, tower_geometry,
};
use crate::postproc::compact_tower::relocate::find_safe_position;
use crate::postproc::compact_tower::schedule::{CompactGate, compact_gate, plan_compact_schedule};
use crate::postproc::compact_tower::{
    CompactLayerSample, CompactSchedule, CompactTowerCollisionFacts, CompactTowerRecord,
    CompactTowerRelocation,
};
use crate::postproc::disk::collision::{
    Box4, CollisionFacts, auto_tower_position_for_facts, detect_tower_collision, occupancy_of,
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
            skipped_tower_layers: 0,
            first_layer_z: old.first_layer_z,
            compacted_top_z: old.compacted_top_z,
            layers: old.layers.clone(),
            collision: old.collision.as_ref().map(|c| TowerTxnCollision {
                mode: "compact".to_string(),
                compact: Some(c.clone()),
                legacy: None,
                candidate: None,
                current: [0.0, 0.0],
                tower_height: old.compacted_top_z,
                conflict_count: 0,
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
                    candidate: None,
                    current: r.from,
                    tower_height: old.compacted_top_z,
                    conflict_count: 0,
                }),
            }),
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
            }),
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

fn compact_failure_record(
    schedule: &CompactSchedule,
    layers: Vec<CompactLayerSample>,
    facts: &CompactTowerCollisionFacts,
    relocation: Option<CompactTowerRelocation>,
) -> CompactTowerRecord {
    CompactTowerRecord {
        enabled: true,
        applied: true,
        skip_reason: None,
        layers_total: schedule.layers.len(),
        layers_retained: schedule.retained_layers.saturating_sub(1),
        layers_skipped: schedule.skipped_layers,
        first_layer_z: schedule.first_layer_z,
        compacted_top_z: schedule.final_top_z,
        layers,
        collision: Some(facts.clone()),
        relocation,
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
            });
        }
        return execute_compact(content, pass1_lines, ir, schedule, ask, cancel);
    }
    let legacy = execute_legacy(content, pass1_lines, ir, ask, cancel)?;
    Ok(TowerTxnOutcome {
        schedule: None,
        record: legacy.record,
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
    let state = build_clearance_state(pass1_lines.as_slice(), &schedule, printable);
    let compact_height = schedule.final_top_z;
    let geometry = tower_geometry(ir, compact_height, &params, printable);
    let collision = evaluate_collision(&state, &geometry, &params, &schedule, printable);
    let no_collision_record = |state: &crate::postproc::compact_tower::ClearanceState| {
        let layers = layer_samples_for_record(state, None);
        record_from_schedule(&schedule, layers)
    };
    let Some(facts) = collision else {
        let rec = no_collision_record(&state);
        return Ok(TowerTxnOutcome {
            schedule: Some(schedule),
            record: Some(rec),
        });
    };
    let layers = layer_samples_for_record(&state, Some(&facts));
    let current = [ir.wiping.wiper_x, ir.wiping.wiper_y];
    let detail = collision_detail(&facts);
    let occupancy = occupancy_of(content, &printable);
    let candidate = find_safe_position(ir, &state, &occupancy, compact_height, &params, printable);
    let collision_meta = TowerTxnCollision {
        mode: "compact".to_string(),
        compact: Some(facts.clone()),
        legacy: None,
        candidate,
        current,
        tower_height: compact_height,
        conflict_count: facts.worst.cell_count as i64,
    };
    let mut record = record_from_schedule(&schedule, layers.clone());
    record.collision = Some(collision_meta.clone());

    let mode = ir.prefs.auto_tower_position;
    let choice;
    let outcome = match mode {
        TowerRelocateModeIr::Off => {
            let rel = TowerTxnRelocation {
                choice: "off".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta.clone()),
            };
            record.relocation = Some(rel.clone());
            return Err(no_sparse_error(
                "E_NO_SPARSE_TOWER_002",
                detail,
                &schedule,
                &state,
                &facts,
                Some(&rel),
            ));
        }
        TowerRelocateModeIr::Auto => match candidate {
            Some(pos) => {
                choice = "auto";
                TowerTxnAskOutcome::Moved(pos)
            }
            None => {
                let rel = TowerTxnRelocation {
                    choice: "unavailable".to_string(),
                    from: current,
                    to: None,
                    moved_mm: 0.0,
                    verified: None,
                    before: Some(collision_meta.clone()),
                };
                return Err(no_sparse_error(
                    "E_NO_SPARSE_TOWER_003",
                    detail,
                    &schedule,
                    &state,
                    &facts,
                    Some(&rel),
                ));
            }
        },
        TowerRelocateModeIr::Ask => {
            let Some(asker) = ask.as_deref_mut() else {
                let rel = TowerTxnRelocation {
                    choice: "unavailable".to_string(),
                    from: current,
                    to: None,
                    moved_mm: 0.0,
                    verified: None,
                    before: Some(collision_meta.clone()),
                };
                return Err(no_sparse_error(
                    "E_NO_SPARSE_TOWER_002",
                    detail,
                    &schedule,
                    &state,
                    &facts,
                    Some(&rel),
                ));
            };
            if cancel.is_cancelled() {
                return Err(PostprocError::Cancelled {
                    message: "用户已取消后处理".to_string(),
                });
            }
            choice = "relocate";
            asker.ask(&record, candidate, current, compact_height)
        }
    };

    match outcome {
        TowerTxnAskOutcome::Declined => {
            let rel = TowerTxnRelocation {
                choice: "model".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            };
            Err(no_sparse_error(
                "E_NO_SPARSE_TOWER_002",
                detail,
                &schedule,
                &state,
                &facts,
                Some(&rel),
            ))
        }
        TowerTxnAskOutcome::TimedOut => {
            let rel = TowerTxnRelocation {
                choice: "timeout".to_string(),
                from: current,
                to: None,
                moved_mm: 0.0,
                verified: None,
                before: Some(collision_meta),
            };
            Err(no_sparse_error(
                "E_NO_SPARSE_TOWER_002",
                detail,
                &schedule,
                &state,
                &facts,
                Some(&rel),
            ))
        }
        TowerTxnAskOutcome::Cancelled => Err(PostprocError::Cancelled {
            message: "用户已取消后处理".to_string(),
        }),
        TowerTxnAskOutcome::Failed { message } => Err(PostprocError::Processing { message }),
        TowerTxnAskOutcome::Moved(moved) => {
            let moved_mm =
                ((moved[0] - current[0]).powi(2) + (moved[1] - current[1]).powi(2)).sqrt();
            ir.wiping.wiper_x = moved[0];
            ir.wiping.wiper_y = moved[1];
            let geometry2 = tower_geometry(ir, compact_height, &params, printable);
            let after = evaluate_collision(&state, &geometry2, &params, &schedule, printable);
            if let Some(after_facts) = after {
                let rel = TowerTxnRelocation {
                    choice: choice.to_string(),
                    from: current,
                    to: Some(moved),
                    moved_mm,
                    verified: Some(false),
                    before: Some(collision_meta.clone()),
                };
                let mut after_meta = collision_meta.clone();
                after_meta.compact = Some(after_facts.clone());
                let after_detail = collision_detail(&after_facts);
                if let Some(a) = ask.as_deref_mut() {
                    let mut after_rec = record.clone();
                    after_rec.collision = Some(after_meta.clone());
                    a.verified(Some(&after_rec));
                }
                return Err(no_sparse_error(
                    "E_NO_SPARSE_TOWER_003",
                    after_detail,
                    &schedule,
                    &state,
                    &after_facts,
                    Some(&rel),
                ));
            }
            if let Some(a) = ask.as_deref_mut() {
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
            let mut ok_meta = collision_meta;
            ok_meta.candidate = Some(moved);
            record.collision = Some(ok_meta);
            record.relocation = Some(rel);
            Ok(TowerTxnOutcome {
                schedule: Some(schedule),
                record: Some(record),
            })
        }
    }
}

fn no_sparse_error(
    code: &'static str,
    message: String,
    schedule: &CompactSchedule,
    state: &crate::postproc::compact_tower::ClearanceState,
    facts: &CompactTowerCollisionFacts,
    relocation: Option<&TowerTxnRelocation>,
) -> PostprocError {
    let rel = relocation.map(|r| CompactTowerRelocation {
        choice: r.choice.clone(),
        from: r.from,
        to: r.to,
        moved_mm: r.moved_mm,
        verified: r.verified,
        before: r.before.as_ref().and_then(|b| b.compact.clone()),
    });
    let layers = layer_samples_for_record(state, Some(facts));
    let record = compact_failure_record(schedule, layers, facts, rel);
    PostprocError::NoSparseCollision {
        code,
        message,
        record: Box::new(record),
    }
}

struct LegacyOutcome {
    record: Option<TowerTxnRecord>,
}

fn execute_legacy(
    content: &[String],
    pass1_lines: &mut Vec<String>,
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
                after_rec.collision = Some(after_meta);
                after_rec.relocation = Some(rel);
                if let Some(a) = ask.as_deref_mut() {
                    a.verified(Some(&after_rec));
                }
                return Err(PostprocError::Collision {
                    facts: Box::new(after_facts),
                });
            }
            if let Some(a) = ask.as_deref_mut() {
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
            let mut ok_meta = collision_meta;
            ok_meta.candidate = Some(moved);
            // 成功趟没有当前碰撞；碰前事实留在 relocation.before。
            let _ = ok_meta;
            record.collision = None;
            record.relocation = Some(rel);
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
