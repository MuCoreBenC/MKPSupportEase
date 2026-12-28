//! 「当前用哪个远端」——这份设置的读写与校验。
//!
//! # 为什么单独一个小模块
//!
//! 第二圈把下载从"本地目录源"换成真远端源之后，**远端的地址是谁、写在哪**成了一个
//! 必须有人管的持久状态。它不属于 [`super::delivery`]（那是管道，不管地址从哪来），
//! 也不属于 [`super::net`]（那是取字节的动作）——这里只回答一件事：
//! **这一台机器上，云端在哪**。
//!
//! # 为什么是这个形状
//!
//! 地址**不写进 catalog**：`presets/` 是内容源，换 Gitee 或换成自己的 CDN 是部署的事，
//! 不该为此重新发布一次说明书。于是分工变成:
//!
//! ```text
//! source.json（Source Manifest）说：寻址规则 —— catalog / manifest / release / content
//!                                    / filesRoot 各从哪个锚点找（全相对引用）
//! catalog 说：有一个文件叫 A1-standard.toml，它在交付集合里的位置是 delivery/mkp/presets/…
//! 这份设置说：当前的数据源是哪一份 source.json（云端 GitHub / 云端 Gitee / 自建）
//! 下载地址 = SourceResolver（唯一寻址出口）算，业务层不拼
//! ```
//!
//! 两半都是它们各自领域的唯一主人：Manifest 是**寻址规则声明**，Catalog 是**资源清单**
//! —— Catalog 不得自带第二套根/URL（`docs/RESOURCE-ADDRESSING-ROADMAP.md` 铁律 ⑥）。
//!
//! # 存储规矩（2026-10-06 起：AppState 的一格）
//!
//! 以前这份设置自己占一个文件（`run/preset-source.json`，沿用旧「一种状态一个文件」
//! 那套）；2026-10-06 架构决策（`docs/APP-STATE.md`）把它并进 `run/app-state.json` 的
//! `presetSource` 格 —— **落盘只走 [`super::app_state`]（整份读-改-写 + 原子替换）**，
//! 这里只剩设置的**形状与校验**（[`make_source`]）、解析与寻址，以及迁移用的旧档
//! 读取器 [`read_source_file`]（1 代老档的读法住那里）。坏档报 `CORRUPTED` 不静默；
//! 它也**不进 localStorage** —— C4 之后 localStorage 只住纯前端偏好，
//! 而这份地址最终要交给 Rust 侧去发起下载。
//!
//! # 两种入口（第十七刀起）
//!
//! "当前用哪个远端"有两个来源，语义**故意不同**：
//!
//! ```text
//! 手动覆盖（设置页 → 高级设置）  = 交付目录 / source.json 地址 / 仓库·分支页
//!                                 （开发 / 排查通道：本地 http.server、自建镜像、
//!                                   自己那一支还没合的预设数据…）
//! 内置（构建期注入）            = 一个 Bootstrap 地址：指向 source.json，
//!                                 由它声明寻址规则
//!                                 （正式通道：换部署位置只改 source.json，客户端不重发）
//! ```
//!
//! 覆盖优先。两条路解析出来的是**同一个形状**（[`ResolvedSource`]：一个
//! [`SourceResolver`]），下游（下载 / 检查更新 / 应用更新）只从它拿地址，不各自拼 URL。
//!
//! # 没有地址时怎么办
//!
//! **如实说还没配置，不编一个 URL 出来假装能下。** 默认地址由构建方注入：
//! 环境变量 `MKPSE_PRESET_SOURCE` > 工作台配置（`workbench/data-spaces.json` 编译期身份，
//! 见 `src-tauri/build.rs`）—— 注入了才有默认值。正常构建内置的是**云端 Bootstrap**；
//! "没配"只该发生在开发构建（既没注入也没手动指定）。

use postprocess::diag::messages;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppError;

use super::paths::SOURCE_FILE;
use super::resolver::{ResourceRef, SourceResolver};
use super::source_identity::SourceIdentity;

/// 设置格式的代次。加字段不升号，改语义才升（与 catalog / active-preset 同一条）。
///
/// ★ **2**（2026-10-05，作者拍"两个云端源 + 收起的自定义"）：从"一个地址"改成
/// **"选哪一个源"** —— 语义变了，所以升号。
/// **读 1 代老档不是兼容层**：1 代那个 `baseUrl` 就是"用户手填的地址"，
/// 它的含义在新模型里**正好是 `custom`**（`customUrl`）。不猜、不迁移、不回填。
pub const SOURCE_SCHEMA: u32 = 2;

/// 目录（catalog）在交付面上的固定文件名（`GetPlan` 的进度名也用它）。
/// 具体位置由 Source Manifest 的 `catalog` 声明，客户端不猜。
pub const CATALOG_FILE: &str = "catalog.json";

/// **软件发布信息**（`release.json`）的固定文件名（`GetPlan` 的进度名也用它）。
///
/// ★ 它**不是预设数据**：是「有没有新版本的 SupportEase」这条**软件发布链**的信息源，
/// 与"预设数据能不能读"是两件事。具体位置由 Source Manifest 的 `release` 声明
/// （2026-10-05 起住交付根 `preset-data/production/delivery/` 里，与其他交付元数据同边界）。
pub const RELEASE_FILE: &str = "release.json";

/// **预览版**软件发布信息的文件名（2026-11-05 双通道）。
///
/// 形状与 `release.json` 完全一致（`releaseSchema` 仍 1），只放预览版；
/// 具体**位置**仍由 Source Manifest 的 `releasePreview` 声明，这里只是进度名，
/// 客户端不拿它去拼地址。
pub const RELEASE_PREVIEW_FILE: &str = "release-preview.json";

/// **Windows 正式版**软件发布信息的文件名（每平台独立清单）。
/// 具体位置由 Source Manifest 的 `releaseWindows` 声明，这里只是进度名。
pub const RELEASE_WINDOWS_FILE: &str = "release-windows.json";

/// **Windows 预览版**软件发布信息的文件名。
/// 具体位置由 Source Manifest 的 `releaseWindowsPreview` 声明，这里只是进度名。
pub const RELEASE_WINDOWS_PREVIEW_FILE: &str = "release-windows-preview.json";

/// 构建方可注入的默认地址（`MKPSE_PRESET_SOURCE`）—— **第十七刀起语义是 Bootstrap
/// 地址**（指向 `source.json` 的文件地址）。**变量没设就再看工作台
/// 配置**（那是 build.rs 的事，到这里时已经被合并成一个值）。
const DEFAULT_BASE_URL: Option<&str> = option_env!("MKPSE_PRESET_SOURCE");

/// **第二个内置源**（Gitee）的 Bootstrap 地址（`MKPSE_PRESET_SOURCE_GITEE`）。
///
/// ★ 为什么是两个而不是"一个地址 + 用户自己改"（作者 2026-10-05）：国内直连 Gitee、
///   直连 GitHub 要靠代理 —— **两个都是云端源，用户只管选**。
///   没注入就不出现在界面里（不硬编一个地址进来：那会把"部署在哪"这件事写死在客户端）。
const GITEE_BASE_URL: Option<&str> = option_env!("MKPSE_PRESET_SOURCE_GITEE");

/// 自定义源的**三种形状**（作者 2026-10-05 / 2026-10-18 两次真机踩出来的）。
///
/// ```text
/// 交付目录        https://host/preset-data/production/delivery/              目录下就有 source.json
/// Bootstrap       https://host/preset-data/production/delivery/source.json   寻址规则声明
/// 仓库 / 分支页   https://github.com/<o>/<r>/tree/<分支>       按仓库约定找 preset-data/production/delivery
/// ```
///
/// ★ **同一个"云端地址"，用户十有八九会填后两种**（他们看到的就是 `source.json`
/// 那个文件、或者网页上挑好分支的那一页）。自 Source Manifest v2 起前两种殊途同归：
/// 最终都读 `{交付目录}/source.json`（寻址规则只住这一份文件，"直接读 catalog.json"
/// 的第三种读法已废 —— 没有 Manifest 就没有 `filesRoot`，客户端只能靠猜，那正是要
/// 消灭的）。形状的区别只剩"用户当初填的是哪一种"，记在盘上只为省一次探测。
///
/// ★ **第三种是唯一需要"猜路径"的一种**（作者 2026-10-18：「我之前要做的一个功能
/// 就是支持分支」）：他贴的是分支页，不是交付目录 —— 那就按**仓库约定**
/// （[`REPO_DELIVERY_DIR`]）往下找。只对 `github.com` / `gitee.com` 的网页地址猜，
/// 自建源与 raw 地址一律不动。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CustomShape {
    /// 还没探过（老档、或刚写下来还没联网）：**运行时自适应**
    #[default]
    Unset,
    /// 用户填的是**交付目录**（客户端补上 `/source.json` 再读）
    Root,
    /// 用户填的就是 `source.json` 地址（原样读）
    Bootstrap,
    /// 用户填的是**仓库页 / 分支页**（`…/tree/<ref>`）：按仓库约定到
    /// [`REPO_DELIVERY_DIR`] 下读 `source.json`（ref 由他填的那条 URL 决定）
    Repo,
}

/// 用户在三个值里选哪一个（盘上就存这个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceMode {
    /// 内置：Gitee（国内直连）
    Gitee,
    /// 内置：GitHub
    Github,
    /// 自定义（折叠在高级设置里的那一个）
    Custom,
}

impl SourceMode {
    /// 线上名（盘上写的就是它）。**认不出 → `None`**（不猜：宁可报"认不出"，
    /// 也不要悄悄落到某个源上——那会让用户以为自己在用 A、其实在用 B）。
    ///
    /// 顺带 **trim**（调用方不必各写一遍；前后空格是"复制地址"最常见的脏东西）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "gitee" => Some(Self::Gitee),
            "github" => Some(Self::Github),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// 线上名（盘上写的就是它；DTO 也用它）。
    pub fn wire(self) -> &'static str {
        match self {
            Self::Gitee => "gitee",
            Self::Github => "github",
            Self::Custom => "custom",
        }
    }
    /// 界面上给用户看的那一句（**产品文案只有这一处**）。
    pub fn label(self) -> String {
        match self {
            Self::Gitee => ::postprocess::diag::messages::text("ui.runtime.source.gitee", &[]),
            Self::Github => "GitHub".to_owned(),
            Self::Custom => ::postprocess::diag::messages::text("ui.runtime.source.custom", &[]),
        }
    }

    /// 这个模式下"生效的地址"从哪来：内置看构建期注入，自定义看盘上那份。
    pub fn builtin_url(self) -> Option<&'static str> {
        match self {
            Self::Gitee => GITEE_BASE_URL,
            Self::Github => DEFAULT_BASE_URL,
            Self::Custom => None,
        }
    }
}

/// 出厂默认选哪个。
///
/// ★ 0.0.3 先是 **GitHub**（Gitee 镜像还没全部就绪，默认指过去等于把用户往取不到
///   数据的地方带）；0.0.7 起翻成 **Gitee** —— 国内直连更稳，镜像内容已与 GitHub 对齐
///   （作者 2026-10-27 裁定）。
pub const DEFAULT_MODE: SourceMode = SourceMode::Gitee;

/// 两个内置源（给界面摆两个固定选项用；没注入的那个**不出现**）。
pub fn builtin_sources() -> Vec<(SourceMode, String)> {
    [
        (SourceMode::Gitee, GITEE_BASE_URL),
        (SourceMode::Github, DEFAULT_BASE_URL),
    ]
    .into_iter()
    .filter_map(|(mode, url)| url.map(|u| (mode, u.to_owned())))
    .collect()
}

/// 当前选中的远端数据源
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PresetSource {
    pub source_schema: u32,
    /// 用户选了哪一个（`gitee` / `github` / `custom`）
    pub mode: SourceMode,
    /// `mode = custom` 时的那份地址（其余模式为 `null`）—— **用户填的那一份**，
    /// 界面显示它、跳转也用它（他填的是分支页，就该看见分支页）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_url: Option<String>,
    /// 自定义那份地址是**哪种形状**（[`CustomShape::Unset`] = 还没探过 → 运行时自适应）
    #[serde(default)]
    pub custom_shape: CustomShape,
    /// 探通之后**实际读到 `source.json` 的那一份地址**（`custom` 才有）。
    ///
    /// ★ 为什么把"探出来的结果"也存下来：用户贴的可能是仓库 / 分支页
    ///   （`…/tree/<ref>`），真正能读的那一份在 `preset-data/production/delivery/` 下面。只存
    ///   "形状 + 用户输入"就等于**再推一遍**，而推导是第二套判据 —— 推错一次
    ///   就是"设置页看着成、重启之后静默失灵"（2026-10-18 就是这一处没做好）。
    ///   存下它，解析时只有一个事实：**从这一份读的**。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_resolved: Option<String>,
    /// 更新分支（ref）：与下载镜像分开。`None` = 用镜像地址自带的分支。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

impl PresetSource {
    /// 把"探通的那一份"钉在设置上（只有 `custom` 用得上）。
    ///
    /// 地址与 `custom_url` 一样过 [`normalize_base_url`]（只认 http(s)、去尾斜杠）：
    /// 它要交给下载栈，不能被塞进 `file://` 之类的东西。
    pub fn with_resolved(mut self, url: &str) -> Result<Self, AppError> {
        self.custom_resolved = Some(normalize_base_url(url)?);
        Ok(self)
    }
}

/// 当前这一台机器的"远端入口"（覆盖优先，见模块头）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceEntry {
    /// 手动指定：**用户填的那份地址** + 它是哪种形状。
    /// 开发 / 排查通道（本地 http.server、自建镜像、另一个云端源…）。
    ///
    /// ★ `shape` 是探出来的那一种（[`CustomShape::Unset`] = 还没探过 → 运行时自适应）：
    /// **同一个地址几种读法**（目录 / `source.json` / 仓库页）都能认，见 [`probe_custom`]。
    /// ★ `resolved` = 探通之后**实际读的那一份**（新档都有）。有它就直接读它 ——
    /// 不再按形状重推（重推是第二套判据，2026-10-18 的分支页就是栽在那儿）。
    Custom {
        url: String,
        shape: CustomShape,
        resolved: Option<String>,
    },
    /// 构建期注入：**Bootstrap 地址** —— 指向 `source.json`，
    /// 由它声明寻址规则。正式通道
    Bootstrap { url: String },
}

/// 解析出来的"远端在哪"：一个装配好的 [`SourceResolver`]。**所有联网动作的唯一出发点**
/// （下载 / 检查更新 / 应用更新都从它拿地址，不各自拼 URL）
#[derive(Debug, Clone)]
pub struct ResolvedSource {
    pub resolver: SourceResolver,
    /// 当前用户选的是哪条源（`gitee` / `github` / `custom`）。
    /// 软件更新按它挑同一份资产的地址；`custom` 没有镜像地址，退回主 URL。
    mode: SourceMode,
}

impl ResolvedSource {
    /// 当前源（`gitee` / `github` / `custom`）。
    pub fn mode(&self) -> SourceMode {
        self.mode
    }

    /// catalog 的完整 URL（检查 / 应用更新取它）
    pub fn catalog_url(&self) -> Result<String, AppError> {
        self.resolver
            .resolve(ResourceRef::Catalog)?
            .remote_or("目录（catalog）")
    }

    /// 软件发布信息（release.json）的完整 URL —— **由 Manifest 声明**，
    /// 不再从 base"上跳一级"去猜（那是 2026-10-05 寻址改造废除的第二套推导）。
    pub fn release_url(&self) -> Result<String, AppError> {
        self.resolver
            .resolve(ResourceRef::Release)?
            .remote_or("软件发布信息（release）")
    }

    /// **预览版**发布信息的完整 URL（`release-preview.json`）。
    ///
    /// 与 `release_url()` 同一条寻址规则、同一个 Resolver —— 不另拼 URL。
    /// ★ 「未声明」返回 `Ok(None)`：预览通道是可选能力，缺它不是错误。
    ///   自动通知**不调这个方法**；只有用户主动点「重新检查」才会走这里。
    pub fn release_preview_url(&self) -> Result<Option<String>, AppError> {
        match self.resolver.resolve(ResourceRef::ReleasePreview) {
            Ok(addr) => Ok(addr.remote().map(str::to_owned)),
            Err(_) => Ok(None),
        }
    }

    /// 按**当前构建平台**选正式版软件发布清单地址（每平台独立清单）。
    ///
    /// - macOS 走 `release`，Windows 走 `releaseWindows`，仍由 Resolver 解析，绝不自己拼文件名。
    /// - 声明缺失时**不回退**到别的平台（防止跨平台错配），而是报「当前平台暂无发布信息」
    ///   （带稳定错误码），不是「已是最新」。
    pub fn stable_release_url_for_host(&self) -> Result<String, AppError> {
        use super::release_info::host_platform;
        let r = match host_platform() {
            "macos" => ResourceRef::Release,
            "windows" => ResourceRef::ReleaseWindows,
            _ => return Err(no_platform_release()),
        };
        self.resolver
            .resolve(r)
            .ok()
            .and_then(|a| a.remote().map(str::to_owned))
            .ok_or_else(no_platform_release)
    }

    /// 按**当前构建平台**选预览版软件发布清单地址。
    /// 缺声明 = `Ok(None)`（预览通道是可选能力，不是错误）。
    pub fn preview_release_url_for_host(&self) -> Result<Option<String>, AppError> {
        use super::release_info::host_platform;
        let r = match host_platform() {
            "macos" => ResourceRef::ReleasePreview,
            "windows" => ResourceRef::ReleaseWindowsPreview,
            _ => return Ok(None),
        };
        Ok(self
            .resolver
            .resolve(r)
            .ok()
            .and_then(|a| a.remote().map(str::to_owned)))
    }
}

/// 「当前平台暂无发布信息」—— 声明缺失时如实报错，带稳定错误码，不冒充「已是最新」。
fn no_platform_release() -> AppError {
    AppError::not_found(messages::text("ui.runtime.updater.492", &[]))
        .with_message_code(messages::code_of("ui.runtime.updater.492").unwrap_or_default())
}

/// 设置文件的落点：迁移前是 `<appDataDir>/run/preset-source.json`（旧档读取器用）。
/// 现在这一格住 `run/app-state.json`（见 [`super::app_state`]）
pub(super) fn source_file(root: &Path) -> PathBuf {
    root.join(SOURCE_FILE)
}

/// **旧档读取器**（迁移的读半边）：文件不存在 → `Ok(None)`（**没配过是合法状态**）；
/// 读得出来但解析不了 / 代次认不出 → `Err(CORRUPTED)`，不把它当"没配"。
///
/// 静默吞配置等于骗人：用户明明选过 Gitee，界面却说"没配"，那是界面在编数据。
pub(super) fn read_source_file(root: &Path) -> Result<Option<PresetSource>, AppError> {
    let bytes = match std::fs::read(source_file(root)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(AppError::io(messages::text("ui.runtime.source.445", &[]))
                .with_detail(e.to_string()))
        }
    };
    // ★ **1 代老档**（2026-10-05 之前只有 `baseUrl`）：它的含义**正好**是"用户手填的
    //   地址" = 新模型里的 `custom`。这不是兼容层、也不猜：那份地址本来就是用户填的。
    if let Some(old) = read_v1(&bytes)? {
        return Ok(Some(old));
    }
    let source: PresetSource = serde_json::from_slice(&bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.runtime.source.446", &[])).with_detail(e.to_string())
    })?;
    if source.source_schema != SOURCE_SCHEMA {
        return Err(AppError::corrupted(messages::text(
            "ui.runtime.source.447",
            &[
                ("v1", &source.source_schema.to_string()),
                ("v2", &SOURCE_SCHEMA.to_string()),
            ],
        )));
    }
    Ok(Some(source))
}

/// 1 代档（`{sourceSchema: 1, baseUrl}`）读成 2 代的自定义源。**不是 1 代 → `None`**。
fn read_v1(bytes: &[u8]) -> Result<Option<PresetSource>, AppError> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Ok(None); // 连 JSON 都不是 → 交给下面的 2 代解析去报错
    };
    if v.get("sourceSchema").and_then(|x| x.as_u64()) != Some(1) {
        return Ok(None);
    }
    let Some(base) = v.get("baseUrl").and_then(|x| x.as_str()) else {
        return Err(AppError::corrupted(messages::text(
            "ui.runtime.source.448",
            &[],
        )));
    };
    Ok(Some(PresetSource {
        source_schema: SOURCE_SCHEMA,
        mode: SourceMode::Custom,
        custom_url: Some(normalize_base_url(base)?),
        // ★ 老档**没探过形状** → `Unset` → 运行时自适应（先目录后 Bootstrap）。
        //   0.0.2 之前用户手填 `source.json` 地址的那些档，就是这样被救回来的。
        custom_shape: CustomShape::Unset,
        // 老档没记过"实际读的那一份" ⇒ 解析时按形状重推（那时只有两种形状，推得回来）
        custom_resolved: None,
        branch: None,
    }))
}

/// **按用户的选择构造一份设置**（纯函数，不落盘 —— 落盘走 [`super::app_state`]）。
///
/// `mode = custom` 时地址**必须给且合法**（空地址在这里就拒：写进去等于制造一个
/// "配了但配成空"的第三种状态，下游要为它单独想一套分支）。
/// 内置两个模式**不许带地址**（带了说明调用方糊涂了 —— 内置地址是构建期注入的）。
pub fn make_source(
    mode: SourceMode,
    raw_custom_url: Option<&str>,
    custom_shape: CustomShape,
) -> Result<PresetSource, AppError> {
    let custom_url = match mode {
        SourceMode::Custom => Some(normalize_base_url(raw_custom_url.unwrap_or_default())?),
        _ => {
            if raw_custom_url
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
            {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.runtime.source.449",
                    &[],
                )));
            }
            None
        }
    };
    Ok(PresetSource {
        source_schema: SOURCE_SCHEMA,
        mode,
        custom_url,
        custom_shape: if mode == SourceMode::Custom {
            custom_shape
        } else {
            CustomShape::Unset
        },
        // "实际读的那一份"由 [`PresetSource::with_resolved`] 在探通之后补上 ——
        // 构造的时候还没有事实，不能编一个（编了就是两套判据）
        custom_resolved: None,
        branch: None,
    })
}

/// `source.json` 的**文件**名（`RELEASE_FILE` 是 `release.json`，两者别混 —— 这个坑
/// 名字上就分不开，所以给它一个自己的常量）。
const SOURCE_FILE_NAME: &str = "source.json";

/// **取字节的注入点**（判据用假的，产品的门只用真的）。
///
/// ★ 为什么有这一层：形状判定（目录还是 `source.json`）本质是"依次试几个 URL，看哪个
///   能取到东西"。把它写成"直接调 `net::get_bytes`"的话，判据就得**开一个本地端口**
///   才能跑 —— 而客户端产品不许开端口（`check:zero-network` 那道闸会报红，2026-10-05
///   真被它抓过一次）。**注入取字节的动作，判据就能在纯内存里跑完整条判定。**
pub type FetchBytes<'a> = &'a dyn Fn(&str, &str) -> Result<Vec<u8>, AppError>;

/// 真的那份取字节（产品路径唯一入口：网络只住 `net`）。
fn real_fetch(url: &str, what: &str) -> Result<Vec<u8>, AppError> {
    crate::runtime::net::get_bytes(
        url,
        &crate::runtime::net::GetPlan::new(what),
        &crate::runtime::net::noop_tick,
    )
}

/// 缺省分支 —— 与工作台 `delivery::DEFAULT_REF` 同一个值（`main`）。
const DEFAULT_REF: &str = "main";

/// 把**人从浏览器地址栏复制来的仓库网页地址**转成 `(raw 交付根, 是不是网页版文件页)`。
///
/// 2026-10-16（作者：「是客户端的那个填自定义的里面呀，我可以自己填哪个就是哪个呀
/// <https://github.com/MuCoreBenC/MKPSupportEase/tree/feat/dark-mode> 比如我粘贴的就是这样的」）。
///
/// | 输入 | 转成 |
/// | --- | --- |
/// | `https://github.com/<o>/<r>` | `https://raw.githubusercontent.com/<o>/<r>/main` |
/// | `https://github.com/<o>/<r>/tree/<ref>` | `https://raw.githubusercontent.com/<o>/<r>/<ref>` |
/// | `https://github.com/<o>/<r>/tree/<ref>/<path…>` | `…/<ref>/<path…>`（人指到哪就带到哪） |
/// | `https://gitee.com/<o>/<r>[/tree/<ref>[/…]]` | `https://gitee.com/<o>/<r>/raw/<ref>[/…]` |
/// | `…/blob/<ref>/<file>`（网页版文件页） | 对应的 raw 文件地址 |
/// | 已经是 raw / 别的 host | `None` —— 调用方原样用（自建源那条路一步都不动） |
///
/// ★ 第二个分量 = "这一页指的是一个**文件**"（blob 页）。文件页不参与按仓库约定
///   找交付目录 —— 他就指着那一份。
/// ★ `tree/` 后面**不能**假设第一段就是 ref：分支名自己可以带斜杠
///   （`feat/dark-mode`），与"ref + 子目录"在 URL 上**长得一模一样**，
///   所以两条解释都要留给候选表（见 [`bootstrap_candidates`]）。
/// ★ 缺省 ref 用 `main`（与工作台 `delivery::DEFAULT_REF`、客户端内置源同一条）。
/// ★ 只认 `github.com` / `gitee.com` 两个 host 的**网页形状**。
fn web_url_to_raw(url: &str) -> Option<(String, bool)> {
    let trimmed = url.trim().trim_end_matches('/');

    let convert = |rest: &str, host: &str| -> Option<(String, bool)> {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() < 2 {
            return None;
        }
        let owner = parts[0];
        let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
        /* 已经是 raw 形状（gitee 的 raw 与网页同域）⇒ 别动它 */
        if parts.get(2) == Some(&"raw") {
            return None;
        }
        /* `after` = ref[/path…]；`is_file` = 网页版文件页（blob） */
        let (after, is_file) = match parts.get(2) {
            Some(&"tree") => match parts.len() {
                4 => (parts[3].to_owned(), false),
                n if n > 4 => (format!("{}/{}", parts[3], parts[4..].join("/")), false),
                _ => (DEFAULT_REF.to_owned(), false),
            },
            Some(&"blob") => {
                /* blob/<ref>/<file…> ⇒ 按人指的那一份转（与工作台同一条） */
                if parts.len() >= 5 {
                    (parts[3..].join("/"), true)
                } else {
                    (DEFAULT_REF.to_owned(), true)
                }
            }
            _ => (DEFAULT_REF.to_owned(), false),
        };
        let base = if host == "gitee.com" {
            format!(
                "https://gitee.com/{owner}/{repo}/raw/{}",
                after.trim_end_matches('/')
            )
        } else {
            format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{}",
                after.trim_end_matches('/')
            )
        };
        Some((base, is_file))
    };

    for host in ["github.com", "gitee.com"] {
        for scheme in ["https://", "http://"] {
            if let Some(rest) = trimmed
                .strip_prefix(scheme)
                .and_then(|r| r.strip_prefix(&format!("{host}/")))
            {
                if let Some(out) = convert(rest, host) {
                    return Some(out);
                }
            }
        }
    }
    None
}

/// 只要 raw 交付根的那一份（不是网页地址就原样：去首尾空白、去尾斜杠）。
fn web_url_to_raw_base(url: &str) -> String {
    web_url_to_raw(url)
        .map(|(base, _)| base)
        .unwrap_or_else(|| url.trim().trim_end_matches('/').to_owned())
}

/// 仓库里交付根的**约定位置**。
///
/// ★ 只有一种输入需要它：用户贴的是**仓库页 / 分支页**（`…/tree/<ref>`）—— 他指到了
///   "哪一支"，没指到"交付目录"。这是客户端**唯一**一处"按约定猜路径"，
///   而且只对 `github.com` / `gitee.com` 的网页地址猜（自建源、raw 地址一律不猜）。
/// ★ 约定值 = 本仓库的实际布局（`preset-data/production/delivery/source.json`），与工作台
///   `delivery.rs` 认得的是同一份交付面。
const REPO_DELIVERY_DIR: &str = "preset-data/production/delivery";

/// 交付目录**本身**的名字。填站点根 / 预设根时，`source.json` 在它下面那一层。
const DELIVERY_DIR_NAME: &str = "delivery";

/// `Repo` 形状要读的那一份 `source.json`（纯计算）。
///
/// ★ **探与读共用它**：探的时候按约定找到路、读的时候按同一份约定再算一遍 ——
///   两处各写一份就是第二套判据，一处改了另一处不知道（2026-10-18 之前就是这样）。
fn repo_bootstrap_url(url: &str) -> String {
    format!(
        "{}/{REPO_DELIVERY_DIR}/{SOURCE_FILE_NAME}",
        web_url_to_raw_base(url)
    )
}

/// **这个地址可能是哪几个文件**（纯函数，判据钉它）：按"最可能先试"排。
///
/// ★ **用户复制来的地址通常已经带着 `source.json`**（他们从浏览器地址栏复制的就是它）
///   —— 那种情况再拼一层 `/source.json` 会拼出 `…/source.json/source.json`，永远不通
///   （2026-10-05 真机：手动指定"云端地址"反而不通，就是这一处）。
/// 所以：**原样先试**，不成再在目录上补文件名。返回值带上"命中它该记哪个形状"。
fn bootstrap_candidates(url: &str) -> Vec<(String, CustomShape)> {
    /* ★ 先认"网页地址"（仓库页 / `tree/<分支>` 页 / blob 页）—— 人手里最常见的就是它 */
    let web = web_url_to_raw(url);
    let from_web = web.is_some();
    let from_file_page = web.as_ref().is_some_and(|(_, is_file)| *is_file);
    let converted = web
        .map(|(base, _)| base)
        .unwrap_or_else(|| url.trim().trim_end_matches('/').to_owned());
    let trimmed = converted.trim().trim_end_matches('/');
    let base = normalize_base_url(trimmed).unwrap_or_else(|_| trimmed.to_owned());
    let mut out: Vec<(String, CustomShape)> = Vec::new();
    // ★ 贴的是仓库 / 分支页：真正那份 `source.json` 在仓库约定的交付目录里。
    // 不试这一条，用户就只能自己摸到 `preset-data/production/delivery/` 那一层 —— 而他要的是
    // "我贴哪一支就读哪一支"（作者 2026-10-18：「支持分支，怎么这个也没做好」）。
    // ★ 他已经指到交付目录本身（`…/preset-data/production/delivery`）或指着某个文件，就不再猜。
    if from_web && !from_file_page && !trimmed.ends_with(REPO_DELIVERY_DIR) {
        out.push((repo_bootstrap_url(url), CustomShape::Repo));
    }
    if trimmed.ends_with(SOURCE_FILE_NAME) {
        out.push((trimmed.to_owned(), CustomShape::Bootstrap));
    }
    /* 交付目录在底下还有一层 `delivery/`：用户填的是**站点根或预设根**时
    （`http://127.0.0.1:8787` 这种），`source.json` 在 `/delivery/` 里。
    先试这一条，再退到"根上就有 source.json"的那种布局。 */
    if !trimmed.ends_with(DELIVERY_DIR_NAME) && !trimmed.ends_with(SOURCE_FILE_NAME) {
        let nested = format!("{base}/{DELIVERY_DIR_NAME}/{SOURCE_FILE_NAME}");
        if !out.iter().any(|(u, _)| *u == nested) {
            out.push((nested, CustomShape::Root));
        }
    }
    let appended = format!("{base}/{SOURCE_FILE_NAME}");
    if !out.iter().any(|(u, _)| *u == appended) {
        out.push((appended, CustomShape::Root));
    }
    out
}

/// 一次探测的结果：填的是**哪种形状** + **真正读到 `source.json` 的那一份**。
///
/// ★ 两样都要存盘（[`PresetSource::custom_shape`] / [`PresetSource::custom_resolved`]）：
///   形状回答"你填的是哪一种"，`bootstrap_url` 回答"实际读的是哪一份"。
///   有了后者，重启之后的解析**不必再推一遍**（推是第二套判据，推错一次就是静默失灵）。
#[derive(Debug)]
pub struct ProbeOutcome {
    pub shape: CustomShape,
    /// 探通的那一份 `source.json` 地址（存盘用；也是重启后解析要读的那一份）
    pub bootstrap_url: String,
}

/// **探一个自定义地址**（真联网：按 [`bootstrap_candidates`] 依次试，命中即停）。
/// **都不通** → 如实报错，并把每一处的失败原因都摆出来（只说"不行"等于让用户猜）。
pub fn probe_custom(url: &str) -> Result<ProbeOutcome, AppError> {
    probe_custom_with(url, &real_fetch)
}

/// [`probe_custom`] 的注入版（判据走它，**不开端口**）。
pub fn probe_custom_with(url: &str, fetch: FetchBytes<'_>) -> Result<ProbeOutcome, AppError> {
    let mut reasons = Vec::new();
    for (candidate, shape) in bootstrap_candidates(url) {
        match parse_source_json_with(fetch, &candidate).and_then(|r| fetch_and_accept(fetch, &r)) {
            Ok(_) => {
                return Ok(ProbeOutcome {
                    shape,
                    bootstrap_url: candidate,
                })
            }
            Err(e) => reasons.push(format!("{candidate}（{e}）")),
        }
    }
    Err(AppError::invalid_argument(messages::text(
        "ui.runtime.source.450",
        &[
            ("SOURCE_FILE_NAME", SOURCE_FILE_NAME),
            ("v1", &reasons.len().to_string()),
            ("v2", &reasons.join("；").to_string()),
        ],
    )))
}

/// 取一次 catalog 并确认它是**一份可用的目录**（解析过了才算）。
fn fetch_and_accept(
    fetch: FetchBytes<'_>,
    resolved: &ResolvedSource,
) -> Result<ResolvedSource, AppError> {
    let catalog_url = resolved.catalog_url()?;
    let bytes = fetch(&catalog_url, CATALOG_FILE)?;
    crate::runtime::Catalog::parse(&bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.runtime.source.451", &[])).with_detail(e.message)
    })?;
    Ok(resolved.clone())
}

/// 构建期注入的默认地址（没注就是 `None`）。界面用它区分"出厂默认值"与"用户改过的"，
/// 免得读一次之后分不清当前地址是自己选的还是出厂的。
///
/// ★ 它跟着 [`DEFAULT_MODE`] 走，不是固定指 GitHub —— 默认源翻成 Gitee 之后，
///   这里必须一起翻，否则界面会拿 GitHub 的地址说"这是出厂默认"。
pub fn builtin_default() -> Option<String> {
    DEFAULT_MODE.builtin_url().map(str::to_owned)
}

/// **当前选的是哪一个**（没写过设置 = 出厂默认 [`DEFAULT_MODE`]）。
pub fn current_mode(root: &Path) -> Result<SourceMode, AppError> {
    Ok(super::app_state::preset_source(root)?.map_or(DEFAULT_MODE, |s| s.mode))
}

/// 当前生效的**入口**：按选中的模式解析（内置两个走构建期注入的 Bootstrap 地址，
/// 自定义走盘上那份地址 + **记下来的形状**），内置地址一个都没注入 → 没配。
///
/// 返回 `None` 的那一路要被界面原样说出来——那是唯一诚实的答案。
/// **开发期的源覆盖**（2026-10-08）：`MKPSE_PRESET_SOURCE_URL` 设了就强制用它。
///
/// 它只服务一件事：**本地云端源测试服务**（`scripts/preset-test-server`）——
/// 开发时把云端源临时指向 `http://127.0.0.1:8787`，客户端逻辑**一套不变**、
/// 也不感知这是测试源（仍走 catalog / manifest / SHA 校验 / 下载管道）。
///
/// ★ **只在 debug 构建里编**：release 里这段代码整个不存在，`check-release-source.mjs`
/// 与「启动零网络」那两条判据都不受影响；地址按 [`CustomShape::Root`] 解析
/// （= 在它下面读 `source.json`），所以给的是**服务根**，不是 `source.json` 的完整地址。
#[cfg(debug_assertions)]
fn debug_source_override() -> Result<Option<SourceEntry>, AppError> {
    let Some(raw) = std::env::var("MKPSE_PRESET_SOURCE_URL").ok() else {
        return Ok(None);
    };
    let url = raw.trim().to_owned();
    if url.is_empty() {
        return Ok(None);
    }
    /* M0 修复：运行时覆盖必须过当前空间身份校验（失败关闭）。
    不符合当前数据空间 owner/repo/branch/path 的 URL 一律 Err，
    不回退 bootstrap 或内置源；错误可诊断。 */
    if let Err(e) = super::data_space::validate_override(&url) {
        return Err(AppError::invalid_argument(format!(
            "MKPSE_PRESET_SOURCE_URL 被拒绝（与当前数据空间身份不符）：{e}"
        )));
    }
    tracing::warn!(url = %url, "开发期源覆盖已启用（MKPSE_PRESET_SOURCE_URL）—— 已通过空间身份校验");
    Ok(Some(SourceEntry::Custom {
        url,
        shape: CustomShape::Root,
        resolved: None,
    }))
}

/// 自定义源也受空间边界约束：以**实际会读的** source.json 地址为准，失败关闭。
/// 用户填的地址可能是仓库页，真正落点记在 `custom_resolved` 里；只校验前者会漏。
fn ensure_custom_in_space(custom_url: &str, resolved: Option<&str>) -> Result<(), AppError> {
    let actual = resolved.unwrap_or(custom_url);
    super::data_space::validate_override(actual).map_err(|e| {
        AppError::invalid_argument(format!(
            "自定义源与当前数据空间 {} 不符：{e}",
            super::data_space::SPACE
        ))
    })
}

/// 把地址里的 ref 换成用户选定的更新分支（镜像 host / 仓库 / 数据空间路径保持原样；
/// 自建目录源没有 ref 概念，原样返回）。
fn apply_branch_override(url: &str, branch: Option<&str>) -> String {
    let Some(branch) = branch.map(str::trim).filter(|s| !s.is_empty()) else {
        return url.to_owned();
    };
    let Some(id) = super::source_identity::parse_identity(url) else {
        return url.to_owned();
    };
    let tail = id
        .git_ref
        .split_once("/preset-data/")
        .map(|(_, rest)| format!("/preset-data/{rest}/source.json"))
        .unwrap_or_else(|| "/preset-data/production/delivery/source.json".to_owned());
    match id.platform.as_str() {
        "github" => format!(
            "https://raw.githubusercontent.com/{}/{branch}{tail}",
            id.repo
        ),
        "gitee" => format!("https://gitee.com/{}/raw/{branch}{tail}", id.repo),
        _ => url.to_owned(),
    }
}

pub fn current_entry(root: &Path) -> Result<Option<SourceEntry>, AppError> {
    /* ★ 开发期覆盖排在最前（debug 构建才有；release 里这一段整个不存在） */
    #[cfg(debug_assertions)]
    if let Some(entry) = debug_source_override()? {
        return Ok(Some(entry));
    }

    let stored = super::app_state::preset_source(root)?;
    entry_for_source(stored.as_ref())
}

/// 按一份选中的源设置算入口（不读盘、不保存）。
fn entry_for_source(stored: Option<&PresetSource>) -> Result<Option<SourceEntry>, AppError> {
    let mode = stored.map_or(DEFAULT_MODE, |s| s.mode);
    let branch = stored.and_then(|s| s.branch.clone());
    if mode == SourceMode::Custom {
        return match stored {
            Some(s) => {
                let Some(url) = s.custom_url.clone() else {
                    // 选了自定义却没地址 = 用户删了输入框里的字。**不静默回落**到默认源：
                    // 那会让界面显示"用 Gitee"、实际连的是别的地方。
                    return Ok(None);
                };
                ensure_custom_in_space(&url, s.custom_resolved.as_deref())?;
                let url = apply_branch_override(&url, branch.as_deref());
                let resolved = s
                    .custom_resolved
                    .as_deref()
                    .map(|r| apply_branch_override(r, branch.as_deref()));
                Ok(Some(SourceEntry::Custom {
                    url,
                    shape: s.custom_shape,
                    resolved,
                }))
            }
            None => Ok(None),
        };
    }
    Ok(mode.builtin_url().map(|url| SourceEntry::Bootstrap {
        url: apply_branch_override(url, branch.as_deref()),
    }))
}

/// **候选源解析**：切换分支 / 换源前，用「还没保存的那份设置」解析地址并探通，
/// 成功后由调用方原子落盘；失败时盘上旧源不动。
pub fn resolve_source_for(root: &Path, source: &PresetSource) -> Result<ResolvedSource, AppError> {
    let entry = entry_for_source(Some(source))?
        .ok_or_else(|| AppError::not_implemented(messages::text("ui.runtime.source.452", &[])))?;
    let resolved = resolve_entry(entry)?.with_mode(source.mode);
    Ok(resolved.with_internal_root(root))
}

/// **当前生效的源身份**（`平台#仓库@分支` 那个结构的原身）。
///
/// 唯一出口：与 [`current_entry`] 走同一套判据（没配过 = 出厂默认，
/// 开发期覆盖排最前），不在别处另读 `preset_source` —— 那会让"真正联网用的源"
/// 与"写进来源记录 / 判定里比对的源"分叉。
///
/// 认不出就是 `None`：内置地址一个都没注入（开发构建）、自定义没填地址 —— 不编。
pub fn current_identity(root: &Path) -> Result<Option<SourceIdentity>, AppError> {
    let Some(entry) = current_entry(root)? else {
        return Ok(None);
    };
    let url = match entry {
        SourceEntry::Bootstrap { url } => url,
        SourceEntry::Custom { url, resolved, .. } => resolved.unwrap_or(url),
    };
    Ok(super::source_identity::parse_identity(&url))
}

/// 列出当前源远端仓库的分支名（设置页「更新分支」下拉用）。
///
/// 内置 Gitee / GitHub 走各自公开 branches API；自建/自定义源没有统一接口，返回空列表。
pub fn list_remote_branches(root: &Path) -> Result<Vec<String>, AppError> {
    let Some(id) = current_identity(root)? else {
        return Ok(Vec::new());
    };
    let url = match id.platform.as_str() {
        "github" => format!(
            "https://api.github.com/repos/{}/branches?per_page=100",
            id.repo
        ),
        "gitee" => format!(
            "https://gitee.com/api/v5/repos/{}/branches?per_page=100",
            id.repo
        ),
        _ => return Ok(Vec::new()),
    };
    let bytes = real_fetch(&url, "branches.json")?;
    parse_branch_names(&bytes)
}

/// 解析 branches API 的 JSON 数组（只取 `name`）。
fn parse_branch_names(bytes: &[u8]) -> Result<Vec<String>, AppError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.runtime.source.458", &[])).with_detail(e.to_string())
    })?;
    let arr = value.as_array().ok_or_else(|| {
        AppError::corrupted(messages::text("ui.runtime.source.458", &[]))
            .with_detail("响应不是 JSON 数组".to_owned())
    })?;
    Ok(arr
        .iter()
        .filter_map(|item| item.get("name").and_then(|n| n.as_str()).map(str::to_owned))
        .collect())
}

/// 把入口解析成"远端在哪"。
///
/// - 自定义（[`SourceEntry::Custom`]）：**探通时记下的那一份优先**
///   （[`PresetSource::custom_resolved`]）—— 它就是"实际读的"，不再按形状重推。
///   老档（没记过）就按 [`bootstrap_candidates`] 的候选表依次试、**记下来的形状先试**
///   —— 候选表是唯一推导源，这里不另算一遍；
/// - 内置（[`SourceEntry::Bootstrap`]）：**读 `source.json`**（一次很小的网络请求），
///   按它声明的寻址规则算 —— 部署位置变了只改它，客户端不用重发。
pub fn resolve_entry(entry: SourceEntry) -> Result<ResolvedSource, AppError> {
    match entry {
        SourceEntry::Custom {
            resolved: Some(bootstrap),
            ..
        } => parse_source_json(&bootstrap),
        SourceEntry::Custom {
            url,
            shape,
            resolved: None,
        } => {
            let mut candidates = bootstrap_candidates(&url);
            if shape != CustomShape::Unset {
                /* 稳定排序：记下来的形状排最前（省一次 404），其余照原顺序兜着 */
                candidates.sort_by_key(|(_, s)| u8::from(*s != shape));
            }
            let mut last = None;
            for (candidate, _) in candidates {
                match parse_source_json(&candidate) {
                    Ok(r) => return Ok(r),
                    Err(e) => last = Some(e),
                }
            }
            Err(last.expect("候选表不为空（至少会补一个文件名）"))
        }
        SourceEntry::Bootstrap { url } => parse_source_json(&url),
    }
}

/// 这台机器上的远端入口 → 装配好的 Resolver；**没配就报错、并且说清去哪儿配**。
pub fn resolve_source(root: &Path) -> Result<ResolvedSource, AppError> {
    let entry = current_entry(root)?
        .ok_or_else(|| AppError::not_implemented(messages::text("ui.runtime.source.452", &[])))?;
    let mode = current_mode(root)?;
    let resolved = resolve_entry(entry)?.with_mode(mode);
    Ok(resolved.with_internal_root(root))
}

/// 当前源（未保存候选）的身份 —— 与 [`current_identity`] 同一套判据，不读盘。
pub fn identity_of_source(source: &PresetSource) -> Option<SourceIdentity> {
    let entry = entry_for_source(Some(source)).ok().flatten()?;
    let url = match entry {
        SourceEntry::Bootstrap { url } => url,
        SourceEntry::Custom { url, resolved, .. } => resolved.unwrap_or(url),
    };
    super::source_identity::parse_identity(&url)
}

/// **探一次当前这个源**：解析入口 + 真去取一次 catalog。
///
/// ★ 它是"换源之前先看一眼"的实现（作者 2026-10-05：用户容易输错地址）：
/// **取不到就整次拒绝**，而不是"先存上再说" —— 错地址留在设置里比"没配"更难查。
/// 自定义源按入口解析（落过盘的读 [`PresetSource::custom_resolved`]，老档按形状重推）
/// 再取它声明的那份 catalog；内置源探的是它自己在 `source.json` 里说的那个 catalog 地址。
pub fn probe_current(root: &Path) -> Result<ResolvedSource, AppError> {
    let entry = current_entry(root)?
        .ok_or_else(|| AppError::invalid_argument(messages::text("ui.runtime.source.453", &[])))?;
    let resolved = resolve_entry(entry)?;
    let catalog_url = resolved.catalog_url()?;
    let bytes = crate::runtime::net::get_bytes(
        &catalog_url,
        &crate::runtime::net::GetPlan::new(CATALOG_FILE),
        &crate::runtime::net::noop_tick,
    )?;
    // 解析一次：能取到但不是合法目录，那也是"这个地址不对"（用户看得懂的话）
    crate::runtime::Catalog::parse(&bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.runtime.source.454", &[])).with_detail(e.message)
    })?;
    Ok(resolved)
}

/// 取一个 Bootstrap（`source.json`）并解析成寻址规则。
/// **内置与自定义的 Bootstrap 形状共用这一处**（少一处就少一处不一致）。
fn parse_source_json(url: &str) -> Result<ResolvedSource, AppError> {
    parse_source_json_with(&real_fetch, url)
}

fn parse_source_json_with(fetch: FetchBytes<'_>, url: &str) -> Result<ResolvedSource, AppError> {
    let bytes = fetch(url, SOURCE_FILE_NAME)?;
    parse_manifest_at(url, &bytes)
}

/// 解析一份已取回的 Manifest 字节。**交付根 = Manifest 自身所在目录** ——
/// 这是唯一无歧义的事实，Manifest 里的相对引用都以它为基准（客户端不猜别的锚）。
pub fn parse_manifest_at(url: &str, bytes: &[u8]) -> Result<ResolvedSource, AppError> {
    let resolver = SourceResolver::from_bootstrap(directory_of(url)?, bytes)?;
    Ok(ResolvedSource {
        resolver,
        /* 直接解析一份 Manifest 时没有"用户选了哪条源"的上下文；调用方要用
        [`ResolvedSource::with_mode`] 补上。默认 Gitee 只是历史口径，不参与地址拼接。 */
        mode: SourceMode::Gitee,
    })
}

/// Bootstrap 地址 → 它声明的交付根（= source.json 所在目录）。
/// 发布闸⑯用它从 `workbench/data-spaces.json` 反推"客户端会认哪个交付根"。
pub fn bootstrap_delivery_url(bootstrap_url: &str) -> Result<String, AppError> {
    directory_of(bootstrap_url)
}

/// `https://host/a/b/source.json` → `https://host/a/b`（交付根锚点的唯一来源）。
/// 只认 http(s)、scheme 后面要有 host；"https://host" 这种没有路径段的形状也拒
/// （它不是一个"文件地址"，回退不出目录）
fn directory_of(url: &str) -> Result<String, AppError> {
    let bad =
        || AppError::invalid_argument(messages::text("ui.runtime.source.455", &[("url", url)]));
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(bad)?;
    if rest.is_empty() || rest.starts_with('/') {
        return Err(bad());
    }
    /* scheme 双斜杠之后的第一个 '/' 才是目录的分界（8 = "https://" 的长度） */
    let idx = url.rfind('/').filter(|&i| i >= 8).ok_or_else(bad)?;
    let dir = url[..idx].trim_end_matches('/');
    if dir.ends_with(':') {
        return Err(bad());
    }
    Ok(dir.to_owned())
}

/// 把人填进来的地址收拾干净：去首尾空白、砍掉末尾多余的斜杠。
///
/// 只认 `http(s)`：这是**出站下载**用的地址。`file://`、UNC 路径这类Scheme
/// 在下载栈里会被理解成别的东西——那既是"下载能读到本机任意文件"的门，
/// 也绕过了「云端是远端」这个前提，趁它还没有第二个用途时关上。
pub fn normalize_base_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.source.456",
            &[],
        )));
    }
    let ok = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    if !ok {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.source.457",
            &[("trimmed", trimmed)],
        )));
    }
    Ok(trimmed.to_owned())
}

impl ResolvedSource {
    /// 补上"用户当前选的是哪条源"。
    fn with_mode(mut self, mode: SourceMode) -> Self {
        self.mode = mode;
        self
    }

    /// 给 Resolver 本地落点根（客户端 = appDataDir）。
    fn with_internal_root(mut self, root: &Path) -> Self {
        self.resolver = self.resolver.with_internal_root(root.to_path_buf());
        self
    }
}

#[cfg(test)]
mod two_source_tests {
    //! **双源 + 自适应形状**的判据（2026-10-05）。
    //!
    //! 重点是最后那条：0.0.2 真机里用户把**云端 `source.json` 地址**填进「手动指定」
    //! 反而不能用（手动那条只认"数据源根"），而内置云端源同一个地址是通的 ——
    //! 那不是用户错，是我们把"一个地址有两种读法"当成了两种东西。

    use super::*;
    use crate::fsx::atomic::atomic_write;
    use crate::runtime::app_state;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// **网页地址 → raw 交付根**（2026-10-16，作者贴的就是 `.../tree/feat/dark-mode`）。
    #[test]
    fn a_web_url_becomes_the_raw_delivery_base() {
        // 仓库页 → 默认 main
        assert_eq!(
            web_url_to_raw_base("https://github.com/MuCoreBenC/MKPSupportEase"),
            "https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/main"
        );
        // ★ 作者贴的那一条：tree/<分支>
        assert_eq!(
            web_url_to_raw_base("https://github.com/MuCoreBenC/MKPSupportEase/tree/feat/dark-mode"),
            "https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/feat/dark-mode"
        );
        // `.git` 后缀去掉
        assert_eq!(
            web_url_to_raw_base("https://github.com/o/r.git"),
            "https://raw.githubusercontent.com/o/r/main"
        );
        // 指到某个子目录也带上
        assert_eq!(
            web_url_to_raw_base(
                "https://github.com/o/r/tree/feat/x/preset-data/production/delivery"
            ),
            "https://raw.githubusercontent.com/o/r/feat/x/preset-data/production/delivery"
        );
        // blob 文件页 → 对应的 raw 文件（与工作台同一条）
        assert_eq!(
            web_url_to_raw_base("https://github.com/o/r/blob/main/preset-data/production/delivery/source.json"),
            "https://raw.githubusercontent.com/o/r/main/preset-data/production/delivery/source.json"
        );
        // Gitee：raw 与网页同域
        assert_eq!(
            web_url_to_raw_base("https://gitee.com/o/r/tree/feat/x"),
            "https://gitee.com/o/r/raw/feat/x"
        );
        assert_eq!(
            web_url_to_raw_base("https://gitee.com/o/r"),
            "https://gitee.com/o/r/raw/main"
        );
        // ★ 已经是 raw / 别的 host ⇒ 原样（自建源不许被改坏）
        let raw = "https://raw.githubusercontent.com/o/r/main/preset-data/production/delivery";
        assert_eq!(web_url_to_raw_base(raw), raw);
        assert_eq!(
            web_url_to_raw_base("https://gitee.com/o/r/raw/main"),
            "https://gitee.com/o/r/raw/main"
        );
        let mine = "https://my.host/delivery";
        assert_eq!(web_url_to_raw_base(mine), mine);
    }

    /// 分支页的候选表：**先按仓库约定**（`preset-data/production/delivery/`），再退仓库根
    /// —— 作者 2026-10-18 贴的就是 `…/tree/feat/dark-mode`，而 `source.json`
    /// 从来不在仓库根。
    #[test]
    fn a_tree_url_tries_the_repo_delivery_dir_first() {
        let c = bootstrap_candidates("https://github.com/o/r/tree/feat/x");
        assert_eq!(
            c.first().map(|(u, s)| (u.as_str(), *s)),
            Some((
                "https://raw.githubusercontent.com/o/r/feat/x/preset-data/production/delivery/source.json",
                CustomShape::Repo
            )),
            "该按 feat/x 先找约定的交付目录：{c:?}"
        );
        assert!(
            c.iter()
                .any(|(u, _)| u == "https://raw.githubusercontent.com/o/r/feat/x/source.json"),
            "仓库根那条仍要兜着：{c:?}"
        );
        // 人指到子目录时**不许**再按约定往下钻（他指到哪就是哪）
        let deep = bootstrap_candidates(
            "https://github.com/o/r/tree/feat/x/preset-data/production/delivery",
        );
        assert!(
            !deep.iter().any(|(_, s)| *s == CustomShape::Repo),
            "指到交付目录本身就不该再猜：{deep:?}"
        );
    }

    /// **只填站点根也能用**（作者 2026-11-20）：`http://127.0.0.1:8787` 该先试
    /// `<根>/delivery/source.json`，别逼用户记住后面那一截。
    /// 已经带了 `/delivery` 或已经指到 `source.json` 时不许再套一层。
    #[test]
    fn a_bare_host_tries_the_delivery_subdir_first() {
        let c = bootstrap_candidates("http://127.0.0.1:8787");
        assert_eq!(
            c.first().map(|(u, _)| u.as_str()),
            Some("http://127.0.0.1:8787/delivery/source.json"),
            "裸地址该先找交付目录：{c:?}"
        );
        assert!(
            c.iter()
                .any(|(u, _)| u == "http://127.0.0.1:8787/source.json"),
            "根上就有 source.json 的布局仍要兜着：{c:?}"
        );

        let with_dir = bootstrap_candidates("http://127.0.0.1:8787/delivery");
        assert!(
            !with_dir
                .iter()
                .any(|(u, _)| u == "http://127.0.0.1:8787/delivery/delivery/source.json"),
            "已经指到交付目录就不该再钻一层：{with_dir:?}"
        );
    }

    /// 1 代老档（只有 `baseUrl`）读成**自定义源** —— 那份地址本来就是用户手填的
    #[test]
    fn the_v1_file_reads_as_a_custom_source() {
        let d = dir();
        atomic_write(
            &source_file(d.path()),
            br#"{"sourceSchema":1,"baseUrl":"https://example.com/preset-data/production/delivery/"}"#,
        )
        .unwrap();

        let s = read_source_file(d.path()).unwrap().expect("老档该读得出来");
        assert_eq!(s.mode, SourceMode::Custom);
        assert_eq!(
            s.custom_url.as_deref(),
            Some("https://example.com/preset-data/production/delivery")
        );
        assert_eq!(
            s.custom_shape,
            CustomShape::Unset,
            "老档没探过形状 → 运行时自适应（这才救得回填了 source.json 地址的那份）"
        );
    }

    /// 选内置源的时候不许带地址（带了说明调用方糊涂了）
    #[test]
    fn a_builtin_mode_refuses_an_address() {
        let e = make_source(
            SourceMode::Github,
            Some("https://x.example/"),
            CustomShape::Unset,
        )
        .unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
    }

    /// 选了自定义却**没地址** → 没有入口。**不许静默回落到内置源** ——
    /// 那会让界面显示"自定义"、实际连着别的地方
    #[test]
    fn a_custom_mode_without_an_address_has_no_entry() {
        let d = dir();
        make_source(SourceMode::Custom, None, CustomShape::Unset).unwrap_err(); // 空地址直接拒
                                                                                // 手工造一份"有 mode、没地址"的档（模拟手改坏的文件）
        atomic_write(
            &source_file(d.path()),
            br#"{"sourceSchema":2,"mode":"custom","customShape":"root"}"#,
        )
        .unwrap();
        assert!(
            current_entry(d.path()).unwrap().is_none(),
            "没有地址就没有入口 —— 界面会据此报错，不静默用默认源"
        );
    }

    /// 模式 id 是契约：认这三个，别的**不猜**
    #[test]
    fn only_three_source_modes_are_recognized() {
        assert_eq!(SourceMode::parse("github"), Some(SourceMode::Github));
        assert_eq!(SourceMode::parse(" gitee "), Some(SourceMode::Gitee));
        assert_eq!(SourceMode::parse("custom"), Some(SourceMode::Custom));
        assert_eq!(SourceMode::parse("gitee2"), None);
        assert_eq!(SourceMode::parse(""), None);
    }

    /// ★ **同一个地址，两种读法都认**（这次真机 bug 的钉子）。
    ///
    /// 服务端把 `source.json`（v2 寻址规则声明）摆在交付目录里。于是：
    /// - 填**目录** → 探成 `Root`（补文件名读）；
    /// - 填 **`source.json` 地址** → 原样读，探成 `Bootstrap`。
    ///
    /// 两条都通 —— 用户填哪一种都能用，这正是"填云端地址反而不通"的修法。
    #[test]
    fn a_custom_url_is_read_as_a_root_or_as_a_source_json() {
        // 假取字节：目录里有 source.json（v2），别的 404。
        // ★ 判据**不开端口**（客户端产品不许开端口，`check:zero-network` 守着那道闸）——
        //   形状判定做成"可注入的取字节"，就能在纯内存里跑完整条判定。
        let fetch = fake_fetch(&["delivery/source.json", "delivery/catalog.json"]);
        let root_url = "https://mirror.example/preset-data/production/delivery";

        let root_probe = probe_custom_with(root_url, &fetch).expect("当目录该通");
        assert_eq!(root_probe.shape, CustomShape::Root);
        assert_eq!(
            root_probe.bootstrap_url,
            format!("{root_url}/source.json"),
            "交付目录形状：读的就是目录下那份"
        );

        // ★ 用户复制来的地址**本身带着 source.json**（0.0.2 真机就是这条路不通的）
        let bootstrap_url = "https://mirror.example/preset-data/production/delivery/source.json";
        let boot_probe = probe_custom_with(bootstrap_url, &fetch).expect("当 source.json 也该通");
        assert_eq!(boot_probe.shape, CustomShape::Bootstrap);
        assert_eq!(boot_probe.bootstrap_url, bootstrap_url, "原样读，不改地址");
    }

    /// ★ **分支页这一条走到底**（2026-10-18）：贴在客户端里的就是 `…/tree/<分支>`。
    ///
    /// 要钉三件事：① 探通的那一份在 `preset-data/production/delivery/` 下面；② 探与读**共用同一份
    /// 约定**（不是两处各算一遍）；③ 落盘带着"实际读的那一份"，重启之后的解析
    /// **不再按形状重推** —— 推不回来就是"设置页看着成、实际读的还是 main"。
    #[test]
    fn a_branch_page_is_probed_and_remembered() {
        let fetch = fake_fetch(&["delivery/source.json", "delivery/catalog.json"]);
        let page = "https://github.com/MuCoreBenC/MKPSupportEase/tree/feat/dark-mode";
        let probed = probe_custom_with(page, &fetch).expect("分支页该通");
        assert_eq!(probed.shape, CustomShape::Repo, "认成仓库 / 分支页");
        assert_eq!(
            probed.bootstrap_url,
            "https://raw.githubusercontent.com/MuCoreBenC/MKPSupportEase/feat/dark-mode/preset-data/production/delivery/source.json"
        );
        assert_eq!(
            repo_bootstrap_url(page),
            probed.bootstrap_url,
            "探与读必须是同一份约定"
        );

        let d = dir();
        let source = make_source(SourceMode::Custom, Some(page), probed.shape)
            .expect("写设置")
            .with_resolved(&probed.bootstrap_url)
            .expect("记下探通的那一份");
        app_state::set_preset_source(d.path(), source).expect("落盘");

        let saved = app_state::preset_source(d.path())
            .expect("读设置")
            .expect("刚写完的");
        assert_eq!(
            saved.custom_url.as_deref(),
            Some(page),
            "用户填的那份原样留着（界面显示 / 跳转都用它）"
        );
        assert_eq!(
            saved.custom_resolved.as_deref(),
            Some(probed.bootstrap_url.as_str()),
            "实际读的那一份也要留着 —— 解析不该再推一遍"
        );
        /* 探与记仍然复用同一份约定；但仓库页按约定落在旧 preset-data/production/delivery，
        M0 空间边界必须拒绝它当自定义源，不能越界读别的空间。 */
        assert!(
            current_entry(d.path()).is_err(),
            "旧交付面的自定义源必须被空间闸拒绝"
        );
    }

    /// 候选都不通 → 拒绝，且**每一处的原因都摆出来**（只说"不行"等于让用户猜）
    #[test]
    fn an_unusable_address_is_refused_with_both_reasons() {
        // 目录里什么都没有：原样与补文件名都要试、都要说清为什么
        let fetch = fake_fetch(&[]);
        // 地址本身带 source.json → 原样那条（补名去重后同一条）
        let e = probe_custom_with(
            "https://empty.example/preset-data/production/delivery/source.json",
            &fetch,
        )
        .unwrap_err();
        let text = format!("{}{}", e.message, e.detail.unwrap_or_default());
        assert!(
            text.contains(SOURCE_FILE_NAME),
            "说了 source.json 那条为什么：{text}"
        );
    }

    /// 判据用的**假取字节**：目录里有哪几个文件就答哪几个，其余一律 404。
    fn fake_fetch(
        files: &'static [&'static str],
    ) -> impl Fn(&str, &str) -> Result<Vec<u8>, AppError> + 'static {
        move |url: &str, what: &str| {
            // ★ 只看**最后两段**（`delivery/source.json` 这样的形状）：
            //   前缀千变万化不该影响判定，但 `…/source.json/source.json` 的最后两段是
            //   `source.json/source.json` —— 它必须 404，否则"补名试"会误判成功。
            let path = url
                .split("://")
                .nth(1)
                .and_then(|rest| rest.find('/').map(|i| &rest[i..]))
                .unwrap_or("");
            let mut tail: Vec<&str> = path.rsplit('/').filter(|s| !s.is_empty()).take(2).collect();
            tail.reverse();
            let tail = tail.join("/");
            let hit = files.iter().any(|f| tail == *f);
            match hit {
                true => Ok(match what {
                    CATALOG_FILE => br#"{"catalogSchema":1,"revision":"r1","files":[]}"#.to_vec(),
                    SOURCE_FILE_NAME => {
                        br#"{"sourceSchema":2,"catalog":"catalog.json","filesRoot":".."}"#.to_vec()
                    }
                    other => panic!("判据不该问 {other}"),
                }),
                false => Err(AppError::io("404").with_detail(url.to_owned())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::atomic::atomic_write;
    use crate::runtime::app_state;

    fn root() -> tempfile::TempDir {
        tempfile::tempdir().expect("临时目录建不出来")
    }

    /// **源身份只有一个出口**：`current_identity` 走 `current_entry`，所以
    /// 「没在设置页选过源」时拿到的是出厂默认那一份，而不是 `None`。
    ///
    /// 空状态那一档只断言"读得出来"：有没有身份取决于这一份构建注入了哪个内置地址
    /// （测试构建可能一个都没注入），两种都合法 —— 不编。
    #[test]
    fn current_entry_accepts_custom_source_in_this_space() {
        let dir = root();
        /* 跟随当前构建数据空间的内置源：测试不假设 space 是 development */
        let Some(url) = crate::runtime::data_space::preset_source()
            .or_else(crate::runtime::data_space::gitee_source)
            .map(str::to_owned)
        else {
            return;
        };
        let source =
            make_source(SourceMode::Custom, Some(&url), CustomShape::Unset).expect("写设置");
        app_state::set_preset_source(dir.path(), source).expect("落盘");
        match current_entry(dir.path()).unwrap().expect("自定义源应生效") {
            SourceEntry::Custom { url: got, .. } => assert_eq!(got, url),
            other => panic!("期望自定义源，实际 {other:?}"),
        }
    }

    #[test]
    fn custom_source_outside_current_space_is_refused() {
        let dir = root();
        let source = make_source(
            SourceMode::Custom,
            Some("https://gitee.com/o/r/raw/main/preset-data/production/delivery/source.json"),
            CustomShape::Unset,
        )
        .expect("写设置");
        app_state::set_preset_source(dir.path(), source).expect("落盘");
        assert!(
            current_entry(dir.path()).is_err(),
            "旧交付面不得当自定义源越界读取"
        );
    }

    #[test]
    fn custom_source_checks_the_resolved_address() {
        let Some(in_space) = crate::runtime::data_space::preset_source()
            .or_else(crate::runtime::data_space::gitee_source)
            .map(str::to_owned)
        else {
            return;
        };
        let outside = "https://gitee.com/o/r/raw/main/preset-data/production/delivery/source.json";
        assert!(ensure_custom_in_space(outside, Some(&in_space)).is_ok());
        assert!(ensure_custom_in_space(&in_space, Some(outside)).is_err());
    }

    /// 存进去再读出来必须还是那份——这条看着弱，但它钉的是"写的那套格式就是读的那套"
    #[test]
    fn roundtrips_the_chosen_source() {
        let dir = root();
        let source = make_source(
            SourceMode::Custom,
            Some("https://cdn.example.com/mkp/"),
            CustomShape::Unset,
        )
        .expect("写设置不该失败");
        let saved = app_state::set_preset_source(dir.path(), source).expect("写设置不该失败");
        let loaded = app_state::preset_source(dir.path()).expect("读设置不该失败");
        assert_eq!(loaded, Some(saved));
        assert_eq!(
            loaded.expect("刚写完的").custom_url.as_deref(),
            Some("https://cdn.example.com/mkp"),
            "末尾多余的斜杠在落盘前就砍掉了"
        );
    }

    /// 没配过 ≠ 坏了：没有就是 `None`，不报错（默认值的分支由 `current_entry` 管）
    #[test]
    fn missing_file_is_not_corrupted() {
        let dir = root();
        assert_eq!(
            app_state::preset_source(dir.path()).expect("没配过不该报错"),
            None
        );
    }

    /// 撤覆盖 = 这一格清空：撤完读就是 `None`（回不回内置默认由 `current_entry` 管）
    #[test]
    fn clearing_removes_the_override() {
        let dir = root();
        let source = make_source(
            SourceMode::Custom,
            Some("https://cdn.example.com/mkp"),
            CustomShape::Unset,
        )
        .expect("写设置");
        app_state::set_preset_source(dir.path(), source).expect("写设置");
        assert!(app_state::preset_source(dir.path())
            .expect("读设置")
            .is_some());

        app_state::clear_preset_source(dir.path()).expect("撤覆盖不该失败");
        assert_eq!(app_state::preset_source(dir.path()).expect("读设置"), None);
    }

    /// 撤一个本来就没有的覆盖 = 幂等（与"撤销使用"同一条规矩：没有不是错）
    #[test]
    fn clearing_when_nothing_was_set_is_fine() {
        let dir = root();
        app_state::clear_preset_source(dir.path()).expect("没有覆盖时撤覆盖也不该失败");
        assert_eq!(app_state::preset_source(dir.path()).expect("读设置"), None);
    }

    /// 坏档不静默：字节坏了要说出来，不能当成"没配"让用户再选一次却依然读不出
    /// （旧档读取器在 AppState 的迁移读半边上，同样守这条）
    #[test]
    fn unreadable_file_is_reported_not_swallowed() {
        let dir = root();
        std::fs::create_dir_all(dir.path().join("run")).unwrap();
        atomic_write(&source_file(dir.path()), "这不是 JSON".as_bytes()).expect("写脏文件");

        let e = app_state::preset_source(dir.path()).unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::Corrupted);
    }

    /// 代次认不出同样是坏档：老版本写的东西不说"看不懂"，就会在下一次读的时候变成谜
    #[test]
    fn future_schema_is_rejected() {
        let dir = root();
        std::fs::create_dir_all(dir.path().join("run")).unwrap();
        atomic_write(
            &source_file(dir.path()),
            r#"{"sourceSchema": 99, "baseUrl": "https://x.example.com"}"#.as_bytes(),
        )
        .expect("写脏文件");

        let e = app_state::preset_source(dir.path()).unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::Corrupted);
    }

    /* ---------- Source Manifest（source.json v2）的解析 ---------- */

    /// 最基本的一份：交付根 = source.json 所在目录，catalog 地址由声明给出
    #[test]
    fn manifest_anchors_everything_at_its_own_directory() {
        let r = parse_manifest_at(
            "https://raw.githubusercontent.com/o/r/main/preset-data/production/delivery/source.json",
            br#"{"sourceSchema":2,"catalog":"catalog.json","filesRoot":".."}"#,
        )
        .expect("好档该解析得动");
        assert_eq!(
            r.catalog_url().expect("该推得出"),
            "https://raw.githubusercontent.com/o/r/main/preset-data/production/delivery/catalog.json"
        );
        // filesRoot ".." = 交付目录的上一层（发布根 presets/）
        assert_eq!(
            r.resolver.delivery_url(),
            "https://raw.githubusercontent.com/o/r/main/preset-data/production/delivery"
        );
    }

    /// release 声明了就从声明来（不再"上跳一级"去猜）
    #[test]
    fn release_url_comes_from_the_manifest_declaration() {
        let r = parse_manifest_at(
            "https://host/a/preset-data/production/delivery/source.json",
            br#"{"sourceSchema":2,"catalog":"catalog.json","release":"release.json","filesRoot":".."}"#,
        )
        .expect("好档该解析得动");
        assert_eq!(
            r.release_url().expect("声明了就该给"),
            "https://host/a/preset-data/production/delivery/release.json"
        );
        assert_eq!(
            r.release_preview_url().expect("可选格不该抛错"),
            None,
            "老档没声明预览通道 ⇒ 没有这个资源，不是故障"
        );
    }

    /// **预览地址同样只从声明来**；两个镜像共用同一份相对声明，换 host 只换 host。
    #[test]
    fn preview_url_comes_from_the_manifest_declaration() {
        let bytes = br#"{"sourceSchema":2,"catalog":"catalog.json","release":"release.json","releasePreview":"release-preview.json","filesRoot":".."}"#;
        for (host, want) in [
            (
                "https://raw.githubusercontent.com/o/r/main",
                "https://raw.githubusercontent.com/o/r/main/preset-data/production/delivery/release-preview.json",
            ),
            (
                "https://gitee.com/o/r/raw/main",
                "https://gitee.com/o/r/raw/main/preset-data/production/delivery/release-preview.json",
            ),
        ] {
            let r = parse_manifest_at(&format!("{host}/preset-data/production/delivery/source.json"), bytes)
                .expect("好档该解析得动");
            assert_eq!(
                r.release_preview_url().expect("该给").as_deref(),
                Some(want)
            );
        }
    }

    /// 代次认不得 / catalog 越过目录 / catalog 写成绝对 URL / 缺 filesRoot / 不是 JSON ——
    /// 一律如实拒，不猜（校验本体住 resolver，这里钉"入口同样拒"）
    #[test]
    fn manifest_bad_shapes_are_refused() {
        let url = "https://host/a/source.json";
        for bad in [
            r#"{"sourceSchema": 99, "catalog": "catalog.json", "filesRoot": ".."}"#,
            r#"{"sourceSchema": 2, "catalog": "", "filesRoot": ".."}"#,
            r#"{"sourceSchema": 2, "catalog": "../outside.json", "filesRoot": ".."}"#,
            r#"{"sourceSchema": 2, "catalog": "https://elsewhere.example.com/catalog.json", "filesRoot": ".."}"#,
            r#"{"sourceSchema": 2, "catalog": "catalog.json"}"#,
            r#"不是 JSON"#,
        ] {
            assert!(
                parse_manifest_at(url, bad.as_bytes()).is_err(),
                "{bad} 该被拒"
            );
        }
    }

    /// 本地文件（工作台校验交付面里那一份）**不需要 URL 也能验内容**：
    /// SourceManifest::parse 是纯解析 —— 这是发布闸 ⑬ 的用法。
    #[test]
    fn manifest_parses_without_any_url() {
        let m = crate::runtime::resolver::SourceManifest::parse(
            br#"{"sourceSchema":2,"catalog":"catalog.json","filesRoot":".."}"#,
        )
        .expect("本地合法档该验得过，不需要 URL");
        assert_eq!(m.catalog, "catalog.json");
        assert_eq!(m.files_root, "..");
    }

    /// 目录回退的边界：host 后面的第一段才是目录；没有路径段 / 没有 host 都拒
    #[test]
    fn directory_fallback_edges() {
        assert_eq!(
            directory_of("https://host/source.json").expect("host 根"),
            "https://host"
        );
        assert_eq!(
            directory_of("https://host/a/b/source.json").expect("两层"),
            "https://host/a/b"
        );
        for bad in [
            "https://host",
            "https://",
            "source.json",
            "file:///a/source.json",
        ] {
            assert!(directory_of(bad).is_err(), "{bad} 该被拒");
        }
    }

    /// 空地址不许写盘：它会制造"配了但等于没配"的第三种状态
    #[test]
    fn empty_base_url_is_refused_before_writing() {
        let e = make_source(SourceMode::Custom, Some("   "), CustomShape::Unset).unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
    }

    /// 只放出站 HTTP：**本地文件 Scheme 走同一个下载栈会造成"下载读到本机任意文件"**
    #[test]
    fn local_paths_are_not_accepted_as_a_source() {
        for raw in [
            "file:///Users/me/presets",
            "/Users/me/presets",
            "\\\\server\\share",
            "ftp://example.com/presets",
        ] {
            let e = normalize_base_url(raw).unwrap_err();
            assert_eq!(
                e.code,
                crate::error::ErrorCode::InvalidArgument,
                "拒绝 {raw}"
            );
        }
    }
}
