//! **发布账本** —— `preset-data/production/delivery/publish-tag.json`：这条线发过哪些 Tag。
//!
//! ```text
//! { "tagSchema": 2, "catalogId": "support-ease", "latestTag": "preset-v0.19.1.8",
//!   "entries": [ { "tag": "...", "contentDigest": "<sha256>", "publishedAt": "..." } ],
//!   "catalogHash": "<catalog.json 全文 sha256>",
//!   "commitSha": "<上一代目录落库的提交>" }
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
    #[serde(default)]
    pub catalog_hash: String,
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

pub const MAIN_REF: &str = "main";
pub const MAIN_CATALOG_REL: &str = "preset-data/production/delivery/catalog.json";

/// 远端主分支那份目录的最新正式 Tag。
pub fn main_line_tag(git: &super::git::Git, branch: &str) -> Result<Option<String>, AppError> {
    let Some(text) = git.file_at(&format!("origin/{branch}"), MAIN_CATALOG_REL)? else {
        return Ok(None);
    };
    tag_of_catalog(&text)
}

/// 目录 JSON 里的最新 Tag（assetReleases[].tag 字典序最大）。
pub fn tag_of_catalog(text: &str) -> Result<Option<String>, AppError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| {
        AppError::corrupted("主分支那份 catalog.json 不是合法 JSON").with_detail(e.to_string())
    })?;
    Ok(value
        .get("assetReleases")
        .and_then(serde_json::Value::as_array)
        .and_then(|a| {
            a.iter()
                .filter_map(|r| r.get("tag").and_then(serde_json::Value::as_str))
                .filter(|t| !t.is_empty())
                .max()
                .map(str::to_owned)
        }))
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
}
