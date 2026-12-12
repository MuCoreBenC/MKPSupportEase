//! 来源更新时间：交付快照最近一次**实际数据变更**的 Git 提交。
//!
//! 时间只随数据走，不随软件代码提交、服务器启动、软件编译或单纯重新生成 Catalog 而变。
//! 事实源是 `presets/` 下真正参与 Catalog 构建的权威文件；旧交付产物 `presets/delivery/`
//! 与全部代码目录一律排除。
//!
//! 生成阶段算好（完整 commit SHA + 提交者时间）烘焙进 catalog，随交付快照下发，
//! 因此本地服务器与远端服务器提供的同一份快照显示同一个值。

use std::path::Path;
use std::process::Command;

/// 参与交付快照、决定来源更新时间的权威源（相对仓库根）。
///
/// 与 `Presets::load_from` / `RuleTable::load_from_repo` 的实际读取集合一致，
/// 不含 `presets/delivery/`（旧体系产物）、`catalog.generated.json`（编译产物）、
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
}
