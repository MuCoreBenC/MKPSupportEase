//! **用户线**：用户自己的预设文件（`<appDataDir>/user/presets-local/`）。
//!
//! ```text
//! 内部（程序管，住内部根）                       用户线（用户自己要看要拷，住用户根）
//!   <catalog.path>  云端模板的本机落点             presets-local/ 本地预设（可编辑 / 可删）
//!   archive/        换下来的云端旧版本
//!   baseline/<sha>  隐藏基准快照（切片器档的版本账在用）
//! ```
//!
//! 两界**不许混**（总纲 §1③「预设 TOML 的一生」；2026-10-08 资源库改判）：
//!
//! - **云端是模板**：它落在内部区（`<catalog.path>`），列表里只是一行「云端」——
//!   「使用」直接用它，**不产生副本**；云端永远只有当前这一版，没有第二份、没有旧版账；
//! - **本地预设**是用户自己的文件，只有两条路产生：「另存为本地预设」
//!   （[`save_cloud_as_new`]，云端 → 本地）与用户自己放进这一格；**下载不再自动产生副本**；
//! - 用户什么都没改 = 什么都没发生（浏览 / 使用 / 关开不产生文件）。
//!
//! # 用户根在哪（**不碰 `~/Documents`**）
//!
//! 两个根都住 `appDataDir`：内部根是它本身，用户根是它下面的 `<appDataDir>/user/`
//! （理由见 [`crate::fsx::paths`] 的模块头 —— 一碰 Documents，macOS 就要弹「访问你的
//! 文稿文件夹」的授权框，而这个文件本来就不是用户摆进文稿里的）。
//!
//! # 用户那份与云端的关系：**来源记录写在文件里**
//!
//! 它从哪一份云端、哪一版来的（尾部 `[mkp_source]` 表）随文件走，见 [`super::provenance`]。
//! 于是"云端换版了、你这份还是基于旧版"这件事，**换一台电脑也认得出** ——
//! 不需要程序另记一份账（作者 2026-10-02 定的原则：文件本身的信息随文件走）。
//!
//! 2026-11-04：详情页的「来源 / 来源版本」**只读这一份记录**，
//! `run/provenance.json` 只是程序自己的运行索引，不进展示链。
//!
//! # 第九层：文件级的"能不能用"（**不复制 Preset schema**）
//!
//! 用户文件与交付预设文件的可信规则**本来就不同**（作者 2026-10-02 定的口径）：
//!
//! - 云端线要 **SHA**：盘上那份与目录登记逐字节一致才可信（见 [`super::delivery`]）；
//! - 用户线**只看文件级**：路径在 `presets-local/` 里 + 能读 + 是 UTF-8 + **TOML 语法能解析**。
//!   外部修改是**正常事**（他拿 VS Code 改一行不是异常），**不因 SHA 变化报警**。
//!
//! 这里**不判"是不是一份合法 MKP Preset"**（有哪些字段、参数类型对不对）—— 那是 Preset 语义，
//! 属 `mkpse-preset`；默认构建**不编**那个 crate（隔离纪律，那是 workbench feature 的事），
//! 所以这一层**不许**复制一份 schema 来判结构 / 参数。语义那一档留给"应用 / 编辑"这类
//! 真正要解析的入口上的真正 Preset 能力（HANDOFF §3.5 第 9 层）。
//!
//! # 读在上面，写只有三条（都是"写我自己的文件"）
//!
//! 这一层读用户目录（列出 / 认类别 / 读正文 / 读来源记录）；**写用户根只有三个函数**，
//! 对应三件**不同**的事，不许合并成一个"存一下"：
//!
//! ```text
//! save_cloud_as_new 另存：云端模板 → presets-local/<你起的名字>（带来源记录，撞名就拒）
//! commit_draft         另存：云端那份改出来的 → presets-local/<原名>（已修改）.toml（第 5 层）
//! save_back            写回自己：我那份打开再存 → 同一个路径，不产生第二份（第 8 层）
//! ```
//!
//! 三条共用一句话：**云端基线（按 `catalog.path` 落盘的那一份）一概不碰**。
//! 区别只在"落点是谁"与"那三行来源记录从哪来"：下载收尾与另存都是新的一份、来源记录从
//! **来源**算；写回还是同一份、来源记录
//! **沿用文件里原来那一段**（出处没变 —— 见 [`super::source_record::rewrite_keeping_lineage`]）。
//! 于是"改我那份 → 保存"不会产出 `（已修改）2.toml`，也不会把出处改成"基于我自己"。

use postprocess::diag::messages;

use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::fsx::paths::LOCAL_DIR;

use super::catalog::kind::PRESET;
use super::catalog::{Catalog, CatalogFile};
use super::provenance as source_record;
use super::source_identity::SourceIdentity;
use super::source_ledger::OriginKind;
use preset::model::{SourceProvenance, SourceRef};

/// 读来源记录时最多看文件头这么多字节。
///
/// 三行来源记录住在**文件头注释块**里（头几行），所以够用；而用户目录是**用户自己的地盘**，
/// 他可能往里扔一个几百 MB 的文件 —— 为了读三行注释把整份读进内存不是这一层该干的事。
pub const LINEAGE_READ_LIMIT: u64 = 8 * 1024;

/// 用户自己的一份文件。**盘就是底账**（与下载区、归档区同一套规矩）：扫盘得到，不记账本 ——
/// 账本一定会和盘漂移，而这一份的主人就是用户，他随时可能在 Finder 里动它。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFile {
    /// 相对**用户根**的路径（`presets-local/A1-fast.toml`）—— 读正文时把它交回来
    pub path: String,
    /// 文件名。用户自己的文件**没有"交付身份"**：云端没有它，所以没有 SHA、不属于任何版本
    pub file_name: String,
    pub size: u64,
    /// 最后改动时刻（UTC epoch 秒）。`None` = 文件系统没给（不是 0，也不编一个）
    pub modified_unix: Option<u64>,
    /// 认得出是哪一类就给（见 [`kind_of`]）；**认不出是 `None`**，不猜
    pub kind: Option<&'static str>,
    /// 它从哪一份云端、哪一版来的（尾部 `[mkp_source]`）。`None` = 这份没有来源记录
    /// （用户手动拖进来的、或别的程序写出来的）—— **不是错误**
    pub source: Option<SourceProvenance>,
    /// 文件头的 `# machine:` 行（原样，不归一化）。没有就是 `None`
    ///
    /// 副本按字节拷自云端产物，头里本来就带着这两行 —— **它自己就说得出它属于哪台机型
    /// 哪一版**（作者定：文件本身的信息随文件走）。「改归属」改的就是这两行。
    pub machine: Option<String>,
    /// 文件头的 `# variant:` 行（B 类产物写的是版本 id 的小写）。没有就是 `None`
    pub variant: Option<String>,
    /// 第九层的**文件级**状态（见 [`LocalState`]）。`None` = 不是预设候选
    /// （[`kind_of`] 认不出是哪一类），它没有"能不能当预设用"这一档
    pub state: Option<LocalState>,
    /// 用不了时的一句人话原因（可直接显示，比如"TOML 语法不对（第 3 行第 1 列）"）；
    /// 能用 / 不适用时是 `None`
    pub state_detail: Option<String>,
    /// **盘上这份自己的指纹**（整份字节，SHA-256）。
    ///
    /// 与 `source` 里那两格（来源那一版 / 下载那一刻）不是一回事：那两个是**云端原文**的摘要，
    /// 这个是**我手上这份**的 —— 用户下载后改过、另存过，它就与云端那个不同。
    /// 读不出来（不是 UTF-8）⇒ `None`，界面照实不给。
    pub sha256: Option<String>,
    /// 文件头 `# generated_at:` 记的**这份字节被写出来**的时刻（原样字符串）。
    /// 不是发布时刻、不是 mtime；缺失 / 非预设候选 ⇒ `None`，界面写「未知」。
    pub generated_at: Option<String>,
}

/// 这份用户文件**基于的云端版本**现在怎么样了。
///
/// # 三个问题，各问各的（2026-10-28 重写）
///
/// 旧版把"同一个源""内容一样""时间谁在前"三件事揉在一个判定里，最终得出的结论只能
/// 靠 `publishedAt` 与 `# release_time` 比大小 —— 而 `# release_time` 是**配方的写作
/// 日期**（`2026-08-19`），目录的 `publishedAt` 是**发布时刻**（`2026-10-19`）。
/// 两个不是同一件事的数一比，云端就永远"更新"，于是**每一份文件都挂着「有新版」**。
///
/// 现在拆成三个各答其一的问题，谁都不代替谁：
///
/// | 问题 | 用什么回答 | 在哪 |
/// |---|---|---|
/// | ① 是不是同一条发布线 | `catalogId` | 来源记录 `catalog` vs 目录 `catalogId` |
/// | ② 发布有没有往前走 | 正式 Tag（单调） | 来源记录 Tag vs 目录 Tag |
/// | ③ 这一份内容一不一样 | 文件 SHA-256 | 来源记录 `sha256` vs 目录 `files[].sha256` |
///
/// 于是 `publishedAt` 与 `release_time` 退回**只做展示**，不再决定更新方向。
/// 不回答"这份用户文件好不好"（它是用户自己的文件，从来不是"坏文件"）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasedOn {
    /// 用户自己改过机型 / 版本的那份：**永久脱离云端，不再比较**。
    ///
    /// 改回原值也不清除 —— 改过的身份一直在文件尾部 `[mkp_source]` 里。
    /// 不给「更新」，也不再被云端行认领。
    OwnAttribution,
    /// 基于目录里**当前**那一版（同一发布线、同一序号、内容也一样）
    Current,
    /// 基于**同一条线的旧版**：云端那份已经换了。**这份用户文件照常能用、能改** ——
    /// 它只是"从旧版派生"的。唯一给「更新」主按钮的一档
    Outdated,
    /// **云端比本地这份旧**（同一发布线、云端序号更小）。
    ///
    /// 典型来路：从 GitHub 取过副本，现在切到的镜像落后一版。**不给「更新」动作** ——
    /// 那是把用户往回带。
    Newer,
    /// **不是同一条发布线**（或说不清是不是）：换平台、换分支、换目录都会落到这里。
    ///
    /// 这时 SHA 不同只说明"两边内容不一样"，**不说明谁新**：给「下载」而不是
    /// 「更新」，避免诱导用户切源时把本地往旧内容上合并。
    Elsewhere,
    /// **发布前进了，但这一份的字节没变**（别处有更新、这份没有）。
    ///
    /// 与 [`Outdated`](BasedOn::Outdated) 的区别只在动作：**不给按钮**。
    /// 一次发布改了 3 份，剩下 6 份落在这里 —— 不许笼统地说"每份都有新版"。
    Unchanged,
    /// **说不清版本关系**：来源记录缺发布线 / 序号（老副本、老目录），或指的那一份已经
    /// 不在目录里。**不声称有新版、不给更新**，也不替用户补字段（作者定死：
    /// 只有他明确"接受当前版本"才建立新基线）。
    Unverified,
    /// **目录自相矛盾**：同一条线、同一个序号，文件字节却变了。
    ///
    /// 正常永远不该出现（同号 + 同线 = 同一代发布目录）。出现了就是有人手工改过
    /// 发布目录、或者两个不同的目录共用了身份 —— 报异常码，**不进更新流程**。
    Inconsistent,
}

impl BasedOn {
    /// 跨 IPC 的稳定词（与 `LocalState` 同一规矩）。**只有这一处**拼字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            BasedOn::OwnAttribution => "own_attribution",
            BasedOn::Current => "current",
            BasedOn::Outdated => "outdated",
            BasedOn::Newer => "newer",
            BasedOn::Elsewhere => "elsewhere",
            BasedOn::Unchanged => "unchanged",
            BasedOn::Unverified => "unverified",
            BasedOn::Inconsistent => "inconsistent",
        }
    }

    /// 这一档要不要给「更新」主按钮。
    ///
    /// **只有 `Outdated`**。其余一律不给 —— 尤其 `Inconsistent`：那是"数据自相矛盾"，
    /// 让它带按钮等于让用户在一个说不清的状态下覆盖自己的文件。
    pub fn allows_update(self) -> bool {
        matches!(self, BasedOn::Outdated)
    }
}

/// 判据要摆给详情面板看的那几格事实（界面只说事实，不自己重算）。
///
/// 一律 `Option`：不知道就是 `null`，**不编**（"来源记录源未知"与"云端源未知"
/// 是两件事，界面各说各的）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerdictFacts {
    /// 用户改过机型 / 版本 ⇒ 永久脱离，不与云端比较。
    pub own_attribution: bool,
    /// 原始云端归属（首次认领时定格）。当前归属不在这里，读文件头。
    pub source_machine: Option<String>,
    pub source_variant: Option<String>,
    /// 这份本地文件**怎么来的**（下载 / 用户复制 / 内部拷贝 / 导入）。没有记录 ⇒ `None`
    pub source_kind: Option<OriginKind>,
    /// 这份副本**建的时候**哪个源在生效（[`SourceIdentity::key`]）。
    ///
    /// ★ 唯一来源：文件尾部 `[mkp_source]` 记录里的 `platform` + `repo` + `branch`
    /// （2026-11-04 起**只读文件**，不再读 `run/` 的账）。
    pub source_ref: Option<String>,
    /// 来源的配方版本标记（记录里的 `origin.at` 或文件头 `# release_time`）。
    /// **只做展示**：它不是发布顺序。
    pub source_release: Option<String>,
    /// ★ **来源版本时间**：这份对应那个云端版本**实际发布**的时刻。
    ///
    /// 唯一来源 = 记录里履历最后一条的 `at`（接受/下载那一刻由客户端写入）。
    /// 没有记录 ⇒ `None`（界面写「未知」），**不许拿写盘记录 `generated_at` 顶**。
    pub source_version_at: Option<String>,
    /// 来源那一版云端**原文**的 SHA-256（不是本地文件此刻的字节）
    pub source_sha256: Option<String>,
    /// **下载那一刻**云端原文的 SHA-256（记录里的 `origin.sha256`）。
    ///
    /// 与 [`source_sha256`]（履历末条）分开：没更新过时两者相同，更新过才分叉 ——
    /// 界面上「下载」与「这份基于」是两个时间，各自配一个摘要。
    pub download_sha256: Option<String>,
    /// 当前生效的源身份
    pub cloud_source: Option<String>,
    /// 当前云端有效资产 Tag 的发布时刻；没有 Tag 记录就是 `None`
    pub cloud_published_at: Option<String>,
    /// 当前云端这一份的原文摘要（目录里登记的 sha256）—— 「更多」里对照用
    pub cloud_sha256: Option<String>,
    /// 来源认定自己属于哪条发布线。没有记录 ⇒ `None`
    pub source_catalog: Option<String>,
    /// 来源记录的资产版本（如 `0.19.1.8`）—— 界面显示用它
    pub source_release_version: Option<String>,
    /// 当前目录的发布线（`catalog.catalogId`）。老目录 / 随包旧版 ⇒ `None`
    pub cloud_catalog: Option<String>,
    /// `Unverified` 时**为什么**说不清（跨 IPC 的稳定词，界面翻成人话）。
    /// 其余档位一律 `None`。
    pub unverified_reason: Option<&'static str>,
}

/// 一次判定的结果：结论 + 摆事实的那几格
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub based_on: BasedOn,
    pub facts: VerdictFacts,
}

/// 判定要用的**当前事实**（一次装配、整批文件复用；别在每份文件里各读一遍账）
pub struct Judge<'a> {
    pub catalog: &'a Catalog,
    /// 当前生效的源身份（没配置源 ⇒ `None` ⇒ 一律说不清"是不是同一个源"）
    pub cloud: Option<&'a SourceIdentity>,
    /// 当前数据空间。身份判定的分流只在 `judge_against` 内消费，
    /// 空间本身不参与资产身份内容，也不参与兼容规则。
    pub space: &'static str,
}

/// 第九层：这份用户文件**文件级**上能不能被安全使用。
///
/// 三档里只有两档 —— 别在这里加"是不是一份合法 MKP Preset"那一档：语义不在客户端判
/// （见模块头；判据见 [`toml_syntax_reason`] 与 [`read_preset_text`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalState {
    /// 存在 + 路径在用户根里 + 能读 + 是 UTF-8 + TOML 语法能解析
    Ok,
    /// 读不出来：读盘失败 / 不是 UTF-8 / TOML 语法不对 / 指向用户根之外。
    /// 界面上这一档显示"文件无法读取"，**不许应用 / 编辑**（原因在 `state_detail`）
    Unreadable,
}

impl LocalState {
    /// 跨 IPC 的稳定词（serde 到界面就是这两个；前端契约里同名）
    pub fn as_str(self) -> &'static str {
        match self {
            LocalState::Ok => "ok",
            LocalState::Unreadable => "unreadable",
        }
    }
}

/// 读一份文件的来源记录（`[mkp_source]` 在**尾部**，所以要整份读）。
///
/// 读不出来（不是文本、没权限）⇒ `None`：这一层不为此报错 —— 来源是**附加信息**，
/// 缺了不影响这份文件被认成用户的预设。
pub fn source_of_file(path: &Path) -> Option<SourceProvenance> {
    let text = std::fs::read_to_string(path).ok()?;
    source_record::parse(&text)
}

/// 读一份文件的头注释原文（最多 [`LINEAGE_READ_LIMIT`] 字节，UTF-8 读不进就 `None`）。
pub fn head_text(path: &Path) -> Option<String> {
    let bytes = read_head(path, LINEAGE_READ_LIMIT)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// 只读前 `limit` 字节（不把整个文件读进内存）
fn read_head(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(limit).read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// **这份用户文件是从哪一份云端派生的、那一版现在还在不在**。
///
/// 来源记录里存的是 `file`（**`catalog.path`**，形如 `delivery/mkp/presets/A1-standard.toml`；
/// 2026-10-04 前是 `mkp/presets/…`，那种老形状**认不出就是 Unknown**，不回填）
/// 与 `sha256`（那时候云端那一版**全文**的摘要）。拿它跟目录里现在登记的那一份比：
///
/// ```text
/// 没有来源记录 / 目录里没有那份路径      ⇒ Unknown
/// 不是同一个源（账上没有源身份）      ⇒ Elsewhere   ← 只给「下载」，不给「更新」
/// 同一个源 + 摘要一样                ⇒ Current
/// 同一个源 + 摘要不同 + 云端更旧      ⇒ Newer       ← 只显示「云端较旧」，不给任何动作
/// 同一个源 + 摘要不同                ⇒ Outdated    ← 「有新版」，可更新
/// ```
///
/// **判定顺序不许调**（2026-10-27）：先问"是不是同一个源"，再谈内容，最后才谈谁更新。
/// 反过来（先比 SHA）就是那个已经被推翻的行为 —— 从 GitHub 切到旧一版的 Gitee，
/// 每一份派生过的文件都变成「有新版」，把用户往回带。
///
/// 只看来源记录里记的那一份，**不看用户文件自己的字节**：用户改过的东西必然与云端不同，
/// 拿它去比只会得出"永远不一样"这种废话。
pub fn based_on(judge: &Judge<'_>, source: Option<&SourceProvenance>) -> Verdict {
    judge_against(judge, source)
}

/// 判定本体（[`based_on`] 是它唯一的公开出口）。
///
/// `source` = 文件尾部 `[mkp_source]` 记录（**判定与展示都只认它**）。
/// 不再读会被覆盖的 `run/provenance.json`：旧覆盖式来源账不参与判定，
/// 下载客户端 / 版本 / 时间都来自不可变流水与文件尾。
fn judge_against(judge: &Judge<'_>, source: Option<&SourceProvenance>) -> Verdict {
    /* 「来源版本」= 履历最后一条（接受/下载的那一版）；没有履历才退到 origin */
    let version = source.and_then(|p| p.latest_version());
    let origin = source.and_then(|p| p.origin.as_ref());
    let mut facts = VerdictFacts {
        own_attribution: source.is_some_and(|p| p.own_attribution),
        source_machine: source.and_then(|p| p.source_machine.clone()),
        source_variant: source.and_then(|p| p.source_variant.clone()),
        source_kind: origin.and_then(|o| origin_kind_of(o.kind.as_deref())),
        /* 源身份：只认文件里记的那份（换电脑也说得清） */
        source_ref: address_of(origin),
        source_release: version.and_then(|v| v.at.clone()).or_else(|| {
            source
                .and_then(|p| p.origin.as_ref())
                .and_then(|o| o.at.clone())
        }),
        /* ★ 「来源版本时间」只认履历里那一格；没有就是未知（不拿写盘记录顶） */
        source_version_at: version.and_then(|v| v.at.clone()),
        source_sha256: version
            .and_then(|v| v.sha256.clone())
            .or_else(|| origin.and_then(|o| o.sha256.clone())),
        download_sha256: origin.and_then(|o| o.sha256.clone()),
        cloud_source: judge.cloud.map(SourceIdentity::key),
        cloud_published_at: judge.catalog.latest_release_published_at(),
        cloud_sha256: None,
        source_catalog: version
            .and_then(|v| v.catalog.clone())
            .or_else(|| origin.and_then(|o| o.catalog.clone())),
        source_release_version: version.and_then(|v| v.release_version.clone()),
        cloud_catalog: judge.catalog.catalog_id.clone(),
        unverified_reason: None,
    };
    /*
     * 判定出口用宏而不是闭包：`facts.cloudSha256` 要等目录里那份文件找到之后才填，
     * 闭包一旦捕获 `facts` 就不能再改；宏每次展开时 clone 当前的 facts。
     */
    macro_rules! verdict {
        ($b:expr, $r:expr $(,)?) => {
            Verdict {
                based_on: $b,
                facts: VerdictFacts {
                    unverified_reason: $r,
                    ..facts.clone()
                },
            }
        };
    }
    macro_rules! unknown {
        ($r:expr $(,)?) => {
            verdict!(BasedOn::Unverified, Some($r))
        };
    }

    /*
     * ⓪ **用户改过归属 ⇒ 永久脱离**（2026-12-09）：压过下面所有档位，包括
     *    `current` / `newer`。标记在文件里，改回原值也不会清掉。
     */
    if facts.own_attribution {
        return verdict!(BasedOn::OwnAttribution, None);
    }

    /*
     * ★ **判定顺序**（2026-10-28 三问题模型）：
     *
     *   ① 来源记录有没有发布线身份      —— 没有 ⇒ `Unverified`（不知道，不猜）
     *   ② 两条线是不是同一条        —— 不同 ⇒ `Elsewhere`（不给更新）
     *   ③ 序号谁大                  —— 云端小 ⇒ `Newer`；一样 ⇒ 只可能是 `Current` /
     *                                  `Inconsistent`；云端大 ⇒ 看内容
     *   ④ 这一份的字节一不一样      —— 决定 `Outdated` 还是 `Unchanged`
     *
     * 每一步都用**它自己的**那个量回答，不借别处的数凑答案。特别是：
     * `serial` 只回答"发布有没有往前走"，**不回答"这一份要不要更新"** ——
     * 那是第 ④ 步的事（一次发布改了 3 份，另外 6 份就是 `Unchanged`）。
     */
    let Some(source_file) = source
        .and_then(|p| p.latest_version())
        .and_then(|v| v.file.as_deref())
    else {
        return unknown!("no_source_record");
    };
    let known = resolve_cloud_file(
        judge.catalog,
        source_file,
        version.and_then(|v| v.asset_key.as_deref()),
    );
    if known.is_err() {
        return unknown!("ambiguous_catalog_file");
    }
    let file = match known.ok().flatten() {
        Some(f) => f,
        None => {
            /*
             * 历史预设版本强制下载：来源记的是发布索引里的**历史字节路径**，它本来就不在
             * 当前目录的 files 里。只要发布索引里同一条 Tag + SHA + 路径都在，就是**已知旧版**
             * —— 拿它在当前目录里对应的那一份继续比 Tag 和字节，不能被当成"云端已没有这一份"。
             * 反查不到（换源 / 下线 / 改过名 / 摘要对不上）照旧说不清，不许猜。
             */
            let historical = version.and_then(|v| {
                let tag = v.release_tag.as_deref()?;
                let sha = v.sha256.as_deref()?;
                judge.catalog.asset_releases.iter().find(|r| {
                    r.tag == tag && r.sha256 == sha && r.source_path.as_deref() == Some(source_file)
                })?;
                let base = Path::new(source_file).file_name()?.to_str()?;
                let hits: Vec<_> = judge
                    .catalog
                    .files
                    .iter()
                    .filter(|f| f.file_name == base)
                    .collect();
                if hits.len() == 1 {
                    Some(hits[0])
                } else {
                    None
                }
            });
            let Some(f) = historical else {
                return unknown!("not_in_catalog");
            };
            f
        }
    };
    /* 目录里登记的云端原文摘要：给「更多」对照用 */
    facts.cloud_sha256 = file.expected_sha().map(str::to_owned);

    /*
     * ⓪½ **development 空间：开发快照身份**（2026-12-12）。
     *
     * 开发目录不创建正式 `preset-v*` Tag，`assetReleases` 为空是**设计如此**。
     * 身份由文件尾部 `[mkp_source]` 的 `dev-rev-*` + 目录 `developmentRevision` 确认，
     * 缺快照记录 / 摘要不自洽 / 来源空间不符仍拒绝，绝不靠缺 Tag 就猜成正式发布。
     * 空间本身不进身份内容，只决定走哪条判定路径。
     */
    let source_is_dev = version.is_some_and(|v| v.has_dev_rev_baseline());
    let catalog_is_dev = judge
        .catalog
        .development_revision
        .as_deref()
        .is_some_and(|r| {
            super::asset_release::is_full_sha(r.strip_prefix("dev-rev-").unwrap_or(r))
        });
    if source_is_dev || catalog_is_dev || judge.space == "development" {
        let snap = version.filter(|v| v.has_dev_rev_baseline());
        let Some(snap) = snap else {
            /* 记录里没有开发快照身份：这是"缺身份"，不是"没有发布线" */
            return unknown!("no_dev_identity");
        };
        let dev_rev = snap.dev_rev.as_deref().unwrap_or_default();
        let cloud_rev = judge
            .catalog
            .development_revision
            .as_deref()
            .unwrap_or_default();
        /* 身份串与目录快照都必须是完整 SHA；摘要前缀不冒充新架构身份。 */
        if !super::asset_release::is_full_sha(dev_rev.strip_prefix("dev-rev-").unwrap_or(dev_rev))
            || !super::asset_release::is_full_sha(
                cloud_rev.strip_prefix("dev-rev-").unwrap_or(cloud_rev),
            )
        {
            /* 身份串本身不是完整 SHA：说不清是哪一次快照 */
            return unknown!("no_dev_identity");
        }
        /*
         * 同源才比快照：ref / catalogId 不同是"不同分支，不比较"，
         * 不是"没有记录发布线"。
         */
        if let (Some(a), Some(b)) = (
            facts.source_catalog.as_deref(),
            facts.cloud_catalog.as_deref(),
        ) {
            if a != b {
                return verdict!(BasedOn::Elsewhere, None);
            }
        }
        if let (Some(a), Some(b)) = (
            facts.source_ref.as_deref().and_then(address_ref),
            facts.cloud_source.as_deref().and_then(address_ref),
        ) {
            if a != b {
                return verdict!(BasedOn::Elsewhere, None);
            }
        }
        /*
         * 快照前进 = 同一个开发源出了新快照 ⇒ 有新版本。
         * 开发空间只有一个滚动指针，没有历史序列可排先后，所以"不等"就是"变了"。
         */
        if dev_rev != cloud_rev {
            return verdict!(BasedOn::Outdated, None);
        }
        let same_content = match (facts.source_sha256.as_deref(), file.expected_sha()) {
            (Some(a), Some(b)) => a == b,
            _ => return unknown!("no_sha"),
        };
        return verdict!(
            if same_content {
                BasedOn::Current
            } else {
                BasedOn::Outdated
            },
            None,
        );
    }

    /* ① 来源有没有发布线 / Tag：老副本没有，老目录也没有 */
    let Some(source_line) = facts.source_catalog.as_deref() else {
        return unknown!("no_catalog_in_record");
    };
    let Some(cloud_line) = facts.cloud_catalog.as_deref() else {
        return unknown!("catalog_without_identity");
    };
    /* 身份 = 来源记录的 release_tag；缺就说不清，不拿序号/时间顶 */
    let source_tag = version
        .and_then(|v| v.release_tag.as_deref())
        .or_else(|| origin.and_then(|o| o.release_tag.as_deref()));
    /*
     * 只比较**当前资产自己**的 Tag 集合：目录里其他机型 / 版本资产发布了更高版本，
     * 不代表这一份有新版本。来源记录里没有 asset_key 的老文件回落到当前目录文件对应资产。
     */
    let asset_key = version
        .and_then(|v| v.asset_key.clone())
        .or_else(|| origin.and_then(|o| o.asset_key.clone()))
        .unwrap_or_else(|| file.asset_key());
    let asset_kind =
        super::catalog::release_kind(&file.kind).unwrap_or(super::catalog::AssetKind::Mkp);
    let cloud_tags = if asset_kind == super::catalog::AssetKind::Slicer {
        judge
            .catalog
            .slicer_asset_tags_for(file, facts.source_sha256.as_deref())
    } else {
        judge.catalog.asset_tags_for(asset_kind, &asset_key)
    };

    /*
     * ①½ **源身份不同 ⇒ 不比较**（2026-10-28 复审补上的一道）。
     *
     * 发布线（`catalogId`）答的是"同一个产品的哪一支"，它**故意跨镜像共享**
     * （GitHub / Gitee 是同一笔提交的两个远端）。而用户此刻指向的**地址**是另一回事：
     * `平台#仓库@分支`。同一个仓库的 `main` 与 `feat/x` 共用 `catalogId`，但各自的
     * 发布账本是各自的 —— 两边的序号根本不在一条数轴上。
     *
     * 所以先问"这两份东西出自同一个地址吗"：不同就 `Elsewhere`，**连序号都不比**。
     *
     * ★ 2026-10-29 起这条闸是**硬性**的：账上没有源身份（旧下载 / 拷贝丢了母本账）
     * 就不再"退回只按发布线判" —— 两个分支各自数号，序号根本不在一条数轴上，
     * 硬比出来的 `outdated` / `newer` 都是编的。说不清就 `Unverified`。
     */
    let Some(mine) = facts.source_ref.as_deref() else {
        return unknown!("no_source_identity");
    };
    if let Some(theirs) = facts.cloud_source.as_deref() {
        /*
         * ★ 比的是 **ref（分支）**，不是整串地址。
         *
         * 整串地址里那个 host 恰恰是镜像要忽略的东西：GitHub 与 Gitee 是同一笔提交的
         * 两个远端，用户换镜像**不该**被判成"来源不同"（那会让每次换源都掉一批更新提示）。
         * 而同一个仓库的另一个分支是另一回事：内容各自演化、账本各数各的号。
         *
         * 所以口径是「同一条 ref 才可比较」；`NO_REF`（自建源没有分支概念）与缺地址
         * 都是"不知道"，不据此下判断。
         */
        if let (Some(a), Some(b)) = (address_ref(mine), address_ref(theirs)) {
            if a != b {
                return verdict!(BasedOn::Elsewhere, None);
            }
        }
    }

    /* ② 同不同一条线 —— 不同线时 Tag 毫无可比性（两条线各发各的） */
    if source_line != cloud_line {
        return verdict!(BasedOn::Elsewhere, None);
    }

    /*
     * ③/④ **云端为权威（2026-12-20 收口）**：同一条发布线、同一个源下，只比较
     * “来源那一版的云端原文 SHA”与“当前云端文件的 SHA”。
     *
     * - 内容相同 ⇒ `Current`（若云端 Tag 确实前进，则为 `Unchanged`，仅影响文案）；
     * - 内容不同 ⇒ 一律 `Outdated`（允许更新到云端最新）。
     *
     * 不再用来源 Tag 是否在云端集合、同 Tag 异内容、版本号回退、云端历史条目缺失
     * 等历史异常去判 `Newer` / `Inconsistent` 挡住更新 —— 之前云端误标 `.2` 后
     * 本地留下 `.2` 来源，目录修复为 `.3/.4` 就被误判成“云端比本机旧”，根因就是这条。
     */
    let same_content = match (facts.source_sha256.as_deref(), file.expected_sha()) {
        (Some(a), Some(b)) => a == b,
        /*
         * 缺摘要就说不清 —— 尤其**随包 bootstrap 目录不登记期望值**，
         * 那种"比不出来"绝不许当成"过期了"（会凭空报一批假更新）。
         */
        _ => return unknown!("no_sha"),
    };
    if !same_content {
        return verdict!(BasedOn::Outdated, None);
    }

    /* 内容相同：只在来源与云端 Tag 都可读且云端确实前进时，文案区分成 Unchanged */
    let forward = source_tag.is_some_and(|src_tag| {
        if cloud_tags.is_empty() {
            return false;
        }
        let tag_version = |t: &str| super::asset_release::parse_identity(t).map(|id| id.version());
        let src_version = tag_version(src_tag);
        let tail_num = |t: &str| t.rsplit('.').next().and_then(|s| s.parse::<u64>().ok());
        cloud_tags
            .iter()
            .any(|t| match (tag_version(t), src_version.as_deref()) {
                (Some(v), Some(src)) => {
                    if asset_kind == super::catalog::AssetKind::Slicer {
                        super::asset_release::compare_version(
                            super::catalog::AssetKind::Slicer,
                            &v,
                            src,
                        ) == std::cmp::Ordering::Greater
                    } else if super::asset_release::parse_mkp_version(&v).is_some()
                        && super::asset_release::parse_mkp_version(src).is_some()
                    {
                        super::asset_release::compare_version(
                            super::catalog::AssetKind::Mkp,
                            &v,
                            src,
                        ) == std::cmp::Ordering::Greater
                    } else {
                        match (tail_num(t), tail_num(src_tag)) {
                            (Some(a), Some(b)) => a > b,
                            _ => t != src_tag,
                        }
                    }
                }
                _ => match (tail_num(t), tail_num(src_tag)) {
                    (Some(a), Some(b)) => a > b,
                    _ => t != src_tag,
                },
            })
    });
    verdict!(
        if forward {
            BasedOn::Unchanged
        } else {
            BasedOn::Current
        },
        None,
    )
}

/// RFC3339 → 可比较的秒数。**不引时间库**：只认 `YYYY-MM-DDTHH:MM:SS[.fff][Z|±HH:MM]`，
/// 认不出就 `None`（判据退回"不知道"，不拿字符串做字典序比较 —— 时区不同的两份会错）。
///
/// # 它**不再参与**"谁新"的判定（2026-10-28）
///
/// 曾经 `cloud_direction` 拿它比对来源记录的 `# release_time` 与目录的 `publishedAt`
/// —— 那是两个不同性质的数（配方写作日期 vs 发布时刻），比出来的"云端永远更新"
/// 正是这次要根治的误报。现在"谁新"由 正式 Tag 回答（见 [`based_on`]），
/// 时间只做展示。
///
/// 留着它是因为界面仍要按时间排序 / 显示，而把时间字符串直接丢给前端会让排序也失真。
#[allow(dead_code)]
fn moment_of(raw: &str) -> Option<i64> {
    let s = raw.trim();
    /*
     * 来源记录那一行 `# release_time` 写的是 `2026-10-15 09:00:00`（空格），目录里是
     * RFC3339（`T`）。同一件事的两种写法都得认 —— 只有认得出才能回答"云端是不是更旧"。
     */
    let normalized = s.replacen(' ', "T", 1);
    let (date, rest) = normalized.split_once('T')?;
    let mut d = date.split('-');
    let y: i64 = d.next()?.parse().ok()?;
    let mo: i64 = d.next()?.parse().ok()?;
    let da: i64 = d.next()?.parse().ok()?;
    if d.next().is_some() || !(1..=12).contains(&mo) || !(1..=31).contains(&da) {
        return None;
    }

    /* 时区：`Z` / 空 = UTC；`±HH:MM` 按偏移折算 */
    let (clock, offset) = match rest.strip_suffix('Z') {
        Some(clock) => (clock, 0),
        None => match rest.rfind(['+', '-']) {
            Some(at) if at > 0 => {
                let (clock, tz) = rest.split_at(at);
                let sign = if tz.starts_with('-') { -1 } else { 1 };
                let mut parts = tz[1..].split(':');
                let hh: i64 = parts.next()?.parse().ok()?;
                let mm: i64 = parts.next().unwrap_or("0").parse().ok()?;
                if parts.next().is_some() {
                    return None;
                }
                (clock, sign * (hh * 3600 + mm * 60))
            }
            _ => (rest, 0),
        },
    };

    let mut t = clock.split(':');
    let hh: i64 = t.next()?.parse().ok()?;
    let mm: i64 = t.next()?.parse().ok()?;
    let ss: i64 = t.next()?.split('.').next()?.parse().ok()?;
    if t.next().is_some() || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }

    Some(days_from_civil(y, mo, da) * 86_400 + hh * 3600 + mm * 60 + ss - offset)
}

/// 公历日期 → 自 1970-01-01 起的天数（Howard Hinnant 的 `days_from_civil`）。
/// 只服务 [`moment_of`]（展示排序用）—— 与它同进退。
#[allow(dead_code)]
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 来源记录指的那一份云端，现在**对应哪台机型的哪个版本**（界面要说人话用）。
/// 说不清就 `None` —— 不猜。
pub fn source_file_in<'a>(
    catalog: &'a Catalog,
    source: Option<&SourceProvenance>,
) -> Option<&'a super::catalog::CatalogFile> {
    let file = source
        .and_then(|p| p.latest_version())
        .and_then(|v| v.file.as_deref())?;
    catalog
        .files
        .iter()
        .find(|f| f.path == file)
        .or_else(|| catalog.files.iter().find(|f| f.file_name == file))
}

/// 一份用户文件的**归属**：哪台机型 / 哪个版本。
///
/// 文件头 `# machine:` / `# variant:` 两行优先。两行都写了就按写下来的认：
/// 目录里找得到同一对（大小写无关）才换成目录的规范写法（`fast` → `FAST`），
/// 找不到就原样保留 —— 用户自己写的机型 / 版本同样算归属。
/// 只有某一行没写时才回落到**来源记录指向的那份云端**的归属（不猜、也不编）。
///
/// 预设表、首页底账、本地副本寻址共用这一处口径。
pub fn owner_of(catalog: &Catalog, f: &LocalFile) -> (Option<String>, Option<String>) {
    owner_or_source(
        catalog,
        f.source.as_ref(),
        canonical_owner(catalog, f.machine.as_deref(), f.variant.as_deref()),
    )
}

/// 按相对路径读一份用户文件的归属（给「当前生效」那条用，不必扫整个目录）。
pub fn owner_of_path(
    catalog: &Catalog,
    user_root: &std::path::Path,
    rel: &str,
) -> (Option<String>, Option<String>) {
    let path = match crate::fsx::paths::resolve_in(user_root, rel) {
        Ok(p) => p,
        Err(_) => return (None, None),
    };
    let head = head_text(&path);
    let machine = head
        .as_deref()
        .and_then(source_record::parse_machine_from_content);
    let variant = head
        .as_deref()
        .and_then(source_record::parse_variant_from_content);
    let source = source_of_file(&path);
    owner_or_source(
        catalog,
        source.as_ref(),
        canonical_owner(catalog, machine.as_deref(), variant.as_deref()),
    )
}

fn owner_or_source(
    catalog: &Catalog,
    source: Option<&SourceProvenance>,
    own: Option<(String, String)>,
) -> (Option<String>, Option<String>) {
    if let Some((machine, version)) = own {
        return (Some(machine), Some(version));
    }
    let source = source_file_in(catalog, source);
    (
        source.map(|f| f.machine_id.clone()),
        source.map(|f| f.version_id.clone()),
    )
}

/// 头注释里的两行 → 归属。目录里有对应项就取规范写法，没有就照原文。
fn canonical_owner(
    catalog: &Catalog,
    machine: Option<&str>,
    variant: Option<&str>,
) -> Option<(String, String)> {
    let machine = machine?;
    let variant = variant?;
    let hit = catalog.files.iter().find(|c| {
        c.machine_id.eq_ignore_ascii_case(machine) && c.version_id.eq_ignore_ascii_case(variant)
    });
    Some(match hit {
        Some(c) => (c.machine_id.clone(), c.version_id.clone()),
        None => (machine.to_owned(), variant.to_owned()),
    })
}

/// 按扩展名认类别。**只认 `.toml`（MKP 预设）**。
///
/// 切片器那两类（`bbs_profile` / `orca_profile`）都是 `.json` ——
/// 光看扩展名分不出是哪一种，所以**照实认不出**，不替用户猜一个。
/// 认不出的那种在界面上照样列出来（任何类型档下都列），只是不声称它是哪一类。
pub fn kind_of(file_name: &str) -> Option<&'static str> {
    file_name
        .to_ascii_lowercase()
        .ends_with(".toml")
        .then_some("mkp_preset")
}

/// 系统 / Finder 自己写出来的文件：**不进用户预设列表**。
///
/// 只认这四个具体名字，用户自己放的非 toml 文件照旧可见（见 [`kind_of`]）。
pub fn is_system_noise(file_name: &str) -> bool {
    file_name.eq_ignore_ascii_case(".DS_Store")
        || file_name.eq_ignore_ascii_case("Thumbs.db")
        || file_name.eq_ignore_ascii_case("desktop.ini")
        || file_name.starts_with("._")
}

/// 在云端目录里唯一确定一份文件：
/// ① 精确 path 优先；
/// ② 否则按 fileName 找，**必须唯一命中**（多于一个 ⇒ `Err`，不猜）；
/// ③ 再按 `assetKey = machineId/versionId` 在同目录内找，同样必须唯一；
/// ④ 都找不到 ⇒ `Ok(None)`。
/// `resolve_cloud_file` 的唯一失败原因：同名/同键命中多份，无法唯一确定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmbiguousCatalogFile;

pub fn resolve_cloud_file<'a>(
    catalog: &'a Catalog,
    source_file: &str,
    asset_key: Option<&str>,
) -> Result<Option<&'a CatalogFile>, AmbiguousCatalogFile> {
    if let Some(f) = catalog.files.iter().find(|f| f.path == source_file) {
        return Ok(Some(f));
    }
    let by_name: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| f.file_name == source_file)
        .collect();
    if by_name.len() == 1 {
        return Ok(Some(by_name[0]));
    }
    if by_name.len() > 1 {
        return Err(AmbiguousCatalogFile);
    }
    let Some((machine, version)) = asset_key.and_then(|k| k.split_once('/')) else {
        return Ok(None);
    };
    let by_key: Vec<&CatalogFile> = catalog
        .files
        .iter()
        .filter(|f| {
            f.machine_id.eq_ignore_ascii_case(machine) && f.version_id.eq_ignore_ascii_case(version)
        })
        .collect();
    match by_key.len() {
        1 => Ok(Some(by_key[0])),
        0 => Ok(None),
        _ => Err(AmbiguousCatalogFile),
    }
}

/// 从源身份串（`平台#仓库@ref`，见 [`SourceIdentity::key`]）里取出 **ref**。
///
/// 判定"能不能比较"时只看这一段的理由见 [`based_on`] 里 ①½ 那一段：
/// host 是镜像之间的差异（GitHub / Gitee 同一笔提交），ref 才是内容真正分叉的地方。
///
/// `None` = 说不清（[`source_identity::NO_REF`] 的自建源、串里没有 `@`、空串）。
pub fn address_ref(key: &str) -> Option<&str> {
    let (_, git_ref) = key.rsplit_once('@')?;
    let git_ref = git_ref.trim();
    if git_ref.is_empty() || git_ref == crate::runtime::source_identity::NO_REF {
        return None;
    }
    Some(git_ref)
}

/// TOML 语法这一关（**文件级**，不是 Preset schema）：能解析 ⇒ `None`；不能 ⇒ 一句人话原因。
///
/// 用的是客户端本来就在编的 `toml_edit`（`presetdata` 读 `presets/*.toml` 同一条管线）——
/// 只回答"这是不是一段能读的 TOML"，**不回答"是不是一份 MKP 预设"**。
pub fn toml_syntax_reason(text: &str) -> Option<String> {
    let err = text.parse::<toml_edit::DocumentMut>().err()?;
    let at = err.span().and_then(|span| {
        let upto = text.get(..span.start)?;
        let line = upto.matches('\n').count() + 1;
        let col = upto
            .rsplit('\n')
            .next()
            .map_or(1, |l| l.chars().count() + 1);
        Some((line, col))
    });
    Some(match at {
        Some((line, col)) => ::postprocess::diag::messages::text(
            "ui.runtime.local.toml_syntax",
            &[("line", &line.to_string()), ("col", &col.to_string())],
        ),
        None => ::postprocess::diag::messages::text("ui.runtime.local.toml_syntax_plain", &[]),
    })
}

/// 一份认得出的预设候选（`.toml`）的文件级判定：能读 + UTF-8 + TOML 语法。
/// 读不出来给一句人话原因（**读盘都失败**和**语法不对**分开说）。
fn preset_file_state(path: &Path) -> (Option<LocalState>, Option<String>) {
    let Ok(bytes) = std::fs::read(path) else {
        return (
            Some(LocalState::Unreadable),
            Some(::postprocess::diag::messages::text(
                "ui.runtime.local.unreadable",
                &[],
            )),
        );
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return (
            Some(LocalState::Unreadable),
            Some(::postprocess::diag::messages::text(
                "ui.runtime.local.not_utf8",
                &[],
            )),
        );
    };
    match toml_syntax_reason(&text) {
        None => (Some(LocalState::Ok), None),
        Some(reason) => (Some(LocalState::Unreadable), Some(reason)),
    }
}

/// 用户自己的文件有哪些（**按路径升序** —— `read_dir` 的顺序是文件系统说的，不稳定，
/// 界面要一个每次刷新都一样的表）。
///
/// 子目录也扫（用户可能自己分文件夹放）。目录不存在 = 一份都还没有：空表。
pub fn local_files(user_root: &Path) -> Vec<LocalFile> {
    let mut out = Vec::new();
    let mut stack = vec![user_root.join(LOCAL_DIR)];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue; // 目录不存在 / 读不动：当作"这一支没有东西"，不让整条读失败
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_system_noise(&file_name) {
                continue;
            }
            let rel = path
                .strip_prefix(user_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let kind = kind_of(&file_name);
            /*
             * 第九层：先过"路径合法"这道闸（与读正文 / 应用 / 编辑同一道 `resolve_in`）——
             * 符号链接指向用户根外面的，在这里拦下，**一个字节都不读**（来源记录也一样不读）。
             * 只对预设候选暴露状态：别的文件本来就没有"能不能当预设用"这一档。
             */
            let (head, source, state, state_detail, full) =
                match crate::fsx::paths::resolve_in(user_root, &rel) {
                    Err(_) => (
                        None,
                        None,
                        (kind == Some(PRESET)).then_some(LocalState::Unreadable),
                        (kind == Some(PRESET)).then(|| {
                            "它指向 presets-local/ 外面 —— 程序不读用户根外面的东西".to_owned()
                        }),
                        None,
                    ),
                    Ok(real) => {
                        let (state, detail) = if kind == Some(PRESET) {
                            preset_file_state(&real)
                        } else {
                            (None, None)
                        };
                        /* 来源记录在**尾部**，头注释（machine / variant）在前面 ——
                        一次读整份文本，两处各取所需，不许为省一次 IO 抄成两份事实 */
                        let full = std::fs::read_to_string(&real).ok();
                        let source = full.as_deref().and_then(source_record::parse);
                        (head_text(&real), source, state, detail, full)
                    }
                };
            let machine = head
                .as_deref()
                .and_then(source_record::parse_machine_from_content);
            let variant = head
                .as_deref()
                .and_then(source_record::parse_variant_from_content);
            let generated_at = if kind == Some(PRESET) {
                head.as_deref()
                    .and_then(preset::read::parse_generated_at_from_content)
            } else {
                None
            };
            out.push(LocalFile {
                path: rel,
                kind,
                source,
                machine,
                variant,
                generated_at,
                state,
                state_detail,
                file_name,
                size: meta.len(),
                modified_unix: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()),
                /* 整份字节的摘要（`read_to_string` 读到的就是全部字节，不做换行转换） */
                sha256: full.as_deref().map(|t| {
                    use sha2::Digest;
                    super::catalog::hex(&sha2::Sha256::digest(t.as_bytes()))
                }),
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// 用户另存出来的那一份叫什么：`<原名（不含后缀）>（已修改）<后缀>`。
///
/// 例如 `A1-fast.toml` → `A1-fast（已修改）.toml`。用全角括号：这是**给人看的名字**，
/// 用户要在 Finder 里一眼认出"这是我改过的那一份"；半角括号在文件名里太像代码。
///
/// 再存一次**还是这个名字**（覆盖它自己）—— 用户改的就是"我那份"，不该越存越多。
pub fn edited_name(source_file_name: &str) -> String {
    let path = Path::new(source_file_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| source_file_name.to_owned());
    match path.extension() {
        Some(ext) => ::postprocess::diag::messages::text(
            "ui.runtime.local.copy_name_with_ext",
            &[("stem", &stem), ("ext", &ext.to_string_lossy())],
        ),
        None => {
            ::postprocess::diag::messages::text("ui.runtime.local.copy_name", &[("stem", &stem)])
        }
    }
}

/// 另存完成的结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Committed {
    /// 相对**用户根**的路径（`presets-local/A1-fast（已修改）.toml`）
    pub path: String,
    pub file_name: String,
    pub size: u64,
    /// 盖掉了一份同名的用户文件（第二次保存就是这种）
    pub replaced: bool,
}

/// **临时编辑的收尾：把草稿另存成用户自己的文件**（`presets-local/<原名>（已修改）<后缀>`）。
///
/// 这一刀全层的核心不变式就在这个函数里：它**只写用户根**——
/// 云端原件（按 `catalog.path` 落盘的那一份）**一概不碰**（只有云端换版本能替换它）。
/// 再存一次就是**覆盖它自己**：用户改的是"我那份"，不该越存越多。
///
/// 写下去的是**副本的形状**：`text` + 尾部来源记录（[`super::provenance::copy_from_cloud`]）——
/// `file` = 来源那份的 **`catalog.path`**（`delivery/mkp/presets/A1-standard.toml`，
/// 与工作台建副本的"哪一版"同一形状）。于是这份文件拷到哪台电脑上都说得清
/// 自己从哪来、基于哪一版（第七层：「云端换版了、你这份还是基于旧版」就靠它判）。
pub fn commit_draft(
    user_root: &Path,
    source_file_name: &str,
    based_on: &str,
    text: &str,
) -> Result<Committed, AppError> {
    commit_draft_in(user_root, None, source_file_name, based_on, text)
}

/// 同 [`commit_draft`]，但可以落进**当前分支的文件夹**（从云端另存的那一份跟着这一支走）。
pub fn commit_draft_in(
    user_root: &Path,
    subdir: Option<&str>,
    source_file_name: &str,
    based_on: &str,
    text: &str,
) -> Result<Committed, AppError> {
    let file_name = edited_name(source_file_name);
    let rel = match subdir.map(str::trim).filter(|d| !d.is_empty()) {
        Some(dir) => format!("{LOCAL_DIR}/{dir}/{file_name}"),
        None => format!("{LOCAL_DIR}/{file_name}"),
    };
    /* 名字是从目录里的文件名派生的，但仍然过一遍防穿越闸 */
    let target = crate::fsx::paths::resolve_in(user_root, &rel)?;
    let replaced = target.exists();
    let body = source_record::commit_text(text, based_on);
    crate::fsx::atomic::atomic_write(&target, body.as_bytes())?;
    Ok(Committed {
        path: rel,
        file_name,
        size: body.len() as u64,
        replaced,
    })
}

/// **把编辑后的正文写回它自己**（第八层）：**同一个路径、同一份文件，不产生第二份**。
///
/// 与 [`commit_draft`]（另存）只有两处不同：
///
/// - **落点是原来那条路径**，不是派生的新名字 —— 用户改的就是"我那份"，
///   所以不会出现 `（已修改）2.toml` / `（再次修改）.toml` 这种越改越多的名字；
/// - **来源记录原样保留**（出处没变，见
///   [`super::provenance::rewrite_keeping_provenance`]）—— 保存之后它仍然说得清
///   "我从哪一版云端派生"，也不会因为重算摘要变成"基于我自己改过的字节"。
///   这份本来就没有记录（手工拖进来的 / 别的程序写出来的）⇒ 照实不写，**不编一个出处**。
///
/// 编辑期间这份被移走 / 删掉了 ⇒ **拒绝并说清**：不去别处新建一份（那不是用户点的
/// 那个"保存"），也不假装存成了。
pub fn save_back(user_root: &Path, rel: &str, text: &str) -> Result<Committed, AppError> {
    check_local_prefix(rel)?;
    let target = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !target.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.392",
            &[("rel", rel)],
        )));
    }
    /* 来源是**这份文件自己的属性**：先读出来再原样写回（读不出来 = 它本来就没有） */
    let source = source_of_file(&target);
    let body = source_record::rewrite_keeping_provenance(text, source.as_ref());
    crate::fsx::atomic::atomic_write(&target, body.as_bytes())?;
    Ok(Committed {
        path: rel.to_owned(),
        file_name: target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel.to_owned()),
        size: body.len() as u64,
        /* 写的就是原来那一份所在的位置：当然是覆盖 */
        replaced: true,
    })
}

/// **改一份用户预设的归属**（2026-12-16 第二轮）：只把文件头的 `# machine:` /
/// `# variant:` 两行换成新值，**不再写新的永久脱离标记**。
///
/// 自身逻辑身份、`based_on`、`upstream`、`update_binding`、`track` 都不变。
/// 旧文件里已有的 `own_attribution` 标记只读保留（编辑 / 保存不丢），对账时折算为
/// `Detached`；新写入归属不再让文件脱离云端比较。
pub fn set_machine_variant(
    user_root: &Path,
    rel: &str,
    machine_id: &str,
    version_id: &str,
) -> Result<(), AppError> {
    check_local_prefix(rel)?;
    let target = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !target.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.393",
            &[("rel", rel)],
        )));
    }
    let text = read_text(user_root, rel)?;
    let body = source_record::rewrite_machine_variant(&text, machine_id, version_id);
    crate::fsx::atomic::atomic_write(&target, body.as_bytes())
}

/// 读用户自己那份的正文（**只认 `presets-local/`**，见 [`check_local_prefix`]）。
///
/// 不是 UTF-8 就如实报错 —— 用户自己的文件也一样，读不出来就说读不出来，不装成空正文。
pub fn read_text(user_root: &Path, rel: &str) -> Result<String, AppError> {
    check_local_prefix(rel)?;
    let target = crate::fsx::paths::resolve_in(user_root, rel)?;
    let bytes = std::fs::read(&target).map_err(|_| {
        AppError::not_found(messages::text("ui.runtime.local.394", &[("rel", rel)]))
    })?;
    String::from_utf8(bytes)
        .map_err(|_| AppError::corrupted(messages::text("ui.runtime.local.395", &[("rel", rel)])))
}

/// 第九层：读一份用户预设，并过**文件级**检查（能读 + UTF-8 + TOML 语法）。
///
/// 应用 / 编辑两个入口都走它 —— 检查只有一处，不许各写一遍。**它不查 SHA**：
/// 用户那份本来就是允许改的，"还能不能被认成一份能读的 TOML"才是用户线的可信度问题。
/// **它也不判 Preset 结构**（那要真正的 Preset 能力，见模块头）。
pub fn read_preset_text(user_root: &Path, rel: &str) -> Result<String, AppError> {
    let text = read_text(user_root, rel)?;
    if let Some(err) = text.parse::<toml_edit::DocumentMut>().err() {
        let reason = toml_syntax_reason(&text).unwrap_or_else(|| "TOML 语法不对".to_owned());
        return Err(AppError::corrupted(messages::text("ui.runtime.local.396", &[("rel", rel), ("reason", &reason.to_string())]))
        .with_detail(format!(
            "第九层（文件级检查）：能读 + UTF-8 + TOML 语法；不判\"是不是合法 MKP Preset\"（语义）。\
             解析器原文：{err}"
        )));
    }
    Ok(text)
}

/// 把新的正文**原子写回同一份**用户文件（读-改-写的收尾）。
///
/// 与 [`save_back`] 的分工：那个走编辑器那条链（正文由用户改、来源记录沿用回去）；
/// 这个是"正文已经处理好了、只管落盘"的裸写 —— **校准写回**（[`calibration_of`]
/// 是它的读侧）用它，来源记录原样留在 `text` 里。门槛与读侧同一条（前缀 + 防穿越），
/// 文件被移走 / 删掉了照实拒绝，不去别处新建一份。
pub fn write_text(user_root: &Path, rel: &str, text: &str) -> Result<(), AppError> {
    check_local_prefix(rel)?;
    let target = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !target.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.397",
            &[("rel", rel)],
        )));
    }
    crate::fsx::atomic::atomic_write(&target, text.as_bytes())
}

/// 一份预设正文里那四个校准值（三轴偏移 + 涂胶限速）。
///
/// **缺谁就是 `None`** —— 不拿 0 充数（0 是一个合法的偏移值，与"读不出来"是两件事）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Calibration {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub speed: Option<f64>,
}

impl Calibration {
    /// 三轴齐全才算一份能用的偏移基准（缺一个就是"说不清"，与校准页同一条口径）。
    pub fn axes(&self) -> Option<(f64, f64, f64)> {
        Some((self.x?, self.y?, self.z?))
    }
}

/// 从一份预设 TOML 的正文里读校准值（校准页初值 / 云端换版判定都用它）。
///
/// 定位一律从**参数注册表**派生（`param_key` → `(section, toml_key)`，与
/// [`crate::presetdata::patch`] 同一张表、同一条纪律）—— 这一层不硬编码 `offset_x`
/// 这类裸键。TOML 解析不出 / 键不在 / 值不是数 ⇒ 对应的 `None`：照实说不知道，不猜。
/// 整数写法（`offset_z = 4`）照收：预设里三轴本来就允许整数与小数混着写。
pub fn calibration_of(catalog: &Catalog, text: &str) -> Calibration {
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return Calibration::default();
    };
    let number = |param_key: &str| -> Option<f64> {
        let def = catalog.params().iter().find(|p| p.key == param_key)?;
        let item = doc.get(&def.section)?.as_table_like()?.get(&def.toml_key)?;
        item.as_float()
            .or_else(|| item.as_integer().map(|i| i as f64))
    };
    Calibration {
        x: number("toolhead.offset.x"),
        y: number("toolhead.offset.y"),
        z: number("toolhead.offset.z"),
        speed: number("toolhead.speed_limit"),
    }
}

/// 只认 `presets-local/` 里的东西：读正文的入参必须是 [`local_files`] 给的那条路径起头。
///
/// 两道闸（第三道在 [`crate::fsx::paths::resolve_in`] 里，比真实路径挡符号链接）：
/// 1. **前缀**：别越到用户根下别的目录去（`exports/` `reports/` 那些不是这一层的事）；
/// 2. **相对路径的基本形状**（[`crate::fsx::paths::check_relative`]）：绝对路径、`..` 一概拒。
///
/// 两道都放在读文件**之前**：不合形状的路径不该先碰到盘。
pub fn check_local_prefix(rel: &str) -> Result<(), AppError> {
    let prefix = format!("{LOCAL_DIR}/");
    if !rel.starts_with(&prefix) {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.398",
            &[("prefix", &prefix.to_string()), ("rel", rel)],
        )));
    }
    crate::fsx::paths::check_relative(rel)
}

/* ---------- 第十层：用户文件管理（重命名 / 删除）—— 只动名字或删掉，不动字节 ---------- */

/// 一份用户文件的落点与名字（第十层改名 / 第十一层另存为一份新的，两处共用这一个形状）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileIdentity {
    pub path: String,
    pub file_name: String,
    /// **这个名字被程序修过了**（剔了不合规的字符 / 截到字节上限）—— 落盘的就是
    /// `file_name` 这一串，界面据此照实说一句"名字太长，已截断为 X"。
    pub adjusted: bool,
}

/// 文件名的**字节上限**（APFS / NTFS 都是 255；按 UTF-8 算，一个汉字 3 字节）。
///
/// 名字超了**不许报错** —— 报了用户就得自己数字节（作者 2026-10-20：「改名有限制……
/// 不要失败，可以自动截断显示出来被截断了」）。截到上限是唯一有答案的那一档。
pub(crate) const NAME_MAX_BYTES: usize = 255;

/// 掰成「主名 + 后缀」（后缀**含点**，保留用户写的那个大小写）。
///
/// `A1-fast.toml` ⇒ `("A1-fast", ".toml")`；没有点 / 点在开头（`..`）⇒ 整个是主名。
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// **新名字的门槛：能修的就修好，修不了的才拒**（2026-10-20 改判）。
///
/// 原来那些不合规一律拒绝 —— 名字长一点改名就整个失败，而在文件系统上"截到上限"
/// 才是唯一有答案的那一档（作者要的正是这一条）。所以现在分两类：
///
/// - **修好**（并把"修过了"报出去，见返回的 `bool`）：
///   带路径分隔符 / 控制字符 ⇒ **剔掉这些字符**（这一层只改名字，不搬文件夹）；
///   超过 [`NAME_MAX_BYTES`] ⇒ 按**字符边界**截主名，**后缀一个字节都不动**
///   （后缀决定它是哪一类，见 [`kind_of`]）；
/// - **仍然拒绝**（这两档没有可修的东西，修了就是另一个名字 / 另一类文件）：
///   空名字；`.` / `..`；**后缀与原来不一致**（`.toml` 还是 `.toml`）。
pub(crate) fn normalize_new_name(
    old_name: &str,
    new_name: &str,
) -> Result<(String, bool), AppError> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.399",
            &[],
        )));
    }
    let cleaned: String = trimmed
        .chars()
        .filter(|c| !(c.is_control() || *c == '/' || *c == '\\'))
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.400",
            &[],
        )));
    }
    if cleaned == "." || cleaned == ".." {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.401",
            &[],
        )));
    }
    let (_, want_ext) = split_ext(cleaned);
    let (_, old_ext) = split_ext(old_name);
    /* 后缀**大小写无关**地比（用户写了 `.TOML` 也是同一类），但落盘用它自己那一串 */
    if !want_ext.eq_ignore_ascii_case(old_ext) {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.402",
            &[],
        )));
    }
    if cleaned.len() <= NAME_MAX_BYTES {
        return Ok((cleaned.to_owned(), cleaned != trimmed));
    }
    let (stem, ext) = split_ext(cleaned);
    let budget = NAME_MAX_BYTES.saturating_sub(ext.len());
    let mut keep = String::new();
    for ch in stem.chars() {
        if keep.len() + ch.len_utf8() > budget {
            break;
        }
        keep.push(ch);
    }
    /* 截尾可能留个空格（那会被系统当成名字的一部分，看着像没截干净） */
    let keep = keep.trim_end();
    if keep.is_empty() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.403",
            &[],
        )));
    }
    let out = format!("{keep}{ext}");
    Ok((out, true))
}

/// 两个路径是不是同一个文件。只用来放行"大小写只差一档的改名"（见 [`rename_file`]）；
/// 别的平台退化成"不是"—— 那一边这种改名会被当成重名挡下，宁可响。
#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(ma), Ok(mb)) => ma.dev() == mb.dev() && ma.ino() == mb.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_a: &Path, _b: &Path) -> bool {
    false
}

/// `presets-mine/` → `presets-local/`：把**上一代目录**里用户真有的文件搬进新目录。
///
/// 一代目录名换过一次（`presets-mine` → `presets-local`），旧代码只认新前缀 ⇒ 老盘上
/// 那份"我自己的预设"从此在界面里看不见。这一趟把它接回来，规则是**只搬、不动字节**：
///
/// - **只搬文件**（子目录递归，保结构）；空目录就地留着（用户自己删）；
/// - 落点已有同名文件 ⇒ **跳过并记一条 `conflict`**，绝不覆盖（那是用户的两份东西，
///   谁顶谁不是程序能定的）；指针照旧指向新目录里那一份 —— 用户能看到"有两份同名的"；
/// - 任何一步失败（建目录 / 改名）⇒ **源文件原地不动**，记一条 `failed`，其余照搬；
/// - 不建"迁移完成"标记：跑第二遍时旧文件已经不在 ⇒ 自然什么也不做（幂等），
///   判断依据永远是"盘上还有没有"，不引入第二处状态。
///
/// 返回每一条的结果，调用方（[`crate::fsx::paths::user_root`] 那条冷启路径）只用来记日志。
pub fn adopt_legacy_dir(user_root: &Path) -> Vec<LegacyAdoption> {
    let legacy = user_root.join(LEGACY_MINE_DIR);
    if !legacy.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = vec![legacy.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let from = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    stack.push(from);
                    continue;
                }
                Ok(_) => {}
                Err(_) => continue,
            }
            let rel = from
                .strip_prefix(user_root)
                .unwrap_or(&from)
                .to_string_lossy()
                .replace('\\', "/");
            /* 相对路径的第二段起是新目录下的同一位置（保留用户自己分的文件夹） */
            let tail = match rel.strip_prefix(&format!("{LEGACY_MINE_DIR}/")) {
                Some(tail) => tail,
                None => continue,
            };
            let to = user_root.join(LOCAL_DIR).join(Path::new(tail));
            let file_name = from
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if to.exists() {
                out.push(LegacyAdoption {
                    file_name,
                    path: rel,
                    outcome: LegacyOutcome::Conflict,
                });
                continue;
            }
            let moved = to
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::rename(&from, &to));
            match moved {
                Ok(()) => out.push(LegacyAdoption {
                    file_name,
                    path: format!("{LOCAL_DIR}/{tail}"),
                    outcome: LegacyOutcome::Moved,
                }),
                Err(e) => out.push(LegacyAdoption {
                    file_name,
                    path: rel,
                    outcome: LegacyOutcome::Failed(e.to_string()),
                }),
            }
        }
    }
    out
}

/// 旧一代本地预设目录的名字。**只有迁移读它**（业务代码一律走 [`LOCAL_DIR`]）。
const LEGACY_MINE_DIR: &str = "presets-mine";

/// 一条旧目录文件的处置结果（只用来记日志，不进任何状态）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyAdoption {
    pub file_name: String,
    /// 旧路径（搬成功时给的是新路径）
    pub path: String,
    pub outcome: LegacyOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyOutcome {
    /// 搬过去了（源已经不在）
    Moved,
    /// 新目录里已经有同名的 —— 没动它，也没动源
    Conflict,
    /// 没搬成，源原地不动
    Failed(String),
}

/// **重命名**一份用户文件（第十层）：只改名字，**字节一个不动** —— 内容、那三行来源记录、
/// TOML 都不重写（判据逐字节盯着）。改完还是同一份 Preset、还是同一类。
///
/// ★ 名字**先被修好**（[`normalize_new_name`]：剔不合规字符、超长截到上限），
/// 落盘的就是回执里那一串 —— 于是"名字太长"不会让改名整个失败（作者 2026-10-20）。
/// 回执里的 `adjusted` 就是"修过了没有"，界面照实说一句。
///
/// 使用中指针与草稿的跟改名不在这里做（那是 [`super::state`] 那两条 repoint 的事）——
/// 这一层只碰用户根里的文件。
/// **只算不动盘**：校验 + 算出改名后的路径（2026-10-31）。
///
/// 多文件事务必须在动手**之前**就知道会动哪几份（改名 = 用户文件 + 镜像 + 指针 + 来路账），
/// 而新路径要过一遍 `normalize_new_name` 才定得下来。所以把"算"与"做"拆开。
pub fn plan_rename(user_root: &Path, rel: &str, new_name: &str) -> Result<FileIdentity, AppError> {
    check_local_prefix(rel)?;
    let old = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !old.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.404",
            &[("rel", rel)],
        )));
    }
    let old_name = rel.rsplit('/').next().unwrap_or(rel);
    let (new_name, adjusted) = normalize_new_name(old_name, new_name)?;
    /* 只换名字，不换目录：`presets-local/本地/x.toml` 改完还在 `本地/` 里 */
    let dir = rel.strip_suffix(old_name).unwrap_or("presets-local/");
    let new_rel = format!("{dir}{new_name}");
    check_local_prefix(&new_rel)?;
    if new_rel == rel {
        return Ok(FileIdentity {
            path: new_rel,
            file_name: new_name,
            adjusted,
        });
    }
    let new_path = crate::fsx::paths::resolve_in(user_root, &new_rel)?;
    /*
     * 不覆盖：落点已经有东西就拒绝。**同一个文件**除外 —— 大小写只差一档的改名
     * 在大小写不敏感的文件系统（macOS 默认）上"落点已存在"指的正是它自己。
     */
    if new_path.exists() && !same_file(&old, &new_path) {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.405",
            &[("new_name", &new_name.to_string())],
        )));
    }
    Ok(FileIdentity {
        path: new_rel,
        file_name: new_name,
        adjusted,
    })
}

/// 改名 = [`plan_rename`] + [`apply_rename`] 的薄壳（单文件调用方的老入口）。
///
/// **多文件联动别用这个**（改名会同时动镜像 / 指针 / 来路账）：那一路要用
/// `utxn::atomically` 把两份都声明进去，见 `ipc::local::rename_local_preset`。
pub fn rename_file(user_root: &Path, rel: &str, new_name: &str) -> Result<FileIdentity, AppError> {
    let planned = plan_rename(user_root, rel, new_name)?;
    apply_rename(user_root, rel, &planned.path)?;
    Ok(planned)
}

/// 真正把文件挪过去（`plan_rename` 之后的第二步）。
pub fn apply_rename(user_root: &Path, from_rel: &str, to_rel: &str) -> Result<(), AppError> {
    if from_rel == to_rel {
        return Ok(());
    }
    let from = crate::fsx::paths::resolve_in(user_root, from_rel)?;
    let to = crate::fsx::paths::resolve_in(user_root, to_rel)?;
    std::fs::rename(&from, &to).map_err(|e| {
        AppError::io(messages::text("ui.runtime.local.406", &[("rel", from_rel)]))
            .with_detail(e.to_string())
    })
}

/// **另存为一份新的**（第十一层）：把 `rel` 那一份**按字节**复制成同一格里另一份新的用户文件。
///
/// 与第八层"云端 → 本地文件"那条另存分开（那条改的是内容、要重写来源记录）—— 这一层是
/// **本地文件 → 本地文件**，而且**不做任何"智能"**：
///
/// - **字节复制**：内容与那三行 `# based_on*` 来源记录**原样带过去**，不重算
///   （来源已经是用户文件，重算会把"从哪一版云端派生"说错）；原文件一个字节不动；
/// - 新名字过[同一套门槛](normalize_new_name)（能修的修好、后缀保持原样）；
///   落点已有东西就**拒绝**（不覆盖、也**不自动改名** —— 名字由用户自己换）；
/// - **一个状态都不碰**：不改使用中指针、不迁移草稿、不建草稿、不进 archive ——
///   新文件从诞生起就是独立的一份（之后能独立编辑 / 改名 / 删除 / 应用）。
///
/// 它不读内容、不查状态（"纯文件操作"，与改名 / 删除同族）：连读不出来的那份也能复制，
/// 复制出来还是读不出来的（状态照实）。
pub fn copy_as_new(user_root: &Path, rel: &str, new_name: &str) -> Result<FileIdentity, AppError> {
    check_local_prefix(rel)?;
    let old = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !old.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.407",
            &[("rel", rel)],
        )));
    }
    let old_name = rel.rsplit('/').next().unwrap_or(rel);
    let (new_name, adjusted) = normalize_new_name(old_name, new_name)?;
    /* 只换名字，不换目录：新的一份落在原来那一格（与改名同一条规矩） */
    let dir = rel.strip_suffix(old_name).unwrap_or("presets-local/");
    let new_rel = format!("{dir}{new_name}");
    check_local_prefix(&new_rel)?;
    if new_rel == rel {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.408",
            &[],
        )));
    }
    let new_path = crate::fsx::paths::resolve_in(user_root, &new_rel)?;
    if new_path.exists() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.409",
            &[("new_name", &new_name.to_string())],
        )));
    }
    let bytes = std::fs::read(&old).map_err(|e| {
        AppError::io(messages::text("ui.runtime.local.410", &[("rel", rel)]))
            .with_detail(e.to_string())
    })?;
    /* 写盘走全仓唯一那个出口（`clippy.toml` 禁 `std::fs::write`） */
    crate::fsx::atomic::atomic_write(&new_path, &bytes)?;
    Ok(FileIdentity {
        path: new_rel,
        file_name: new_name,
        adjusted,
    })
}

/// **把交付预设原件落成我的一份**（交付预设 → 我的；2026-10-08 定，2026-10-09 改判用途）。
///
/// 用户世界里**只有一份**：云端原件只是内部数据（隐藏 baseline 的来源），
/// 他要改的、要用的永远是 `presets-local/` 里那一份。所以这条路现在被
/// [`crate::ipc::catalog::fetch_cloud_preset`] 直接用 —— 云端表「下载 / 更新」
/// 取回云端时落一份工作副本（已经在了就一个字节都不碰）。
///
/// - **名字**：传什么写什么，只过"是不是一个像样的名字"那道门槛
///   （[`normalize_new_name`]：能修的修好、后缀保持原样）；**撞名就拒** ——
///   不覆盖、也不自动改名（调用方先看盘上有没有，有就一个字节都不碰）；
/// - 写下去的是**副本的形状**：云端原文 + 尾部来源记录
///   （[`super::provenance::copy_from_cloud`]，`file` 指向来源交付文件的 `catalog.path`，
///   `sha256` 就是这一版云端的唯一身份 —— 逐参数云端更新那一套
///   就是拿它当"我上次处理到哪一版"的起点）；
/// - **一个状态都不碰**：不改使用中指针、不建草稿、不进 archive。
///
/// `file` 必须是一份 MKP 预设，`cloud_text` 的字节可信由调用方
/// （[`super::delivery::cloud_text`] 的 SHA 闸）保证。
///
/// # 「下载」写什么、不写什么（2026-10-28 定死的一条边界）
///
/// 写：`file`（哪一份）+ `sha256`（那一刻的字节）+ 目录有身份时的 `catalog` / `serial`。
///
/// **不写**：任何"我已经接受了第 N 号发布"的意思。下载 ≠ 接受版本 ——
/// 用户只是把云端那份取下来看一眼，之后还得自己决定要不要「更新」。
/// 所以判定里"对齐到哪一号"只看记录里的那两格，而这两格**取的是目录当刻的值**：
/// 若下载后云端又发了一版，那份副本相对新目录就还是 `Outdated`，
/// 不会因为"我是从云端下的"就谎称自己是最新的。
pub fn save_cloud_as_new(
    user_root: &Path,
    file: &CatalogFile,
    cloud_text: &str,
    new_name: &str,
    identity: Option<&SourceIdentity>,
    line: Option<&CatalogLine>,
    release: Option<&crate::runtime::catalog::AssetRelease>,
) -> Result<FileIdentity, AppError> {
    save_cloud_as_new_in(
        user_root, None, file, cloud_text, new_name, identity, line, release,
    )
}

/// 事务引擎用：生成"云端原文 + 尾部 [mkp_source]"的完整字节，**不写盘**。
/// 与 save_cloud_as_new_in 共用同一套来源字段，避免两处渲染漂移。
pub fn render_cloud_as_new(
    cloud_text: &str,
    identity: Option<&SourceIdentity>,
    line: Option<&CatalogLine>,
    release: Option<&crate::runtime::catalog::AssetRelease>,
    file: &CatalogFile,
    download: Option<preset::model::DownloadStamp>,
) -> String {
    let catalog = Catalog::default();
    let ctx = super::release_context::ReleaseContext::resolve(
        &catalog, line, release, file, identity, download, cloud_text,
    );
    ctx.render(cloud_text, &file.path)
}

/// 与 [`render_cloud_as_new`] 同一实现，额外给出目录用于校验发布上下文。
pub fn render_cloud_with_context(
    catalog: &Catalog,
    cloud_text: &str,
    identity: Option<&SourceIdentity>,
    line: Option<&CatalogLine>,
    release: Option<&crate::runtime::catalog::AssetRelease>,
    file: &CatalogFile,
    download: Option<preset::model::DownloadStamp>,
) -> (super::release_context::ReleaseContext, String) {
    let ctx = super::release_context::ReleaseContext::resolve(
        catalog, line, release, file, identity, download, cloud_text,
    );
    let body = ctx.render(cloud_text, &file.path);
    (ctx, body)
}

/// 把旧摘要身份的本地副本重绑到当前开发快照。
///
/// 只在三件事同时成立时追加一条新履历：目录 `developmentRevision` 是完整 SHA；
/// 本地正文 SHA 与当前云端那一份一致；来源记录是 development 身份但仍是旧摘要。
/// 旧条目一个字不改，正文一个字节不改；用户改过归属则拒绝。
pub fn rebind_dev_snapshot_text(
    text: &str,
    catalog_dev_rev: Option<&str>,
    expected_sha: Option<&str>,
) -> Option<String> {
    let dev_rev = catalog_dev_rev?;
    let sha = dev_rev
        .strip_prefix(super::asset_release::DEV_REV_PREFIX)
        .filter(|s| super::asset_release::is_full_sha(s))?;
    let expected = expected_sha?;
    let parsed = source_record::parse(text);
    let prov = parsed.as_ref()?;
    if prov.own_attribution {
        return None;
    }
    let version = prov.latest_version()?;
    let old_rev = version.dev_rev.as_deref()?;
    if !old_rev.starts_with(super::asset_release::DEV_REV_PREFIX)
        || super::asset_release::is_full_sha(
            old_rev.trim_start_matches(super::asset_release::DEV_REV_PREFIX),
        )
    {
        return None;
    }
    /* 正文（剥掉来源记录后）的 SHA 必须与当前云端文件一致，避免把任意用户文件冒充快照。 */
    let body = super::provenance::strip_for_compare(text);
    if source_record::sha256_hex(&body) != expected {
        return None;
    }
    let rebound = SourceRef {
        file: version.file.clone(),
        platform: version.platform.clone(),
        repo: version.repo.clone(),
        branch: version.branch.clone(),
        at: None,
        generated_at: version.generated_at.clone(),
        sha256: Some(expected.to_owned()),
        catalog: version.catalog.clone(),
        identity_kind: Some("mkp-dev".to_owned()),
        dev_rev: Some(dev_rev.to_owned()),
        snapshot_sha: Some(sha.to_owned()),
        ..SourceRef::default()
    };
    Some(super::provenance::record_version(text, rebound))
}

/// 同 [`save_cloud_as_new`]，但可以落到**分支文件夹**里（`presets-local/<subdir>/`）。
///
/// 分支隔离靠目录：不同分支的同名文件各占一格，谁也不会把对方顶成"已经有一份"。
/// `None` = 这个源没有分支概念（或这是导入的无来源文件），仍落平铺。
#[allow(clippy::too_many_arguments)]
pub fn save_cloud_as_new_in(
    user_root: &Path,
    subdir: Option<&str>,
    file: &CatalogFile,
    cloud_text: &str,
    new_name: &str,
    identity: Option<&SourceIdentity>,
    line: Option<&CatalogLine>,
    release: Option<&crate::runtime::catalog::AssetRelease>,
) -> Result<FileIdentity, AppError> {
    if file.kind != PRESET {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.411",
            &[("v1", &file.file_name.to_string())],
        )));
    }
    /* 这一路的名字一般是调用方照云端原名起的，与改名 / 复制同一套门槛（能修的修好） */
    let (name, adjusted) = normalize_new_name(&file.file_name, new_name)?;
    let rel = match subdir.map(str::trim).filter(|d| !d.is_empty()) {
        Some(dir) => format!("{LOCAL_DIR}/{dir}/{name}"),
        None => format!("{LOCAL_DIR}/{name}"),
    };
    let target = crate::fsx::paths::resolve_in(user_root, &rel)?;
    if target.exists() {
        return Err(AppError::invalid_argument(messages::text(
            "ui.runtime.local.412",
            &[("name", &name.to_string())],
        )));
    }
    /* 另存一份不是下载事务：尾部不写客户端身份，留给真正走流水的那条路。 */
    let body = render_cloud_as_new(cloud_text, identity, line, release, file, None);
    crate::fsx::atomic::atomic_write(&target, body.as_bytes())?;
    Ok(FileIdentity {
        path: rel,
        file_name: name,
        adjusted,
    })
}

/// 把来源记录里的「平台 + 仓库 + 分支」拼回 `平台#仓库@分支`（与 [`SourceIdentity::key`] 同形），
/// 供"能不能比较"那道闸复用同一把尺子。缺任一段 ⇒ `None`（不猜）。
fn address_of(r: Option<&SourceRef>) -> Option<String> {
    let r = r?;
    let platform = r.platform.as_deref()?.trim();
    let repo = r.repo.as_deref()?.trim();
    let git_ref = r
        .branch
        .as_deref()
        .unwrap_or(super::source_identity::NO_REF);
    if platform.is_empty() || repo.is_empty() {
        return None;
    }
    Some(format!("{platform}#{repo}@{git_ref}"))
}

/// 记录里的 `kind` 串 → [`OriginKind`]。认不出 ⇒ `None`（不猜一个默认档）。
fn origin_kind_of(raw: Option<&str>) -> Option<OriginKind> {
    Some(match raw? {
        "download" => OriginKind::Download,
        /* 用户手动「复制」与内部自动「拷贝」在来路上都是派生，界面文案分开，
        枚举不拆：既有前端契约按 download / copy / import / unknown 四档展示 */
        "copy" | "duplicate" => OriginKind::Copy,
        "import" => OriginKind::Import,
        "builtin" => OriginKind::Download,
        _ => return None,
    })
}

/// **一份目录自报的发布身份**（`catalogId` + 正式 Tag + 发布时刻），
/// 下载时抄进来源记录。
///
/// 单独一个结构是为了让"目录有没有身份"这件事在类型上就看得见：老目录 / 随包旧版
/// 传 `None`，于是记录里那两格**根本不写** —— 而不是写一个"大概是官方线"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogLine {
    pub catalog_id: String,
    /// 这一份资产 Tag 的**发布时刻**（下载那一刻定格进来源记录）。
    pub published_at: Option<String>,
    /// 这一份产物**写出来**的时刻（目录按文件名下发，不是发布时刻）。
    pub generated_at: Option<String>,
    /// 数据源通道：`official` / `development`。身份分流用，不进入身份内容。
    pub source_channel: Option<String>,
    /// 开发快照身份 `dev-rev-<摘要或完整 SHA>`；正式目录不带。
    pub dev_rev: Option<String>,
}

impl CatalogLine {
    /// 从目录取（发布线必填；发布时间/开发身份缺就照实留空，不互相顶替）。
    pub fn of(catalog: &Catalog) -> Option<Self> {
        Some(Self {
            catalog_id: catalog.catalog_id.clone()?,
            published_at: catalog.latest_release_published_at(),
            generated_at: None,
            source_channel: catalog.source_channel.clone(),
            dev_rev: catalog.development_revision.clone(),
        })
    }

    /// 当前目录是不是开发空间（快照身份分流用）。
    pub fn is_development(&self) -> bool {
        self.source_channel.as_deref() == Some("development")
    }
}

/// **删除**一份用户文件（第十层）：**真删除** —— 没有垃圾桶，也没有归档
/// （作者 2026-10-02 定死：`archive/` 是云端版本生命周期的一部分，用户自己删自己的文件
/// 不搞第二套"用户历史"）。
///
/// 作者裁决（2026-10-06）：**正在使用 / 有草稿不再拦** —— 那两样是**状态**，不是文件；
/// 由调用方（ipc）在删之前把使用中指针撤下、草稿一并丢弃，确认框讲清这一步。
/// 文件层只管文件：前缀 + 防穿越两道闸，删完列表以磁盘为准（界面回来重读用户线）。
pub fn delete_file(user_root: &Path, rel: &str) -> Result<(), AppError> {
    check_local_prefix(rel)?;
    let target = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !target.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.413",
            &[("rel", rel)],
        )));
    }
    std::fs::remove_file(&target).map_err(|e| {
        AppError::io(messages::text("ui.runtime.local.414", &[("rel", rel)]))
            .with_detail(e.to_string())
    })?;
    Ok(())
}

/// **在文件管理器里显示**要用的落点（第十三层 · 文件外部管理的第一半）：
/// 把一份用户文件解析成盘上的绝对路径 —— 打开窗口是系统的事（`ipc::local::reveal_in_folder`
/// 交给 `tauri-plugin-opener`），这一层只管"解析得对、门槛不破"。
///
/// 与改名 / 删除**同族**（纯文件操作）：
/// - 只认「本地文件」那一格（`presets-local/` 前缀 + [`crate::fsx::paths::resolve_in`]
///   两道闸，含符号链接逃逸）；
/// - **读不出来的那份也能显示** —— 它只是一份文件，打开文件夹不吃内容；
/// - 文件不在了（外面删的）就说找不到（列表以磁盘为准，不去猜）。
pub fn reveal_target(user_root: &Path, rel: &str) -> Result<PathBuf, AppError> {
    check_local_prefix(rel)?;
    let target = crate::fsx::paths::resolve_in(user_root, rel)?;
    if !target.is_file() {
        return Err(AppError::not_found(messages::text(
            "ui.runtime.local.415",
            &[("rel", rel)],
        )));
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造一份用户文件。写盘走仓库唯一那个出口（`clippy.toml` 禁 `std::fs::write`）
    fn write(root: &Path, rel: &str, text: &str) {
        crate::fsx::atomic::atomic_write(&root.join(rel), text.as_bytes()).unwrap();
    }

    /// 一份**语法上**过得去的 TOML。第九层的文件级检查只看语法（能读 + UTF-8 + TOML），
    /// **不看 Preset 结构** —— 结构 / 参数是语义，客户端不判（模块头那一段）。
    const VALID_TOML: &str = "[toolhead]\noffset_x = 1.0\n";

    /// 造一份目录登记（SHA/大小都对得上），用来试「基于的云端那一版现在是什么样」
    fn entry_bytes(name: &str, content: &str) -> super::super::catalog::CatalogFile {
        super::super::catalog::CatalogFile {
            kind: "mkp_preset".to_owned(),
            file_name: name.to_owned(),
            // 落点 = 发布根基准（B 类在 `dist/` 下），与 `catalog.files[].path` 同形
            path: format!("{}/{name}", super::super::catalog::PRESET_DEST_DIR),
            machine_id: "A1".to_owned(),
            version_id: "STANDARD".to_owned(),
            sha256: Some(source_record::sha256_hex(content)),
            size: Some(content.len() as u64),
            ..Default::default()
        }
    }

    fn catalog_with(files: Vec<super::super::catalog::CatalogFile>) -> Catalog {
        Catalog {
            catalog_schema: super::super::catalog::CATALOG_SCHEMA,
            revision: "test".to_owned(),
            files,
            ..Catalog::default()
        }
    }

    /* ---------- 新名字：能修的修好，修不了的才拒（2026-10-20） ---------- */

    #[test]
    fn a_good_new_name_goes_through_untouched() {
        let (name, adjusted) = normalize_new_name("A1.toml", "B2.toml").unwrap();
        assert_eq!(name, "B2.toml");
        assert!(!adjusted, "没动过就不许报修过");
    }

    #[test]
    fn trimming_the_edges_is_not_adjusted() {
        /* 前后的空白根本不是名字的一部分 —— 剔掉它不算"把用户的名字改了" */
        let (name, adjusted) = normalize_new_name("A1.toml", " B2.toml ").unwrap();
        assert_eq!(name, "B2.toml");
        assert!(!adjusted);
    }

    #[test]
    fn path_separators_are_stripped_not_rejected() {
        /* 作者 2026-10-20：「改名有限制…… 不要失败」 —— 这一档只有"剔掉"一个答案 */
        let (name, adjusted) = normalize_new_name("A1.toml", "本\\地/name.toml").unwrap();
        assert_eq!(name, "本地name.toml");
        assert!(adjusted);
    }

    #[test]
    fn a_too_long_name_is_cut_at_the_limit_with_its_ext_kept() {
        let long = format!("{}.toml", "a".repeat(300));
        let (name, adjusted) = normalize_new_name("A1.toml", &long).unwrap();
        assert!(adjusted, "截过了要照实报 —— 界面靠它说一句");
        assert_eq!(name.len(), NAME_MAX_BYTES, "正好卡在上限，不多不少");
        assert!(name.ends_with(".toml"), "后缀一个字节都不动");
    }

    #[test]
    fn the_limit_is_bytes_so_cutting_never_splits_a_character() {
        /* 一个汉字 3 字节：250 字节装不下 84 个字（252），只能装 83 个（249） */
        let long = format!("{}.toml", "中".repeat(100));
        let (name, adjusted) = normalize_new_name("中.toml", &long).unwrap();
        assert!(adjusted);
        assert!(name.len() <= NAME_MAX_BYTES, "不许溢出");
        assert!(name.ends_with(".toml"));
        let stem = &name[..name.len() - 5];
        assert_eq!(stem.chars().count(), 83, "按字符边界截，不许截出半个字");
    }

    #[test]
    fn an_empty_name_and_a_changed_ext_are_still_rejected() {
        /* 那两档没有可修的东西：空就是没有名字，后缀变了就是另一类文件 */
        assert!(normalize_new_name("A1.toml", "   ").is_err());
        assert!(normalize_new_name("A1.toml", "///").is_err());
        assert!(normalize_new_name("A1.toml", "..").is_err());
        assert!(normalize_new_name("A1.toml", "A1.json").is_err());
    }

    /* ---------- 旧目录接管（presets-mine → presets-local） ---------- */

    /// 旧目录里的文件搬进新目录，**字节一个不动**，而且**跑第二遍什么也不做**（幂等）。
    #[test]
    fn adopting_the_legacy_dir_moves_the_bytes_and_is_idempotent() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-mine/A1.toml", VALID_TOML);
        write(root.path(), "presets-mine/子目录/B2.toml", VALID_TOML);

        let done = adopt_legacy_dir(root.path());
        assert_eq!(done.len(), 2);
        assert!(done.iter().all(|o| o.outcome == LegacyOutcome::Moved));
        assert_eq!(
            std::fs::read(root.path().join("presets-local/A1.toml")).unwrap(),
            VALID_TOML.as_bytes(),
            "字节照搬"
        );
        assert!(
            root.path().join("presets-local/子目录/B2.toml").is_file(),
            "子目录结构保住"
        );
        assert!(
            !root.path().join("presets-mine/A1.toml").exists(),
            "源已经不在"
        );

        /* 第二遍：旧目录里已经没文件了 ⇒ 什么都不做（没有"迁移完成"标记这类第二处状态） */
        assert!(adopt_legacy_dir(root.path()).is_empty());
    }

    /// 新目录里已经有同名的那份 ⇒ **两份都留着**，只记一条 `Conflict`，绝不覆盖。
    #[test]
    fn adopting_never_overwrites_an_existing_file() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-mine/A1.toml", "-旧-");
        write(root.path(), "presets-local/A1.toml", "-新-");

        let done = adopt_legacy_dir(root.path());
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].outcome, LegacyOutcome::Conflict);
        assert_eq!(
            std::fs::read_to_string(root.path().join("presets-local/A1.toml")).unwrap(),
            "-新-",
            "新目录那份不许被动"
        );
        assert!(
            root.path().join("presets-mine/A1.toml").is_file(),
            "旧的两份都留着，等用户自己处理"
        );
    }

    /// 旧目录本来就不在 ⇒ 什么也不做（不报错、不建目录）
    #[test]
    fn adopting_a_missing_legacy_dir_does_nothing() {
        let root = tempfile::tempdir().unwrap();
        assert!(adopt_legacy_dir(root.path()).is_empty());
        assert!(!root.path().join("presets-mine").exists());
    }

    /// 一份都没有 = 空表，不是错误（今天真机上就是这个状态：产生用户文件的是下一层）
    #[test]
    fn local_files_is_empty_when_the_user_has_nothing() {
        let root = tempfile::tempdir().unwrap();
        assert!(local_files(root.path()).is_empty());
    }

    /// 盘当底账：用户放进去了什么就列什么。路径**相对用户根**（`presets-local/…`），
    /// 大小与时刻是真值；子目录里的也算。**第九层**：`.toml` 带上文件级状态，
    /// 认不出的 `.json` 没有这一档（`None`，它本来就不是预设候选）
    #[test]
    fn local_files_lists_what_the_user_put_there() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1-fast.toml", VALID_TOML);
        write(root.path(), "presets-local/另存.toml", VALID_TOML);
        write(root.path(), "presets-local/切片器.json", "{}");
        write(root.path(), "exports/不该看见.json", "{}");

        let got = local_files(root.path());
        let paths: Vec<&str> = got.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "presets-local/A1-fast.toml",
                "presets-local/切片器.json",
                "presets-local/另存.toml",
            ],
            "按路径升序、只出 presets-local 里的、子目录也出"
        );
        assert_eq!(got[0].file_name, "A1-fast.toml");
        assert_eq!(got[0].size, VALID_TOML.len() as u64);
        assert!(got[0].modified_unix.is_some(), "时刻要带上");
        assert_eq!(got[0].kind, Some("mkp_preset"), ".toml 认得出来是 MKP 预设");
        assert_eq!(got[0].state, Some(LocalState::Ok), "能读 + TOML 语法过");
        assert_eq!(got[0].state_detail, None);
        assert_eq!(got[1].kind, None, ".json 认不出是哪一类");
        assert_eq!(got[1].state, None, "认不出的没有\"能不能当预设用\"这一档");
    }

    /// 系统自己写的文件不进列表；用户放的非 toml 文件照旧在
    #[test]
    fn local_files_skips_only_system_noise() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        write(root.path(), "presets-local/我的备注.json", "{}");
        for noise in [".DS_Store", "._A1.toml", "Thumbs.db", "desktop.ini"] {
            write(root.path(), &format!("presets-local/{noise}"), "noise");
        }

        let got = local_files(root.path());
        let names: Vec<&str> = got.iter().map(|f| f.file_name.as_str()).collect();
        assert_eq!(names, vec!["A1.toml", "我的备注.json"]);
    }

    /// 生成时间只从预设候选的文件头读；缺行 / 非预设候选都是 `None`
    #[test]
    fn local_files_reads_generated_at_from_header() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "presets-local/a-with.toml",
            "# generated_at: 2026-12-06T10:00:00+08:00\n[toolhead]\noffset_x = 1.0\n",
        );
        write(root.path(), "presets-local/b-without.toml", VALID_TOML);
        write(
            root.path(),
            "presets-local/c-other.json",
            "# generated_at: 2026-12-06T10:00:00+08:00\n{}",
        );

        let got = local_files(root.path());
        assert_eq!(
            got[0].generated_at.as_deref(),
            Some("2026-12-06T10:00:00+08:00")
        );
        assert_eq!(got[1].generated_at, None);
        assert_eq!(got[2].generated_at, None, "非预设候选不冒充预设时间");
    }

    /// **认不出就不认**：`.json` 可能是 bbs 也可能是 orca，光看扩展名分不出
    #[test]
    fn kind_is_only_claimed_when_the_extension_says_so() {
        assert_eq!(kind_of("A1.toml"), Some("mkp_preset"));
        assert_eq!(kind_of("A1.TOML"), Some("mkp_preset"), "扩展名大小写无所谓");
        assert_eq!(
            kind_of("Process.json"),
            None,
            "bbs 与 orca 都是 .json，分不出"
        );
        assert_eq!(kind_of("说明.md"), None);
        assert_eq!(kind_of("没有扩展名"), None);
    }

    /// 另存出来的名字：原名 + `（已修改）`，后缀留在最后
    #[test]
    fn edited_name_keeps_the_stem_and_marks_it() {
        assert_eq!(edited_name("A1-fast.toml"), "A1-fast（已修改）.toml");
        assert_eq!(edited_name("A1 涂胶.toml"), "A1 涂胶（已修改）.toml");
        assert_eq!(edited_name("没有后缀"), "没有后缀（已修改）");
        assert_eq!(
            edited_name("a.b.toml"),
            "a.b（已修改）.toml",
            "只剥最后那一段后缀"
        );
    }

    /// **这一层的核心不变式**：另存只写用户根 —— 云端原件（`mkp/`）字节不变、
    /// 下载区里不会多出文件（临时文件不住那儿）。再存一次是覆盖它自己。
    ///
    /// 写下去的是**副本的形状**：正文 + 头注释里三行来源记录（剪掉三行必须与正文逐字节相同）。
    #[test]
    fn commit_writes_the_edited_copy_and_leaves_the_official_alone() {
        let user = tempfile::tempdir().unwrap();
        let cloud = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(cloud.path().join("mkp/presets")).unwrap();
        crate::fsx::atomic::atomic_write(
            &cloud.path().join("mkp/presets/A1-fast.toml"),
            "涂胶宽度 = 1.0".as_bytes(),
        )
        .unwrap();
        let before = std::fs::read(cloud.path().join("mkp/presets/A1-fast.toml")).unwrap();
        let files_before = std::fs::read_dir(cloud.path().join("mkp/presets"))
            .unwrap()
            .count();

        let label = "mkp/presets/A1-fast.toml";
        let done = commit_draft(user.path(), "A1-fast.toml", label, "涂胶宽度 = 1.4").unwrap();
        assert_eq!(done.path, "presets-local/A1-fast（已修改）.toml");
        assert!(!done.replaced, "第一次另存没有盖掉谁");
        let saved = std::fs::read_to_string(user.path().join(&done.path)).unwrap();
        assert_eq!(
            crate::runtime::provenance::strip_for_compare(&saved),
            "涂胶宽度 = 1.4\n",
            "剥掉尾部来源记录就是用户改过的正文"
        );
        let got = crate::runtime::provenance::parse(&saved).expect("该带上来源记录");
        assert_eq!(
            got.latest_version().and_then(|v| v.file.as_deref()),
            Some(label),
            "说得出是从哪一份来的"
        );

        assert_eq!(
            std::fs::read(cloud.path().join("mkp/presets/A1-fast.toml")).unwrap(),
            before,
            "云端原件一个字节都没动"
        );
        assert_eq!(
            std::fs::read_dir(cloud.path().join("mkp/presets"))
                .unwrap()
                .count(),
            files_before,
            "下载区里不会多出东西：临时文件不住 mkp/"
        );

        /* 再存一次：还是同一个名字，盖掉它自己（来源记录也只有一段，不叠加） */
        let again = commit_draft(user.path(), "A1-fast.toml", label, "涂胶宽度 = 1.5").unwrap();
        assert!(again.replaced, "第二次是覆盖");
        assert_eq!(local_files(user.path()).len(), 1, "不会越存越多");
        let saved = std::fs::read_to_string(user.path().join(&again.path)).unwrap();
        assert_eq!(
            crate::runtime::provenance::strip_for_compare(&saved),
            "涂胶宽度 = 1.5\n"
        );
        assert_eq!(
            saved.matches("[mkp_source]").count(),
            1,
            "来源记录不许叠加成两段"
        );
        assert_eq!(
            saved.matches("# based_on:").count(),
            0,
            "旧的头部 based_on 不许再写回来"
        );
    }

    /// 另存出来的那份，接着就能被用户线列出来、来源记录也读得回来（一条链的收尾连上了）
    #[test]
    fn the_committed_copy_shows_up_in_local_files() {
        let user = tempfile::tempdir().unwrap();
        let label = "delivery/mkp/presets/A1-standard.toml";
        let done = commit_draft(user.path(), "A1 涂胶.toml", label, VALID_TOML.trim_end()).unwrap();

        let listed = local_files(user.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, done.path);
        assert_eq!(listed[0].kind, Some("mkp_preset"), ".toml 认得出");
        assert_eq!(
            listed[0].state,
            Some(LocalState::Ok),
            "另存出来的那份：第九层的文件级检查过（能读 + TOML 语法）"
        );
        assert_eq!(
            listed[0]
                .source
                .as_ref()
                .and_then(|p| p.latest_version())
                .and_then(|v| v.file.as_deref()),
            Some(label),
            "列出来的时候就把来源记录读出来了"
        );
        assert!(check_local_prefix(&done.path).is_ok(), "落点在那一格里");
    }

    /* ---------- 写回自己（第八层：改我那份 → 保存） ---------- */

    /// **这一层的核心不变式**：改我那份 → 保存 = **写回同一份** ——
    /// 不产生 `（已修改）2.toml`，来源记录还是当初那三行（出处没变）
    #[test]
    fn saving_back_writes_the_same_file_and_keeps_the_provenance() {
        let user = tempfile::tempdir().unwrap();
        let label = "delivery/mkp/presets/A1-standard.toml";
        let done = commit_draft(user.path(), "A1-standard.toml", label, "涂胶宽度 = 1.0").unwrap();
        let lineage = source_of_file(&user.path().join(&done.path)).expect("副本该有来源记录");
        let edited = "涂胶宽度 = 1.4";

        let back = save_back(user.path(), &done.path, edited).unwrap();

        assert_eq!(back.path, done.path, "还是同一条路径，没有第二份");
        assert_eq!(back.file_name, done.file_name);
        assert!(back.replaced, "写的就是原来那一份所在的位置");
        assert_eq!(local_files(user.path()).len(), 1, "不会越存越多");

        let after = std::fs::read_to_string(user.path().join(&back.path)).unwrap();
        assert_eq!(
            source_record::strip_for_compare(&after),
            format!("{edited}\n"),
            "正文就是改过的那份（剥掉尾部记录后只多一个行尾换行）"
        );
        assert_eq!(
            source_of_file(&user.path().join(&back.path)),
            Some(lineage),
            "出处那三行一个字都没变 —— 不会变成\"基于我自己改过的字节\""
        );
    }

    /// **什么都没改就什么都没发生**：打开又保存，文件逐字节不变
    #[test]
    fn saving_back_an_untouched_file_changes_nothing() {
        let user = tempfile::tempdir().unwrap();
        let done = commit_draft(
            user.path(),
            "A1-standard.toml",
            "delivery/mkp/presets/A1-standard.toml",
            "涂胶宽度 = 1.0",
        )
        .unwrap();
        let before = std::fs::read(user.path().join(&done.path)).unwrap();
        let body = source_record::strip_for_compare(&String::from_utf8_lossy(&before));

        save_back(user.path(), &done.path, &body).unwrap();

        assert_eq!(
            std::fs::read(user.path().join(&done.path)).unwrap(),
            before,
            "打开又保存：逐字节不变"
        );
    }

    /// 本来就没有来源记录的那份（手工拷的 / 别的程序写的）写回时**不编一个出处**
    #[test]
    fn saving_back_a_file_without_provenance_invents_none() {
        let user = tempfile::tempdir().unwrap();
        write(user.path(), "presets-local/本地.toml", "涂胶宽度 = 1.0");

        let back = save_back(user.path(), "presets-local/本地.toml", "涂胶宽度 = 1.2").unwrap();

        let after = std::fs::read_to_string(user.path().join(&back.path)).unwrap();
        assert_eq!(after, "涂胶宽度 = 1.2", "没有来源记录就不写来源记录");
        assert_eq!(source_of_file(&user.path().join(&back.path)), None);
    }

    /// 编辑期间这份被移走 / 删掉了 ⇒ **拒绝并说清**，不去别处新建一份
    #[test]
    fn saving_back_refuses_when_the_file_is_gone() {
        let user = tempfile::tempdir().unwrap();
        let e = save_back(user.path(), "presets-local/已经不在了.toml", "涂胶 = 1").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::NotFound);
        assert!(
            !user.path().join("presets-local/已经不在了.toml").exists(),
            "没有顺手建一份出来"
        );
    }

    /// 写回也只认用户自己那一格：`exports/`、`../` 一概不碰
    #[test]
    fn saving_back_stays_in_the_mine_dir() {
        let user = tempfile::tempdir().unwrap();
        assert!(save_back(user.path(), "exports/x.toml", "涂胶 = 1").is_err());
        assert!(save_back(user.path(), "../x.toml", "涂胶 = 1").is_err());
    }

    /* ---------- 基于云端哪一版（第七层：云端换版了没有） ---------- */

    /// 目录里登记着来源那一份，摘要一样 ⇒ 基于当前版；云端换了版 ⇒ 旧版
    #[test]
    fn the_official_update_shows_up_as_based_on_an_old_version() {
        let v1 = entry_bytes("A1-standard.toml", "云端第一版");
        let mut v2 = entry_bytes("A1-standard.toml", "云端第二版");
        let source_v1 = source_at(11, "云端第一版");
        let gh = github();

        /* 目录里还是 v1：基于当前版 */
        let mut c1 = catalog_with(vec![v1.clone()]);
        stamp(&mut c1, 11);
        assert_eq!(
            source_verdict(
                &judge(&c1, Some(&gh)),
                Some(&record_of(&source_v1)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Current
        );

        /* 云端换到 v2：同一份用户文件变成「基于旧版」—— 而它不是坏文件 */
        v2.path = v1.path.clone();
        let mut c2 = catalog_with(vec![v2.clone()]);
        stamp(&mut c2, 12);
        assert_eq!(
            source_verdict(
                &judge(&c2, Some(&gh)),
                Some(&record_of(&source_v1)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Outdated,
            "云端换版了，用户那份还是基于旧版"
        );
        assert_eq!(
            source_file_in(&c2, Some(&record_of(&source_v1))).map(|f| f.machine_id.as_str()),
            Some("A1"),
            "界面要说得出它是哪台机型哪一版改出来的"
        );
    }

    /// development 没有正式 Tag 也要确认身份：靠文件尾 `dev-rev` + 目录快照 ID。
    /// 缺记录 / SHA 不符 / 来源空间不符仍然说不清。
    #[test]
    fn dev_snapshot_is_confirmed_without_formal_tag() {
        let text = "云端开发快照";
        let entry = entry_bytes("A1-standard.toml", text);
        let sha = source_record::sha256_hex(text);
        let full_sha = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        let rev = format!("dev-rev-{full_sha}");
        let dev_source = SourceRef {
            file: Some("delivery/mkp/presets/A1-standard.toml".to_owned()),
            sha256: Some(sha.clone()),
            catalog: Some("support-ease".to_owned()),
            dev_rev: Some(rev.clone()),
            snapshot_sha: Some(full_sha.to_owned()),
            identity_kind: Some("mkp-dev".to_owned()),
            ..SourceRef::default()
        };
        let mut c = catalog_with(vec![entry.clone()]);
        c.catalog_id = Some("support-ease".to_owned());
        c.source_channel = Some("development".to_owned());
        c.development_revision = Some(rev.to_owned());
        let gh = github();

        assert_eq!(
            source_verdict(
                &dev_judge(&c, Some(&gh)),
                Some(&record_of(&dev_source)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Current,
            "开发快照身份确认，不因为没有正式 Tag 就误判"
        );

        /* 快照记录缺失 ⇒ 仍然说不清 */
        let no_dev = SourceRef {
            dev_rev: None,
            identity_kind: None,
            ..dev_source.clone()
        };
        assert_eq!(
            source_verdict(
                &dev_judge(&c, Some(&gh)),
                Some(&record_of(&no_dev)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Unverified
        );

        /*
         * 快照 ID 与目录不一致 = 同一开发源出了新快照 ⇒ **有新版本**。
         * 开发空间只有一个滚动指针，没有历史序列可比；"不等"就是"变了"。
         * （旧行为判 Unverified，导致每次目录刷新后所有旧文件都挂"无法确认"。）
         */
        let mut stale = c.clone();
        stale.development_revision =
            Some("dev-rev-0000000000000000000000000000000000000000".to_owned());
        assert_eq!(
            source_verdict(
                &dev_judge(&stale, Some(&gh)),
                Some(&record_of(&dev_source)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Outdated,
            "同一个开发源的快照前进了，就该给更新按钮"
        );

        /* 12 位内容摘要不是新架构的合法身份，即使目录与文件都写它也要拒绝 */
        let short = SourceRef {
            dev_rev: Some("dev-rev-3875878dc706".to_owned()),
            snapshot_sha: None,
            ..dev_source.clone()
        };
        let mut short_c = c.clone();
        short_c.development_revision = short.dev_rev.clone();
        assert_eq!(
            source_verdict(
                &dev_judge(&short_c, Some(&gh)),
                Some(&record_of(&short)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Unverified,
            "摘要前缀不得冒充完整 commit SHA 身份"
        );
    }

    /// **给目录盖上发布身份**（`catalogId` + 一个 Tag）—— 三问题模型判定的前提。
    /// 参数仍是代次号（测试沿用旧调用形状），内部映射到 `preset-v0.0.<n>`。
    fn stamp(catalog: &mut Catalog, serial: u64) {
        catalog.catalog_id = Some("support-ease".to_owned());
        /* 模拟发布历史：目录持有 1..=serial 的所有 Tag。
        来源 source_at(n) 的 Tag 落在其中 ⇒ 同代或前进，与旧序号语义一致。 */
        for n in 1..=serial {
            let tag = format!("preset-v0.0.{n}");
            catalog
                .asset_releases
                .push(crate::runtime::catalog::AssetRelease {
                    asset_kind: crate::runtime::catalog::AssetKind::Mkp,
                    asset_key: catalog
                        .files
                        .first()
                        .map(|f| f.asset_key())
                        .unwrap_or_else(|| "A1/STANDARD".to_owned()),
                    field_manifest: None,
                    source_path: None,
                    size: None,
                    target_client_versions: Vec::new(),
                    content_kind: String::new(),
                    required_fields: Vec::new(),
                    tag: tag.clone(),
                    commit_sha: "c".to_owned(),
                    version: tag.trim_start_matches("preset-v").to_owned(),
                    base_client_version: None,
                    compatibility: None,
                    sha256: catalog
                        .files
                        .first()
                        .and_then(|f| f.sha256.clone())
                        .unwrap_or_default(),
                    client_version_range: None,
                    required_structure_signature: None,
                    status: crate::runtime::catalog::ReleaseStatus::Active,
                    published_at: "2026-01-01T00:00:00Z".to_owned(),
                });
        }
    }

    /// 一份"基于第 serial 代发布的 `text` 那一版"的来源记录（Tag 身份）。
    fn source_at(serial: u64, text: &str) -> SourceRef {
        SourceRef {
            file: Some("delivery/mkp/presets/A1-standard.toml".to_owned()),
            sha256: Some(source_record::sha256_hex(text)),
            catalog: Some("support-ease".to_owned()),
            release_tag: Some(format!("preset-v0.0.{serial}")),
            ..SourceRef::default()
        }
    }

    /// 说不清那几档：没有来源记录 / 来源记录里没摘要 / 来源已经不在目录里（换源、下线）
    #[test]
    fn unknown_when_the_source_cannot_be_resolved() {
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端")]);
        stamp(&mut catalog, 7);
        let gh = github();
        let j = judge(&catalog, Some(&gh));

        assert_eq!(
            source_verdict(&j, None, Some(&gh)).based_on,
            BasedOn::Unverified,
            "没有来源记录"
        );

        let mut no_sha = source_at(7, "云端");
        no_sha.sha256 = None;
        assert_eq!(
            source_verdict(&j, Some(&record_of(&no_sha)), Some(&gh)).based_on,
            BasedOn::Unverified,
            "记了来源没记摘要 —— 比不了就是比不了"
        );

        let gone = SourceRef {
            file: Some("delivery/mkp/presets/A1-gone.toml".to_owned()),
            ..source_at(7, "云端")
        };
        assert_eq!(
            source_verdict(&j, Some(&record_of(&gone)), Some(&gh)).based_on,
            BasedOn::Unverified,
            "来源不在目录里（换源或下线）"
        );
        assert!(source_file_in(&catalog, Some(&record_of(&gone))).is_none());

        /* 随包 bootstrap 目录没登记期望值 ⇒ 拼不出摘要 ⇒ 也是 Unverified（不许报假更新） */
        let mut bare = entry_bytes("A1-standard.toml", "云端");
        bare.sha256 = None;
        let mut catalog = catalog_with(vec![bare]);
        stamp(&mut catalog, 7);
        let j = judge(&catalog, Some(&gh));
        let sha = source_at(7, "云端第一版");
        assert_eq!(
            source_verdict(&j, Some(&record_of(&sha)), Some(&gh)).based_on,
            BasedOn::Unverified,
            "目录没登记期望值 —— 不许当成过期"
        );
    }

    /// 历史预设版本下载：来源字节不在当前目录，但发布索引里同 Tag + SHA + 路径都在 ⇒ 已知旧版。
    #[test]
    fn historical_release_is_known_old_version() {
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第二版")]);
        stamp(&mut catalog, 2);
        let old_bytes = "云端第一版";
        let old_sha = source_record::sha256_hex(old_bytes);
        let old_path = "delivery/mkp/presets/history/v0.0.1/A1-standard.toml".to_owned();
        let release = catalog
            .asset_releases
            .iter_mut()
            .find(|r| r.version == "0.0.1")
            .expect("历史发布索引");
        release.source_path = Some(old_path.clone());
        release.sha256 = old_sha.clone();

        let gh = github();
        let verdict = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&SourceRef {
                file: Some(old_path),
                sha256: Some(old_sha),
                release_version: Some("0.0.1".to_owned()),
                ..source_at(1, old_bytes)
            })),
            Some(&gh),
        );
        assert_eq!(verdict.based_on, BasedOn::Outdated, "旧版可以给更新");
        assert_eq!(verdict.facts.unverified_reason, None);
        assert_eq!(
            verdict.facts.cloud_sha256,
            catalog.files[0].sha256.clone(),
            "继续按当前目录那一份比字节"
        );
    }

    /// **换平台 / 换镜像：判定只看发布线与序号，不看它是从哪个 host 取的。**
    ///
    /// GitHub 与 Gitee 是同一条线的两个镜像（同一仓库同一笔提交 ⇒ 同一个 `catalogId`），
    /// 所以"从 GitHub 下来、现在切到 Gitee"**不是** `Elsewhere` —— 而是照常按序号比。
    #[test]
    fn a_mirror_switch_is_judged_by_the_line_and_serial_not_the_host() {
        let gh = github();
        let gt = gitee();

        /* 镜像落后一版：云端 39 号、我基于 42 号 ⇒ 仍以云端为准，可更新（内容不同） */
        let mut behind = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第二版")]);
        stamp(&mut behind, 39);
        let v = source_verdict(
            &judge(&behind, Some(&gt)),
            Some(&record_of(&source_at(42, "云端第一版"))),
            Some(&gh),
        );
        assert_eq!(
            v.based_on,
            BasedOn::Outdated,
            "云端历史版本号落后但内容不同 ⇒ 云端为权威，给更新"
        );
        assert!(v.based_on.allows_update(), "不再因历史版本号异常挡住更新");
        assert_eq!(
            v.facts.cloud_source.as_deref(),
            Some("gitee#o/r@main"),
            "详情照实说当前云端是哪个源"
        );
        assert_eq!(
            v.facts.source_ref.as_deref(),
            Some("github#o/r@main"),
            "以及这一份当初来自哪个源"
        );

        /* 两镜像同一代：39 号 + 同一份字节 ⇒ 已是最新 */
        let same = source_verdict(
            &judge(&behind, Some(&gt)),
            Some(&record_of(&source_at(39, "云端第二版"))),
            Some(&gh),
        );
        assert_eq!(same.based_on, BasedOn::Current);
    }

    /// **换到另一条发布线**（`catalogId` 不同）⇒ `Elsewhere`：不谈新旧，不给更新。
    ///
    /// 判据是**身份**，不是路径 —— 两个独立目录恰好同路径同机型，也不是同一条线。
    #[test]
    fn another_release_line_is_never_an_update() {
        let gh = github();
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第二版")]);
        catalog.catalog_id = Some("someone-else".to_owned());
        let v = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source_at(42, "云端第一版"))),
            Some(&gh),
        );
        assert_eq!(v.based_on, BasedOn::Elsewhere);
        assert!(!v.based_on.allows_update(), "不是同一条线，不给更新");
    }

    /// **一次发布只改了几份**：序号前进了，但这一份字节没变 ⇒ `Unchanged`，不给按钮。
    ///
    /// 反过来（同一序号、字节却变了）⇒ `Inconsistent`：那是目录自相矛盾，报异常。
    #[test]
    fn a_serial_bump_only_flags_the_files_that_actually_changed() {
        let gh = github();
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut catalog, 43);

        let same_bytes = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source_at(42, "云端第一版"))),
            Some(&gh),
        );
        assert_eq!(
            same_bytes.based_on,
            BasedOn::Unchanged,
            "发布前进了，但这一份没变 —— 不许说它有新版"
        );
        assert!(!same_bytes.based_on.allows_update());

        let changed_bytes = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source_at(42, "云端第零版"))),
            Some(&gh),
        );
        assert_eq!(changed_bytes.based_on, BasedOn::Outdated);
        assert!(
            changed_bytes.based_on.allows_update(),
            "这一份真变了，给更新"
        );

        /*
         * 同一序号、字节却不同 —— 历史发布目录出错时也以云端为准：给更新。
         */
        let mut same_serial = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut same_serial, 43);
        let conflict = source_verdict(
            &judge(&same_serial, Some(&gh)),
            Some(&record_of(&source_at(43, "另一个字节"))),
            Some(&gh),
        );
        assert_eq!(
            conflict.based_on,
            BasedOn::Outdated,
            "同号异内容不再挡住更新，云端为权威"
        );
        assert!(
            conflict.based_on.allows_update(),
            "历史异常时也必须允许更新到云端"
        );

        /* 同样的同号异字节，但数据源显式声明 development ⇒ 正常更新，不报异常。 */
        let mut dev = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut dev, 43);
        dev.source_channel = Some("development".to_owned());
        let dev_same_serial = source_verdict(
            &judge(&dev, Some(&gh)),
            Some(&record_of(&source_at(43, "另一个字节"))),
            Some(&gh),
        );
        assert_eq!(
            dev_same_serial.based_on,
            BasedOn::Outdated,
            "开发快照同修订换内容 ⇒ 正常 Outdated，不是云端数据异常"
        );
        assert!(dev_same_serial.based_on.allows_update());
    }

    /// **老副本 / 老目录缺发布身份** ⇒ `Unverified`：不声称有新版、不给更新。
    ///
    /// 四种缺法一起咬（缺发布线、缺序号、目录缺身份、来源记录只有老的三行）。
    /// 重点是：**内容相同也不能因此说"你已是最新"** —— 那等于把"不知道"说成"知道"。
    #[test]
    fn without_a_release_baseline_nothing_is_claimed() {
        let gh = github();
        let mut identified = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut identified, 43);

        /* 来源记录只有老的三行（这一版之前建的副本） */
        let old_three = record_of(&SourceRef {
            file: Some("delivery/mkp/presets/A1-standard.toml".to_owned()),
            at: Some("2026-08-19 01:38:13".to_owned()),
            sha256: Some(source_record::sha256_hex("云端第一版")),
            ..Default::default()
        });
        assert_eq!(
            source_verdict(&judge(&identified, Some(&gh)), Some(&old_three), Some(&gh)).based_on,
            BasedOn::Unverified,
            "老来源记录没有发布线 —— 内容恰好相同也不许说已是最新"
        );

        /* 目录没有身份（随包旧目录 / 手工拼的目录） */
        let bare = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        assert_eq!(
            source_verdict(
                &judge(&bare, Some(&gh)),
                Some(&record_of(&source_at(43, "云端第一版"))),
                Some(&gh)
            )
            .based_on,
            BasedOn::Unverified,
            "目录没说是哪条线 —— 比不了"
        );

        /* 来源记录没写 release_tag：不再因缺 Tag 判 Unverified/Newer，按内容比较 */
        let half_same = record_of(&SourceRef {
            release_tag: None,
            ..source_at(43, "云端第一版")
        });
        assert_eq!(
            source_verdict(&judge(&identified, Some(&gh)), Some(&half_same), Some(&gh)).based_on,
            BasedOn::Current,
            "缺来源 Tag 但内容与云端一致 ⇒ 当前版，不是异常"
        );
        let half_diff = record_of(&SourceRef {
            release_tag: None,
            ..source_at(43, "旧内容")
        });
        let v_diff = source_verdict(&judge(&identified, Some(&gh)), Some(&half_diff), Some(&gh));
        assert_eq!(
            v_diff.based_on,
            BasedOn::Outdated,
            "缺来源 Tag 且内容不同 ⇒ 仍可更新到云端"
        );
        assert!(v_diff.based_on.allows_update());
    }

    /// 复现 2026-12-20 云端误标 `.2` 后本地留下 `.2` 来源、云端只有 `.3/.4` 的场景：
    /// 来源 Tag 不在云端资产条目集合（甚至资产条目全缺失）也绝不能判 Newer/Unverified 挡更新。
    #[test]
    fn missing_source_tag_or_asset_entries_never_block_cloud_update() {
        let gh = github();
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端新版")]);
        stamp(&mut catalog, 4);
        /* 模拟云端历史里丢失 .2 条目：只剩 .1/.3/.4 */
        catalog.asset_releases.retain(|r| r.tag != "preset-v0.0.2");
        let src = source_at(2, "云端旧版"); /* 本地来源 Tag 不在云端集合，内容也不同 */
        let v = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&src)),
            Some(&gh),
        );
        assert_eq!(v.based_on, BasedOn::Outdated, "来源 Tag 缺失不能判云端旧");
        assert!(v.based_on.allows_update(), "必须允许更新到云端");

        /* 来源 Tag 缺失但内容已经与云端一致 ⇒ 不报更新也不报云端旧 */
        let same = source_at(2, "云端新版");
        let v_same = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&same)),
            Some(&gh),
        );
        assert!(
            matches!(v_same.based_on, BasedOn::Current | BasedOn::Unchanged),
            "内容相同应为当前/无变化，实际 {:?}",
            v_same.based_on
        );

        /* 云端资产条目被全部删掉/历史缺失，但当前目录文件仍在且内容不同 ⇒ 可更新 */
        catalog.asset_releases.clear();
        let v_empty = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&src)),
            Some(&gh),
        );
        assert_eq!(v_empty.based_on, BasedOn::Outdated);
        assert!(v_empty.based_on.allows_update());
    }

    /// **用户改过的派生文件仍按来源记录判**（不按文件自己的字节）。
    ///
    /// 来源记录记的是"我基于哪一版"，用户改了正文不会改变这一点 —— 所以云端换了版，
    /// 这份照样是 `Outdated`；而如果云端没换，它就是 `Current`（尽管字节早不同了）。
    #[test]
    fn a_user_edited_copy_is_judged_by_its_provenance_not_its_bytes() {
        let gh = github();

        /* 云端还在第 42 号、字节也没变 ⇒ 我这份就是当前版（哪怕正文早被我改过） */
        let mut same = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut same, 42);
        assert_eq!(
            source_verdict(
                &judge(&same, Some(&gh)),
                Some(&record_of(&source_at(42, "云端第一版"))),
                Some(&gh)
            )
            .based_on,
            BasedOn::Current,
            "用户改过的正文不参与判定 —— 只看来源记录记的那一版"
        );

        /* 云端换到第 43 号、字节也变了 ⇒ 我这份是基于旧版的（照样按来源记录，不看我的字节） */
        let mut moved = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第二版")]);
        stamp(&mut moved, 43);
        assert_eq!(
            source_verdict(
                &judge(&moved, Some(&gh)),
                Some(&record_of(&source_at(42, "云端第一版"))),
                Some(&gh)
            )
            .based_on,
            BasedOn::Outdated
        );
    }

    /// **换了分支 ⇒ 连序号都不比**（2026-10-28 复审补上）。
    ///
    /// 发布线（`catalogId`）答"同一个产品的哪一支"，它**故意跨镜像共享**；
    /// 而分支是另一回事：同一个仓库的 `main` 与 `feat/x` 共用 `catalogId`，
    /// 但**各数各的号**（各自的发布账本）—— 拿 43 和 42 比大小是假问题。
    ///
    /// 比的是 **ref**，不是整串地址：换 host（GitHub ↔ Gitee 镜像）不算换线，
    /// 那一条由 `a_mirror_switch_is_judged_by_the_line_and_serial_not_the_host` 咬住。
    ///
    /// 三支一起咬：同分支 ⇒ 照常判；异分支 ⇒ `Elsewhere`；不知道地址（文件搬到
    /// 别的机器，`run/provenance.json` 不在）⇒ 退回只按发布线判，不凭空说"不同"。
    #[test]
    fn another_address_is_not_compared_even_on_the_same_release_line() {
        let gh = github();
        let branch =
            crate::runtime::source_identity::parse_identity("https://github.com/o/r/tree/feat/x")
                .unwrap();
        assert_ne!(gh.key(), branch.key(), "前提：同仓库不同分支是两个地址");

        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第二版")]);
        stamp(&mut catalog, 43);
        let lineage = source_at(42, "云端第一版");

        /* 同一个地址：照常按发布顺序判 */
        assert_eq!(
            source_verdict(
                &judge(&catalog, Some(&gh)),
                Some(&record_of(&lineage)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Outdated,
            "同一地址、云端号更大、字节变了 ⇒ 就是有新版"
        );

        /* 地址不同：序号再比也没意义 */
        assert_eq!(
            source_verdict(
                &judge(&catalog, Some(&branch)),
                Some(&record_of(&lineage)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Elsewhere,
            "来源记录来自 main、现在指向 feat/x —— 不比较，也不声称有新版"
        );

        /*
         * 不知道来源记录地址（老文件 / 跨机器那份）：**不再**退回按序号判 ——
         * 两个分支各数各的号，硬比出来的新旧是编的。说不清就 Unverified，
         * 并带上原因，界面据此说「无法确认」而不是「已是最新」。
         */
        let unknown = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&lineage)),
            None,
        );
        assert_eq!(unknown.based_on, BasedOn::Unverified);
        assert_eq!(unknown.facts.unverified_reason, Some("no_source_identity"));
    }

    /// **`release_time` 与 `publishedAt` 不再决定更新方向**（这次要根治的那一条）。
    ///
    /// 现场：来源记录里 `# release_time` 是**配方写作日期**（2026-08-19），目录的
    /// `publishedAt` 是**发布时刻**（2026-10-19）。旧判定拿这两个数比大小 ⇒
    /// 云端永远"更新" ⇒ 每份文件都挂「有新版」。现在两者都不参与判定。
    #[test]
    fn two_different_kinds_of_timestamps_never_decide_the_direction() {
        let gh = github();
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第二版")]);
        stamp(&mut catalog, 43);
        /* 目录发布时刻比来源记录里那个写作日期晚两个月 —— 旧代码据此判 Outdated */
        catalog.published_at = Some("2026-10-19T14:12:29Z".to_owned());
        let lineage = SourceRef {
            at: Some("2026-08-19 01:38:13".to_owned()),
            ..source_at(42, "云端第一版")
        };

        assert_eq!(
            source_verdict(
                &judge(&catalog, Some(&gh)),
                Some(&record_of(&lineage)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Outdated,
            "序号真的前进了、字节真的变了 ⇒ 有新版（这次结论靠序号 + 字节）"
        );

        /* 反过来：目录发布时刻早得离谱，但序号确实更大、字节确实变了 ⇒ 照样给更新 */
        catalog.published_at = Some("2020-01-01T00:00:00Z".to_owned());
        assert_eq!(
            source_verdict(
                &judge(&catalog, Some(&gh)),
                Some(&record_of(&lineage)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Outdated,
            "发布时间只做展示 —— 它早不等于云端旧"
        );

        /* 序号没前进（同号）而字节一样 ⇒ 已是最新，与两边时间谁大谁小无关 */
        let mut same_serial = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut same_serial, 42);
        same_serial.published_at = Some("2030-01-01T00:00:00Z".to_owned());
        assert_eq!(
            source_verdict(
                &judge(&same_serial, Some(&gh)),
                Some(&record_of(&lineage)),
                Some(&gh)
            )
            .based_on,
            BasedOn::Current,
            "同一条线同一号、字节一样 ⇒ 已是最新"
        );
    }

    /// **「来源版本时间」只认文件尾部记录里那一格**（2026-11-04 作者裁定）。
    ///
    /// - 有记录 ⇒ 用履历里那一刻（接受/下载时客户端写进去的目录发布时刻）；
    /// - 没有记录 / 那一格空 ⇒ `None`（界面写「未知」）；
    /// - **绝不回落**头注释 `# release_time`（配方写作日期），也**不再读** `run/` 的账
    ///   —— 两件事都不代表"这一版什么时候发布"。
    #[test]
    fn the_source_version_time_comes_from_the_file_record() {
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut catalog, 42);
        let gh = github();
        /*
         * 记录里那一刻来自**下载/接受时写进文件**的目录发布时刻；旧覆盖式
         * `run/provenance.json` 已经不再读，缺了就是 `None`（界面写「未知」）。
         */
        let version = SourceRef {
            at: Some("2026-10-27T07:25:50Z".to_owned()),
            kind: Some("download".to_owned()),
            ..source_at(42, "云端第一版")
        };
        let mut source = record_of(&version);
        source.origin = Some(version.clone());
        let v = based_on(&judge(&catalog, Some(&gh)), Some(&source));
        assert_eq!(
            v.facts.source_version_at.as_deref(),
            Some("2026-10-27T07:25:50Z"),
            "来源版本时间 = 文件记录里那一刻"
        );
        assert_eq!(v.facts.source_kind, Some(OriginKind::Download));

        /* 记录里那一格空 ⇒ 未知：没有别处可拿来顶 */
        let no_time = SourceRef {
            at: None,
            ..source_at(42, "云端第一版")
        };
        let mut source = record_of(&no_time);
        source.origin = Some(no_time.clone());
        let v = based_on(&judge(&catalog, Some(&gh)), Some(&source));
        assert_eq!(v.facts.source_version_at, None, "文件记录没有那一刻 ⇒ 未知");
    }

    fn github() -> SourceIdentity {
        crate::runtime::source_identity::parse_identity("https://github.com/o/r/tree/main").unwrap()
    }

    fn gitee() -> SourceIdentity {
        crate::runtime::source_identity::parse_identity("https://gitee.com/o/r/tree/main").unwrap()
    }

    fn judge<'a>(catalog: &'a Catalog, cloud: Option<&'a SourceIdentity>) -> Judge<'a> {
        Judge {
            catalog,
            cloud,
            space: "unconfigured",
        }
    }

    fn dev_judge<'a>(catalog: &'a Catalog, cloud: Option<&'a SourceIdentity>) -> Judge<'a> {
        Judge {
            catalog,
            cloud,
            space: "development",
        }
    }

    /// 老测试只关心"这一份当初从哪个源来"：包一条等价于下载件的来路账，
    /// 其余四格留空（判定不看它们）。
    fn record_of(r: &SourceRef) -> SourceProvenance {
        SourceProvenance {
            schema: 1,
            origin: None,
            history: vec![r.clone()],
            ..SourceProvenance::default()
        }
    }

    #[test]
    fn dev_snapshot_rebind_requires_matching_body_and_old_digest() {
        let body = "[toolhead]\noffset_x = 1.0\n";
        let body_sha = source_record::sha256_hex(body);
        let full = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        let dev_rev = format!("dev-rev-{full}");
        let old = SourceRef {
            file: Some("delivery/mkp/presets/A1-standard.toml".to_owned()),
            sha256: Some(body_sha.clone()),
            catalog: Some("support-ease".to_owned()),
            identity_kind: Some("mkp-dev".to_owned()),
            dev_rev: Some("dev-rev-3875878dc706".to_owned()),
            ..SourceRef::default()
        };
        let text = preset::provenance::write(body, &record_of(&old));

        let rebound = super::rebind_dev_snapshot_text(&text, Some(&dev_rev), Some(&body_sha))
            .expect("摘要身份 + 正文一致 ⇒ 可重绑");
        let prov = source_record::parse(&rebound).expect("重绑后仍可解析");
        assert_eq!(prov.history.len(), 2, "旧履历保留，追加一条");
        assert_eq!(prov.history[0].dev_rev, old.dev_rev, "旧条目不改");
        let newest = prov.latest_version().unwrap();
        assert_eq!(newest.dev_rev.as_deref(), Some(dev_rev.as_str()));
        assert_eq!(newest.snapshot_sha.as_deref(), Some(full));
        assert_eq!(
            crate::runtime::provenance::strip_for_compare(&rebound),
            body,
            "正文逐字节不变"
        );

        assert!(
            super::rebind_dev_snapshot_text(&text, Some("dev-rev-3875878dc706"), Some(&body_sha))
                .is_none(),
            "目录不是完整 SHA ⇒ 拒绝"
        );
        assert!(
            super::rebind_dev_snapshot_text(&text, Some(&dev_rev), Some("wrong")).is_none(),
            "正文不匹配 ⇒ 拒绝"
        );
    }

    #[test]
    fn own_attribution_short_circuits_even_a_current_version() {
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端第一版")]);
        stamp(&mut catalog, 42);
        let gh = github();
        let mut source = record_of(&source_at(42, "云端第一版"));
        assert_eq!(
            source_verdict(&judge(&catalog, Some(&gh)), Some(&source), Some(&gh)).based_on,
            BasedOn::Current,
            "起始状态：这一份就是当前版"
        );

        source.own_attribution = true;
        source.source_machine = Some("A1_MINI".to_owned());
        source.source_variant = Some("FAST260326".to_owned());
        let v = source_verdict(&judge(&catalog, Some(&gh)), Some(&source), Some(&gh));
        assert_eq!(v.based_on, BasedOn::OwnAttribution);
        assert_eq!(v.based_on.as_str(), "own_attribution");
        assert!(!v.based_on.allows_update(), "改过归属不给更新");
        assert_eq!(v.facts.source_machine.as_deref(), Some("A1_MINI"));
        assert_eq!(v.facts.source_variant.as_deref(), Some("FAST260326"));
    }

    #[test]
    fn setting_attribution_only_rewrites_header_and_keeps_legacy_marker() {
        let user = tempfile::tempdir().unwrap();
        let rel = "presets-local/A1.toml";
        let body = "# machine: A1_MINI\n# variant: FAST260326\n[toolhead]\noffset_x = -1\n";
        let with_source = source_record::commit_text(body, "mkp/presets/A1.toml");
        write(user.path(), rel, &with_source);

        set_machine_variant(user.path(), rel, "P1S", "FAST").unwrap();
        let text = read_text(user.path(), rel).unwrap();
        assert!(text.contains("# machine: P1S"));
        assert!(text.contains("# variant: FAST"));
        let prov = source_record::parse(&text).unwrap();
        assert!(!prov.own_attribution, "新改归属不再写永久脱离标记");
        assert_eq!(
            prov.origin.and_then(|o| o.file).as_deref(),
            Some("mkp/presets/A1.toml")
        );
        assert!(
            source_record::strip_for_compare(&text).contains("offset_x = -1"),
            "正文一个字节不动"
        );

        /* 旧文件已有脱离标记：只读保留，编辑/保存不能把它抹掉 */
        let legacy =
            source_record::mark_own_attribution(&with_source, Some("A1_MINI"), Some("FAST260326"));
        write(user.path(), rel, &legacy);
        set_machine_variant(user.path(), rel, "A1_MINI", "FAST260326").unwrap();
        let again = source_record::parse(&read_text(user.path(), rel).unwrap()).unwrap();
        assert!(again.own_attribution, "旧脱离标记只读兼容、不清除");
        assert_eq!(again.source_machine.as_deref(), Some("A1_MINI"));
        assert_eq!(again.source_variant.as_deref(), Some("FAST260326"));

        save_back(
            user.path(),
            rel,
            "# machine: A1_MINI\n# variant: FAST260326\n[toolhead]\noffset_x = -2\n",
        )
        .unwrap();
        let after_save = source_record::parse(&read_text(user.path(), rel).unwrap()).unwrap();
        assert!(after_save.own_attribution, "保存正文不能丢旧脱离标记");
    }

    /// 判定只认文件尾：测试把身份补进 `[mkp_source]` 的 origin（真实文件就是这么写的），
    /// 不再拿旧覆盖式 `run/provenance.json` 账本兜底。
    fn source_verdict(
        judge: &Judge<'_>,
        source: Option<&SourceProvenance>,
        id: Option<&SourceIdentity>,
    ) -> Verdict {
        let owned = source.map(|p| {
            let mut p = p.clone();
            if p.origin.is_none() {
                if let Some(id) = id {
                    p.origin = Some(SourceRef {
                        kind: Some("download".to_owned()),
                        platform: Some(id.platform.clone()),
                        repo: Some(id.repo.clone()),
                        branch: Some(id.git_ref.clone()),
                        ..SourceRef::default()
                    });
                }
            }
            p
        });
        based_on(judge, owned.as_ref())
    }

    /// ★ **老形状的 `based_on` 认不出就是认不出**（2026-10-04 作者裁决：**不引兼容层**）。
    ///
    /// 两次改名（2026-10-04 发布根基准：`mkp/…` → `dist/…`；2026-10-05 寻址改造：
    /// `dist/…` → `delivery/…`）都不改写老来源记录。老用户文件里那三行记的仍是旧值 ——
    /// **不为它写改写规则**（不按文件名回填、不做前缀映射）：认不出就落 `Unknown`
    /// （"说不出新旧"），绝不能猜出一份云端然后声称它是最新版或过期版。
    ///
    /// 老文件一个字节都不动，照旧能读、能改、能应用 —— 掉的只是「基于哪一版」那句判断。
    /// 这条判据钉的就是"不伪造"：下面这份来源记录的摘要**与新目录里那一份完全相同**，
    /// 只因路径形状是旧的，答案也必须是 `Unknown`。
    #[test]
    fn an_old_shaped_based_on_is_unverified_and_never_guessed() {
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", "云端")]);
        stamp(&mut catalog, 43);
        let old = SourceRef {
            file: Some("mkp/presets/A1-standard.toml".to_owned()),
            // 摘要与目录里那一份**逐字节相同** —— 所以唯一能让答案"说不清"的
            // 就是"路径形状对不上"，而不是"字节变了"
            sha256: Some(source_record::sha256_hex("云端")),
            ..Default::default()
        };
        let gh = github();
        let judge = judge(&catalog, Some(&gh));
        assert_eq!(
            source_verdict(&judge, Some(&record_of(&old)), Some(&gh)).based_on,
            BasedOn::Unverified,
            "老形状的 based_on 不许被猜成 Current / Outdated"
        );
        // 2026-10-05 的第二次改名同理：`dist/…` 形状也落 Unverified（不迁移、不猜）
        let dist_shaped = SourceRef {
            file: Some("dist/mkp/presets/A1-standard.toml".to_owned()),
            ..old.clone()
        };
        assert_eq!(
            source_verdict(&judge, Some(&record_of(&dist_shaped)), Some(&gh)).based_on,
            BasedOn::Unverified,
            "上一代形状（dist/…）同样不猜"
        );
        assert!(
            source_file_in(&catalog, Some(&record_of(&old))).is_none(),
            "认不出就是认不出 —— 不回填一份云端给它"
        );
    }

    /// 来源记录住在**尾部**（2026-11-04 迁过去）：头再大也读得到；
    /// 反过来，**只有头注释 `# based_on*` 的旧文件读不出记录** —— 那是破坏性重构的代价，
    /// 界面照实说「来源未知」，不猜。
    #[test]
    fn provenance_is_read_from_the_tail_not_the_head() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("tail.toml");
        let body = format!("# machine: A1\n[toolhead]\n{}\n", "x".repeat(4 * 1024));
        let with_tail = source_record::commit_text(&body, "mkp/presets/A1-standard.toml");
        crate::fsx::atomic::atomic_write(&path, with_tail.as_bytes()).unwrap();
        assert!(
            source_of_file(&path).is_some(),
            "记录在尾部，正文多大都读得到"
        );

        /* 旧形状：只有头注释，没有尾部记录 ⇒ 读不出来（旧副本来源退回未知） */
        let legacy = root.path().join("legacy.toml");
        let old = format!("# based_on: mkp/presets/A1-standard.toml\n{body}");
        crate::fsx::atomic::atomic_write(&legacy, old.as_bytes()).unwrap();
        assert!(
            source_of_file(&legacy).is_none(),
            "旧的头注释不再被读取 —— 不许把 based_on 头当成来源记录"
        );
    }

    /// 不是文本 / 读不出来 ⇒ 没有来源记录（**不是错误**：来源记录是附加信息）
    #[test]
    fn an_unreadable_head_is_just_no_provenance() {
        let root = tempfile::tempdir().unwrap();
        assert!(source_of_file(&root.path().join("根本没有这个文件")).is_none());
    }

    /// 读正文只认用户自己那一格：别的地方（`exports/`、`../`）一概不碰
    #[test]
    fn only_the_mine_subdir_is_readable() {
        assert!(check_local_prefix("presets-local/A1.toml").is_ok());
        assert!(check_local_prefix("exports/report.md").is_err());
        assert!(
            check_local_prefix("presets-local").is_err(),
            "目录本身不是一份文件"
        );
        assert!(check_local_prefix("../secret.toml").is_err());
        assert!(check_local_prefix("presets-local/../../secret.toml").is_err());
    }

    /* ---------- 第九层：文件级检查（能读 + UTF-8 + TOML 语法；语义不在这里判） ---------- */

    /// 语法坏的那一份：**列出来、照实说读不出来**（不藏起来，也不画成正常），
    /// 原因要指得出是哪一行 —— 用户照着去修
    #[test]
    fn a_broken_toml_shows_up_as_unreadable() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/好的.toml", VALID_TOML);
        write(
            root.path(),
            "presets-local/坏的.toml",
            "[toolhead]\noffset_x = (1",
        );

        let got = local_files(root.path());
        let good = got.iter().find(|f| f.file_name == "好的.toml").unwrap();
        assert_eq!(good.state, Some(LocalState::Ok));
        let broken = got.iter().find(|f| f.file_name == "坏的.toml").unwrap();
        assert_eq!(broken.state, Some(LocalState::Unreadable));
        let why = broken.state_detail.as_deref().unwrap_or_default();
        assert!(why.contains("第 2 行"), "原因要说得出在哪一行：{why}");
    }

    /// 非 UTF-8 的那一份：也是"读不出来"（不是"没来源记录"那种附加信息的缺 —— 这份是用不了）
    #[test]
    fn a_non_utf8_file_is_unreadable_too() {
        let root = tempfile::tempdir().unwrap();
        crate::fsx::atomic::atomic_write(
            &root.path().join("presets-local/二进制的.toml"),
            &[0xff, 0xfe, 0x00, 0x01],
        )
        .unwrap();

        let got = local_files(root.path());
        assert_eq!(got[0].state, Some(LocalState::Unreadable));
        assert!(got[0]
            .state_detail
            .as_deref()
            .unwrap_or_default()
            .contains("UTF-8"));
    }

    /// 符号链接**指向用户根外面**：认得出名字，但**一个字节都不读**（来源记录也不读），
    /// 状态是"读不出来"并说清为什么；根**内**的链接不算逃逸，照常能用
    #[cfg(unix)]
    #[test]
    fn an_escaping_symlink_is_never_read() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(
            outside.path(),
            "别人的.toml",
            "# based_on: delivery/mkp/presets/别人的.toml\n[toolhead]\noffset_x = 1.0\n",
        );
        std::fs::create_dir_all(root.path().join("presets-local")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("别人的.toml"),
            root.path().join("presets-local/跑出去.toml"),
        )
        .unwrap();
        write(root.path(), "presets-local/真的在的.toml", VALID_TOML);
        std::os::unix::fs::symlink(
            root.path().join("presets-local/真的在的.toml"),
            root.path().join("presets-local/指回自己.toml"),
        )
        .unwrap();

        let got = local_files(root.path());
        let escaping = got.iter().find(|f| f.file_name == "跑出去.toml").unwrap();
        assert_eq!(escaping.state, Some(LocalState::Unreadable));
        assert!(
            escaping
                .state_detail
                .as_deref()
                .unwrap_or_default()
                .contains("外面"),
            "原因要说清它指向外面"
        );
        assert_eq!(
            escaping.source, None,
            "根外的头一个字节都不读（来源记录也不许读出来）"
        );

        let inside = got.iter().find(|f| f.file_name == "指回自己.toml").unwrap();
        assert_eq!(inside.state, Some(LocalState::Ok), "根内链接照常能用");
        assert_eq!(
            inside.source, None,
            "那份没有来源记录，链接也变不出来源记录来"
        );
    }

    /// 应用 / 编辑那一道读：坏 TOML 被拦下（带着原因），但**看正文照旧**读得出来
    /// （用户要能看着它去修）
    #[test]
    fn read_preset_text_blocks_the_broken_one_but_viewing_still_works() {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "presets-local/坏的.toml",
            "[toolhead]\noffset_x = (1",
        );
        write(root.path(), "presets-local/好的.toml", VALID_TOML);

        let ok = read_preset_text(root.path(), "presets-local/好的.toml").unwrap();
        assert_eq!(ok, VALID_TOML);

        let err = read_preset_text(root.path(), "presets-local/坏的.toml").unwrap_err();
        assert_eq!(err.code, crate::error::ErrorCode::Corrupted);
        assert!(err.message.contains("读不出来"), "{}", err.message);
        assert!(
            err.message.contains("不能应用、也不能改"),
            "要说清这一份现在用不了：{}",
            err.message
        );

        assert_eq!(
            read_text(root.path(), "presets-local/坏的.toml").unwrap(),
            "[toolhead]\noffset_x = (1",
            "看正文不是\"用\"：坏文件也要读得出来，用户才能看着它去修"
        );
    }

    /// **不拿 SHA 说话**：用户在外面改过一轮（字节全变了），只要还是能读的 TOML，
    /// 照常通过 —— 第九层检的不是"和当初一样"，是"现在还能不能用"
    #[test]
    fn an_external_edit_that_still_parses_is_fine() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/本地.toml", VALID_TOML);
        /* 拿别处的编辑器改过：改内容、写回（字节与上一行完全不同） */
        write(
            root.path(),
            "presets-local/本地.toml",
            "[wiping]\nspeed = 80\n",
        );

        let got = local_files(root.path());
        assert_eq!(got[0].state, Some(LocalState::Ok));
        assert!(read_preset_text(root.path(), "presets-local/本地.toml").is_ok());
    }

    /* ---------- 第十层：改名 / 删除（只动名字或删掉，不动字节） ---------- */

    /// 改名：**字节一个不动**（来源记录原样），旧名字没了、新名字在；
    /// 子目录里的那份改完还在同一个子目录
    #[test]
    fn renaming_keeps_the_bytes_and_the_lineage() {
        let root = tempfile::tempdir().unwrap();
        let with_lineage = "# based_on: mkp/presets/A1-standard.toml\n[toolhead]\noffset_x = 1.0\n";
        write(root.path(), "presets-local/本地 A1.toml", with_lineage);
        let before = format!(
            "{:?}",
            source_of_file(&root.path().join("presets-local/本地 A1.toml"))
        );

        let done =
            rename_file(root.path(), "presets-local/本地 A1.toml", "A1-高速版.toml").unwrap();
        assert_eq!(done.path, "presets-local/A1-高速版.toml");
        assert_eq!(done.file_name, "A1-高速版.toml");
        assert!(
            !root.path().join("presets-local/本地 A1.toml").exists(),
            "旧名字那边不该还在"
        );
        let new_path = root.path().join("presets-local/A1-高速版.toml");
        assert_eq!(
            std::fs::read(&new_path).unwrap(),
            with_lineage.as_bytes(),
            "字节一个不动"
        );
        assert_eq!(
            format!("{:?}", source_of_file(&new_path)),
            before,
            "来源记录跟着文件走，改名动不了它"
        );

        /* 子目录里的那份：改完还在同一个子目录 */
        write(root.path(), "presets-local/另存.toml", VALID_TOML);
        let done = rename_file(root.path(), "presets-local/另存.toml", "另存-2.toml").unwrap();
        assert_eq!(done.path, "presets-local/另存-2.toml");
    }

    /*
     * 改名不改类别：换后缀被拒；`.` / `..` / 空名字被拒；拒了之后原文件原地不动。
     * ★ 带路径分隔符 2026-10-20 起**不再拒** —— 剔掉那些字符照落
     *   （作者：「改名有限制…… 不要失败，可以自动截断」）。
     */
    #[test]
    fn renaming_refuses_a_name_that_changes_the_kind_but_strips_a_path() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);

        for bad in ["A1.json", "A1", "A1.TOMLX", "..", "  "] {
            let e = rename_file(root.path(), "presets-local/A1.toml", bad).unwrap_err();
            assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument, "{bad}");
        }
        assert!(
            root.path().join("presets-local/A1.toml").exists(),
            "拒了之后原文件必须还在原地"
        );

        /*
         * 名字里的路径分隔符**剔掉**（它是非法字符，不是目录）——
         * "只换名字、不换目录"那条规矩一条没动。
         */
        let done = rename_file(root.path(), "presets-local/A1.toml", "子目录/A1.toml").unwrap();
        assert_eq!(
            done.file_name, "子目录A1.toml",
            "剔掉分隔符，剩下的还是名字"
        );
        assert!(done.adjusted, "修过了要照实报 —— 界面那一句话靠它");
        assert!(root.path().join("presets-local/子目录A1.toml").is_file());
        assert!(
            !root.path().join("presets-local/A1.toml").exists(),
            "原文件已经改名（改名不复制）"
        );
    }

    /// **不覆盖**：落点已经有东西就拒绝，被撞的那份一个字节没动
    #[test]
    fn renaming_never_overwrites() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        write(
            root.path(),
            "presets-local/B1.toml",
            "[wiping]\nspeed = 80\n",
        );

        let e = rename_file(root.path(), "presets-local/A1.toml", "B1.toml").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
        assert!(e.message.contains("不覆盖"), "{}", e.message);
        assert_eq!(
            std::fs::read(root.path().join("presets-local/B1.toml")).unwrap(),
            "[wiping]\nspeed = 80\n".as_bytes(),
            "被撞的那份一个字节没动"
        );
        assert!(root.path().join("presets-local/A1.toml").exists());
    }

    /// 改成同一个名字（前后空白去掉之后一样）：原地不动，不报错
    #[test]
    fn renaming_to_the_same_name_is_a_no_op() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        let done = rename_file(root.path(), "presets-local/A1.toml", " A1.toml ").unwrap();
        assert_eq!(done.path, "presets-local/A1.toml");
        assert_eq!(
            std::fs::read(root.path().join("presets-local/A1.toml")).unwrap(),
            VALID_TOML.as_bytes()
        );
    }

    /// 删除是**真删除**：文件不在了，而且没有多出旁的东西（没有垃圾桶、没有归档）
    #[test]
    fn deleting_really_deletes() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);

        delete_file(root.path(), "presets-local/A1.toml").unwrap();
        assert!(!root.path().join("presets-local/A1.toml").exists());
        let left: Vec<String> = std::fs::read_dir(root.path().join("presets-local"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(left.is_empty(), "删掉就是删掉，不留档：{left:?}");
    }

    /// **正在使用也照删**（作者裁决 2026-10-06：一切皆可删）—— 文件层不碰状态：
    /// 使用中指针的撤下是调用方（ipc）的事，这一层只保证文件本身删得掉
    #[test]
    fn deleting_works_even_while_it_is_the_active_one() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        crate::runtime::app_state::set_active_local(
            root.path(),
            "presets-local/A1.toml",
            "sha",
            None,
        )
        .unwrap();

        delete_file(root.path(), "presets-local/A1.toml").unwrap();
        assert!(!root.path().join("presets-local/A1.toml").exists());
    }

    /// **有草稿也照删** —— 草稿的丢弃同样是调用方（ipc）的事，文件层只管文件
    #[test]
    fn deleting_works_even_while_a_draft_is_open() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        crate::runtime::app_state::set_draft(
            root.path(),
            &crate::runtime::state::DraftSubject::local("A1.toml", "presets-local/A1.toml"),
            "sha",
            "正文",
        )
        .unwrap();

        delete_file(root.path(), "presets-local/A1.toml").unwrap();
        assert!(!root.path().join("presets-local/A1.toml").exists());
    }

    /// 删除和改名一样只在 `presets-local/` 那一格里：越界路径一概拒
    #[test]
    fn deleting_stays_in_the_mine_dir() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "exports/别动我.txt", "x");
        assert!(delete_file(root.path(), "exports/别动我.txt").is_err());
        assert!(delete_file(root.path(), "../外面.txt").is_err());
        assert!(root.path().join("exports/别动我.txt").exists());
    }

    /* ---------- 第十一层：另存为一份新的（本地文件 → 本地文件，字节复制） ---------- */

    /// 复制是**字节复制**：新文件与原来那份逐字节相同（内容与来源记录原样带过去）、
    /// 原文件不动；子目录里的那份复制出来还在同一个子目录
    #[test]
    fn copying_keeps_the_bytes_and_the_lineage() {
        let root = tempfile::tempdir().unwrap();
        let with_lineage = "# based_on: mkp/presets/A1-standard.toml\n[toolhead]\noffset_x = 1.0\n";
        write(root.path(), "presets-local/本地 A1.toml", with_lineage);

        let done = copy_as_new(
            root.path(),
            "presets-local/本地 A1.toml",
            "本地 A1-第二份.toml",
        )
        .unwrap();
        assert_eq!(done.path, "presets-local/本地 A1-第二份.toml");
        assert_eq!(done.file_name, "本地 A1-第二份.toml");
        let new_path = root.path().join("presets-local/本地 A1-第二份.toml");
        assert_eq!(
            std::fs::read(&new_path).unwrap(),
            with_lineage.as_bytes(),
            "字节复制：内容与来源记录一个字节不差"
        );
        assert_eq!(
            std::fs::read(root.path().join("presets-local/本地 A1.toml")).unwrap(),
            with_lineage.as_bytes(),
            "原文件一个字节不动"
        );
        assert_eq!(
            format!("{:?}", source_of_file(&new_path)),
            format!(
                "{:?}",
                source_of_file(&root.path().join("presets-local/本地 A1.toml"))
            ),
            "来源记录原样带过去（不重算）"
        );

        /* 子目录里的那份：复制出来还在同一个子目录 */
        write(root.path(), "presets-local/另存.toml", VALID_TOML);
        let done = copy_as_new(root.path(), "presets-local/另存.toml", "另存-副本.toml").unwrap();
        assert_eq!(done.path, "presets-local/另存-副本.toml");
    }

    /*
     * 复制与改名同一套名字门槛：**换后缀 / `.` / `..` / 空**全拒（那几档没有可修的东西）。
     * ★ 带路径分隔符与超长 2026-10-20 起**不再拒** —— 剔字符 / 截到上限照落。
     */
    #[test]
    fn copying_uses_the_same_name_gate() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        for bad in ["A1.json", "..", "  "] {
            assert!(
                copy_as_new(root.path(), "presets-local/A1.toml", bad).is_err(),
                "{bad} 这种名字该被拒"
            );
        }
        /*
         * 原件名本来就长的时候 `<原名> copy.toml` 会超过 255 字节 —— 那一档
         * **不许让复制失败**（界面照 `adjusted` 说一句"截短了一点"）。
         */
        let long = format!("{}.toml", "a".repeat(300));
        let done = copy_as_new(root.path(), "presets-local/A1.toml", &long).unwrap();
        assert_eq!(done.file_name.len(), NAME_MAX_BYTES, "卡在上限");
        assert!(done.file_name.ends_with(".toml"), "后缀一个字节都不动");
        assert!(done.adjusted, "截过了要照实报");
    }

    /// **不覆盖**（目标已有就拒，被撞的那份与源都一个字节没动）；
    /// **也不自动改名**（名字和原来一样也拒 —— 复制要起个不同的名字）
    #[test]
    fn copying_never_overwrites_and_never_renames_itself() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        write(
            root.path(),
            "presets-local/B1.toml",
            "[wiping]\nspeed = 80\n",
        );

        let e = copy_as_new(root.path(), "presets-local/A1.toml", "B1.toml").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
        assert!(e.message.contains("不覆盖"), "{}", e.message);
        assert_eq!(
            std::fs::read(root.path().join("presets-local/B1.toml")).unwrap(),
            "[wiping]\nspeed = 80\n".as_bytes(),
            "被撞的那份一个字节没动"
        );
        assert_eq!(
            std::fs::read(root.path().join("presets-local/A1.toml")).unwrap(),
            VALID_TOML.as_bytes()
        );

        let e = copy_as_new(root.path(), "presets-local/A1.toml", "A1.toml").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
        assert!(e.message.contains("不同的名字"), "{}", e.message);
    }

    /// 复制**一个状态都不碰**：使用中指针还是指着原来那份、草稿也还在原来那份上；
    /// 新文件不会自称"使用中"，也没有跟着冒出一张草稿
    #[test]
    fn copying_touches_no_state_at_all() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/A1.toml", VALID_TOML);
        let active = crate::runtime::app_state::set_active_local(
            root.path(),
            "presets-local/A1.toml",
            "sha",
            None,
        )
        .unwrap();
        let subject =
            crate::runtime::state::DraftSubject::local("A1.toml", "presets-local/A1.toml");
        crate::runtime::app_state::set_draft(root.path(), &subject, "sha", "改到一半").unwrap();

        copy_as_new(root.path(), "presets-local/A1.toml", "A1-第二份.toml").unwrap();

        let after_active = crate::runtime::app_state::active_preset(root.path())
            .unwrap()
            .unwrap();
        assert_eq!(
            after_active.path.as_deref(),
            Some("presets-local/A1.toml"),
            "使用中没动"
        );
        assert_eq!(after_active.file_name, active.file_name);
        let after_draft = crate::runtime::app_state::draft(root.path())
            .unwrap()
            .unwrap();
        assert_eq!(
            after_draft.path.as_deref(),
            Some("presets-local/A1.toml"),
            "草稿没被迁移"
        );
        assert_eq!(after_draft.text, "改到一半");
    }

    /// 复制的对象是**文件**，不是"能被读成 TOML 的文本"：二进制那份照样原样复制
    /// （与改名 / 删除同族：纯文件操作，不设内容门槛）
    #[test]
    fn copying_does_not_require_readable_text() {
        let root = tempfile::tempdir().unwrap();
        crate::fsx::atomic::atomic_write(
            &root.path().join("presets-local/二进制的.toml"),
            &[0xff, 0xfe, 0x00, 0x01],
        )
        .unwrap();

        let done = copy_as_new(
            root.path(),
            "presets-local/二进制的.toml",
            "二进制的-副本.toml",
        )
        .unwrap();
        assert_eq!(
            std::fs::read(root.path().join(&done.path)).unwrap(),
            &[0xff, 0xfe, 0x00, 0x01]
        );
    }

    /// 复制和改名一样只在 `presets-local/` 那一格里：越界路径一概拒
    #[test]
    fn copying_stays_in_the_mine_dir() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "exports/别动我.txt", "x");
        assert!(copy_as_new(root.path(), "exports/别动我.txt", "副本.txt").is_err());
        assert!(copy_as_new(root.path(), "../外面.txt", "副本.txt").is_err());
    }

    /* ---------- 另存为我的预设：save_cloud_as_new（2026-10-08 资源库改判） ---------- */

    /// 正路：云端那一份另存成本地这份 —— 云端原文 + 尾部来源记录（`file` 指向来源
    /// 交付文件）；落点用**用户起的名字**（不自动加日期、也不自动编号）
    #[test]
    fn saving_official_as_new_writes_a_copy_with_provenance() {
        let user = tempfile::tempdir().unwrap();
        let file = entry_bytes("A1-standard.toml", "涂胶宽度 = 1.0\n");

        let done = save_cloud_as_new(
            user.path(),
            &file,
            "涂胶宽度 = 1.0\n",
            "本地 A1 标准版.toml",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(done.path, "presets-local/本地 A1 标准版.toml");

        let text = String::from_utf8(std::fs::read(user.path().join(&done.path)).unwrap()).unwrap();
        let prov = source_record::parse(&text).expect("另存出来的必须有来源记录");
        let latest = prov.latest_version().expect("有一条来源版本");
        assert_eq!(
            latest.file.as_deref(),
            Some("delivery/mkp/presets/A1-standard.toml"),
            "来源要指向那份交付文件：{text}"
        );
        assert!(
            latest.sha256.is_some(),
            "摘要那一格也要在（判「云端变了没有」靠它）：{text}"
        );
        assert!(
            text.contains("涂胶宽度 = 1.0"),
            "云端原文要原样在副本里：{text}"
        );
    }

    /// 撞名就拒：不覆盖、也不自动改名（名字由用户自己换）
    #[test]
    fn saving_official_as_new_refuses_an_existing_name() {
        let user = tempfile::tempdir().unwrap();
        write(user.path(), "presets-local/已经在了.toml", "别动我\n");
        let file = entry_bytes("A1-standard.toml", "涂胶宽度 = 1.0\n");

        let e = save_cloud_as_new(
            user.path(),
            &file,
            "涂胶宽度 = 1.0\n",
            "已经在了.toml",
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(e.message.contains("换个名字"), "{}", e.message);
        assert_eq!(
            String::from_utf8(
                std::fs::read(user.path().join("presets-local/已经在了.toml")).unwrap()
            )
            .unwrap(),
            "别动我\n",
            "已经在盘上的那一份一个字节都不能动"
        );
    }

    /*
     * 名字过的是与改名 / 另存同一道门槛：**不许空、后缀保持原样**（那两档真的没有
     * 可修的东西）。★ 带路径分隔符 2026-10-20 起**不再拒** —— 剔掉照落。
     */
    #[test]
    fn saving_official_as_new_checks_the_new_name() {
        let user = tempfile::tempdir().unwrap();
        let file = entry_bytes("A1-standard.toml", "涂胶宽度 = 1.0\n");
        assert!(save_cloud_as_new(
            user.path(),
            &file,
            "涂胶宽度 = 1.0\n",
            "  ",
            None,
            None,
            None
        )
        .is_err());
        assert!(
            save_cloud_as_new(
                user.path(),
                &file,
                "涂胶宽度 = 1.0\n",
                "别的.txt",
                None,
                None,
                None
            )
            .is_err(),
            "后缀不许换"
        );
        /* 路径分隔符剔掉照落 —— 落点仍在 presets-local/ 里（那些字符不是目录） */
        let done = save_cloud_as_new(
            user.path(),
            &file,
            "涂胶宽度 = 1.0\n",
            "../外面.toml",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(done.file_name, "..外面.toml", "剔掉那两个分隔符");
        assert!(done.adjusted);
    }

    /// **分支隔离**：落子目录时文件真的在 `presets-local/<分支>/` 里；
    /// 两个分支的同名文件互不冲突（各自一份，谁也没盖掉谁）
    #[test]
    fn saving_official_as_new_can_land_in_a_branch_folder() {
        let user = tempfile::tempdir().unwrap();
        let file = entry_bytes("A1-standard.toml", "涂胶宽度 = 1.0\n");

        let main = save_cloud_as_new_in(
            user.path(),
            Some("main"),
            &file,
            "涂胶宽度 = 1.0\n",
            "A1-standard.toml",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(main.path, "presets-local/main/A1-standard.toml");
        assert!(user.path().join(&main.path).is_file());

        /* 另一支放同名的那一份：不该被判成"已经有这份" */
        let delivery = save_cloud_as_new_in(
            user.path(),
            Some("delivery"),
            &file,
            "涂胶宽度 = 1.0\n",
            "A1-standard.toml",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(delivery.path, "presets-local/delivery/A1-standard.toml");
        assert!(user.path().join(&delivery.path).is_file());

        /* 同一支里再放一份同名 ⇒ 拒（分支内部的撞名规矩不变） */
        assert!(save_cloud_as_new_in(
            user.path(),
            Some("main"),
            &file,
            "涂胶宽度 = 1.0\n",
            "A1-standard.toml",
            None,
            None,
            None,
        )
        .is_err());
    }

    /// **身份由调用方给，写入侧不再自己读一次状态**。
    ///
    /// 这条钉的就是当年那个坏法：拿用户根去读 `<root>/run/app-state.json`，
    /// 永远读不到 ⇒ 记录里永远缺分支。现在同一个用户根、同一份字节：
    /// 传 `Some` 三格都在，传 `None` 一格都不写，与数据根里有没有配置无关。
    #[test]
    fn the_source_identity_is_given_by_the_caller() {
        let user = tempfile::tempdir().unwrap();
        let file = entry_bytes("A1-standard.toml", "涂胶宽度 = 1.0\n");
        let id = crate::runtime::source_identity::parse_identity(
            "https://gitee.com/MuCoreBenC/MKPSupportEase/raw/main/preset-data/production/delivery/source.json",
        )
        .unwrap();

        let with = save_cloud_as_new_in(
            user.path(),
            Some("main"),
            &file,
            "涂胶宽度 = 1.0\n",
            "有身份.toml",
            Some(&id),
            None,
            None,
        )
        .unwrap();
        let text = String::from_utf8(std::fs::read(user.path().join(&with.path)).unwrap()).unwrap();
        let origin = source_record::parse(&text).unwrap().origin.unwrap();
        assert_eq!(origin.platform.as_deref(), Some("gitee"));
        assert_eq!(origin.repo.as_deref(), Some("mucorebenc/mkpsupportease"));
        assert_eq!(origin.branch.as_deref(), Some("main"));

        let without = save_cloud_as_new_in(
            user.path(),
            None,
            &file,
            "涂胶宽度 = 1.0\n",
            "无身份.toml",
            None,
            None,
            None,
        )
        .unwrap();
        let text =
            String::from_utf8(std::fs::read(user.path().join(&without.path)).unwrap()).unwrap();
        let origin = source_record::parse(&text).unwrap().origin.unwrap();
        assert_eq!(
            (origin.platform, origin.repo, origin.branch),
            (None, None, None),
            "没有身份就一格都不许编"
        );
    }

    /// 只有 MKP 预设能另存成本地这份：切片器 profile（json）那类拒
    #[test]
    fn saving_official_as_new_refuses_non_presets() {
        let user = tempfile::tempdir().unwrap();
        let file = super::super::catalog::CatalogFile {
            kind: "bbs_profile".to_owned(),
            ..entry_bytes("MKPProcess.json", "{}")
        };
        let e =
            save_cloud_as_new(user.path(), &file, "{}", "本地.json", None, None, None).unwrap_err();
        assert!(e.message.contains("不是 MKP 预设"), "{}", e.message);
    }

    /// **一个状态都不碰**：使用中指针还是指着原来那份、草稿也还在原来那份上
    #[test]
    fn saving_official_as_new_touches_no_state_at_all() {
        let user = tempfile::tempdir().unwrap();
        write(user.path(), "presets-local/A1.toml", VALID_TOML);
        crate::runtime::app_state::set_active_local(
            user.path(),
            "presets-local/A1.toml",
            "sha",
            None,
        )
        .unwrap();
        let subject =
            crate::runtime::state::DraftSubject::local("A1.toml", "presets-local/A1.toml");
        crate::runtime::app_state::set_draft(user.path(), &subject, "sha", "改到一半").unwrap();

        let file = entry_bytes("A1-standard.toml", "涂胶宽度 = 1.0\n");
        save_cloud_as_new(
            user.path(),
            &file,
            "涂胶宽度 = 1.0\n",
            "新的一份.toml",
            None,
            None,
            None,
        )
        .unwrap();

        let after_active = crate::runtime::app_state::active_preset(user.path())
            .unwrap()
            .unwrap();
        assert_eq!(
            after_active.path.as_deref(),
            Some("presets-local/A1.toml"),
            "使用中没动"
        );
        let after_draft = crate::runtime::app_state::draft(user.path())
            .unwrap()
            .unwrap();
        assert_eq!(
            after_draft.path.as_deref(),
            Some("presets-local/A1.toml"),
            "草稿没被动过"
        );
        assert_eq!(after_draft.text, "改到一半");
    }

    /* ---------- 校准值：从工作副本正文里读（2026-10-08） ---------- */

    /// 真目录：校准读值要真的注册表（`toolhead.offset.x` → `offset_x` 这张映射在目录里）
    fn real_catalog() -> Catalog {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let repo = manifest.parent().expect("src-tauri 上面就是仓库根");
        super::super::catalog::Catalog::build_from_repo(repo).expect("目录构建不出来")
    }

    /// 三个偏移 + 限速都从**注册表派生的位置**读出来；整数写法（`offset_z = 4`）照收
    #[test]
    fn calibration_reads_axes_and_speed_from_the_registry() {
        let catalog = real_catalog();
        let text = "[toolhead]\noffset_x = -0.7\noffset_y = 26.3\noffset_z = 4\nspeed_limit = 70\n";
        let c = calibration_of(&catalog, text);
        assert_eq!(c.axes(), Some((-0.7, 26.3, 4.0)));
        assert_eq!(c.speed, Some(70.0));
    }

    /// 读不出来就是 `None` —— 不拿 0 充数（缺一个轴 = 整份 axes 不成立）
    #[test]
    fn calibration_is_none_when_values_are_not_there() {
        let catalog = real_catalog();
        let c = calibration_of(&catalog, "[toolhead]\noffset_x = 1\n");
        assert_eq!(c.axes(), None);
        assert_eq!(c.x, Some(1.0));
        assert_eq!(c.speed, None);

        let broken = calibration_of(&catalog, "[toolhead]\noffset_x = (1");
        assert_eq!(broken, Calibration::default(), "语法不对 ⇒ 全部未知");
    }

    /* ---------- 第十三层：在文件管理器里显示（只解析落点，窗口是系统的事） ---------- */

    /// 解析出来的是用户根里那个**绝对路径**；读不出来的那份也能显示（文件管理同族）；
    /// 子目录里的那份也认
    #[test]
    fn revealing_resolves_the_file_inside_the_user_root() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "presets-local/能读的.toml", VALID_TOML);
        write(
            root.path(),
            "presets-local/读不出的.toml",
            "[toolhead]\noffset_x = (1",
        );

        let target = reveal_target(root.path(), "presets-local/能读的.toml").unwrap();
        assert!(target.is_absolute(), "给系统的是绝对路径");
        assert!(target.ends_with("presets-local/能读的.toml"));
        /* 坏的那份照样显示 —— 打开文件夹不吃内容 */
        assert!(reveal_target(root.path(), "presets-local/读不出的.toml").is_ok());

        /* 子目录里的那份也认（用户可能自己分文件夹放） */
        write(root.path(), "presets-local/另存.toml", VALID_TOML);
        let nested = reveal_target(root.path(), "presets-local/另存.toml").unwrap();
        assert!(nested.ends_with("presets-local/另存.toml"));
    }

    /// 只认「本地文件」那一格：`exports/`、`../` 一概拒（与改名 / 删除同一道闸）
    #[test]
    fn revealing_stays_in_the_mine_dir() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "exports/别动我.txt", "x");
        assert!(reveal_target(root.path(), "exports/别动我.txt").is_err());
        assert!(reveal_target(root.path(), "../外面.toml").is_err());
    }

    /// 文件不在了（外面删的）就说找不到 —— 不去猜、不去别处找
    #[test]
    fn revealing_a_missing_file_says_so() {
        let root = tempfile::tempdir().unwrap();
        let e = reveal_target(root.path(), "presets-local/不存在.toml").unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::NotFound);
        assert!(e.message.contains("找不到"), "{}", e.message);
    }

    /* ---------- 归属派生：首页底账 / 预设表 / 本地副本共用一个口径 ---------- */

    #[test]
    fn custom_attribution_is_kept_as_written() {
        let catalog = catalog_with(vec![entry_bytes("A1-fast.toml", VALID_TOML)]);
        assert_eq!(
            canonical_owner(&catalog, Some("A1"), Some("test")),
            Some(("A1".to_owned(), "test".to_owned()))
        );
        assert_eq!(
            canonical_owner(&catalog, Some("my-machine"), Some("my-version")),
            Some(("my-machine".to_owned(), "my-version".to_owned()))
        );
    }

    #[test]
    fn known_attribution_uses_catalog_spelling() {
        let catalog = catalog_with(vec![entry_bytes("A1-fast.toml", VALID_TOML)]);
        assert_eq!(
            canonical_owner(&catalog, Some("a1"), Some("standard")),
            Some(("A1".to_owned(), "STANDARD".to_owned()))
        );
    }

    #[test]
    fn owner_of_path_reads_the_header() {
        let catalog = catalog_with(vec![entry_bytes("A1-fast.toml", VALID_TOML)]);
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "presets-local/mine.toml",
            "# machine: my-machine\n# variant: test\n[toolhead]\noffset_x = 1.0\n",
        );
        assert_eq!(
            owner_of_path(&catalog, root.path(), "presets-local/mine.toml"),
            (Some("my-machine".to_owned()), Some("test".to_owned()))
        );
        assert_eq!(
            owner_of_path(&catalog, root.path(), "presets-local/missing.toml"),
            (None, None)
        );
    }

    /// 别的资产发布更高版本，不得把当前资产判成「云端有新版本」。
    #[test]
    fn other_assets_newer_release_does_not_affect_this_asset() {
        let text = "云端当前版";
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", text)]);
        stamp(&mut catalog, 5);
        let mut other = catalog
            .asset_releases
            .first()
            .expect("至少一条发布")
            .clone();
        other.asset_key = "P1S/LITE".to_owned();
        other.tag = "preset-v0.0.6.6".to_owned();
        other.version = "0.0.6.6".to_owned();
        catalog.asset_releases.push(other);

        let gh = github();
        let unchanged = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source_at(5, text))),
            Some(&gh),
        );
        assert_eq!(
            unchanged.based_on,
            BasedOn::Current,
            "当前资产云端版本与本地一致、内容 SHA 一致 => Current"
        );

        /* 当前资产自己更高且字节不同 => Outdated（可更新） */
        let mut newer_bytes = catalog_with(vec![entry_bytes("A1-standard.toml", "云端新版")]);
        stamp(&mut newer_bytes, 6);
        let outdated = source_verdict(
            &judge(&newer_bytes, Some(&gh)),
            Some(&record_of(&source_at(5, text))),
            Some(&gh),
        );
        assert_eq!(outdated.based_on, BasedOn::Outdated);
    }

    #[test]
    fn slicer_date_versions_drive_update_by_date_not_semantic_priority() {
        use crate::runtime::asset_release::make_release;
        use crate::runtime::catalog::{kind, AssetKind, CatalogFile};

        let old_body = "旧切片器配置";
        let new_body = "新切片器配置";
        let old_sha = source_record::sha256_hex(old_body);
        let new_sha = source_record::sha256_hex(new_body);
        let file = CatalogFile {
            kind: kind::BBS_CONFIG.to_owned(),
            file_name: "SupportEASE A1 0.2.json".to_owned(),
            path: "assets/bbs/SupportEASE A1 0.2.json".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: String::new(),
            sha256: Some(new_sha.clone()),
            size: Some(new_body.len() as u64),
            ..Default::default()
        };
        let old_release = make_release(
            AssetKind::Slicer,
            "A1",
            "20261218",
            "slicer-20261218",
            "old",
            old_sha.clone(),
            "2026-12-18T00:00:00Z",
            None,
            None,
        );
        let new_release = make_release(
            AssetKind::Slicer,
            "SupportEASE A1 0.2.json",
            "20261219",
            "slicer-20261219",
            "new",
            new_sha,
            "2026-12-19T00:00:00Z",
            None,
            None,
        );
        let mut catalog = Catalog {
            catalog_schema: crate::runtime::catalog::CATALOG_SCHEMA,
            revision: "test".to_owned(),
            catalog_id: Some("support-ease".to_owned()),
            files: vec![file],
            asset_releases: vec![old_release, new_release],
            ..Default::default()
        };
        let source = SourceRef {
            file: Some("assets/bbs/SupportEASE A1 0.2.json".to_owned()),
            sha256: Some(old_sha),
            catalog: Some("support-ease".to_owned()),
            release_tag: Some("slicer-20261218".to_owned()),
            release_version: Some("20261218".to_owned()),
            ..SourceRef::default()
        };
        let gh = github();
        let verdict = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source)),
            Some(&gh),
        );
        assert_eq!(
            verdict.based_on,
            BasedOn::Outdated,
            "切片器日期版本按日期前进，不能被语义版本优先规则压住"
        );

        /* 云端还没有新日期版本时，旧来源仍是 Current */
        catalog.asset_releases.pop();
        catalog.files[0].sha256 = Some(source_record::sha256_hex(old_body));
        let current = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source)),
            Some(&gh),
        );
        assert_eq!(current.based_on, BasedOn::Current);
    }

    #[test]
    fn old_006_source_sees_new_0020_series_as_outdated_not_newer() {
        let old = "旧 0.0.6.5 正文";
        let new = "新 0.0.20.0 正文";
        let mut catalog = catalog_with(vec![entry_bytes("A1-standard.toml", new)]);
        stamp(&mut catalog, 5);
        let mut old_release = catalog.asset_releases.last().unwrap().clone();
        old_release.version = "0.0.6.5".to_owned();
        old_release.tag = "preset-v0.0.6.5".to_owned();
        old_release.sha256 = source_record::sha256_hex(old);
        catalog.asset_releases.push(old_release);
        let mut new_release = catalog.asset_releases.last().unwrap().clone();
        new_release.version = "0.0.20.0".to_owned();
        new_release.tag = "preset-v0.0.20.0".to_owned();
        new_release.sha256 = source_record::sha256_hex(new);
        catalog.asset_releases.push(new_release);

        let gh = github();
        let source = SourceRef {
            file: Some("delivery/mkp/presets/A1-standard.toml".to_owned()),
            sha256: Some(source_record::sha256_hex(old)),
            catalog: Some("support-ease".to_owned()),
            release_tag: Some("preset-v0.0.6.5".to_owned()),
            ..SourceRef::default()
        };
        let verdict = source_verdict(
            &judge(&catalog, Some(&gh)),
            Some(&record_of(&source)),
            Some(&gh),
        );
        assert_eq!(
            verdict.based_on,
            BasedOn::Outdated,
            "旧 0.0.6.x 来源在云端新增 0.0.20.x 后仍应判可更新，不能判云端比本机旧"
        );
    }
}
