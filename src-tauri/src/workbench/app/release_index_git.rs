//! **发布索引的 git 历史读取**：给 `presets rebuild-index` / `verify` 提供各代
//! `catalog.json` 快照与基线文件读取。判据与重建逻辑在 [`super::release_index`]，
//! 这里只负责跑 git 与解析字节。

use std::path::Path;
use std::process::Command;

use crate::error::AppError;

use super::publish_book::sha256_hex;
use super::release_index::{canonical_index_lines, parse_index_lines, IndexLine, IndexSnapshot};

/// 正式交付面目录（相对仓库根）。
pub const DELIVERY_CATALOG_REL: &str = "preset-data/production/delivery/catalog.json";
/// 发布账本（相对仓库根）。
pub const PRODUCTION_BOOK_REL: &str = "preset-data/production/publish-tag.json";

fn run_git(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, AppError> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .output()
        .map_err(|e| AppError::io("调用 git 失败").with_detail(format!("{e}")))?;
    if !out.status.success() {
        return Err(
            AppError::invalid_argument(format!("git {} 失败", args.join(" ")))
                .with_detail(String::from_utf8_lossy(&out.stderr).trim().to_owned()),
        );
    }
    Ok(out.stdout)
}

/// 仓库是不是浅克隆。浅克隆里历史不完整，重建/交叉校验都会得出错误结论，必须显式报错。
pub fn ensure_full_history(repo_root: &Path) -> Result<(), AppError> {
    let out = run_git(repo_root, &["rev-parse", "--is-shallow-repository"])?;
    if String::from_utf8_lossy(&out).trim() == "true" {
        return Err(AppError::invalid_argument(
            "当前仓库是浅克隆，git 历史不完整，无法重建或交叉校验发布索引",
        )
        .with_detail("请先执行 git fetch --unshallow（或 git fetch --all）再重试"));
    }
    Ok(())
}

/// 读某个 git ref 下的文件文本（不存在返回 `Ok(None)`，其他 git 错误报错）。
pub fn read_text_at(
    repo_root: &Path,
    git_ref: &str,
    rel_path: &str,
) -> Result<Option<String>, AppError> {
    let spec = format!("{git_ref}:{rel_path}");
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["show", &spec])
        .output()
        .map_err(|e| AppError::io("调用 git 失败").with_detail(format!("{e}")))?;
    if !out.status.success() {
        /* ref 存在但路径不存在（或该 ref 不存在）都按"读不到"报；调用方决定怎么标。 */
        return Ok(None);
    }
    String::from_utf8(out.stdout)
        .map(Some)
        .map_err(|e| AppError::corrupted("git 读出的文件不是 UTF-8").with_detail(e.to_string()))
}

/// 读取历史里所有改动过 `preset-data/production/delivery/catalog.json` 的提交，
/// 按（提交时间升序, SHA）排序后解析成索引快照表。
///
/// 解析不了的历史目录（坏提交）跳过，不阻断重建；同提交同路径只收一份。
pub fn history_snapshots(repo_root: &Path) -> Result<Vec<IndexSnapshot>, AppError> {
    ensure_full_history(repo_root)?;
    let out = run_git(
        repo_root,
        &[
            "log",
            "--all",
            "--format=%H%x09%ct",
            "--",
            DELIVERY_CATALOG_REL,
        ],
    )?;
    let text = String::from_utf8_lossy(&out);
    let mut commits: Vec<(u64, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let sha = parts.next().unwrap_or("").to_owned();
        let ct: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if !sha.is_empty() && sha.len() == 40 {
            commits.push((ct, sha));
        }
    }
    commits.sort();
    commits.dedup_by(|a, b| a.1 == b.1);

    let mut snapshots: Vec<IndexSnapshot> = Vec::new();
    for (_, commit) in commits {
        let spec = format!("{commit}:{DELIVERY_CATALOG_REL}");
        let out = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args(["show", &spec])
            .output()
            .map_err(|e| AppError::io("调用 git 失败").with_detail(format!("{e}")))?;
        if !out.status.success() {
            continue;
        }
        let bytes = out.stdout;
        let Ok(catalog) = crate::runtime::Catalog::parse(&bytes) else {
            continue;
        };
        snapshots.push(IndexSnapshot {
            commit: commit.clone(),
            digest: sha256_hex(&bytes),
            releases: catalog.asset_releases,
        });
    }
    Ok(snapshots)
}

/// 读 `release-index.jsonl` 的 git 历史行：遍历改动过该路径的全部提交（旧→新），
/// 解析每个版本里的行并做去重并集（坏版本跳过）；供 `rebuild-index` 在 catalog
/// 历史快照不可用时兜底。
pub fn history_jsonl_lines(repo_root: &Path) -> Result<Vec<IndexLine>, AppError> {
    ensure_full_history(repo_root)?;
    let rel = super::release_index_file::RELEASE_INDEX_REL;
    let out = run_git(
        repo_root,
        &["log", "--all", "--format=%H%x09%ct", "--", rel],
    )?;
    let text = String::from_utf8_lossy(&out);
    let mut commits: Vec<(u64, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let sha = parts.next().unwrap_or("").to_owned();
        let ct: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if sha.len() == 40 {
            commits.push((ct, sha));
        }
    }
    commits.sort();
    commits.dedup_by(|a, b| a.1 == b.1);

    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut lines: Vec<IndexLine> = Vec::new();
    for (_, commit) in commits {
        let Ok(Some(text)) = read_text_at(repo_root, &commit, rel) else {
            continue;
        };
        let Ok(parsed) = parse_index_lines(&text) else {
            continue;
        };
        for line in parsed {
            let key = serde_json::to_string(&line).unwrap_or_default();
            if seen.insert(key) {
                lines.push(line);
            }
        }
    }
    Ok(canonical_index_lines(&lines))
}

/// 仓库根（从交付根往上推：`<repo>/preset-data/production/delivery` → `<repo>`）。
pub fn repo_root_of_delivery(delivery_root: &Path) -> Option<std::path::PathBuf> {
    let mut cur = delivery_root.to_path_buf();
    for _ in 0..4 {
        if cur.join("preset-data").join("production").is_dir() && cur.join(".git").exists() {
            return Some(cur);
        }
        cur = cur.parent()?.to_path_buf();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_root_is_found_from_delivery_root() {
        let repo = crate::workbench::paths::repo_root();
        let delivery = repo.join("preset-data/production/delivery");
        assert_eq!(repo_root_of_delivery(&delivery), Some(repo.clone()));
        assert_eq!(
            repo_root_of_delivery(std::path::Path::new("/nonexistent")),
            None
        );
    }
    #[test]
    fn history_jsonl_lines_reads_all_commits_without_duplicating() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .expect("git");
            assert!(
                out.status.success(),
                "git {args:?} 失败：{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "t"]);
        let rel = crate::workbench::app::release_index_file::RELEASE_INDEX_REL;
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let l1 = r#"{"schema":1,"kind":"resources","publishedAt":"2026-12-25T01:00:00Z","commitSha":"c1","releases":[]}"#;
        crate::fsx::atomic::atomic_write(&path, format!("{l1}\n").as_bytes()).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "--no-verify", "-q", "-m", "c1"]);
        let l2 = r#"{"schema":1,"kind":"resources","publishedAt":"2026-12-25T02:00:00Z","commitSha":"c2","releases":[]}"#;
        crate::fsx::atomic::atomic_write(&path, format!("{l1}\n{l2}\n").as_bytes()).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "--no-verify", "-q", "-m", "c2"]);

        let lines = history_jsonl_lines(root).unwrap();
        assert_eq!(lines.len(), 2, "两个版本的去重并集");
        assert!(lines[0].published_at < lines[1].published_at);
    }
}
