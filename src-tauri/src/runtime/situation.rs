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
use crate::runtime::compat::CompatSnapshot;
use crate::runtime::download_records::RecordKind;
use crate::runtime::identity::{self, PresetIdentity};

/// 「本地文件」那一格的全部事实。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalFacts {
    /// 这份预设是哪一版（`0.0.20.8`）
    pub preset_version: Option<String>,
    /// **下载那一刻**的客户端版本，不是当前版本
    pub client_version: Option<String>,
    /// 下载那一刻的构建类型：`dev` / `installed` / `portable`
    pub client_build_kind: Option<String>,
    /// 最近一次下载或更新事务的时刻（旧字段，兼容期保留；新代码读 `last_transaction_at`）
    pub downloaded_at: Option<u64>,
    /// 最近一次下载或更新事务的类型：`download` / `update`
    pub last_transaction_kind: Option<String>,
    /// 最近一次下载或更新事务的时刻（UTC 秒）
    pub last_transaction_at: Option<u64>,
    /// 最近事务的客户端版本/构建类型/事务 id
    pub last_client_version: Option<String>,
    pub last_client_build_kind: Option<String>,
    pub last_transaction_id: Option<String>,
    /// 同一份内容最早一次**下载**事务的时刻（更新不改变它）
    pub first_downloaded_at: Option<u64>,
    /// 正文是否与当前版本的云端原文不同。`None` = 没有可比的摘要
    pub content_modified: Option<bool>,
    /// 对应下载事务 id（文件尾也写同一格；来自身份固定属性或旧流水）
    pub record_id: Option<String>,
    /// 这一版的兼容约束快照：只来自身份当前版本属性 / 精确发布声明
    pub compatibility: Option<CompatSnapshot>,
    /// 用**当前客户端**能力对快照重判的四段结论（升级后变，快照不变）
    pub compat: Option<super::compat::CompatVerdict>,
    /// 缺哪几格（稳定词，界面翻成人话）
    pub missing: Vec<&'static str>,
}

/// 找回这份文件对应的身份 / 下载事务，组装本地视图。
///
/// - 兼容声明只从身份当前版本属性来（`identity::current_compat`），不再看旧下载流水的
///   `compatibility`；
/// - 下载那一刻的客户端 / 时间等固定属性由身份账提供，没有身份时退回文件尾 / 旧流水；
/// - 读不到就如实列进 `missing`，不拿当前客户端反推。
///
/// 给列表批量读用：调用方已准备好对账后的 `identity` 与 `catalog`，不再逐份读盘。
pub fn local_facts_with(
    root: &Path,
    path: &str,
    disk_text: Option<&str>,
    tail: Option<&preset::model::SourceProvenance>,
    identity: Option<&PresetIdentity>,
    catalog: Option<&super::catalog::Catalog>,
) -> Result<LocalFacts, AppError> {
    let stamp = tail.and_then(|t| t.download.as_ref());

    /* 旧流水只作固定属性（谁下的 / 什么时候）的老数据回退来源，不再提供兼容快照 */
    let by_id = match stamp.and_then(|d| d.record_id.as_deref()) {
        Some(id) => crate::runtime::download_records::by_id(root, id)?,
        None => None,
    };
    let record = match by_id {
        Some(r) => Some(r),
        None => crate::runtime::download_records::latest_for_path(root, path)?,
    };

    let fixed = identity.map(|i| &i.fixed);
    let version = identity.and_then(|i| i.current_version.as_ref());
    let latest_tx = identity.and_then(|i| i.latest_transaction());
    let first_tx = identity.and_then(|i| i.first_download_transaction());

    let preset_version = version
        .and_then(|v| v.preset_version.clone())
        .or_else(|| version.and_then(|v| v.release_version.clone()))
        .or_else(|| latest_tx.and_then(|t| t.after_release_version.clone()))
        .or_else(|| record.as_ref().and_then(|r| r.preset_version.clone()))
        .or_else(|| {
            tail.and_then(|t| t.latest_version())
                .and_then(|v| v.release_version.clone())
        });

    let mut missing: Vec<&'static str> = Vec::new();

    /*
     * 最近事务优先（下载或更新）；没有事务账的旧数据再退回旧 fixed / 旧流水 / 文件尾戳。
     * 这样刚更新后「最近事务客户端/时间/记录号」立刻有值，而不是永远停在首次下载的空字段。
     */
    let last_transaction_kind = latest_tx.map(|t| t.kind.clone());
    let last_transaction_at = latest_tx.map(|t| t.at);
    let last_client_version = latest_tx.and_then(|t| t.client_version.clone());
    let last_client_build_kind = latest_tx.and_then(|t| t.client_build_kind.clone());
    let last_transaction_id = latest_tx.map(|t| t.id.clone());

    let client_version = last_client_version
        .clone()
        .or_else(|| fixed.and_then(|f| f.download_client_version.clone()))
        .or_else(|| record.as_ref().and_then(|r| r.client_version.clone()))
        .or_else(|| stamp.and_then(|d| d.client_version.clone()));
    let client_build_kind = last_client_build_kind
        .clone()
        .or_else(|| fixed.and_then(|f| f.download_client_build.clone()))
        .or_else(|| record.as_ref().and_then(|r| r.client_build_kind.clone()))
        .or_else(|| stamp.and_then(|d| d.client_build.clone()));
    let downloaded_at = last_transaction_at
        .or_else(|| fixed.and_then(|f| f.download_at))
        .or_else(|| {
            record
                .as_ref()
                .filter(|r| r.kind != RecordKind::Derived)
                .map(|r| r.at)
        })
        .or_else(|| stamp.and_then(|d| d.at));
    let record_id = last_transaction_id
        .clone()
        .or_else(|| fixed.and_then(|f| f.download_record_id.clone()))
        .or_else(|| record.as_ref().map(|r| r.id.clone()))
        .or_else(|| stamp.and_then(|d| d.record_id.clone()));

    if client_version.is_none() {
        missing.push("clientVersion");
    }
    if client_build_kind.is_none() {
        missing.push("clientBuildKind");
    }
    if downloaded_at.is_none() {
        missing.push("downloadTime");
    }
    if latest_tx.is_none() && record.is_none() {
        missing.push("downloadRecord");
    }
    if preset_version.is_none() {
        missing.push("presetVersion");
    }

    /* 兼容快照：唯一出口是身份当前版本属性（+ 精确发布声明补全） */
    let compatibility = match (identity, catalog) {
        (Some(ident), Some(cat)) => identity::current_compat(ident, cat).0,
        (Some(ident), None) => ident
            .current_version
            .as_ref()
            .and_then(|v| v.compatibility.clone()),
        (None, _) => None,
    };
    if compatibility.is_none() {
        missing.push("compatibilitySnapshot");
    }
    let compat = compatibility
        .as_ref()
        .map(super::compat::judge_snapshot_now);

    let first_downloaded_at = first_tx
        .map(|t| t.at)
        .or_else(|| fixed.and_then(|f| f.first_downloaded_at))
        .or_else(|| match record.as_ref() {
            Some(r) => {
                let id = r.preset_id.as_deref();
                match id {
                    Some(id) => {
                        crate::runtime::download_records::first_at(root, id, &r.content_sha256)
                            .ok()
                            .flatten()
                            .or(Some(r.at))
                    }
                    None => Some(r.at),
                }
            }
            None => None,
        });

    /* 漂移对照：优先对当前版本云端原文摘要，老数据才退回旧流水摘要 */
    let expected_sha = version
        .and_then(|v| v.source_sha256.as_deref())
        .or_else(|| record.as_ref().map(|r| r.content_sha256.as_str()));
    let content_modified = match (expected_sha, disk_text) {
        (Some(expected), Some(text)) if !expected.is_empty() => {
            let body = crate::runtime::provenance::strip_for_compare(text);
            Some(crate::runtime::download_tx::hex_sha256(body.as_bytes()) != expected)
        }
        _ => None,
    };

    Ok(LocalFacts {
        preset_version,
        client_version,
        client_build_kind,
        downloaded_at,
        last_transaction_kind,
        last_transaction_at,
        last_client_version,
        last_client_build_kind,
        last_transaction_id,
        first_downloaded_at,
        content_modified,
        record_id,
        compatibility,
        compat,
        missing,
    })
}

/// 单份调用：从盘上读身份账（必要时用当前目录精确声明在内存里补全事实）。
pub fn local_facts_of(
    root: &Path,
    path: &str,
    disk_text: Option<&str>,
    tail: Option<&preset::model::SourceProvenance>,
) -> Result<LocalFacts, AppError> {
    let catalog = crate::runtime::load_released_catalog(root).ok();
    let identities = identity::load(root).unwrap_or_default();
    let derived = if let Some(cat) = catalog.as_ref() {
        let mut temp = identities.clone();
        let _ = identity::ensure_for_file(
            &mut temp,
            cat,
            path,
            path.rsplit('/').next().unwrap_or(path),
            tail,
            None,
            0,
        );
        identity::resolve_path(&temp, path, tail, None).cloned()
    } else {
        identity::resolve_path(&identities, path, tail, None).cloned()
    };
    local_facts_with(
        root,
        path,
        disk_text,
        tail,
        derived.as_ref(),
        catalog.as_ref(),
    )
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
            /* 用两种构建都认识的字段：这条测的是重判不改快照，不是探针能力差异 */
            required_fields: vec!["MKP_retract".to_owned()],
            signature: Some("sig".to_owned()),
        };
        snap.contract_hash = declaration_hash(&snap);
        let frozen = snap.clone();
        /* 兼容快照现在归稳定身份的当前版本属性；旧下载流水的 compatibility 不再被读取 */
        crate::runtime::identity::save(
            root,
            &[crate::runtime::identity::PresetIdentity {
                id: "pid_test".to_owned(),
                path: "presets-local/A1.toml".to_owned(),
                file_name: "A1.toml".to_owned(),
                current_version: Some(crate::runtime::identity::VersionAttrs {
                    compatibility: Some(snap.clone()),
                    compat_source: Some("release_exact".to_owned()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
        )
        .unwrap();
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
    #[test]
    fn latest_transaction_wins_while_first_download_stays_put() {
        use crate::runtime::identity::{PresetIdentity, PresetTransaction};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ident = PresetIdentity {
            id: "pid_latest".to_owned(),
            path: "presets-local/A1-standard.toml".to_owned(),
            file_name: "A1-standard.toml".to_owned(),
            fixed: crate::runtime::identity::FixedAttrs {
                first_downloaded_at: Some(10),
                download_client_version: Some("old-client".to_owned()),
                ..Default::default()
            },
            transactions: vec![
                PresetTransaction {
                    id: "dl-1".to_owned(),
                    kind: "download".to_owned(),
                    at: 100,
                    client_version: Some("0.0.20-preview.5".to_owned()),
                    client_build_kind: Some("installed".to_owned()),
                    ..Default::default()
                },
                PresetTransaction {
                    id: "up-2".to_owned(),
                    kind: "update".to_owned(),
                    at: 200,
                    client_version: Some("0.0.20-preview.6".to_owned()),
                    client_build_kind: Some("dev".to_owned()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let facts = local_facts_with(
            root,
            "presets-local/A1-standard.toml",
            None,
            None,
            Some(&ident),
            Some(&crate::runtime::catalog::Catalog::default()),
        )
        .unwrap();
        assert_eq!(facts.last_transaction_kind.as_deref(), Some("update"));
        assert_eq!(facts.last_transaction_at, Some(200));
        assert_eq!(
            facts.last_client_version.as_deref(),
            Some("0.0.20-preview.6")
        );
        assert_eq!(facts.last_client_build_kind.as_deref(), Some("dev"));
        assert_eq!(facts.last_transaction_id.as_deref(), Some("up-2"));
        assert_eq!(facts.client_version.as_deref(), Some("0.0.20-preview.6"));
        assert_eq!(facts.downloaded_at, Some(200));
        assert_eq!(facts.record_id.as_deref(), Some("up-2"));
        assert_eq!(
            facts.first_downloaded_at,
            Some(100),
            "最初下载仍是 download 事务"
        );
        assert!(!facts.missing.contains(&"clientVersion"));
        assert!(!facts.missing.contains(&"downloadRecord"));
    }

    #[test]
    fn local_version_falls_back_to_identity_release_version() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ident = PresetIdentity {
            id: "pid_v".to_owned(),
            path: "presets-local/A1.toml".to_owned(),
            file_name: "A1.toml".to_owned(),
            current_version: Some(crate::runtime::identity::VersionAttrs {
                release_version: Some("0.0.20.8".to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let tail = tail_with(None);
        let facts = local_facts_with(
            root,
            "presets-local/A1.toml",
            Some("body"),
            Some(&tail),
            Some(&ident),
            None,
        )
        .unwrap();
        assert_eq!(facts.preset_version.as_deref(), Some("0.0.20.8"));
        assert!(!facts.missing.contains(&"presetVersion"));
    }
}
