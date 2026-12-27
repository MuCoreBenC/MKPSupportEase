//! **发布身份的故障注入判据** —— `catalogId` / 正式 Tag / 内容 SHA。
//!
//! | # | 注入 | 期望 |
//! |---|---|---|
//! | F1 | 上次写到 catalog 就断了（账本 hash 落后） | `Stale`，待发布；不复用旧身份 |
//! | F2 | 身份闸遇到已登记 Tag | 同 Tag 异内容必须拒绝 |
//! | F3 | 换了发布线 | 闸拒 |
//! | F4 | 正常连发两次 | 两个 Tag 各自登记，摘要各代独立 |
//! | F5 | 内容没变的重发 | 幂等跳过，不追加条目 |
//! | F6 | 回滚（内容回到旧版） | 新 Tag 登记，摘要回到旧值 |
//! | F7 | 生成 / 预演 | 身份不变，不新登记 |
//! | F8 | 账本坏档 | `CORRUPTED`，不当空 |
//! | F9 | 同 Tag 内容变了 | 拒绝复用 |
//! | F10 | 目录 hash 超前账本 | 待发布，不算错代 |
//!
//! ★ 身份是 Tag，完整性是 SHA。这里测账本与闸，不碰真仓库、不连网。

#![cfg(test)]

use std::path::Path;

use super::publish_book::{self, Book, State};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("临时目录")
}

/// 写一份"发布出去的目录"（catalog.json）。tag 可选，老目录没有身份。
fn write_catalog(dir: &Path, tag: Option<&str>, revision: &str) -> Vec<u8> {
    let releases = match tag {
        Some(t) => format!(
            r#""assetReleases":[{{"tag":"{t}","sha256":"{revision}"}}],"catalogId":"support-ease","#
        ),
        None => String::new(),
    };
    let body = format!(
        r#"{{"catalogSchema":1,{releases}"revision":"{revision}","publishedAt":"2026-10-28T00:00:00Z","files":[]}}"#
    );
    let bytes = body.into_bytes();
    crate::fsx::atomic::atomic_write(&dir.join(super::delivery::NEW_CATALOG_FILE), &bytes).unwrap();
    bytes
}

/// 模拟账本登记一代：Tag + 内容摘要。
fn write_book(dir: &Path, tag: &str, digest: &str, catalog: &[u8]) {
    let mut book = publish_book::load(dir)
        .ok()
        .flatten()
        .unwrap_or_else(|| Book::new_line(publish_book::DEFAULT_LINE));
    book.catalog_hash = publish_book::sha256_hex(catalog);
    book.record(tag, digest, "2026-10-28T00:00:00Z").unwrap();
    publish_book::save(dir, &book).unwrap();
}

#[test]
fn f1_a_half_written_release_is_stale() {
    let dir = tmp();
    let catalog = write_catalog(dir.path(), Some("preset-v0.19.1.43"), "rev-43");
    write_book(dir.path(), "preset-v0.19.1.42", "rev-42", b"{}");
    assert!(
        matches!(
            publish_book::inspect(dir.path(), super::delivery::NEW_CATALOG_FILE).unwrap(),
            State::Stale(_)
        ),
        "账本 hash 对不上盘上目录 ⇒ 这一代没写完"
    );
    let book = publish_book::load(dir.path()).unwrap().unwrap();
    assert_eq!(book.latest_tag.as_deref(), Some("preset-v0.19.1.42"));
    drop(catalog);
}

#[test]
fn f2_same_tag_different_digest_is_refused() {
    let dir = tmp();
    let catalog = write_catalog(dir.path(), Some("preset-v0.19.1.50"), "rev-50");
    write_book(dir.path(), "preset-v0.19.1.50", "rev-50", &catalog);
    let state = publish_book::inspect(dir.path(), super::delivery::NEW_CATALOG_FILE).unwrap();
    assert!(matches!(state, State::InSync(_)));
    // 同 Tag 同摘要 ⇒ 闸放行（幂等）；同 Tag 异摘要 ⇒ 账本 record 拒绝。
    assert!(super::audit::assert_release_identity(
        &state,
        publish_book::DEFAULT_LINE,
        Some("preset-v0.19.1.50")
    )
    .is_ok());
    let mut book = publish_book::load(dir.path()).unwrap().unwrap();
    let err = book
        .record("preset-v0.19.1.50", "different-digest", "t2")
        .unwrap_err();
    assert_eq!(err.message_code.as_deref(), Some("E_PUBLISH_TAG_REUSE_001"));
}

#[test]
fn f3_the_identity_gate_refuses_another_release_line() {
    let dir = tmp();
    let catalog = write_catalog(dir.path(), Some("preset-v0.0.1.7"), "rev-7");
    write_book(dir.path(), "preset-v0.0.1.7", "rev-7", &catalog);
    let state = publish_book::inspect(dir.path(), super::delivery::NEW_CATALOG_FILE).unwrap();
    let err =
        super::audit::assert_release_identity(&state, "someone-else", Some("preset-v0.0.1.8"))
            .expect_err("换线必须被拒");
    assert!(err.message.contains("发布线"), "实测：{}", err.message);
}

#[test]
fn f3b_a_first_release_has_nothing_to_conflict_with() {
    assert!(super::audit::assert_release_identity(
        &State::NoBook,
        publish_book::DEFAULT_LINE,
        Some("preset-v0.0.1.1")
    )
    .is_ok());
}

#[test]
fn f4_two_real_releases_register_two_tags() {
    let dir = tmp();
    let mut book = Book::new_line(publish_book::DEFAULT_LINE);
    let c1 = write_catalog(dir.path(), Some("preset-v0.0.1.1"), "rev-a");
    assert!(book.record("preset-v0.0.1.1", "rev-a", "t1").unwrap());
    book.catalog_hash = publish_book::sha256_hex(&c1);
    publish_book::save(dir.path(), &book).unwrap();
    let c2 = write_catalog(dir.path(), Some("preset-v0.0.1.2"), "rev-b");
    let mut book = publish_book::load(dir.path()).unwrap().unwrap();
    assert!(book.record("preset-v0.0.1.2", "rev-b", "t2").unwrap());
    book.catalog_hash = publish_book::sha256_hex(&c2);
    publish_book::save(dir.path(), &book).unwrap();
    let book = publish_book::load(dir.path()).unwrap().unwrap();
    assert_eq!(book.entries.len(), 2);
    assert_eq!(book.latest_tag.as_deref(), Some("preset-v0.0.1.2"));
    assert_ne!(
        book.entries[0].content_digest,
        book.entries[1].content_digest
    );
}

#[test]
fn f5_a_republish_without_changes_is_idempotent() {
    let dir = tmp();
    let catalog = write_catalog(dir.path(), Some("preset-v0.0.1.5"), "rev-same");
    write_book(dir.path(), "preset-v0.0.1.5", "rev-same", &catalog);
    let before = std::fs::read(dir.path().join(super::delivery::NEW_CATALOG_FILE)).unwrap();
    let mut book = publish_book::load(dir.path()).unwrap().unwrap();
    assert!(
        !book.record("preset-v0.0.1.5", "rev-same", "t2").unwrap(),
        "同 Tag 同摘要 ⇒ 幂等"
    );
    let after = std::fs::read(dir.path().join(super::delivery::NEW_CATALOG_FILE)).unwrap();
    assert_eq!(before, after, "幂等不许改目录");
    assert_eq!(book.entries.len(), 1);
}

#[test]
fn f6_a_rollback_is_a_new_tag_with_an_older_digest() {
    let dir = tmp();
    let c1 = write_catalog(dir.path(), Some("preset-v0.0.1.1"), "rev-X");
    write_book(dir.path(), "preset-v0.0.1.1", "rev-X", &c1);
    let c2 = write_catalog(dir.path(), Some("preset-v0.0.1.2"), "rev-Y");
    write_book(dir.path(), "preset-v0.0.1.2", "rev-Y", &c2);
    let c3 = write_catalog(dir.path(), Some("preset-v0.0.1.3"), "rev-X");
    write_book(dir.path(), "preset-v0.0.1.3", "rev-X", &c3);
    let book = publish_book::load(dir.path()).unwrap().unwrap();
    assert_eq!(book.latest_tag.as_deref(), Some("preset-v0.0.1.3"));
    assert_eq!(
        book.entries.last().unwrap().content_digest,
        "rev-X",
        "内容摘要回到旧值 = 回滚"
    );
}

#[test]
fn f7_generating_never_invents_a_tag() {
    let dir = tmp();
    let cat9 = write_catalog(dir.path(), Some("preset-v0.0.1.9"), "rev-9");
    write_book(dir.path(), "preset-v0.0.1.9", "rev-9", &cat9);
    let inherited = super::delivery::PublishIdentity::inherit_from(dir.path());
    assert_eq!(
        inherited.tag.as_deref(),
        Some("preset-v0.0.1.9"),
        "生成沿用旧身份，不新登记"
    );
    assert_eq!(
        publish_book::load(dir.path())
            .unwrap()
            .unwrap()
            .entries
            .len(),
        1
    );
}

#[test]
fn f7b_generating_never_invents_an_identity() {
    let dir = tmp();
    write_catalog(dir.path(), None, "rev-old");
    assert_eq!(
        super::delivery::PublishIdentity::inherit_from(dir.path()),
        super::delivery::PublishIdentity::default(),
        "老目录没有身份 ⇒ 不猜"
    );
}

#[test]
fn f8_a_broken_ledger_is_corrupted_never_empty() {
    let dir = tmp();
    write_catalog(dir.path(), Some("preset-v0.0.1.12"), "rev-12");
    crate::fsx::atomic::atomic_write(
        &dir.path().join(publish_book::BOOK_FILE),
        b"{ this is not json",
    )
    .unwrap();
    let err = publish_book::load(dir.path()).expect_err("坏账本必须报错");
    assert_eq!(err.code, crate::error::ErrorCode::Corrupted);
    assert!(publish_book::inspect(dir.path(), super::delivery::NEW_CATALOG_FILE).is_err());
}

#[test]
fn f9_same_tag_different_digest_is_rejected() {
    let mut book = Book::new_line(publish_book::DEFAULT_LINE);
    assert!(book.record("preset-v0.0.1.8", "digest-A", "t1").unwrap());
    let err = book
        .record("preset-v0.0.1.8", "digest-B", "t2")
        .unwrap_err();
    assert_eq!(err.message_code.as_deref(), Some("E_PUBLISH_TAG_REUSE_001"));
    assert_eq!(book.entries.len(), 1, "拒绝时不得留下半条记录");
}

#[test]
fn f10_a_catalog_that_outran_the_book_is_pending_publish() {
    let dir = tmp();
    write_catalog(dir.path(), Some("preset-v0.0.1.43"), "rev-43");
    write_book(dir.path(), "preset-v0.0.1.42", "rev-42", b"{}");
    let plan = super::audit::identity_plan(dir.path());
    assert!(plan.pending_publish, "hash 对不上 ⇒ 生成过还没发布");
    assert!(!plan.ledger_out_of_step, "不是错代");
}

/// **资源类发布不占预设批次号（2026-12-22）**：
/// 没有新预设 Tag 的身份（`new_resource`）落盘时，账本只追加一条资源修订摘要；
/// `latestTag` 保持上一个预设批次；目录与账本仍判同一代；同摘要再记幂等。
#[test]
fn f11_resource_publish_records_revision_without_bumping_preset_tag() {
    let dir = tmp();
    let delivery = dir.path().join("delivery");
    std::fs::create_dir_all(&delivery).unwrap();
    let cat = crate::runtime::Catalog {
        catalog_id: Some(publish_book::DEFAULT_LINE.to_owned()),
        revision: "rev-old".to_owned(),
        published_at: Some("2026-10-28T00:00:00Z".to_owned()),
        ..Default::default()
    };
    let old_text = cat.to_pretty_json().unwrap();
    crate::fsx::atomic::atomic_write(
        &delivery.join(super::delivery::NEW_CATALOG_FILE),
        old_text.as_bytes(),
    )
    .unwrap();
    let mut old_book = Book::new_line(publish_book::DEFAULT_LINE);
    old_book.catalog_hash = publish_book::sha256_hex(old_text.as_bytes());
    old_book
        .record("preset-v0.0.20.9", "rev-old", "2026-10-28T00:00:00Z")
        .unwrap();
    publish_book::save(&delivery, &old_book).unwrap();

    let plan = super::delivery::PublishPlan {
        catalog: cat,
        manifest: serde_json::json!({"manifestVersion":3}),
        identity: super::delivery::PublishIdentity::new_resource(publish_book::DEFAULT_LINE),
        assets_copied: 0,
        presets: 0,
        files: 0,
        revision: "rev-new".to_owned(),
        commit_sha: Some("abc".to_owned()),
        index_batch: super::release_index::IndexLine {
            schema: super::release_index::INDEX_LINE_SCHEMA,
            kind: "resources".to_owned(),
            tag: None,
            published_at: "2026-10-28T00:00:00Z".to_owned(),
            commit_sha: "abc".to_owned(),
            releases: Vec::new(),
        },
    };
    plan.write(&delivery).unwrap();
    let book = publish_book::load(&delivery).unwrap().unwrap();
    assert_eq!(
        book.latest_tag.as_deref(),
        Some("preset-v0.0.20.9"),
        "资源修订不推进预设批次号"
    );
    assert_eq!(book.resource_revisions.len(), 1);
    assert_eq!(book.resource_revisions[0].content_digest, book.catalog_hash);
    assert!(
        matches!(
            publish_book::inspect(&delivery, super::delivery::NEW_CATALOG_FILE).unwrap(),
            State::InSync(_)
        ),
        "资源修订后目录仍判已封版"
    );
    /* 同一资源摘要再记幂等 */
    let mut b2 = publish_book::load(&delivery).unwrap().unwrap();
    assert!(!b2.record_resource_revision(b2.catalog_hash.clone(), "t2"));
    assert_eq!(b2.resource_revisions.len(), 1);
}
