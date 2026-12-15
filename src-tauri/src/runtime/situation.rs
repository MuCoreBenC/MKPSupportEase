//! 一份预设的「我手上是什么」视图。
//!
//! 只聚合事实，不下更新结论（`local::based_on` 负责）。兼容结论按**当前客户端**
//! 对冻结的契约快照重算（`compat::judge_snapshot_now`），不写回快照。这里回答的是详情面板最上面那三段：
//!
//! - 本地版本 / 下载客户端 / 下载时间（来自流水，客户端升级不改）
//! - 正文有没有被人改过（剥掉尾部记录后再比摘要）
//! - 哪几格真的缺（`missing`），缺了就说缺，不拿当前客户端反推
//!
//! 与 `run/provenance.json` 的分工：那里是路径索引，这里是「按流水 id 或文件尾
//! 找回这一次事务」的只读视图。

use std::path::Path;

use crate::error::AppError;
use crate::runtime::download_records::{CompatSnapshot, RecordKind};

/// 「本地文件」那一格的全部事实。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalFacts {
    /// 这份预设是哪一版（`0.0.20.8`）
    pub preset_version: Option<String>,
    /// **下载那一刻**的客户端版本，不是当前版本
    pub client_version: Option<String>,
    /// 下载那一刻的构建类型：`dev` / `installed` / `portable`
    pub client_build_kind: Option<String>,
    /// 下载时刻（UTC 秒）；`Derived` 条目没有这一格
    pub downloaded_at: Option<u64>,
    /// 同一份内容最早一次下载的时刻
    pub first_downloaded_at: Option<u64>,
    /// 正文是否与下载时的云端原文不同。`None` = 没有可比的摘要
    pub content_modified: Option<bool>,
    /// 对应流水 id（文件尾也写同一格）
    pub record_id: Option<String>,
    /// 这一版的兼容约束快照：判「当前客户端能不能用」只认它
    pub compatibility: Option<CompatSnapshot>,
    /// 用**当前客户端**能力对快照重判的四段结论（客户端升级后变，快照不变）
    pub compat: Option<super::compat::CompatVerdict>,
    /// 缺哪几格（稳定词，界面翻成人话）
    pub missing: Vec<&'static str>,
}

/// 找回这份文件对应的下载事务，组装本地视图。
///
/// `disk_text` 是盘上整份字节（含尾部记录）；`tail` 是解析出来的来源记录。
/// 两者都可以缺 —— 缺的时候如实写 `missing`，不回退成"当前客户端"。
pub fn local_facts_of(
    root: &Path,
    path: &str,
    disk_text: Option<&str>,
    tail: Option<&preset::model::SourceProvenance>,
) -> Result<LocalFacts, AppError> {
    let stamp = tail.and_then(|t| t.download.as_ref());

    /* 关联顺序：文件尾的 id → 路径最近一条。两条都没有就是"没有下载记录"。 */
    let by_id = match stamp.and_then(|d| d.record_id.as_deref()) {
        Some(id) => crate::runtime::download_records::by_id(root, id)?,
        None => None,
    };
    let record = match by_id {
        Some(r) => Some(r),
        None => crate::runtime::download_records::latest_for_path(root, path)?,
    };

    let preset_version = record
        .as_ref()
        .and_then(|r| r.preset_version.clone())
        .or_else(|| {
            tail.and_then(|t| t.latest_version())
                .and_then(|v| v.release_version.clone())
        });

    let mut missing: Vec<&'static str> = Vec::new();

    let (client_version, client_build_kind, downloaded_at, record_id) = match record.as_ref() {
        Some(r) => {
            let downloaded_at = (r.kind != RecordKind::Derived).then_some(r.at);
            (
                r.client_version.clone(),
                r.client_build_kind.clone(),
                downloaded_at,
                Some(r.id.clone()),
            )
        }
        None => {
            /* 没有流水时，文件尾那一块仍是真值（随文件走的记录） */
            (
                stamp.and_then(|d| d.client_version.clone()),
                stamp.and_then(|d| d.client_build.clone()),
                stamp.and_then(|d| d.at),
                stamp.and_then(|d| d.record_id.clone()),
            )
        }
    };

    if client_version.is_none() {
        missing.push("clientVersion");
    }
    if client_build_kind.is_none() {
        missing.push("clientBuildKind");
    }
    if downloaded_at.is_none() {
        missing.push("downloadTime");
    }
    if record.is_none() {
        missing.push("downloadRecord");
    }
    if preset_version.is_none() {
        missing.push("presetVersion");
    }

    let compatibility = record.as_ref().and_then(|r| r.compatibility.clone());
    if compatibility.is_none() {
        missing.push("compatibilitySnapshot");
    }
    /* 当前兼容结论：拿当前客户端能力清单重判冻结的契约，快照本身只读 */
    let compat = compatibility
        .as_ref()
        .map(super::compat::judge_snapshot_now);

    let first_downloaded_at = match record.as_ref() {
        Some(r) => {
            let id = r.preset_id.as_deref();
            match id {
                Some(id) => {
                    crate::runtime::download_records::first_at(root, id, &r.content_sha256)?
                }
                None => Some(r.at),
            }
        }
        None => None,
    };

    let content_modified = match (
        record.as_ref().map(|r| r.content_sha256.as_str()),
        disk_text,
    ) {
        (Some(expected), Some(text)) if !expected.is_empty() => {
            let body = crate::runtime::provenance::strip_for_compare(text);
            Some(crate::runtime::download_tx::hex_sha256(body.as_bytes()) != expected)
        }
        /* 没有对照摘要 ⇒ 不判，不猜"改过" */
        _ => None,
    };

    Ok(LocalFacts {
        preset_version,
        client_version,
        client_build_kind,
        downloaded_at,
        first_downloaded_at,
        content_modified,
        record_id,
        compatibility,
        compat,
        missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::download_records::{self as records, DownloadRecord};
    use crate::runtime::provenance::copy_with_download;
    use preset::model::DownloadStamp;

    fn record(id: &str, at: u64, sha: &str) -> DownloadRecord {
        DownloadRecord {
            id: id.to_owned(),
            kind: RecordKind::Transaction,
            at,
            path: "presets-local/A1.toml".to_owned(),
            cloud_file: Some("A1.toml".to_owned()),
            preset_id: Some("A1/STANDARD".to_owned()),
            preset_version: Some("0.0.20.8".to_owned()),
            release_tag: Some("preset-v0.0.20.8".to_owned()),
            catalog_id: Some("support-ease".to_owned()),
            revision: Some("r".to_owned()),
            published_at: None,
            source_channel: Some("development".to_owned()),
            source_ref: None,
            content_sha256: sha.to_owned(),
            client_version: Some("0.0.20-preview.8".to_owned()),
            client_build_kind: Some("dev".to_owned()),
            build_fingerprint: None,
            compatibility: None,
            via: "preset".to_owned(),
            derived_from: None,
        }
    }

    fn tail_with(download: Option<DownloadStamp>) -> preset::model::SourceProvenance {
        preset::model::SourceProvenance {
            schema: 1,
            history: vec![preset::model::SourceRef {
                release_version: Some("0.0.20.8".to_owned()),
                ..Default::default()
            }],
            download,
            ..Default::default()
        }
    }

    #[test]
    fn body_change_marks_modified_tail_change_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let body = "# machine: A1\n\n[params]\nx = 1\n";
        let sha = crate::runtime::download_tx::hex_sha256(body.as_bytes());
        records::append(root, &record("r1", 100, &sha)).unwrap();

        /* 只改尾部记录：不算用户改过正文 */
        let with_tail = copy_with_download(body, Default::default(), Default::default(), None);
        let facts = local_facts_of(root, "presets-local/A1.toml", Some(&with_tail), None).unwrap();
        assert_eq!(facts.content_modified, Some(false));

        /* 改正文：算改过 */
        let edited = with_tail.replace("x = 1", "x = 9");
        let facts = local_facts_of(root, "presets-local/A1.toml", Some(&edited), None).unwrap();
        assert_eq!(facts.content_modified, Some(true));
    }

    #[test]
    fn download_client_survives_client_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let body = "body";
        let sha = crate::runtime::download_tx::hex_sha256(body.as_bytes());
        records::append(root, &record("r1", 100, &sha)).unwrap();

        /* 当前客户端是 0.0.21 —— 视图仍报下载那一刻的 0.0.20-preview.8 · dev */
        let facts = local_facts_of(
            root,
            "presets-local/A1.toml",
            Some(body),
            Some(&tail_with(None)),
        )
        .unwrap();
        assert_eq!(facts.client_version.as_deref(), Some("0.0.20-preview.8"));
        assert_eq!(facts.client_build_kind.as_deref(), Some("dev"));
        assert_eq!(facts.preset_version.as_deref(), Some("0.0.20.8"));
        assert_eq!(facts.downloaded_at, Some(100));
    }

    #[test]
    fn first_download_time_keeps_the_earliest_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let sha = "a".repeat(64);
        records::append(root, &record("r1", 100, &sha)).unwrap();
        records::append(root, &record("r2", 200, &sha)).unwrap();
        let facts = local_facts_of(root, "presets-local/A1.toml", None, None).unwrap();
        assert_eq!(facts.first_downloaded_at, Some(100));
        assert_eq!(facts.downloaded_at, Some(200), "最近一次是 200");
    }

    /// 当前兼容结论由「当前客户端能力 × 冻结快照」算出；快照保持只读。
    #[test]
    fn current_compat_is_rejudged_from_the_snapshot_without_mutating_it() {
        use crate::runtime::download_records::{declaration_hash, CompatSnapshot, DeclaredFrom};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let sha = "a".repeat(64);
        let mut r = record("r1", 100, &sha);
        let mut snap = CompatSnapshot {
            declared_from: DeclaredFrom::Release,
            contract_hash: String::new(),
            schema_version: Some(2),
            required_capabilities: vec![],
            min_client: Some("0.0.1".to_owned()),
            max_client_exclusive: None,
            target_client_versions: vec![],
            /* 当前客户端解析结构认识 compatProbeA（已并入 ToolheadConfig） */
            required_fields: vec!["compatProbeA".to_owned()],
            signature: Some("sig".to_owned()),
        };
        snap.contract_hash = declaration_hash(&snap);
        let frozen = snap.clone();
        r.compatibility = Some(snap);
        records::append(root, &r).unwrap();

        let facts = local_facts_of(root, "presets-local/A1.toml", Some("body"), None).unwrap();
        let verdict = facts.compat.expect("有快照就该有当前兼容结论");
        assert_eq!(verdict.compatible, Some(true));
        assert_eq!(verdict.schema.pass, Some(true));
        assert_eq!(verdict.field.pass, Some(true));
        assert_eq!(
            facts.compatibility.as_ref().unwrap(),
            &frozen,
            "重判只读快照，不改一个字节"
        );
    }

    #[test]
    fn missing_fields_are_listed_not_invented() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let facts = local_facts_of(root, "presets-local/old.toml", Some("body"), None).unwrap();
        assert!(facts.client_version.is_none(), "不拿当前客户端反推");
        assert!(facts.client_build_kind.is_none());
        assert!(facts.missing.contains(&"clientVersion"));
        assert!(facts.missing.contains(&"clientBuildKind"));
        assert!(facts.missing.contains(&"downloadRecord"));
        assert_eq!(facts.content_modified, None, "没有对照摘要就不判");
    }

    /// 文件尾 `record_id` 优先于路径：改名 / 搬位置后仍找回那一次下载事务。
    #[test]
    fn file_tail_record_id_finds_the_transaction_after_the_file_moves() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let body = "body";
        let sha = crate::runtime::download_tx::hex_sha256(body.as_bytes());
        let mut r = record("r-moved", 100, &sha);
        r.path = "presets-local/OLD.toml".to_owned();
        records::append(root, &r).unwrap();

        let stamp = DownloadStamp {
            record_id: Some("r-moved".to_owned()),
            client_version: Some("0.0.20-preview.8".to_owned()),
            client_build: Some("dev".to_owned()),
            at: Some(100),
        };
        let tail = tail_with(Some(stamp));
        let facts =
            local_facts_of(root, "presets-local/NEW.toml", Some(body), Some(&tail)).unwrap();
        assert_eq!(facts.record_id.as_deref(), Some("r-moved"));
        assert_eq!(facts.client_version.as_deref(), Some("0.0.20-preview.8"));
        assert_eq!(facts.client_build_kind.as_deref(), Some("dev"));
        assert_eq!(facts.downloaded_at, Some(100));
    }

    #[test]
    fn tail_record_still_answers_when_the_ledger_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let stamp = DownloadStamp {
            record_id: Some("gone".to_owned()),
            client_version: Some("0.0.20-preview.6".to_owned()),
            client_build: Some("dev".to_owned()),
            at: Some(55),
        };
        let facts = local_facts_of(
            root,
            "presets-local/A1.toml",
            Some("body"),
            Some(&tail_with(Some(stamp))),
        )
        .unwrap();
        /* 账没了，但文件尾那三格还在：版本、客户端、时间照实说 */
        assert_eq!(facts.client_version.as_deref(), Some("0.0.20-preview.6"));
        assert_eq!(facts.client_build_kind.as_deref(), Some("dev"));
        assert_eq!(facts.downloaded_at, Some(55));
        assert_eq!(facts.preset_version.as_deref(), Some("0.0.20.8"));
        assert!(facts.missing.contains(&"downloadRecord"));
    }
}
