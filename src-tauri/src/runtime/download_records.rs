//! 下载流水：每一次成功落盘一条，**只追加、不改写、不按路径去重**。
//!
//! 与 `run/provenance.json` 的分工：
//! - 这里是**历史事实**：谁下的、什么时候、从哪个来源、拿到哪一版、内容摘要是多少；
//! - 那边是**路径索引**：某个路径手上这一版对应哪一条流水，丢了可以从文件尾重建。
//!
//! 客户端升级、重新下载、改名、切换数据源都不改写旧条目 —— 一条记录就是一次事务。
//! 磁盘格式与语义见 `docs/PRESET-PROVENANCE-SPEC.md` §3。

use crate::error::AppError;
use crate::fsx::{atomic, paths};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/* 兼容声明的类型与快照生成搬到 `runtime::compat`；这里保留同名转发，
 * 让旧引用与旧流水 JSON（`compatibility` 字段）继续可反序列化。 */
pub use super::compat::{declaration_hash, snapshot_of, CompatSnapshot, DeclaredFrom};

/// 流水格式版本。加字段不改它；改语义才升。
pub const RECORDS_SCHEMA: u32 = 1;
/// 相对内部根。
pub const RECORDS_REL: &str = "run/download-records.json";

/// 这一条是怎么来的。三种来源在界面上说法不同，不许混用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordKind {
    /// 真实下载事务：字段齐全
    Transaction,
    /// 从旧 `provenance.json` 迁来的可确认记录
    Migrated,
    /// 只能从文件尾推导出来的一版（`at` 是发布时刻，不是下载时刻）
    Derived,
}

/// 一次下载事务。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    /// 稳定标识：写进文件尾 `[mkp_source].download_record_id`
    pub id: String,
    pub kind: RecordKind,
    /// 下载时刻（UTC 秒）。`Derived` 条目这里是文件尾的发布时刻，另存 `derived_from`。
    pub at: u64,
    /// 当时的落点。只是位置，不是身份。
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_file: Option<String>,
    /// 资产键 `machine_id/version_id`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// 该预设版本的发布时刻（不是下载时刻）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_channel: Option<String>,
    /// `平台#仓库@分支`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
    /// 云端原文摘要：判「本地正文被改过」的对照值
    pub content_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_build_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<CompatSnapshot>,
    /// `preset` / `bundle` / `home`
    #[serde(default = "default_via")]
    pub via: String,
    /// 仅 `Derived`：从哪一格推出来的（`tail:origin` / `tail:history[2]`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<String>,
}

fn default_via() -> String {
    "preset".to_owned()
}

#[derive(Debug, Serialize, Deserialize)]
struct RecordsLedger {
    schema: u32,
    #[serde(default)]
    records: Vec<DownloadRecord>,
}

fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn ledger_path(root: &Path) -> Result<PathBuf, AppError> {
    paths::resolve_in(root, RECORDS_REL)
}

/// 读整份流水。文件不存在 = 空；**读不懂就报错**，不拿空账顶替。
pub fn load(root: &Path) -> Result<Vec<DownloadRecord>, AppError> {
    let path = ledger_path(root)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(AppError::io(e.to_string()).with_detail(path.display().to_string())),
    };
    let ledger: RecordsLedger = serde_json::from_str(&text).map_err(|e| {
        AppError::io(format!("下载流水读不懂：{e}")).with_detail(format!(
            "{}（{} 字节）",
            path.display(),
            text.len()
        ))
    })?;
    Ok(ledger.records)
}

fn save(root: &Path, records: &[DownloadRecord]) -> Result<(), AppError> {
    let path = ledger_path(root)?;
    let ledger = RecordsLedger {
        schema: RECORDS_SCHEMA,
        records: records.to_vec(),
    };
    atomic::atomic_write_json(&path, &ledger)
}

/// 追加一条。同一 `id` 已在 ⇒ 一个字节不动（幂等）。
pub fn append(root: &Path, record: &DownloadRecord) -> Result<(), AppError> {
    let _guard = write_lock();
    let mut records = load(root)?;
    if records.iter().any(|r| r.id == record.id) {
        return Ok(());
    }
    records.push(record.clone());
    save(root, &records)
}

/// 撤掉本事务追加的那一条（回滚 / 恢复旧状态）。不存在 ⇒ 无事。
pub fn remove(root: &Path, id: &str) -> Result<(), AppError> {
    let _guard = write_lock();
    let mut records = load(root)?;
    let before = records.len();
    records.retain(|r| r.id != id);
    if records.len() == before {
        return Ok(());
    }
    save(root, &records)
}

pub fn contains(root: &Path, id: &str) -> Result<bool, AppError> {
    Ok(load(root)?.iter().any(|r| r.id == id))
}

pub fn by_id(root: &Path, id: &str) -> Result<Option<DownloadRecord>, AppError> {
    Ok(load(root)?.into_iter().find(|r| r.id == id))
}

/// 某个路径最近一条（按 `at`，同秒再按 id）。
pub fn latest_for_path(root: &Path, path: &str) -> Result<Option<DownloadRecord>, AppError> {
    Ok(load(root)?
        .into_iter()
        .filter(|r| r.path == path)
        .max_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id))))
}

/// 同一份预设内容的最早下载时刻 —— 「最初下载时间」只认它。
pub fn first_at(
    root: &Path,
    preset_id: &str,
    content_sha256: &str,
) -> Result<Option<u64>, AppError> {
    Ok(load(root)?
        .into_iter()
        .filter(|r| {
            r.kind != RecordKind::Derived
                && r.preset_id.as_deref() == Some(preset_id)
                && r.content_sha256 == content_sha256
        })
        .map(|r| r.at)
        .min())
}

/// 某份预设的全部记录（详情「下载历史」）。
pub fn history_for_preset(root: &Path, preset_id: &str) -> Result<Vec<DownloadRecord>, AppError> {
    let mut list: Vec<DownloadRecord> = load(root)?
        .into_iter()
        .filter(|r| r.preset_id.as_deref() == Some(preset_id))
        .collect();
    list.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    Ok(list)
}

/// 生成稳定标识。同一份内容在同一路径重下、同一秒内也要能分开：
/// 纳秒时间戳参与，`kind` 也参与（迁移条目重复运行要稳定）。
pub fn new_id(kind: RecordKind, path: &str, content_sha256: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let kind = match kind {
        RecordKind::Transaction => "tx",
        RecordKind::Migrated => "migrated",
        RecordKind::Derived => "derived",
    };
    let raw = format!("{kind}|{path}|{content_sha256}|{nanos}");
    crate::runtime::download_tx::hex_sha256(raw.as_bytes())[..16].to_owned()
}

/// 供迁移用：同一输入每次都得到同一个 id（重复运行不产生重复条目）。
pub fn derived_id(kind: RecordKind, path: &str, content_sha256: &str, at: u64) -> String {
    let kind = match kind {
        RecordKind::Transaction => "tx",
        RecordKind::Migrated => "migrated",
        RecordKind::Derived => "derived",
    };
    let raw = format!("{kind}|{path}|{content_sha256}|{at}");
    crate::runtime::download_tx::hex_sha256(raw.as_bytes())[..16].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, at: u64, path: &str, sha: &str) -> DownloadRecord {
        DownloadRecord {
            id: id.to_owned(),
            kind: RecordKind::Transaction,
            at,
            path: path.to_owned(),
            cloud_file: Some("A1.toml".to_owned()),
            preset_id: Some("A1_MINI/fast".to_owned()),
            preset_version: Some("0.0.20.8".to_owned()),
            release_tag: Some("preset-v0.0.20.8".to_owned()),
            catalog_id: Some("support-ease".to_owned()),
            revision: Some("r1".to_owned()),
            published_at: Some("2026-12-14T02:41:00Z".to_owned()),
            source_channel: Some("development".to_owned()),
            source_ref: Some("github#o/r@feat/x".to_owned()),
            content_sha256: sha.to_owned(),
            client_version: Some("0.0.20-preview.8".to_owned()),
            client_build_kind: Some("dev".to_owned()),
            build_fingerprint: None,
            compatibility: None,
            via: "preset".to_owned(),
            derived_from: None,
        }
    }

    #[test]
    fn append_keeps_every_download_of_the_same_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        append(root, &record("a", 100, "presets-local/A1.toml", "s1")).unwrap();
        append(root, &record("b", 200, "presets-local/A1.toml", "s2")).unwrap();
        let all = load(root).unwrap();
        assert_eq!(all.len(), 2, "同一路径重下必须留下两条");
        assert_eq!(
            latest_for_path(root, "presets-local/A1.toml")
                .unwrap()
                .unwrap()
                .id,
            "b"
        );
    }

    #[test]
    fn append_is_idempotent_for_the_same_record_id() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let r = record("same", 100, "presets-local/A1.toml", "s1");
        append(root, &r).unwrap();
        append(root, &r).unwrap();
        assert_eq!(load(root).unwrap().len(), 1);
    }

    #[test]
    fn remove_only_takes_the_given_id() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        append(root, &record("a", 100, "p", "s1")).unwrap();
        append(root, &record("b", 200, "p", "s2")).unwrap();
        remove(root, "a").unwrap();
        let left = load(root).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "b");
    }

    #[test]
    fn first_download_time_ignores_later_redownloads() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        append(root, &record("a", 100, "p", "s1")).unwrap();
        append(root, &record("b", 200, "p", "s1")).unwrap();
        assert_eq!(first_at(root, "A1_MINI/fast", "s1").unwrap(), Some(100));
    }

    fn snapshot_with(caps: &[&str], targets: &[&str], fields: &[&str]) -> CompatSnapshot {
        CompatSnapshot {
            declared_from: DeclaredFrom::Release,
            contract_hash: String::new(),
            schema_version: Some(2),
            required_capabilities: caps.iter().map(|s| (*s).to_owned()).collect(),
            min_client: Some("0.0.6".to_owned()),
            max_client_exclusive: Some("0.0.21".to_owned()),
            target_client_versions: targets.iter().map(|s| (*s).to_owned()).collect(),
            required_fields: fields.iter().map(|s| (*s).to_owned()).collect(),
            signature: Some("2242174c52e8a9b6".to_owned()),
        }
    }

    /// 契约哈希不依赖集合的登记顺序 / 重复项；改任何一格都要变。
    #[test]
    fn declaration_hash_is_canonical_and_sensitive() {
        let base = snapshot_with(
            &["glue", "ironing"],
            &["0.0.21", "0.0.20-preview.8"],
            &["D", "A"],
        );
        let h = declaration_hash(&base);
        assert_eq!(h.len(), 64, "SHA-256 十六进制");

        let mut reordered = snapshot_with(
            &["ironing", "glue"],
            &["0.0.20-preview.8", "0.0.21"],
            &["A", "D"],
        );
        assert_eq!(declaration_hash(&reordered), h, "集合顺序不参与哈希");

        let mut duped = snapshot_with(
            &["glue", "ironing", "glue"],
            &["0.0.21", "0.0.21", "0.0.20-preview.8"],
            &["D", "A", "A"],
        );
        assert_eq!(declaration_hash(&duped), h, "重复项不参与哈希");

        reordered.schema_version = Some(3);
        assert_ne!(declaration_hash(&reordered), h, "Schema 变了哈希必须变");
        duped.min_client = Some("0.0.7".to_owned());
        assert_ne!(declaration_hash(&duped), h, "范围变了哈希必须变");
    }

    /// 同一路径两次下载：DEV 与 INSTALLED 的记录各自独立、身份分得开。
    #[test]
    fn dev_and_installed_records_stay_distinguishable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let dev = record("dev-1", 100, "presets-local/A1.toml", "s1");
        let mut installed = record("inst-1", 200, "presets-local/A1.toml", "s1");
        installed.client_build_kind = Some("installed".to_owned());
        installed.client_version = Some("0.0.21".to_owned());
        append(root, &dev).unwrap();
        append(root, &installed).unwrap();

        let all = load(root).unwrap();
        assert_eq!(all.len(), 2, "DEV 与安装版各下一次必须留下两条");
        let dev_rec = all.iter().find(|r| r.id == "dev-1").unwrap();
        let inst_rec = all.iter().find(|r| r.id == "inst-1").unwrap();
        assert_eq!(dev_rec.client_build_kind.as_deref(), Some("dev"));
        assert_eq!(inst_rec.client_build_kind.as_deref(), Some("installed"));
        assert_eq!(dev_rec.at, 100, "旧记录时间不被后来者刷新");
        assert_eq!(inst_rec.at, 200);
    }

    #[test]
    fn unreadable_ledger_is_an_error_not_an_empty_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join(RECORDS_REL);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::fsx::atomic::atomic_write(&path, b"{not json").unwrap();
        assert!(load(root).is_err(), "坏文件必须报错，不许当空账");
    }
}
