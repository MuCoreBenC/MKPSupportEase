//! 来源更新时间：交付快照最近一次**实际数据变更**的 Git 提交。
//!
//! 时间只随数据走，不随软件代码提交、服务器启动、软件编译或单纯重新生成 Catalog 而变。
//! 事实源是 `presets/` 下真正参与 Catalog 构建的权威文件；旧交付产物 `preset-data/production/delivery/`
//! 与全部代码目录一律排除。
//!
//! 生成阶段算好（完整 commit SHA + 提交者时间）烘焙进 catalog，随交付快照下发，
//! 因此本地服务器与远端服务器提供的同一份快照显示同一个值。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// 参与交付快照、决定来源更新时间的权威源（相对仓库根）。
///
/// 与 `Presets::load_from` / `RuleTable::load_from_repo` 的实际读取集合一致，
/// 不含 `preset-data/production/delivery/`（旧体系产物）、`catalog.generated.json`（编译产物）、
/// `src/` `scripts/` `src-tauri/`（软件代码）。
pub const DATA_SOURCE_PATHS: &[&str] = &[
    "presets/brands.toml",
    "presets/machines",
    "presets/forbidden_zones",
    "presets/plates",
    "presets/assets.toml",
    "presets/assets",
    "presets/bundles.toml",
    "presets/registry",
    "presets/layout_schema.toml",
    "presets/structure-signatures.toml",
    "presets/development-fixtures",
];

/// 一次数据变更的追溯事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceChange {
    /// 完整 commit SHA（40/64 位十六进制）
    pub commit: String,
    /// 提交者时间（RFC3339，带偏移）
    pub at: String,
}

/// 查当前仓库里权威源最近一次已提交的数据变更。
///
/// 返回 `None` 的三种情况都**如实说不知道**，不拿相邻时间顶：
/// - 任一权威源路径有未提交修改（staged / unstaged / untracked）⇒ 上次提交时间已不代表当前数据；
/// - 这些路径从未提交过（例如临时仓库只有未跟踪数据）；
/// - git 不可用 / 不在仓库里。
pub fn data_change(repo: &Path) -> Option<SourceChange> {
    if has_uncommitted_data(repo) {
        return None;
    }
    let output = Command::new("git")
        .args(["log", "-1", "--format=%H%x1f%cI", "--"])
        .args(DATA_SOURCE_PATHS)
        .current_dir(repo)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let line = String::from_utf8(output.stdout).ok()?;
    let line = line.lines().next()?.trim();
    let (commit, at) = line.split_once('\x1f')?;
    let valid =
        (commit.len() == 40 || commit.len() == 64) && commit.bytes().all(|b| b.is_ascii_hexdigit());
    if !valid || at.is_empty() {
        return None;
    }
    Some(SourceChange {
        commit: commit.to_owned(),
        at: at.to_owned(),
    })
}

/// 权威源路径是否存在未提交修改（含 staged / unstaged / untracked）。
pub fn has_uncommitted_data(repo: &Path) -> bool {
    let output = Command::new("git")
        .args(["status", "--porcelain=v1", "--untracked-files=all", "--"])
        .args(DATA_SOURCE_PATHS)
        .current_dir(repo)
        .output();
    match output {
        Ok(o) if o.status.success() => !String::from_utf8_lossy(&o.stdout).trim().is_empty(),
        _ => true, // git 不可用就当不知道，不冒充"干净"
    }
}

/// 一份资产在生成时对应的 Git 来源快照。
///
/// 「来自哪个仓库、哪个平台、哪条 ref、哪个完整提交、仓库内哪个路径、字节摘要多少」
/// 分开记录：分支会移动，提交不会；工作区有未提交数据时 `commit` 置空并标 `dirty`，
/// 不拿旧提交冒充当前数据。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSourceSnapshot {
    /// 资产台账 id（`presets/assets.toml` 的 `id`；认不出为 `None`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    /// 逻辑资产键：MKP = `machineId/versionId`，其余资产 = 资产 id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_key: Option<String>,
    /// 归一后的仓库 `owner/repo`（或自建主机的 `host/path`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// 平台短名（`github` / `gitee` / 主机名）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// 生成时的分支 / 标签（detached 认不出就是 `None`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    /// 完整 commit SHA（40/64 位 hex）。工作区脏 / 不在 git 仓库 ⇒ `None`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// 权威源路径有未提交修改（或 git 不可用）—— 提交信息不可信
    #[serde(default)]
    pub dirty: bool,
    /// 仓库内路径（`/` 分隔、不含盘符）
    pub repo_path: String,
    /// 该文件在生成读取时的 SHA-256（读不到为 `None`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// 仓库级 Git 事实（一次 git 命令组，供多个资产快照复用）。
struct GitInfo {
    repository: Option<String>,
    platform: Option<String>,
    git_ref: Option<String>,
    commit: Option<String>,
    dirty: bool,
}

fn git_text(repo: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// 从远端地址推出 `(platform, repository)`。GitHub / Gitee 归一成 `platform`，
/// 其它主机用主机名；地址认不出返回 `(None, None)`，不猜。
fn parse_repo_remote(url: &str) -> (Option<String>, Option<String>) {
    let raw = url.trim();
    if raw.is_empty() {
        return (None, None);
    }
    let (host, path) = if let Some(rest) = raw.split_once("://").map(|(_, r)| r) {
        // https://github.com/owner/repo.git 或 ssh://git@host/owner/repo
        let host_end = rest.find('/').unwrap_or(rest.len());
        let host_raw = &rest[..host_end];
        let host = host_raw
            .rsplit('@')
            .next()
            .unwrap_or(host_raw)
            .to_ascii_lowercase();
        (host, rest[host_end..].trim_matches('/'))
    } else if let Some((userhost, path)) = raw.split_once(':') {
        // git@github.com:owner/repo.git
        let host = userhost
            .rsplit('@')
            .next()
            .unwrap_or(userhost)
            .to_ascii_lowercase();
        (host, path.trim_matches('/'))
    } else {
        return (None, None);
    };
    let path = path.trim_end_matches(".git").trim_matches('/');
    if path.is_empty() {
        return (None, None);
    }
    let platform = if host == "github.com" || host.ends_with(".githubusercontent.com") {
        "github".to_owned()
    } else if host == "gitee.com" || host == "raw.gitee.com" {
        "gitee".to_owned()
    } else {
        host.clone()
    };
    if matches!(platform.as_str(), "github" | "gitee") {
        let mut parts = path.split('/');
        let owner = parts.next().unwrap_or("");
        let repo = parts.next().unwrap_or("");
        if owner.is_empty() || repo.is_empty() {
            return (None, None);
        }
        return (
            Some(platform),
            Some(format!(
                "{}/{}",
                owner.to_ascii_lowercase(),
                repo.to_ascii_lowercase()
            )),
        );
    }
    (
        Some(platform),
        Some(format!("{host}/{}", path.trim_matches('/'))),
    )
}

fn git_info(repo: &Path) -> Option<GitInfo> {
    let inside = git_text(repo, &["rev-parse", "--is-inside-work-tree"])?;
    if inside != "true" {
        return None;
    }
    let (platform, repository) = git_text(repo, &["remote", "get-url", "origin"])
        .map(|u| parse_repo_remote(&u))
        .unwrap_or((None, None));
    let git_ref = git_text(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .or_else(|| git_text(repo, &["describe", "--tags", "--exact-match"]));
    let dirty = has_uncommitted_data(repo);
    let commit = if dirty {
        None
    } else {
        git_text(repo, &["rev-parse", "HEAD"]).filter(|c| {
            (c.len() == 40 || c.len() == 64) && c.bytes().all(|b| b.is_ascii_hexdigit())
        })
    };
    Some(GitInfo {
        repository,
        platform,
        git_ref,
        commit,
        dirty,
    })
}

fn file_dirty(repo: &Path, rel: &str) -> bool {
    let out = Command::new("git")
        .args([
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--",
            rel,
        ])
        .current_dir(repo)
        .output();
    match out {
        Ok(o) if o.status.success() => !String::from_utf8_lossy(&o.stdout).trim().is_empty(),
        _ => true,
    }
}

/// 一份文件的 Git 来源快照。`rel` 是相对仓库根的路径（`/` 分隔）。
/// 仓库不可用 / 不在 git 里时仍返回记录（字段为空、`dirty=false`、`commit=None`），
/// 由界面如实显示「未知」，不编造提交。
pub fn asset_snapshot(
    repo: &Path,
    repo_path: &str,
    asset_id: Option<String>,
    logical_key: Option<String>,
) -> AssetSourceSnapshot {
    let rel = repo_path
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_owned();
    let sha256 = std::fs::read(repo.join(&rel))
        .ok()
        .map(|b| crate::runtime::catalog::hex(&Sha256::digest(&b)));
    let info = git_info(repo);
    let (repository, platform, git_ref, dirty, commit) = match info {
        Some(i) => {
            let dirty = i.dirty || file_dirty(repo, &rel);
            let commit = if dirty { None } else { i.commit };
            (i.repository, i.platform, i.git_ref, dirty, commit)
        }
        None => (None, None, None, false, None),
    };
    AssetSourceSnapshot {
        asset_id,
        logical_key,
        repository,
        platform,
        git_ref,
        commit,
        dirty,
        repo_path: rel,
        sha256,
    }
}

/// 给交付目录的每个 `files[]` 条目挂上来源快照（键 = `CatalogFile.path`）。
///
/// 只记录仓库里真找得到的产物：先找交付产物 `preset-data/production/delivery/...`，再退回入库产物
/// `crates/preset/assets/presets/...`；资产 id 与逻辑键从 `catalog.assets` 对出来。
pub fn attach_asset_snapshots(repo: &Path, catalog: &mut crate::runtime::catalog::Catalog) {
    let mut out: BTreeMap<String, AssetSourceSnapshot> = BTreeMap::new();
    /* MKP 资产：machine/version → 资产 id（台账不存产物路径，按归属对） */
    let mut mkp_asset_ids: BTreeMap<(String, String), String> = BTreeMap::new();
    for a in &catalog.assets {
        if let (Some(m), Some(v)) = (a.machine_id.as_deref(), a.version_id.as_deref()) {
            mkp_asset_ids.insert((m.to_owned(), v.to_owned()), a.id.clone());
        }
    }
    for f in &catalog.files {
        let rel = if f.kind == crate::runtime::catalog::kind::PRESET {
            let product =
                Path::new("preset-data/production/delivery/mkp/presets").join(&f.file_name);
            let bundled = Path::new("crates/preset/assets/presets").join(&f.file_name);
            if repo.join(&product).is_file() {
                Some(product.to_string_lossy().replace('\\', "/"))
            } else if repo.join(&bundled).is_file() {
                Some(bundled.to_string_lossy().replace('\\', "/"))
            } else {
                None
            }
        } else if f.remote_root.as_deref() == Some("repo") {
            f.remote_path.clone()
        } else {
            f.remote_path.clone().or_else(|| {
                repo.join("presets/assets")
                    .join(&f.file_name)
                    .is_file()
                    .then(|| format!("presets/assets/{}", f.file_name))
            })
        };
        let Some(rel) = rel else { continue };
        let logical_key = if f.kind == crate::runtime::catalog::kind::PRESET {
            if f.version_id.is_empty() {
                Some(f.machine_id.clone())
            } else {
                Some(format!("{}/{}", f.machine_id, f.version_id))
            }
        } else {
            None
        };
        let asset_id = if f.kind == crate::runtime::catalog::kind::PRESET {
            mkp_asset_ids
                .get(&(f.machine_id.clone(), f.version_id.clone()))
                .cloned()
        } else {
            catalog
                .assets
                .iter()
                .find(|a| {
                    crate::runtime::catalog::dest_of_asset(a).as_deref() == Some(f.path.as_str())
                })
                .map(|a| a.id.clone())
        };
        out.insert(
            f.path.clone(),
            asset_snapshot(repo, &rel, asset_id, logical_key),
        );
    }
    catalog.asset_source_snapshots = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn tmp_repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("临时目录");
        let repo = dir.path().to_path_buf();
        let run = |args: &[&str]| {
            let s = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("git 可调用");
            assert!(
                s.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&s.stderr)
            );
        };
        run(&["init", "-q"]);
        run(&["config", "user.name", "Test"]);
        run(&["config", "user.email", "test@example.com"]);
        /* 与真仓同款提交闸：从 main 切任务分支，绝不借放行开关。 */
        run(&["checkout", "-q", "-b", "test/data-time"]);
        (dir, repo)
    }

    fn write(repo: &Path, rel: &str, text: &str) {
        let p = repo.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        crate::fsx::atomic::atomic_write(&p, text.as_bytes()).unwrap();
    }

    fn commit(repo: &Path, msg: &str) {
        let s = Command::new("git")
            .args(["add", "-A"])
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(s.status.success());
        let s = Command::new("git")
            .args(["commit", "-q", "-m", msg])
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(s.status.success(), "{}", String::from_utf8_lossy(&s.stderr));
    }

    /// 同一份交付字节从本地文件与远端缓冲读入，来源时间字段必须逐字一致。
    #[test]
    fn source_time_is_identical_from_local_and_remote_bytes() {
        use crate::runtime::catalog::Catalog;

        let (_dir, repo) = tmp_repo();
        write(&repo, "presets/assets.toml", "v = 1\n");
        commit(&repo, "data");
        let change = data_change(&repo).expect("干净数据可追溯");
        let mut catalog = Catalog::default();
        catalog.catalog_schema = crate::runtime::catalog::CATALOG_SCHEMA;
        catalog.source_updated_at = Some(change.at.clone());
        catalog.source_updated_commit = Some(change.commit.clone());
        let bytes = catalog.to_pretty_json().expect("可序列化");

        let from_local = Catalog::parse(bytes.as_bytes()).expect("本地字节可解析");
        let from_remote = Catalog::parse(bytes.as_bytes()).expect("远端字节同样可解析");
        assert_eq!(from_local.source_updated_at, from_remote.source_updated_at);
        assert_eq!(
            from_local.source_updated_commit,
            from_remote.source_updated_commit
        );
        assert_eq!(
            from_local.source_updated_at.as_deref(),
            Some(change.at.as_str())
        );
    }

    /// 用户验收 A–E：软件代码提交不改时间；预设/规则变更改时间；脏数据报未知。
    #[test]
    fn source_time_follows_data_changes_not_code_commits() {
        let (_dir, repo) = tmp_repo();
        write(&repo, "src/main.rs", "fn main() {}");
        write(&repo, "presets/assets.toml", "v = 1\n");
        write(
            &repo,
            "presets/structure-signatures.toml",
            "minClient = '0.0.19'\n",
        );
        commit(&repo, "A: 初始数据 + 代码");

        let first = data_change(&repo).expect("已提交数据可追溯");
        assert_eq!(first.commit.len(), 40);

        write(&repo, "src/main.rs", "fn main() { println!(); }");
        commit(&repo, "B: 只改软件代码");
        let after_b = data_change(&repo).unwrap();
        assert_eq!(after_b, first, "A/B 纯代码提交不改变来源更新时间");

        write(&repo, "presets/assets.toml", "v = 2\n");
        commit(&repo, "C: 改预设资产");
        let after_c = data_change(&repo).unwrap();
        assert_ne!(after_c.commit, first.commit, "C 更新为数据变更提交");

        write(&repo, "src/main.rs", "fn main() { println!(\"x\"); }");
        commit(&repo, "D: 再改代码");
        assert_eq!(data_change(&repo).unwrap(), after_c, "D 保持 C 的时间");

        write(
            &repo,
            "presets/structure-signatures.toml",
            "minClient = '0.0.20'\n",
        );
        commit(&repo, "E: 改兼容范围");
        let after_e = data_change(&repo).unwrap();
        assert_ne!(after_e.commit, after_c.commit, "E 更新为规则变更提交");

        write(&repo, "presets/assets.toml", "v = 3\n");
        assert!(has_uncommitted_data(&repo), "未提交数据修改要被发现");
        assert!(data_change(&repo).is_none(), "脏数据不冒充上次提交时间");
    }

    #[test]
    fn remote_url_normalizes_platform_and_repo() {
        assert_eq!(
            parse_repo_remote("git@github.com:MuCoreBenC/MKPSupportEase.git"),
            (
                Some("github".to_owned()),
                Some("mucorebenc/mkpsupportease".to_owned())
            )
        );
        assert_eq!(
            parse_repo_remote("https://gitee.com/MuCoreBenC/MKPSupportEase.git"),
            (
                Some("gitee".to_owned()),
                Some("mucorebenc/mkpsupportease".to_owned())
            )
        );
    }

    /// 干净工作区记完整 commit / ref / 仓库内路径 / SHA；脏工作区 commit 置空并标 dirty。
    #[test]
    fn asset_snapshot_records_commit_and_marks_dirty_unknown() {
        let (_dir, repo) = tmp_repo();
        write(&repo, "presets/assets/a.webp", "bytes");
        commit(&repo, "asset");
        let clean = asset_snapshot(
            &repo,
            "presets/assets/a.webp",
            Some("a-image".to_owned()),
            Some("a-image".to_owned()),
        );
        assert!(!clean.dirty);
        assert!(clean.commit.as_deref().is_some_and(|c| c.len() == 40));
        assert_eq!(clean.git_ref.as_deref(), Some("test/data-time"));
        assert_eq!(clean.repo_path, "presets/assets/a.webp");
        assert!(clean.sha256.is_some());

        write(&repo, "presets/assets/a.webp", "changed");
        let dirty = asset_snapshot(&repo, "presets/assets/a.webp", None, None);
        assert!(dirty.dirty);
        assert!(dirty.commit.is_none(), "脏工作区不拿旧提交冒充");
    }
}
