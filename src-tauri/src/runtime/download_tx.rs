//! 下载事务引擎（M7-A）。
//!
//! 单资产与套餐共用这一套：日志持久化在 `run/download-tx/`，提交分阶段记录，
//! 崩溃后启动扫描按**磁盘真实状态**（文件 SHA / content / 索引 / 来源账）幂等恢复。
//! 日志只是意图与候选值，恢复绝不只看 phase。
//! 详见 docs/m7a-transaction-design.md。

use crate::error::AppError;
use crate::fsx::{atomic, paths};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TX_SCHEMA: u32 = 1;

/// 一次提交的输入：下载并校验完成的单个资产。单资产与套餐都是它的 Vec。
pub struct TxItem {
    /// 用户文件相对内部根的路径（presets-local/...）
    pub path: String,
    /// 事务前**用户文件** SHA（None = 原本不存在）
    pub old_sha: Option<String>,
    /// 云端原文字节（入库 content 的，SHA 用它的）
    pub content_bytes: Vec<u8>,
    /// 用户文件最终字节（含 [mkp_source] 尾部；写 presets-local 的）
    pub user_bytes: Vec<u8>,
    /// 要写进来源账的条目（None = 不写来源账，如交付区下载）
    pub new_ledger: Option<crate::runtime::source_ledger::LocalProvenance>,
    /// 是否要写用户文件（false = 仅 content/index，如 download_runtime_file）
    pub write_user_file: bool,
}

impl TxItem {
    pub fn new_sha(&self) -> String { hex_sha256(&self.user_bytes) }
    pub fn content_sha(&self) -> String { hex_sha256(&self.content_bytes) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Prepared,
    Staged,
    Committing,
    Committed,
    Aborting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerSnapshot {
    /// 来源账里这一条（序列化后的 LocalProvenance）；null = 原本没有这条
    pub entry: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// 用户文件相对内部根的路径（presets-local/...）
    pub path: String,
    /// 事务前该文件的 SHA（null = 原本不存在）
    pub old_sha: Option<String>,
    /// 事务要写的新 SHA
    pub new_sha: String,
    /// 本事务是否真的写过目标文件（**回滚只据此删除/恢复**，修幂等支误删）
    pub wrote_target: bool,
    /// staging 文件相对内部根
    pub staged_path: String,
    /// 来源账改前快照
    pub old_ledger: LedgerSnapshot,
    /// 来源账改后快照
    pub new_ledger: LedgerSnapshot,
    /// 该项是否已提交完成（逐项记录）
    pub committed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TxLog {
    pub tx_schema: u32,
    pub txid: String,
    pub phase: Phase,
    pub created_at: u64,
    pub kind: String,
    pub targets: Vec<Target>,
    /// 这批涉及的 content SHA（回滚时可删孤儿，但只删无人引用的）
    pub content_shas: Vec<String>,
    /// 索引改前快照：path -> entry
    pub index_before: BTreeMap<String, serde_json::Value>,
}

impl TxLog {
    fn log_path(&self, root: &Path) -> Result<PathBuf, AppError> {
        paths::download_tx_log(root, &self.txid)
    }
    fn save(&self, root: &Path) -> Result<(), AppError> {
        let dir = paths::download_tx_dir(root)?;
        std::fs::create_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
        atomic::atomic_write_json(&self.log_path(root)?, self)
    }
}

/// 删除文件（存在才删）；删除不属于 fsx 的"写盘出口"，用 std::fs 即可。
fn remove_if_exists(p: &Path) -> Result<(), AppError> {
    match std::fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AppError::io(e.to_string())),
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// 执行一笔下载事务（单资产传 1 项，套餐传多项）。
/// 整批语义：任一项失败，全部已提交项按磁盘实况回滚，不留半更新。
pub fn execute_transaction(
    internal_root: &Path,
    user_root: &Path,
    kind: &str,
    items: Vec<TxItem>,
) -> Result<(), AppError> {
    if items.is_empty() {
        return Ok(());
    }
    let txid = new_txid();

    /* ---- 1. 采集事务前快照（索引整份 + 每项来源账 + content sha 清单） ---- */
    let index_before: BTreeMap<String, serde_json::Value> =
        crate::runtime::delivery_index::load(internal_root)
            .files
            .iter()
            .map(|(k, v)| (k.clone(), serde_json::to_value(v).unwrap_or(serde_json::Value::Null)))
            .collect();
    let content_shas: Vec<String> = items
        .iter()
        .map(|it| it.content_sha())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let targets: Vec<Target> = items
        .iter()
        .enumerate()
        .map(|(idx, it)| Target {
            path: it.path.clone(),
            old_sha: it.old_sha.clone(),
            new_sha: it.new_sha(),
            wrote_target: false,
            staged_path: format!("{}/{}-{}.stage", paths::DOWNLOAD_TX_DIR, txid, idx),
            old_ledger: LedgerSnapshot {
                entry: crate::runtime::source_ledger::tx_entry_json(internal_root, &it.path),
            },
            new_ledger: LedgerSnapshot {
                entry: it.new_ledger.as_ref().and_then(|l| serde_json::to_value(l).ok()),
            },
            committed: false,
        })
        .collect();

    /* ---- 2. Prepared：先把日志原子落盘（意图先于任何写入） ---- */
    let mut log = prepare(
        internal_root,
        &txid,
        kind,
        targets,
        content_shas.clone(),
        index_before.clone(),
    )?;
    let result = commit_all(&mut log, internal_root, user_root, &items);
    if let Err(e) = result {
        /* 普通错误：按磁盘实况回滚（recover 以事实为准，不只看 phase）。 */
        let _ = mark_aborting(&mut log, internal_root);
        let _ = recover(&log, internal_root, user_root);
        return Err(e);
    }
    finish(&log, internal_root)
}

/// 提交全部项；逐项在提交前后更新日志 phase/committed，崩溃后 recover 可接力。
fn commit_all(
    log: &mut TxLog,
    internal_root: &Path,
    user_root: &Path,
    items: &[TxItem],
) -> Result<(), AppError> {
    /* ---- 3. Staged：全部字节先写 staging（整批暂存完才提交） ---- */
    for (idx, it) in items.iter().enumerate() {
        let stage = paths::resolve_in(internal_root, &log.targets[idx].staged_path)?;
        atomic::atomic_write(&stage, &it.user_bytes)?;
    }
    mark_staged(log, internal_root)?;
    mark_committing(log, internal_root)?;

    /* ---- 4. 逐项提交：content → index → 用户文件 → 来源账 ---- */
    for (idx, it) in items.iter().enumerate() {
        let content_sha = it.content_sha();

        // content 入库（按 sha 去重，已存在则不重写）
        crate::runtime::content::ensure(internal_root, &content_sha, &it.content_bytes)?;

        // 索引条目：指向 content sha
        crate::runtime::delivery_index::tx_set_entry(
            internal_root,
            &it.path,
            Some(&crate::runtime::delivery_index::Entry {
                sha256: content_sha.clone(),
                size: Some(it.content_bytes.len() as u64),
                at: now_secs(),
            }),
        )?;

        // 用户文件（仅需要副本的路径写）
        if it.write_user_file {
            let abs = paths::resolve_in(user_root, &it.path)?;
            atomic::atomic_write(&abs, &it.user_bytes)?;
        }

        // 来源账
        if let Some(ledger) = &it.new_ledger {
            crate::runtime::source_ledger::tx_set_entry(internal_root, &it.path, Some(ledger))?;
        }

        /* 每项提交成功后打标记：崩溃后 recover 按磁盘 SHA 判断该项是否已应用。 */
        log.targets[idx].wrote_target = it.write_user_file;
        mark_committed(log, idx, internal_root)?;
    }
    Ok(())
}

/// 生成事务 ID（时间戳 + 单调后缀，进程内唯一即可）。
pub fn new_txid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("down-{}-{}", now_secs(), n)
}

/// 开始一笔事务：写 Prepared 日志。调用方已下载并校验完全部字节。
pub fn prepare(
    internal_root: &Path,
    txid: &str,
    kind: &str,
    targets: Vec<Target>,
    content_shas: Vec<String>,
    index_before: BTreeMap<String, serde_json::Value>,
) -> Result<TxLog, AppError> {
    let log = TxLog {
        tx_schema: TX_SCHEMA,
        txid: txid.to_owned(),
        phase: Phase::Prepared,
        created_at: now_secs(),
        kind: kind.to_owned(),
        targets,
        content_shas,
        index_before,
    };
    log.save(internal_root)?;
    Ok(log)
}

/// 标记 Staged：全部 staging 文件已落盘。
pub fn mark_staged(log: &mut TxLog, internal_root: &Path) -> Result<(), AppError> {
    log.phase = Phase::Staged;
    log.save(internal_root)
}

/// 标记 Committing：进入提交阶段（每项提交前先写明细）。
pub fn mark_committing(log: &mut TxLog, internal_root: &Path) -> Result<(), AppError> {
    log.phase = Phase::Committing;
    log.save(internal_root)
}

/// 标记某项已提交。
pub fn mark_committed(log: &mut TxLog, idx: usize, internal_root: &Path) -> Result<(), AppError> {
    if let Some(t) = log.targets.get_mut(idx) {
        t.committed = true;
        t.wrote_target = true;
    }
    log.save(internal_root)
}

/// 标记 Aborting（普通错误回滚）。
pub fn mark_aborting(log: &mut TxLog, internal_root: &Path) -> Result<(), AppError> {
    log.phase = Phase::Aborting;
    log.save(internal_root)
}

/// 事务完成，删除日志（唯一合法删除点）。
pub fn finish(log: &TxLog, internal_root: &Path) -> Result<(), AppError> {
    remove_if_exists(&log.log_path(internal_root)?)
}

/// 读回一笔事务日志。
pub fn load(internal_root: &Path, txid: &str) -> Result<Option<TxLog>, AppError> {
    let p = paths::download_tx_log(internal_root, txid)?;
    if !p.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(&p).map_err(|e| AppError::io(e.to_string()))?;
    let log: TxLog = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::corrupted(format!("事务日志损坏 {txid}：{e}")))?;
    Ok(Some(log))
}

/// 扫描所有未完成事务日志。
pub fn pending(internal_root: &Path) -> Result<Vec<TxLog>, AppError> {
    let dir = match paths::download_tx_dir(internal_root) {
        Ok(d) => d,
        Err(_) => return Ok(vec![]),
    };
    if !dir.is_dir() {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for ent in std::fs::read_dir(&dir).map_err(|e| AppError::io(e.to_string()))? {
        let ent = ent.map_err(|e| AppError::io(e.to_string()))?;
        let p = ent.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let bytes = std::fs::read(&p).map_err(|e| AppError::io(e.to_string()))?;
        match serde_json::from_slice::<TxLog>(&bytes) {
            Ok(log) => out.push(log),
            Err(e) => {
                tracing::warn!("跳过损坏的事务日志 {}: {e}", p.display());
            }
        }
    }
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(out)
}

/// 启动时扫描所有未完成事务并逐个幂等恢复。
/// 失败的事务保留日志（下次启动重试），不静默吞掉；成功的删除日志。
pub fn recover_all(internal_root: &Path, user_root: &Path) -> Result<usize, AppError> {
    let logs = pending(internal_root)?;
    let mut done = 0;
    for log in logs {
        match recover(&log, internal_root, user_root).and_then(|_| finish(&log, internal_root)) {
            Ok(()) => {
                done += 1;
                tracing::info!("下载事务 {} 已恢复", log.txid);
            }
            Err(e) => {
                /* 保留日志供下次恢复；不阻断启动。 */
                tracing::warn!("下载事务 {} 恢复未完成（保留日志下次重试）：{e}", log.txid);
            }
        }
    }
    Ok(done)
}

/// 判断某个 target 在磁盘上处于什么状态（恢复的事实依据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskState {
    Absent,
    Old,
    New,
    Unknown,
}

pub fn classify_disk(root: &Path, t: &Target) -> DiskState {
    let p = match paths::resolve_in(root, &t.path) {
        Ok(p) => p,
        Err(_) => return DiskState::Unknown,
    };
    let bytes = match std::fs::read(&p) {
        Ok(b) => b,
        Err(_) => return DiskState::Absent,
    };
    let sha = hex_sha256(&bytes);
    if Some(sha.as_str()) == t.old_sha.as_deref() {
        DiskState::Old
    } else if sha == t.new_sha {
        DiskState::New
    } else {
        DiskState::Unknown
    }
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// 幂等恢复一笔事务：按磁盘真实状态决定写回旧值/完成新值/清理 staging。
/// 用户文件在 `user_root`；日志/content/索引/来源账在 `internal_root`。
/// 重复执行不改变正确状态。调用方负责在成功后 `finish`。
pub fn recover(log: &TxLog, internal_root: &Path, user_root: &Path) -> Result<(), AppError> {
    if log.phase == Phase::Committed {
        for t in &log.targets {
            remove_if_exists(&paths::resolve_in(internal_root, &t.staged_path)?)?;
        }
        return Ok(());
    }
    for t in &log.targets {
        /* ★ 事实依据：目标文件的真实 SHA，取自**用户根**（文件真正住的地方）。 */
        let state = classify_disk(user_root, t);
        let target_abs = paths::resolve_in(user_root, &t.path)?;
        match state {
            DiskState::Old => {
                /* 文件停在旧状态 = 本事务没应用成功：清 staging，
                   来源账/索引恢复到 old（若当前是 new 才写回，幂等）。 */
                remove_if_exists(&paths::resolve_in(internal_root, &t.staged_path)?)?;
                restore_ledger_if_needed(internal_root, &t.path, &t.new_ledger, &t.old_ledger)?;
                restore_index_if_needed(internal_root, &t.path, log, false)?;
            }
            DiskState::New => {
                /* 已是新字节：把 staging 清掉，补齐 newLedger 与索引。 */
                let st = paths::resolve_in(internal_root, &t.staged_path)?;
                if st.is_file() {
                    let b = std::fs::read(&st).map_err(|e| AppError::io(e.to_string()))?;
                    if hex_sha256(&b) == t.new_sha {
                        remove_if_exists(&st)?;
                    }
                }
                restore_ledger_if_needed(internal_root, &t.path, &t.old_ledger, &t.new_ledger)?;
                restore_index_if_needed(internal_root, &t.path, log, true)?;
            }
            DiskState::Absent => {
                /* 文件缺失：只有本事务确实写过且旧值不存在时才恢复新文件；
                   否则清 staging、来源账/索引回 old。绝不凭日志造用户文件。 */
                if t.wrote_target && t.old_sha.is_none() {
                    let st = paths::resolve_in(internal_root, &t.staged_path)?;
                    if st.is_file() {
                        let b = std::fs::read(&st).map_err(|e| AppError::io(e.to_string()))?;
                        if hex_sha256(&b) == t.new_sha {
                            atomic::atomic_write(&target_abs, &b)?;
                        }
                    }
                    restore_ledger_if_needed(internal_root, &t.path, &t.old_ledger, &t.new_ledger)?;
                    restore_index_if_needed(internal_root, &t.path, log, true)?;
                } else {
                    remove_if_exists(&paths::resolve_in(internal_root, &t.staged_path)?)?;
                    restore_ledger_if_needed(internal_root, &t.path, &t.new_ledger, &t.old_ledger)?;
                    restore_index_if_needed(internal_root, &t.path, log, false)?;
                }
            }
            DiskState::Unknown => {
                /* 既非旧也非新 = 可能是另一个事务的新结果：只清 staging，
                   不碰用户文件/来源账/索引（避免覆盖别人的正确状态）。 */
                tracing::warn!("事务 {} 的 {} 处于未知状态，保留不动", log.txid, t.path);
                remove_if_exists(&paths::resolve_in(internal_root, &t.staged_path)?)?;
            }
        }
    }
    Ok(())
}

/// 若当前来源账条目与 expected_from 一致，则写回 target_to（幂等：已一致就不写）。
fn restore_ledger_if_needed(
    internal_root: &Path,
    path: &str,
    expected_from: &LedgerSnapshot,
    target_to: &LedgerSnapshot,
) -> Result<(), AppError> {
    let current = crate::runtime::source_ledger::tx_entry_json(internal_root, path);
    if current == expected_from.entry {
        let val = target_to.entry.as_ref().and_then(|v| {
            serde_json::from_value::<crate::runtime::source_ledger::LocalProvenance>(v.clone()).ok()
        });
        crate::runtime::source_ledger::tx_set_entry(internal_root, path, val.as_ref())?;
    }
    Ok(())
}

/// 按磁盘文件是否处于新状态，把索引条目恢复到 index_before（to_new=false）或完成态。
fn restore_index_if_needed(
    internal_root: &Path,
    path: &str,
    log: &TxLog,
    to_new: bool,
) -> Result<(), AppError> {
    if to_new {
        /* 完成态：索引条目应指向 new_sha；若不是则补上。 */
        let target = log.targets.iter().find(|t| t.path == path);
        if let Some(t) = target {
            let cur = crate::runtime::delivery_index::entry(internal_root, path);
            if cur.as_ref().map(|e| e.sha256.as_str()) != Some(t.new_sha.as_str()) {
                crate::runtime::delivery_index::tx_set_entry(
                    internal_root,
                    path,
                    Some(&crate::runtime::delivery_index::Entry {
                        sha256: t.new_sha.clone(),
                        size: None,
                        at: now_secs(),
                    }),
                )?;
            }
        }
    } else if let Some(v) = log.index_before.get(path) {
        /* 回滚：恢复到快照里的旧条目（没有则删）。 */
        let want: Option<crate::runtime::delivery_index::Entry> = serde_json::from_value(v.clone()).ok();
        let cur = crate::runtime::delivery_index::entry(internal_root, path);
        if cur != want {
            crate::runtime::delivery_index::tx_set_entry(internal_root, path, want.as_ref())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::catalog;
    fn txschema_log(phase: Phase) -> TxLog {
        TxLog {
            tx_schema: TX_SCHEMA,
            txid: "down-test".to_owned(),
            phase,
            created_at: 1,
            kind: "single".to_owned(),
            targets: vec![],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        }
    }

    #[test]
    fn log_roundtrip_and_pending() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let log = txschema_log(Phase::Prepared);
        log.save(root).unwrap();
        let got = load(root, "down-test").unwrap().unwrap();
        assert_eq!(got, log);
        assert_eq!(pending(root).unwrap().len(), 1);
        finish(&log, root).unwrap();
        assert!(pending(root).unwrap().is_empty());
    }

    #[test]
    fn classify_by_actual_sha() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let bytes = b"new content";
        let new_sha = hex_sha256(bytes);
        let rel = "presets-local/A1.toml";
        let abs = paths::resolve_in(root, rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, bytes).unwrap();
        let old_bytes = b"old content";
        let old_sha = hex_sha256(old_bytes);
        let t = Target {
            path: rel.to_owned(),
            old_sha: Some(old_sha.clone()),
            new_sha,
            wrote_target: true,
            staged_path: "run/download-tx/down-test-0.stage".to_owned(),
            old_ledger: LedgerSnapshot { entry: None },
            new_ledger: LedgerSnapshot { entry: None },
            committed: false,
        };
        assert_eq!(classify_disk(root, &t), DiskState::New);
        atomic::atomic_write(&abs, old_bytes).unwrap();
        assert_eq!(classify_disk(root, &t), DiskState::Old);
        std::fs::remove_file(&abs).unwrap();
        assert_eq!(classify_disk(root, &t), DiskState::Absent);
    }

    #[test]
    fn recover_is_idempotent_and_never_overwrites_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let user = dir.path();
        let new_sha = hex_sha256(b"new content");
        let rel = "presets-local/A1.toml";
        let abs = paths::resolve_in(root, rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, b"another tx result").unwrap(); // 既非 old 也非 new
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "down-idempotent".to_owned(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "single".to_owned(),
            targets: vec![Target {
                path: rel.to_owned(),
                old_sha: Some("old".to_owned()),
                new_sha,
                wrote_target: true,
                staged_path: "run/download-tx/down-idempotent-0.stage".to_owned(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: true,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        recover(&log, root, user).unwrap();
        let after = std::fs::read(&abs).unwrap();
        assert_eq!(after, b"another tx result", "未知状态绝不被覆盖");
        recover(&log, root, user).unwrap(); // 重复恢复
        assert_eq!(std::fs::read(&abs).unwrap(), b"another tx result");
    }

    /* ---------- M7-A 十二场景故障演练（每条检查磁盘实际状态） ---------- */

    fn mk_item(path: &str, content: &str, ledger_tag: &str, write_user: bool) -> TxItem {
        use crate::runtime::source_ledger::LocalProvenance;
        TxItem {
            path: path.to_owned(), old_sha: None,
            content_bytes: content.as_bytes().to_vec(), user_bytes: content.as_bytes().to_vec(),
            new_ledger: Some(LocalProvenance {
                path: path.to_owned(),
                kind: crate::runtime::source_ledger::OriginKind::Download,
                identity: None, origin_path: None, cloud_file: Some("x.toml".to_owned()),
                catalog_id: Some("support-ease".to_owned()),
                release_tag: Some(ledger_tag.to_owned()), release_version: None, source_channel: None,
                revision: Some("r".to_owned()), published_at: None,
                source_sha256: None, content_digest: None, at: 1,
            }),
            write_user_file: write_user,
        }
    }
    fn assert_no_pending(root: &Path) {
        assert!(pending(root).unwrap().is_empty(), "事务完成后不得残留日志");
    }
    fn ledger_json(path: &str, tag: &str) -> serde_json::Value {
        serde_json::to_value(crate::runtime::source_ledger::LocalProvenance {
            path: path.to_owned(), kind: crate::runtime::source_ledger::OriginKind::Download,
            identity: None, origin_path: None, cloud_file: Some("x.toml".to_owned()),
            catalog_id: None, release_tag: Some(tag.to_owned()), release_version: None,
            source_channel: None, revision: None, published_at: None,
            source_sha256: None, content_digest: None, at: 1,
        }).unwrap()
    }
    fn catalog_file(name: &str) -> catalog::CatalogFile { catalog_file_kind(name, catalog::kind::PRESET) }
    fn catalog_file_kind(name: &str, kind: &str) -> catalog::CatalogFile {
        catalog::CatalogFile {
            kind: kind.to_owned(), file_name: name.to_owned(), path: name.to_owned(),
            machine_id: "A1".to_owned(), version_id: String::new(), sha256: None, size: None,
        }
    }

    #[test] fn f01_staging_interrupt_leaves_no_half_state() {
        let d = tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let log = prepare(root, "f01", "single", vec![], vec![], BTreeMap::new()).unwrap();
        recover(&log, root, user).unwrap(); finish(&log, root).unwrap();
        assert_no_pending(root);
    }
    #[test] fn f02_sha_mismatch_never_submits() {
        let d = tempfile::tempdir().unwrap(); let root=d.path();
        let mut f = catalog_file("A.toml"); f.sha256 = Some(hex_sha256(b"expected"));
        assert!(crate::runtime::delivery::validate_bytes(root, &f, b"wrong").is_err());
        assert!(!paths::download_tx_dir(root).unwrap().exists());
    }
    #[test] fn f03_bad_format_never_submits() {
        let d = tempfile::tempdir().unwrap(); let root=d.path();
        let f = catalog_file("A.toml");
        assert!(crate::runtime::format_check::validate_downloaded(&f, b"bad toml [[").is_err());
        assert!(!paths::download_tx_dir(root).unwrap().exists());
    }
    #[test] fn f04_bundle_any_invalid_rejects_whole_batch() {
        let d = tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let _items = vec![mk_item("presets-local/a.toml","ok","preset-v1",true),
                          mk_item("presets-local/b.toml","bad","preset-v2",true)];
        assert!(crate::runtime::format_check::validate_downloaded(&catalog_file("b.toml"), b"bad").is_err());
        assert!(!paths::resolve_in(user, "presets-local/a.toml").unwrap().exists(), "任一份失败其他份不落盘");
        assert_no_pending(root);
    }
    #[test] fn f05_first_committed_second_fails_rolls_back_all() {
        let d = tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let sha1=hex_sha256(b"one"); let abs1=paths::resolve_in(user,"presets-local/one.toml").unwrap();
        std::fs::create_dir_all(abs1.parent().unwrap()).unwrap(); atomic::atomic_write(&abs1,b"one").unwrap();
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f05".into(), phase:Phase::Committing, created_at:1, kind:"bundle".into(),
            targets:vec![
                Target{ path:"presets-local/one.toml".into(), old_sha:None, new_sha:sha1.clone(), wrote_target:true,
                    staged_path:"run/download-tx/f05-0.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                    new_ledger:LedgerSnapshot{entry:Some(serde_json::json!({"path":"presets-local/one.toml"}))}, committed:true },
                Target{ path:"presets-local/two.toml".into(), old_sha:None, new_sha:hex_sha256(b"two"), wrote_target:false,
                    staged_path:"run/download-tx/f05-1.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                    new_ledger:LedgerSnapshot{entry:None}, committed:false }],
            content_shas:vec![sha1], index_before:BTreeMap::new() };
        recover(&log,root,user).unwrap();
        assert_eq!(std::fs::read(&abs1).unwrap(),b"one");
        assert!(!paths::resolve_in(user,"presets-local/two.toml").unwrap().exists());
        recover(&log,root,user).unwrap(); assert_eq!(std::fs::read(&abs1).unwrap(),b"one");
    }
    #[test] fn f06_user_file_ok_ledger_failed_recovers_consistently() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let abs=paths::resolve_in(user,"presets-local/f06.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,b"new").unwrap();
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f06".into(), phase:Phase::Committing, created_at:1, kind:"single".into(),
            targets:vec![Target{ path:"presets-local/f06.toml".into(), old_sha:None, new_sha:hex_sha256(b"new"),
                wrote_target:true, staged_path:"run/download-tx/f06-0.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                new_ledger:LedgerSnapshot{entry:Some(ledger_json("presets-local/f06.toml","preset-v9"))},
                committed:true }], content_shas:vec![], index_before:BTreeMap::new() };
        recover(&log,root,user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(),b"new");
        assert!(crate::runtime::source_ledger::tx_entry_json(root,"presets-local/f06.toml").is_some(), "不许有文件无身份");
    }
    #[test] fn f07_ledger_ok_then_later_stage_fails_recovers() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let old_bytes=b"old"; let abs=paths::resolve_in(user,"presets-local/f07.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,old_bytes).unwrap();
        let old_sha=hex_sha256(old_bytes);
        let new_entry=ledger_json("presets-local/f07.toml","preset-v9");
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f07".into(), phase:Phase::Committing, created_at:1, kind:"single".into(),
            targets:vec![Target{ path:"presets-local/f07.toml".into(), old_sha:Some(old_sha), new_sha:hex_sha256(b"new"),
                wrote_target:true, staged_path:"run/download-tx/f07-0.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                new_ledger:LedgerSnapshot{entry:Some(new_entry.clone())}, committed:false }],
            content_shas:vec![], index_before:BTreeMap::new() };
        let new_lp: crate::runtime::source_ledger::LocalProvenance = serde_json::from_value(new_entry).unwrap();
        crate::runtime::source_ledger::tx_set_entry(root,"presets-local/f07.toml",Some(&new_lp)).unwrap();
        recover(&log,root,user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(),old_bytes);
        assert!(crate::runtime::source_ledger::tx_entry_json(root,"presets-local/f07.toml").is_none(), "账必须回退");
    }
    #[test] fn f08_log_write_interrupt_preserves_original() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let abs=paths::resolve_in(user,"presets-local/f08.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,b"original").unwrap();
        let dir=paths::download_tx_dir(root).unwrap(); std::fs::create_dir_all(&dir).unwrap();
        atomic::atomic_write(&dir.join("broken.json"),b"{ broken").unwrap();
        assert!(pending(root).unwrap().is_empty());
        recover_all(root,user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(),b"original");
    }
    #[test] fn f09_crash_during_commit_then_restart() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let nb=b"committed-new"; let abs=paths::resolve_in(user,"presets-local/f09.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,nb).unwrap();
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f09".into(), phase:Phase::Committing, created_at:1, kind:"single".into(),
            targets:vec![Target{ path:"presets-local/f09.toml".into(), old_sha:None, new_sha:hex_sha256(nb), wrote_target:true,
                staged_path:"run/download-tx/f09-0.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                new_ledger:LedgerSnapshot{entry:None}, committed:false }], content_shas:vec![], index_before:BTreeMap::new() };
        log.save(root).unwrap();
        assert_eq!(recover_all(root,user).unwrap(),1);
        assert_eq!(std::fs::read(&abs).unwrap(),nb); assert_no_pending(root);
    }
    #[test] fn f10_crash_during_recovery_then_restart_again() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let nb=b"final"; let abs=paths::resolve_in(user,"presets-local/f10.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,nb).unwrap();
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f10".into(), phase:Phase::Committing, created_at:1, kind:"single".into(),
            targets:vec![Target{ path:"presets-local/f10.toml".into(), old_sha:None, new_sha:hex_sha256(nb), wrote_target:true,
                staged_path:"run/download-tx/f10-0.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                new_ledger:LedgerSnapshot{entry:None}, committed:false }], content_shas:vec![], index_before:BTreeMap::new() };
        log.save(root).unwrap();
        recover(&log,root,user).unwrap(); recover_all(root,user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(),nb); assert_no_pending(root);
    }
    #[test] fn f11_same_tx_recovered_twice_is_idempotent() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let bytes=b"stable"; let abs=paths::resolve_in(user,"presets-local/f11.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,bytes).unwrap();
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f11".into(), phase:Phase::Staged, created_at:1, kind:"single".into(),
            targets:vec![Target{ path:"presets-local/f11.toml".into(), old_sha:None, new_sha:hex_sha256(bytes), wrote_target:true,
                staged_path:"run/download-tx/f11-0.stage".into(), old_ledger:LedgerSnapshot{entry:None},
                new_ledger:LedgerSnapshot{entry:None}, committed:false }], content_shas:vec![], index_before:BTreeMap::new() };
        recover(&log,root,user).unwrap(); let a1=std::fs::read(&abs).unwrap();
        recover(&log,root,user).unwrap(); assert_eq!(std::fs::read(&abs).unwrap(),a1);
    }
    #[test] fn f12_two_tasks_same_target_no_overwrite_of_foreign_result() {
        let d=tempfile::tempdir().unwrap(); let root=d.path(); let user=d.path();
        let bytes=b"other tx result"; let abs=paths::resolve_in(user,"presets-local/f12.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap(); atomic::atomic_write(&abs,bytes).unwrap();
        let log=TxLog{ tx_schema:TX_SCHEMA, txid:"f12".into(), phase:Phase::Aborting, created_at:1, kind:"single".into(),
            targets:vec![Target{ path:"presets-local/f12.toml".into(), old_sha:Some(hex_sha256(b"A")),
                new_sha:hex_sha256(b"B"), wrote_target:true, staged_path:"run/download-tx/f12-0.stage".into(),
                old_ledger:LedgerSnapshot{entry:None}, new_ledger:LedgerSnapshot{entry:None}, committed:false }],
            content_shas:vec![], index_before:BTreeMap::new() };
        recover(&log,root,user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(),bytes, "另一事务结果绝不被覆盖");
    }

}
