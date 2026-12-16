//! **分支隔离**：每个分支一个文件夹（`presets-local/<folder>/`）。
//!
//! 为什么按目录分而不是靠状态判断：用户在 A 分支下载过、又去 B 分支试一下，两边
//! 同名文件必须能同时存在，而且**互不认领**。靠「来源记录不同」去解释"这份不算你有"
//! 只是在界面上绕圈；各放各的目录，盘上就没有歧义。
//!
//! # 名字怎么定
//!
//! 文件夹名 = 分支名，清洗掉路径分隔符（`feat/x` → `feat-x`）。两个仓库都有 `main`
//! 那种重名，用 `-2`、`-3` 往后排 —— 分配结果记在 `run/branch-dirs.json`，**同一个
//! 源身份每次拿到的都是同一个文件夹**，不会因为重启换了顺序。
//!
//! # 没有分支的源
//!
//! 自建目录源（ref = `-`）没有分支概念，但**按身份里的主机与路径**分目录
//! （`custom#127.0.0.1:8787/delivery@-` → `127.0.0.1-8787-delivery`）。
//! 不编一个 `main` 出来 —— 那会让两个不同的目录源看起来是同一支。
//! `None` 只表示调用方没有源身份，比如还没配上源。
//!
//! # 没有来源的文件
//!
//! 导入 / 手拖进来的文件不属于任何分支，统一放 [`UNFILED`]。这个目录名不参与
//! 分支分配（清洗时会避开它）。

use postprocess::diag::messages;

use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::error::AppError;

use super::source_identity::{SourceIdentity, NO_REF};

/// 没有来源分支的那一支（导入 / 手拖）。分支文件夹分配时避开这个名字。
pub const UNFILED: &str = "_local";

/// 分配结果住哪：内部根的 `run/`，与其他运行索引同一层。
const MAP_FILE: &str = "run/branch-dirs.json";

/// 文件夹名最长多少个字符。用户根下还要拼文件名，留足余量。
const MAX_FOLDER_CHARS: usize = 48;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dirs {
    /// `平台#仓库@ref` → 文件夹名。**只增不改**：同一个身份不该换名字。
    #[serde(default)]
    by_key: BTreeMap<String, String>,
}

/// 更新线键（忽略 platform）：同仓库同分支的 Gitee / GitHub 镜像共用一格目录。
fn track_key_of(identity: &SourceIdentity) -> String {
    format!("{}@{}", identity.repo, identity.git_ref)
}

/// 当前身份该落哪个文件夹。`None` 只在没有身份时出现（调用方自己传 `None`）。
///
/// 镜像共享：同仓库同分支（不同 platform）共用一个目录；旧映射仍按完整 key 读出来
/// 作为兜底，找到后顺手把新键记进映射（只增不改）。
pub fn folder_for(root: &Path, identity: &SourceIdentity) -> Result<Option<String>, AppError> {
    let key = track_key_of(identity);
    let mut dirs = load(root);
    if let Some(dir) = dirs.by_key.get(&key) {
        return Ok(Some(dir.clone()));
    }
    /* 旧映射（按完整 `platform#repo@ref`）里已有同一 repo+ref ⇒ 复用原目录并记新键 */
    let legacy_suffix = format!("#{}@{}", identity.repo, identity.git_ref);
    if let Some((_, dir)) = dirs
        .by_key
        .iter()
        .find(|(k, _)| k.ends_with(&legacy_suffix))
        .map(|(k, v)| (k.clone(), v.clone()))
    {
        dirs.by_key.insert(key, dir.clone());
        save(root, &dirs)?;
        return Ok(Some(dir));
    }
    let used: BTreeSet<&str> = dirs.by_key.values().map(String::as_str).collect();
    let base = if identity.git_ref.is_empty() || identity.git_ref == NO_REF {
        /* 没有 ref：按主机 + 路径分，两个不同的目录源不共用一格 */
        clean(&identity.repo)
    } else {
        clean(&identity.git_ref)
    };
    let dir = pick(base, &used);
    dirs.by_key.insert(key, dir.clone());
    save(root, &dirs)?;
    Ok(Some(dir))
}

/// 新的分层布局落点：`presets-local/<machineId>/<versionId>/<track-folder>/<file>`
/// （数据源镜像不进入目录层级；身份仍由元数据决定，不靠目录名反推）。
/// 任一身份片段缺失返回 `None`，由调用方回落到旧的分支目录。
pub fn track_layout_dir(machine_id: &str, version_id: &str, git_ref: &str) -> Option<String> {
    let clean_seg = |s: &str| {
        let s = s.trim();
        if s.is_empty()
            || s == "."
            || s == ".."
            || s.chars()
                .any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        {
            None
        } else {
            Some(s.to_owned())
        }
    };
    let m = clean_seg(machine_id)?;
    let v = clean_seg(version_id)?;
    let track = clean(git_ref);
    Some(format!("{m}/{v}/{track}"))
}

/// 只读：这个身份之前分配过哪个文件夹（没有就是 `None`）。界面不写盘。
pub fn assigned(root: &Path, key: &str) -> Option<String> {
    load(root).by_key.get(key).cloned()
}

/// 已分配的全表（`平台#仓库@ref` → 文件夹）。
pub fn assignments(root: &Path) -> BTreeMap<String, String> {
    load(root).by_key
}

/// 分支名 → 目录名：先去掉数据空间路径尾巴（`/preset-data/...` 不参与目录名），
/// 再把路径分隔符与空白换成 `-`，避开 [`UNFILED`]，留一个非空名字。
fn clean(git_ref: &str) -> String {
    let branch = git_ref
        .split_once("/preset-data/")
        .map(|(head, _)| head)
        .unwrap_or(git_ref);
    let mut out = String::with_capacity(branch.len());
    for ch in branch.chars() {
        if ch.is_whitespace() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c| c == '.' || c == '-').to_owned();
    let mut name = if trimmed.is_empty() {
        "branch".to_owned()
    } else {
        trimmed
    };
    if name.chars().count() > MAX_FOLDER_CHARS {
        name = name.chars().take(MAX_FOLDER_CHARS).collect();
    }
    if name.eq_ignore_ascii_case(UNFILED) {
        name.push_str("-branch");
    }
    name
}

/// 撞名就往后排：`main`、`main-2`、`main-3`。
fn pick(base: String, used: &BTreeSet<&str>) -> String {
    if !used.contains(base.as_str()) {
        return base;
    }
    for n in 2..=999u32 {
        let candidate = format!("{base}-{n}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
    }
    format!("{base}-{}", used.len() + 2)
}

fn path_of(root: &Path) -> std::path::PathBuf {
    root.join(MAP_FILE)
}

/// 读不出来（首次 / 被删）按空表处理：那份映射只是**分配记录**，丢了就按分支名重新
/// 分配一次；同名目录还在的，仍然落回同一个名字。
fn load(root: &Path) -> Dirs {
    let Ok(text) = std::fs::read_to_string(path_of(root)) else {
        return Dirs::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn save(root: &Path, dirs: &Dirs) -> Result<(), AppError> {
    let file = path_of(root);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::internal(messages::text("ui.runtime.branch_dir.1", &[]))
                .with_detail(e.to_string())
        })?;
    }
    let body = serde_json::to_vec_pretty(dirs).map_err(|e| {
        AppError::internal(messages::text("ui.runtime.branch_dir.1", &[]))
            .with_detail(e.to_string())
    })?;
    crate::fsx::atomic::atomic_write(&file, &body).map_err(|e| {
        AppError::internal(messages::text("ui.runtime.branch_dir.1", &[]))
            .with_detail(e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().expect("临时目录")
    }

    fn id(platform: &str, repo: &str, branch: &str) -> SourceIdentity {
        SourceIdentity {
            platform: platform.to_owned(),
            repo: repo.to_owned(),
            git_ref: branch.to_owned(),
        }
    }

    /// 名字就是分支名，带 `/` 的折成 `-`
    #[test]
    fn folder_is_the_branch_name() {
        let t = tmp();
        assert_eq!(
            folder_for(t.path(), &id("github", "o/r", "main")).unwrap(),
            Some("main".to_owned())
        );
        assert_eq!(
            folder_for(t.path(), &id("github", "o/r", "feat/pen")).unwrap(),
            Some("feat-pen".to_owned())
        );
    }

    /// 新的开发源只拿分支名，不再把数据空间路径拼进目录名。
    #[test]
    fn data_space_suffix_is_not_part_of_the_folder() {
        let t = tmp();
        let got = folder_for(
            t.path(),
            &id(
                "gitee",
                "mucorebenc/mkpsupportease",
                "feat/preset-versioning-rework/preset-data/development/delivery",
            ),
        )
        .unwrap();
        assert_eq!(got.as_deref(), Some("feat-preset-versioning-rework"));
    }

    /// 同一个身份每次都拿到同一个文件夹（不会因为重启换名字）
    #[test]
    fn the_same_identity_keeps_its_folder() {
        let t = tmp();
        let a = folder_for(t.path(), &id("github", "o/r", "main")).unwrap();
        let b = folder_for(t.path(), &id("github", "o/r", "main")).unwrap();
        assert_eq!(a, b);
    }

    /// 两个仓库的 `main` 不共用文件夹：第二个拿 `main-2`
    #[test]
    fn duplicate_branch_names_take_the_next_number() {
        let t = tmp();
        let one = folder_for(t.path(), &id("github", "a/one", "main")).unwrap();
        let two = folder_for(t.path(), &id("gitee", "b/two", "main")).unwrap();
        assert_eq!(one.as_deref(), Some("main"));
        assert_eq!(two.as_deref(), Some("main-2"));
    }

    /// 同仓库同分支的不同镜像（Gitee / GitHub）共用一个目录（镜像不进入目录层级）
    #[test]
    fn mirrors_of_the_same_track_share_a_folder() {
        let t = tmp();
        let gitee = folder_for(
            t.path(),
            &id("gitee", "mucorebenc/mkpsupportease", "feat/x"),
        )
        .unwrap();
        let github = folder_for(
            t.path(),
            &id("github", "mucorebenc/mkpsupportease", "feat/x"),
        )
        .unwrap();
        assert_eq!(gitee, github);
    }

    /// 没有 ref 的源按主机 + 路径分目录；只有调用方没有身份才是 `None`
    #[test]
    fn a_source_without_a_branch_gets_a_host_folder() {
        let t = tmp();
        assert_eq!(
            folder_for(t.path(), &id("custom", "127.0.0.1:8787/delivery", NO_REF)).unwrap(),
            Some("127.0.0.1-8787-delivery".to_owned())
        );
        assert_eq!(
            folder_for(t.path(), &id("custom", "127.0.0.1:8788/delivery", NO_REF)).unwrap(),
            Some("127.0.0.1-8788-delivery".to_owned()),
            "不同地址 / 端口不共用文件夹"
        );
        let again = folder_for(t.path(), &id("custom", "127.0.0.1:8787/delivery", NO_REF)).unwrap();
        assert_eq!(
            again,
            Some("127.0.0.1-8787-delivery".to_owned()),
            "同一个身份重开还是那一个文件夹"
        );
    }

    /// 导入那些"没有来源"的目录名不许被某个分支占掉
    #[test]
    fn the_unfiled_folder_name_is_reserved() {
        let t = tmp();
        let got = folder_for(t.path(), &id("github", "o/r", UNFILED)).unwrap();
        assert_ne!(got.as_deref(), Some(UNFILED));
    }
}
