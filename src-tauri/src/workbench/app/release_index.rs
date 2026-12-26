//! **发布索引（`catalog.assetReleases`）的完整性判据与重建内核**。
//!
//! 发布索引记的是"这条发布线发过哪些 Tag、每个 Tag 下每份资产的字节 SHA"。
//! 它由 `presets publish` 事务写；`presets generate` 只沿用、不改写。
//! 账本（`publish-tag.json`）里每条记录的 `contentDigest` 是当时目录全文的 SHA-256，
//! 因此可以在 git 历史里定位到每一代已发布目录快照；本模块据此提供：
//!
//! - [`merge_history_index`]：把历史各代目录的索引合并成并集（同身份异 SHA 直接报错）；
//! - [`reconstruct_release_index`]：从账本摘要定位最新已发布快照重建索引；
//! - [`fs_check_release_index`]：不依赖 git 的基础校验（非空 / 身份唯一 / 字段完整 / latestTag）；
//! - [`check_release_index`]：加上"覆盖已发布快照 / 与历史无 SHA 冲突 / 相对基线不收缩 /
//!   账本不自减 / 索引改动须经发布或合法恢复"的完整判据。
//!
//! 本模块不读写磁盘、不调用 git；调用方负责把历史目录读成 [`IndexSnapshot`]。
//! 同一张判据表在 `scripts/check-preset-release.mjs` 里有免编译镜像，两边判据名一致。

use std::collections::BTreeMap;

use crate::error::AppError;
use crate::runtime::catalog::{AssetKind, AssetRelease, ReleaseStatus};
use crate::workbench::app::publish_book::Book;
use serde::{Deserialize, Serialize};

/// 生成 / 校验发现"账本有历史、索引却空/坏"时的稳定错误码。
pub const E_RELEASE_INDEX_LOST_001: &str = "E_RELEASE_INDEX_LOST_001";
/// 发布事务从空/坏索引起步时的稳定错误码（会永久丢历史）。
pub const E_PUBLISH_INDEX_LOST_002: &str = "E_PUBLISH_INDEX_LOST_002";
/// 发布定稿后的索引比发布前少条目 / 改 SHA 时的稳定错误码。
pub const E_PUBLISH_INDEX_LOST_003: &str = "E_PUBLISH_INDEX_LOST_003";
/// 历史各代目录里同一发布身份出现不同 SHA（无法可信重建）。
pub const E_RELEASE_INDEX_CONFLICT_001: &str = "E_RELEASE_INDEX_CONFLICT_001";
/// `release-index.jsonl` 行解析/字段校验失败的稳定错误码。
pub const E_RELEASE_INDEX_FILE_001: &str = "E_RELEASE_INDEX_FILE_001";
/// JSONL 行格式版本。
pub const INDEX_LINE_SCHEMA: u32 = 1;

/// 一条判据的结论（判据名稳定，供 CLI / 测试 / JS 镜像对齐）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct IndexCheck {
    pub name: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

fn push(out: &mut Vec<IndexCheck>, name: &str, ok: bool, detail: impl Into<String>) {
    out.push(IndexCheck {
        name: name.to_owned(),
        ok,
        detail: if ok { None } else { Some(detail.into()) },
    });
}

/// 一个发布身份：`(tag, assetKey)`（同一批次下多份资产各自占一个身份）。
pub fn identity_key(r: &AssetRelease) -> (String, String) {
    (r.tag.clone(), r.asset_key.clone())
}

/// 人类可读的身份文本（报错 / 差异清单用）。
pub fn identity_label(r: &AssetRelease) -> String {
    format!("{} @ {}", r.tag, r.asset_key)
}

/// 历史各代目录在索引里保留的条目口径：与
/// [`crate::runtime::asset_release::build_releases_for_publish_with_tag`] 一致 ——
/// 已推翻的切片器语义版本试验条目（`slicer-v*`）不算正式历史。
pub fn is_kept_release(r: &AssetRelease) -> bool {
    !(r.asset_kind == AssetKind::Slicer && r.tag.starts_with("slicer-v"))
}

pub fn canonical_releases(releases: &[AssetRelease]) -> Vec<AssetRelease> {
    releases
        .iter()
        .filter(|r| is_kept_release(r))
        .cloned()
        .collect()
}

/// 账本里是否记过历史发布（任一条目 / 资源修订 / 目录摘要非空）。
pub fn has_history(book: &Book) -> bool {
    !book.entries.is_empty()
        || !book.resource_revisions.is_empty()
        || !book.catalog_hash.trim().is_empty()
}

/// 账本携带的目录摘要（去重、保序）：先当前 `catalogHash`，再条目倒序、资源修订倒序。
pub fn book_digests(book: &Book) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |d: &str| {
        let d = d.trim();
        if !d.is_empty() && !out.iter().any(|x| x == d) {
            out.push(d.to_owned());
        }
    };
    add(&book.catalog_hash);
    for e in book.entries.iter().rev() {
        add(&e.content_digest);
    }
    for r in book.resource_revisions.iter().rev() {
        add(&r.content_digest);
    }
    out
}

/// git 历史里的一份目录快照（只有索引部分）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSnapshot {
    /// 来源提交（完整 SHA 或测试里的标识）。
    pub commit: String,
    /// 目录全文 SHA-256（与账本 `contentDigest` / `catalogHash` 同口径）。
    pub digest: String,
    pub releases: Vec<AssetRelease>,
}

/// 历史并集合并结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeOutcome {
    /// 合并后的索引（按首次出现顺序，同身份取最新一代的完整条目）。
    pub releases: Vec<AssetRelease>,
    /// 同一身份的 SHA 冲突文本（非空 ⇒ 不可信重建）。
    pub conflicts: Vec<String>,
}

fn sha_brief(s: &str) -> &str {
    &s[..s.len().min(12)]
}

/// `release-index.jsonl` 的一行：一次发布事件（每批发布追加一行）。
/// 同一组行无论物理顺序如何，[`derive_release_index`] 都派生出逐字节相同的数组。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexLine {
    pub schema: u32,
    /// `params`（参数类发布，带新预设批次 Tag）或 `resources`（资源类发布）。
    pub kind: String,
    /// 参数类发布分配的批次 Tag；历史多 Tag 批次 / 资源类发布为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub published_at: String,
    pub commit_sha: String,
    /// 本批新追加的发布条目（资源类发布通常为空数组）。
    pub releases: Vec<AssetRelease>,
}

/// 行字段校验（返回人话错误；调用方决定包上哪个错误码与原件）。
pub fn validate_index_line(line: &IndexLine) -> Result<(), String> {
    if line.schema != INDEX_LINE_SCHEMA {
        return Err(format!(
            "不认识的 schema {}（只支持 {}）",
            line.schema, INDEX_LINE_SCHEMA
        ));
    }
    if line.kind != "params" && line.kind != "resources" {
        return Err(format!(
            "kind 必须是 params / resources，实际 {}",
            line.kind
        ));
    }
    if line.published_at.trim().is_empty() {
        return Err("缺 publishedAt".to_owned());
    }
    if let Some(t) = &line.tag {
        if t.trim().is_empty() {
            return Err("tag 为空字符串".to_owned());
        }
    }
    let mut seen: BTreeMap<(String, String), bool> = BTreeMap::new();
    for r in &line.releases {
        if r.tag.trim().is_empty() {
            return Err(format!("{} 缺 tag", r.asset_key));
        }
        if r.sha256.trim().is_empty() {
            return Err(format!("{} 缺 sha256", identity_label(r)));
        }
        if seen.insert(identity_key(r), true).is_some() {
            return Err(format!("行内同一身份重复：{} @ {}", r.tag, r.asset_key));
        }
    }
    Ok(())
}

fn parse_index_line_at(text: &str, line_no: usize) -> Result<IndexLine, AppError> {
    let raw = text.trim();
    let pos = if line_no > 0 {
        format!("release-index.jsonl 第 {line_no} 行")
    } else {
        "release-index.jsonl 行".to_owned()
    };
    let err = |msg: String| {
        AppError::corrupted(format!("{pos} 解析失败：{msg}"))
            .with_message_code(E_RELEASE_INDEX_FILE_001)
            .with_detail(format!("原行：{raw}"))
    };
    let line: IndexLine = serde_json::from_str(raw).map_err(|e| err(e.to_string()))?;
    validate_index_line(&line).map_err(err)?;
    Ok(line)
}

/// 解析一行 JSONL；缺字段 / schema 不认识 / 身份重复都报错并附原行。
pub fn parse_index_line(text: &str) -> Result<IndexLine, AppError> {
    parse_index_line_at(text, 0)
}

/// 解析整份文本；空行忽略，任何坏行直接报错（附行号与原行，不跳过）。
pub fn parse_index_lines(text: &str) -> Result<Vec<IndexLine>, AppError> {
    let mut out: Vec<IndexLine> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        out.push(parse_index_line_at(raw, i + 1)?);
    }
    Ok(out)
}

/// 单行紧凑 JSON（不 pretty、无换行）。
pub fn render_index_line(line: &IndexLine) -> Result<String, AppError> {
    validate_index_line(line).map_err(|m| {
        AppError::invalid_argument(format!("发布索引行不合法：{m}"))
            .with_message_code(E_RELEASE_INDEX_FILE_001)
    })?;
    serde_json::to_string(line)
        .map_err(|e| AppError::internal("发布索引行序列化失败").with_detail(e.to_string()))
}

/// 派生整份 JSONL 文本（按 canonical 顺序每行一条 + 末尾换行）。
pub fn render_index_lines(lines: &[IndexLine]) -> Result<String, AppError> {
    let mut out = String::new();
    for line in canonical_index_lines(lines) {
        out.push_str(&render_index_line(&line)?);
        out.push('\n');
    }
    Ok(out)
}

/// 行 canonical 键：`(publishedAt, tag, kind, commitSha, 整行 JSON)`；
/// 行顺序无关派生依赖它把物理行顺序抹平。
fn line_sort_key(line: &IndexLine) -> (String, String, String, String, String) {
    (
        line.published_at.clone(),
        line.tag.clone().unwrap_or_default(),
        line.kind.clone(),
        line.commit_sha.clone(),
        serde_json::to_string(line).unwrap_or_default(),
    )
}

/// 按 canonical 键排序后的行（派生与写回都用这一份顺序）。
pub fn canonical_index_lines(lines: &[IndexLine]) -> Vec<IndexLine> {
    let mut out = lines.to_vec();
    out.sort_by_key(line_sort_key);
    out
}

/// **单一派生函数**：校验每个行 → 按 canonical 键排序 → 合并同身份（同 SHA 取最新行，
/// 状态等字段以最新行为准）→ 同身份异 SHA 报 `E_RELEASE_INDEX_CONFLICT_001` →
/// 过滤 `slicer-v*` 试验条目。输出与物理行顺序无关。
pub fn derive_release_index(lines: &[IndexLine]) -> Result<Vec<AssetRelease>, AppError> {
    for (i, line) in lines.iter().enumerate() {
        if let Err(m) = validate_index_line(line) {
            return Err(
                AppError::invalid_argument(format!("发布索引第 {} 行不合法：{m}", i + 1))
                    .with_message_code(E_RELEASE_INDEX_FILE_001),
            );
        }
    }
    let sorted = canonical_index_lines(lines);
    let mut order: Vec<(String, String)> = Vec::new();
    let mut map: BTreeMap<(String, String), AssetRelease> = BTreeMap::new();
    let mut conflicts: Vec<String> = Vec::new();
    for line in &sorted {
        for r in canonical_releases(&line.releases) {
            let k = identity_key(&r);
            match map.get(&k) {
                None => {
                    order.push(k.clone());
                    map.insert(k, r);
                }
                Some(old) => {
                    if old.sha256 != r.sha256 {
                        conflicts.push(format!(
                            "{}：{} ↔ {}（{}，publishedAt {}）",
                            identity_label(&r),
                            sha_brief(&old.sha256),
                            sha_brief(&r.sha256),
                            line.commit_sha,
                            line.published_at
                        ));
                    } else {
                        map.insert(k, r);
                    }
                }
            }
        }
    }
    if !conflicts.is_empty() {
        conflicts.sort();
        conflicts.dedup();
        return Err(AppError::invalid_argument(format!(
            "发布索引文件里同一身份出现不同 SHA（{} 处）",
            conflicts.len()
        ))
        .with_message_code(E_RELEASE_INDEX_CONFLICT_001)
        .with_detail(conflicts.join("；")));
    }
    let mut releases = Vec::with_capacity(order.len());
    for k in order {
        if let Some(r) = map.remove(&k) {
            releases.push(r);
        }
    }
    Ok(releases)
}

/// 追加一行的幂等与冲突规则：
/// - 已有完全相同的行 ⇒ 不重复追加（`false`）；
/// - 参数类发布同一批次 Tag 已有不同内容 ⇒ 拒绝复用（`E_PUBLISH_TAG_REUSE_001`）；
/// - 其余情况追加到末尾。
pub fn append_index_batch(
    lines: &[IndexLine],
    batch: &IndexLine,
) -> Result<(Vec<IndexLine>, bool), AppError> {
    if let Err(m) = validate_index_line(batch) {
        return Err(
            AppError::invalid_argument(format!("待追加的发布索引行不合法：{m}"))
                .with_message_code(E_RELEASE_INDEX_FILE_001),
        );
    }
    if lines.iter().any(|l| l == batch) {
        return Ok((lines.to_vec(), false));
    }
    if batch.kind == "params" {
        if let Some(tag) = batch.tag.as_deref().filter(|t| !t.is_empty()) {
            if let Some(old) = lines
                .iter()
                .find(|l| l.kind == "params" && l.tag.as_deref() == Some(tag))
            {
                return Err(AppError::invalid_argument(format!(
                    "Tag {tag} 已发布过不同内容，拒绝复用"
                ))
                .with_message_code("E_PUBLISH_TAG_REUSE_001")
                .with_detail(format!(
                    "已有行 publishedAt={} commitSha={} / 新行 publishedAt={} commitSha={}",
                    old.published_at, old.commit_sha, batch.published_at, batch.commit_sha
                )));
            }
        }
    }
    let mut out = lines.to_vec();
    out.push(batch.clone());
    Ok((out, true))
}

/// 把一组已发布条目按发布事件 `(publishedAt, commitSha)` 分组生成初始 JSONL 行
/// （保持条目原顺序；单 Tag 批次带 tag，混合历史批次为 `None`）。
pub fn seed_index_lines_from_releases(releases: &[AssetRelease]) -> Vec<IndexLine> {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut groups: BTreeMap<(String, String), Vec<AssetRelease>> = BTreeMap::new();
    for r in releases {
        let k = (r.published_at.clone(), r.commit_sha.clone());
        if !groups.contains_key(&k) {
            order.push(k.clone());
        }
        groups.entry(k).or_default().push(r.clone());
    }
    let mut lines: Vec<IndexLine> = Vec::new();
    for k in order {
        let Some(rows) = groups.remove(&k) else {
            continue;
        };
        let kind = if rows.iter().any(|r| r.asset_kind == AssetKind::Mkp) {
            "params"
        } else {
            "resources"
        };
        let first = rows.first().map(|r| r.tag.clone()).unwrap_or_default();
        let single_tag = rows.iter().all(|r| r.tag == first) && !first.is_empty();
        lines.push(IndexLine {
            schema: INDEX_LINE_SCHEMA,
            kind: kind.to_owned(),
            tag: if single_tag { Some(first) } else { None },
            published_at: k.0,
            commit_sha: k.1,
            releases: rows,
        });
    }
    canonical_index_lines(&lines)
}

/// 派生结果与目录当前数组的第一个差异（全等返回 `None`）。
pub fn derived_diff_detail(derived: &[AssetRelease], current: &[AssetRelease]) -> Option<String> {
    if derived == current {
        return None;
    }
    if derived.len() != current.len() {
        return Some(format!(
            "派生 {} 条 / 目录现记 {} 条",
            derived.len(),
            current.len()
        ));
    }
    for (i, (a, b)) in derived.iter().zip(current.iter()).enumerate() {
        if a != b {
            if identity_key(a) != identity_key(b) {
                return Some(format!(
                    "第 {} 条身份不同：派生 {} / 目录 {}",
                    i + 1,
                    identity_label(a),
                    identity_label(b)
                ));
            }
            if a.sha256 != b.sha256 {
                return Some(format!(
                    "{} 的 SHA 不同：派生 {} / 目录 {}",
                    identity_label(a),
                    sha_brief(&a.sha256),
                    sha_brief(&b.sha256)
                ));
            }
            if a.status != b.status {
                return Some(format!(
                    "{} 的状态不同：派生 {:?} / 目录 {:?}",
                    identity_label(a),
                    a.status,
                    b.status
                ));
            }
            return Some(format!(
                "第 {} 条 {} 的其他字段与派生结果不同",
                i + 1,
                identity_label(a)
            ));
        }
    }
    Some("派生结果与目录不同（顺序）".to_owned())
}

/// JSONL 真源与派生投影的判据（与 JS 镜像同名）：
/// `索引文件可解析` / `索引文件无冲突` / `索引派生一致` / `索引批次 Tag 已入账`。
pub fn check_jsonl_checks(
    book: Option<&Book>,
    lines: Option<&[IndexLine]>,
    parse_error: Option<&str>,
    current: &[AssetRelease],
) -> Vec<IndexCheck> {
    let mut out = Vec::new();
    let hist = book.is_some_and(has_history);
    let missing_hint =
        "账本已有发布历史，但 release-index.jsonl 缺失或为空 —— 运行 presets rebuild-index --check 查看可恢复内容";

    if let Some(e) = parse_error {
        push(&mut out, "索引文件可解析", false, e.to_owned());
        push(
            &mut out,
            "索引文件无冲突",
            false,
            "索引文件解析失败，无法合并".to_owned(),
        );
        push(
            &mut out,
            "索引派生一致",
            false,
            "索引文件解析失败，无法派生".to_owned(),
        );
        return out;
    }
    match lines {
        None => {
            push(&mut out, "索引文件可解析", !hist, missing_hint.to_owned());
            push(
                &mut out,
                "索引文件无冲突",
                !hist,
                "缺少 release-index.jsonl".to_owned(),
            );
            let cur_canon = canonical_releases(current);
            let ok = !hist && cur_canon.is_empty();
            push(
                &mut out,
                "索引派生一致",
                ok,
                if hist {
                    missing_hint.to_owned()
                } else {
                    "目录 assetReleases 非空但缺少 release-index.jsonl 真源".to_owned()
                },
            );
        }
        Some(ls) => {
            push(
                &mut out,
                "索引文件可解析",
                !(hist && ls.is_empty()),
                missing_hint.to_owned(),
            );
            match derive_release_index(ls) {
                Err(e) => {
                    push(
                        &mut out,
                        "索引文件无冲突",
                        false,
                        format!("{}（{}）", e.message, e.detail.unwrap_or_default()),
                    );
                    push(
                        &mut out,
                        "索引派生一致",
                        false,
                        "索引文件无法派生（先解决冲突/解析失败）".to_owned(),
                    );
                }
                Ok(derived) => {
                    push(&mut out, "索引文件无冲突", true, String::new());
                    let cur_canon = canonical_releases(current);
                    let diff = derived_diff_detail(&derived, &cur_canon);
                    push(
                        &mut out,
                        "索引派生一致",
                        diff.is_none(),
                        format!(
                            "{}；目录必须等于由 release-index.jsonl 派生的结果，运行 presets generate 重算",
                            diff.unwrap_or_default()
                        ),
                    );
                }
            }
            if let Some(b) = book {
                let entries: std::collections::BTreeSet<&str> =
                    b.entries.iter().map(|e| e.tag.as_str()).collect();
                let missing: Vec<String> = ls
                    .iter()
                    .filter(|l| l.kind == "params")
                    .filter_map(|l| l.tag.as_deref())
                    .filter(|t| !entries.contains(t))
                    .map(str::to_owned)
                    .collect();
                push(
                    &mut out,
                    "索引批次 Tag 已入账",
                    missing.is_empty(),
                    format!(
                        "release-index.jsonl 里有账本未记录的批次 Tag：{}（上次发布可能中断，先核对/恢复再发布）",
                        missing.join("、")
                    ),
                );
            }
        }
    }
    out
}

/// 历史各代目录索引的并集：同身份同 SHA 视为同一条（保留最新一代的完整字段/状态），
/// 同身份异 SHA 记为冲突。`snapshots` 按时间从旧到新排列。
pub fn merge_history_index(snapshots: &[IndexSnapshot]) -> MergeOutcome {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut map: BTreeMap<(String, String), AssetRelease> = BTreeMap::new();
    let mut conflicts: Vec<String> = Vec::new();
    for snap in snapshots {
        for r in canonical_releases(&snap.releases) {
            let k = identity_key(&r);
            match map.get(&k) {
                None => {
                    order.push(k.clone());
                    map.insert(k, r);
                }
                Some(old) => {
                    if old.sha256 != r.sha256 {
                        conflicts.push(format!(
                            "{}：{}（{}） ↔ {}（{}）",
                            identity_label(&r),
                            sha_brief(&old.sha256),
                            old.commit_sha,
                            sha_brief(&r.sha256),
                            snap.commit
                        ));
                    } else {
                        /* SHA 相同：身份字段一致，取最新一代的完整条目（状态撤回等以新为准）。 */
                        map.insert(k, r);
                    }
                }
            }
        }
    }
    let mut releases = Vec::with_capacity(order.len());
    for k in order {
        if let Some(r) = map.remove(&k) {
            releases.push(r);
        }
    }
    conflicts.sort();
    conflicts.dedup();
    MergeOutcome {
        releases,
        conflicts,
    }
}

/// 按账本摘要定位最新已发布快照的结果。
#[derive(Debug, Clone)]
pub struct SnapshotLookup<'a> {
    /// 选中的快照（账本摘要里第一个能在历史中找到、且索引非空的）。
    pub chosen: Option<&'a IndexSnapshot>,
    /// 试过的全部摘要（按优先级）。
    pub tried: Vec<String>,
    /// 在历史中找不到对应快照的摘要（如已知缺失的旧条目）。
    pub missing: Vec<String>,
    /// 找到了快照但索引为空、被跳过的摘要。
    pub empty: Vec<String>,
}

/// 用账本摘要（`catalogHash` → 条目倒序 → 资源修订倒序）在历史快照中定位最新已发布目录。
pub fn locate_published_snapshot<'a>(
    book: &Book,
    snapshots: &'a [IndexSnapshot],
) -> SnapshotLookup<'a> {
    let mut by_digest: BTreeMap<&str, &'a IndexSnapshot> = BTreeMap::new();
    for s in snapshots {
        by_digest.entry(s.digest.as_str()).or_insert(s);
    }
    let tried = book_digests(book);
    let mut missing = Vec::new();
    let mut empty = Vec::new();
    let mut chosen: Option<&'a IndexSnapshot> = None;
    for d in &tried {
        match by_digest.get(d.as_str()) {
            None => missing.push(d.clone()),
            Some(s) => {
                if canonical_releases(&s.releases).is_empty() {
                    empty.push(d.clone());
                } else if chosen.is_none() {
                    chosen = Some(*s);
                }
            }
        }
    }
    SnapshotLookup {
        chosen,
        tried,
        missing,
        empty,
    }
}

/// 重建候选（`presets rebuild-index` 的输出核心）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuildCandidate {
    /// `published-snapshot` = 账本摘要定位到的已发布快照；`history-union` = 历史并集兜底。
    pub source: &'static str,
    pub source_digest: Option<String>,
    pub source_commit: Option<String>,
    pub releases: Vec<AssetRelease>,
    /// 历史出现过、但不在本候选里的身份（只报告，不自动并入；例如旧批次残影）。
    pub history_only: Vec<String>,
    /// 历史中找不到对应快照的账本摘要。
    pub missing_digests: Vec<String>,
    /// 找到快照但索引为空的账本摘要。
    pub empty_digests: Vec<String>,
}

/// 从账本 + 历史快照重建发布索引。
///
/// 首选：账本当前摘要定位到的**最新已发布快照**（索引与之逐条一致）；
/// 找不到任何可用快照时才回退历史并集（标记 `history-union`，由调用方要求人工确认）。
/// 历史中同身份异 SHA ⇒ 硬错误（不猜、不覆盖）。
pub fn reconstruct_release_index(
    book: &Book,
    snapshots: &[IndexSnapshot],
) -> Result<RebuildCandidate, AppError> {
    let merged = merge_history_index(snapshots);
    if !merged.conflicts.is_empty() {
        return Err(AppError::invalid_argument(format!(
            "发布索引历史里存在 {} 处同身份不同 SHA，无法可信重建",
            merged.conflicts.len()
        ))
        .with_message_code(E_RELEASE_INDEX_CONFLICT_001)
        .with_detail(merged.conflicts.join("；")));
    }
    let lookup = locate_published_snapshot(book, snapshots);
    let (source, source_digest, source_commit, releases) = match lookup.chosen {
        Some(snap) => (
            "published-snapshot",
            Some(snap.digest.clone()),
            Some(snap.commit.clone()),
            canonical_releases(&snap.releases),
        ),
        None => ("history-union", None, None, merged.releases.clone()),
    };
    if releases.is_empty() {
        return Err(AppError::invalid_argument(
            "账本有发布历史，但历史目录里找不到任何可用的 assetReleases —— 无法重建",
        )
        .with_message_code(E_RELEASE_INDEX_LOST_001)
        .with_detail(format!(
            "按优先级试过 {} 个摘要，全部缺失或为空；请确认已执行 git fetch 且不是浅克隆",
            lookup.tried.len()
        )));
    }
    let chosen_keys: std::collections::BTreeSet<(String, String)> =
        releases.iter().map(identity_key).collect();
    let union_map: BTreeMap<(String, String), &AssetRelease> = merged
        .releases
        .iter()
        .map(|r| (identity_key(r), r))
        .collect();
    /* 候选里每一条都必须能在历史并集里找到同 SHA 的同身份（自己就在历史里也满足）。 */
    let mut bad: Vec<String> = Vec::new();
    for r in &releases {
        match union_map.get(&identity_key(r)) {
            Some(u) if u.sha256 == r.sha256 => {}
            Some(u) => bad.push(format!(
                "{}：候选 {} ≠ 历史 {}",
                identity_label(r),
                sha_brief(&r.sha256),
                sha_brief(&u.sha256)
            )),
            None => bad.push(format!("{}：历史中不存在", identity_label(r))),
        }
    }
    if !bad.is_empty() {
        return Err(
            AppError::invalid_argument("重建候选与历史并集不一致").with_detail(bad.join("；"))
        );
    }
    let history_only = merged
        .releases
        .iter()
        .filter(|r| !chosen_keys.contains(&identity_key(r)))
        .map(|r| format!("{}（{}）", identity_label(r), sha_brief(&r.sha256)))
        .collect();
    Ok(RebuildCandidate {
        source,
        source_digest,
        source_commit,
        releases,
        history_only,
        missing_digests: lookup.missing,
        empty_digests: lookup.empty,
    })
}

/// 当前索引 vs 候选的差异摘要（`presets rebuild-index` 报告用）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexDiff {
    pub current_count: usize,
    pub candidate_count: usize,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub sha_changed: Vec<String>,
    pub identical: bool,
}

/// 逐身份（含 SHA）比较两份索引。当前索引里被 `slicer-v*` 规则排除的试验条目也照实计入 `removed`。
pub fn diff_index(current: &[AssetRelease], candidate: &[AssetRelease]) -> IndexDiff {
    let cur = canonical_releases(current);
    let cand = canonical_releases(candidate);
    let cur_map: BTreeMap<(String, String), &AssetRelease> =
        cur.iter().map(|r| (identity_key(r), r)).collect();
    let cand_map: BTreeMap<(String, String), &AssetRelease> =
        cand.iter().map(|r| (identity_key(r), r)).collect();
    let mut added: Vec<String> = Vec::new();
    let mut sha_changed: Vec<String> = Vec::new();
    for (k, c) in &cand_map {
        match cur_map.get(k) {
            None => added.push(format!("{} @ {}", k.0, k.1)),
            Some(o) if o.sha256 != c.sha256 => sha_changed.push(format!("{} @ {}", k.0, k.1)),
            Some(_) => {}
        }
    }
    let mut removed: Vec<String> = cur_map
        .keys()
        .filter(|k| !cand_map.contains_key(*k))
        .map(|k| format!("{} @ {}", k.0, k.1))
        .collect();
    added.sort();
    removed.sort();
    sha_changed.sort();
    let identical =
        added.is_empty() && removed.is_empty() && sha_changed.is_empty() && cur.len() == cand.len();
    IndexDiff {
        current_count: current.len(),
        candidate_count: candidate.len(),
        added,
        removed,
        sha_changed,
        identical,
    }
}

/// **不依赖 git 的基础校验**：账本记过历史时，索引必须非空、身份唯一、字段完整、latestTag 有主。
/// 公开给生成器 / 发布事务 / `verify` / CLI 共用（口径与 JS 镜像一致）。
pub fn fs_check_release_index(book: &Book, current: &[AssetRelease]) -> Vec<IndexCheck> {
    let mut out = Vec::new();
    let hist = has_history(book);

    push(
        &mut out,
        "索引非空",
        !hist || !current.is_empty(),
        format!(
            "账本已有发布历史（{} 条 Tag / {} 条资源修订），但目录 assetReleases 为空 —— 发布索引被清掉；运行 presets rebuild-index --check 查看可恢复内容",
            book.entries.len(),
            book.resource_revisions.len()
        ),
    );

    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    for r in current.iter().filter(|r| !r.tag.is_empty()) {
        *seen.entry(identity_key(r)).or_insert(0) += 1;
    }
    let dups: Vec<String> = seen
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(k, _)| format!("{} @ {}", k.0, k.1))
        .collect();
    push(
        &mut out,
        "索引身份唯一",
        dups.is_empty(),
        format!("同一 (tag, assetKey) 写了多次：{}", dups.join("、")),
    );

    let bad_fields: Vec<String> = current
        .iter()
        .filter(|r| r.tag.trim().is_empty() || r.sha256.trim().is_empty())
        .map(|r| {
            if r.tag.trim().is_empty() {
                format!("{} 缺 tag", r.asset_key)
            } else {
                format!("{} 缺 sha256", identity_label(r))
            }
        })
        .collect();
    push(
        &mut out,
        "索引条目完整",
        bad_fields.is_empty(),
        bad_fields.join("、"),
    );

    let tag_ok = match book.latest_tag.as_deref().map(str::trim) {
        None | Some("") => true,
        Some(tag) => !hist || current.iter().any(|r| r.tag == tag),
    };
    push(
        &mut out,
        "latestTag 有索引条目",
        tag_ok,
        format!(
            "账本 latestTag = {}，但资产索引里没有这个 Tag 的条目",
            book.latest_tag.as_deref().unwrap_or("")
        ),
    );
    out
}

/// 相对基线的证据（`--base` 提供；新分支 / 浅克隆可标 `missing`）。
#[derive(Debug, Clone, Default)]
pub struct BaseEvidence<'a> {
    pub book: Option<&'a Book>,
    pub releases: Option<&'a [AssetRelease]>,
    pub base_publish_serial: Option<u64>,
    pub missing: bool,
}

/// `release-index.jsonl` 与基线证据。
#[derive(Debug, Clone, Default)]
pub struct JsonlEvidence<'a> {
    /// 真源行（`None` = 文件缺失）；`parse_error` 非空表示文件存在但解析失败。
    pub lines: Option<&'a [IndexLine]>,
    pub parse_error: Option<&'a str>,
    /// 基线提交里的 jsonl 行（`None` / `base_missing` = 不可比较）。
    pub base_lines: Option<&'a [IndexLine]>,
    pub base_parse_error: Option<&'a str>,
    pub base_missing: bool,
}

/// 完整校验所需的全部证据。
#[derive(Debug, Clone, Default)]
pub struct IndexEvidence<'a> {
    pub book: Option<&'a Book>,
    pub current: &'a [AssetRelease],
    /// 账本摘要定位到的已发布快照（索引部分）。
    pub published_snapshot: Option<&'a [AssetRelease]>,
    /// 历史并集（用于"同身份不得有不同 SHA"与"历史残影"报告）。
    pub history_union: Option<&'a [AssetRelease]>,
    /// 历史并集里多出来的身份（报告用，不参与失败判定）。
    pub history_only: Vec<String>,
    /// 当前目录 `publishSerial`（旧端兼容字段，不得回退）。
    pub current_publish_serial: Option<u64>,
    pub base: Option<BaseEvidence<'a>>,
    /// JSONL 真源证据（提供时追加 jsonl 判据；`None` = 调用方没有读文件证据）。
    pub jsonl: Option<JsonlEvidence<'a>>,
}

fn map_of(releases: &[AssetRelease]) -> BTreeMap<(String, String), &AssetRelease> {
    releases.iter().map(|r| (identity_key(r), r)).collect()
}

fn status_transition_ok(from: ReleaseStatus, to: ReleaseStatus) -> bool {
    match from {
        ReleaseStatus::Active => matches!(to, ReleaseStatus::Active | ReleaseStatus::Withdrawn),
        ReleaseStatus::Withdrawn => to == ReleaseStatus::Withdrawn,
        ReleaseStatus::Invalid => to == ReleaseStatus::Invalid,
    }
}

fn relevant_book_eq(a: &Book, b: &Book) -> bool {
    a.catalog_hash == b.catalog_hash
        && a.latest_tag == b.latest_tag
        && a.entries == b.entries
        && a.resource_revisions == b.resource_revisions
}

/// **完整判据表**（名称与 `scripts/check-preset-release.mjs` 镜像）：
///
/// 1. 基础四项（[`fs_check_release_index`]）；
/// 2. 索引覆盖已发布快照 —— 账本摘要定位到的快照里每条身份都在、SHA 相同；
/// 3. 索引与历史无 SHA 冲突 —— 当前身份在历史并集里若存在，SHA 必须一致；
/// 4. 索引相对基线不收缩 —— 基线身份不减、SHA 不变、状态只允许 Active→Withdrawn；
/// 5. 账本相对基线不自减 —— entries / resourceRevisions 不减、latestTag 不倒退、publishSerial 不退；
/// 6. 发布索引改动须经发布或合法恢复 —— 索引相对基线变了，必须同笔改账本，或恰好等于已发布快照。
pub fn check_release_index(ev: &IndexEvidence<'_>) -> Vec<IndexCheck> {
    let mut out = Vec::new();
    let hist = ev.book.is_some_and(has_history);

    if let Some(book) = ev.book {
        out.extend(fs_check_release_index(book, ev.current));
    } else {
        /* 没有账本（未发布过）：仍做身份唯一 / 字段完整的基础校验。 */
        let empty_book = Book::new_line("support-ease");
        for c in fs_check_release_index(&empty_book, ev.current) {
            if c.name == "索引身份唯一" || c.name == "索引条目完整" {
                out.push(c);
            }
        }
    }

    let cur_canon = canonical_releases(ev.current);
    let cur_map = map_of(&cur_canon);

    /* JSONL 真源判据（提供证据时）：可解析 / 无冲突 / 派生一致 / 批次 Tag 已入账。 */
    let mut jsonl_derived: Option<Vec<AssetRelease>> = None;
    let mut jsonl_changed = false;
    if let Some(j) = ev.jsonl.as_ref() {
        out.extend(check_jsonl_checks(
            ev.book,
            j.lines,
            j.parse_error,
            ev.current,
        ));
        if let Some(ls) = j.lines {
            if j.parse_error.is_none() {
                jsonl_derived = derive_release_index(ls).ok();
            }
        }
        if let Some(bls) = j.base_lines {
            if !j.base_missing {
                match derive_release_index(bls) {
                    Ok(base_derived) => {
                        let base_canon = canonical_releases(&base_derived);
                        let cur_jsonl_canon = jsonl_derived
                            .as_deref()
                            .map(canonical_releases)
                            .unwrap_or_else(|| cur_canon.clone());
                        let cur_jsonl_map = map_of(&cur_jsonl_canon);
                        let mut missing = Vec::new();
                        let mut sha_changed = Vec::new();
                        let mut status_bad = Vec::new();
                        for r in &base_canon {
                            match cur_jsonl_map.get(&identity_key(r)) {
                                None => missing.push(identity_label(r)),
                                Some(c) => {
                                    if c.sha256 != r.sha256 {
                                        sha_changed.push(format!(
                                            "{}：{} → {}",
                                            identity_label(r),
                                            sha_brief(&r.sha256),
                                            sha_brief(&c.sha256)
                                        ));
                                    } else if !status_transition_ok(r.status, c.status) {
                                        status_bad.push(format!(
                                            "{}：{:?} → {:?}",
                                            identity_label(r),
                                            r.status,
                                            c.status
                                        ));
                                    }
                                }
                            }
                        }
                        let base_map = map_of(&base_canon);
                        jsonl_changed = base_map.len() != cur_jsonl_map.len()
                            || base_map.iter().any(|(k, b)| match cur_jsonl_map.get(k) {
                                None => true,
                                Some(c) => c.sha256 != b.sha256 || c.status != b.status,
                            });
                        let ok =
                            missing.is_empty() && sha_changed.is_empty() && status_bad.is_empty();
                        let mut detail = Vec::new();
                        if !missing.is_empty() {
                            detail.push(format!(
                                "比基线少 {} 条：{}",
                                missing.len(),
                                missing
                                    .iter()
                                    .take(5)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ));
                        }
                        if !sha_changed.is_empty() {
                            detail.push(format!(
                                "{} 条 SHA 被改：{}",
                                sha_changed.len(),
                                sha_changed
                                    .iter()
                                    .take(5)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ));
                        }
                        if !status_bad.is_empty() {
                            detail.push(format!(
                                "{} 条状态被改：{}",
                                status_bad.len(),
                                status_bad
                                    .iter()
                                    .take(5)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join("、")
                            ));
                        }
                        push(&mut out, "索引文件相对基线不收缩", ok, detail.join("；"));
                    }
                    Err(e) => {
                        push(
                            &mut out,
                            "索引文件相对基线不收缩",
                            false,
                            format!(
                                "基线 jsonl 无法派生：{}（{}）",
                                e.message,
                                e.detail.unwrap_or_default()
                            ),
                        );
                        jsonl_changed = true;
                    }
                }
            }
        }
    }

    /* 2. 覆盖已发布快照 */
    if hist {
        match ev.published_snapshot {
            None => push(
                &mut out,
                "索引覆盖已发布快照",
                false,
                "账本摘要无法在 git 历史中定位到已发布目录快照（浅克隆请先 fetch 完整历史）",
            ),
            Some(snap) => {
                let snap_canon = canonical_releases(snap);
                let mut missing = Vec::new();
                let mut changed = Vec::new();
                for r in &snap_canon {
                    match cur_map.get(&identity_key(r)) {
                        None => missing.push(identity_label(r)),
                        Some(c) if c.sha256 != r.sha256 => changed.push(format!(
                            "{}：已发布 {} / 当前 {}",
                            identity_label(r),
                            sha_brief(&r.sha256),
                            sha_brief(&c.sha256)
                        )),
                        Some(_) => {}
                    }
                }
                let ok = missing.is_empty() && changed.is_empty();
                let mut detail = Vec::new();
                if !missing.is_empty() {
                    detail.push(format!(
                        "缺少 {} 条：{}",
                        missing.len(),
                        missing
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                if !changed.is_empty() {
                    detail.push(format!(
                        "{} 条 SHA 与已发布快照不同：{}",
                        changed.len(),
                        changed
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                push(&mut out, "索引覆盖已发布快照", ok, detail.join("；"));
            }
        }
    }

    /* 3. 与历史并集无 SHA 冲突 */
    if let Some(union) = ev.history_union {
        let union_map = map_of(union);
        let mut bad = Vec::new();
        for r in &cur_canon {
            if let Some(u) = union_map.get(&identity_key(r)) {
                if u.sha256 != r.sha256 {
                    bad.push(format!(
                        "{}：历史 {} / 当前 {}",
                        identity_label(r),
                        sha_brief(&u.sha256),
                        sha_brief(&r.sha256)
                    ));
                }
            }
        }
        push(
            &mut out,
            "索引与历史无 SHA 冲突",
            bad.is_empty(),
            format!(
                "{} 条身份在不同代目录里 SHA 不一致：{}",
                bad.len(),
                bad.iter().take(5).cloned().collect::<Vec<_>>().join("、")
            ),
        );
    }

    /* 4-6. 相对基线 */
    if let Some(base) = ev.base.as_ref() {
        if base.missing {
            push(&mut out, "基线可读", true, String::new());
        } else {
            /* 4. 索引相对基线不收缩 */
            if let Some(base_releases) = base.releases {
                let base_canon = canonical_releases(base_releases);
                let mut missing = Vec::new();
                let mut sha_changed = Vec::new();
                let mut status_bad = Vec::new();
                for r in &base_canon {
                    match cur_map.get(&identity_key(r)) {
                        None => missing.push(identity_label(r)),
                        Some(c) => {
                            if c.sha256 != r.sha256 {
                                sha_changed.push(format!(
                                    "{}：{} → {}",
                                    identity_label(r),
                                    sha_brief(&r.sha256),
                                    sha_brief(&c.sha256)
                                ));
                            } else if !status_transition_ok(r.status, c.status) {
                                status_bad.push(format!(
                                    "{}：{:?} → {:?}",
                                    identity_label(r),
                                    r.status,
                                    c.status
                                ));
                            }
                        }
                    }
                }
                let ok = missing.is_empty() && sha_changed.is_empty() && status_bad.is_empty();
                let mut detail = Vec::new();
                if !missing.is_empty() {
                    detail.push(format!(
                        "比基线少 {} 条：{}",
                        missing.len(),
                        missing
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                if !sha_changed.is_empty() {
                    detail.push(format!(
                        "{} 条 SHA 被改：{}",
                        sha_changed.len(),
                        sha_changed
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                if !status_bad.is_empty() {
                    detail.push(format!(
                        "{} 条状态被改：{}",
                        status_bad.len(),
                        status_bad
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    ));
                }
                push(&mut out, "索引相对基线不收缩", ok, detail.join("；"));
            }

            /* 5. 账本相对基线不自减 + publishSerial 不回退 */
            if let Some(base_book) = base.book {
                let mut problems: Vec<String> = Vec::new();
                match ev.book {
                    None => problems.push("账本在基线存在，当前读不到".to_owned()),
                    Some(cur) => {
                        for e in &base_book.entries {
                            match cur.entries.iter().find(|x| x.tag == e.tag) {
                                None => problems.push(format!("Tag {} 从账本消失", e.tag)),
                                Some(x) if x.content_digest != e.content_digest => {
                                    problems.push(format!("Tag {} 的摘要被改", e.tag))
                                }
                                Some(_) => {}
                            }
                        }
                        for r in &base_book.resource_revisions {
                            if !cur
                                .resource_revisions
                                .iter()
                                .any(|x| x.content_digest == r.content_digest)
                            {
                                problems.push(format!(
                                    "资源修订 {} 从账本消失",
                                    sha_brief(&r.content_digest)
                                ));
                            }
                        }
                        if let Some(t) = base_book.latest_tag.as_deref() {
                            if !cur.entries.iter().any(|e| e.tag == t) {
                                problems.push(format!("latestTag {} 回退/消失", t));
                            }
                        }
                    }
                }
                if let (Some(b), Some(c)) = (base.base_publish_serial, ev.current_publish_serial) {
                    if c < b {
                        problems.push(format!("publishSerial 从 {b} 回退到 {c}"));
                    }
                }
                push(
                    &mut out,
                    "账本相对基线不自减",
                    problems.is_empty(),
                    problems.join("；"),
                );
            }

            /* 6. 索引改动须经发布或合法恢复 */
            if let (Some(base_releases), Some(cur_book)) = (base.releases, ev.book) {
                let base_canon = canonical_releases(base_releases);
                let base_map = map_of(&base_canon);
                let cur_status_map: BTreeMap<(String, String), &AssetRelease> = cur_map.clone();
                let changed = base_map.len() != cur_map.len()
                    || base_map.iter().any(|(k, b)| match cur_map.get(k) {
                        None => true,
                        Some(c) => c.sha256 != b.sha256 || c.status != b.status,
                    })
                    || jsonl_changed;
                if changed {
                    let book_changed = match base.book {
                        Some(bb) => !relevant_book_eq(bb, cur_book),
                        None => true,
                    };
                    let equals_snapshot = match ev.published_snapshot {
                        Some(snap) => {
                            let s_canon = canonical_releases(snap);
                            let s_map = map_of(&s_canon);
                            let catalog_ok = s_map.len() == cur_status_map.len()
                                && s_map.iter().all(|(k, s)| match cur_status_map.get(k) {
                                    None => false,
                                    Some(c) => c.sha256 == s.sha256 && c.status == s.status,
                                });
                            let jsonl_ok = match (&ev.jsonl, &jsonl_derived) {
                                (Some(_), Some(d)) => {
                                    let d_canon = canonical_releases(d);
                                    let d_map = map_of(&d_canon);
                                    d_map.len() == s_map.len()
                                        && s_map.iter().all(|(k, s)| match d_map.get(k) {
                                            None => false,
                                            Some(c) => c.sha256 == s.sha256 && c.status == s.status,
                                        })
                                }
                                (Some(_), None) => false,
                                (None, _) => true,
                            };
                            catalog_ok && jsonl_ok
                        }
                        None => false,
                    };
                    push(
                        &mut out,
                        "索引改动须经发布或合法恢复",
                        book_changed || equals_snapshot,
                        if book_changed {
                            String::new()
                        } else if equals_snapshot {
                            "索引相对基线变化、账本未变 —— 认定为恢复为已发布快照".into()
                        } else {
                            "索引相对基线变化，但同笔未改 publish-tag.json、也不等于已发布快照（疑似手改发布索引）".into()
                        },
                    );
                }
            }
        }
    }
    out
}

/// 把失败判据渲染成一句话，供错误详情使用。
pub fn failures_text(checks: &[IndexCheck]) -> String {
    checks
        .iter()
        .filter(|c| !c.ok)
        .map(|c| match &c.detail {
            Some(d) => format!("{}：{}", c.name, d),
            None => c.name.clone(),
        })
        .collect::<Vec<_>>()
        .join("；")
}

/// 生成器 / 发布事务用的守卫：账本有历史时，盘上索引必须通过基础校验。
/// 失败返回带稳定错误码的 `AppError`（调用方决定用哪个码 / 文案）。
pub fn guard_index(
    book: Option<&Book>,
    current: &[AssetRelease],
    code: &str,
    hint: &str,
) -> Result<(), AppError> {
    let Some(book) = book else {
        return Ok(());
    };
    if !has_history(book) {
        return Ok(());
    }
    let checks = fs_check_release_index(book, current);
    if checks.iter().all(|c| c.ok) {
        return Ok(());
    }
    Err(
        AppError::invalid_argument(format!("{hint}：发布索引缺失或不完整"))
            .with_message_code(code)
            .with_detail(failures_text(&checks)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::asset_release::{make_release, withdraw};
    use crate::workbench::app::publish_book::{Book, ResourceRevision, TagEntry};

    fn rel(tag: &str, key: &str, sha: &str, kind: AssetKind) -> AssetRelease {
        make_release(
            kind,
            key,
            tag.strip_prefix("preset-v").unwrap_or(tag),
            tag,
            "c0ffee",
            sha,
            "2026-12-24T00:00:00Z",
            None,
            None,
        )
    }

    fn mkp(tag: &str, key: &str, sha: &str) -> AssetRelease {
        rel(tag, key, sha, AssetKind::Mkp)
    }

    fn snapshot(commit: &str, digest: &str, releases: Vec<AssetRelease>) -> IndexSnapshot {
        IndexSnapshot {
            commit: commit.to_owned(),
            digest: digest.to_owned(),
            releases,
        }
    }

    fn book_with(entries: &[(&str, &str)], res: &[&str], hash: &str) -> Book {
        let mut b = Book::new_line("support-ease");
        for (t, d) in entries {
            b.entries.push(TagEntry {
                tag: (*t).to_owned(),
                content_digest: (*d).to_owned(),
                published_at: "2026-12-24T00:00:00Z".to_owned(),
            });
        }
        b.latest_tag = entries.last().map(|(t, _)| (*t).to_owned());
        for d in res {
            b.resource_revisions.push(ResourceRevision {
                content_digest: (*d).to_owned(),
                published_at: "2026-12-24T00:00:00Z".to_owned(),
            });
        }
        b.catalog_hash = hash.to_owned();
        b
    }

    fn all_ok(checks: &[IndexCheck]) -> bool {
        checks.iter().all(|c| c.ok)
    }

    #[test]
    fn merge_takes_union_keeps_latest_status_and_rejects_sha_conflict() {
        let mut old = mkp("preset-v0.0.20.1", "A1/STANDARD", "s1");
        old.status = ReleaseStatus::Active;
        let new = mkp("preset-v0.0.20.1", "A1/STANDARD", "s1");
        let mut withdrawn = new.clone();
        withdraw(std::slice::from_mut(&mut withdrawn), "preset-v0.0.20.1");
        let extra = mkp("preset-v0.0.20.2", "A1/STANDARD", "s2");
        let trial = rel("slicer-v0.0.20.0", "BBS/x.json", "st", AssetKind::Slicer);

        let m = merge_history_index(&[
            snapshot("c1", "d1", vec![old.clone(), trial]),
            snapshot("c2", "d2", vec![withdrawn.clone(), extra.clone()]),
        ]);
        assert!(m.conflicts.is_empty());
        assert_eq!(m.releases.len(), 2, "slicer-v 试验条目不进并集");
        assert_eq!(m.releases[0].tag, "preset-v0.0.20.1");
        assert_eq!(m.releases[0].status, ReleaseStatus::Withdrawn);
        assert_eq!(m.releases[1].tag, "preset-v0.0.20.2");

        let conflict = merge_history_index(&[
            snapshot(
                "c1",
                "d1",
                vec![mkp("preset-v0.0.20.1", "A1/STANDARD", "s1")],
            ),
            snapshot(
                "c2",
                "d2",
                vec![mkp("preset-v0.0.20.1", "A1/STANDARD", "sX")],
            ),
        ]);
        assert_eq!(conflict.conflicts.len(), 1);
    }

    #[test]
    fn reconstruct_prefers_published_snapshot_then_falls_back() {
        let good = snapshot(
            "c-good",
            "digest-good",
            vec![
                mkp("preset-v0.0.20.0", "A1/STANDARD", "s0"),
                mkp("preset-v0.0.20.1", "A1/STANDARD", "s1"),
            ],
        );
        let older = snapshot(
            "c-old",
            "digest-old",
            vec![mkp("preset-v0.0.20.0", "A1/STANDARD", "s0")],
        );
        let stale = snapshot(
            "c-stale",
            "digest-stale",
            vec![mkp("preset-v0.0.20.2", "A1/STANDARD", "s2")],
        );
        let snaps = vec![older, good, stale];

        /* 最新摘要定位到 good；stale 的 20.2 只报告不并入 */
        let book = book_with(&[("preset-v0.0.20.1", "digest-good")], &[], "digest-good");
        let c = reconstruct_release_index(&book, &snaps).unwrap();
        assert_eq!(c.source, "published-snapshot");
        assert_eq!(c.source_digest.as_deref(), Some("digest-good"));
        assert_eq!(c.source_commit.as_deref(), Some("c-good"));
        assert_eq!(c.releases.len(), 2);
        assert_eq!(c.history_only.len(), 1);
        assert!(c.history_only[0].contains("preset-v0.0.20.2"));

        /* 最新摘要缺失 → 回退到较早的 good；报告缺失摘要 */
        let book2 = book_with(
            &[
                ("preset-v0.0.20.1", "digest-good"),
                ("preset-v0.0.20.2", "digest-gone"),
            ],
            &[],
            "digest-gone",
        );
        let c2 = reconstruct_release_index(&book2, &snaps).unwrap();
        assert_eq!(c2.source, "published-snapshot");
        assert_eq!(c2.source_digest.as_deref(), Some("digest-good"));
        assert!(c2.missing_digests.contains(&"digest-gone".to_owned()));

        /* 全部找不到 → 历史并集兜底，命名为 history-union */
        let book3 = book_with(&[("preset-v0.0.20.1", "nothing")], &[], "nothing");
        let c3 = reconstruct_release_index(&book3, &snaps).unwrap();
        assert_eq!(c3.source, "history-union");
        assert_eq!(c3.releases.len(), 3);
        assert!(c3.history_only.is_empty());

        /* 历史里有同身份异 SHA → 硬错误 */
        let bad = vec![
            snapshot(
                "c1",
                "d1",
                vec![mkp("preset-v0.0.20.0", "A1/STANDARD", "s0")],
            ),
            snapshot(
                "c2",
                "d2",
                vec![mkp("preset-v0.0.20.0", "A1/STANDARD", "sX")],
            ),
        ];
        let err = reconstruct_release_index(&book, &bad).unwrap_err();
        assert_eq!(
            err.message_code.as_deref(),
            Some(E_RELEASE_INDEX_CONFLICT_001)
        );
    }

    #[test]
    fn fs_checks_catch_wiped_index_and_missing_latest_tag() {
        let book = book_with(&[("preset-v0.0.20.13", "d13")], &[], "d13");
        let checks = fs_check_release_index(&book, &[]);
        assert!(!all_ok(&checks));
        assert!(checks.iter().any(|c| c.name == "索引非空" && !c.ok));
        assert!(checks
            .iter()
            .any(|c| c.name == "latestTag 有索引条目" && !c.ok));

        /* 从未发布过的仓库：空索引合法 */
        let fresh = Book::new_line("support-ease");
        assert!(all_ok(&fs_check_release_index(&fresh, &[])));

        /* 正常索引 */
        let ok = fs_check_release_index(&book, &[mkp("preset-v0.0.20.13", "A1/STANDARD", "s13")]);
        assert!(all_ok(&ok), "{}", failures_text(&ok));

        /* 重复身份 */
        let dup = fs_check_release_index(
            &book,
            &[
                mkp("preset-v0.0.20.13", "A1/STANDARD", "s13"),
                mkp("preset-v0.0.20.13", "A1/STANDARD", "s14"),
            ],
        );
        assert!(dup.iter().any(|c| c.name == "索引身份唯一" && !c.ok));
    }

    #[test]
    fn full_check_allows_recovery_and_blocks_manual_edit() {
        let published = vec![
            mkp("preset-v0.0.20.12", "A1/STANDARD", "s12"),
            mkp("preset-v0.0.20.13", "A1/STANDARD", "s13"),
        ];
        let book = book_with(&[("preset-v0.0.20.13", "d13")], &[], "d13");
        let base_book = book.clone();
        let base = BaseEvidence {
            book: Some(&base_book),
            releases: Some(&[]),
            base_publish_serial: Some(2),
            missing: false,
        };

        /* 恢复：当前 = 已发布快照，账本未变 → 绿 */
        let ev = IndexEvidence {
            book: Some(&book),
            current: &published,
            published_snapshot: Some(&published),
            history_union: Some(&published),
            history_only: vec![],
            current_publish_serial: Some(2),
            base: Some(base.clone()),
            jsonl: None,
        };
        let checks = check_release_index(&ev);
        assert!(all_ok(&checks), "{}", failures_text(&checks));

        /* 手改：只有一半条目 → 收窄 + 不等于快照 → 红 */
        let partial = vec![mkp("preset-v0.0.20.13", "A1/STANDARD", "s13")];
        let ev2 = IndexEvidence {
            book: Some(&book),
            current: &partial,
            published_snapshot: Some(&published),
            history_union: Some(&published),
            history_only: vec![],
            current_publish_serial: Some(2),
            base: Some(BaseEvidence {
                book: Some(&base_book),
                releases: Some(&published),
                base_publish_serial: Some(2),
                missing: false,
            }),
            jsonl: None,
        };
        let checks2 = check_release_index(&ev2);
        assert!(checks2
            .iter()
            .any(|c| c.name == "索引覆盖已发布快照" && !c.ok));
        assert!(checks2
            .iter()
            .any(|c| c.name == "索引相对基线不收缩" && !c.ok));
        assert!(checks2
            .iter()
            .any(|c| c.name == "索引改动须经发布或合法恢复" && !c.ok));

        /* 历史 SHA 冲突 → 红 */
        let union = vec![mkp("preset-v0.0.20.12", "A1/STANDARD", "DIFFERENT")];
        let ev3 = IndexEvidence {
            book: Some(&book),
            current: &published,
            published_snapshot: Some(&published),
            history_union: Some(&union),
            history_only: vec![],
            current_publish_serial: Some(2),
            base: None,
            jsonl: None,
        };
        let checks3 = check_release_index(&ev3);
        assert!(checks3
            .iter()
            .any(|c| c.name == "索引与历史无 SHA 冲突" && !c.ok));

        /* 已撤回复活回 Active 不允许（相对基线状态只能保持或变得更严格） */
        let mut withdrawn = published.clone();
        withdraw(&mut withdrawn, "preset-v0.0.20.12");
        let ev4 = IndexEvidence {
            book: Some(&book),
            current: &published,
            published_snapshot: Some(&published),
            history_union: Some(&published),
            history_only: vec![],
            current_publish_serial: Some(2),
            base: Some(BaseEvidence {
                book: Some(&base_book),
                releases: Some(&withdrawn),
                base_publish_serial: Some(2),
                missing: false,
            }),
            jsonl: None,
        };
        let checks4 = check_release_index(&ev4);
        assert!(checks4
            .iter()
            .any(|c| c.name == "索引相对基线不收缩" && !c.ok));
    }

    #[test]
    fn base_book_must_not_shrink_and_serial_must_not_roll_back() {
        let published = vec![mkp("preset-v0.0.20.13", "A1/STANDARD", "s13")];
        let book = book_with(&[("preset-v0.0.20.13", "d13")], &[], "d13");
        let mut base_book = book.clone();
        base_book.entries.push(TagEntry {
            tag: "preset-v0.0.20.12".to_owned(),
            content_digest: "d12".to_owned(),
            published_at: "2026-12-23T00:00:00Z".to_owned(),
        });
        let base = BaseEvidence {
            book: Some(&base_book),
            releases: Some(&published),
            base_publish_serial: Some(2),
            missing: false,
        };
        let ev = IndexEvidence {
            book: Some(&book),
            current: &published,
            published_snapshot: Some(&published),
            history_union: Some(&published),
            history_only: vec![],
            current_publish_serial: Some(1),
            base: Some(base),
            jsonl: None,
        };
        let checks = check_release_index(&ev);
        assert!(checks
            .iter()
            .any(|c| c.name == "账本相对基线不自减" && !c.ok));
    }

    #[test]
    fn diff_index_reports_added_removed_and_sha_change() {
        let cur = vec![mkp("preset-v0.0.20.13", "A1/STANDARD", "s13")];
        let cand = vec![
            mkp("preset-v0.0.20.12", "A1/STANDARD", "s12"),
            mkp("preset-v0.0.20.13", "A1/STANDARD", "s13-new"),
        ];
        let d = diff_index(&cur, &cand);
        assert!(!d.identical);
        assert_eq!(d.added, vec!["preset-v0.0.20.12 @ A1/STANDARD".to_owned()]);
        assert!(d.removed.is_empty());
        assert_eq!(
            d.sha_changed,
            vec!["preset-v0.0.20.13 @ A1/STANDARD".to_owned()]
        );
        assert!(diff_index(&cur, &cur).identical);

        let removed = diff_index(&cur, &[]);
        assert_eq!(removed.removed.len(), 1);
        assert_eq!(removed.added.len(), 0);
    }
    fn line_with(
        kind: &str,
        tag: Option<&str>,
        published_at: &str,
        commit: &str,
        releases: Vec<AssetRelease>,
    ) -> IndexLine {
        IndexLine {
            schema: INDEX_LINE_SCHEMA,
            kind: kind.to_owned(),
            tag: tag.map(str::to_owned),
            published_at: published_at.to_owned(),
            commit_sha: commit.to_owned(),
            releases,
        }
    }

    #[test]
    fn jsonl_roundtrip_and_order_independent_derivation() {
        let mut r1 = mkp("preset-v0.0.20.12", "A1/STANDARD", "s12");
        r1.published_at = "2026-12-22T00:00:00Z".to_owned();
        r1.commit_sha = "c12".to_owned();
        let mut r2 = mkp("preset-v0.0.20.13", "A1/STANDARD", "s13");
        r2.published_at = "2026-12-23T00:00:00Z".to_owned();
        r2.commit_sha = "c13".to_owned();
        let r3 = mkp("preset-v0.0.20.13", "P1S/LITE", "s13b");

        let lines = seed_index_lines_from_releases(&[r1.clone(), r2.clone(), r3.clone()]);
        let text = render_index_lines(&lines).unwrap();
        let parsed = parse_index_lines(&text).unwrap();
        let derived = derive_release_index(&parsed).unwrap();
        assert_eq!(derived, vec![r1.clone(), r2.clone(), r3.clone()]);

        /* 行顺序打乱 → 派生结果与渲染后再派生的字节完全一致 */
        let mut shuffled = parsed.clone();
        shuffled.reverse();
        let derived_shuffled = derive_release_index(&shuffled).unwrap();
        assert_eq!(derived_shuffled, derived);
        assert_eq!(render_index_lines(&shuffled).unwrap(), text);

        /* 同身份同 SHA 后一行改状态 → 以最新行为准 */
        let mut withdrawn = r2.clone();
        withdraw(std::slice::from_mut(&mut withdrawn), "preset-v0.0.20.13");
        let mut later = line_with(
            "resources",
            None,
            "2026-12-24T00:00:00Z",
            "c14",
            vec![withdrawn.clone()],
        );
        later.releases[0].commit_sha = "c14".to_owned();
        let mut lines2 = parsed.clone();
        lines2.push(later);
        let derived2 = derive_release_index(&lines2).unwrap();
        assert_eq!(derived2[1].status, ReleaseStatus::Withdrawn);

        /* 同身份不同 SHA → 冲突报错 */
        let mut bad = r2.clone();
        bad.sha256 = "OTHER".to_owned();
        let conflict_line = line_with(
            "params",
            Some("preset-v0.0.20.14"),
            "2026-12-25T00:00:00Z",
            "c15",
            vec![bad],
        );
        let mut lines3 = parsed.clone();
        lines3.push(conflict_line);
        let err = derive_release_index(&lines3).unwrap_err();
        assert_eq!(
            err.message_code.as_deref(),
            Some(E_RELEASE_INDEX_CONFLICT_001)
        );
    }

    #[test]
    fn jsonl_parse_rejects_bad_line_with_raw() {
        let bad = r#"{"schema":1}"#;
        let err = parse_index_line(bad).unwrap_err();
        assert_eq!(err.message_code.as_deref(), Some(E_RELEASE_INDEX_FILE_001));
        assert!(err.detail.unwrap_or_default().contains(bad));

        let unknown = serde_json::json!({
            "schema": 99,
            "kind": "params",
            "tag": "preset-v0.0.20.14",
            "publishedAt": "2026-12-25T00:00:00Z",
            "commitSha": "c1",
            "releases": []
        })
        .to_string();
        let err2 = parse_index_line(&unknown).unwrap_err();
        assert_eq!(err2.message_code.as_deref(), Some(E_RELEASE_INDEX_FILE_001));

        let mut dup = mkp("preset-v0.0.20.14", "A1/STANDARD", "s1");
        dup.published_at = "2026-12-25T00:00:00Z".to_owned();
        let line = line_with(
            "params",
            Some("preset-v0.0.20.14"),
            "2026-12-25T00:00:00Z",
            "c1",
            vec![dup.clone(), dup],
        );
        let err3 = parse_index_line(&serde_json::to_string(&line).unwrap()).unwrap_err();
        assert_eq!(err3.message_code.as_deref(), Some(E_RELEASE_INDEX_FILE_001));
    }

    #[test]
    fn append_duplicate_idempotent_and_tag_reuse_rejected() {
        let mut a = mkp("preset-v0.0.20.14", "A1/STANDARD", "s14");
        a.published_at = "2026-12-25T00:00:00Z".to_owned();
        let line = line_with(
            "params",
            Some("preset-v0.0.20.14"),
            "2026-12-25T00:00:00Z",
            "c1",
            vec![a.clone()],
        );
        let (once, changed) = append_index_batch(&[], &line).unwrap();
        assert!(changed);
        assert_eq!(once, vec![line.clone()]);

        let (again, changed2) = append_index_batch(&once, &line).unwrap();
        assert!(!changed2);
        assert_eq!(again, once);

        let mut diff = line.clone();
        diff.releases[0].sha256 = "s14-diff".to_owned();
        let err = append_index_batch(&once, &diff).unwrap_err();
        assert_eq!(err.message_code.as_deref(), Some("E_PUBLISH_TAG_REUSE_001"));

        let res1 = line_with("resources", None, "2026-12-25T01:00:00Z", "c2", vec![]);
        let res2 = line_with("resources", None, "2026-12-25T02:00:00Z", "c3", vec![]);
        let (two, changed3) = append_index_batch(&once, &res1).unwrap();
        assert!(changed3);
        let (three, changed4) = append_index_batch(&two, &res2).unwrap();
        assert!(changed4);
        assert_eq!(three.len(), 3, "资源类空批次行可各自追加");
    }

    #[test]
    fn check_jsonl_checks_match_derived_and_report_file_problems() {
        let mut a = mkp("preset-v0.0.20.13", "A1/STANDARD", "s13");
        a.published_at = "2026-12-23T00:00:00Z".to_owned();
        a.commit_sha = "c1".to_owned();
        let lines = vec![line_with(
            "params",
            Some("preset-v0.0.20.13"),
            "2026-12-23T00:00:00Z",
            "c1",
            vec![a.clone()],
        )];
        let book = book_with(&[("preset-v0.0.20.13", "d13")], &[], "d13");

        let ok = check_jsonl_checks(Some(&book), Some(&lines), None, &[a.clone()]);
        assert!(all_ok(&ok), "{}", failures_text(&ok));

        /* 目录缺少派生条目 → 派生一致红 */
        let mismatch = check_jsonl_checks(Some(&book), Some(&lines), None, &[]);
        assert!(mismatch.iter().any(|c| c.name == "索引派生一致" && !c.ok));

        /* 账本有历史但文件缺失 → 三个文件判据都红 */
        let missing = check_jsonl_checks(Some(&book), None, None, &[a.clone()]);
        assert!(missing.iter().any(|c| c.name == "索引文件可解析" && !c.ok));
        assert!(missing.iter().any(|c| c.name == "索引派生一致" && !c.ok));

        /* 解析失败 */
        let broken = check_jsonl_checks(Some(&book), None, Some("第 1 行解析失败"), &[a.clone()]);
        assert!(broken.iter().any(|c| c.name == "索引文件可解析" && !c.ok));

        /* 批次 Tag 未入账 */
        let mut book2 = book.clone();
        book2.entries.clear();
        book2.latest_tag = None;
        let unbooked = check_jsonl_checks(Some(&book2), Some(&lines), None, &[a]);
        assert!(unbooked
            .iter()
            .any(|c| c.name == "索引批次 Tag 已入账" && !c.ok));

        /* 从未发布过且没有文件 → 合法 */
        let fresh = Book::new_line("support-ease");
        let empty = check_jsonl_checks(Some(&fresh), None, None, &[]);
        assert!(all_ok(&empty), "{}", failures_text(&empty));
    }

    #[test]
    fn full_check_jsonl_shrink_and_write_permission() {
        let mut a12 = mkp("preset-v0.0.20.12", "A1/STANDARD", "s12");
        a12.published_at = "2026-12-22T00:00:00Z".to_owned();
        a12.commit_sha = "c12".to_owned();
        let mut a13 = mkp("preset-v0.0.20.13", "A1/STANDARD", "s13");
        a13.published_at = "2026-12-23T00:00:00Z".to_owned();
        a13.commit_sha = "c13".to_owned();
        let book = book_with(
            &[("preset-v0.0.20.12", "d12"), ("preset-v0.0.20.13", "d13")],
            &[],
            "d13",
        );
        let base_book = book.clone();

        let base_cat_lines = vec![
            line_with(
                "params",
                Some("preset-v0.0.20.12"),
                "2026-12-22T00:00:00Z",
                "c12",
                vec![a12.clone()],
            ),
            line_with(
                "params",
                Some("preset-v0.0.20.13"),
                "2026-12-23T00:00:00Z",
                "c13",
                vec![a13.clone()],
            ),
        ];
        let current = vec![a12.clone(), a13.clone()];
        let base_releases = vec![a12.clone()];

        /* jsonl 相对基线少了 20.12 条 → 索引文件相对基线不收缩红 */
        let fewer_lines = vec![base_cat_lines[1].clone()];
        let ev = IndexEvidence {
            book: Some(&book),
            current: &current,
            published_snapshot: Some(&current),
            history_union: Some(&current),
            history_only: vec![],
            current_publish_serial: Some(2),
            base: Some(BaseEvidence {
                book: Some(&base_book),
                releases: Some(&base_releases),
                base_publish_serial: Some(2),
                missing: false,
            }),
            jsonl: Some(JsonlEvidence {
                lines: Some(&fewer_lines),
                parse_error: None,
                base_lines: Some(&base_cat_lines),
                base_parse_error: None,
                base_missing: false,
            }),
        };
        let checks = check_release_index(&ev);
        assert!(checks.iter().any(|c| c.name == "索引派生一致" && !c.ok));
        assert!(checks
            .iter()
            .any(|c| c.name == "索引文件相对基线不收缩" && !c.ok));
        assert!(checks
            .iter()
            .any(|c| c.name == "索引改动须经发布或合法恢复" && !c.ok));

        /* 合法恢复：基线空、账本未变、当前 catalog 与 jsonl 都等于已发布快照 → 绿 */
        let empty_base: Vec<AssetRelease> = vec![];
        let empty_base_jsonl: Vec<IndexLine> = vec![];
        let ev_recover = IndexEvidence {
            book: Some(&book),
            current: &current,
            published_snapshot: Some(&current),
            history_union: Some(&current),
            history_only: vec![],
            current_publish_serial: Some(2),
            base: Some(BaseEvidence {
                book: Some(&base_book),
                releases: Some(&empty_base),
                base_publish_serial: Some(2),
                missing: false,
            }),
            jsonl: Some(JsonlEvidence {
                lines: Some(&base_cat_lines),
                parse_error: None,
                base_lines: Some(&empty_base_jsonl),
                base_parse_error: None,
                base_missing: false,
            }),
        };
        let recovered = check_release_index(&ev_recover);
        assert!(all_ok(&recovered), "{}", failures_text(&recovered));
    }
}
