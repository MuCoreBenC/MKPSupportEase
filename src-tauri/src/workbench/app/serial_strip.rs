//! 「生成与发布」页头那一行序号：开发中 / Gitee / GitHub / 本机。
//!
//! 四个数各有各的来源，谁也顶替不了谁：
//!
//! | 格 | 读哪里 | 什么时候变 |
//! | --- | --- | --- |
//! | 开发中 | 盘上交付目录 + 账本（与 [`super::build::wb_publish_serial`] 同一份） | 只有正式发布才推 |
//! | Gitee / GitHub | 远端 `main` 上 `presets/delivery/catalog.json` 的 `publishSerial` | 推上去才变 |
//! | 本机 | 客户端下载落盘时写进文件尾部 `[mkp_source]` 的号（取最大的一份） | 再下载一次才变 |
//!
//! **读不到就如实说读不到**（`unconfigured` / `unreachable`），不编一个数 ——
//! 与 [`super::build::wb_publish_serial`] 同一条纪律。四格各错各的：一格读不到
//! 不该把另外三格也变成问号。
//!
//! 本机那格读的是**客户端**（`APP_IDENTIFIER`）那棵树，不是工作台自己那棵
//! （`SupportEase-Workbench`）：工作台的 appDataDir 带后缀，走 `app_data_dir()`
//! 会读到一棵空的。

use std::path::Path;

use serde::Serialize;

use crate::error::AppError;

/// 云端两格里的一格。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSerialView {
    /// `github` / `gitee`
    pub platform: String,
    /// `ok` / `unconfigured` / `unreachable`
    pub state: &'static str,
    pub serial: Option<u64>,
    pub published_at: Option<String>,
    /// 读不到时的原因（界面只做 tooltip）
    pub detail: Option<String>,
}

/// 盘上与本机那两格（一次读盘，不联网）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerialStripView {
    /// 盘上这条线记着的号；`None` = 还没发布过。
    ///
    /// **下一次发几号不在这里**：那个数对着远端主分支数（作者 2026-12-07），
    /// 由发布事务在 fetch 完那一刻定（见 `publish_book::next_with_main`）。
    pub dev_serial: Option<u64>,
    /// 本机下载记录里最大的号；`None` = 一份带来源记录的下载都没有
    pub local_serial: Option<u64>,
    /// 认出来几份带来源记录的下载（`0` 与「读了但没号」要分得开）
    pub local_files: usize,
}

/// 页头那行里**不用联网**的两格。
///
/// `async`：要读盘（交付目录 + 客户端用户根）。与 `wb_publish_serial` 分开是因为
/// 它多读一棵树；那枚旧 chip 仍照旧只答「盘上是第几号」。
#[tauri::command(async)]
pub fn wb_serial_strip() -> Result<SerialStripView, AppError> {
    crate::ipc::traced("wb_serial_strip", |_| {
        let dev = super::with_ctx(|ctx| {
            super::build::publish_serial_at(&super::super::paths::delivery_root_at(&ctx.real_root))
        })?;
        let (local_serial, local_files) = client_local_serial();
        Ok(SerialStripView {
            dev_serial: dev.serial,
            local_serial,
            local_files,
        })
    })
}

/// 云端那一格：现拉远端目录，只读 `publishSerial`。
///
/// 账户没配 / 地址解析不出 / 拉不到，都回一个 `state`，**不抛错** ——
/// 页头那格只是读数，不该让整页弹一次错误框。
#[tauri::command(async)]
pub fn wb_cloud_serial(
    app: tauri::AppHandle,
    platform: String,
) -> Result<CloudSerialView, AppError> {
    crate::ipc::traced("wb_cloud_serial", |_| {
        if platform != "github" && platform != "gitee" {
            return Err(AppError::invalid_argument(format!(
                "平台只认 github / gitee，收到 {platform}"
            )));
        }
        let root = crate::fsx::paths::internal_root(&app)?;
        let cfg = super::account::load(&root)?;
        let Some(account) = cfg.get(&platform) else {
            return Ok(CloudSerialView {
                platform,
                state: "unconfigured",
                serial: None,
                published_at: None,
                detail: None,
            });
        };
        if account.repository_url.trim().is_empty() {
            return Ok(CloudSerialView {
                platform,
                state: "unconfigured",
                serial: None,
                published_at: None,
                detail: None,
            });
        }
        let url = match catalog_url(&account.repository_url) {
            Ok(url) => url,
            Err(e) => {
                return Ok(CloudSerialView {
                    platform,
                    state: "unreachable",
                    serial: None,
                    published_at: None,
                    detail: Some(e.message),
                })
            }
        };
        Ok(match fetch_catalog_line(&url) {
            Ok((serial, published_at)) => CloudSerialView {
                platform,
                state: "ok",
                serial,
                published_at,
                detail: None,
            },
            Err(e) => CloudSerialView {
                platform,
                state: "unreachable",
                serial: None,
                published_at: None,
                detail: Some(format!("{}（{url}）", e.message)),
            },
        })
    })
}

/// 仓库地址 → 交付目录里那份目录的 raw 地址。
///
/// 复用 Bootstrap 的规范化（[`super::delivery::normalize_bootstrap_url`]）：
/// 仓库地址 / `.git` / blob / raw 那几种写法都只有那一处在认，这里只把文件名换掉。
fn catalog_url(repository_url: &str) -> Result<String, AppError> {
    let bootstrap = super::delivery::normalize_bootstrap_url(repository_url)?;
    let base = bootstrap.strip_suffix("source.json").ok_or_else(|| {
        AppError::invalid_argument("发布账户里的地址没能定位到交付目录")
            .with_detail(bootstrap.clone())
    })?;
    Ok(format!("{base}catalog.json"))
}

/// 拉一份目录，只取 `publishSerial` 与 `publishedAt`。
///
/// 缺 `publishSerial` **不算成功**：那说明远端那份不是本程序的目录，
/// 报出去比显示一个空号有用。
fn fetch_catalog_line(url: &str) -> Result<(Option<u64>, Option<String>), AppError> {
    let resp = super::platform::read_agent()
        .get(url)
        .header("User-Agent", "SupportEase")
        .call()
        .map_err(|e| AppError::io("读不到远端目录").with_detail(e.to_string()))?;
    let mut reader = resp.into_body().into_reader();
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut body)
        .map_err(|e| AppError::io("远端目录读一半断了").with_detail(e.to_string()))?;
    let value: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|e| AppError::corrupted("远端目录不是合法 JSON").with_detail(e.to_string()))?;
    let Some(serial) = value
        .get("publishSerial")
        .and_then(serde_json::Value::as_u64)
    else {
        return Err(AppError::corrupted("远端目录没有 publishSerial").with_detail(url.to_owned()));
    };
    let published_at = value
        .get("publishedAt")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Ok((Some(serial), published_at))
}

/// 客户端那棵树里，下载落盘时记的号最大是多少。
///
/// 只认 `[mkp_source]` 记的号（那是「我这份基于哪一版」的唯一来源），
/// 不看文件 mtime、不看目录名 —— 时间是展示用的。
fn client_local_serial() -> (Option<u64>, usize) {
    let Some(internal) = crate::fsx::paths::internal_root_headless() else {
        return (None, 0);
    };
    let user = internal.join(crate::fsx::paths::USER_ROOT_DIR);
    local_serial_at(&user)
}

/// [`client_local_serial`] 的判据本体（给一个用户根就能算，测试走同一条路）。
fn local_serial_at(user_root: &Path) -> (Option<u64>, usize) {
    let mut files = 0usize;
    let mut max: Option<u64> = None;
    collect_serials(
        &user_root.join(crate::fsx::paths::LOCAL_DIR),
        0,
        &mut files,
        &mut max,
    );
    (max, files)
}

/// 递归翻 `presets-local/`：目录结构是「来源键/文件.toml」，但层数不写死。
///
/// 深度上限 4 只防病态目录；正常最长两层（来源键 + 文件名）。
fn collect_serials(dir: &Path, depth: usize, files: &mut usize, max: &mut Option<u64>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_serials(&path, depth + 1, files, max);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Some(prov) = crate::runtime::local::source_of_file(&path) else {
            continue;
        };
        let Some(version) = prov.latest_version() else {
            continue;
        };
        let Some(serial) = version.serial else {
            continue;
        };
        *files += 1;
        *max = Some(max.map_or(serial, |m: u64| m.max(serial)));
    }
}

#[cfg(test)]
// 测试写临时夹具是正当的：写盘纪律管的是生产代码（与 `golden_common` 同一口径）
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    /// 仓库地址的三种写法都指向同一份目录，且落在交付目录里。
    #[test]
    fn catalog_url_follows_the_bootstrap_rules() {
        for (input, want) in [
            (
                "https://github.com/o/r",
                "https://raw.githubusercontent.com/o/r/main/presets/delivery/catalog.json",
            ),
            (
                "https://github.com/o/r.git",
                "https://raw.githubusercontent.com/o/r/main/presets/delivery/catalog.json",
            ),
            (
                "https://gitee.com/o/r",
                "https://gitee.com/o/r/raw/main/presets/delivery/catalog.json",
            ),
            (
                "https://gitee.com/o/r.git",
                "https://gitee.com/o/r/raw/main/presets/delivery/catalog.json",
            ),
        ] {
            assert_eq!(catalog_url(input).expect("地址合法"), want, "输入 {input}");
        }
    }

    /// 指到文件的地址（blob / raw）只换最后一段文件名。
    #[test]
    fn catalog_url_keeps_the_pinned_ref() {
        let got = catalog_url("https://github.com/o/r/blob/feat-x/presets/delivery/source.json")
            .expect("blob 页认得");
        assert_eq!(
            got,
            "https://raw.githubusercontent.com/o/r/feat-x/presets/delivery/catalog.json"
        );
    }

    /// 认不出的地址不许拼出一个假 URL。
    #[test]
    fn catalog_url_refuses_a_directory_page() {
        assert!(catalog_url("https://github.com/o/r/tree/main/presets").is_err());
        assert!(catalog_url("https://example.com/o/r").is_err());
    }

    /// 本机那格：只认 `[mkp_source]` 里记的号，取最大的一份；坏文件跳过不出错。
    #[test]
    fn local_serial_takes_the_max_of_the_source_records() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path();
        let local = user.join(crate::fsx::paths::LOCAL_DIR);
        std::fs::create_dir_all(local.join("main")).unwrap();
        std::fs::create_dir_all(local.join("127.0.0.1-8787-delivery")).unwrap();
        std::fs::write(
            local.join("main/A.toml"),
            "[mkp_source]\nschema = 1\n\n[[mkp_source.history]]\nserial = 22\n",
        )
        .unwrap();
        std::fs::write(
            local.join("127.0.0.1-8787-delivery/B.toml"),
            "[mkp_source]\nschema = 1\n\n[[mkp_source.history]]\nserial = 24\n",
        )
        .unwrap();
        // 没有来源记录的、语法坏掉的、非 toml 的都不算
        std::fs::write(local.join("main/C.toml"), "[toolhead]\n").unwrap();
        std::fs::write(local.join("main/broken.toml"), "这不是 toml [[[").unwrap();
        std::fs::write(local.join("main/note.txt"), "x").unwrap();

        let (serial, files) = local_serial_at(user);
        assert_eq!(serial, Some(24));
        assert_eq!(files, 2, "只有两份带来源记录的算数");
    }

    /// 没下载过：号是空的，不是 0。
    #[test]
    fn local_serial_is_absent_when_nothing_was_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(local_serial_at(dir.path()), (None, 0));
    }
}
