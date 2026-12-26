//! 更新检查：本地目录 vs 远端目录（两端共用契约的直接消费者）。
//!
//! # 契约是什么
//!
//! 工作台发布（`wb_publish`）把 `dist/catalog.json` 与交付文件一起产出——
//! 与客户端首屏读的那份 [`super::Catalog`] **同一个类型、同一个 schema、同一套指纹**。
//! 所以"检查更新"看两件事：`revision`（内容）与 正式 Tag（发布身份）——
//! 任一前进都算有新目录。**只看 revision 会漏掉"只盖身份、不动字节"的那次发布**
//! （第 1 号就是这种，客户端因此一直拿着没有身份的旧目录）。
//! 这是[`super::delivery::Source`]（拿文件）之外的第二半个远端口子：拿**清单**。
//! 真云端来了，manifest 字节从网络来，这条比较逻辑一行不改。
//!
//! # 更新的应用不在这里
//!
//! 应用 = [`super::release::release_bytes`]（旧目录归档、新目录生效）+
//! 对 Stale 文件重跑 [`super::delivery::deliver`]（旧文件归档、新文件落盘）。
//! 全是既有管道，没有第三条更新路径。

use super::structure;
use super::Catalog;

#[derive(Debug)]
pub struct RemoteUpdate {
    pub up_to_date: bool,
    pub local_revision: String,
    pub remote_revision: String,
    /// 本构建能不能读这一代远端目录（**能力优先、版本兜底**，见 [`structure::can_read`]）。
    ///
    /// ★ 它与 `up_to_date` 回答的是**两件不同的事**：
    /// - `up_to_date` = "远端有没有新目录"（比指纹）
    /// - `readable`   = "这一代我读不读得懂"（比结构能力）
    ///
    /// 混成一句话，用户就既不知道"是不是该等更新"，也不知道"要不要升级客户端"。
    pub readable: bool,
}

/// 比较本地与远端。指纹一致 **且发布身份没有前进** = 已是最新。
///
/// 两个来源都必须看（2026-10-29 修正）：
/// - **内容**：多出新文件、少了文件、换了字节 ⇒ `revision` 变化；
/// - **发布身份**：`catalogId` / 正式 Tag 前进 ⇒ 也是一代新目录，**哪怕内容一字未变**。
///
/// ★ 只看 `revision` 会漏掉"只盖身份、不动内容"的那次发布（第 1 号就是这种）：
///   `revision` 刻意不含身份（[`super::catalog`] 模块头），于是客户端永远拿不到
///   带 `catalogId` / 正式 Tag 的目录，每份文件都被判成"版本关系未知" ——
///   作者 2026-10-29 真机上撞到的死循环就是这个。
///
/// 顺带答一件**独立**的事：这一代远端目录本构建读不读得懂（`readable`）。
/// 判定只写在 [`structure::can_read`] 一处 —— 这里不重复实现"什么算读得懂"。
pub fn check(local: &Catalog, remote: &Catalog) -> RemoteUpdate {
    RemoteUpdate {
        up_to_date: !is_newer_generation(local, remote),
        local_revision: local.revision.clone(),
        remote_revision: remote.revision.clone(),
        readable: structure::can_read(
            &remote.structure_signature,
            remote.min_client_version.as_deref(),
        ),
    }
}

/// 远端这一代比本机手里那份"更靠后"吗。
///
/// 两种"更靠后"：内容变了（`revision` 不同），或正式 Tag 集合变了（同内容重发新一代）。
/// 发布线的口径与 `runtime::local::based_on` 一致：
/// - 远端没有 Tag ⇒ 没发布过，不构成"新目录"（不许因此反复惊动用户）；
/// - 两条**不同的线**不比 Tag（各自发布各自的）；
/// - 本机没有 Tag ⇒ 老目录 / 随包 bootstrap，远端有 Tag 就是换了一代。
fn is_newer_generation(local: &Catalog, remote: &Catalog) -> bool {
    if local.revision != remote.revision {
        return true;
    }
    /* 开发快照身份不进 revision（它是发布元数据，不是内容）。
    只有完整 SHA 能当身份：远端完整、本地摘要/无 ⇒ 换代；
    两端完整且不同 ⇒ 换代；远端摘要 ⇒ 不据此换代，避免把身份降级。 */
    fn full(raw: Option<&String>) -> Option<&str> {
        let s = raw?;
        let sha = s.strip_prefix("dev-rev-").unwrap_or(s.as_str());
        super::asset_release::is_full_sha(sha).then_some(sha)
    }
    if let Some(theirs) = full(remote.development_revision.as_ref()) {
        if full(local.development_revision.as_ref()) != Some(theirs) {
            return true;
        }
    }
    if let (Some(mine), Some(theirs)) = (&local.catalog_id, &remote.catalog_id) {
        if mine != theirs {
            return false;
        }
    }
    let local_tags = local.asset_tags();
    let remote_tags = remote.asset_tags();
    if remote_tags.is_empty() {
        return false;
    }
    local_tags != remote_tags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(revision: &str) -> Catalog {
        Catalog {
            catalog_schema: super::super::catalog::CATALOG_SCHEMA,
            revision: revision.to_owned(),
            ..Catalog::default()
        }
    }

    /// 造一份带正式 Tag 的目录（身份 = asset_releases[].tag）
    fn with_tag(mut c: Catalog, tag: &str) -> Catalog {
        c.asset_releases
            .push(crate::runtime::catalog::AssetRelease {
                asset_kind: crate::runtime::catalog::AssetKind::Mkp,
                asset_key: "A1/fast".to_owned(),
                field_manifest: None,
                source_path: None,
                size: None,
                target_client_versions: Vec::new(),
                content_kind: String::new(),
                required_fields: Vec::new(),
                tag: tag.to_owned(),
                commit_sha: "c".to_owned(),
                version: tag.trim_start_matches("preset-v").to_owned(),
                base_client_version: None,
                compatibility: None,
                sha256: "d".to_owned(),
                client_version_range: None,
                required_structure_signature: None,
                status: crate::runtime::catalog::ReleaseStatus::Active,
                published_at: "2026-01-01T00:00:00Z".to_owned(),
            });
        c
    }

    #[test]
    fn same_revision_is_up_to_date() {
        let r = check(&catalog("aaa"), &catalog("aaa"));
        assert!(r.up_to_date);
        assert_eq!(r.local_revision, "aaa");
    }

    #[test]
    fn different_revision_means_update_available() {
        let r = check(&catalog("aaa"), &catalog("bbb"));
        assert!(!r.up_to_date);
        assert_eq!(r.remote_revision, "bbb");
    }

    #[test]
    fn full_dev_revision_advances_but_digest_does_not() {
        let full = "dev-rev-a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        let other = "dev-rev-0b60b3d8a7eaa8f8ccae9960f512dc49504df8eb";
        let short = "dev-rev-3875878dc706";

        let local = Catalog {
            development_revision: Some(short.to_owned()),
            ..catalog("same")
        };
        let remote = Catalog {
            development_revision: Some(full.to_owned()),
            ..catalog("same")
        };
        assert!(!check(&local, &remote).up_to_date, "摘要→完整 SHA 是换代");

        let local = Catalog {
            development_revision: Some(full.to_owned()),
            ..catalog("same")
        };
        let remote = Catalog {
            development_revision: Some(other.to_owned()),
            ..catalog("same")
        };
        assert!(!check(&local, &remote).up_to_date, "完整 SHA 变化是换代");

        let local = Catalog {
            development_revision: Some(full.to_owned()),
            ..catalog("same")
        };
        let remote = Catalog {
            development_revision: Some(short.to_owned()),
            ..catalog("same")
        };
        assert!(
            check(&local, &remote).up_to_date,
            "完整→摘要不是升级，不许降级"
        );

        let local = Catalog {
            development_revision: Some(full.to_owned()),
            ..catalog("same")
        };
        let remote = Catalog {
            development_revision: Some(full.to_owned()),
            ..catalog("same")
        };
        assert!(check(&local, &remote).up_to_date, "同一完整 SHA 不换代");
    }

    /// ★ **`readable` 与"有没有更新"是两件事**：指纹不同（有更新）但结构读不懂时，
    /// `up_to_date == false` 且 `readable == false` —— 两个字段各自答各的，不许互相覆盖。
    #[test]
    fn the_update_check_reports_readability() {
        let readable = Catalog {
            revision: "bbb".to_owned(),
            structure_signature: structure::SUPPORTED_SIGNATURES[0].to_owned(),
            ..catalog("aaa")
        };
        let r = check(&catalog("aaa"), &readable);
        assert!(!r.up_to_date, "指纹不同 = 有新目录");
        assert!(r.readable, "签名命中 = 读得懂");

        let unreadable = Catalog {
            revision: "ccc".to_owned(),
            structure_signature: "ffffffffffffffff".to_owned(),
            min_client_version: Some("99.0.0".to_owned()),
            ..catalog("aaa")
        };
        let r = check(&catalog("aaa"), &unreadable);
        assert!(!r.up_to_date);
        assert!(!r.readable, "签名不命中且版本不够 = 读不懂");
    }

    /// ★ **同内容的新 Tag 也是一代新目录**：只盖 Tag、不动一个字节，
    /// 若只看 `revision`，客户端永远发现不了它。
    #[test]
    fn a_new_release_tag_is_an_update_even_when_the_bytes_are_the_same() {
        let local = catalog("aaa"); // 老目录：没有 Tag
        let remote = with_tag(catalog("aaa"), "preset-v0.19.1.1");
        assert!(
            !check(&local, &remote).up_to_date,
            "本机没有 Tag、远端有 = 换了一代"
        );
    }

    /// 同一代（同线、同 Tag、同内容）⇒ 已是最新，不许每次启动都重拉一遍
    #[test]
    fn the_same_release_tag_is_up_to_date() {
        let same = with_tag(catalog("aaa"), "preset-v0.19.1.1");
        assert!(check(&same, &same).up_to_date);
    }

    /// 同一条线上 Tag 前进（内容没变）⇒ 有新目录
    #[test]
    fn a_forward_release_tag_on_the_same_line_is_an_update() {
        let local = with_tag(catalog("aaa"), "preset-v0.19.1.1");
        let remote = with_tag(catalog("aaa"), "preset-v0.19.1.2");
        assert!(!check(&local, &remote).up_to_date);
    }

    /// 远端没有 Tag（从没发布过）⇒ 不构成"新目录"，不许凭空惊动
    #[test]
    fn an_unpublished_remote_is_not_an_update() {
        let local = with_tag(catalog("aaa"), "preset-v0.19.1.1");
        assert!(check(&local, &catalog("aaa")).up_to_date);
    }

    /// 不是同一条发布线 ⇒ Tag 没有可比性（各自发各自的）
    #[test]
    fn another_lines_tag_does_not_count() {
        let local = Catalog {
            catalog_id: Some("support-ease".to_owned()),
            ..with_tag(catalog("aaa"), "preset-v0.19.1.1")
        };
        let remote = Catalog {
            catalog_id: Some("someone-else".to_owned()),
            ..with_tag(catalog("aaa"), "preset-v9.9.9.9")
        };
        assert!(check(&local, &remote).up_to_date);
    }
}
