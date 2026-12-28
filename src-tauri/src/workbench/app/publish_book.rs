//! **发布账本** —— `preset-data/production/delivery/publish-tag.json`：这条线发过哪些 Tag。
//!
//! ```text
//! { "tagSchema": 2, "catalogId": "support-ease", "latestTag": "preset-v0.19.1.8",
//!   "entries": [ { "tag": "...", "contentDigest": "<sha256>", "publishedAt": "..." } ],
//!   "catalogHash": "<catalog.json 全文 sha256>",
//!   "commitSha": "<本次发布所基于的源码提交（发布提交的父提交）>" }
//! ```
//!
//! 身份是 Tag，完整性是 SHA。**没有序号、没有兼容 getter、不读旧格式**。
//! 同 Tag 同摘要 ⇒ 幂等跳过；同 Tag 异摘要 ⇒ 拒绝（Tag 不可复用）。

use std::path::{Path, PathBuf};

use postprocess::diag::messages;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;

pub const BOOK_FILE: &str = "publish-tag.json";
pub const BOOK_SCHEMA: u32 = 2;
pub const DEFAULT_LINE: &str = "support-ease";

fn default_schema() -> u32 {
    BOOK_SCHEMA
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagEntry {
    pub tag: String,
    pub content_digest: String,
    pub published_at: String,
}

/// 一次**资源类发布**的修订记录（不占预设批次号，只记目录全文摘要与时间）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceRevision {
    pub content_digest: String,
    pub published_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    #[serde(default = "default_schema")]
    pub tag_schema: u32,
    pub catalog_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_tag: Option<String>,
    #[serde(default)]
    pub entries: Vec<TagEntry>,
    /// 资源类发布的修订历史（只追加；不改 `latestTag`，不占预设批次号）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_revisions: Vec<ResourceRevision>,
    #[serde(default)]
    pub catalog_hash: String,
    /// 本次发布所基于的源码提交（发布提交的父提交；功能分支干净工作区时为 HEAD）。
    /// 不记录发布提交自身（自引用），发布提交见发布回执 / publish-history。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_sha: Option<String>,
}

impl Book {
    pub fn new_line(catalog_id: impl Into<String>) -> Self {
        Self {
            tag_schema: BOOK_SCHEMA,
            catalog_id: catalog_id.into(),
            latest_tag: None,
            entries: Vec::new(),
            resource_revisions: Vec::new(),
            catalog_hash: String::new(),
            commit_sha: None,
        }
    }

    /// 账本与盘上目录是不是同一代（SHA 一致）。
    pub fn matches_catalog(&self, catalog_bytes: &[u8]) -> bool {
        !self.catalog_hash.is_empty() && self.catalog_hash == sha256_hex(catalog_bytes)
    }

    pub fn entry_of(&self, tag: &str) -> Option<&TagEntry> {
        self.entries.iter().find(|e| e.tag == tag)
    }

    /// 登记一条发布：同 Tag 同摘要幂等（false），同 Tag 异摘要拒绝。
    pub fn record(
        &mut self,
        tag: impl Into<String>,
        digest: impl Into<String>,
        published_at: impl Into<String>,
    ) -> Result<bool, AppError> {
        let tag = tag.into();
        let digest = digest.into();
        if let Some(old) = self.entry_of(&tag) {
            if old.content_digest == digest {
                return Ok(false);
            }
            return Err(AppError::invalid_argument(format!(
                "Tag {tag} 已发布过不同内容，拒绝复用"
            ))
            .with_message_code("E_PUBLISH_TAG_REUSE_001"));
        }
        self.entries.push(TagEntry {
            tag: tag.clone(),
            content_digest: digest,
            published_at: published_at.into(),
        });
        self.latest_tag = Some(tag);
        Ok(true)
    }

    /// 登记一次资源类发布：只记目录全文摘要与时间，**不动 `latestTag`、不占预设批次号**。
    /// 同一摘要重复记录是幂等的（返回 `false`）。
    pub fn record_resource_revision(
        &mut self,
        digest: impl Into<String>,
        published_at: impl Into<String>,
    ) -> bool {
        let digest = digest.into();
        if self
            .resource_revisions
            .last()
            .is_some_and(|r| r.content_digest == digest)
        {
            return false;
        }
        self.resource_revisions.push(ResourceRevision {
            content_digest: digest,
            published_at: published_at.into(),
        });
        true
    }

    /// 最近一次发布的摘要（预设批次条目或资源修订，取时间上最后登记的那个）。
    pub fn last_published_digest(&self) -> Option<&str> {
        let tag_at = self.entries.last().map(|e| e.published_at.as_str());
        let res_at = self
            .resource_revisions
            .last()
            .map(|r| r.published_at.as_str());
        match (tag_at, res_at) {
            (Some(t), Some(r)) => {
                if self.resource_revisions.last().is_some() && r >= t {
                    self.resource_revisions
                        .last()
                        .map(|x| x.content_digest.as_str())
                } else {
                    self.entries.last().map(|x| x.content_digest.as_str())
                }
            }
            (Some(_), None) => self.entries.last().map(|x| x.content_digest.as_str()),
            (None, Some(_)) => self
                .resource_revisions
                .last()
                .map(|x| x.content_digest.as_str()),
            (None, None) => None,
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn book_path(delivery_root: &Path) -> PathBuf {
    /* 发布账本是管理台账，不是客户端交付物：真实布局放在交付根父目录（production 根）。
    测试夹具可能直接把临时目录当交付根（目录名不是 `delivery`），那就放它自己里面。 */
    let is_delivery_dir = delivery_root
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "delivery");
    let base = if is_delivery_dir {
        delivery_root.parent().unwrap_or(delivery_root)
    } else {
        delivery_root
    };
    base.join(BOOK_FILE)
}

pub fn load(delivery_root: &Path) -> Result<Option<Book>, AppError> {
    let path = book_path(delivery_root);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(AppError::io(messages::text("ui.workbench.book.500", &[]))
                .with_detail(format!("{}：{e}", path.display())))
        }
    };
    let book: Book = serde_json::from_slice(&bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.workbench.book.501", &[]))
            .with_detail(format!("{}：{e}", path.display()))
    })?;
    if book.tag_schema != BOOK_SCHEMA {
        return Err(AppError::corrupted(messages::text(
            "ui.workbench.book.502",
            &[
                ("v1", &book.tag_schema.to_string()),
                ("v2", &BOOK_SCHEMA.to_string()),
            ],
        )));
    }
    if book.catalog_id.trim().is_empty() {
        return Err(AppError::corrupted(messages::text(
            "ui.workbench.book.503",
            &[],
        )));
    }
    Ok(Some(book))
}

pub fn save(delivery_root: &Path, book: &Book) -> Result<(), AppError> {
    let text = serde_json::to_string_pretty(book).map_err(|e| {
        AppError::internal(messages::text("ui.workbench.book.504", &[])).with_detail(e.to_string())
    })?;
    atomic_write(&book_path(delivery_root), format!("{text}\n").as_bytes())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    NoBook,
    InSync(Book),
    Stale(Book),
}

pub fn inspect(delivery_root: &Path, catalog_file: &str) -> Result<State, AppError> {
    let Some(book) = load(delivery_root)? else {
        return Ok(State::NoBook);
    };
    let bytes = std::fs::read(delivery_root.join(catalog_file)).unwrap_or_default();
    Ok(if book.matches_catalog(&bytes) {
        State::InSync(book)
    } else {
        State::Stale(book)
    })
}

/// 目录 JSON 里的最新 Tag —— 按**版本身份**（语义版本 > 旧日期版本）取最大，
/// 不拿字符串字典序（`0.0.6.5` 字典序会压过 `0.0.20.0`）。
pub fn tag_of_catalog(text: &str) -> Result<Option<String>, AppError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| {
        AppError::corrupted("目录 catalog.json 不是合法 JSON").with_detail(e.to_string())
    })?;
    Ok(value
        .get("assetReleases")
        .and_then(serde_json::Value::as_array)
        .and_then(|a| {
            a.iter()
                .filter_map(|r| {
                    let tag = r.get("tag").and_then(serde_json::Value::as_str)?;
                    if tag.is_empty() {
                        return None;
                    }
                    let version = r
                        .get("version")
                        .and_then(serde_json::Value::as_str)
                        .or_else(|| {
                            tag.strip_prefix("preset-v")
                                .or_else(|| tag.strip_prefix("slicer-"))
                        })
                        .unwrap_or(tag);
                    Some((tag, version))
                })
                .max_by(|a, b| crate::runtime::asset_release::compare_versions_any(a.1, b.1))
                .map(|(tag, _)| tag.to_owned())
        }))
}

/// **下一次正式发布将写入的行级 Tag**：保留旧账本历史，新系列从当前客户端版本基准起
/// 与目录资产批次版本对齐（`preset-v0.0.20.N`），不再回退旧的 `preset-v0.0.1.0`。
///
/// ★ 定号依据只有**当前分支盘上的账本 + 目录索引**，不依赖 `origin/main`
/// （功能分支是正常发布分支，不需要先合并 main 才能定下一版本）。
/// 无任何目录/账本信号时返回 `None`（真正未知，不编一个号）。
pub fn next_publish_tag(delivery_root: &Path) -> Option<String> {
    release_plan(delivery_root).and_then(|s| s.next_publish_tag)
}

/// **统一发布派生**（账本 + 盘上目录 → 变更分类 + 下一号）：发布事务 / 预演 / 审计
/// 都从这里读，禁止各处自己判断「参数类还是资源类」。
pub fn release_plan(delivery_root: &Path) -> Option<super::release_state::ReleaseState> {
    let book = load(delivery_root).ok().flatten();
    let raw = std::fs::read(delivery_root.join("catalog.json")).ok();
    let catalog = raw
        .as_deref()
        .and_then(|b| crate::runtime::Catalog::parse(b).ok());
    if book.is_none() && catalog.is_none() {
        return None;
    }
    Some(super::release_state::derive(
        book.as_ref(),
        catalog.as_ref(),
        raw.as_deref(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().expect("临时目录")
    }

    #[test]
    fn no_book_is_legal() {
        assert_eq!(load(tmp().path()).unwrap(), None);
    }

    #[test]
    fn corrupt_book_is_rejected() {
        let d = tmp();
        crate::fsx::atomic::atomic_write(&book_path(d.path()), b"{not json").unwrap();
        assert!(load(d.path()).is_err());
    }

    #[test]
    fn same_tag_same_digest_is_idempotent() {
        let mut b = Book::new_line(DEFAULT_LINE);
        assert!(b.record("preset-v0.19.1.0", "abc", "t1").unwrap());
        assert!(!b.record("preset-v0.19.1.0", "abc", "t2").unwrap());
        assert_eq!(b.entries.len(), 1);
    }

    #[test]
    fn same_tag_different_digest_is_rejected() {
        let mut b = Book::new_line(DEFAULT_LINE);
        b.record("preset-v0.19.1.0", "abc", "t1").unwrap();
        assert!(b.record("preset-v0.19.1.0", "def", "t2").is_err());
        assert_eq!(b.entries.len(), 1);
    }

    #[test]
    fn resource_revision_keeps_latest_preset_tag_and_is_idempotent() {
        let mut b = Book::new_line(DEFAULT_LINE);
        b.record("preset-v0.0.20.9", "preset-digest", "t9").unwrap();
        assert!(b.record_resource_revision("res-1", "t10"));
        assert!(!b.record_resource_revision("res-1", "t11"), "同摘要幂等");
        assert_eq!(b.latest_tag.as_deref(), Some("preset-v0.0.20.9"));
        assert_eq!(b.resource_revisions.len(), 1);
        let text = serde_json::to_string(&b).unwrap();
        let back: Book = serde_json::from_str(&text).unwrap();
        assert_eq!(back, b);
        /* 老账本（没有 resourceRevisions 字段）照常能读 */
        let old: Book = serde_json::from_str(
            r#"{"tagSchema":2,"catalogId":"support-ease","latestTag":"preset-v0.0.20.9","entries":[],"catalogHash":""}"#,
        )
        .unwrap();
        assert!(old.resource_revisions.is_empty());
    }

    #[test]
    fn catalog_hash_governs_insync() {
        let d = tmp();
        let mut b = Book::new_line(DEFAULT_LINE);
        b.catalog_hash = sha256_hex(b"catalog bytes");
        save(d.path(), &b).unwrap();
        crate::fsx::atomic::atomic_write(&d.path().join("catalog.json"), b"catalog bytes").unwrap();
        assert!(matches!(
            inspect(d.path(), "catalog.json").unwrap(),
            State::InSync(_)
        ));
        crate::fsx::atomic::atomic_write(&d.path().join("catalog.json"), b"changed").unwrap();
        assert!(matches!(
            inspect(d.path(), "catalog.json").unwrap(),
            State::Stale(_)
        ));
    }

    #[test]
    fn tag_of_catalog_reads_asset_releases() {
        let json = r#"{"assetReleases":[{"tag":"preset-v0.19.1.8"},{"tag":"preset-v0.21.1.0"}]}"#;
        assert_eq!(
            tag_of_catalog(json).unwrap().as_deref(),
            Some("preset-v0.21.1.0")
        );
    }

    #[test]
    fn tag_of_catalog_ranks_semver_above_old_and_date_tags() {
        let json = r#"{"assetReleases":[
            {"tag":"preset-v0.0.6.5","version":"0.0.6.5"},
            {"tag":"slicer-20261219.2","version":"20261219.2"},
            {"tag":"preset-v0.0.20.0","version":"0.0.20.0"},
            {"tag":"slicer-20261218.9","version":"20261218.9"}
        ]}"#;
        assert_eq!(
            tag_of_catalog(json).unwrap().as_deref(),
            Some("preset-v0.0.20.0"),
            "MKP 语义版本排在最前，不被旧 0.0.6 或日期串的字典序误导"
        );
    }

    #[test]
    fn next_publish_tag_preserves_old_history_and_starts_new_series() {
        let d = tmp();
        let mut book = Book::new_line(DEFAULT_LINE);
        book.record("preset-v0.0.1.0", "old-digest", "2026-12-18T00:00:00Z")
            .unwrap();
        save(d.path(), &book).unwrap();

        let next = next_publish_tag(d.path()).expect("有账本信号");
        assert_eq!(next, "preset-v0.0.20.0", "旧系列不参与递增，新系列从 0 起");

        book.catalog_hash = "h1".to_owned();
        book.record(&next, "h1", "2026-12-19T00:00:00Z").unwrap();
        save(d.path(), &book).unwrap();
        let reloaded = load(d.path()).unwrap().unwrap();
        assert!(
            reloaded.entries.iter().any(|e| e.tag == "preset-v0.0.1.0"),
            "旧账本条目保留"
        );
        assert!(reloaded.entries.iter().any(|e| e.tag == "preset-v0.0.20.0"));
        assert_eq!(
            next_publish_tag(d.path()).as_deref(),
            Some("preset-v0.0.20.1"),
            "同一新系列内继续递增"
        );
    }

    #[test]
    fn next_publish_tag_uses_existing_unbooked_catalog_batch() {
        let d = tmp();
        let mut book = Book::new_line(DEFAULT_LINE);
        book.record("preset-v0.0.1.0", "old", "t1").unwrap();
        save(d.path(), &book).unwrap();
        let catalog = serde_json::json!({
            "catalogSchema": 1,
            "revision": "r1",
            "catalogId": "support-ease",
            "publishedAt": "2026-12-19T00:00:00Z",
            "files": [],
            "assetReleases": [{
                "assetKind": "mkp",
                "assetKey": "A1/FAST",
                "tag": "preset-v0.0.20.0",
                "version": "0.0.20.0",
                "commitSha": "c",
                "sha256": "s",
                "publishedAt": "2026-12-19T00:00:00Z"
            }]
        });
        crate::fsx::atomic::atomic_write(
            &d.path().join("catalog.json"),
            serde_json::to_vec(&catalog).unwrap().as_slice(),
        )
        .unwrap();
        assert_eq!(
            next_publish_tag(d.path()).as_deref(),
            Some("preset-v0.0.20.0"),
            "同步快照已生成的新批次 Tag，账本尚未记上时发布这一号而不是跳号"
        );
    }

    #[test]
    fn next_publish_tag_is_unknown_without_any_signal() {
        let d = tmp();
        assert_eq!(next_publish_tag(d.path()), None);
    }

    #[test]
    fn next_publish_tag_never_goes_backwards_when_catalog_lags() {
        let d = tmp();
        let base = crate::runtime::asset_release::current_release_base();
        let mut book = Book::new_line(DEFAULT_LINE);
        book.record(format!("preset-v{base}.1"), "h1", "t1")
            .unwrap();
        book.record(format!("preset-v{base}.5"), "h5", "t5")
            .unwrap();
        save(d.path(), &book).unwrap();
        /* 目录索引停在 .1 且文件内容已变 ⇒ next_batch_version 会算出 .2（旧号） */
        let catalog = serde_json::json!({
            "catalogSchema": 1,
            "revision": "r1",
            "catalogId": "support-ease",
            "publishedAt": "2026-12-20T00:00:00Z",
            "files": [{
                "kind": "mkp_preset",
                "fileName": "A1-fast.toml",
                "path": "delivery/mkp/presets/A1-fast.toml",
                "machineId": "A1",
                "versionId": "FAST",
                "sha256": "m-new"
            }],
            "assetReleases": [{
                "assetKind": "mkp",
                "assetKey": "A1/FAST",
                "tag": format!("preset-v{base}.1"),
                "version": format!("{base}.1"),
                "commitSha": "c",
                "sha256": "m-old",
                "publishedAt": "2026-12-20T00:00:00Z"
            }]
        });
        crate::fsx::atomic::atomic_write(
            &d.path().join("catalog.json"),
            serde_json::to_vec(&catalog).unwrap().as_slice(),
        )
        .unwrap();
        assert_eq!(
            next_publish_tag(d.path()).as_deref(),
            Some(format!("preset-v{base}.6").as_str()),
            "账本已到 .5 时目录算出的 .2 是旧号，必须继续递增到 .6，不能倒退回旧号"
        );
    }
}
