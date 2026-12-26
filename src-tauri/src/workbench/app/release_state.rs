//! **预设发布统一状态机与派生**（2026-12-20）。
//!
//! 只有正式发布才封版：账本 `publish-tag.json` 是**已发布历史**的唯一权威；
//! 草稿/生成阶段（`generate`）只改内容、不推进版本号，也不新增正式发布条目。
//!
//! 本模块把所有“下一号是什么 / 当前处于哪个阶段”的推导集中到一处，供
//! `publish_book::next_publish_tag`、发布预演与发布事务共用，禁止调用方自己
//! 再按 catalog 或账本分别 `+1`。
//!
//! 规则：
//! 1. 已封版历史 = 账本里的 entries + latestTag（若账本不存在，则兼容地把目录里已有
//!    正式条目当作历史，避免对无账本旧数据重复用号）。
//! 2. 若目录里出现**未入账**的候选 Tag，且它正好等于“账本历史的下一号”，发布时就
//!    封这个候选号（支持“在 .2 上改、没发布，发布仍是 .2”的草稿场景）。
//! 3. 其余情况下一号 = 账本历史里同基准系列的最大第四段 +1；**永不倒退、永不复用**。
//! 4. 账本不存在且目录也没有任何历史 Tag 时，下一号未知（`None`），不凭空编造。

use super::publish_book::Book;
use crate::runtime::asset_release::{compare_versions_any, next_line_tag};
use crate::runtime::catalog::Catalog;

/// 当前盘面所处的发布阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleasePhase {
    /// 既没有账本，也没有任何目录历史。
    NoHistory,
    /// 有账本，且目录字节与账本 catalogHash 完全一致：已发布、无草稿改动。
    Clean,
    /// 有账本，但目录与已发布那一代不一致（有未发布的草稿改动）。
    Draft,
}

/// **本次发布的机械分类**（统一派生，所有消费方只读这一份）：
///
/// - `Params`：MKP 预设内容有变化（[`crate::runtime::asset_release::mkp_content_changed`]）
///   ⇒ 分配下一个 `preset-v{base}.{n}`，账本追加正常条目；
/// - `Resources`：本轮只动了资源（引导图 / 教程 / 资产 / 切片器配置等）⇒ 放行，
///   不占预设批次号，账本记一条资源修订摘要；
/// - `None`：盘上这一代与已发布那一代逐字节相同（事务会判 `NoChange`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseChange {
    None,
    Params,
    Resources,
}

impl ReleaseChange {
    pub fn as_str(self) -> &'static str {
        match self {
            ReleaseChange::None => "none",
            ReleaseChange::Params => "params",
            ReleaseChange::Resources => "resources",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseState {
    pub phase: ReleasePhase,
    /// 本次发布按内容机械分类出来的类别。
    pub change: ReleaseChange,
    /// 已封版历史（账本 entries + latestTag；无账本时退化为目录已有 Tag）。
    pub sealed_tags: Vec<String>,
    /// 已封版历史里最新的 Tag（按版本语义比较，不按字典序）。
    pub latest_published: Option<String>,
    /// 目录里未入账、且正好等于下一号的候选（草稿沿用中的版本）。
    pub draft_candidate: Option<String>,
    /// 下一次参数类发布将使用的号；没有任何信号时为 None。
    /// （资源类发布不占用这个号 —— 见 [`ReleaseState::planned_tag_for`]。）
    pub next_publish_tag: Option<String>,
}

impl ReleaseState {
    /// 本次发布**实际会写入的预设批次号**：只有参数类才分配；资源类 / 无变化返回 `None`。
    pub fn planned_tag(&self) -> Option<&str> {
        match self.change {
            ReleaseChange::Params => self.next_publish_tag.as_deref(),
            _ => None,
        }
    }
}

fn max_tag<'a>(tags: impl IntoIterator<Item = &'a str>) -> Option<String> {
    tags.into_iter()
        .filter(|t| !t.is_empty())
        .max_by(|a, b| {
            compare_versions_any(
                a.trim_start_matches("preset-v"),
                b.trim_start_matches("preset-v"),
            )
        })
        .map(|t| t.to_owned())
}

/// 纯派生：输入账本、目录与目录原始字节，输出统一发布状态。
///
/// * `book`：账本（不存在传 `None`）
/// * `catalog`：当前目录（不存在/解析失败传 `None`）
/// * `catalog_bytes`：当前目录原始字节（用于判断账本是否与目录同一代；不传则无法判 Clean）
pub fn derive(
    book: Option<&Book>,
    catalog: Option<&Catalog>,
    catalog_bytes: Option<&[u8]>,
) -> ReleaseState {
    let mut sealed_tags: Vec<String> = Vec::new();
    if let Some(book) = book {
        for e in &book.entries {
            if !e.tag.is_empty() && !sealed_tags.contains(&e.tag) {
                sealed_tags.push(e.tag.clone());
            }
        }
        if let Some(t) = &book.latest_tag {
            if !t.is_empty() && !sealed_tags.contains(t) {
                sealed_tags.push(t.clone());
            }
        }
    }
    let catalog_tags: Vec<String> = catalog
        .map(|c| {
            c.asset_releases
                .iter()
                .map(|r| r.tag.clone())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();

    /* 没有账本时把目录已有 Tag 当作历史（兼容旧盘面），避免重复用号。 */
    if book.is_none() {
        for t in &catalog_tags {
            if !sealed_tags.contains(t) {
                sealed_tags.push(t.clone());
            }
        }
    }

    let has_signal = book.is_some() || catalog.is_some();
    let latest_published = max_tag(sealed_tags.iter().map(String::as_str));

    let next_from_sealed = if has_signal {
        let next = next_line_tag(sealed_tags.iter().map(String::as_str));
        Some(next)
    } else {
        None
    };

    /* 目录里有未入账、且正好是“账本下一号”的候选：允许发布时封这个草稿号。 */
    let draft_candidate = if book.is_some() {
        let mut unbooked: Vec<&String> = catalog_tags
            .iter()
            .filter(|t| !sealed_tags.contains(t))
            .collect();
        unbooked.sort_by(|a, b| {
            compare_versions_any(
                a.trim_start_matches("preset-v"),
                b.trim_start_matches("preset-v"),
            )
        });
        unbooked
            .last()
            .filter(|cand| next_from_sealed.as_deref() == Some(cand.as_str()))
            .map(|s| (*s).clone())
    } else {
        None
    };

    let next_publish_tag = draft_candidate.clone().or(next_from_sealed);

    let phase = match (book, catalog) {
        (None, None) => ReleasePhase::NoHistory,
        (None, Some(_)) => ReleasePhase::Draft,
        (Some(b), Some(_)) => match catalog_bytes {
            Some(bytes) if b.matches_catalog(bytes) => ReleasePhase::Clean,
            _ => ReleasePhase::Draft,
        },
        (Some(_), None) => ReleasePhase::Draft,
    };

    let change = match (phase, catalog) {
        (ReleasePhase::Draft, Some(c)) => {
            if crate::runtime::asset_release::mkp_content_changed(c) {
                ReleaseChange::Params
            } else {
                ReleaseChange::Resources
            }
        }
        (ReleasePhase::Draft, None) => ReleaseChange::Resources,
        _ => ReleaseChange::None,
    };

    ReleaseState {
        phase,
        change,
        sealed_tags,
        latest_published,
        draft_candidate,
        next_publish_tag,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::catalog::AssetRelease;

    fn mkp(tag: &str, version: &str, key: &str, sha: &str) -> AssetRelease {
        crate::runtime::asset_release::make_release(
            crate::runtime::catalog::AssetKind::Mkp,
            key,
            version,
            tag,
            "c",
            sha,
            "t",
            Some("0.0.20".to_owned()),
            None,
        )
    }

    #[test]
    fn draft_keeps_next_number_until_published() {
        let base = crate::runtime::asset_release::current_release_base();
        let mut book = Book::new_line("support-ease");
        book.record(format!("preset-v{base}.2"), "d2", "t2")
            .unwrap();
        let cat = Catalog {
            asset_releases: vec![mkp(
                &format!("preset-v{base}.2"),
                &format!("{base}.2"),
                "A1/FAST",
                "new",
            )],
            ..Default::default()
        };
        let st = derive(Some(&book), Some(&cat), Some(b"draft-bytes"));
        assert_eq!(st.phase, ReleasePhase::Draft);
        assert_eq!(
            st.latest_published.as_deref(),
            Some(format!("preset-v{base}.2").as_str())
        );
        assert_eq!(
            st.next_publish_tag.as_deref(),
            Some(format!("preset-v{base}.3").as_str()),
            "已发布 .2 后，草稿只能继续到 .3，不能复用 .2"
        );
    }

    #[test]
    fn unbooked_catalog_candidate_is_sealed_if_it_is_exactly_next() {
        let base = crate::runtime::asset_release::current_release_base();
        let mut book = Book::new_line("support-ease");
        book.record(format!("preset-v{base}.1"), "d1", "t1")
            .unwrap();
        let cat = Catalog {
            asset_releases: vec![mkp(
                &format!("preset-v{base}.2"),
                &format!("{base}.2"),
                "A1/FAST",
                "draft",
            )],
            ..Default::default()
        };
        let st = derive(Some(&book), Some(&cat), None);
        assert_eq!(
            st.draft_candidate.as_deref(),
            Some(format!("preset-v{base}.2").as_str())
        );
        assert_eq!(
            st.next_publish_tag.as_deref(),
            Some(format!("preset-v{base}.2").as_str())
        );
    }

    #[test]
    fn stale_unbooked_catalog_tag_is_never_reused() {
        let base = crate::runtime::asset_release::current_release_base();
        let mut book = Book::new_line("support-ease");
        book.record(format!("preset-v{base}.1"), "d1", "t1")
            .unwrap();
        book.record(format!("preset-v{base}.5"), "d5", "t5")
            .unwrap();
        let cat = Catalog {
            asset_releases: vec![mkp(
                &format!("preset-v{base}.2"),
                &format!("{base}.2"),
                "A1/FAST",
                "old",
            )],
            ..Default::default()
        };
        let st = derive(Some(&book), Some(&cat), None);
        assert_eq!(
            st.next_publish_tag.as_deref(),
            Some(format!("preset-v{base}.6").as_str()),
            "目录里落后的 .2 不能覆盖 .5 之后的发布，必须继续递增"
        );
    }

    #[test]
    fn clean_phase_when_catalog_bytes_match_ledger_hash() {
        let bytes = b"hash";
        let book = Book {
            catalog_hash: super::super::publish_book::sha256_hex(bytes),
            ..Book::new_line("support-ease")
        };
        let cat = Catalog::default();
        let st = derive(Some(&book), Some(&cat), Some(bytes));
        assert_eq!(st.phase, ReleasePhase::Clean);
        assert_eq!(st.change, ReleaseChange::None);
        assert_eq!(st.planned_tag(), None, "没有变化就不分配批次号");
    }

    fn preset_file(key: (&str, &str), sha: &str) -> crate::runtime::catalog::CatalogFile {
        let mut f = crate::runtime::catalog::CatalogFile::new(
            crate::runtime::catalog::kind::PRESET,
            format!("delivery/mkp/presets/{}-{}.toml", key.0, key.1),
            format!("{}-{}.toml", key.0, key.1),
        );
        f.machine_id = key.0.to_owned();
        f.version_id = key.1.to_owned();
        f.sha256 = Some(sha.to_owned());
        f
    }

    fn guide_file(sha: &str) -> crate::runtime::catalog::CatalogFile {
        let mut f =
            crate::runtime::catalog::CatalogFile::new("guide", "assets/guides/x.webp", "x.webp");
        f.sha256 = Some(sha.to_owned());
        f
    }

    #[test]
    fn mkp_content_change_is_params_and_allocates_next_tag() {
        let base = crate::runtime::asset_release::current_release_base();
        let old_tag = format!("preset-v{base}.8");
        let new_tag = format!("preset-v{base}.9");
        let mut book = Book::new_line("support-ease");
        book.record(&old_tag, "d8", "t8").unwrap();
        let cat = Catalog {
            asset_releases: vec![mkp(&old_tag, &format!("{base}.8"), "A1/FAST", "old-sha")],
            files: vec![preset_file(("A1", "FAST"), "new-sha")],
            ..Default::default()
        };
        let st = derive(Some(&book), Some(&cat), Some(b"draft"));
        assert_eq!(st.phase, ReleasePhase::Draft);
        assert_eq!(st.change, ReleaseChange::Params);
        assert_eq!(st.planned_tag(), Some(new_tag.as_str()));
        assert_eq!(st.next_publish_tag.as_deref(), Some(new_tag.as_str()));
    }

    #[test]
    fn resource_only_change_is_resources_and_does_not_consume_tag() {
        let base = crate::runtime::asset_release::current_release_base();
        let tag = format!("preset-v{base}.8");
        let mut book = Book::new_line("support-ease");
        book.record(&tag, "d8", "t8").unwrap();
        let cat = Catalog {
            asset_releases: vec![mkp(&tag, &format!("{base}.8"), "A1/FAST", "same-sha")],
            files: vec![
                preset_file(("A1", "FAST"), "same-sha"),
                guide_file("new-guide-sha"),
            ],
            ..Default::default()
        };
        let st = derive(Some(&book), Some(&cat), Some(b"draft"));
        assert_eq!(st.phase, ReleasePhase::Draft);
        assert_eq!(st.change, ReleaseChange::Resources);
        assert_eq!(st.planned_tag(), None, "资源类发布不占用预设批次号");
        assert_eq!(
            st.next_publish_tag.as_deref(),
            Some(format!("preset-v{base}.9").as_str()),
            "但下一个参数类发布仍从 .8 之后继续"
        );
    }
}
