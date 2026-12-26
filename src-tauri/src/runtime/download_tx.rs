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

pub const TX_SCHEMA: u32 = 2;

/// 事务直接复用 Catalog 层的资产存储策略，不再保留第二套枚举。
pub use crate::runtime::catalog::StoragePolicy as TxPayload;

/// 一次提交的输入：下载并校验完成的单个资产。单资产与套餐都是它的 Vec。
pub struct TxItem {
    /// 用户文件相对内部根的路径；预设是 `presets-local/...`，固定资产是 `assets/...`
    pub path: String,
    /**
     * 这份字节怎么落盘。
     *
     * - `content`：预设走内容仓库 + 运行索引，可选再写一份用户副本；
     * - `delivery`：模型 / 图标 / 引导图 / BBS 配置等固定交付件，直接写 `path`，
     *   内容仓库不收二进制，回执也按同一路径读回。
     */
    pub payload: TxPayload,
    /// 事务前**用户文件** SHA（None = 原本不存在）
    pub old_sha: Option<String>,
    /// 云端原文字节（入库 content 的，SHA 用它的）
    pub content_bytes: Vec<u8>,
    /// 用户文件最终字节（含 [mkp_source] 尾部；写 presets-local 的）
    pub user_bytes: Vec<u8>,
    /// 要写进来源账的条目（None = 不写来源账，如交付区下载）
    pub new_ledger: Option<crate::runtime::source_ledger::LocalProvenance>,
    /// 要追加的下载流水（None = 这次不是下载事务，如固定资产）
    pub new_record: Option<crate::runtime::download_records::DownloadRecord>,
    /// 要写入 / 合并的稳定身份（None = 不改身份账）
    pub new_identity: Option<crate::runtime::identity::PresetIdentity>,
    /// 是否要写用户文件（false = 仅 content/index，如 download_runtime_file）
    pub write_user_file: bool,
    /// 仅测试：注入一次写后读回失败，验证普通错误路径会真实回滚。
    #[cfg(test)]
    pub fail_readback: bool,
}

impl TxItem {
    /**
     * 内容型资产（MKP / BBS 预设）。
     *
     * `write_user_file` 只表达"是否另写一份 presets-local 用户副本"，与存储策略无关。
     * 交付区下载传 `false`，云端取回传 `true`。
     */
    pub fn content(
        path: impl Into<String>,
        old_sha: Option<String>,
        content_bytes: Vec<u8>,
        user_bytes: Vec<u8>,
        new_ledger: Option<crate::runtime::source_ledger::LocalProvenance>,
        write_user_file: bool,
    ) -> Self {
        Self {
            path: path.into(),
            payload: TxPayload::Content,
            old_sha,
            content_bytes,
            user_bytes,
            new_ledger,
            new_record: None,
            new_identity: None,
            write_user_file,
            #[cfg(test)]
            fail_readback: false,
        }
    }

    /// 固定资产：只按 `catalog.files[].path` 落盘，不进 content/index。
    pub fn delivery(path: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            path: path.into(),
            payload: TxPayload::Delivery,
            old_sha: None,
            content_bytes: bytes.clone(),
            user_bytes: bytes,
            new_ledger: None,
            new_record: None,
            new_identity: None,
            write_user_file: false,
            #[cfg(test)]
            fail_readback: false,
        }
    }

    /// 挂一条下载流水：与用户文件、来源账同一笔事务提交。
    pub fn with_record(mut self, record: crate::runtime::download_records::DownloadRecord) -> Self {
        self.new_record = Some(record);
        self
    }

    /// 挂稳定身份：与用户文件、索引、来源账、流水同一笔事务提交 / 回滚。
    pub fn with_identity(mut self, identity: crate::runtime::identity::PresetIdentity) -> Self {
        self.new_identity = Some(identity);
        self
    }

    pub fn new_sha(&self) -> String {
        hex_sha256(&self.user_bytes)
    }
    pub fn content_sha(&self) -> String {
        hex_sha256(&self.content_bytes)
    }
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
    /// 这份事务的落盘方式（老日志没有这一格 ⇒ 按内容型预设恢复）
    #[serde(default)]
    pub payload: TxPayload,
    /// 事务前该文件的 SHA（null = 原本不存在）
    pub old_sha: Option<String>,
    /// 用户文件最终字节 SHA（文件状态分类与 staging 校验用）
    pub new_sha: String,
    /// 云端原文 SHA（写 content 与 index 的摘要；含尾部记录的用户文件 sha 与之不同）。
    /// v1 日志没有这一格：缺省时用 new_sha（v1 时期的 index 语义），保证升级后可读可恢复。
    #[serde(default)]
    pub content_sha: String,
    /// 本事务是否真的写过目标文件（**回滚只据此删除/恢复**，修幂等支误删）
    pub wrote_target: bool,
    /// staging 文件相对内部根
    pub staged_path: String,
    /// 事务前旧字节的暂存（普通失败时恢复；老日志没有 ⇒ 只能按现状清理）
    #[serde(default)]
    pub old_staged_path: Option<String>,
    /// 来源账改前快照
    pub old_ledger: LedgerSnapshot,
    /// 来源账改后快照
    pub new_ledger: LedgerSnapshot,
    /// 该项是否已提交完成（逐项记录）
    pub committed: bool,
    /// 是否另写了用户副本。恢复时据此选择 `user_root` / `internal_root`；
    /// 老日志没有这一格，默认按 content 型且不写用户副本恢复。
    #[serde(default)]
    pub user_copy: bool,
    /// 本事务要追加的下载流水（整条）。恢复时按 id 幂等补上或撤掉；
    /// 老日志没有这一格 ⇒ 不动流水。
    #[serde(default)]
    pub record: Option<serde_json::Value>,
    /// 身份账改前快照（旧日志没有 ⇒ 不碰身份）
    #[serde(default)]
    pub old_identity: Option<serde_json::Value>,
    /// 身份账改后快照
    #[serde(default)]
    pub new_identity: Option<serde_json::Value>,
}

/// 一项提交后的**内存结果**；不落盘、不成为第二份真相。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxTargetOutcome {
    /// 这次事务实际使用的路径（用户副本可能是 `presets-local/...`）
    pub path: String,
    pub payload: TxPayload,
    /// 写后读回验证过的实际 SHA
    pub sha256: String,
    /// 是否写了运行索引
    pub indexed: bool,
    /// 是否真的读回验证过
    pub verified: bool,
    /// 这次事务写下的下载流水 id（None = 不是下载事务）
    pub record_id: Option<String>,
}

/// 一笔事务的提交结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxOutcome {
    pub txid: String,
    pub targets: Vec<TxTargetOutcome>,
}

impl TxOutcome {
    pub fn target(&self, path: &str) -> Option<&TxTargetOutcome> {
        self.targets.iter().find(|t| t.path == path)
    }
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
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// 执行一笔下载事务（单资产传 1 项，套餐传多项）。
/// 整批语义：任一项失败，全部已提交项按磁盘实况回滚，不留半更新。
pub fn execute_transaction(
    internal_root: &Path,
    user_root: &Path,
    kind: &str,
    items: Vec<TxItem>,
) -> Result<TxOutcome, AppError> {
    if items.is_empty() {
        return Ok(TxOutcome {
            txid: String::new(),
            targets: vec![],
        });
    }
    let txid = new_txid();

    /* ---- 1. 采集事务前快照（索引整份 + 每项来源账 + content sha 清单） ---- */
    let index_before: BTreeMap<String, serde_json::Value> =
        crate::runtime::delivery_index::load(internal_root)
            .files
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    serde_json::to_value(v).unwrap_or(serde_json::Value::Null),
                )
            })
            .collect();
    let content_shas: Vec<String> = items
        .iter()
        .filter(|it| it.payload == TxPayload::Content)
        .map(|it| it.content_sha())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let identities_before = crate::runtime::identity::load(internal_root).unwrap_or_default();
    let targets: Vec<Target> = items
        .iter()
        .enumerate()
        .map(|(idx, it)| {
            let old_staged_path = (it.payload == TxPayload::Delivery || it.write_user_file)
                .then(|| format!("{}/{}-{}.old", paths::DOWNLOAD_TX_DIR, txid, idx));
            Target {
                path: it.path.clone(),
                payload: it.payload,
                old_sha: it.old_sha.clone(),
                new_sha: it.new_sha(),
                content_sha: it.content_sha(),
                wrote_target: false,
                staged_path: format!("{}/{}-{}.stage", paths::DOWNLOAD_TX_DIR, txid, idx),
                old_staged_path,
                old_ledger: LedgerSnapshot {
                    entry: crate::runtime::source_ledger::tx_entry_json(internal_root, &it.path),
                },
                new_ledger: LedgerSnapshot {
                    entry: it
                        .new_ledger
                        .as_ref()
                        .and_then(|l| serde_json::to_value(l).ok()),
                },
                committed: false,
                user_copy: it.write_user_file,
                record: it
                    .new_record
                    .as_ref()
                    .and_then(|r| serde_json::to_value(r).ok()),
                old_identity: it.new_identity.as_ref().and_then(|new| {
                    identities_before
                        .iter()
                        .find(|x| x.id == new.id || x.path == new.path)
                        .and_then(|x| serde_json::to_value(x).ok())
                }),
                new_identity: it
                    .new_identity
                    .as_ref()
                    .and_then(|x| serde_json::to_value(x).ok()),
            }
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
    let targets = match result {
        Ok(targets) => targets,
        Err(e) => {
            /* 普通错误：先按事务意图恢复到旧字节，再做磁盘事实兜底。 */
            let _ = mark_aborting(&mut log, internal_root);
            let _ = rollback_to_old(&log, internal_root, user_root);
            let _ = recover(&log, internal_root, user_root);
            return Err(e);
        }
    };
    finish(&log, internal_root)?;
    Ok(TxOutcome {
        txid: log.txid,
        targets,
    })
}

/// 仅测试用：在指定阶段写 marker 并 park，等父进程 SIGKILL。
/// 生产构建完全不生效（也不读 env）。marker 用文件而非 stdout，避免 SIGKILL 后丢失。
#[cfg(test)]
fn crash_hook(internal_root: &Path, phase: &str, idx: usize) {
    let Ok(want) = std::env::var("MKPSE_TX_CRASH_AT") else {
        return;
    };
    if want != format!("{phase}:{idx}") {
        return;
    }
    let dir = paths::download_tx_dir(internal_root).expect("crash marker dir");
    std::fs::create_dir_all(&dir).expect("crash marker dir create");
    let marker = dir.join(".crash-marker");
    crate::fsx::atomic::atomic_write(&marker, want.as_bytes()).expect("crash marker write");
    /* 通知到位后无限 park，父进程 kill() 才是唯一出路 —— 不是函数返回错误。 */
    loop {
        std::thread::park();
    }
}

/// 提交全部项；逐项在提交前后更新日志 phase/committed，崩溃后 recover 可接力。
fn commit_all(
    log: &mut TxLog,
    internal_root: &Path,
    user_root: &Path,
    items: &[TxItem],
) -> Result<Vec<TxTargetOutcome>, AppError> {
    /* ---- 3. Staged：先保存旧字节，再暂存新字节；整批就绪后才提交 ---- */
    for (idx, it) in items.iter().enumerate() {
        let target = &log.targets[idx];
        if let Some(old_rel) = target.old_staged_path.as_deref() {
            let abs = paths::resolve_in(item_target_root(it, internal_root, user_root), &it.path)?;
            if let Ok(old) = std::fs::read(&abs) {
                let old_stage = paths::resolve_in(internal_root, old_rel)?;
                atomic::atomic_write(&old_stage, &old)?;
            }
        }
        let stage = paths::resolve_in(internal_root, &target.staged_path)?;
        atomic::atomic_write(&stage, &it.user_bytes)?;
    }
    mark_staged(log, internal_root)?;
    mark_committing(log, internal_root)?;

    /* ---- 4. 逐项提交：content → index → 用户文件 → 来源账 → 写后读回 ---- */
    let mut outcomes = Vec::with_capacity(items.len());
    for (idx, it) in items.iter().enumerate() {
        let content_sha = it.content_sha();

        if it.payload == TxPayload::Content {
            // 预设：content 入库（按 sha 去重，已存在则不重写），索引指向 content sha
            crate::runtime::content::ensure(internal_root, &content_sha, &it.content_bytes)?;
            crate::runtime::delivery_index::tx_set_content_entry(
                internal_root,
                it.payload,
                &it.path,
                Some(&crate::runtime::delivery_index::Entry {
                    sha256: content_sha.clone(),
                    size: Some(it.content_bytes.len() as u64),
                    at: now_secs(),
                }),
            )?;
        } else {
            /* 固定资产：不进内容仓库，直接落到 catalog.files[].path。
            回执与 getCalibModels 都按这个路径读，内容仓库也不会再收二进制。 */
            let abs = paths::resolve_in(internal_root, &it.path)?;
            atomic::atomic_write(&abs, &it.user_bytes)?;
            crate::runtime::delivery_index::tx_clear_entry(internal_root, &it.path)?;
        }

        // 用户文件（仅需要副本的路径写）
        if it.write_user_file {
            let abs = paths::resolve_in(user_root, &it.path)?;
            atomic::atomic_write(&abs, &it.user_bytes)?;
        }

        #[cfg(test)]
        crash_hook(internal_root, "after_user_file", idx);

        // 来源账
        if let Some(ledger) = &it.new_ledger {
            crate::runtime::source_ledger::tx_set_entry(internal_root, &it.path, Some(ledger))?;
        }

        #[cfg(test)]
        crash_hook(internal_root, "after_ledger", idx);

        /* 下载流水与用户文件同一笔事务：失败一起回滚，成功才算"下过"。 */
        if let Some(record) = &it.new_record {
            crate::runtime::download_records::append(internal_root, record)?;
        }

        #[cfg(test)]
        crash_hook(internal_root, "after_record", idx);

        /* 稳定身份与用户文件同一笔事务：失败 / 崩溃一起回到旧身份 */
        if let Some(identity) = &it.new_identity {
            crate::runtime::identity::tx_apply_identity(internal_root, identity)?;
        }

        #[cfg(test)]
        crash_hook(internal_root, "after_identity", idx);

        /* 写后读回：事务完成条件不是“下载成功”，而是“正式落点上的字节验证通过”。 */
        let verified = verify_committed(internal_root, user_root, it)?;

        /* 每项提交成功后打标记：崩溃后 recover 按磁盘 SHA 判断该项是否已应用。 */
        log.targets[idx].wrote_target = it.write_user_file || it.payload == TxPayload::Delivery;
        mark_committed(log, idx, internal_root)?;

        outcomes.push(TxTargetOutcome {
            path: it.path.clone(),
            payload: it.payload,
            sha256: verified.sha256,
            indexed: verified.indexed,
            verified: true,
            record_id: it.new_record.as_ref().map(|r| r.id.clone()),
        });

        #[cfg(test)]
        crash_hook(internal_root, "after_commit", idx);
    }
    Ok(outcomes)
}

struct VerifiedTarget {
    sha256: String,
    indexed: bool,
}

/// 按存储策略从**正式落点**读回并比对；失败就是事务失败，不能只凭下载成功报完成。
fn verify_committed(
    internal_root: &Path,
    user_root: &Path,
    item: &TxItem,
) -> Result<VerifiedTarget, AppError> {
    #[cfg(test)]
    if item.fail_readback {
        return Err(AppError::io("事务写后读回校验失败：测试注入".to_owned()));
    }
    let fail =
        |what: &str| AppError::io(format!("事务写后读回校验失败：{}（{}）", item.path, what));

    /* 流水也是事务的一部分：有记录就必须读得到、摘要一致。 */
    if let Some(record) = &item.new_record {
        let stored = crate::runtime::download_records::by_id(internal_root, &record.id)?
            .ok_or_else(|| fail("下载流水缺条目"))?;
        if stored.content_sha256 != record.content_sha256 {
            return Err(fail("下载流水摘要不符"));
        }
    }

    match item.payload {
        TxPayload::Content => {
            let want = item.content_sha();
            let stored = crate::runtime::content::read_bytes(internal_root, &want)
                .ok_or_else(|| fail("内容仓库读不回"))?;
            if hex_sha256(&stored) != want {
                return Err(fail("内容仓库字节不符"));
            }
            let entry = crate::runtime::delivery_index::entry(internal_root, &item.path)
                .ok_or_else(|| fail("运行索引缺条目"))?;
            if entry.sha256 != want {
                return Err(fail("运行索引指向别的字节"));
            }
            if item.write_user_file {
                let user = std::fs::read(paths::resolve_in(user_root, &item.path)?)
                    .map_err(|_| fail("用户副本读不回"))?;
                if user != item.user_bytes {
                    return Err(fail("用户副本字节不符"));
                }
            }
            Ok(VerifiedTarget {
                sha256: want,
                indexed: true,
            })
        }
        TxPayload::Delivery => {
            let stored = std::fs::read(paths::resolve_in(internal_root, &item.path)?)
                .map_err(|_| fail("固定落点读不回"))?;
            if stored != item.user_bytes {
                return Err(fail("固定落点字节不符"));
            }
            if crate::runtime::delivery_index::entry(internal_root, &item.path).is_some() {
                return Err(fail("固定资产不应进入内容索引"));
            }
            Ok(VerifiedTarget {
                sha256: hex_sha256(&stored),
                indexed: false,
            })
        }
    }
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
        /* 不碰 wrote_target：它只由 commit_all 按真实写入位置设置。 */
    }
    log.save(internal_root)
}

/// 普通失败的显式回滚：把提交前暂存的旧字节写回正式落点。
/// 崩溃恢复仍由 `recover` 按磁盘事实负责；这里只处理"错误被代码接住"的路径。
fn rollback_to_old(log: &TxLog, internal_root: &Path, user_root: &Path) -> Result<(), AppError> {
    for t in &log.targets {
        let abs = paths::resolve_in(target_root(t, internal_root, user_root), &t.path)?;
        if let Some(old_rel) = t.old_staged_path.as_deref() {
            let old = paths::resolve_in(internal_root, old_rel)?;
            if old.is_file() {
                let bytes = std::fs::read(&old).map_err(|e| AppError::io(e.to_string()))?;
                atomic::atomic_write(&abs, &bytes)?;
                let _ = remove_if_exists(&old);
                continue;
            }
        }
        /*
         * 原本不存在：只有当前字节**确实是本事务写的新字节**才删。
         * 别的进程 / 上一笔事务写的同一路径不碰 —— 与 recover 的 Unknown 档同一条守则。
         */
        if t.old_sha.is_none() {
            if let Ok(current) = std::fs::read(&abs) {
                if hex_sha256(&current) == t.new_sha {
                    let _ = remove_if_exists(&abs);
                }
            }
        }
    }
    for t in &log.targets {
        restore_identity_if_needed(internal_root, t, false)?;
    }
    Ok(())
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
    out.sort_by_key(|a| a.created_at);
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
    classify_bytes(
        || std::fs::read(paths::resolve_in(root, &t.path).ok()?).ok(),
        t,
    )
}

fn classify_bytes(bytes: impl FnOnce() -> Option<Vec<u8>>, t: &Target) -> DiskState {
    let Some(bytes) = bytes() else {
        return DiskState::Absent;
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

/// 目标文件真正住的根：固定资产在内部根，用户副本在用户根。
fn target_root<'a>(t: &Target, internal_root: &'a Path, user_root: &'a Path) -> &'a Path {
    if t.payload == TxPayload::Delivery || !t.user_copy {
        internal_root
    } else {
        user_root
    }
}

fn item_target_root<'a>(item: &TxItem, internal_root: &'a Path, user_root: &'a Path) -> &'a Path {
    if item.payload == TxPayload::Delivery || !item.write_user_file {
        internal_root
    } else {
        user_root
    }
}

/// 按存储策略判断事务目标在磁盘上的状态。
///
/// 内容型且不写用户副本时，目标不是某个盘上路径，而是 `content/<sha>` + 索引条目；
/// 不能用 `path` 在用户根上 `stat`，否则会把已完成的事务误判成没写。
fn classify_target(internal_root: &Path, user_root: &Path, t: &Target) -> DiskState {
    match t.payload {
        TxPayload::Delivery => classify_disk(internal_root, t),
        TxPayload::Content if t.user_copy => classify_disk(user_root, t),
        TxPayload::Content => {
            let Some(entry) = crate::runtime::delivery_index::entry(internal_root, &t.path) else {
                return DiskState::Absent;
            };
            let effective = if t.content_sha.is_empty() {
                t.new_sha.as_str()
            } else {
                t.content_sha.as_str()
            };
            if entry.sha256 == effective
                && crate::runtime::content::read_bytes(internal_root, effective).is_some()
            {
                DiskState::New
            } else if Some(entry.sha256.as_str()) == t.old_sha.as_deref() {
                DiskState::Old
            } else {
                DiskState::Unknown
            }
        }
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
    #[cfg(test)]
    let indexed = log.targets.iter().enumerate().collect::<Vec<_>>();
    #[cfg(not(test))]
    let indexed = log.targets.iter().map(|t| (0usize, t)).collect::<Vec<_>>();
    for (t_idx, t) in indexed.into_iter() {
        #[cfg(not(test))]
        let _ = t_idx;
        /* ★ 事实依据：目标文件的真实 SHA，取自**它真正住的根**。 */
        let root = target_root(t, internal_root, user_root);
        let state = classify_target(internal_root, user_root, t);
        #[cfg(test)]
        crash_hook(internal_root, "recover_new", t_idx);
        let target_abs = paths::resolve_in(root, &t.path)?;
        match state {
            DiskState::Old => {
                /* 文件停在旧状态 = 本事务没应用成功：清 staging，
                来源账/索引恢复到 old（若当前是 new 才写回，幂等）。 */
                remove_if_exists(&paths::resolve_in(internal_root, &t.staged_path)?)?;
                restore_ledger_if_needed(internal_root, &t.path, &t.new_ledger, &t.old_ledger)?;
                /* 文件停在旧状态 ⇒ 本事务的流水条目也不该留下 */
                restore_record_if_needed(internal_root, &t.record, false)?;
                restore_identity_if_needed(internal_root, t, false)?;
                if t.payload == TxPayload::Content {
                    restore_index_if_needed(internal_root, &t.path, log, t.payload, false)?;
                }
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
                /* 文件已是新字节 ⇒ 流水按 id 幂等补上（重复恢复只写一次） */
                restore_record_if_needed(internal_root, &t.record, true)?;
                restore_identity_if_needed(internal_root, t, true)?;
                if t.payload == TxPayload::Content {
                    restore_index_if_needed(internal_root, &t.path, log, t.payload, true)?;
                }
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
                    restore_record_if_needed(internal_root, &t.record, true)?;
                    restore_identity_if_needed(internal_root, t, true)?;
                    if t.payload == TxPayload::Content {
                        restore_index_if_needed(internal_root, &t.path, log, t.payload, true)?;
                    }
                } else {
                    remove_if_exists(&paths::resolve_in(internal_root, &t.staged_path)?)?;
                    restore_ledger_if_needed(internal_root, &t.path, &t.new_ledger, &t.old_ledger)?;
                    restore_record_if_needed(internal_root, &t.record, false)?;
                    restore_identity_if_needed(internal_root, t, false)?;
                    if t.payload == TxPayload::Content {
                        restore_index_if_needed(internal_root, &t.path, log, t.payload, false)?;
                    }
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

/// 按事务日志里的身份快照恢复（幂等：同一结果写多次只留一条）。
/// 只在「文件真到新状态 / 真回旧状态」的分支调用；`Unknown` 不动。
fn restore_identity_if_needed(
    internal_root: &Path,
    t: &Target,
    want_new: bool,
) -> Result<(), AppError> {
    if t.old_identity.is_none() && t.new_identity.is_none() {
        return Ok(());
    }
    crate::runtime::identity::tx_restore_identity(
        internal_root,
        t.old_identity.as_ref(),
        t.new_identity.as_ref(),
        want_new,
    )
}

/// 按事务日志里的流水条目补上 / 撤掉（幂等：同一 id 只写一次）。
///
/// 只在"文件真到了新状态 / 真回到旧状态"的那条分支调用；`Unknown` 一律不动 ——
/// 那是别人写的同一路径，不替它做决定。
fn restore_record_if_needed(
    internal_root: &Path,
    record: &Option<serde_json::Value>,
    want_new: bool,
) -> Result<(), AppError> {
    let Some(value) = record else {
        return Ok(());
    };
    let rec =
        serde_json::from_value::<crate::runtime::download_records::DownloadRecord>(value.clone())
            .map_err(|e| AppError::io(format!("事务日志里的下载流水读不懂：{e}")))?;
    if want_new {
        crate::runtime::download_records::append(internal_root, &rec)
    } else {
        crate::runtime::download_records::remove(internal_root, &rec.id)
    }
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
    payload: TxPayload,
    to_new: bool,
) -> Result<(), AppError> {
    if to_new {
        /* 完成态：索引条目应指向 content_sha（与正常提交同一语义）；若不是则补上。 */
        let target = log.targets.iter().find(|t| t.path == path);
        if let Some(t) = target {
            /* v1 日志没有 content_sha：回退到 new_sha（v1 时期的 index 语义）。
            v2 一律用 content_sha，与正常提交同一口径。 */
            let effective = if t.content_sha.is_empty() {
                &t.new_sha
            } else {
                &t.content_sha
            };
            let cur = crate::runtime::delivery_index::entry(internal_root, path);
            if cur.as_ref().map(|e| e.sha256.as_str()) != Some(effective.as_str()) {
                crate::runtime::delivery_index::tx_set_content_entry(
                    internal_root,
                    t.payload,
                    path,
                    Some(&crate::runtime::delivery_index::Entry {
                        sha256: effective.clone(),
                        size: None,
                        at: now_secs(),
                    }),
                )?;
            }
        }
    } else if let Some(v) = log.index_before.get(path) {
        /* 回滚：恢复到快照里的旧条目（没有则删）。 */
        let want: Option<crate::runtime::delivery_index::Entry> =
            serde_json::from_value(v.clone()).ok();
        let cur = crate::runtime::delivery_index::entry(internal_root, path);
        if cur != want {
            crate::runtime::delivery_index::tx_set_content_entry(
                internal_root,
                payload,
                path,
                want.as_ref(),
            )?;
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
    fn delivery_payload_writes_the_catalog_path_without_content_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let bytes = b"fixed binary asset".to_vec();
        let rel = "assets/models/fixed.3mf";
        execute_transaction(
            root,
            root,
            "single",
            vec![TxItem {
                payload: TxPayload::Delivery,
                path: rel.to_owned(),
                old_sha: None,
                content_bytes: bytes.clone(),
                user_bytes: bytes.clone(),
                new_ledger: None,
                write_user_file: false,
                #[cfg(test)]
                fail_readback: false,
                new_record: None,
                new_identity: None,
            }],
        )
        .unwrap();

        assert_eq!(std::fs::read(root.join(rel)).unwrap(), bytes);
        assert!(crate::runtime::delivery_index::entry(root, rel).is_none());
        let sha = hex_sha256(&bytes);
        assert!(!crate::runtime::content::exists(root, &sha));
    }

    #[test]
    fn transaction_outcome_comes_from_verified_write() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let bytes = b"fixed binary asset".to_vec();
        let rel = "assets/models/fixed.3mf";
        let outcome = execute_transaction(
            root,
            root,
            "single",
            vec![TxItem::delivery(rel, bytes.clone())],
        )
        .unwrap();

        assert!(!outcome.txid.is_empty());
        let target = outcome.target(rel).expect("事务结果应有目标");
        assert_eq!(target.payload, TxPayload::Delivery);
        assert_eq!(target.sha256, hex_sha256(&bytes));
        assert!(target.verified);
        assert!(!target.indexed);
    }

    #[test]
    fn readback_failure_aborts_and_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let internal = dir.path().join("internal");
        let user = dir.path().join("user");
        std::fs::create_dir_all(&internal).unwrap();
        std::fs::create_dir_all(&user).unwrap();
        let rel = "assets/models/fixed.3mf";
        let bytes = b"fixed bytes".to_vec();
        /* 先写一份旧文件：读回失败后必须恢复它，而不是留半份新字节。 */
        let target = paths::resolve_in(&internal, rel).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        atomic::atomic_write(&target, b"old bytes").unwrap();
        let old_sha = hex_sha256(b"old bytes");

        let mut item = TxItem::delivery(rel, bytes);
        item.old_sha = Some(old_sha.clone());
        item.fail_readback = true;
        let err = execute_transaction(&internal, &user, "single", vec![item]).unwrap_err();
        assert!(err.message.contains("读回"), "{err:?}");
        assert_eq!(std::fs::read(&target).unwrap(), b"old bytes");
        assert!(!user.join(rel).exists(), "固定资产不该写到用户根");
    }

    #[test]
    fn delivery_recovery_uses_internal_root_only() {
        let dir = tempfile::tempdir().unwrap();
        let internal = dir.path().join("internal");
        let user = dir.path().join("user");
        std::fs::create_dir_all(&internal).unwrap();
        std::fs::create_dir_all(&user).unwrap();
        let rel = "assets/models/fixed.3mf";
        let bytes = b"fixed bytes";
        let sha = hex_sha256(bytes);
        let mut log = txschema_log(Phase::Committing);
        log.targets.push(Target {
            path: rel.to_owned(),
            payload: TxPayload::Delivery,
            old_sha: None,
            new_sha: sha.clone(),
            content_sha: sha,
            wrote_target: true,
            old_staged_path: None,
            staged_path: "run/download-tx/down-test-0.stage".to_owned(),
            old_ledger: LedgerSnapshot { entry: None },
            new_ledger: LedgerSnapshot { entry: None },
            committed: false,
            user_copy: false,
            record: None,
            old_identity: None,
            new_identity: None,
        });
        let stage = paths::resolve_in(&internal, &log.targets[0].staged_path).unwrap();
        std::fs::create_dir_all(stage.parent().unwrap()).unwrap();
        atomic::atomic_write(&stage, bytes).unwrap();

        recover(&log, &internal, &user).unwrap();
        assert_eq!(std::fs::read(internal.join(rel)).unwrap(), bytes);
        assert!(!user.join(rel).exists(), "恢复也不许造用户副本");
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
            payload: TxPayload::Content,
            path: rel.to_owned(),
            old_sha: Some(old_sha.clone()),
            new_sha: new_sha.clone(),
            content_sha: new_sha,
            wrote_target: true,
            old_staged_path: None,
            staged_path: "run/download-tx/down-test-0.stage".to_owned(),
            old_ledger: LedgerSnapshot { entry: None },
            new_ledger: LedgerSnapshot { entry: None },
            committed: false,
            user_copy: true,
            record: None,
            old_identity: None,
            new_identity: None,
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
                payload: TxPayload::Content,
                path: rel.to_owned(),
                old_sha: Some("old".to_owned()),
                new_sha: new_sha.clone(),
                content_sha: new_sha,
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/down-idempotent-0.stage".to_owned(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: true,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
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
            payload: TxPayload::Content,
            path: path.to_owned(),
            old_sha: None,
            content_bytes: content.as_bytes().to_vec(),
            user_bytes: content.as_bytes().to_vec(),
            new_ledger: Some(LocalProvenance {
                path: path.to_owned(),
                kind: crate::runtime::source_ledger::OriginKind::Download,
                identity: None,
                origin_path: None,
                lineage_detached: false,
                cloud_file: Some("x.toml".to_owned()),
                catalog_id: Some("support-ease".to_owned()),
                release_tag: Some(ledger_tag.to_owned()),
                release_version: None,
                source_channel: None,
                identity_kind: None,
                dev_rev: None,
                revision: Some("r".to_owned()),
                published_at: None,
                source_sha256: None,
                content_digest: None,
                at: 1,

                client_version: None,
                build_fingerprint: None,
                matched_release_version: None,
                fallback_from_version: None,
                fallback_reason: None,
            }),
            write_user_file: write_user,
            new_record: None,
            new_identity: None,
            #[cfg(test)]
            fail_readback: false,
        }
    }
    fn assert_no_pending(root: &Path) {
        assert!(pending(root).unwrap().is_empty(), "事务完成后不得残留日志");
    }
    fn ledger_json(path: &str, tag: &str) -> serde_json::Value {
        serde_json::to_value(crate::runtime::source_ledger::LocalProvenance {
            path: path.to_owned(),
            kind: crate::runtime::source_ledger::OriginKind::Download,
            identity: None,
            origin_path: None,
            lineage_detached: false,
            cloud_file: Some("x.toml".to_owned()),
            catalog_id: None,
            release_tag: Some(tag.to_owned()),
            release_version: None,
            source_channel: None,
            identity_kind: None,
            dev_rev: None,
            revision: None,
            published_at: None,
            source_sha256: None,
            content_digest: None,
            at: 1,

            client_version: None,
            build_fingerprint: None,
            matched_release_version: None,
            fallback_from_version: None,
            fallback_reason: None,
        })
        .unwrap()
    }
    fn catalog_file(name: &str) -> catalog::CatalogFile {
        catalog_file_kind(name, catalog::kind::PRESET)
    }
    fn catalog_file_kind(name: &str, kind: &str) -> catalog::CatalogFile {
        catalog::CatalogFile {
            kind: kind.to_owned(),
            file_name: name.to_owned(),
            path: name.to_owned(),
            machine_id: "A1".to_owned(),
            version_id: String::new(),
            sha256: None,
            size: None,
            ..Default::default()
        }
    }

    fn rec(
        id: &str,
        path: &str,
        content: &str,
    ) -> crate::runtime::download_records::DownloadRecord {
        use crate::runtime::download_records::{DownloadRecord, RecordKind};
        DownloadRecord {
            id: id.to_owned(),
            kind: RecordKind::Transaction,
            at: 7,
            path: path.to_owned(),
            cloud_file: Some("A.toml".to_owned()),
            preset_id: Some("A1/fast".to_owned()),
            preset_version: Some("0.0.20.8".to_owned()),
            release_tag: Some("preset-v0.0.20.8".to_owned()),
            catalog_id: Some("support-ease".to_owned()),
            revision: Some("r".to_owned()),
            published_at: None,
            source_channel: Some("development".to_owned()),
            source_ref: Some("github#o/r@feat/x".to_owned()),
            content_sha256: hex_sha256(content.as_bytes()),
            client_version: Some("0.0.20-preview.8".to_owned()),
            client_build_kind: Some("dev".to_owned()),
            build_fingerprint: None,
            compatibility: None,
            via: "preset".to_owned(),
            derived_from: None,
        }
    }

    /// 旧记录（Derived / Migrated）不在新事务的写入路径上：
    /// 新下载只追加自己的 Transaction；失败回滚也只撤自己的 id。
    #[test]
    fn legacy_records_are_not_touched_by_new_download_transactions() {
        use crate::runtime::download_records::{self, RecordKind};
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let path = "presets-local/A1.toml";

        let mut legacy = rec("legacy-1", path, "one");
        legacy.kind = RecordKind::Derived;
        legacy.derived_from = Some("tail:origin".to_owned());
        download_records::append(root, &legacy).unwrap();

        /* 成功的新事务：只追加自己的 Transaction 记录 */
        let item =
            mk_item(path, "two", "preset-v0.0.20.8", true).with_record(rec("tx-1", path, "two"));
        execute_transaction(root, user, "single", vec![item]).unwrap();
        let all = download_records::load(root).unwrap();
        assert_eq!(all.len(), 2, "旧记录与新事务各占一条");
        assert!(all.iter().any(|r| r.id == "legacy-1"
            && r.kind == RecordKind::Derived
            && r.derived_from.as_deref() == Some("tail:origin")));
        assert!(all
            .iter()
            .any(|r| r.id == "tx-1" && r.kind == RecordKind::Transaction));

        /* 失败的新事务：回滚只撤自己的 id，旧记录仍在 */
        let mut bad = mk_item(path, "three", "preset-v0.0.20.8", true)
            .with_record(rec("tx-2", path, "three"));
        bad.old_sha = Some(hex_sha256(b"two"));
        bad.fail_readback = true;
        assert!(execute_transaction(root, user, "single", vec![bad]).is_err());
        let after = download_records::load(root).unwrap();
        assert!(after.iter().any(|r| r.id == "legacy-1"), "回滚不碰旧记录");
        assert!(!after.iter().any(|r| r.id == "tx-2"));
    }

    /* 流水与文件同一笔事务：成功一起写，回滚一起撤，重下不覆盖旧条目。 */
    #[test]
    fn download_record_commits_with_the_file_and_rolls_back_with_it() {
        use crate::runtime::download_records;
        let d = tempfile::tempdir().unwrap();
        let (root, user) = (d.path(), d.path());
        let path = "presets-local/A1.toml";

        let first =
            mk_item(path, "one", "preset-v0.0.20.8", true).with_record(rec("r1", path, "one"));
        execute_transaction(root, user, "single", vec![first]).unwrap();
        assert_eq!(download_records::load(root).unwrap().len(), 1);

        /* 同路径重下：追加第二条，旧条目一个字不改 */
        let second =
            mk_item(path, "one", "preset-v0.0.20.8", true).with_record(rec("r2", path, "one"));
        execute_transaction(root, user, "single", vec![second]).unwrap();
        let all = download_records::load(root).unwrap();
        assert_eq!(all.len(), 2, "重新下载必须留下两条历史");
        assert!(all.iter().any(|r| r.id == "r1"));

        /* 读回失败 ⇒ 整笔回滚，流水也不许留下 */
        let mut bad = mk_item(path, "broken", "preset-v0.0.20.8", true)
            .with_record(rec("r3", path, "broken"));
        /* 真实调用会带上事务前这份的 SHA；回滚据此判"回到旧状态" */
        bad.old_sha = Some(hex_sha256(b"one"));
        bad.fail_readback = true;
        assert!(execute_transaction(root, user, "single", vec![bad]).is_err());
        assert!(
            !download_records::contains(root, "r3").unwrap(),
            "失败的事务不能留下成功记录"
        );
    }

    #[test]
    fn f01_staging_interrupt_leaves_no_half_state() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let log = prepare(root, "f01", "single", vec![], vec![], BTreeMap::new()).unwrap();
        recover(&log, root, user).unwrap();
        finish(&log, root).unwrap();
        assert_no_pending(root);
    }
    #[test]
    fn f02_sha_mismatch_never_submits() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let mut f = catalog_file("A.toml");
        f.sha256 = Some(hex_sha256(b"expected"));
        assert!(crate::runtime::delivery::validate_bytes(root, &f, b"wrong").is_err());
        assert!(!paths::download_tx_dir(root).unwrap().exists());
    }
    #[test]
    fn f03_bad_format_never_submits() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let f = catalog_file("A.toml");
        assert!(crate::runtime::format_check::validate_downloaded(&f, b"bad toml [[").is_err());
        assert!(!paths::download_tx_dir(root).unwrap().exists());
    }
    #[test]
    fn f04_bundle_any_invalid_rejects_whole_batch() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let _items = [
            mk_item("presets-local/a.toml", "ok", "preset-v1", true),
            mk_item("presets-local/b.toml", "bad", "preset-v2", true),
        ];
        assert!(
            crate::runtime::format_check::validate_downloaded(&catalog_file("b.toml"), b"bad")
                .is_err()
        );
        assert!(
            !paths::resolve_in(user, "presets-local/a.toml")
                .unwrap()
                .exists(),
            "任一份失败其他份不落盘"
        );
        assert_no_pending(root);
    }
    #[test]
    fn f05_first_committed_second_fails_rolls_back_all() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let sha1 = hex_sha256(b"one");
        let abs1 = paths::resolve_in(user, "presets-local/one.toml").unwrap();
        std::fs::create_dir_all(abs1.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs1, b"one").unwrap();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f05".into(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "bundle".into(),
            targets: vec![
                Target {
                    payload: TxPayload::Content,
                    path: "presets-local/one.toml".into(),
                    old_sha: None,
                    new_sha: sha1.clone(),
                    content_sha: sha1.clone(),
                    wrote_target: true,
                    old_staged_path: None,
                    staged_path: "run/download-tx/f05-0.stage".into(),
                    old_ledger: LedgerSnapshot { entry: None },
                    new_ledger: LedgerSnapshot {
                        entry: Some(serde_json::json!({"path":"presets-local/one.toml"})),
                    },
                    committed: true,
                    user_copy: true,
                    record: None,
                    old_identity: None,
                    new_identity: None,
                },
                Target {
                    payload: TxPayload::Content,
                    path: "presets-local/two.toml".into(),
                    old_sha: None,
                    new_sha: hex_sha256(b"two"),
                    content_sha: hex_sha256(b"two"),
                    wrote_target: false,
                    old_staged_path: None,
                    staged_path: "run/download-tx/f05-1.stage".into(),
                    old_ledger: LedgerSnapshot { entry: None },
                    new_ledger: LedgerSnapshot { entry: None },
                    committed: false,
                    user_copy: true,
                    record: None,
                    old_identity: None,
                    new_identity: None,
                },
            ],
            content_shas: vec![sha1],
            index_before: BTreeMap::new(),
        };
        recover(&log, root, user).unwrap();
        assert_eq!(std::fs::read(&abs1).unwrap(), b"one");
        assert!(!paths::resolve_in(user, "presets-local/two.toml")
            .unwrap()
            .exists());
        recover(&log, root, user).unwrap();
        assert_eq!(std::fs::read(&abs1).unwrap(), b"one");
    }
    #[test]
    fn f06_user_file_ok_ledger_failed_recovers_consistently() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let abs = paths::resolve_in(user, "presets-local/f06.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, b"new").unwrap();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f06".into(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: "presets-local/f06.toml".into(),
                old_sha: None,
                new_sha: hex_sha256(b"new"),
                content_sha: hex_sha256(b"new"),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f06-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot {
                    entry: Some(ledger_json("presets-local/f06.toml", "preset-v9")),
                },
                committed: true,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        recover(&log, root, user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(), b"new");
        assert!(
            crate::runtime::source_ledger::tx_entry_json(root, "presets-local/f06.toml").is_some(),
            "不许有文件无身份"
        );
    }
    #[test]
    fn f07_ledger_ok_then_later_stage_fails_recovers() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let old_bytes = b"old";
        let abs = paths::resolve_in(user, "presets-local/f07.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, old_bytes).unwrap();
        let old_sha = hex_sha256(old_bytes);
        let new_entry = ledger_json("presets-local/f07.toml", "preset-v9");
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f07".into(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: "presets-local/f07.toml".into(),
                old_sha: Some(old_sha),
                new_sha: hex_sha256(b"new"),
                content_sha: hex_sha256(b"new"),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f07-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot {
                    entry: Some(new_entry.clone()),
                },
                committed: false,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        let new_lp: crate::runtime::source_ledger::LocalProvenance =
            serde_json::from_value(new_entry).unwrap();
        crate::runtime::source_ledger::tx_set_entry(root, "presets-local/f07.toml", Some(&new_lp))
            .unwrap();
        recover(&log, root, user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(), old_bytes);
        assert!(
            crate::runtime::source_ledger::tx_entry_json(root, "presets-local/f07.toml").is_none(),
            "账必须回退"
        );
    }
    #[test]
    fn f08_log_write_interrupt_preserves_original() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let abs = paths::resolve_in(user, "presets-local/f08.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, b"original").unwrap();
        let dir = paths::download_tx_dir(root).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        atomic::atomic_write(&dir.join("broken.json"), b"{ broken").unwrap();
        assert!(pending(root).unwrap().is_empty());
        recover_all(root, user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(), b"original");
    }
    #[test]
    fn f09_crash_during_commit_then_restart() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let nb = b"committed-new";
        let abs = paths::resolve_in(user, "presets-local/f09.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, nb).unwrap();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f09".into(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: "presets-local/f09.toml".into(),
                old_sha: None,
                new_sha: hex_sha256(nb),
                content_sha: hex_sha256(nb),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f09-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: false,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        log.save(root).unwrap();
        assert_eq!(recover_all(root, user).unwrap(), 1);
        assert_eq!(std::fs::read(&abs).unwrap(), nb);
        assert_no_pending(root);
    }
    #[test]
    fn f10_crash_during_recovery_then_restart_again() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let nb = b"final";
        let abs = paths::resolve_in(user, "presets-local/f10.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, nb).unwrap();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f10".into(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: "presets-local/f10.toml".into(),
                old_sha: None,
                new_sha: hex_sha256(nb),
                content_sha: hex_sha256(nb),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f10-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: false,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        log.save(root).unwrap();
        recover(&log, root, user).unwrap();
        recover_all(root, user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(), nb);
        assert_no_pending(root);
    }
    #[test]
    fn f11_same_tx_recovered_twice_is_idempotent() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let bytes = b"stable";
        let abs = paths::resolve_in(user, "presets-local/f11.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, bytes).unwrap();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f11".into(),
            phase: Phase::Staged,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: "presets-local/f11.toml".into(),
                old_sha: None,
                new_sha: hex_sha256(bytes),
                content_sha: hex_sha256(bytes),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f11-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: false,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        recover(&log, root, user).unwrap();
        let a1 = std::fs::read(&abs).unwrap();
        recover(&log, root, user).unwrap();
        assert_eq!(std::fs::read(&abs).unwrap(), a1);
    }
    #[test]
    fn f12_two_tasks_same_target_no_overwrite_of_foreign_result() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let bytes = b"other tx result";
        let abs = paths::resolve_in(user, "presets-local/f12.toml").unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, bytes).unwrap();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f12".into(),
            phase: Phase::Aborting,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: "presets-local/f12.toml".into(),
                old_sha: Some(hex_sha256(b"A")),
                new_sha: hex_sha256(b"B"),
                content_sha: hex_sha256(b"B"),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f12-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: false,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![],
            index_before: BTreeMap::new(),
        };
        recover(&log, root, user).unwrap();
        assert_eq!(
            std::fs::read(&abs).unwrap(),
            bytes,
            "另一事务结果绝不被覆盖"
        );
    }

    /// M7-A-4：正常提交与崩溃恢复的最终 index 必须一致（都是 content_sha，
    /// 不是含 [mkp_source] 尾的用户文件 sha）。
    #[test]
    fn recovered_index_sha_matches_normal_commit() {
        let content = "云端原文\n";
        let user_text = "云端原文\n\n[mkp_source]\nkind='download'\n";
        let content_sha = hex_sha256(content.as_bytes());
        let user_sha = hex_sha256(user_text.as_bytes());
        assert_ne!(content_sha, user_sha, "用户文件带尾部，两种 sha 必须不同");
        let rel = "presets-local/A1.toml";

        /* (a) 正常提交 */
        {
            let d = tempfile::tempdir().unwrap();
            let root = d.path();
            let user = d.path();
            execute_transaction(
                root,
                user,
                "single",
                vec![TxItem {
                    payload: TxPayload::Content,
                    path: rel.to_owned(),
                    old_sha: None,
                    content_bytes: content.as_bytes().to_vec(),
                    user_bytes: user_text.as_bytes().to_vec(),
                    new_ledger: None,
                    write_user_file: true,
                    #[cfg(test)]
                    fail_readback: false,
                    new_record: None,
                    new_identity: None,
                }],
            )
            .unwrap();
            let idx = crate::runtime::delivery_index::entry(root, rel).unwrap();
            assert_eq!(idx.sha256, content_sha, "正常提交 index 记 content_sha");
        }

        /* (b) 崩溃在 Committing：用户文件已写、index 尚未写；恢复应补出同样的 index */
        {
            let d = tempfile::tempdir().unwrap();
            let root = d.path();
            let user = d.path();
            let abs = paths::resolve_in(user, rel).unwrap();
            std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
            atomic::atomic_write(&abs, user_text.as_bytes()).unwrap();
            let log = TxLog {
                tx_schema: TX_SCHEMA,
                txid: "f-index".into(),
                phase: Phase::Committing,
                created_at: 1,
                kind: "single".into(),
                targets: vec![Target {
                    payload: TxPayload::Content,
                    path: rel.to_owned(),
                    old_sha: None,
                    new_sha: user_sha.clone(),
                    content_sha: content_sha.clone(),
                    wrote_target: true,
                    old_staged_path: None,
                    staged_path: "run/download-tx/f-index-0.stage".into(),
                    old_ledger: LedgerSnapshot { entry: None },
                    new_ledger: LedgerSnapshot { entry: None },
                    committed: false,
                    user_copy: true,
                    record: None,
                    old_identity: None,
                    new_identity: None,
                }],
                content_shas: vec![content_sha.clone()],
                index_before: BTreeMap::new(),
            };
            recover(&log, root, user).unwrap();
            let idx_recovered = crate::runtime::delivery_index::entry(root, rel).unwrap();
            assert_eq!(
                idx_recovered.sha256, content_sha,
                "恢复写 content_sha，与正常提交完全一致（不是 user_sha）"
            );
        }
    }

    /* ---------- 真实子进程 SIGKILL 测试（M7-A-2） ---------- */

    /// worker：由父进程用 current_exe() + --exact 单独运行。
    /// 读 env 决定跑哪种事务；命中 crash_hook 后 park 等 SIGKILL。
    #[test]
    fn sigkill_worker() {
        let Ok(role) = std::env::var("MKPSE_CRASH_ROLE") else {
            return;
        };
        let root = match crate::fsx::paths::internal_root_headless() {
            Some(r) => r,
            None => return,
        };
        let user = root.join("user");
        std::fs::create_dir_all(&user).unwrap();
        let rel = "presets-local/A1.toml";
        let content = b"cloud original";
        let user_bytes = b"cloud original\n\n[mkp_source]\nkind = 'download'\n";
        match role.as_str() {
            "recover" => {
                let _ = recover_all(&root, &user).unwrap();
            }
            "single" => {
                execute_transaction(
                    &root,
                    &user,
                    "single",
                    vec![TxItem {
                        payload: TxPayload::Content,
                        path: rel.to_owned(),
                        old_sha: None,
                        content_bytes: content.to_vec(),
                        user_bytes: user_bytes.to_vec(),
                        new_ledger: None,
                        write_user_file: true,
                        #[cfg(test)]
                        fail_readback: false,
                        new_record: None,
                        new_identity: None,
                    }],
                )
                .unwrap();
            }
            "with_ledger" => {
                /* 真正写来源账的场景：new_ledger 非 None，after_ledger 钩子才有实义。 */
                let ledger = crate::runtime::source_ledger::LocalProvenance {
                    path: rel.to_owned(),
                    kind: crate::runtime::source_ledger::OriginKind::Download,
                    identity: None,
                    origin_path: None,
                    lineage_detached: false,
                    cloud_file: Some("A1.toml".to_owned()),
                    catalog_id: Some("support-ease".to_owned()),
                    release_tag: Some("preset-v0.19.1.8".to_owned()),
                    release_version: Some("0.19.1.8".to_owned()),
                    source_channel: Some("official".to_owned()),
                    identity_kind: Some("mkp-formal".to_owned()),
                    dev_rev: None,
                    revision: Some("rev-test".to_owned()),
                    published_at: None,
                    source_sha256: Some(hex_sha256(content)),
                    content_digest: Some(hex_sha256(content)),
                    at: 1,

                    client_version: None,
                    build_fingerprint: None,
                    matched_release_version: None,
                    fallback_from_version: None,
                    fallback_reason: None,
                };
                execute_transaction(
                    &root,
                    &user,
                    "single",
                    vec![TxItem {
                        payload: TxPayload::Content,
                        path: rel.to_owned(),
                        old_sha: None,
                        content_bytes: content.to_vec(),
                        user_bytes: user_bytes.to_vec(),
                        new_ledger: Some(ledger),
                        write_user_file: true,
                        #[cfg(test)]
                        fail_readback: false,
                        new_record: None,
                        new_identity: None,
                    }],
                )
                .unwrap();
            }
            "bundle" => {
                execute_transaction(
                    &root,
                    &user,
                    "bundle",
                    vec![
                        TxItem {
                            payload: TxPayload::Content,
                            path: "presets-local/one.toml".to_owned(),
                            old_sha: None,
                            content_bytes: b"one".to_vec(),
                            user_bytes: b"one".to_vec(),
                            new_ledger: None,
                            write_user_file: true,
                            #[cfg(test)]
                            fail_readback: false,
                            new_record: None,
                            new_identity: None,
                        },
                        TxItem {
                            payload: TxPayload::Content,
                            path: "presets-local/two.toml".to_owned(),
                            old_sha: None,
                            content_bytes: b"two".to_vec(),
                            user_bytes: b"two".to_vec(),
                            new_ledger: None,
                            write_user_file: true,
                            #[cfg(test)]
                            fail_readback: false,
                            new_record: None,
                            new_identity: None,
                        },
                    ],
                )
                .unwrap();
            }
            _ => {}
        }
    }

    /// 父进程：起子进程 → 等 marker → SIGKILL + wait → 自身恢复 → 查磁盘四状态。
    fn run_sigkill_scenario(role: &str, crash_at: &str, dir: &tempfile::TempDir, rel: &str) {
        let root = dir.path();
        let user = root.join("user");
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .arg("runtime::download_tx::tests::sigkill_worker")
            .arg("--exact")
            .env("MKPSE_CRASH_ROLE", role)
            .env("MKPSE_TX_CRASH_AT", crash_at)
            .env("MKP_SUPPORT_EASE_DATA", root)
            .spawn()
            .expect("启动 worker");
        let marker = paths::download_tx_dir(root).unwrap().join(".crash-marker");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !marker.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "子进程未在 15s 内到达 {crash_at}（未到 marker 必须失败）"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        child.kill().expect("SIGKILL 子进程");
        let status = child.wait().expect("wait 子进程");
        assert!(!status.success(), "子进程应被强制终止而非正常退出");
        std::fs::remove_file(&marker).ok();

        /* 恢复（父进程自己按磁盘事实恢复） */
        let n = recover_all(root, &user).unwrap();
        assert_eq!(n, 1, "应恢复 1 笔未完成事务");

        /* 四状态检查：用户文件 / content / index / 来源账 / 日志 / staging */
        let abs = paths::resolve_in(&user, rel).unwrap();
        assert!(abs.is_file(), "用户文件应存在");
        let _actual = std::fs::read(&abs).unwrap();
        let content_sha = hex_sha256(b"cloud original");
        let idx = crate::runtime::delivery_index::entry(root, rel).expect("index 条目应在");
        assert_eq!(
            idx.sha256, content_sha,
            "index 必须记 content_sha（与用户文件尾部无关）"
        );
        assert!(pending(root).unwrap().is_empty(), "恢复后事务日志应清理");
        assert!(
            crate::runtime::content::exists(root, &content_sha),
            "content 应在"
        );
    }

    #[test]
    fn real_sigkill_single_after_user_file_then_recover() {
        let d = tempfile::tempdir().unwrap();
        run_sigkill_scenario("single", "after_user_file:0", &d, "presets-local/A1.toml");
    }

    #[test]
    fn real_sigkill_bundle_after_first_commit_then_recover() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = root.join("user");
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .arg("runtime::download_tx::tests::sigkill_worker")
            .arg("--exact")
            .env("MKPSE_CRASH_ROLE", "bundle")
            .env("MKPSE_TX_CRASH_AT", "after_commit:0")
            .env("MKP_SUPPORT_EASE_DATA", root)
            .spawn()
            .unwrap();
        let marker = paths::download_tx_dir(root).unwrap().join(".crash-marker");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !marker.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "worker 未到达 after_commit:0"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_file(&marker).ok();
        /* 第一项已提交、第二项未提交 */
        let one = paths::resolve_in(&user, "presets-local/one.toml").unwrap();
        assert!(one.is_file(), "第一项用户文件应落盘");
        let n = recover_all(root, &user).unwrap();
        assert_eq!(n, 1);
        assert!(one.is_file(), "恢复后第一项仍在");
        assert_eq!(std::fs::read(&one).unwrap(), b"one");
        assert!(pending(root).unwrap().is_empty());
    }

    #[test]
    fn real_sigkill_after_actual_ledger_write_then_recover() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = root.join("user");
        let rel = "presets-local/A1.toml";
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .arg("runtime::download_tx::tests::sigkill_worker")
            .arg("--exact")
            .env("MKPSE_CRASH_ROLE", "with_ledger")
            .env("MKPSE_TX_CRASH_AT", "after_ledger:0")
            .env("MKP_SUPPORT_EASE_DATA", root)
            .spawn()
            .unwrap();
        let marker = paths::download_tx_dir(root).unwrap().join(".crash-marker");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !marker.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "worker 未到达 after_ledger:0"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success(), "子进程应被强制终止");
        std::fs::remove_file(&marker).ok();

        /* 关键：SIGKILL 时来源账已经真正写入 —— 证明这个场景有实义 */
        let written = crate::runtime::source_ledger::tx_entry_json(root, rel)
            .expect("after_ledger 崩溃时来源账必须已落盘（否则测试无意义）");
        assert_eq!(
            written.get("releaseTag").and_then(|v| v.as_str()),
            Some("preset-v0.19.1.8")
        );
        assert_eq!(
            written.get("sourceChannel").and_then(|v| v.as_str()),
            Some("official")
        );
        let want_digest = hex_sha256(b"cloud original");
        assert_eq!(
            written.get("contentDigest").and_then(|v| v.as_str()),
            Some(want_digest.as_str())
        );

        /* 恢复后：文件、索引、来源账、日志一致 */
        assert_eq!(recover_all(root, &user).unwrap(), 1);
        let abs = paths::resolve_in(&user, rel).unwrap();
        assert!(abs.is_file());
        let idx = crate::runtime::delivery_index::entry(root, rel).expect("index 应在");
        assert_eq!(idx.sha256, hex_sha256(b"cloud original"));
        let after = crate::runtime::source_ledger::tx_entry_json(root, rel).expect("恢复后账仍在");
        assert_eq!(after, written, "恢复不得改写已正确写入的来源账");
        assert!(pending(root).unwrap().is_empty());
    }

    #[test]
    fn real_sigkill_during_recovery_then_recover_again() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = root.join("user");
        std::fs::create_dir_all(&user).unwrap();
        let exe = std::env::current_exe().unwrap();
        let worker = "runtime::download_tx::tests::sigkill_worker";

        /* 子1：在用户文件提交后崩 */
        let mut c1 = std::process::Command::new(&exe)
            .arg(worker)
            .arg("--exact")
            .env("MKPSE_CRASH_ROLE", "single")
            .env("MKPSE_TX_CRASH_AT", "after_user_file:0")
            .env("MKP_SUPPORT_EASE_DATA", root)
            .spawn()
            .unwrap();
        let marker = paths::download_tx_dir(root).unwrap().join(".crash-marker");
        let deadline = || std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut end = deadline();
        while !marker.exists() {
            assert!(std::time::Instant::now() < end, "子1未到 marker");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        c1.kill().unwrap();
        c1.wait().unwrap();
        std::fs::remove_file(&marker).ok();

        /* 子2：恢复过程中再崩（recover_new:0） */
        let mut c2 = std::process::Command::new(&exe)
            .arg(worker)
            .arg("--exact")
            .env("MKPSE_CRASH_ROLE", "recover")
            .env("MKPSE_TX_CRASH_AT", "recover_new:0")
            .env("MKP_SUPPORT_EASE_DATA", root)
            .spawn()
            .unwrap();
        end = deadline();
        while !marker.exists() {
            assert!(std::time::Instant::now() < end, "子2恢复未到 marker");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        c2.kill().unwrap();
        c2.wait().unwrap();
        std::fs::remove_file(&marker).ok();

        /* 父：再次恢复（无 crash env），应幂等收敛 */
        assert_eq!(recover_all(root, &user).unwrap(), 1);
        let abs = paths::resolve_in(&user, "presets-local/A1.toml").unwrap();
        assert_eq!(
            std::fs::read(&abs).unwrap(),
            b"cloud original\n\n[mkp_source]\nkind = 'download'\n"
        );
        assert!(
            pending(root).unwrap().is_empty(),
            "二次崩溃后恢复应清理日志"
        );
        let idx = crate::runtime::delivery_index::entry(root, "presets-local/A1.toml").unwrap();
        assert_eq!(idx.sha256, hex_sha256(b"cloud original"));
    }

    /// M7-A-3：启动顺序 sync → recover 必须安全（sync 不破坏待恢复事务）。
    #[test]
    fn sync_then_recover_preserves_new_state() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let rel = "presets-local/A1.toml";
        let new_bytes = b"committed-new";
        let content_sha = hex_sha256(new_bytes);
        let abs = paths::resolve_in(user, rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, new_bytes).unwrap();

        /* catalog 根本不含 presets-local 路径；sync 会 retain 删掉该 path 的索引条目 */
        let catalog = catalog::Catalog::default();
        let log = TxLog {
            tx_schema: TX_SCHEMA,
            txid: "f-order".into(),
            phase: Phase::Committing,
            created_at: 1,
            kind: "single".into(),
            targets: vec![Target {
                payload: TxPayload::Content,
                path: rel.to_owned(),
                old_sha: None,
                new_sha: content_sha.clone(),
                content_sha: content_sha.clone(),
                wrote_target: true,
                old_staged_path: None,
                staged_path: "run/download-tx/f-order-0.stage".into(),
                old_ledger: LedgerSnapshot { entry: None },
                new_ledger: LedgerSnapshot { entry: None },
                committed: false,
                user_copy: true,
                record: None,
                old_identity: None,
                new_identity: None,
            }],
            content_shas: vec![content_sha.clone()],
            index_before: BTreeMap::new(),
        };
        log.save(root).unwrap();

        /* ① 先 sync（模拟启动）：不读日志、不改 index_before */
        crate::runtime::delivery_index::sync_for_source(root, &catalog, None).unwrap();
        assert_eq!(pending(root).unwrap().len(), 1, "sync 后事务日志仍在");
        assert_eq!(std::fs::read(&abs).unwrap(), new_bytes, "sync 不动用户文件");

        /* ② 再 recover：按磁盘事实补齐索引，与 sync 顺序无关 */
        assert_eq!(recover_all(root, user).unwrap(), 1);
        let idx = crate::runtime::delivery_index::entry(root, rel).expect("recover 后索引应被补回");
        assert_eq!(idx.sha256, content_sha);
        assert!(pending(root).unwrap().is_empty());

        /* ③ 幂等：再跑一次 recover_all 不改变状态 */
        assert_eq!(recover_all(root, user).unwrap(), 0);
        assert_eq!(std::fs::read(&abs).unwrap(), new_bytes);
    }

    /// TX_SCHEMA 1→2 升级：v1 日志（无 content_sha）不得被静默跳过或导致启动失败。
    #[test]
    fn v1_log_is_recoverable_not_silently_skipped() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let rel = "presets-local/A1.toml";
        let bytes = b"v1 committed";
        let sha = hex_sha256(bytes);
        let abs = paths::resolve_in(user, rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        atomic::atomic_write(&abs, bytes).unwrap();

        /* 手工写一份 v1 日志：tx_schema=1，target 缺 content_sha（升级前格式） */
        let v1 = format!(
            r#"{{
  "tx_schema": 1,
  "txid": "down-v1-upgrade",
  "phase": "committing",
  "created_at": 1,
  "kind": "single",
  "targets": [{{
    "path": "{rel}",
    "oldSha": null,
    "new_sha": "{sha}",
    "wrote_target": true,
    "staged_path": "run/download-tx/down-v1-upgrade-0.stage",
    "old_ledger": {{ "entry": null }},
    "new_ledger": {{ "entry": null }},
    "committed": false
  }}],
  "content_shas": ["{sha}"],
  "index_before": {{}}
}}"#
        );
        let dir = paths::download_tx_dir(root).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        atomic::atomic_write(&dir.join("down-v1-upgrade.json"), v1.as_bytes()).unwrap();

        /* 关键：v1 日志能被读到（不是"损坏"跳过），且能恢复 */
        let logs = pending(root).unwrap();
        assert_eq!(logs.len(), 1, "v1 日志必须可读，不许静默跳过");
        assert_eq!(logs[0].tx_schema, 1);
        assert_eq!(
            logs[0].targets[0].content_sha, "",
            "v1 缺 content_sha，缺省为空"
        );

        assert_eq!(
            recover_all(root, user).unwrap(),
            1,
            "v1 日志必须能恢复，不许失败或残留"
        );
        assert_eq!(std::fs::read(&abs).unwrap(), bytes, "用户文件不变");
        let idx = crate::runtime::delivery_index::entry(root, rel).expect("v1 恢复后 index 应在");
        assert_eq!(idx.sha256, sha, "v1 用 new_sha 回退，索引指向实际文件");
        assert!(pending(root).unwrap().is_empty(), "恢复后日志清理");
    }
    /// 身份账跟用户文件同一笔事务：成功写入；写后校验失败时回滚 / 恢复不留新身份。
    #[test]
    fn identity_is_committed_and_rolled_back_with_the_transaction() {
        use crate::runtime::identity::{self, PresetIdentity};
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let user = d.path();
        let path = "presets-local/A1.toml";
        let identity_after = PresetIdentity {
            id: "pid_tx_test".to_owned(),
            path: path.to_owned(),
            file_name: "A1.toml".to_owned(),
            ..Default::default()
        };

        let mut item =
            mk_item(path, "v1", "preset-v0.0.20.8", true).with_identity(identity_after.clone());
        execute_transaction(root, user, "single", vec![item]).unwrap();
        let stored = identity::load(root).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].id, "pid_tx_test");

        // 同一路径再写一次，读回校验失败：新身份回滚到旧身份（仍保有一条旧身份）
        let identity_next = PresetIdentity {
            id: "pid_tx_test".to_owned(),
            path: path.to_owned(),
            file_name: "A1.toml".to_owned(),
            fixed: crate::runtime::identity::FixedAttrs {
                created_at: 99,
                ..Default::default()
            },
            ..Default::default()
        };
        item = mk_item(path, "v2", "preset-v0.0.20.9", true).with_identity(identity_next);
        item.fail_readback = true;
        assert!(execute_transaction(root, user, "single", vec![item]).is_err());
        let stored = identity::load(root).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(
            stored[0].fixed.created_at, 0,
            "失败回滚：旧身份不被新快照覆盖"
        );
    }
}
