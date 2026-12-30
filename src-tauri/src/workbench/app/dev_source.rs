//! 「本地测试源（开发）」—— 工作台里那颗**起本地假云端**的按钮。
//!
//! # 它解决的那件事
//!
//! 客户端要验「云端发了新版本 → 检查更新 → 下载 → 对比 → 恢复默认」这一整条链，
//! 得先去终端敲 `npm run preset-source:dev`。可工作台自己就是**从仓库里跑起来**的，
//! 人在工作台里干活时不该再切到终端 —— 这一颗按钮就是那条命令。
//!
//! ```text
//! 按钮 ──► npm run preset-source:dev （cwd = 仓库根）
//!            └─ 起 scripts/preset-test-server/ 在 127.0.0.1:8787
//! ```
//!
//! # 它只起服务，不碰客户端
//!
//! 先前那一版按钮跑的是 `npm run dev:test-update`（连客户端 `tauri dev` 一起起、
//! 用 `MKPSE_PRESET_SOURCE_URL` 把源指过去）。作者的判断很直接：**没必要** ——
//! 「这不就是单开一个服务吗？我自己输入这个地址就可以」。
//!
//! 于是这一版只起服务：地址摆在界面上，人去客户端的
//! 「设置 → 高级设置 → 预设数据源 → 自定义地址」填一次（**保存即生效，不用重启**，
//! 见 `runtime/source.rs`）。那一颗按钮因此不会去动你正在用的客户端 dev，
//! 也不会去争它那个 vite 端口 —— 那份"一起起"的便利留在命令行里：
//! `npm run dev:test-update`（它才注入 `MKPSE_PRESET_SOURCE_URL`）。
//!
//! # 边界
//!
//! - **不感知测试源是什么**：这一层只起命令、报状态。它不读夹具内容、不写任何配置、
//!   更不去改客户端的「预设数据源」那一格（那是运行时那份设置，住客户端自己的
//!   `appDataDir/run/app-state.json`，两个应用连 appDataDir 都不一样）。
//! - **只在工作台构建里存在**（`src/workbench/` 整个子树挂在 `--features workbench`
//!   那道闸后面），给用户的二进制里既没有这颗按钮，也没有这几条命令。
//! - 输出**继承给终端**：服务的日志打在起工作台的那个终端里。
//!   这个按钮只是"替你敲了那条命令"，不另造一套日志窗口充当真相。
//! - **端口被占着时，先把占用者摆出来、问一句**：
//!   8787 上已经有东西（上一轮留下的服务、或你手动起的 `preset-source:dev`）时，
//!   这一份起不来。所以**起之前先探端口**（`conflicts_of`），把占用者连同 PID 摆到
//!   界面上，问一句"要不要把它停掉"（`wb_dev_source_clear_conflict`）。
//!
//!   ★ 判据是**端口**，不是命令行：进程的命令行 / 工作目录在某些环境里读不到
//!   （本机实测 `sysinfo` 对所有进程都返回空），拿它做判据会变成"按钮点了没反应"；
//!   而端口是硬事实 —— 谁在听，`netstat` / `lsof` 说得出来，`taskkill` 停得掉。
//!   （旧项目 `mkppanel/presets_server.go` 的 `ListOccupiedPorts` / `StopPortProcess`
//!   就是这一套，这里按同一个形状。）

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessesToUpdate, System};

use crate::error::AppError;

/// 起它的那条 npm script。**名字是契约**：`package.json` 里没有这一条，
/// 这颗按钮点的就是一个空壳（下面有测试钉着）。
const NPM_SCRIPT: &str = "preset-source:dev";

/// 「当前交付」那一份齐了的标志：交付根的说明书（发布动作写出来的第一件东西）。
const DELIVERY_MARKER: &str = "source.json";

/// 交付根相对预设根的那一层目录名（与 `paths::DELIVERY_SUBDIR` 同一个值；
/// 那一处是 `pub(crate)`，这一层只管拼地址，仍照同一处约定认）。
const DELIVERY_SUBDIR: &str = "delivery";

/// 把「端哪个目录」交给 `server.mjs` 的那个环境变量。
///
/// ★ **为什么走环境变量、而不是给命令加 `--root` 参数**：这一层起的永远是
/// `npm run preset-source:dev` 这一条（`package.json` 里那行是契约，有测试钉着），
/// 命令行本身不带参数；环境变量能被它继承下去，于是"换源"不必给这条命令另开一条
/// argv 路径。`server.mjs` 那边 `--root` 参数**仍然优先**，这个变量只是它的第二档。
const ROOT_ENV: &str = "PRESET_TEST_ROOT";

/// 让 `server.mjs` **把发布序号往前拨一格**（`catalog.json` 里 `正式 Tag + 1`、
/// `publishedAt` 换成此刻）。
///
/// 序号要拨一格：不拨的话，测试源那份目录和客户端手上那份**同号**，而内容又不同 ⇒ 逐文件判据给
/// `Inconsistent`（"那一代目录不再唯一"）—— 看着像坏了。拨一格就成了正常的
/// "云端发了下一版"，`Outdated` 才对得上真实使用。
///
/// **只改端出去的那一份响应，盘上一个字节都不动**，也不是给判据开口子：
/// 判据照旧比 正式 Tag，只是这份模拟源自称"刚发过一版"。
const BUMP_ENV: &str = "PRESET_TEST_BUMP_SERIAL";

/// 让 `server.mjs` 把 `/delivery/release-preview.json`（与 `release.json`）换成
/// `target/local-release/` 里那一份（**只改响应，盘上一个字节不动**）。
///
/// 与 `--local-release` 参数是同一个开关的两档：这里走环境变量，因为工作台起的
/// 永远是 `npm run preset-source:dev` 那一条命令（命令行不带参数，见 [`ROOT_ENV`]）。
const LOCAL_RELEASE_ENV: &str = "PRESET_TEST_LOCAL_RELEASE";

/// 本地发布目录里的两份清单（预览通道 / 正式通道各一份）。
const LOCAL_RELEASE_MANIFESTS: (&str, &str) = ("release-preview.json", "release.json");

/// 测试源的默认端口 —— 与 `scripts/preset-test-server/server.mjs` 同一个值。
/// 它读 `PRESET_TEST_PORT`（见 [`port_from`]），这里只是那个变量的默认档。
const DEFAULT_PORT: u16 = 8787;

/// 沿父指针往上找祖先时最多爬几层。**必须有上限**：父子表是从活进程里现取的，
/// 万一取到一张成环的表，没有上限的循环会把工作台卡死。
const MAX_ANCESTOR_HOPS: usize = 32;

/* ---------- 端什么 ---------- */

/// 测试源端哪一份。
///
/// **两件事分开摆**：
///
/// - [`Self::Delivery`] 端**当前交付** —— 你刚生成出来的那一份，于是
///   「改参数 → 生成 → 客户端检查更新 → 看到本地新版」这条闭环在本地整条走得通；
/// - [`Self::LocalRelease`] 叠上**本地发布**那份软件清单 ——
///   「编一个 .app → local-release → 客户端点更新 → 装完自己回来」这条链在**不发版**的前提下走得通。
///
/// 为什么不能合成一项：一个问题问"云端发了新预设吗"，另一个问"云端发了新软件吗"。
/// 合成一项的话，界面上就再也说不清"客户端看到的这一版是哪一类"。
///
/// 原来那两代夹具是拿真交付根派生的副本，作用就一个：演"云端发了下一版"。现在那一层
/// 由 [`BUMP_ENV`] 顶掉 —— 同一份真产物，端出去时把发布序号往前拨一格，比夹具更真
/// （不用派生、不会和源漂移、也没有第二套目录）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    /// **当前交付**：仓库里 `preset-data/production/delivery/` 那一份
    #[serde(rename = "delivery")]
    Delivery,
    /* 只有一条。`target/local-release/` 里有清单时，服务端**自动**叠上那层覆盖
    （见 [`spawn_server`]）；界面只负责把"叠上了什么、版本是多少"摆出来。
    有就叠、没有就不叠，不需要人来勾。 */
}

/// 一份源**端出去时**的样子：服务根在哪、客户端该填哪个地址。
///
/// ★ 地址**不只端口那一截**：真交付根的 `source.json` 写的是 `filesRoot: ".."` ——
/// 交付文件（`mkp/presets/*.toml`）住在**预设根**底下、不在 `delivery/` 里。所以要端的
/// 目录是**预设根**，客户端填 `<地址>/delivery`：`..` 一解就落回预设根，客户端那条真链
/// （catalog / manifest / 寻址规则 / SHA 校验）一个环节都不变。
struct Served {
    /// 交给 `server.mjs` 的那个目录（`PRESET_TEST_ROOT`）
    root: PathBuf,
    /// 客户端「自定义地址」里该填的那一串
    url: String,
}

impl SourceKind {
    /// 服务根与地址的**纯派生**（不碰磁盘，所以测试钉得住）。
    ///
    /// 两份**同一个根、同一个地址**：本地发布只是叠在交付根之上的一层覆盖
    /// （`source.json` / `catalog.json` / 交付文件照旧来自仓库那一份），
    /// 变的只有 `/delivery/release*.json` 那两份清单。
    fn derive(self, presets_root: &Path) -> Served {
        /* 新布局：交付根在 <repo>/preset-data/production/delivery，filesRoot=".." 的锚点是
        production 根；因此测试源服务要端 production 根，客户端填 `<地址>/delivery`。 */
        let root = crate::workbench::paths::delivery_root_at(presets_root)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| presets_root.to_path_buf());
        Served {
            root,
            url: format!("{}/{}", origin(), DELIVERY_SUBDIR),
        }
    }

    /// 「这一份齐了吗」的那个标志路径。不齐**不许起**：服务起得来、底下什么都没有的话，
    /// 客户端那边只会说"取不到预设数据" —— 那句答案离原因太远。
    ///
    /// 本地发布返回的是**目录**（清单是哪一份由 [`Self::ready`] 判，两份都可能只有一份）。
    fn marker(self, served: &Served) -> PathBuf {
        served.root.join(DELIVERY_SUBDIR).join(DELIVERY_MARKER)
    }

    /// 这一份现在能不能端出去。
    fn ready(self, served: &Served) -> bool {
        self.marker(served).is_file()
    }

    /// 不齐时那句人话：**缺什么 + 怎么补**（界面直接摆，不重写措辞）。
    fn missing(self, served: &Served) -> AppError {
        let marker = self.marker(served);
        AppError::invalid_argument(format!("还没有交付产物：{} 不在", marker.display()))
            .with_detail("在「生成与发布」里点一次生成，端的就是刚生成出来的那一份".to_owned())
    }
}

/// 服务根与地址（**只剩一份**）。
///
/// 只有这一条：本地发布那层由 [`spawn_server`] 按"目录里有没有清单"自动叠，
/// 不给人选 —— 界面只负责把它摊开。
fn serve(presets_root: &Path) -> Served {
    SourceKind::Delivery.derive(presets_root)
}

/// `target/local-release/` —— 本地发布目录（相对**仓库根**，不是预设根）。
///
/// 纯派生：`served.root` 是 `presets/`，往上一级就是仓库根。
fn local_release_dir(served: &Served) -> PathBuf {
    match served.root.parent() {
        Some(repo) => repo.join("target").join("local-release"),
        None => served.root.join("target").join("local-release"),
    }
}

/// 交付面上一个真实文件：名字 / 大小 / 在不在 / （清单类）版本号，就这四格。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryFile {
    pub name: String,
    /// 盘上实际大小；不存在 = `None`
    pub size: Option<u64>,
    pub exists: bool,
    /// 清单类文件才有的那一格（`release-preview.json` / `release.json` 里的 `version`）
    pub version: Option<String>,
}

/// 读一份 JSON 清单里的 `version`（读不出 = `None`，不编）。
fn json_version(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("version")?.as_str().map(str::to_owned)
}

/// 仓库里那个**开发版本**（`src-tauri/Cargo.toml` 的 `version`，全仓唯一真值）。
/// 当前开发版本：读唯一源 `version.toml`。
fn dev_version(repo: &Path) -> String {
    std::fs::read_to_string(repo.join("version.toml"))
        .ok()
        .and_then(|toml| {
            toml.lines()
                .find_map(|line| line.strip_prefix("version = \""))
                .and_then(|rest| rest.split('"').next())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "—".to_owned())
}

/// **最近一次成功交付**：`git tag` 里最新的预览 tag，且账本里有对应记录。
///
/// 两处必须对得上：tag 是冻结事实，账本是交付记录。只有 tag 没账本（事务中断在记账前）
/// 也照样算数 —— 那时 `frozen=true`、`recorded=false`，界面据此提示"可补记账"。
struct Delivered {
    version: String,
    tag: String,
    commit: String,
    at: String,
    recorded: bool,
}

fn last_delivered(repo: &Path) -> Option<Delivered> {
    let out = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args(["tag", "--sort=-creatordate", "--list", "v*-preview.*"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let tag = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .to_owned();
    let commit = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args(["rev-parse", &format!("{tag}^{{commit}}")])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())?;
    let at = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args(["log", "-1", "--format=%cI", &tag])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let version = tag.trim_start_matches('v').to_owned();
    let recorded = ledger_has(repo, &version);
    Some(Delivered {
        version,
        tag,
        commit,
        at,
        recorded,
    })
}

/// 账本里这一版有没有一条 `ok`。
fn ledger_has(repo: &Path, version: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(repo.join("delivery/local-preview-history.json")) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    v.get("items")
        .and_then(|x| x.as_array())
        .is_some_and(|items| {
            items.iter().any(|e| {
                e.get("version").and_then(|x| x.as_str()) == Some(version)
                    && e.get("result").and_then(|x| x.as_str()) == Some("ok")
            })
        })
}

/// 本地发布目录里最新的安装包。
struct Pkg {
    name: String,
    size: u64,
    path: String,
    version: String,
}

fn latest_package(served: &Served) -> Option<Pkg> {
    let dir = local_release_dir(served);
    let zip = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("zip"))
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())?;
    let name = zip.file_name()?.to_string_lossy().into_owned();
    /* 文件名里带版本：`SupportEase_0.0.10-preview.7_aarch64.app.zip` */
    let version = name
        .strip_prefix("SupportEase_")
        .and_then(|rest| rest.split('_').next())
        .unwrap_or("—")
        .to_owned();
    Some(Pkg {
        size: std::fs::metadata(&zip).ok()?.len(),
        path: zip.display().to_string(),
        name,
        version,
    })
}

/// 最近一次**已发布**的号（`git tag --sort=-creatordate --list v*` 的第一条）。
///
/// 作者要「最新已发布版本与当前开发版本分别展示」—— 这一格只回答"最后发出去的是谁"。
fn published_version(repo: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["-C"])
        .arg(repo)
        .args(["tag", "--sort=-creatordate", "--list", "v*"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|line| line.len() > 1)
        .map(|line| line.trim_start_matches('v').to_owned())
}

/// 安装包自己报的版本（`.app/Contents/Info.plist` 的 `CFBundleShortVersionString`）。
///
/// 与发布内核里那道 [`super::release`] 的核对是**同一个事实**：包里的号
/// 才是用户打开"关于"会看到的那个。读不到（没编过 / 不是 macOS）= `None`。
fn build_version(repo: &Path) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let app = repo
        .join("target")
        .join("release")
        .join("bundle")
        .join("macos")
        .join("SupportEase.app");
    let plist = app.join("Contents").join("Info.plist");
    if !plist.is_file() {
        return None;
    }
    let out = Command::new("plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// 交付根里那几件东西 + 本地发布目录里的安装包。
///
/// 顺序固定（不按文件名排）：**读的人先看约定俗成的那几份**，再找安装包。
fn delivery_files(served: &Served, repo: &Path) -> Vec<DeliveryFile> {
    let delivery = served.root.join(DELIVERY_SUBDIR);
    let mut files: Vec<DeliveryFile> = [DELIVERY_MARKER, "catalog.json", "manifest.json"]
        .into_iter()
        .map(|name| {
            let path = delivery.join(name);
            DeliveryFile {
                name: name.to_owned(),
                size: std::fs::metadata(&path).ok().map(|m| m.len()),
                exists: path.is_file(),
                version: None,
            }
        })
        .collect();
    /* 两份软件清单：名字 + 版本号（作者最关心的就是这两格） */
    for name in [LOCAL_RELEASE_MANIFESTS.0, LOCAL_RELEASE_MANIFESTS.1] {
        let path = delivery.join(name);
        files.push(DeliveryFile {
            name: name.to_owned(),
            size: std::fs::metadata(&path).ok().map(|m| m.len()),
            exists: path.is_file(),
            version: json_version(&path),
        });
    }
    /* 本地发布目录里那份清单：服务端**优先端它**（覆盖交付根里那份），
    所以它才是"客户端会看到哪一版"的答案。 */
    let overlay = local_release_dir(served).join(LOCAL_RELEASE_MANIFESTS.0);
    if overlay.is_file() {
        files.push(DeliveryFile {
            name: format!("本地发布清单（{}）", LOCAL_RELEASE_MANIFESTS.0),
            size: std::fs::metadata(&overlay).ok().map(|m| m.len()),
            exists: true,
            version: json_version(&overlay),
        });
    }
    /* 安装包：本地发布目录里最新的那一份 zip（没有就没有，不摆假行） */
    let dir = local_release_dir(served);
    if let Some(zip) = std::fs::read_dir(&dir).ok().and_then(|rd| {
        rd.flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("zip"))
            .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
    }) {
        files.push(DeliveryFile {
            name: zip
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "安装包".to_owned()),
            size: std::fs::metadata(&zip).ok().map(|m| m.len()),
            exists: true,
            version: None,
        });
    }
    let _ = repo;
    files
}

/// 本地发布目录里那两份清单（`release-preview.json` / `release.json`），有的才给。
fn local_manifests(served: &Served) -> impl Iterator<Item = (String, PathBuf)> {
    let dir = local_release_dir(served);
    [LOCAL_RELEASE_MANIFESTS.0, LOCAL_RELEASE_MANIFESTS.1]
        .into_iter()
        .map(move |n| (n.to_owned(), dir.join(n)))
        .filter(|(_, p)| p.is_file())
}

/// 「这个目录里到底有什么」：版本号与安装包个数。
///
/// 回一段能直接摆到界面上的字：每份清单的**版本号** + 安装包个数。
/// 读不出 / 不存在都照实说，不编一个版本号。
fn local_release_digest(served: &Served) -> String {
    let dir = local_release_dir(served);
    let mut rows: Vec<String> = Vec::new();
    for (name, path) in local_manifests(served) {
        let version = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("version").and_then(|x| x.as_str()).map(str::to_owned));
        rows.push(match version {
            Some(v) => format!("{name} → {v}"),
            None => format!("{name}（读不出版本号）"),
        });
    }
    if rows.is_empty() {
        return format!(
            "{} 里还没有清单 —— 先跑 npm run local-release",
            dir.display()
        );
    }
    let zips = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("zip"))
                .count()
        })
        .unwrap_or(0);
    format!("{}：{} · 安装包 {zips} 个", dir.display(), rows.join("，"))
}

/// 界面上那三行单选，一行一份。**名字与说法由后端给**（界面不自己拼一套措辞），
/// 连同"这一份在哪、填什么地址、齐没齐"一起摊开 —— 选之前就该看得见。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceOption {
    pub kind: SourceKind,
    /// 行上的名字（现在是「当前交付」）
    pub label: String,
    /// 这一份是干什么用的（一句话）
    pub note: String,
    /// 服务根（端的是这个目录 —— 给排查用）
    pub root: String,
    /// 客户端「自定义地址」里要填的那一串（**每一份不一样**）
    pub url: String,
    /// 齐了吗（不齐时点「启动」会被如实拒绝）
    pub ready: bool,
    /// 不齐的话缺什么、怎么补
    pub missing: Option<String>,
}

/* ---------- DTO ---------- */

/// 本地测试源现在什么样。**`running` 每次现问子进程**（`try_wait`），
/// 不是我们自己记的一个布尔 —— 那个进程可能是用户在终端里 Ctrl+C 掉的。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevSourceStatus {
    /// 那条 `npm run preset-source:dev` 还活着吗
    pub running: bool,
    /// 包装层（Windows 上是 `cmd`）的 PID。不在跑时 `null`
    pub pid: Option<u32>,
    /// 客户端该填的地址 —— **在跑时是那一份的地址**（夹具是根，交付带 `/delivery`）；
    /// 没起过时给默认地址当兜底。想只手起服务、再去客户端设置页手填的人，填这一串
    pub url: String,
    /// 在跑（没在跑时：上次起）的是哪一份。**从没起过 = `null`**
    pub source: Option<SourceKind>,
    /// 它端的目录（不在跑且没起过时为空串）
    pub source_root: String,
    /// 它在哪个仓库根下跑（命令的 cwd）
    pub repo_root: String,
    /// 实际跑的那条命令（给人对账用，界面不自己拼一遍）
    pub command: String,
    /// 不在跑的时候为什么：退出码那句 / "本来就没在跑"。在跑时 `null`
    pub note: Option<String>,
    /// **起之前该处理掉的占用者**（不在跑的时候才有）：8787 被别人占着的话，
    /// 点「启动」必死在那上面。空 = 端口干净
    pub conflicts: Vec<PortConflict>,
    /// 那一行（只有「当前交付」一条，不是选项：界面照着摆状态即可）
    pub sources: Vec<SourceOption>,

    /* ---------- 版本身份：每格报自己的真实身份 ---------- */
    /// 仓库里的开发版本（`src-tauri/Cargo.toml`，全仓唯一真值）
    pub dev_version: String,
    /// 最近一次已发布的号（`git tag`）
    pub published_version: Option<String>,
    /// 安装包自己报的版本（`.app/Contents/Info.plist`）；没编过 = `None`
    pub build_version: Option<String>,

    /* ---------- 主区三格（界面只看这三件） ---------- */
    /// 当前开发版本（`version.toml`）
    pub dev_version_text: String,
    /// 最近一次成功交付；`None` = 还没交付过
    pub last_delivered: Option<DeliveredDto>,
    /// 最新的本地安装包（生成过就有，**不代表已交付**）
    pub package: Option<PackageDto>,

    /* ---------- 折叠详情 ---------- */
    /// 盘上有什么（不摆假行：不存在就 exists=false）
    pub files: Vec<DeliveryFile>,
    /// 三格版本身份 + 结论。**判定在后端**，前端只按 `level` 上色
    pub checks: Vec<CheckRow>,
}

/// 谁占着那个关键端口。**摆给人看的**（`text` 是那句人话）+
/// **给按钮用的**（`port` / `pid` 原样交回去，后端再验一次明正身才动手）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortConflict {
    pub port: u16,
    /// 这个端口是干什么的（界面不自己拼这一句）
    pub role: String,
    /// 占着它的进程（`netstat` / `lsof` 拿不到身份时为 `null`）
    pub pid: Option<u32>,
    pub process: Option<String>,
    /// 那句话人话（**事实只有一处**：界面直接摆出来，不重写一遍措辞）
    pub text: String,
}

/* ---------- 进程状态 ---------- */

/// 那个跑着的子进程，以及它退出之后我们才知道的那件事。
struct DevSource {
    child: Child,
    pid: u32,
    /// 它是按哪一份起的（换源 = 先收掉它、再以新的那一份起）
    source: SourceKind,
    /// 它端的目录（`PRESET_TEST_ROOT` 交下去的那个）
    root: PathBuf,
    /// 客户端该填的地址（随源不同：夹具在根上，交付带 `/delivery`）
    url: String,
    /// `try_wait` 看到它退出之后填上（退出码那句）。填上 = 不在跑了
    exited: Option<String>,
}

/// 一个进程一个工作台窗口，所以放模块级 —— 与 `mod.rs` 的 `SESSION` / `FLUSHER`
/// 同一条理由。存 `Option<DevSource>` 而不是一个"起没起过"的布尔：
/// 停掉之后要能再起，那就得把它从槽里拿走。
static RUNNING: OnceLock<Mutex<Option<DevSource>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<DevSource>> {
    RUNNING.get_or_init(|| Mutex::new(None))
}

/* ---------- 端口 / 命令 ---------- */

/// 端口：`PRESET_TEST_PORT` 给了就听它的 —— `server.mjs` 与 `dev.mjs` 读的是**同一个**
/// 变量，界面照它报地址才不会说错一个数。认不出的值（空 / 非数字 / 0）退回默认。
fn port_from(raw: Option<&str>) -> u16 {
    raw.map(str::trim)
        .and_then(|v| v.parse::<u16>().ok())
        .filter(|p| *p > 0)
        .unwrap_or(DEFAULT_PORT)
}

fn port() -> u16 {
    port_from(std::env::var("PRESET_TEST_PORT").ok().as_deref())
}

fn origin() -> String {
    format!("http://127.0.0.1:{}", port())
}

/// 起 `npm run preset-source:dev`（cwd = 仓库根）——**只有服务**，不碰客户端。
///
/// ★ **Windows 上必须过一层 `cmd /C`**：那边 `npm` 是 `npm.cmd`，而
/// `Command::new("npm")` 走 `CreateProcess`，它**不替你补 `.cmd` 后缀** ——
/// 直接起会报"程序找不到"。与 `release::npm_build` 同一条理由。
///
/// ★ 端哪一份由 [`ROOT_ENV`] 交下去（`server.mjs` 读它，`--root` 参数仍然优先）：
/// 命令本身不带参数，于是"换源"不必给这条命令另开一条 argv 路径。
///
/// ★ 发布序号 `+1` 由 [`BUMP_ENV`] 交下去：端出去的 `catalog.json` 自称"刚发过一版"，
/// 于是客户端看到的是正常的「有新版本」，而不是同号改内容那种"那一代目录不再唯一"。
fn spawn_server(repo: &Path, served: &Served) -> Result<Child, AppError> {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.arg("/C").arg("npm");
        c
    } else {
        Command::new("npm")
    };
    cmd.args(["run", NPM_SCRIPT])
        .current_dir(repo)
        .env(ROOT_ENV, &served.root)
        .env(BUMP_ENV, "1")
        /* 覆盖层**一直开着**：`server.mjs` 只在文件存在时才用它，找不到就回落到仓库那份。
        这样"模拟发布"在服务跑着的时候写进来的清单立刻生效，不用先停服务再起。 */
        .env(LOCAL_RELEASE_ENV, "1");
    /* 输出继承下去：服务与客户端 dev 的日志就打在起工作台的那个终端里 */
    cmd.stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        /* stdin 给 null：父子都在读 stdin 的话，敲键归谁就成了碰运气
        （`tauri dev` 自己也读 stdin 做热重载） */
        .stdin(Stdio::null());
    cmd.spawn()
        .map_err(|e| AppError::io("起不了 npm").with_detail(e.to_string()))
}

/* ---------- 收掉整棵进程树 ---------- */

/// **一个进程的后代**（不含它自己），按"深的先"排。
///
/// 先收曾孙再收儿子：反过来的话，刚杀掉的中间层会把下面那几层一起带走
/// （Windows 上尤其明显），后面的 PID 就只剩一句"已经不在了"。
///
/// 抽成**只吃父子表的纯函数**是为了能单测 —— 真起一棵进程树来测这个排序太贵，
/// 而"谁是谁的后代"正是这里唯一会写错的地方。表里 `0` 表示"没有父进程"。
fn descendants_deepest_first(parents: &HashMap<u32, u32>, root: u32) -> Vec<u32> {
    let mut found: Vec<(usize, u32)> = Vec::new();
    for pid in parents.keys().copied() {
        if pid == root {
            continue;
        }
        let mut hops = 0usize;
        let mut cur = pid;
        while let Some(&parent) = parents.get(&cur) {
            if parent == 0 {
                break;
            }
            hops += 1;
            if parent == root {
                found.push((hops, pid));
                break;
            }
            if hops > MAX_ANCESTOR_HOPS {
                break;
            }
            cur = parent;
        }
    }
    /* 同深度按 PID 排：排序结果只由这张表决定，测试才钉得住 */
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    found.into_iter().map(|(_, pid)| pid).collect()
}

/// 把 `cmd → npm → node → npx tauri → cargo → vite …` 这一整棵收掉。
///
/// ★ **必须收整棵**：只杀包装层的话，8787 那个服务与客户端 dev 会变成孤儿 ——
/// 下一次「启动」会撞在占着的端口上，而界面上看不出是谁占的。
/// 杀法用 `sysinfo`（`release` 已在用同一套，没有再拉依赖），逐个进程 kill。
fn kill_process_tree(root: u32) {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let parents: HashMap<u32, u32> = sys
        .processes()
        .iter()
        .map(|(pid, proc)| (pid.as_u32(), proc.parent().map(|p| p.as_u32()).unwrap_or(0)))
        .collect();
    for pid in descendants_deepest_first(&parents, root) {
        if let Some(proc) = sys.process(Pid::from_u32(pid)) {
            proc.kill();
        }
    }
}

/* ---------- 端口：谁占着，怎么让它让开 ---------- */

/// 端口有没有人在听（两个回环地址都试，见 [`crate::runtime::net::loopback::is_port_taken`]）。
///
/// 探测本身住在 `runtime::net::loopback` —— 判据 ① 要求网络字节只许住那一处。
/// 这里保留名字与调用面：语义、调用点一个都没动。
fn port_taken(port: u16) -> bool {
    crate::runtime::net::loopback::is_port_taken(port)
}

/// `127.0.0.1:5321` / `[::1]:5321` / `0.0.0.0:5321` → `5321`
fn port_of_addr(addr: &str) -> Option<u16> {
    addr.rsplit_once(':')?.1.parse().ok()
}

/// 谁在听这个端口。**平台各一套**，与旧项目 `mkppanel/presets_server.go` 的
/// `findListenPid` 同一个思路：Windows 用 `netstat -ano`，类 Unix 用 `lsof`。
fn listen_pid(port: u16) -> Option<u32> {
    if cfg!(windows) {
        let out = Command::new("netstat").arg("-ano").output().ok()?;
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            /* TCP    127.0.0.1:5321    0.0.0.0:0    LISTENING    1234 */
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 5
                || !f[0].eq_ignore_ascii_case("tcp")
                || !f[3].eq_ignore_ascii_case("listening")
                || port_of_addr(f[1]) != Some(port)
            {
                continue;
            }
            if let Ok(pid) = f[4].parse() {
                return Some(pid);
            }
        }
        return None;
    }
    let out = Command::new("lsof")
        .args([
            "-nP".to_owned(),
            format!("-iTCP:{port}"),
            "-sTCP:LISTEN".to_owned(),
        ])
        .output()
        .ok()?;
    for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
        /* node 1234 user 21u IPv4 … TCP *:5321 (LISTEN) */
        if let Some(pid) = line.split_whitespace().nth(1).and_then(|s| s.parse().ok()) {
            return Some(pid);
        }
    }
    None
}

/// PID → 进程名（`sysinfo` 只刷这一个，别为一行字去扫全表）。
fn process_name(pid: u32) -> Option<String> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), false);
    sys.process(Pid::from_u32(pid))
        .map(|p| p.name().to_string_lossy().into_owned())
}

/// 那个端口现在是谁的：PID + 名字。认不出（工具不在 / 输出格式变了）就 `None` ——
/// 界面照实说"认不出是谁"，不编。
fn listen_owner(port: u16) -> Option<(u32, String)> {
    let pid = listen_pid(port)?;
    Some((
        pid,
        process_name(pid).unwrap_or_else(|| "认不出名字".to_owned()),
    ))
}

/// 那句人话。**事实只有一处**：界面直接摆 `text`，不重写一遍措辞。
fn describe_conflict(c: &PortConflict) -> String {
    match (c.pid, c.process.as_deref()) {
        (Some(pid), Some(name)) => {
            format!("{}（{}）被 {}（PID {}）占着", c.port, c.role, name, pid)
        }
        (Some(pid), None) => format!("{}（{}）被 PID {} 占着", c.port, c.role, pid),
        _ => format!("{}（{}）被占着（认不出是谁）", c.port, c.role),
    }
}

/// 服务要用的那个端口上有没有别人。**这就是"别让人去终端里猜"的那一眼**：
/// 上一轮留下的服务还在、或者你手动起了一份 `preset-source:dev`，这一份就起不来。
/// 摆出来的是"谁占着"，问的是"要不要把它停掉"。
fn conflicts_of() -> Vec<PortConflict> {
    let mut out: Vec<PortConflict> = Vec::new();
    let p = port();
    if !port_taken(p) {
        return out;
    }
    let (pid, process) = match listen_owner(p) {
        Some((pid, name)) => (Some(pid), Some(name)),
        None => (None, None),
    };
    let mut c = PortConflict {
        port: p,
        role: "本地测试源要用的端口".to_owned(),
        pid,
        process,
        text: String::new(),
    };
    c.text = describe_conflict(&c);
    out.push(c);
    out
}

/// 「不齐」那句话说全（缺什么 + 怎么补）——给界面直接摆，不重写措辞。
impl SourceKind {
    fn missing_sentence(self, served: &Served) -> String {
        let e = self.missing(served);
        match e.detail {
            Some(d) => format!("{} —— {d}", e.message),
            None => e.message,
        }
    }
}

/// 那一行的内容：这一份**现在**在哪儿、客户端填什么地址、齐没齐。
///
/// ★ 现算：每一行都从**当前预设根**推出来 —— 根一变，这一行的地址与"齐没齐"
/// 立刻就是新的读数，界面不必自己推一遍。
///
/// 只有一行 —— 但仍按"列表"给，界面那套渲染不用为一个选项另写一版。
fn sources_of(_repo: &Path) -> Vec<SourceOption> {
    let presets = crate::workbench::paths::presets_root_path();
    [SourceKind::Delivery]
        .into_iter()
        .map(|kind| {
            let served = kind.derive(&presets);
            let ready = kind.ready(&served);
            let label = "当前交付";
            /* 本地发布不再是一行选项：有就自动叠，这里把"叠上了什么"说清楚 */
            let overlay = match local_manifests(&served).next() {
                Some(_) => format!("；已自动叠上本地发布（{}）", local_release_digest(&served)),
                None => "；本地发布目录里没有清单（客户端只会看到已发布的那一版）".to_owned(),
            };
            let base = format!(
                "端你生成出来的那一份。端出去时发布序号自动 +1 \
                 —— 客户端那边看到的就是「云端发了下一版」，和真发布一样{overlay}"
            );
            /* 先算完 missing 再搬 `served.url`：`missing_sentence` 还要借 `served` */
            let missing = (!ready).then(|| kind.missing_sentence(&served));
            SourceOption {
                kind,
                label: label.to_owned(),
                note: base,
                root: served.root.display().to_string(),
                url: served.url,
                ready,
                missing,
            }
        })
        .collect()
}

/// 起不来时那句总结（错误消息用）。
fn conflict_sentence(conflicts: &[PortConflict]) -> String {
    let parts: Vec<&str> = conflicts.iter().map(|c| c.text.as_str()).collect();
    format!("起不来 —— {}", parts.join("；"))
}

/// 停掉一个进程：**先走 `sysinfo`**（`release` 已在用同一套），
/// **拿不到再退回系统命令**（`taskkill /F` / `kill -9`）—— 权限不对时前者会悄悄失败。
fn kill_pid(pid: u32) -> Result<(), AppError> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), false);
    if let Some(p) = sys.process(Pid::from_u32(pid)) {
        if p.kill() {
            return Ok(());
        }
    }
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/F".to_owned(), "/PID".to_owned(), pid.to_string()]);
        c
    } else {
        let mut c = Command::new("kill");
        c.args(["-9".to_owned(), pid.to_string()]);
        c
    };
    let out = cmd
        .output()
        .map_err(|e| AppError::io("停不了那个进程").with_detail(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    Err(
        AppError::permission_denied(format!("停不了 PID {pid} 那个进程"))
            .with_detail(String::from_utf8_lossy(&out.stderr).trim().to_owned()),
    )
}

/* ---------- 状态视图 ---------- */

/// 退出码那句人话。`code() == None` = 被信号带走的（Unix）
fn exit_text(st: ExitStatus) -> String {
    match st.code() {
        Some(0) => "它自己退出了（退出码 0）".to_owned(),
        Some(c) => format!("它退出了（退出码 {c}）—— 刚才终端里那几条日志是原因"),
        None => "它被信号带走了（多半是在终端里按了 Ctrl+C）".to_owned(),
    }
}

/// `dev_source::DeliveredDto` —— 最近一次成功交付（tag 是冻结事实，账本是交付记录）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveredDto {
    pub version: String,
    pub tag: String,
    pub commit: String,
    pub at: String,
    /// 账本里有没有这一版的 `ok`（false = tag 打了但没记账，可补）
    pub recorded: bool,
}

/// `dev_source::PackageDto` —— 最新的本地安装包。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageDto {
    pub name: String,
    pub size: u64,
    pub path: String,
    /// 文件名里的版本
    pub version: String,
    /// 这一版**有没有 tag**。false ⇒ 只是生成过，**不算已交付**
    pub frozen: bool,
}

/// 一条**结构化诊断**：哪一项 / 读到什么 / 要不要管。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckRow {
    pub item: String,
    pub value: String,
    /// `ok` / `warn` / `error` —— 界面只按这一格上色，不重算
    pub level: String,
}

/// 三格版本身份 + 结论。**判定只在这里做一次**，前端不重算。
///
/// ★ **三个号不一样是正常的**（作者那张表写得很清楚）：
/// 仓库 `preview.6` / 已交付 `preview.5` / 客户端 `preview.5` —— 这叫"正在开发下一轮"，
/// **不许**报成错误。真问题只有一条：**清单与安装包不是同一轮** ——
/// 那会让客户端以为装上了新版本，实际装的是旧包。
/// 客户端**实际会拿到**的那一版软件清单。
///
/// 服务端优先端 `target/local-release/` 里那份（覆盖层），没有覆盖层才用交付根里那份。
/// 读错地方会让"本地已交付"永远停在已发布的那一版，并和包内版本互相对不上。
fn delivered_version(served: &Served) -> Option<String> {
    let overlay = local_release_dir(served).join(LOCAL_RELEASE_MANIFESTS.0);
    if overlay.is_file() {
        return json_version(&overlay);
    }
    json_version(
        &served
            .root
            .join(DELIVERY_SUBDIR)
            .join(LOCAL_RELEASE_MANIFESTS.0),
    )
}

fn version_checks(served: &Served, dev: &str, build: Option<&str>) -> Vec<CheckRow> {
    let delivered = delivered_version(served);
    let mut rows = vec![CheckRow {
        item: "仓库开发版本".to_owned(),
        value: dev.to_owned(),
        level: "ok".to_owned(),
    }];
    rows.push(CheckRow {
        item: "本地已交付".to_owned(),
        value: delivered.clone().unwrap_or_else(|| "还没交付过".to_owned()),
        level: if delivered.is_some() { "ok" } else { "warn" }.to_owned(),
    });
    rows.push(CheckRow {
        item: "安装包自报".to_owned(),
        value: build.unwrap_or("还没编过").to_owned(),
        level: if build.is_some() { "ok" } else { "warn" }.to_owned(),
    });
    if let (Some(d), Some(b)) = (&delivered, &build) {
        if d != b {
            rows.push(CheckRow {
                item: "清单与安装包不是同一轮".to_owned(),
                value: format!("清单 {d} · 安装包 {b}"),
                level: "error".to_owned(),
            });
        }
    }
    rows
}

fn base_status(repo: &Path, note: Option<String>) -> DevSourceStatus {
    let served = serve(&crate::workbench::paths::presets_root_path());
    let dev = dev_version(repo);
    let build = build_version(repo);
    DevSourceStatus {
        running: false,
        pid: None,
        /* 没在跑时给的也是**客户端该填的那一串**（带 `/delivery`）。
        只给 origin 的话，复制出去填进客户端会「取不到预设数据」——
        交付根那层的 `filesRoot: ".."` 要从 `/delivery` 这一级解回去。 */
        url: format!("{}/{}", origin(), DELIVERY_SUBDIR),
        source: None,
        source_root: String::new(),
        repo_root: repo.display().to_string(),
        command: format!("npm run {NPM_SCRIPT}"),
        note,
        /* 不在跑的时候才探端口：跑着的时候 8787 本来就是我们自己占着 */
        conflicts: conflicts_of(),
        sources: sources_of(repo),
        dev_version: dev.clone(),
        dev_version_text: dev.clone(),
        last_delivered: last_delivered(repo).map(|d| DeliveredDto {
            version: d.version,
            tag: d.tag,
            commit: d.commit,
            at: d.at,
            recorded: d.recorded,
        }),
        package: latest_package(&served).map(|p| {
            /* "已冻结"问 tag，不问交付记录：tag 才是冻结事实 */
            let frozen = Command::new("git")
                .args(["-C"])
                .arg(repo)
                .args(["rev-parse", "--verify", "--quiet"])
                .arg(format!("refs/tags/v{}^{{commit}}", p.version))
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            PackageDto {
                name: p.name,
                size: p.size,
                path: p.path,
                version: p.version,
                frozen,
            }
        }),
        published_version: published_version(repo),
        build_version: build.clone(),
        files: delivery_files(&served, repo),
        checks: version_checks(&served, &dev, build.as_deref()),
    }
}

fn status_of(cur: &DevSource, repo: &Path) -> DevSourceStatus {
    let mut st = base_status(repo, cur.exited.clone());
    st.pid = Some(cur.pid);
    st.running = cur.exited.is_none();
    /* 端的哪一份 / 端的哪个目录 / 客户端填哪一串：**在跑没在跑都报**——
    界面据此把那一行选中摆在"上次起的是它"上，地址也跟着换成它的那一串 */
    st.source = Some(cur.source);
    st.source_root = cur.root.display().to_string();
    st.url = cur.url.clone();
    if st.running {
        st.conflicts.clear();
    } else if let Some(first) = st.conflicts.first() {
        /* 它自己退了 → 把"多半为什么"也指出来。通跑踩出来的正是这一条：退出码 1
        背后是 5321 被占着，而那句话原来在界面上根本看不见（只有终端里有） */
        let why = format!("多半是 {} 被占着顶下来的", first.port);
        st.note = Some(match st.note.take() {
            Some(n) => format!("{n} —— {why}"),
            None => why,
        });
    }
    st
}

/// 现问一次子进程，把"它自己退了"这件事记下来（记过一次就不再问）。
fn refresh_exit(cur: &mut DevSource) {
    if cur.exited.is_some() {
        return;
    }
    match cur.child.try_wait() {
        Ok(None) => {}
        Ok(Some(st)) => cur.exited = Some(exit_text(st)),
        Err(e) => cur.exited = Some(format!("看不到它的状态：{e}")),
    }
}

/* ---------- 命令 ---------- */

/// 起本地测试源（= `npm run preset-source:dev`，**只起服务**），端当前交付。
///
/// **同一份幂等**：已经在跑的就是它，那就不动，把现状报回去 —— 第二份会撞在 8787 上，
/// 然后那个进程静悄悄地死掉，而人以为自己点了两下、起了两个。
///
/// **换了源 = 换源重启**：把那棵进程树整棵收掉，等端口让出来，再以新的那一份起。
/// 一件事一次点击，不用"先停再起"两步（中间那一步人容易忘，然后就撞端口了）。
///
/// **先验齐没齐，再动进程**：那一份还没生成时**如实拒绝** ——
/// 而且是在**杀掉手上那一份之前**就拒绝，选错了不该把正在跑的服务带下水。
///
/// **起之前先探端口**（[`conflicts_of`]）：被占着就如实拒绝，把那句人话（谁占着、
/// PID 多少）交出去，界面据此摆出「停掉它」那颗按钮 —— 而不是硬起、让它撞死在那里、
/// 只留一句"退出码 1"。
#[tauri::command(async)]
pub fn wb_dev_source_start() -> Result<DevSourceStatus, AppError> {
    crate::ipc::traced("wb_dev_source_start", |_| {
        let repo = crate::workbench::paths::repo_root();
        let presets = crate::workbench::paths::presets_root_path();
        /* 只剩一条路：端当前交付。本地发布那层按"目录里有没有清单"自动叠 */
        let source = SourceKind::Delivery;
        let served = source.derive(&presets);
        if !source.ready(&served) {
            return Err(source.missing(&served));
        }

        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());

        /* 已经在跑就是它 —— 幂等返回现状（没有"换源"这回事：
        只剩一条：端当前交付） */
        if let Some(cur) = guard.as_mut() {
            refresh_exit(cur);
            if cur.running_now() {
                return Ok(status_of(cur, &repo));
            }
        }

        /* ★ 端口那一眼：起之前把那个端口的占用者摆出来，而不是让它起一半死掉 */
        let conflicts = conflicts_of();
        if !conflicts.is_empty() {
            return Err(
                AppError::invalid_argument(conflict_sentence(&conflicts)).with_detail(
                    "界面会把这几条摆出来，并给一颗「停掉它」（`wb_dev_source_clear_conflict`）"
                        .to_owned(),
                ),
            );
        }
        let child = spawn_server(&repo, &served)?;
        let pid = child.id();
        tracing::info!(
            pid,
            source = ?source,
            root = %served.root.display(),
            "本地测试源起来了（npm run {NPM_SCRIPT}）"
        );
        let cur = DevSource {
            child,
            pid,
            source,
            root: served.root,
            url: served.url,
            exited: None,
        };
        let st = status_of(&cur, &repo);
        *guard = Some(cur);
        Ok(st)
    })
}

/// 停掉它（整棵进程树），把 8787 让出来。
///
/// ★ 收的是**整棵**：`npm` 底下那层进程若不一起收，服务就会变成孤儿占着端口。
/// 这里只起服务、不碰客户端，所以收掉的也只是这一条。
///
/// 没在跑时**幂等成功** —— 界面上的按钮不该因为"其实已经没了"而报错。
#[tauri::command(async)]
pub fn wb_dev_source_stop() -> Result<DevSourceStatus, AppError> {
    crate::ipc::traced("wb_dev_source_stop", |_| {
        let repo = crate::workbench::paths::repo_root();
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut cur) = guard.take() else {
            let note = match super::publish_snapshot::restore_on_stop(&repo) {
                Some(r) => format!("本来就没在跑；{r}"),
                None => "本来就没在跑".to_owned(),
            };
            return Ok(base_status(&repo, Some(note)));
        };
        kill_process_tree(cur.pid);
        /* 包装层自己收一次尸：Windows 上 PID 复用很快，不 wait 就分不清
        "我杀掉的那个"和"刚好新起来的另一个" */
        let _ = cur.child.kill();
        /* ★ **不报退出码**：这一下是**我们**按的信号，那个码只是终止的结果，
        摆到人眼前会被读成"出错了"（「已停（它退出了（退出码 1）……）」。
        该说的是"端口让出来没有"——那才是人关心的那一件事 */
        let note = match cur.child.wait() {
            Ok(_) => {
                let p = port();
                let t0 = Instant::now();
                while t0.elapsed() < Duration::from_secs(3) {
                    if !port_taken(p) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
                if port_taken(p) {
                    format!("已停，但 {p} 还被占着 —— 可能还有别的进程在听")
                } else {
                    format!("已停（{p} 让出来了）")
                }
            }
            Err(e) => format!("已停（不过收尸时出了点岔子：{e}）"),
        };
        /* 有发布快照就还原：停服务 = 这一轮测试结束，覆盖层回到拍快照时的样子 */
        let note = match super::publish_snapshot::restore_on_stop(&repo) {
            Some(r) => format!("{note}；{r}"),
            None => note,
        };
        tracing::info!(pid = cur.pid, "本地测试源已停（端口让出来了）");
        Ok(base_status(&repo, Some(note)))
    })
}

/// **在文件管理器里打开一个目录**（界面上那颗「打开交付目录」）。
///
/// 只接受**已经存在**的目录：路径是从后端 DTO 里带回来的那一串，界面没有理由
/// 自己拼；真不存在时如实拒绝，而不是让 `open` 在系统里弹一句看不懂的话。
#[tauri::command(async)]
pub fn wb_open_path(path: String) -> Result<(), AppError> {
    crate::ipc::traced("wb_open_path", |_| {
        let p = PathBuf::from(&path);
        if !p.is_dir() {
            return Err(AppError::invalid_argument(format!(
                "这个目录不在：{}",
                p.display()
            )));
        }
        #[cfg(target_os = "macos")]
        let opener = "open";
        #[cfg(target_os = "windows")]
        let opener = "explorer";
        #[cfg(all(unix, not(target_os = "macos")))]
        let opener = "xdg-open";
        Command::new(opener)
            .arg(&p)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| AppError::io("打不开文件管理器").with_detail(e.to_string()))?;
        Ok(())
    })
}

/// **停掉占着某个端口的那个进程**（界面上那颗「停掉它」）。
///
/// ★ **先验明正身再动手**：前端把它当时看到的 `pid` 交回来，这里重新问一次
/// "这个端口现在是谁的" —— 对不上就拒绝（PID 会被复用，照
/// `release::wb_release_kill_dev_watcher` 那条纪律：宁可让人自己动手，也不误伤）。
///
/// **幂等**：端口上没人了就直接说"不用停"，不报错（界面那颗按钮不该因为
/// "其实已经没了"而炸）。
#[tauri::command(async)]
pub fn wb_dev_source_clear_conflict(
    port: u16,
    pid: Option<u32>,
) -> Result<DevSourceStatus, AppError> {
    crate::ipc::traced("wb_dev_source_clear_conflict", |_| {
        let repo = crate::workbench::paths::repo_root();
        {
            let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cur) = guard.as_mut() {
                refresh_exit(cur);
                if cur.running_now() {
                    return Err(AppError::invalid_argument(
                        "本地测试源正在跑 —— 先点「停止」，再处理端口上的占用者",
                    ));
                }
            }
        }

        if !port_taken(port) {
            return Ok(base_status(
                &repo,
                Some(format!("{port} 上已经没人了 —— 不用停")),
            ));
        }
        let Some((now_pid, name)) = listen_owner(port) else {
            return Err(AppError::permission_denied(format!(
                "认不出占着 {port} 的是哪个进程（没拿到 PID）—— 请在那个终端里自己把它停掉"
            )));
        };
        if let Some(said) = pid {
            if said != now_pid {
                return Err(AppError::invalid_argument(format!(
                    "{port} 现在的占用者换人了：你看到的是 PID {said}，现在是 {name}（PID {now_pid}）—— 拒绝动手，请刷新再看一眼"
                )));
            }
        }

        kill_pid(now_pid)?;
        /* 等端口真的让出来（**有界**）：进程收到了终止信号，但端口未必立刻释放 */
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(3) {
            if !port_taken(port) {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let note = if port_taken(port) {
            format!(
                "{name}（PID {now_pid}）已经收到终止，但 {port} 还被占着 —— 可能还有别的进程在听"
            )
        } else {
            format!("已停掉占着 {port} 的 {name}（PID {now_pid}）")
        };
        tracing::info!(port, pid = now_pid, name = %name, "端口占用者已停");
        Ok(base_status(&repo, Some(note)))
    })
}

/// 现在到底在不在跑。界面按它画按钮与状态那两行 —— **每次现问**，
/// 所以"人在终端里 Ctrl+C 了"这件事也看得见。
#[tauri::command(async)]
pub fn wb_dev_source_status() -> Result<DevSourceStatus, AppError> {
    crate::ipc::traced("wb_dev_source_status", |_| {
        let repo = crate::workbench::paths::repo_root();
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(cur) => {
                refresh_exit(cur);
                Ok(status_of(cur, &repo))
            }
            None => Ok(base_status(&repo, None)),
        }
    })
}

impl DevSource {
    /// 还活着吗（`exited` 没填上就是）。给 `start` 的幂等判断用
    fn running_now(&self) -> bool {
        self.exited.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parents(pairs: &[(u32, u32)]) -> HashMap<u32, u32> {
        pairs.iter().copied().collect()
    }

    /// 深的后代排前面，且只收这一棵的
    #[test]
    fn descendants_are_collected_deepest_first() {
        let t = parents(&[
            (50, 0),   // 我们的包装层（root 自己）
            (100, 50), // 儿子
            (200, 100),
            (300, 200), // 曾孙
            (999, 1),   // 别人家的树
        ]);
        assert_eq!(descendants_deepest_first(&t, 50), vec![300, 200, 100]);
    }

    /// 起点自己与不相干的进程一个都不许动
    #[test]
    fn the_root_itself_and_strangers_are_left_alone() {
        let t = parents(&[(10, 1), (11, 10), (12, 1), (13, 12)]);
        assert_eq!(descendants_deepest_first(&t, 10), vec![11]);
        /* 1 是它俩共同的爹：孙子（11/13）先，儿子（10/12）后 */
        assert_eq!(descendants_deepest_first(&t, 1), vec![13, 11, 12, 10]);
        assert!(descendants_deepest_first(&t, 777).is_empty());
    }

    /// 成环的父子表**不许把循环挂死** —— 宁可少杀几个，也不能僵在那里
    #[test]
    fn a_cycle_never_hangs() {
        let t = parents(&[(1, 2), (2, 1)]);
        assert!(descendants_deepest_first(&t, 7).is_empty());
    }

    /// 没有父进程（`0`）的那一层到此为止，不再往上找
    #[test]
    fn an_orphan_chain_stops_at_zero() {
        let t = parents(&[(5, 0), (6, 5)]);
        assert_eq!(descendants_deepest_first(&t, 5), vec![6]);
    }

    /// 端口跟着 `PRESET_TEST_PORT` 走 —— 与 `server.mjs` / `dev.mjs` 同一个变量，
    /// 认不出的值一律退回默认（不能在界面上报一个服务其实没在听的地址）
    #[test]
    fn the_port_follows_the_same_env_var_as_the_server() {
        assert_eq!(port_from(None), DEFAULT_PORT);
        assert_eq!(port_from(Some("9000")), 9000);
        assert_eq!(port_from(Some(" 9001 ")), 9001);
        assert_eq!(port_from(Some("")), DEFAULT_PORT);
        assert_eq!(port_from(Some("abc")), DEFAULT_PORT);
        assert_eq!(port_from(Some("0")), DEFAULT_PORT);
        assert_eq!(port_from(Some("70000")), DEFAULT_PORT);
    }

    /// 我们点的就是 `package.json` 里真有的那条 script：改了名字这里会红，
    /// 而不是等人点了按钮才发现"没有这条 script"
    #[test]
    fn the_npm_script_we_run_exists_in_package_json() {
        let pkg = crate::workbench::paths::repo_root().join("package.json");
        let text = std::fs::read_to_string(&pkg)
            .unwrap_or_else(|e| panic!("读不了 {}：{e}", pkg.display()));
        let value: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{} 不是 JSON：{e}", pkg.display()));
        assert!(
            value["scripts"][NPM_SCRIPT].is_string(),
            "package.json 的 scripts 里没有 {NPM_SCRIPT}"
        );
    }

    /// **真起一棵 node 进程树（node → node），验整棵被收掉**（`--ignored` 才跑）。
    ///
    /// 为什么值得有这一条：`descendants_deepest_first` 是纯函数、好测，但
    /// "**收了之后它们真的不在进程表里了**"只有真起一次才答得了 —— 而这正是
    /// 「停止」那颗按钮唯一的承诺（漏收一个，8787 就留在那儿，下一次「启动」撞端口）。
    ///
    /// 为什么 `#[ignore]`：它要这台机器上有 `node`（本仓的 dev 流程本来就要），
    /// 而且真起进程。**显式跑才有意义**：
    /// `cargo test --lib --features workbench -- --ignored smoke_kill_tree`
    ///
    /// **处处有界**：收树那一步放到独立线程里、只等 10 秒 —— 真机上点「停止」
    /// 卡住界面的那种坏法，在这里会变成一条失败，而不是一条把测试套件挂死的用例。
    #[test]
    #[ignore]
    fn smoke_kill_tree() {
        let script = "require('child_process').spawn(process.execPath,\
                      ['-e','setInterval(function(){},1e3)'],{stdio:'ignore'});\
                      setInterval(function(){},1e3)";
        let mut root = Command::new("node")
            .args(["-e", script])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("起不了 node（这台机器上没有 node 就该忽略这条）");
        let root_pid = root.id();

        /* 等儿子生出来：最多等 5 秒 */
        let mut child_pid = None;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let mut sys = System::new();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            child_pid = sys
                .processes()
                .iter()
                .find(|(_, p)| p.parent().map(|q| q.as_u32()) == Some(root_pid))
                .map(|(pid, _)| pid.as_u32());
            if child_pid.is_some() {
                break;
            }
        }
        let child_pid = child_pid.expect("儿子没生出来（node 起了但没 spawn？）");

        /* 收树：独立线程 + 10 秒上限 */
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            kill_process_tree(root_pid);
            let _ = tx.send(());
        });
        assert!(
            rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(),
            "kill_process_tree 超过 10 秒没回来 —— 生产里点「停止」会卡住界面"
        );

        let _ = root.kill();
        let _ = root.wait();
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let mut sys = System::new();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            let alive = |pid: u32| sys.process(Pid::from_u32(pid)).is_some();
            if !alive(root_pid) && !alive(child_pid) {
                return;
            }
        }
        panic!("收完还活着（包装层 {root_pid} / 儿子 {child_pid}）—— 只杀到包装层");
    }

    /// 端口从地址里剥出来：`netstat` 给的形式有两种（v4 / v6）
    #[test]
    fn the_port_is_read_out_of_the_address() {
        assert_eq!(port_of_addr("127.0.0.1:5321"), Some(5321));
        assert_eq!(port_of_addr("0.0.0.0:8787"), Some(8787));
        assert_eq!(port_of_addr("[::1]:5321"), Some(5321));
        assert_eq!(port_of_addr("[::]:8787"), Some(8787));
        assert_eq!(port_of_addr("127.0.0.1"), None);
        assert_eq!(port_of_addr("*:*"), None);
    }

    /// **三份源各自端哪儿、客户端填什么地址** —— 一行一行钉住。
    ///
    /// 最要紧的是 `delivery` 那一条：它端的目录是**预设根**、填的地址带 `/delivery`。
    /// 真交付根的 `source.json` 写着 `filesRoot: ".."`（交付文件 `mkp/presets/*.toml`
    /// 住在预设根底下，不在 `delivery/` 里），所以只端 `delivery/` 那一层的话，
    /// 客户端按 `..` 解出来的文件全在服务根外面 —— 一个一个都是 403。
    /// 这条链就是在这一处悄悄断的，值得专门钉一条。
    #[test]
    fn the_source_serves_the_root_that_makes_files_addressable() {
        let presets = Path::new("/tmp/repo/presets");
        let production = Path::new("/tmp/repo/preset-data/production");

        let d = SourceKind::Delivery.derive(presets);
        assert_eq!(
            d.root, production,
            "交付那一份端的是 production 根（filesRoot: \"..\" 得解得到那儿）"
        );
        assert_eq!(
            d.url,
            format!("{}/delivery", origin()),
            "客户端要填 <地址>/delivery，不是裸地址"
        );
    }

    /// **「当前交付」跟着调用方给的预设根走** —— 端的就是那次生成的落点，
    /// 换个根就换一个目录（不写死 `presets/`）。
    #[test]
    fn the_delivery_source_serves_the_presets_root_it_is_given() {
        let repo = Path::new("/tmp/repo");
        let real = repo.join("presets");
        let other = repo.join("some-other").join("presets");
        let a = SourceKind::Delivery.derive(&real);
        let b = SourceKind::Delivery.derive(&other);
        assert_eq!(a.root, repo.join("preset-data/production"));
        assert_eq!(b.root, repo.join("some-other/preset-data/production"));
        assert_ne!(a.root, b.root, "两份预设根必须端出两个不同的目录");
        /* 缺的那份标志文件也各说各的（界面据此告诉人"去哪儿生成"） */
        assert!(SourceKind::Delivery
            .marker(&a)
            .ends_with("delivery/source.json"));
        assert_ne!(
            SourceKind::Delivery.marker(&a),
            SourceKind::Delivery.marker(&b)
        );
    }

    /// 不齐时那句人话要**指对方向**：交付产物缺了就去点「生成」，
    /// 本地发布缺了就去跑 `npm run local-release`。
    #[test]
    fn a_source_that_is_not_ready_says_how_to_make_it_ready() {
        let presets = Path::new("/tmp/repo/presets");
        let served = SourceKind::Delivery.derive(presets);
        let delivery = SourceKind::Delivery.missing_sentence(&served);
        assert!(delivery.contains("生成"), "实测：{delivery}");
        assert!(
            !delivery.contains("preset-source:make"),
            "夹具那一套已经退役，别再把人指过去：{delivery}"
        );
    }

    /// 盘上没有的东西**照实说没有**，不许摆一行"存在"（作者要的是真实状态）。
    #[test]
    fn missing_files_are_reported_as_missing() {
        let repo = Path::new("/tmp/nonexistent-repo-for-mkpse");
        let served = serve(&repo.join("presets"));
        let files = delivery_files(&served, repo);
        assert!(
            files.iter().all(|f| !f.exists && f.size.is_none()),
            "一个都不存在：{files:?}"
        );
        assert!(
            files.iter().any(|f| f.name == "catalog.json"),
            "该列的那几份照列，只是状态为不存在"
        );
        assert!(
            files
                .iter()
                .any(|f| f.name == LOCAL_RELEASE_MANIFESTS.0 && f.version.is_none()),
            "读不出版本就别编一个"
        );
    }

    /// 版本对不上要**把两个号都写出来**（作者：「你这都是 0.0.4 了，里面还显示 0.0.3」）。
    #[test]
    fn a_version_mismatch_is_spelled_out() {
        let d = tempfile::tempdir().unwrap();
        let presets = d.path().join("presets");
        let delivery = d.path().join("preset-data/production/delivery");
        std::fs::create_dir_all(&delivery).unwrap();
        crate::fsx::atomic::atomic_write(
            &delivery.join(LOCAL_RELEASE_MANIFESTS.0),
            br#"{"version":"0.0.10-preview.5"}"#,
        )
        .unwrap();
        let served = serve(&presets);

        let rows = version_checks(&served, "0.0.10-preview.6", Some("0.0.10-preview.3"));
        assert!(
            rows.iter().any(|r| r.level == "error"
                && r.value.contains("0.0.10-preview.5")
                && r.value.contains("0.0.10-preview.3")),
            "两个号都要出现在那条 error 里：{rows:?}"
        );

        /* **开发版本领先不算错**：仓库 6 / 已交付 5 / 包内 5 是常态 */
        let normal = version_checks(&served, "0.0.10-preview.6", Some("0.0.10-preview.5"));
        assert!(
            normal.iter().all(|r| r.level != "error"),
            "只是轮到下一轮，不许报错：{normal:?}"
        );
    }

    /// 那一行：**名字与说法由后端给**，带根与地址、齐没齐都说得出
    /// （界面不自己拼一套措辞，也就不存在"两处说法不一样"）。
    ///
    /// 只剩「当前交付」这一项，说法里要把**本地发布叠没叠上**讲清楚。
    #[test]
    fn the_row_is_told_by_the_backend() {
        let rows = sources_of(Path::new("/tmp/repo"));
        assert_eq!(rows.len(), 1, "只剩「当前交付」，没有可选项");
        assert_eq!(rows[0].kind, SourceKind::Delivery);
        for r in &rows {
            assert!(!r.label.is_empty() && !r.note.is_empty(), "{:?}", r.kind);
            assert!(r.url.starts_with("http://127.0.0.1:"), "{:?}", r.kind);
            assert!(!r.root.is_empty(), "{:?}", r.kind);
            /* 齐 / 不齐两种情形都要说得出话：不齐时补齐那句，齐时就没有那句 */
            assert_eq!(r.missing.is_none(), r.ready, "{:?}", r.kind);
        }
        assert!(
            rows[0].note.contains("生成"),
            "要说清它端的是哪一份：{}",
            rows[0].note
        );
        assert!(
            rows[0].note.contains("+1"),
            "要说清端出去时序号自动 +1（否则人会以为客户端那边不该有新版）：{}",
            rows[0].note
        );
        /* ★ 本地发布叠没叠上必须写在同一句话里（作者卡的就是"看不出服务端给的是谁"） */
        assert!(
            rows[0].note.contains("本地发布"),
            "要把本地发布那一层说清楚：{}",
            rows[0].note
        );
    }

    /// 三档说法：认得名 / 只有 PID / 认不出 —— **认不出时不许编一个名字出来**
    #[test]
    fn a_conflict_says_who_holds_the_port_or_admits_it_cannot_tell() {
        let mk = |pid: Option<u32>, process: Option<&str>| {
            let mut c = PortConflict {
                port: 5321,
                role: "客户端 dev 的 vite 端口".to_owned(),
                pid,
                process: process.map(str::to_owned),
                text: String::new(),
            };
            c.text = describe_conflict(&c);
            c
        };
        assert_eq!(
            mk(Some(1234), Some("node.exe")).text,
            "5321（客户端 dev 的 vite 端口）被 node.exe（PID 1234）占着"
        );
        assert_eq!(
            mk(Some(1234), None).text,
            "5321（客户端 dev 的 vite 端口）被 PID 1234 占着"
        );
        assert!(mk(None, None).text.contains("认不出是谁"));

        /* 起不来那句总结：几条并成一句、以"起不来"开头 */
        let s = conflict_sentence(&[mk(Some(1), Some("node.exe"))]);
        assert!(s.starts_with("起不来"), "实测「{s}」");
        assert!(s.contains("PID 1"));
    }

    /// 报给界面的那条命令与真起的那条是同一个（界面不自己拼一遍，也就不该漂）——
    /// **而且是"只起服务"的那一条**
    #[test]
    fn the_reported_command_is_the_one_we_spawn() {
        let st = base_status(Path::new("/tmp/repo"), None);
        assert_eq!(st.command, "npm run preset-source:dev");
        assert!(st.url.starts_with("http://127.0.0.1:"));
        assert!(!st.running && st.pid.is_none());
        /* 从没起过：不谎报"端的是哪一份"（免得界面把某一行当成"正在端"） */
        assert!(st.source.is_none() && st.source_root.is_empty());
        assert_eq!(st.sources.len(), 1, "只剩「当前交付」，没有可选项");
        /* 版本那三格必须**永远有话说**：开发版本读不到就写「—」，不许空着 */
        assert!(!st.dev_version.is_empty(), "开发版本那一格不许空");
    }

    /// **序号 +1 这个开关的名字得是 `server.mjs` 真读的那个** —— 与 `ROOT_ENV` 同一条理由：
    /// 拼错的话服务照起、序号也不拨，客户端那边就退回"同号改了内容"那种像坏了的读数。
    #[test]
    fn the_bump_flag_is_the_one_the_server_reads() {
        let server = crate::workbench::paths::repo_root()
            .join("scripts")
            .join("preset-test-server")
            .join("server.mjs");
        let text = std::fs::read_to_string(&server)
            .unwrap_or_else(|e| panic!("读不了 {}：{e}", server.display()));
        assert!(
            text.contains(BUMP_ENV) && text.contains("--bump-serial"),
            "server.mjs 不认 {BUMP_ENV} —— 序号那一下会静悄悄地不生效"
        );
    }

    /// **端哪一份靠 `PRESET_TEST_ROOT` 交下去**，而它得是 `server.mjs` 真读的那个名字 ——
    /// 改名 / 拼错会表现成"服务起得来、但端的是默认那份"，
    /// 那是一种看不出错的错：界面上写着这一份，客户端拿到的却是另一份。
    #[test]
    fn the_root_env_var_is_the_one_the_server_reads() {
        let server = crate::workbench::paths::repo_root()
            .join("scripts")
            .join("preset-test-server")
            .join("server.mjs");
        let text = std::fs::read_to_string(&server)
            .unwrap_or_else(|e| panic!("读不了 {}：{e}", server.display()));
        assert!(
            text.contains(ROOT_ENV),
            "server.mjs 不认 {ROOT_ENV} —— 换源那一下会静悄悄地端回默认那份"
        );
        /* 而且它必须比默认值优先：`--root` 参数仍然最先认 */
        assert!(
            text.contains("--root") && text.contains(ROOT_ENV),
            "server.mjs 那边 `--root` 与 {ROOT_ENV} 得都在"
        );
    }
}
