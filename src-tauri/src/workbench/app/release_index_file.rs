//! **发布索引真源的磁盘读写**：`preset-data/production/release-index.jsonl`。
//!
//! - 与 `publish-tag.json` 同层（交付根父目录），不进 `delivery/`、不直接交付客户端；
//! - 只允许真发布事务与 `rebuild-index` 恢复写入；生成器只读；
//! - 追加只保留旧字节不变（旧内容 + 新行），写回走原子替换。

use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;
use crate::runtime::catalog::AssetRelease;
use crate::workbench::app::publish_book::Book;

use super::release_index::{
    append_index_batch, check_jsonl_checks, derive_release_index, failures_text,
    fs_check_release_index, has_history, parse_index_lines, render_index_line, render_index_lines,
    IndexLine,
};

/// 真源文件名。
pub const RELEASE_INDEX_FILE: &str = "release-index.jsonl";
/// 相对仓库根的路径（与 `publish-tag.json` 同层）。
pub const RELEASE_INDEX_REL: &str = "preset-data/production/release-index.jsonl";

/// 真源文件落点：真实布局在交付根父目录（production 根）；临时夹具目录（名字不是
/// `delivery`）就放它自己里面 —— 与 `publish_book::book_path` 同一口径。
pub fn release_index_path(delivery_root: &Path) -> PathBuf {
    let is_delivery_dir = delivery_root
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "delivery");
    let base = if is_delivery_dir {
        delivery_root.parent().unwrap_or(delivery_root)
    } else {
        delivery_root
    };
    base.join(RELEASE_INDEX_FILE)
}

/// 一次读盘的结果：`(lines, parse_error)`；文件缺失为 `(None, None)`。
pub type LoadedIndex = (Option<Vec<IndexLine>>, Option<String>);

/// 读盘并解析 `release-index.jsonl`。文件存在但解析失败时返回 `(None, Some(detail))`，
/// 不把坏行悄悄跳过。
pub fn inspect(delivery_root: &Path) -> Result<LoadedIndex, AppError> {
    let path = release_index_path(delivery_root);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, None)),
        Err(e) => {
            return Err(AppError::io("读不到 release-index.jsonl")
                .with_detail(format!("{}：{e}", path.display())))
        }
    };
    match parse_index_lines(&text) {
        Ok(lines) => Ok((Some(lines), None)),
        Err(e) => Ok((
            None,
            Some(format!("{}（{}）", e.message, e.detail.unwrap_or_default())),
        )),
    }
}

/// 生成 / 校验用：读 jsonl 并派生发布索引。
///
/// - 账本记过发布历史而 jsonl 缺失/为空/解析失败/冲突/基础校验不通过 ⇒ 返回带 `code`
///   的错误（不自动兜底；修复走 `presets rebuild-index`）；
/// - 从未发布过且没有 jsonl ⇒ 空索引；
/// - 其余错误（冲突 / 行非法）保留它们自己的稳定错误码。
pub fn load_derived(
    delivery_root: &Path,
    book: Option<&Book>,
    code: &str,
    hint: &str,
) -> Result<Vec<AssetRelease>, AppError> {
    let (lines, parse_error) = inspect(delivery_root)?;
    if let Some(e) = parse_error {
        return Err(
            AppError::invalid_argument(format!("{hint}：release-index.jsonl 解析失败"))
                .with_message_code(code)
                .with_detail(e),
        );
    }
    let hist = book.is_some_and(has_history);
    let Some(lines) = lines else {
        if hist {
            return Err(
                AppError::invalid_argument(format!("{hint}：缺少 release-index.jsonl"))
                    .with_message_code(code)
                    .with_detail(
                        "账本已有发布历史，但 preset-data/production/release-index.jsonl 不存在；运行 presets rebuild-index --check 查看可恢复内容",
                    ),
            );
        }
        return Ok(Vec::new());
    };
    if lines.is_empty() && hist {
        return Err(
            AppError::invalid_argument(format!("{hint}：release-index.jsonl 为空"))
                .with_message_code(code)
                .with_detail("账本已有发布历史，但真源文件没有任何发布行；运行 presets rebuild-index --check 查看可恢复内容"),
        );
    }
    let derived = derive_release_index(&lines)?;
    let Some(book) = book else {
        return Ok(derived);
    };
    let mut failed = fs_check_release_index(book, &derived)
        .into_iter()
        .filter(|c| !c.ok)
        .collect::<Vec<_>>();
    failed.extend(
        check_jsonl_checks(Some(book), Some(&lines), None, &derived)
            .into_iter()
            .filter(|c| !c.ok),
    );
    if failed.is_empty() {
        Ok(derived)
    } else {
        Err(
            AppError::invalid_argument(format!("{hint}：发布索引真源校验失败"))
                .with_message_code(code)
                .with_detail(failures_text(&failed)),
        )
    }
}

/// 校验并规范化写回（`rebuild-index --confirm` / 测试 / 初始迁移）。
pub fn write_lines(delivery_root: &Path, lines: &[IndexLine]) -> Result<usize, AppError> {
    let text = render_index_lines(lines)?;
    let path = release_index_path(delivery_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::io("建不出发布索引目录").with_detail(e.to_string()))?;
    }
    atomic_write(&path, text.as_bytes())?;
    Ok(lines.len())
}

/// 一次追加的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppendReport {
    /// 这次真的追加了（完全相同的行已存在则 `false`）。
    pub appended: bool,
    /// 追加后的总行数。
    pub line_count: usize,
}

/// 原子追加一行：旧文件字节原样保留（只在其后补新行），同 tag 同内容幂等、异内容拒绝。
/// 新文件先写盘再返回；追加顺序与内容都会保留上一行一字不改。
pub fn append_batch(delivery_root: &Path, batch: &IndexLine) -> Result<AppendReport, AppError> {
    let path = release_index_path(delivery_root);
    let old_text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(AppError::io("读不到 release-index.jsonl")
                .with_detail(format!("{}：{e}", path.display())))
        }
    };
    let lines = if old_text.trim().is_empty() {
        Vec::new()
    } else {
        parse_index_lines(&old_text)?
    };
    let (new_lines, added) = append_index_batch(&lines, batch)?;
    if !added {
        return Ok(AppendReport {
            appended: false,
            line_count: new_lines.len(),
        });
    }
    let mut next_text = old_text.clone();
    if !next_text.is_empty() && !next_text.ends_with('\n') {
        next_text.push('\n');
    }
    next_text.push_str(&render_index_line(batch)?);
    next_text.push('\n');
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::io("建不出发布索引目录").with_detail(e.to_string()))?;
    }
    atomic_write(&path, next_text.as_bytes())?;
    Ok(AppendReport {
        appended: true,
        line_count: new_lines.len(),
    })
}

/// 文本形态的便捷读取（测试 / 校验用）。
pub fn read_text(delivery_root: &Path) -> Result<Option<String>, AppError> {
    let path = release_index_path(delivery_root);
    match std::fs::read_to_string(&path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::io("读不到 release-index.jsonl")
            .with_detail(format!("{}：{e}", path.display()))),
    }
}

/// 写回整份文本（恢复/测试夹具用；同样先校验每行合法）。
pub fn write_text(delivery_root: &Path, text: &str) -> Result<(), AppError> {
    let lines = parse_index_lines(text)?;
    write_lines(delivery_root, &lines)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::release_index::{IndexLine, INDEX_LINE_SCHEMA};
    use super::*;
    use crate::runtime::asset_release::make_release;
    use crate::runtime::catalog::{AssetKind, AssetRelease};

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().expect("临时目录")
    }

    fn mkp(tag: &str, key: &str, sha: &str, at: &str, commit: &str) -> AssetRelease {
        let mut r = make_release(
            AssetKind::Mkp,
            key,
            tag.strip_prefix("preset-v").unwrap_or(tag),
            tag,
            commit,
            sha,
            at,
            None,
            None,
        );
        r.published_at = at.to_owned();
        r
    }

    fn line(
        kind: &str,
        tag: Option<&str>,
        at: &str,
        commit: &str,
        releases: Vec<AssetRelease>,
    ) -> IndexLine {
        IndexLine {
            schema: INDEX_LINE_SCHEMA,
            kind: kind.to_owned(),
            tag: tag.map(str::to_owned),
            published_at: at.to_owned(),
            commit_sha: commit.to_owned(),
            releases,
        }
    }

    #[test]
    fn append_preserves_old_bytes_and_is_idempotent() {
        let d = tmp();
        assert_eq!(inspect(d.path()).unwrap(), (None, None));

        let r1 = mkp(
            "preset-v0.0.20.13",
            "A1/STANDARD",
            "s13",
            "2026-12-23T00:00:00Z",
            "c13",
        );
        let l1 = line(
            "params",
            Some("preset-v0.0.20.13"),
            "2026-12-23T00:00:00Z",
            "c13",
            vec![r1.clone()],
        );
        let rep = append_batch(d.path(), &l1).unwrap();
        assert!(rep.appended);
        assert_eq!(rep.line_count, 1);
        let text1 = read_text(d.path()).unwrap().unwrap();
        assert!(text1.ends_with('\n'));

        let rep2 = append_batch(d.path(), &l1).unwrap();
        assert!(!rep2.appended, "完全相同的行幂等");
        assert_eq!(read_text(d.path()).unwrap().unwrap(), text1);

        let l2 = line("resources", None, "2026-12-25T00:00:00Z", "c14", vec![]);
        let rep3 = append_batch(d.path(), &l2).unwrap();
        assert!(rep3.appended);
        let text2 = read_text(d.path()).unwrap().unwrap();
        assert!(text2.starts_with(&text1), "旧文件字节必须原样保留在开头");
        assert_eq!(text2.lines().count(), 2);

        /* 读回后派生出的就是原条目 */
        let (lines, err) = inspect(d.path()).unwrap();
        assert!(err.is_none());
        let derived = derive_release_index(&lines.unwrap()).unwrap();
        assert_eq!(derived, vec![r1]);
    }

    #[test]
    fn inspect_reports_parse_error_and_load_derived_honours_history() {
        let d = tmp();
        let path = release_index_path(d.path());
        crate::fsx::atomic::atomic_write(&path, b"{not json}\n").unwrap();
        let (lines, err) = inspect(d.path()).unwrap();
        assert!(lines.is_none());
        assert!(err.is_some());

        let mut book = Book::new_line("support-ease");
        book.entries
            .push(crate::workbench::app::publish_book::TagEntry {
                tag: "preset-v0.0.20.13".to_owned(),
                content_digest: "d13".to_owned(),
                published_at: "2026-12-23T00:00:00Z".to_owned(),
            });
        book.latest_tag = Some("preset-v0.0.20.13".to_owned());
        book.catalog_hash = "d13".to_owned();

        let e = load_derived(d.path(), Some(&book), "E_X", "生成").unwrap_err();
        assert_eq!(e.message_code.as_deref(), Some("E_X"));

        /* 文件缺失且账本有历史 ⇒ 报错；无历史 ⇒ 空索引 */
        let d2 = tmp();
        let e2 = load_derived(d2.path(), Some(&book), "E_X", "生成").unwrap_err();
        assert_eq!(e2.message_code.as_deref(), Some("E_X"));
        let fresh = Book::new_line("support-ease");
        assert!(load_derived(d2.path(), Some(&fresh), "E_X", "生成")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn write_lines_roundtrip() {
        let d = tmp();
        let r = mkp(
            "preset-v0.0.20.13",
            "A1/STANDARD",
            "s13",
            "2026-12-23T00:00:00Z",
            "c13",
        );
        let lines = vec![line(
            "params",
            Some("preset-v0.0.20.13"),
            "2026-12-23T00:00:00Z",
            "c13",
            vec![r.clone()],
        )];
        assert_eq!(write_lines(d.path(), &lines).unwrap(), 1);
        let text = read_text(d.path()).unwrap().unwrap();
        assert_eq!(text.lines().count(), 1);
        let parsed = parse_index_lines(&text).unwrap();
        assert_eq!(derive_release_index(&parsed).unwrap(), vec![r]);
    }
}
