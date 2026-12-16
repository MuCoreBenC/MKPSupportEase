//! **多来源布局迁移**（幂等、可 dry-run、journal 化崩溃续跑、保留 pid / 别名 / 事务 / 历史）。
//!
//! 两件事：
//! 1. 把能推导出 机型 / 版本 / 更新线 的实例移到
//!    `presets-local/<machineId>/<versionId>/<track-folder>/<fileName>`；
//! 2. 同一逻辑预设 + 同一更新线的镜像重复实例：仅在**可证未本地修改、非在用、
//!    无草稿、无未处理参数决定**时合并到一个实例（保留较新 / 在用的 pid，旧 pid 记入
//!    别名，重复文件移入 `recovery/layout-migration-<id>/`）；否则保留两份并报冲突。
//!
//! 崩溃安全：
//! - 执行前把不可变计划写入 `run/layout-migration-journal.json`（每步有 SHA 与状态）；
//! - 每步先校验 SHA，再落盘并写日志；崩溃后重跑按「源/目标存在性与 SHA」判定
//!   “已完成则补账，未完成则继续，冲突则保留不覆盖”；
//! - 合并事务按 id 去重、别名去重；重复文件进 recovery 时不覆盖不同内容。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;

use super::identity::{self, PresetIdentity};
use super::preset_scope::TrackKey;

pub const JOURNAL_REL: &str = "run/layout-migration-journal.json";
const JOURNAL_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveItem {
    pub identity_id: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeItem {
    pub kept_identity_id: String,
    pub merged_identity_id: String,
    pub merged_path: String,
    pub recovery_path: String,
    pub transactions_moved: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictItem {
    pub logical_key: String,
    pub track: Option<String>,
    pub identity_ids: Vec<String>,
    pub reason: String,
}

/// 每条身份推导结果的只读视图（真实数据 dry-run 报告用）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceReport {
    pub identity_id: String,
    pub path: String,
    pub logical_key: Option<String>,
    pub track: Option<String>,
    pub update_binding: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub dry_run: bool,
    pub moved: Vec<MoveItem>,
    pub merged: Vec<MergeItem>,
    pub conflicts: Vec<ConflictItem>,
    pub skipped: Vec<String>,
    pub instances: Vec<InstanceReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct JournalStep {
    key: String,
    /// `move` / `merge`
    kind: String,
    identity_id: String,
    /// move: 源路径；merge: 被合并实例路径
    from: String,
    /// move: 目标路径；merge: recovery 路径
    to: String,
    /// merge 时保留的实例 ID
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keep_id: Option<String>,
    sha256: String,
    status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    schema: u32,
    finished: bool,
    steps: Vec<JournalStep>,
}

fn sha(bytes: &[u8]) -> String {
    crate::runtime::catalog::hex(&Sha256::digest(bytes))
}

fn journal_path(root: &Path) -> std::path::PathBuf {
    root.join(JOURNAL_REL)
}

fn load_journal(root: &Path) -> Journal {
    std::fs::read_to_string(journal_path(root))
        .ok()
        .and_then(|t| serde_json::from_str::<Journal>(&t).ok())
        .filter(|j| j.schema == JOURNAL_SCHEMA)
        .unwrap_or_default()
}

fn save_journal(root: &Path, journal: &Journal) -> Result<(), AppError> {
    let p = journal_path(root);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?;
    }
    let body = serde_json::to_vec_pretty(journal).map_err(|e| {
        AppError::internal("迁移日志写不出来".to_owned()).with_detail(e.to_string())
    })?;
    crate::fsx::atomic::atomic_write(&p, &body)
}

fn group_key_of(id: &PresetIdentity) -> Option<(String, String)> {
    let logical = id.logical_key.clone()?;
    let track = id.track.as_ref().map(TrackKey::key)?;
    Some((logical, track))
}

fn target_rel_of(id: &PresetIdentity) -> Option<String> {
    if id.file_name.trim().is_empty() {
        return None;
    }
    let key = id
        .current_version
        .as_ref()
        .and_then(|v| v.asset_key.clone())
        .or_else(|| id.upstream.as_ref().and_then(|u| u.asset_key.clone()))?;
    let (machine, version) = key.split_once('/')?;
    let git_ref = id.track.as_ref().and_then(|t| t.git_ref.as_deref())?;
    let dir = super::branch_dir::track_layout_dir(machine, version, git_ref)?;
    Some(format!(
        "{}/{dir}/{}",
        crate::fsx::paths::LOCAL_DIR,
        id.file_name
    ))
}

/// 按参数决定（仅当前分支 / 非在用 / 无草稿 / 无参数决定账 / 内容未被本地修改）能否合并。
fn merge_blocker(
    root: &Path,
    user_root: &Path,
    id: &PresetIdentity,
    active_path: Option<&str>,
    draft_paths: &[String],
    decisions_nonempty: bool,
) -> Option<&'static str> {
    if active_path == Some(id.path.as_str()) {
        return Some("active");
    }
    if draft_paths.iter().any(|p| p == &id.path) {
        return Some("has_draft");
    }
    if decisions_nonempty {
        return Some("has_param_decisions");
    }
    /* 证未本地修改：必须有隐藏 baseline 且与当前字节一致；拿不出证据就不合并 */
    let origin = match super::baseline::origin_path(root, &id.path) {
        Ok(p) => p,
        Err(_) => return Some("no_baseline"),
    };
    let Ok(base) = std::fs::read(&origin) else {
        return Some("no_baseline");
    };
    let Ok(cur) = std::fs::read(user_root.join(&id.path)) else {
        return Some("missing_file");
    };
    if base != cur {
        return Some("locally_modified");
    }
    None
}

struct Plan {
    moves: Vec<JournalStep>,
    merges: Vec<JournalStep>,
    instances: Vec<InstanceReport>,
    conflicts: Vec<ConflictItem>,
    skipped: Vec<String>,
}

fn build_plan(
    root: &Path,
    user_root: &Path,
    store: &[PresetIdentity],
) -> Result<Plan, AppError> {
    let mut plan = Plan {
        moves: Vec::new(),
        merges: Vec::new(),
        instances: Vec::new(),
        conflicts: Vec::new(),
        skipped: Vec::new(),
    };
    let active_path = super::app_state::active_preset(root)?.and_then(|a| a.path);
    let draft_paths: Vec<String> = {
        let mut out = Vec::new();
        if let Some(d) = super::app_state::draft(root)? {
            if let Some(p) = d.path {
                out.push(p);
            }
        }
        if let Some(t) = super::app_state::text_draft(root)? {
            out.push(t.path);
        }
        out
    };

    /* ① 先按「逻辑预设 + 更新线」识别重复镜像实例，决定保留者与可合并的 drop */
    let mut groups: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, id) in store.iter().enumerate() {
        if let Some(k) = group_key_of(id) {
            groups.entry(k).or_default().push(i);
        }
    }
    let mut drop_ids: BTreeSet<String> = BTreeSet::new();
    let mut merges: Vec<(usize, String, String, String, String, String)> = Vec::new();
    for ((logical, track), idxs) in groups {
        if idxs.len() < 2 {
            continue;
        }
        let mut ordered = idxs.clone();
        ordered.sort_by(|&a, &b| {
            let (ia, ib) = (&store[a], &store[b]);
            let act_a = active_path.as_deref() == Some(ia.path.as_str());
            let act_b = active_path.as_deref() == Some(ib.path.as_str());
            act_b
                .cmp(&act_a)
                .then_with(|| {
                    let ta = ia.latest_transaction().map(|t| t.at).unwrap_or(0);
                    let tb = ib.latest_transaction().map(|t| t.at).unwrap_or(0);
                    tb.cmp(&ta)
                })
                .then_with(|| ia.path.cmp(&ib.path))
        });
        let keep = &store[ordered[0]];
        for &d in ordered.iter().skip(1) {
            let id = &store[d];
            let decisions_nonempty =
                !super::app_state::param_decisions(root, &id.path)?.is_empty();
            if let Some(reason) = merge_blocker(
                root,
                user_root,
                id,
                active_path.as_deref(),
                &draft_paths,
                decisions_nonempty,
            ) {
                plan.conflicts.push(ConflictItem {
                    logical_key: logical.clone(),
                    track: Some(track.clone()),
                    identity_ids: ordered.iter().map(|&x| store[x].id.clone()).collect(),
                    reason: reason.to_owned(),
                });
                /* 冲突的重复实例保留原位：不参与目录移动，避免与 keep 争同一目标 */
                drop_ids.insert(id.id.clone());
                continue;
            }
            let Ok(bytes) = std::fs::read(user_root.join(&id.path)) else {
                plan.conflicts.push(ConflictItem {
                    logical_key: logical.clone(),
                    track: Some(track.clone()),
                    identity_ids: ordered.iter().map(|&x| store[x].id.clone()).collect(),
                    reason: "missing_file".to_owned(),
                });
                drop_ids.insert(id.id.clone());
                continue;
            };
            let recovery_path =
                format!("recovery/layout-migration-{}/{}", id.id, id.file_name);
            merges.push((
                d,
                keep.id.clone(),
                id.id.clone(),
                id.path.clone(),
                recovery_path,
                sha(&bytes),
            ));
            drop_ids.insert(id.id.clone());
        }
    }

    /* ② 非 drop 的实例可以移到分层目录；drop 留在原位等合并步骤移进 recovery */
    let mut after_moves: Vec<PresetIdentity> = store.to_vec();
    for (i, id) in store.iter().enumerate() {
        let target = target_rel_of(id);
        plan.instances.push(InstanceReport {
            identity_id: id.id.clone(),
            path: id.path.clone(),
            logical_key: id.logical_key.clone(),
            track: id.track.as_ref().map(TrackKey::key),
            update_binding: id.effective_binding().as_str().to_owned(),
            target: target.clone(),
        });
        if drop_ids.contains(&id.id) {
            continue;
        }
        let Some(target) = target else { continue };
        if target == id.path {
            continue;
        }
        if user_root.join(&target).exists() {
            plan.skipped
                .push(format!("{}: target exists ({target})", id.id));
            continue;
        }
        if !user_root.join(&id.path).is_file() {
            plan.skipped.push(format!("{}: source missing", id.id));
            continue;
        }
        let Ok(bytes) = std::fs::read(user_root.join(&id.path)) else {
            continue;
        };
        plan.moves.push(JournalStep {
            key: format!("move:{}:{}->{}", id.id, id.path, target),
            kind: "move".to_owned(),
            identity_id: id.id.clone(),
            from: id.path.clone(),
            to: target.clone(),
            keep_id: None,
            sha256: sha(&bytes),
            status: "pending".to_owned(),
        });
        after_moves[i].path = target;
    }

    for (_drop_idx, keep_id, drop_id, drop_path, recovery_path, sha256) in merges {
        plan.merges.push(JournalStep {
            key: format!("merge:{keep_id}:{drop_id}"),
            kind: "merge".to_owned(),
            identity_id: drop_id,
            from: drop_path,
            to: recovery_path,
            keep_id: Some(keep_id),
            sha256,
            status: "pending".to_owned(),
        });
    }
    Ok(plan)
}

fn journal_contains(journal: &Journal, key: &str) -> Option<JournalStep> {
    journal.steps.iter().find(|s| s.key == key).cloned()
}

/// 崩溃修复：上次日志里「文件已移动 / 已合并」但身份账尚未落盘的，先把内存身份修正。
fn repair_store_from_journal(
    root: &Path,
    user_root: &Path,
    store: &mut [PresetIdentity],
    journal: &Journal,
    apply: bool,
) {
    for step in journal.steps.iter().filter(|s| s.status != "done") {
        if step.kind == "move" {
            let to_abs = user_root.join(&step.to);
            let from_abs = user_root.join(&step.from);
            if !from_abs.exists() && to_abs.is_file() {
                if let Some(id) = store.iter_mut().find(|x| x.id == step.identity_id) {
                    if id.path == step.from {
                        if !id.aliases.paths.contains(&step.from) {
                            id.aliases.paths.push(step.from.clone());
                        }
                        id.path = step.to.clone();
                    }
                }
                if !apply {
                    continue;
                }
                /* baseline 若还没跟走，补一次（幂等） */
                let _ = super::baseline::move_origin_copy(root, &step.from, &step.to);
                let _ = super::app_state::repoint_local(
                    root,
                    &step.from,
                    &step.to,
                    step.to.rsplit('/').next().unwrap_or(""),
                );
                let _ = super::source_ledger::repath(root, &step.from, &step.to);
                let _ = super::remarks::repath(user_root, &step.from, &step.to);
                let _ = super::usage::repath(
                    root,
                    &format!("local:{}", step.from),
                    &format!("local:{}", step.to),
                );
            }
        }
    }
}

fn apply_store_move(
    root: &Path,
    user_root: &Path,
    store: &mut [PresetIdentity],
    step: &JournalStep,
) -> Result<(), AppError> {
    let Some(id) = store.iter_mut().find(|x| x.id == step.identity_id) else {
        return Ok(());
    };
    let old = step.from.clone();
    let new = step.to.clone();
    if id.path != new {
        if id.path == old {
            if !id.aliases.paths.contains(&old) {
                id.aliases.paths.push(old.clone());
            }
        }
        id.path = new.clone();
    }
    let _ = super::app_state::repoint_local(root, &old, &new, &id.file_name);
    let _ = super::source_ledger::repath(root, &old, &new);
    let _ = super::baseline::move_origin_copy(root, &old, &new);
    let _ = super::remarks::repath(user_root, &old, &new);
    let _ = super::usage::repath(
        root,
        &format!("local:{old}"),
        &format!("local:{new}"),
    );
    Ok(())
}

/// 合并两份修改历史（keep 为主，drop 条目保留；id/no 冲突时顺延编号）。
fn merge_history(root: &Path, keep_id: &str, drop_id: &str) {
    let keep_key = super::history::key_of("local", keep_id);
    let drop_key = super::history::key_of("local", drop_id);
    let Ok(drop_file) = super::history::read(root, &drop_key) else {
        return;
    };
    if drop_file.entries.is_empty() && drop_file.batches == 0 && drop_file.prev_saved.is_empty() {
        return;
    }
    let mut keep = super::history::read(root, &keep_key).unwrap_or_default();
    if keep.schema == 0 {
        keep.schema = 1;
    }
    let mut max_id = keep.entries.iter().map(|e| e.id).max().unwrap_or(0);
    let mut max_no = keep.entries.iter().map(|e| e.no).max().unwrap_or(0);
    for mut entry in drop_file.entries {
        if keep.entries.iter().any(|e| e.id == entry.id) {
            max_id += 1;
            entry.id = max_id;
        } else {
            max_id = max_id.max(entry.id);
        }
        if keep.entries.iter().any(|e| e.no == entry.no) {
            max_no += 1;
            entry.no = max_no;
        } else {
            max_no = max_no.max(entry.no);
        }
        keep.entries.push(entry);
    }
    keep.batches = keep.batches.max(drop_file.batches);
    for (k, v) in drop_file.prev_saved {
        keep.prev_saved.entry(k).or_insert(v);
    }
    let _ = super::history::write(root, &keep_key, &keep);
    let _ = super::history::clear(root, &drop_key);
}

fn apply_store_merge(
    root: &Path,
    user_root: &Path,
    store: &mut Vec<PresetIdentity>,
    step: &JournalStep,
) -> Result<usize, AppError> {
    let keep_id = step.keep_id.as_deref().unwrap_or_default();
    let Some(keep_idx) = store.iter().position(|x| x.id == keep_id) else {
        /* keep 不在了：不能静默删 drop */
        return Err(AppError::internal("合并目标实例不存在".to_owned()));
    };
    let Some(drop_idx) = store.iter().position(|x| x.id == step.identity_id) else {
        /* 已经合过 / 已经删掉：幂等 */
        return Ok(0);
    };
    let drop = store[drop_idx].clone();
    let keep_path = store[keep_idx].path.clone();
    let moved = drop.transactions.len();
    /* 管理记录随合并归到 keep（备注 / 用量 / 历史不丢） */
    let _ = super::remarks::repath(user_root, &drop.path, &keep_path);
    let _ = super::usage::repath(
        root,
        &format!("local:{}", drop.path),
        &format!("local:{keep_path}"),
    );
    let _ = super::usage::repath(
        root,
        &format!("local:{}", drop.id),
        &format!("local:{keep_id}"),
    );
    merge_history(root, keep_id, &drop.id);
    if let Some(keep) = store.get_mut(keep_idx) {
        if !keep.aliases.content_ids.contains(&drop.id) {
            keep.aliases.content_ids.push(drop.id.clone());
        }
        if !keep.aliases.paths.contains(&drop.path) {
            keep.aliases.paths.push(drop.path.clone());
        }
        for tx in drop.transactions {
            keep.append_transaction(tx);
        }
    }
    store.remove(drop_idx);
    Ok(moved)
}

fn move_file_verified(
    from_abs: &Path,
    to_abs: &Path,
    expected_sha: &str,
) -> Result<(), AppError> {
    if let Some(parent) = to_abs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::io(e.to_string()))?;
    }
    if from_abs.exists() && to_abs.exists() {
        let from_sha = sha(&std::fs::read(from_abs).map_err(|e| AppError::io(e.to_string()))?);
        let to_sha = sha(&std::fs::read(to_abs).map_err(|e| AppError::io(e.to_string()))?);
        if from_sha != to_sha {
            return Err(AppError::invalid_argument(
                "迁移目标已存在且内容不同（不覆盖）".to_owned(),
            )
            .with_detail(format!("{} -> {}", from_abs.display(), to_abs.display())));
        }
        std::fs::remove_file(from_abs).map_err(|e| AppError::io(e.to_string()))?;
        return Ok(());
    }
    if !from_abs.exists() && to_abs.is_file() {
        let to_sha = sha(&std::fs::read(to_abs).map_err(|e| AppError::io(e.to_string()))?);
        if to_sha != expected_sha {
            return Err(AppError::invalid_argument(
                "迁移目标已存在但 SHA 与计划不符（不覆盖）".to_owned(),
            )
            .with_detail(format!("target: {}", to_abs.display())));
        }
        return Ok(());
    }
    if !from_abs.is_file() {
        return Err(AppError::io("迁移源文件不存在".to_owned()));
    }
    let bytes = std::fs::read(from_abs).map_err(|e| AppError::io(e.to_string()))?;
    if sha(&bytes) != expected_sha {
        return Err(AppError::invalid_argument(
            "迁移源文件 SHA 与计划不符（可能被外部改动）".to_owned(),
        ));
    }
    if std::fs::rename(from_abs, to_abs).is_err() {
        crate::fsx::atomic::atomic_write(to_abs, &bytes)?;
        std::fs::remove_file(from_abs).map_err(|e| AppError::io(e.to_string()))?;
    }
    let landed = std::fs::read(to_abs).map_err(|e| AppError::io(e.to_string()))?;
    if sha(&landed) != expected_sha {
        /* 落盘校验不过：尽力回滚 */
        let _ = std::fs::rename(to_abs, from_abs);
        return Err(AppError::io("迁移目标落盘 SHA 校验失败".to_owned()));
    }
    Ok(())
}

/// 执行（或 dry-run）迁移。重复执行幂等；支持故障注入（`fail_after` 步后模拟中断）。
pub fn migrate(
    root: &Path,
    user_root: &Path,
    dry_run: bool,
) -> Result<MigrationReport, AppError> {
    migrate_with_hook(root, user_root, dry_run, None)
}

/// 测试用：执行到第 `fail_after` 个实际步骤后返回错误（模拟强制中断），
/// 已落盘的文件与 journal 保留供下次续跑。
pub fn migrate_with_hook(
    root: &Path,
    user_root: &Path,
    dry_run: bool,
    fail_after: Option<usize>,
) -> Result<MigrationReport, AppError> {
    let catalog = crate::runtime::load_released_catalog(root)?;
    let files = super::local::local_files(user_root);
    let hints: std::collections::HashMap<String, String> = files
        .iter()
        .filter_map(|f| {
            let entry = super::source_ledger::provenance_of(root, &f.path)?;
            Some((f.path.clone(), format!("{}/{}", f.file_name, entry.at)))
        })
        .collect();
    let mut store = identity::load(root).unwrap_or_default();
    let mut journal = load_journal(root);

    /* 先按上次中断的日志修内存指针，再对账（避免对已搬走的文件重复发新身份） */
    repair_store_from_journal(root, user_root, &mut store, &journal, !dry_run);
    let _ = identity::reconcile_local_files(
        &mut store,
        &catalog,
        &files,
        &hints,
        identity::now_unix(),
    );
    /* 保留上次已完成的步骤记录，避免重跑把已完成步骤重新算进计划 */
    let done_keys: BTreeSet<String> = journal
        .steps
        .iter()
        .filter(|s| s.status == "done")
        .map(|s| s.key.clone())
        .collect();
    let plan = build_plan(root, user_root, &store)?;

    /* 合并计划与已有日志：已完成的步骤不重复入队；上次未完成的旧步骤保留续跑 */
    let mut steps: Vec<JournalStep> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for s in plan.moves.iter().chain(plan.merges.iter()) {
        if done_keys.contains(&s.key) || !seen.insert(s.key.clone()) {
            continue;
        }
        if let Some(old) = journal_contains(&journal, &s.key) {
            steps.push(old);
        } else {
            steps.push(s.clone());
        }
    }
    for old in journal.steps.iter() {
        if old.status == "done" {
            continue;
        }
        /* 上次中断留下的步骤：计划里已不再生成时也必须续完 / 收尾，避免悬空 */
        if seen.insert(old.key.clone()) {
            steps.push(old.clone());
        }
    }
    let report_instances = plan.instances.clone();
    let mut report = MigrationReport {
        dry_run,
        moved: Vec::new(),
        merged: Vec::new(),
        conflicts: plan.conflicts.clone(),
        skipped: plan.skipped.clone(),
        instances: report_instances,
    };
    if dry_run {
        /* dry-run 不写任何东西：按计划报告移动 / 合并候选 */
        for s in &steps {
            if s.kind == "move" {
                report.moved.push(MoveItem {
                    identity_id: s.identity_id.clone(),
                    from: s.from.clone(),
                    to: s.to.clone(),
                });
            } else if s.kind == "merge" {
                report.merged.push(MergeItem {
                    kept_identity_id: s.keep_id.clone().unwrap_or_default(),
                    merged_identity_id: s.identity_id.clone(),
                    merged_path: s.from.clone(),
                    recovery_path: s.to.clone(),
                    transactions_moved: store
                        .iter()
                        .find(|x| x.id == s.identity_id)
                        .map(|x| x.transactions.len())
                        .unwrap_or(0),
                });
            }
        }
        return Ok(report);
    }

    /* 持久化计划（崩溃后可续跑） */
    let mut new_steps = journal
        .steps
        .iter()
        .filter(|s| s.status == "done")
        .cloned()
        .collect::<Vec<_>>();
    new_steps.extend(steps.iter().cloned());
    journal = Journal {
        schema: JOURNAL_SCHEMA,
        finished: false,
        steps: new_steps,
    };
    save_journal(root, &journal)?;

    /* 先把对账结果落盘（新补的身份 / 绑定），后续每步再增量保存 */
    identity::save(root, &store)?;

    let mut executed = 0usize;
    let mut idx = 0usize;
    while idx < journal.steps.len() {
        if journal.steps[idx].status == "done" {
            idx += 1;
            continue;
        }
        let step = journal.steps[idx].clone();
        if step.kind == "move" {
            /* 先修账（若上次已搬文件只差账），再动文件；执行后立即保存身份与日志 */
            let from_abs = user_root.join(&step.from);
            let to_abs = user_root.join(&step.to);
            move_file_verified(&from_abs, &to_abs, &step.sha256)?;
            apply_store_move(root, user_root, &mut store, &step)?;
            identity::save(root, &store)?;
            report.moved.push(MoveItem {
                identity_id: step.identity_id.clone(),
                from: step.from.clone(),
                to: step.to.clone(),
            });
        } else if step.kind == "merge" {
            /* 合并前按当前盘面再核一次 blocker（防止迁移期间用户开始编辑） */
            let drop_id = store.iter().find(|x| x.id == step.identity_id);
            if let Some(drop) = drop_id {
                let active_path = super::app_state::active_preset(root)?.and_then(|a| a.path);
                let draft_paths = {
                    let mut out = Vec::new();
                    if let Some(d) = super::app_state::draft(root)? {
                        if let Some(p) = d.path {
                            out.push(p);
                        }
                    }
                    if let Some(t) = super::app_state::text_draft(root)? {
                        out.push(t.path);
                    }
                    out
                };
                let decisions_nonempty =
                    !super::app_state::param_decisions(root, &drop.path)?.is_empty();
                if let Some(reason) = merge_blocker(
                    root,
                    user_root,
                    drop,
                    active_path.as_deref(),
                    &draft_paths,
                    decisions_nonempty,
                ) {
                    report.conflicts.push(ConflictItem {
                        logical_key: drop.logical_key.clone().unwrap_or_default(),
                        track: drop.track.as_ref().map(TrackKey::key),
                        identity_ids: vec![drop.id.clone()],
                        reason: reason.to_owned(),
                    });
                    /* 冲突：把这步移出待执行计划（保留文件原位，下次重新评估） */
                    journal.steps.remove(idx);
                    save_journal(root, &journal)?;
                    continue;
                }
                let drop_abs = user_root.join(&step.from);
                let rec_abs = root.join(&step.to);
                move_file_verified(&drop_abs, &rec_abs, &step.sha256)?;
                let moved = apply_store_merge(root, user_root, &mut store, &step)?;
                identity::save(root, &store)?;
                report.merged.push(MergeItem {
                    kept_identity_id: step.keep_id.clone().unwrap_or_default(),
                    merged_identity_id: step.identity_id.clone(),
                    merged_path: step.from.clone(),
                    recovery_path: step.to.clone(),
                    transactions_moved: moved,
                });
            } else if root.join(&step.to).is_file() {
                /* 上次已删身份但日志未完成：确认 recovery 存在就补记 done */
            } else {
                report.conflicts.push(ConflictItem {
                    logical_key: String::new(),
                    track: None,
                    identity_ids: vec![step.identity_id.clone()],
                    reason: "merge_state_lost".to_owned(),
                });
                journal.steps.remove(idx);
                save_journal(root, &journal)?;
                continue;
            }
        } else {
            idx += 1;
            continue;
        }
        /* 标记完成并持久化 */
        if let Some(s) = journal.steps.iter_mut().find(|s| s.key == step.key) {
            s.status = "done".to_owned();
        }
        save_journal(root, &journal)?;
        executed += 1;
        if fail_after == Some(executed) {
            return Err(AppError::internal("模拟迁移中断".to_owned()));
        }
        idx += 1;
    }

    /* 兜底补全旧数据未迁移绑定：只补 None，不动显式 Following / Paused / Detached */
    for id in store.iter_mut() {
        if id.update_binding.is_none() {
            id.update_binding = Some(id.effective_binding());
        }
    }
    identity::save(root, &store)?;
    journal.finished = true;
    save_journal(root, &journal)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_layout_uses_machine_version_and_track_only() {
        let mut id = PresetIdentity {
            id: "pid_1".to_owned(),
            file_name: "A1_MINI-compat-delbc.toml".to_owned(),
            logical_key: Some("A1_MINI/COMPAT_DELBC".to_owned()),
            ..Default::default()
        };
        id.current_version = Some(super::super::identity::VersionAttrs {
            asset_key: Some("A1_MINI/COMPAT_DELBC".to_owned()),
            ..Default::default()
        });
        id.track = TrackKey::of_parts(
            Some("support-ease"),
            Some("mucorebenc/mkpsupportease"),
            Some("feat/x"),
        );
        assert_eq!(
            target_rel_of(&id).as_deref(),
            Some("presets-local/A1_MINI/COMPAT_DELBC/feat-x/A1_MINI-compat-delbc.toml")
        );
    }

    #[test]
    fn journal_step_roundtrips_and_has_sha() {
        let dir = tempfile::tempdir().unwrap();
        let j = Journal {
            schema: JOURNAL_SCHEMA,
            finished: false,
            steps: vec![JournalStep {
                key: "move:pid:1->2".to_owned(),
                kind: "move".to_owned(),
                identity_id: "pid".to_owned(),
                from: "presets-local/a.toml".to_owned(),
                to: "presets-local/b.toml".to_owned(),
                keep_id: None,
                sha256: "abc".to_owned(),
                status: "pending".to_owned(),
            }],
        };
        save_journal(dir.path(), &j).unwrap();
        assert_eq!(load_journal(dir.path()).steps.len(), 1);
    }
}
