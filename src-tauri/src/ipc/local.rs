//! 用户线的两条读：**用户自己的预设文件**（`<appDataDir>/user/presets-local/`）。
//!
//! 云端线的读在 [`crate::ipc::catalog`] 里（`mkp/` 下载区、`archive/` 归档区）；
//! 这一条是**另一条线**（总纲 §1③「预设 TOML 的一生」），两条不许混：
//! 云端原件不可变、用户修改另存、用户那份**永远不回写云端原件**。
//!
//! 写命令都在这一层（**都只写用户根**，云端原件与下载区一概不碰），分几路：
//!
//! - **取回交付预设**（`catalog::fetch_cloud_preset`，2026-10-09 改判）：按需取回交付预设原件，
//!   再把它落成 `presets-local/<原名>`（还没有的话）—— **用户只面对一份**；
//! - 编辑走 `begin_preset_edit`（**临时文件账**：AppState 的 draft 格，`run/app-state.json`）
//!   → `commit_preset_draft`（**写回我那份自己**，第八层：同一路径、不产生第二份）；
//! - 校准值也写进同一份工作副本（`save_preset_calibration`：按注册表定位改
//!   `toolhead.offset.x/y/z`，注释 / 键序 / 来源记录一个字节不动）。
//!
//! 第十层再加两条**管理**命令：`rename_local_preset`（只改名字，字节一个不动；正指着它的
//! 使用中指针与该份的草稿跟着改）与 `delete_local_preset`（**真删除** —— 没有垃圾桶、
//! 没有归档；正在使用 / 还有草稿的不给删，两道闸在 [`runtime::local::delete_file`]）。
//! 第十三层收尾一条 **外部管理**：`reveal_in_folder`（在 Finder / 资源管理器里选中这一份）
//! —— 之后复制 / 压缩 / 发人 / 备份都随用户，不经过 SupportEase 的业务逻辑。
//! 今天真机上这两条读多半返回空 —— **空是合法状态，不是错误**（用户一份都没另存过）。
//! 它在界面上就是本地表里那一半「本地文件」：看得见、认得出、看得了、也能改。

use std::collections::BTreeSet;

use postprocess::diag::messages;

use serde::Serialize;
use tauri::AppHandle;

use crate::error::AppError;
use crate::fsx::paths::internal_root;

use crate::ipc::{traced, traced_op};
use crate::runtime;
use crate::runtime::source_ledger::OriginKind;

/// 「基于云端哪一版」这个结论**摆事实**用的那几格（全部可空：不知道就说 `null`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalBasedOnFactsDto {
    /// 这份本地文件怎么来的：`download` / `copy` / `import` / `unknown`。没有记录 ⇒ `null`
    pub source_kind: Option<String>,
    /// 这份副本建的时候哪个源在生效（`github#owner/repo@ref` 那种规范化身份）
    pub source_ref: Option<String>,
    /// 来源的配方版本标记（`# release_time`，可能是版本号不是时刻）。
    /// **只做展示**：它是配方的写作日期，不是发布顺序。
    pub source_release: Option<String>,
    /// ★ **来源版本时间**：这份对应那个云端版本实际发布的时刻。
    /// 唯一来源 = 文件尾部来源记录里履历最后一条的 `at`。
    /// 没有记录 ⇒ `null`，界面写「未知」，**不许拿写盘记录 `generated_at` 顶**
    pub source_version_at: Option<String>,
    /// 来源那一版云端原文的 SHA-256（不是本地文件此刻的字节）
    pub source_sha256: Option<String>,
    /// 当前生效的源身份
    pub cloud_source: Option<String>,
    /// 当前这份目录的发布时刻（随包 bootstrap 目录没有）
    pub cloud_published_at: Option<String>,
    /// 当前云端这一份的原文摘要（目录登记的 sha256）—— 「更多」里与本地对照
    pub cloud_sha256: Option<String>,
    /// 来源记录里那条发布线。没有记录 ⇒ `null`
    pub source_catalog: Option<String>,
    /// 来源记录里那条线的第几号。没有记录 ⇒ `null`
    /// 来源记录的资产版本（如 `0.19.1.8`）—— 界面显示用它，不显示序号
    pub source_release_version: Option<String>,
    /// 发布身份类型（`mkp-formal` / `mkp-dev` / `mkp-test` / `slicer-*`）
    pub identity_kind: Option<String>,
    /// 开发快照身份 `dev-rev-<SHA>`；完整 SHA 参与校验，短 SHA 只展示
    pub dev_rev: Option<String>,
    /// 资产 Tag 的发布时间；开发快照没有发布时间 ⇒ `null`
    pub published_at: Option<String>,
    /// 旧摘要身份的本地副本可重绑到当前完整 SHA ⇒ `true`
    pub needs_dev_identity_rebind: bool,
    /// 当前目录的发布线（`catalog.catalogId`）。老目录 / 随包旧版 ⇒ `null`
    pub cloud_catalog: Option<String>,
    /// 当前目录是那条线的第几号（`catalog.正式 Tag`）
    /// `unverified` 时为什么说不清：`no_source_record` / `no_dev_identity` /
    /// `no_catalog_in_record` / `no_release_tag` / `catalog_without_identity` /
    /// `not_in_catalog` / `no_sha` / `no_source_identity`。其余档位是 `null`
    pub unverified_reason: Option<String>,
}

/// 旧内容身份：发布 + 来源字节（只作别名 / 过渡展示，不作为稳定身份键）
fn legacy_content_id_of(
    entry: &runtime::source_ledger::LocalProvenance,
    file_name: &str,
) -> String {
    let release = entry
        .release_tag
        .as_deref()
        .or(entry.dev_rev.as_deref())
        .unwrap_or("unknown");
    let sha = entry
        .source_sha256
        .as_deref()
        .or(entry.content_digest.as_deref())
        .unwrap_or("unknown");
    let asset = entry.cloud_file.as_deref().unwrap_or(file_name);
    crate::runtime::asset_release::content_id(
        crate::runtime::catalog::AssetKind::Mkp,
        asset,
        release,
        sha,
    )
}

/// 用户自己的一份文件（给界面看的形状）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPresetFileDto {
    /// 相对**用户根**的路径（`presets-local/A1-fast.toml`）—— 读正文 / 应用时把它交回来
    pub path: String,
    pub file_name: String,
    pub size: u64,
    /// 最后改动时刻（UTC epoch 秒）。界面自己转人话：默认构建不引时间库
    pub modified_unix: Option<u64>,
    /// **盘上这份自己的指纹**（整份字节的 SHA-256）—— 详情「本机指纹」那一格读它。
    /// 与来源记录里那两格（来源那一版 / 下载那一刻）不是一回事。读不出来 ⇒ `null`
    pub sha256: Option<String>,
    /// 文件头 `# generated_at:`：**这份字节什么时候写出来**。
    /// 不是发布时间、不是 mtime；缺行 ⇒ `null` → 界面写「未知」，不拿别的时刻顶。
    pub generated_at: Option<String>,
    /// 认得出是哪一类就给；**认不出是 `null`**（见 [`runtime::local::kind_of`]）。
    /// 界面上认不出的那一档**在任何类型档下都列** —— 不藏，也不替用户猜
    pub kind: Option<String>,
    /// 第九层的**文件级**状态：`ok` / `unreadable`；`null` = 不是预设候选（认不出是哪一类）。
    ///
    /// **它不判"是不是一份合法 MKP Preset"** —— 那是 Preset 语义（客户端不复制 schema，
    /// 见 [`runtime::local`] 模块头）。`unreadable` 在界面上说"文件无法读取"，
    /// **不许应用 / 编辑**；外部修改过但仍是能读的 TOML ⇒ 照常是 `ok`，**不因 SHA 报警**
    pub state: Option<String>,
    /// 用不了时的一句人话原因（可直接显示，比如"TOML 语法不对（第 3 行第 1 列）"）；
    /// 能用 / 不适用是 `null`
    pub state_detail: Option<String>,
    /// 它当初基于的云端那一版，和目录里**现在**这一版是什么关系：
    /// `current` / `outdated` / `newer` / `elsewhere` / `unknown`
    /// （见 [`runtime::local::BasedOn`]）。
    ///
    /// **它不判"这份文件好不好"**：用户自己那份从来不是坏文件；
    /// `outdated` 只说"同一个源的云端换版了，你这份是从旧版派生的"，
    /// `elsewhere` 说"这份与当前云端不是同一个源，谈不上新旧"（2026-10-27）。
    pub based_on: String,
    /// 用户改过机型 / 版本 ⇒ **永久脱离云端**：改回原值也不恢复比较。
    /// 与 `copiesFollowCloud` 开关无关；云端行不再认领这一份。
    pub own_attribution: bool,
    /// 原始云端归属（首次认领时定格）。当前归属读 `machine_id` / `version_id`；
    /// 没有来源记录就是 `null`（界面写「未知」，不编）。
    pub source_machine_id: Option<String>,
    pub source_version_id: Option<String>,
    /// 上面那个结论**摆事实**的那几格（详情面板直接显示，界面不重算）
    pub based_on_facts: LocalBasedOnFactsDto,
    /// 来源记录里记的来源（`delivery/mkp/presets/A1-standard.toml`）。没有来源记录是 `null`
    pub based_on_label: Option<String>,
    /// 建副本那一刻来源文件头的版本号（给人看的，形如 `2026-08-19 01:38:13`）
    pub based_on_release: Option<String>,
    /// 来源那份**现在**对应哪台机型 / 哪个版本（认不出留 `null`，界面不猜）
    pub based_on_machine_id: Option<String>,
    pub based_on_version_id: Option<String>,
    /// **这一份自己的归属**（文件头 `# machine:` / `# variant:` 两行，目录里
    /// 对得上才归一化到规范写法）；头里没写全就回落到来源那份
    /// （`based_on_machine_id` / `based_on_version_id`）。列表的机型 / 版本两列读它。
    ///
    /// 「改归属」（[`set_local_preset_machine_version`]）改的就是文件头那两行 ——
    /// 归属是文件自己的属性，随文件走。
    pub machine_id: Option<String>,
    pub version_id: Option<String>,
    /// 来路：`download` / `copy` / `import` / `unknown`。账上没记 ⇒ `null`
    /// （`unknown` 是"账是旧格式"那一档，界面照实说「未知」）
    pub provenance_kind: Option<String>,
    /// 拷贝的母本（相对用户根路径）。下载 / 导入 / 没记 ⇒ `null`
    pub origin_path: Option<String>,
    /// 母本已删除：副本永久独立（`origin_path` / `origin_name` 只留作只读历史）
    #[serde(default)]
    pub origin_detached: bool,
    /// 上面那条路径里的**文件名**（界面直接显示用）
    pub origin_name: Option<String>,
    /// 这份对应的云端目录文件名（认亲用；目录换路径也还认得出）
    pub cloud_file: Option<String>,
    /// ★ 「本地版本时间」：这份对应的那个云端版本**实际发布**的时刻。
    /// 从没记过 ⇒ `null` → 界面写「未知」，**不回落文件修改时间 / `# release_time`**
    pub version_published_at: Option<String>,
    /// 这份文件落进 `presets-local/` 的时刻（UTC epoch 秒）：下载 / 拷贝 / 导入各按各的
    pub obtained_unix: Option<u64>,
    /// 内容身份：发布 + 来源字节；保留作过渡显示 / 历史兼容，不再当稳定身份键
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    /// 稳定身份 ID（不随内容哈希变化）；没有身份的旧文件对账后也会补上
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_id: Option<String>,
    /// 自己的逻辑预设身份（下载原件 = 上游 asset_key；复制 / 导入 = `local:<pid>`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_key: Option<String>,
    /// 复制 / 导入的来源谱系（与既有 `basedOn` 判定字符串分开，避免重名）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on_ref: Option<runtime::preset_scope::BasedOn>,
    /// 上游引用（资产键 / 更新线 / 远端路径），用于恢复绑定与重新定位
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<runtime::preset_scope::UpstreamRef>,
    /// 每本地实例的更新绑定：`following` / `detached`（后端真源）
    pub update_binding: runtime::preset_scope::UpdateBinding,
    /// 所属更新线（catalogId + repo + ref，忽略镜像）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<runtime::preset_scope::TrackKey>,
    /// 旧键别名（旧 contentId / 旧路径）：前端读旧置顶 / 备注 / 用量时回退用
    #[serde(default)]
    pub legacy_keys: Vec<String>,
    /// 旧布局 / 不完整来源的云端下载原件（不自动迁移；更新走「移入回收站并更新」）
    pub legacy: bool,
    /// `oldLayout` / `incompleteSource`（非旧版为 `null`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_reason: Option<String>,
    /// 旧版文件相对 baseline 是否有本地修改（确认框警示用）
    pub legacy_modified: bool,
    /// 机械更新决策：普通更新 / 移入回收站替换 / 无法定位对应新版
    pub update_decision: runtime::preset_update_policy::UpdateDecision,
    /// 触发替换处理的原因（按重要程度排序）
    pub update_reasons: Vec<runtime::preset_update_policy::UpdateReason>,
    /// 内容结构探针分类（compatible / unknownKey / missingRequired / typeMismatch /
    /// missingMachine / syntax / unsupportedSchema）
    pub content_compat: String,
    /// 可在普通更新时补齐的管理元数据（不触发替换）
    pub metadata_repairs: Vec<runtime::preset_update_policy::MetadataRepair>,
    /// 「这份是哪一版、谁下的、改过没」—— 只聚合事实，更新与兼容在别处判
    pub situation: LocalSituationDto,
    /// 统一状态机派生结果（状态 / 主动作 / 原因 / 展示事实的唯一出口）
    pub preset_state: runtime::preset_state::PresetStateView,
}

fn latest_records_by_path(
    records: &[runtime::download_records::DownloadRecord],
) -> std::collections::HashMap<String, runtime::download_records::DownloadRecord> {
    let mut out = std::collections::HashMap::new();
    for r in records {
        let replace =
            out.get(&r.path)
                .map_or(true, |old: &runtime::download_records::DownloadRecord| {
                    (r.at, r.id.as_str()) > (old.at, old.id.as_str())
                });
        if replace {
            out.insert(r.path.clone(), r.clone());
        }
    }
    out
}

/// 本地文件的溯源视图（`runtime::situation::local_facts_of` 的展示形状）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSituationDto {
    /// 这份预设是哪一版
    pub preset_version: Option<String>,
    /// **下载那一刻**的客户端版本（客户端升级不改）
    pub client_version: Option<String>,
    /// 下载那一刻的构建类型：`dev` / `installed` / `portable`
    pub client_build_kind: Option<String>,
    pub downloaded_unix: Option<u64>,
    /// 最近一次下载或更新事务的类型 / 时间 / 客户端 / 事务 id（旧字段保留兼容）
    pub last_transaction_kind: Option<String>,
    pub last_transaction_at: Option<u64>,
    pub last_client_version: Option<String>,
    pub last_client_build_kind: Option<String>,
    pub last_transaction_id: Option<String>,
    pub first_downloaded_unix: Option<u64>,
    /// 正文与下载时的云端原文不同 ⇒ `true`；没有对照摘要 ⇒ `null`
    pub content_modified: Option<bool>,
    pub record_id: Option<String>,
    /// 这一版的兼容约束快照；冻结的是发布声明，不是结论
    pub compatibility: Option<runtime::compat::CompatSnapshot>,
    /// 用**当前客户端**能力对快照重判的四段结论（升级后变，快照不变）
    pub compat: Option<runtime::compat::CompatVerdict>,
    /// 缺哪几格（`clientVersion` / `clientBuildKind` / `downloadTime` /
    /// `downloadRecord` / `presetVersion` / `compatibilitySnapshot`）
    pub missing: Vec<String>,
}

impl From<runtime::situation::LocalFacts> for LocalSituationDto {
    fn from(f: runtime::situation::LocalFacts) -> Self {
        Self {
            preset_version: f.preset_version,
            client_version: f.client_version,
            client_build_kind: f.client_build_kind,
            downloaded_unix: f.downloaded_at,
            last_transaction_kind: f.last_transaction_kind,
            last_transaction_at: f.last_transaction_at,
            last_client_version: f.last_client_version,
            last_client_build_kind: f.last_client_build_kind,
            last_transaction_id: f.last_transaction_id,
            first_downloaded_unix: f.first_downloaded_at,
            content_modified: f.content_modified,
            record_id: f.record_id,
            compatibility: f.compatibility,
            compat: f.compat,
            missing: f.missing.into_iter().map(str::to_owned).collect(),
        }
    }
}

/// 用户自己有哪些文件（`presets-local/` 里躺着什么）。
///
/// **盘就是底账**：扫盘，不记账本 —— 这一份的主人就是用户，他随时可能在 Finder 里改它。
/// 它没有"云端身份"（云端没有它），但**可能带着来源记录**（`# based_on*` 三行，写在文件里）：
/// 从哪一份云端、哪一版拷出来改的 —— 于是"云端换版了没有"换台电脑也认得出。
#[tauri::command]
pub async fn get_local_preset_files(app: AppHandle) -> Result<Vec<LocalPresetFileDto>, AppError> {
    traced("getLocalPresetFiles", |_| {
        let root = crate::fsx::paths::user_root(&app)?;
        let internal = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&internal)?;
        let copies_follow = runtime::app_state::copies_follow_cloud(&internal)?;
        /*
         * **源身份**（2026-10-27）：当前这个源是谁 + 账上见过它什么样 + 每份副本建的时候
         * 哪个源在生效。三样都是一次读、整批复用 —— 别在每份文件里各读一遍账。
         */
        let cloud = runtime::source::current_identity(&internal)?;
        let notes = runtime::source_ledger::load_notes(&internal);
        /*
         * 目录变了就补一笔（同一个源、同一份目录不重复写）：账本要能回答
         * "我当初那个源最近一次发布是哪一版"，不记就只剩当前这份。
         * 写不进去不影响这次读 —— 源身份是附加信息，主流程不因它失败。
         */
        if let Some(identity) = cloud.as_ref() {
            let changed = runtime::source_ledger::find_note(&notes, identity).map_or(true, |n| {
                n.revision != catalog.revision || n.published_at != catalog.published_at
            });
            if changed {
                let _ = runtime::source_ledger::note_seen(
                    &internal,
                    identity,
                    catalog.published_at.as_deref(),
                    &catalog.revision,
                );
            }
        }
        /*
         * 旧来路账只剩给 DTO 的展示字段用（provenanceKind / originPath / contentId…），
         * **不参与 `based_on` 判定** —— 判定只认文件尾 `[mkp_source]`。
         */
        let files = runtime::local::local_files(&root);
        /*
         * 母本已不在盘上的副本落永久脱离标记（外删 / 旧数据兜底）：先对账再读来路账，
         * 同一趟把对应身份绑定落到 `Detached`。写失败不挡列表读取。
         */
        let disk_paths: std::collections::HashSet<String> =
            files.iter().map(|f| f.path.clone()).collect();
        let detached_now =
            match runtime::source_ledger::reconcile_detached_lineage(&internal, &disk_paths) {
                Ok(paths) => paths,
                Err(e) => {
                    tracing::warn!(error = %e.message, "来路账脱离对账没写进去（不影响读取）");
                    Vec::new()
                }
            };
        if !detached_now.is_empty() {
            if let Err(e) = runtime::identity_ops::detach_paths(&internal, &detached_now) {
                tracing::warn!(error = %e.message, "脱离副本的身份绑定没写进去（不影响读取）");
            }
        }
        let provenance = runtime::source_ledger::load_provenance(&internal);
        let by_path = runtime::source_ledger::index_by_path(&provenance);
        let judge = runtime::local::Judge {
            catalog: &catalog,
            cloud: cloud.as_ref(),
            space: crate::runtime::data_space::SPACE,
        };
        /*
         * 稳定身份对账：批量读一次身份账，给旧文件补发稳定 ID、收集旧 contentId 别名、
         * 按精确版本声明补全当前版本属性；一次落盘。写失败只警告，不挡列表读取。
         */
        let hints: std::collections::HashMap<String, String> = files
            .iter()
            .filter_map(|f| {
                let entry = by_path.get(f.path.as_str()).copied()?;
                Some((f.path.clone(), legacy_content_id_of(entry, &f.file_name)))
            })
            .collect();
        let mut identities = runtime::identity::load(&internal).unwrap_or_default();
        let mut changed = runtime::identity::reconcile_local_files(
            &mut identities,
            &catalog,
            &files,
            &hints,
            runtime::identity::now_unix(),
        );
        for ident in identities.iter_mut() {
            if runtime::identity::import_legacy_compat(&internal, ident) {
                changed = true;
            }
        }
        let legacy_records = runtime::download_records::load(&internal).unwrap_or_default();
        if runtime::identity::migrate_download_records(&mut identities, &legacy_records) {
            changed = true;
        }
        if changed {
            if let Err(e) = runtime::identity::save(&internal, &identities) {
                tracing::warn!(error = %e.message, "身份账没写进去（不影响读取）");
            }
        }
        let records_by_path = latest_records_by_path(&legacy_records);
        Ok(files
            .into_iter()
            .map(|f| {
                let source = runtime::local::source_file_in(&catalog, f.source.as_ref());
                /* 自己的归属（头两行优先、回落来源记录，见 [`owner_of`]） */
                let (owner_machine, owner_version) = runtime::local::owner_of(&catalog, &f);
                /* 旧账只补 DTO 展示字段；判定只认文件尾的 `[mkp_source]` */
                let entry = by_path.get(f.path.as_str()).copied();
                let hint = hints.get(&f.path).map(String::as_str);
                let identity = runtime::identity::resolve_path(
                    &identities,
                    &f.path,
                    f.source.as_ref(),
                    hint,
                )
                .cloned();
                let verdict = runtime::local::based_on(&judge, f.source.as_ref());
                /*
                 * 溯源视图：流水 / 文件尾 / 盘上正文各读一次。
                 * 读不出来时**只标缺这一格**（不整行判死），并留一条日志。
                 */
                let disk_text = crate::fsx::paths::resolve_in(&root, &f.path)
                    .ok()
                    .and_then(|abs| std::fs::read_to_string(abs).ok());
                let local = runtime::situation::local_facts_with(
                    &internal,
                    &f.path,
                    disk_text.as_deref(),
                    f.source.as_ref(),
                    identity.as_ref(),
                    Some(&catalog),
                )
                .unwrap_or_else(|e| {
                    tracing::warn!(path = %f.path, error = %e.message, "溯源视图读不出来，标记录缺失");
                    runtime::situation::LocalFacts {
                        missing: vec!["downloadRecord"],
                        ..Default::default()
                    }
                });
                let record = records_by_path.get(&f.path);
                let content_compat = if f.kind == Some(runtime::catalog::kind::PRESET) {
                    disk_text
                        .as_deref()
                        .map(|text| preset::probe_preset_compat(text.as_bytes()))
                        .unwrap_or(preset::PresetCompat::Syntax)
                } else {
                    preset::PresetCompat::Compatible
                };
                let baseline_missing =
                    runtime::baseline::read_origin_bytes(&internal, &f.path)
                        .ok()
                        .flatten()
                        .is_none();
                let missing: Vec<String> = local.missing.iter().map(|s| (*s).to_owned()).collect();
                let ledger_missing = entry.is_none()
                    && identity.as_ref().is_some_and(|i| {
                        matches!(i.fixed.origin_kind.as_deref(), Some("download") | Some("builtin"))
                    });
                let repairs = runtime::preset_update_policy::repairs_from_facts(
                    &missing,
                    baseline_missing,
                    ledger_missing,
                );
                let assessment = runtime::preset_update_policy::assess_local_update(
                    &runtime::preset_update_policy::LocalUpdateFacts {
                        identities: &identities,
                        path: &f.path,
                        file_name: &f.file_name,
                        tail: f.source.as_ref(),
                        content_id_hint: hint,
                        content: &content_compat,
                        catalog: &catalog,
                        record,
                        provenance: entry,
                        repairs,
                    },
                );
                let legacy = assessment.legacy;
                let trusted_cloud = assessment.cloud_file;
                let policy = assessment.decision;
                let state = runtime::preset_state::derive_preset_state(
                    &runtime::preset_state::PresetStateInput {
                        identities: &identities,
                        path: &f.path,
                        file_name: &f.file_name,
                        tail: f.source.as_ref(),
                        content_id_hint: hint,
                        content: &content_compat,
                        catalog: &catalog,
                        cloud: cloud.as_ref(),
                        space: crate::runtime::data_space::SPACE,
                        record,
                        provenance: entry,
                        repairs: policy.repairs.clone(),
                        copies_follow,
                    },
                );
                let updates_content = f.kind == Some(runtime::catalog::kind::PRESET);
                let legacy_modified = if legacy.is_some() {
                    match runtime::baseline::read_origin_bytes(&internal, &f.path)
                        .ok()
                        .flatten()
                    {
                        Some(base) => match String::from_utf8(base) {
                            Ok(base_text) => disk_text.as_deref().map_or(true, |text| {
                                runtime::provenance::strip_for_compare(text)
                                    != runtime::provenance::strip_for_compare(&base_text)
                            }),
                            Err(_) => true,
                        },
                        None => true,
                    }
                } else {
                    false
                };
                LocalPresetFileDto {
                    based_on: state
                        .version_relation
                        .clone()
                        .unwrap_or_else(|| verdict.based_on.as_str().to_owned()),
                    own_attribution: verdict.facts.own_attribution,
                    source_machine_id: verdict.facts.source_machine.clone(),
                    source_version_id: verdict.facts.source_variant.clone(),
                    based_on_facts: LocalBasedOnFactsDto {
                        source_kind: verdict.facts.source_kind.map(|k| k.as_str().to_owned()),
                        source_ref: verdict.facts.source_ref,
                        source_release: verdict.facts.source_release,
                        source_version_at: verdict.facts.source_version_at,
                        source_sha256: verdict.facts.source_sha256,
                        cloud_source: verdict.facts.cloud_source,
                        cloud_published_at: verdict.facts.cloud_published_at,
                        cloud_sha256: verdict.facts.cloud_sha256,
                        source_catalog: verdict.facts.source_catalog,
                        source_release_version: state
                            .source_version
                            .clone()
                            .or_else(|| verdict.facts.source_release_version.clone()),
                        identity_kind: f
                            .source
                            .as_ref()
                            .and_then(|p| p.latest_version())
                            .and_then(|v| v.identity_kind.clone()),
                        dev_rev: f
                            .source
                            .as_ref()
                            .and_then(|p| p.latest_version())
                            .and_then(|v| v.dev_rev.clone()),
                        published_at: f
                            .source
                            .as_ref()
                            .and_then(|p| p.latest_version())
                            .and_then(|v| v.at.clone()),
                        needs_dev_identity_rebind: f
                            .source
                            .as_ref()
                            .and_then(|p| p.latest_version())
                            .and_then(|v| v.dev_rev.as_deref())
                            .is_some_and(|rev| {
                                let old = rev.strip_prefix("dev-rev-").unwrap_or(rev);
                                !crate::runtime::asset_release::is_full_sha(old)
                            })
                            && catalog.development_revision.as_deref().is_some_and(|rev| {
                                crate::runtime::asset_release::is_full_sha(
                                    rev.strip_prefix("dev-rev-").unwrap_or(rev),
                                )
                            }),
                        cloud_catalog: verdict.facts.cloud_catalog,
                        unverified_reason: verdict.facts.unverified_reason.map(str::to_owned),
                    },
                    based_on_label: f
                        .source
                        .as_ref()
                        .and_then(|p| p.latest_version())
                        .and_then(|v| v.file.clone()),
                    based_on_release: f
                        .source
                        .as_ref()
                        .and_then(|p| p.latest_version())
                        .and_then(|v| v.at.clone()),
                    based_on_machine_id: source.map(|s| s.machine_id.clone()),
                    based_on_version_id: source.map(|s| s.version_id.clone()),
                    /*
                     * **自己的归属**：头注释里 `# machine:` / `# variant:` 两行
                     * （[`owner_of`] 归一化过的那份）。认不出回落来源那份的归属 ——
                     * 不猜、也不编。
                     */
                    machine_id: owner_machine,
                    version_id: owner_version,
                    provenance_kind: entry.map(|e| e.kind.as_str().to_owned()),
                    origin_path: entry.and_then(|e| e.origin_path.clone()),
                    origin_detached: entry.is_some_and(|e| e.lineage_detached),
                    origin_name: entry.and_then(|e| {
                        e.origin_path
                            .as_deref()
                            .map(|p| p.rsplit('/').next().unwrap_or(p).to_owned())
                    }),
                    cloud_file: trusted_cloud.clone(),
                    version_published_at: entry.and_then(|e| e.published_at.clone()),
                    obtained_unix: entry.map(|e| e.at),
                    content_id: entry.map(|e| legacy_content_id_of(e, &f.file_name)),
                    identity_id: identity.as_ref().map(|i| i.id.clone()),
                    logical_key: identity.as_ref().and_then(|i| i.logical_key.clone()),
                    based_on_ref: identity.as_ref().and_then(|i| i.based_on.clone()),
                    upstream: identity.as_ref().and_then(|i| i.upstream.clone()),
                    update_binding: identity
                        .as_ref()
                        .map(|i| i.effective_binding())
                        .unwrap_or(runtime::preset_scope::UpdateBinding::Following),
                    track: identity.as_ref().and_then(|i| i.track.clone()),
                    legacy_keys: identity
                        .as_ref()
                        .map(|i| {
                            let mut keys = i.aliases.content_ids.clone();
                            keys.extend(i.aliases.paths.iter().cloned());
                            keys.extend(entry.and_then(|_| hints.get(&f.path).cloned()));
                            keys.push(f.path.clone());
                            keys.sort();
                            keys.dedup();
                            keys
                        })
                        .unwrap_or_else(|| {
                            let mut keys = vec![f.path.clone()];
                            if let Some(old) = hints.get(&f.path) {
                                keys.push(old.clone());
                            }
                            keys
                        }),
                    legacy: state.legacy,
                    legacy_reason: if state.legacy {
                        state
                            .reasons
                            .iter()
                            .find(|r| *r == "oldLayout" || *r == "incompleteSource")
                            .cloned()
                    } else {
                        None
                    },
                    legacy_modified,
                    update_decision: if updates_content {
                        match state.status {
                            runtime::preset_state::PresetStatus::ReplaceLegacy => {
                                runtime::preset_update_policy::UpdateDecision::ReplaceLegacy
                            }
                            runtime::preset_state::PresetStatus::CannotLocate => {
                                runtime::preset_update_policy::UpdateDecision::CannotLocate
                            }
                            _ => runtime::preset_update_policy::UpdateDecision::NormalUpdate,
                        }
                    } else {
                        runtime::preset_update_policy::UpdateDecision::NormalUpdate
                    },
                    update_reasons: if updates_content {
                        policy.reasons
                    } else {
                        Vec::new()
                    },
                    content_compat: content_compat.kind().to_owned(),
                    metadata_repairs: if updates_content {
                        policy.repairs
                    } else {
                        Vec::new()
                    },
                    situation: local.into(),
                    preset_state: state,
                    path: f.path,
                    file_name: f.file_name,
                    size: f.size,
                    modified_unix: f.modified_unix,
                    sha256: f.sha256,
                    generated_at: f.generated_at.or_else(|| {
                        f.source
                            .as_ref()
                            .and_then(|p| p.latest_version())
                            .and_then(|v| v.generated_at.clone())
                    }),
                    kind: f.kind.map(str::to_owned),
                    state: f.state.map(|s| s.as_str().to_owned()),
                    state_detail: f.state_detail,
                }
            })
            .collect())
    })
}

/// 复制来源 / 克隆源等预设引用当前是否还能定位。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetHistoryPresetRefDto {
    pub identity_id: Option<String>,
    pub file_name: Option<String>,
    pub path: Option<String>,
    pub locatable: bool,
}

/// 弹窗顶部摘要：当前绑定、克隆源（可定位时返回当前路径/文件名）、上游/更新线与 Git 来源。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetHistorySummaryDto {
    pub identity_id: Option<String>,
    pub path: Option<String>,
    pub file_name: Option<String>,
    pub update_binding: Option<runtime::preset_scope::UpdateBinding>,
    pub logical_key: Option<String>,
    pub based_on: Option<runtime::preset_scope::BasedOn>,
    pub clone_source: Option<PresetHistoryPresetRefDto>,
    pub upstream: Option<runtime::preset_scope::UpstreamRef>,
    pub track: Option<runtime::preset_scope::TrackKey>,
    pub source_ref: Option<String>,
    pub platform: Option<String>,
    pub repo: Option<String>,
    pub git_ref: Option<String>,
    pub provenance_kind: Option<String>,
    pub origin_kind: Option<String>,
    pub file_size: Option<u64>,
    pub obtained_unix: Option<u64>,
}

/// 统一历史条目：下载/更新/来源切换事务与复制/绑定/重绑事件合并后的形状。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetHistoryEntryDto {
    /// `transaction` / `event`
    pub entry_type: String,
    pub id: String,
    pub kind: String,
    pub at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction: Option<runtime::identity::PresetTransaction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event: Option<runtime::identity::PresetFileEvent>,
    /// 仅复制事件：来源当前是否仍存在（附加解析结果，不改写事件快照）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_source: Option<PresetHistoryPresetRefDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetHistoryDto {
    pub summary: PresetHistorySummaryDto,
    pub entries: Vec<PresetHistoryEntryDto>,
}

fn base_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/// 在现有身份账与用户根目录里核对一份引用是否仍能定位；找不到就返回记录值并标
/// `locatable=false`，不按文件名猜测。
fn resolve_history_ref(
    identities: &[runtime::identity::PresetIdentity],
    user_root: &std::path::Path,
    identity_id: Option<&str>,
    path: Option<&str>,
    file_name: Option<&str>,
) -> PresetHistoryPresetRefDto {
    let mut found_id: Option<String> = None;
    let mut found_path: Option<String> = None;
    let mut found_name: Option<String> = None;
    if let Some(want) = identity_id {
        if let Some(resolved) = runtime::identity::lookup_id(identities, want) {
            if let Some(row) = identities.iter().find(|x| x.id == resolved) {
                if user_root.join(&row.path).is_file() {
                    found_id = Some(row.id.clone());
                    found_path = Some(row.path.clone());
                    found_name = Some(row.file_name.clone());
                }
            }
        }
    }
    if found_path.is_none() {
        if let Some(p) = path {
            if let Some(row) = runtime::identity::resolve_path(identities, p, None, None) {
                if user_root.join(&row.path).is_file() {
                    found_id = Some(row.id.clone());
                    found_path = Some(row.path.clone());
                    found_name = Some(row.file_name.clone());
                }
            }
            if found_path.is_none() && user_root.join(p).is_file() {
                found_path = Some(p.to_owned());
                found_name = Some(base_name(p));
            }
        }
    }
    if let Some(p) = found_path {
        PresetHistoryPresetRefDto {
            identity_id: found_id,
            file_name: Some(found_name.unwrap_or_else(|| base_name(&p))),
            path: Some(p),
            locatable: true,
        }
    } else {
        let recorded_name = file_name.map(str::to_owned).or_else(|| path.map(base_name));
        PresetHistoryPresetRefDto {
            identity_id: identity_id.map(str::to_owned),
            file_name: recorded_name,
            path: path.map(str::to_owned),
            locatable: false,
        }
    }
}

fn empty_history_summary() -> PresetHistorySummaryDto {
    PresetHistorySummaryDto {
        identity_id: None,
        path: None,
        file_name: None,
        update_binding: None,
        logical_key: None,
        based_on: None,
        clone_source: None,
        upstream: None,
        track: None,
        source_ref: None,
        platform: None,
        repo: None,
        git_ref: None,
        provenance_kind: None,
        origin_kind: None,
        file_size: None,
        obtained_unix: None,
    }
}

/// 某份本地预设的完整文件记录：下载/更新/来源切换事务 + 复制/绑定/重绑事件，
/// 以及当前来源摘要（绑定、克隆源及定位、上游、更新线与 Git 来源）。
///
/// 唯一正式账是 `PresetIdentity`；旧 `download-records.json` 在列表对账时已迁移，
/// 这里发现尚未迁移会顺手迁移一次（只读旧文件）。
#[tauri::command]
pub async fn get_preset_file_history(
    app: AppHandle,
    identity_id: Option<String>,
    path: Option<String>,
    op_id: Option<String>,
) -> Result<PresetHistoryDto, AppError> {
    let handle = app.clone();
    let target = path
        .clone()
        .or_else(|| identity_id.clone())
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        traced_op(
            "getPresetFileHistory",
            op_id,
            "preset.history",
            target,
            |_, op| {
                let internal = internal_root(&handle)?;
                let user_root = crate::fsx::paths::user_root(&handle)?;
                let mut identities = runtime::identity::load(&internal).unwrap_or_default();
                let find_idx = |identities: &[runtime::identity::PresetIdentity]| {
                    identity_id
                        .as_deref()
                        .and_then(|id| {
                            runtime::identity::lookup_id(identities, id).and_then(|resolved| {
                                identities.iter().position(|x| x.id == resolved)
                            })
                        })
                        .or_else(|| {
                            path.as_deref().and_then(|p| {
                                identities.iter().position(|x| {
                                    runtime::identity::resolve_path(
                                        std::slice::from_ref(x),
                                        p,
                                        None,
                                        None,
                                    )
                                    .is_some()
                                })
                            })
                        })
                };
                let Some(idx) = find_idx(&identities) else {
                    op.skip("history_read", "identity_not_found");
                    return Ok(PresetHistoryDto {
                        summary: empty_history_summary(),
                        entries: Vec::new(),
                    });
                };
                let legacy = runtime::download_records::load(&internal).unwrap_or_default();
                if runtime::identity::migrate_download_records(&mut identities, &legacy) {
                    let _ = runtime::identity::save(&internal, &identities);
                }
                let ident = &identities[idx];
                let (source_ref, platform, repo, git_ref) =
                    runtime::identity_ops::lineage_fields(ident);
                let clone_source = ident
                    .based_on
                    .as_ref()
                    .and_then(|b| {
                        if b.mother_identity_id.is_none() && b.mother_path.is_none() {
                            None
                        } else {
                            Some(resolve_history_ref(
                                &identities,
                                &user_root,
                                b.mother_identity_id.as_deref(),
                                b.mother_path.as_deref(),
                                None,
                            ))
                        }
                    })
                    .or_else(|| {
                        /* 旧数据缺 based_on 时，用最近一条复制事件的来源快照兜底 */
                        ident
                            .events
                            .iter()
                            .filter(|e| e.kind == "copy")
                            .max_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)))
                            .and_then(|e| e.copy.as_ref())
                            .map(|c| {
                                resolve_history_ref(
                                    &identities,
                                    &user_root,
                                    c.source_identity_id.as_deref(),
                                    c.source_path.as_deref(),
                                    c.source_file_name.as_deref(),
                                )
                            })
                    });
                let prov = runtime::source_ledger::provenance_of(&internal, &ident.path);
                let file_size = std::fs::metadata(user_root.join(&ident.path))
                    .ok()
                    .map(|m| m.len());
                let summary = PresetHistorySummaryDto {
                    identity_id: Some(ident.id.clone()),
                    path: Some(ident.path.clone()),
                    file_name: Some(ident.file_name.clone()),
                    update_binding: Some(ident.effective_binding()),
                    logical_key: ident.logical_key.clone(),
                    based_on: ident.based_on.clone(),
                    clone_source,
                    upstream: ident.upstream.clone(),
                    track: ident.track.clone(),
                    source_ref,
                    platform,
                    repo,
                    git_ref,
                    provenance_kind: prov.as_ref().map(|p| p.kind.as_str().to_owned()),
                    origin_kind: ident.fixed.origin_kind.clone(),
                    file_size,
                    obtained_unix: prov.map(|p| p.at),
                };
                let mut entries: Vec<PresetHistoryEntryDto> = Vec::new();
                for tx in ident.transactions_desc() {
                    /* 旧版本残留的独立来源切换事务属于内部流水，不作为文件记录展示 */
                    if tx.kind == "switch_source" {
                        continue;
                    }
                    entries.push(PresetHistoryEntryDto {
                        entry_type: "transaction".to_owned(),
                        id: tx.id.clone(),
                        kind: tx.kind.clone(),
                        at: tx.at,
                        transaction: Some(tx.clone()),
                        event: None,
                        copy_source: None,
                    });
                }
                for ev in ident.events_desc() {
                    let copy_source = ev.copy.as_ref().map(|c| {
                        resolve_history_ref(
                            &identities,
                            &user_root,
                            c.source_identity_id.as_deref(),
                            c.source_path.as_deref(),
                            c.source_file_name.as_deref(),
                        )
                    });
                    entries.push(PresetHistoryEntryDto {
                        entry_type: "event".to_owned(),
                        id: ev.id.clone(),
                        kind: ev.kind.clone(),
                        at: ev.at,
                        transaction: None,
                        event: Some(ev.clone()),
                        copy_source,
                    });
                }
                entries.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
                op.stage(
                    "history_read",
                    Some(serde_json::json!({
                        "identityId": ident.id.as_str(),
                        "count": entries.len(),
                        "events": ident.events.len(),
                    })),
                );
                Ok(PresetHistoryDto { summary, entries })
            },
        )
    })
    .await
    .map_err(|e| {
        AppError::internal(messages::text("ui.ipc.local.088", &[])).with_detail(e.to_string())
    })?
}

/// 编辑中的那一份（临时文件）给界面的形状。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetDraftDto {
    /// 改的是**哪条线**上那一份：`preset`（云端预设线）/ `local`（我自己的那份）。
    /// 界面靠它决定那一颗保存按钮说什么（另存 / 写回我这份）
    ///
    /// ★ 直接持枚举、由 serde 出字符串（与「使用中指针」那一个 DTO 同一套）：
    /// 2026-10-14 C 阶段收敛 —— 以前这里与 `get_preset_draft_summary` 各手写一段
    /// `match` 转字符串，同一条事实三处写法，改个名字要记得改三处。
    pub origin: runtime::state::ActiveOrigin,
    /// 从哪一份改出来的。云端线是 `mkp/` 里的**文件名**；用户线是给人看的文件名
    /// （落点看 `path`）
    pub source_file_name: String,
    /// **用户线**的落点（相对用户根）：保存时写回这里。云端线是 `null`（落点由目录给）
    pub path: Option<String>,
    /// 内容身份；老草稿没有 ⇒ null
    pub content_id: Option<String>,
    /// 正文：用户改到哪算哪
    pub text: String,
    /// 最后改动时刻（UTC epoch 秒）
    pub updated_unix: u64,
    /// 这次打开是**接着上次改**（草稿本来就是这一份的），不是新建的
    pub reused: bool,
}

/// 另存完成的结果（用户文件落在哪、多大、是不是盖掉了上一次那份）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommittedDraftDto {
    /// 相对**用户根**的路径（`presets-local/A1-fast（已修改）.toml`）
    pub path: String,
    pub file_name: String,
    pub size: u64,
    /// 盖掉了一份同名的用户文件（第二次保存就是这种）
    pub replaced: bool,
}

/// 一份用户文件的新落点与名字（第十层改名 / 第十一层另存为一份新的，两处共用这一个形状）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFileIdentityDto {
    /// 落点（相对**用户根**，`presets-local/…`）
    pub path: String,
    /// 文件名（**落盘的就是这一串**）
    pub file_name: String,
    /// 这个名字被程序**修过了**（剔了不合规的字符 / 名字太长截到上限）。
    /// 界面据此照实说一句 —— 用户起的是另一个名字，不说就等于骗他。
    pub adjusted: bool,
}

/// **开始改一份预设**：把正文复制进临时文件账（AppState 的 draft 格），**原件一动不动**。
///
/// 这是"临时编辑"那条链的第一步（总纲 §1③「预设 TOML 的一生」）：
/// 用户改的永远是临时文件，点保存才落到用户根 ——
/// 云端那份**另存**成 `（已修改）`、我那份**写回它自己**（第八层）。
///
/// 两条线走**同一个入口**（`origin` 缺省 = 云端预设线，老的调用点不用改），
/// 与「应用」那个入口同一形状（[`crate::ipc::catalog::apply_active_preset`]）：
/// 云端线认**文件名**（目录的键），用户线认**路径**（用户目录里可以自己分文件夹）。
/// 「接着上次改」也按同一把钥匙认 —— 两条线同名很正常，只比文件名会把 A 的草稿接到 B 上。
///
/// 云端线三条前置条件都是**前置**，不靠报错提示：
///   - 只改 MKP 预设（TOML）—— 其它资源不是这一层的对象；
///   - 盘上得真有那一份（没下载就没正文可改，先说"先去下载"）；
///   - **盘上这份得与目录逐字节一致**（第六层：旧版本 / 被改过的不许改 —— 复制就当成
///     存疑内容的原文，而另存之后它还会变成"我改过的那一份"）。判定在
///     [`runtime::delivery::cloud_text`] 一处，界面不许自己再判一次。
///
/// 用户线三条前置：**是 TOML**（`.json` 认不出是哪一类，不给改）、**盘上真有**
/// （被移走 / 删掉了照实说）、**过第九层的文件级检查**（能读 + UTF-8 + TOML 语法，
/// 见 [`runtime::local::read_preset_text`]）。它**不查 SHA** —— 用户那份本来就是允许改的，
/// "字节必须还是当初那一份"是云端线的规矩；**语义合法性**（"是不是一份合法 MKP Preset"）
/// 不在客户端判，留给真正的 Preset 能力在应用 / 编辑入口上回答。
///
/// 已经有一份**同一份**的草稿时：**接着改**（`reused: true`），不覆盖用户的改动
/// （那种情况不读盘上的字节，所以上面云端线第三条不成立）。
#[tauri::command]
pub async fn begin_preset_edit(
    app: AppHandle,
    file_name: String,
    origin: Option<runtime::state::ActiveOrigin>,
    path: Option<String>,
    content_id: Option<String>,
) -> Result<PresetDraftDto, AppError> {
    traced("beginPresetEdit", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let subject = draft_subject(&file_name, origin, path.as_deref(), content_id.as_deref())?;

        /* 来源被外部换过的草稿已经作废，不能当成「接着改」接回来 */
        if let Some(draft) = live_draft(&app)? {
            if draft.subject().matches(&subject) {
                return Ok(draft_dto(draft, true));
            }
        }

        let (text, source_sha256) = match subject.origin {
            /* 云端线：正文来自下载区（第六层的闸在里面） */
            runtime::state::ActiveOrigin::Preset => {
                let catalog = runtime::load_released_catalog(&root)?;
                let file = catalog
                    .files
                    .iter()
                    .find(|f| f.file_name == file_name)
                    .ok_or_else(|| {
                        AppError::not_found(messages::text(
                            "ui.ipc.local.084",
                            &[("file_name", &file_name.to_string())],
                        ))
                    })?;
                if file.kind != runtime::catalog::kind::PRESET {
                    return Err(AppError::invalid_argument(messages::text(
                        "ui.ipc.local.085",
                        &[("file_name", &file_name.to_string())],
                    )));
                }
                /*
                 * 指纹算**盘上真实正文**，不抄目录的期望值：随包 bootstrap 目录给不出期望值，
                 * 抄它会得到一个假的"改前指纹"，草稿的"就绪/过期"判定立刻错乱。
                 * 读出来的字节本来就是权威（这一层就在读它），就地算一次两种目录下语义一致。
                 */
                let raw = runtime::delivery::cloud_text(&root, file)?;
                let sha = runtime::provenance::sha256_hex(&raw);
                (raw, sha)
            }
            /* 用户线：正文就是我那份现在的字节（它本来就在用户的地盘里） */
            runtime::state::ActiveOrigin::Local => {
                let rel = subject.path.as_deref().unwrap_or_default();
                if runtime::local::kind_of(&file_name) != Some(runtime::catalog::kind::PRESET) {
                    return Err(AppError::invalid_argument(messages::text(
                        "ui.ipc.local.086",
                        &[("file_name", &file_name.to_string())],
                    )));
                }
                /* 第九层：读不出来（编码 / TOML 语法）就不许改 —— 检查在读的那一步里 */
                let raw = runtime::local::read_preset_text(&user_root, rel)?;
                let sha = runtime::provenance::sha256_hex(&raw);
                /*
                 * 编辑器里给的是**正文**（那三行来源记录是程序的元数据，不是用户该改的内容）——
                 * 与云端线同一副样子：两条线打开编辑器看到的都是"预设本身"。
                 * 保存时 `save_back` 会沿用文件里原来那三行，所以用户在编辑器里删掉它们
                 * 也不会把出处弄丢。
                 */
                let text = runtime::provenance::strip_for_compare(&raw);
                (text, sha)
            }
        };

        let draft = runtime::app_state::set_draft(&root, &subject, &source_sha256, &text)?;
        super::notify_app_state(&app);
        Ok(draft_dto(draft, false))
    })
}

/// 这份草稿改的是哪一条线上的哪一份（两条线各自的钥匙，见 [`begin_preset_edit`]）。
///
/// ★ `origin` 收的是**枚举**，不是字符串（2026-10-14 C 阶段收敛）：以前这里手写一套
/// `"cloud" / "local"` 的 match，与 serde 那一套（别名、非法值的报错文案）不一致 ——
/// 同一条事实两套规则，换一次名字就要记得改两处。现在只有一处规则：
/// **枚举怎么反序列化，这里就怎么认**；缺省值与 [`runtime::state::ActiveOrigin::default`] 一致。
fn draft_subject(
    file_name: &str,
    origin: Option<runtime::state::ActiveOrigin>,
    path: Option<&str>,
    content_id: Option<&str>,
) -> Result<runtime::state::DraftSubject, AppError> {
    match origin.unwrap_or_default() {
        runtime::state::ActiveOrigin::Preset => Ok(runtime::state::DraftSubject {
            content_id: content_id.map(str::to_owned),
            ..runtime::state::DraftSubject::preset(file_name)
        }),
        runtime::state::ActiveOrigin::Local => {
            let rel = path.ok_or_else(|| {
                AppError::invalid_argument(messages::text("ui.ipc.local.087", &[]))
            })?;
            Ok(runtime::state::DraftSubject {
                content_id: content_id.map(str::to_owned),
                ..runtime::state::DraftSubject::local(file_name, rel)
            })
        }
    }
}

/// 「编辑文件」那条链的草稿给界面的形状（2026-10-10：与 [`PresetDraftDto`] 分开存）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetTextDraftDto {
    /// 「改的是哪一份」的人话名
    pub file_name: String,
    /// 相对**用户根**的路径（保存就写回这里）
    pub path: String,
    /// 正文（**带着这一份自己的来源记录**）
    pub text: String,
    pub updated_unix: u64,
    /// 这次打开是**接着上次改**（草稿本来就是这一份的），不是新建的
    pub reused: bool,
    /// 草稿与**盘上当前字节**比过：真有未保存的改动才算脏（2026-10-16）。
    /// 界面拿它决定"重开时要不要直接进编辑模式 + 提醒还没保存"；
    /// **比不了（读不出来）时保守算脏** —— 宁可多提醒一句，不要漏报。
    pub dirty: bool,
    /// **这份正文现在的 TOML 语法错**（`None` = 能解析，2026-10-21）。
    ///
    /// 为什么放在"打开"这一刻：用户手滑敲坏一个键名后完全无感，直到切片器拉起钩子
    /// 才报"预设解析失败"，而那时离错误已经几分钟、也看不出是哪一行。
    /// 打开编辑器就把它摆出来（含行号），再指路「恢复默认值」（退回最初那份）。
    pub problem: Option<String>,
    /// **相对最初那份少了哪些参数**（2026-10-21）：按参数页顺序。
    ///
    /// 与 `problem` 是两件事：`problem` 说的是"这份 TOML 读不动"，
    /// 这里说的是"读得动、但某一项不见了" —— 粘行最典型的样子
    /// （`z_calibration_mode = "new"` 被粘进上一行行尾注释，TOML 仍然合法）。
    /// 空数组 = 一项都没缺；没有原文镜像时不检查（不编）。
    pub missing: Vec<MissingParamDto>,
    /// **与最初那份相比值变了的参数**（空 = 一致）。界面按"改了 N 项"说话。
    pub changed: Vec<ChangedParamDto>,
}

/// 少掉的一项参数（**给用户看的**）。
///
/// `key` 只在排查时有用（日志 / 报告里的原始标识），界面上说的是 `label`
/// 和"它现在在第几行" —— 作者 2026-10-21：「用用户的那种面向用户的那种文案口吻
/// 去告诉他哪里错了，不要写得这么技术」。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingParamDto {
    /// 参数主键（`wiping.z_calibration_mode`）
    pub key: String,
    /// 中文名（`Z校准模式`）—— 界面只说这个
    pub label: String,
    /// 这个键在正文里**出现在第几行**（1 起）。粘行时它就在"上一行"里，
    /// 于是界面能说"第 102 行"而不是"某处不见了"。找不到就是 `None`。
    pub line: Option<usize>,
}

/// **与最初那份不一样的一项**（2026-10-21 作者：「你可以让他和默认值对比一下，
/// 这样子用户很容易就知道改错了哪里」「没出问题的时候也可以和默认值对比」）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedParamDto {
    /// 参数主键（排查用；界面只说中文名）
    pub key: String,
    /// 中文名（`擦料塔X坐标`）
    pub label: String,
    /// 最初那份里写的值（控件形态的字符串）
    pub from: String,
    /// 现在写的值
    pub to: String,
}

/// 校验一份**还没有保存**的正文：语法 + 缺参数 + 与最初那份的差异（编辑框实时用）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetTextCheckDto {
    pub problem: Option<String>,
    pub missing: Vec<MissingParamDto>,
    pub changed: Vec<ChangedParamDto>,
}

/// 参数草稿的**摘要**（预设列表行上的「未保存」标记用；没有草稿就是 `null`）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetDraftSummaryDto {
    /// 同 [`PresetDraftDto::origin`]：枚举直接出，不再手写转换
    pub origin: runtime::state::ActiveOrigin,
    pub source_file_name: String,
    pub path: Option<String>,
    /// **真改过才算**：与来源现在的字节比（只差换行/来源记录处置的差异不算改动）
    pub dirty: bool,
    /// **参数级的改动处数**（值不同才算；注释 / 空行 / 来源记录不进账）。
    ///
    /// 列表行上的「未保存」用它 —— 只比字节的 `dirty` 会把「文件被应用/同步改过、
    /// 草稿还是旧正文」也算成脏；`changed > 0` 才是"用户真的改了参数还没保存"。
    /// 来源读不出来时保守记 `1`（有草稿在，别瞒）。
    pub changed: usize,
    /// **改没改的唯一口径**：`absent / clean / changed / unverifiable`。
    /// 界面底栏与云端更新守卫都读它，不再各比一套字节 / 参数值。
    pub state: runtime::state::DraftEditState,
    pub updated_unix: u64,
}

/// 身份账本的一行：「我这边这一份」↔「云端那一版」
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPresetIdentityDto {
    /// 生成一次、永不变（界面上不显示，只用来对账）。派生视图里它是路径本身
    pub id: String,
    /// 稳定身份 ID（不随内容哈希 / 更新变化）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_id: Option<String>,
    /// 现在落在哪（相对用户根）
    pub path: String,
    pub file_name: String,
    /// 从云端哪个条目下来的（目录里的文件名）
    pub cloud_source: String,
}

fn draft_dto(draft: runtime::state::PresetDraft, reused: bool) -> PresetDraftDto {
    PresetDraftDto {
        origin: draft.origin,
        source_file_name: draft.source_file_name,
        path: draft.path,
        content_id: draft.content_id,
        text: draft.text,
        updated_unix: draft.updated_unix,
        reused,
    }
}

/// 把改动写进临时文件（界面边改边存）。**只动正文** —— 来源与那一刻的指纹保持不动。
#[tauri::command]
pub async fn put_preset_draft(app: AppHandle, text: String) -> Result<(), AppError> {
    traced("putPresetDraft", |_| {
        let root = internal_root(&app)?;
        let draft = live_draft(&app)?
            .ok_or_else(|| AppError::invalid_argument(messages::text("ui.ipc.local.088", &[])))?;
        runtime::app_state::set_draft(&root, &draft.subject(), &draft.source_sha256, &text)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/// **按参数 key 改草稿里的一个值**（参数页底座 ③）—— 字段级写回，不重生成整份。
///
/// 与 [`put_preset_draft`] 的分工：那条是"把界面上那一整份正文写进去"（编辑器逐字改的场景），
/// 这条是"我只改这一个字段"（参数页用控件改值的场景）—— 后者**不碰**注释、键序、
/// 别人的行，只把那一处换掉。两条都只动 AppState 里 draft 格的正文，
/// 云端原件与下载区全程不碰。
///
/// 定位与取值形态归 [`crate::presetdata::patch`]：它拿**字段定义**把 `param_key`
/// 翻成 `(section, toml_key)`，并按 `valueType` 决定写成数字 / 布尔 / 字符串。
/// 字段定义从**运行时 catalog** 来（`<appDataDir>/catalog.json` 的 `registry`）——
/// 客户端不读仓库、也没有 `ParamRegistry` 那套编辑侧状态。
#[tauri::command]
pub async fn patch_preset_draft(
    app: AppHandle,
    param_key: String,
    value: String,
) -> Result<(), AppError> {
    patch_preset_draft_batch(
        app,
        vec![crate::ipc::preset_params::ParamEditDto { param_key, value }],
        None,
        None,
    )
    .await
}

/// **一次手势里的多项改动，一次落地**（2026-10-21）。
///
/// 参数页拖一下擦料塔会同时改 X 与 Y。原来前端对两项各发一条
/// [`patch_preset_draft`]，两条命令交错执行时都是"读草稿 → 只改自己那一项 → 写回"，
/// 后写的那条基于旧正文，把前一条的改动冲掉 —— 真机症状：拖到 (101, 85)，
/// 保存后重进只剩 Y=85，X 还是出厂 20（修改历史里两项都记着，因为内存里是对的）。
///
/// 所以：**一次手势 = 一条命令 = 一次写盘**（读一次正文、叠完所有项、写一次）。
/// 后端 `apply_param_edits` 本来就是"任何一项失败整批不落"，正好对应这个语义。
#[tauri::command]
pub async fn patch_preset_draft_batch(
    app: AppHandle,
    edits: Vec<crate::ipc::preset_params::ParamEditDto>,
    allow_insert_keys: Option<Vec<String>>,
    remove_keys: Option<Vec<String>>,
) -> Result<(), AppError> {
    let remove = remove_keys.unwrap_or_default();
    if edits.is_empty() && remove.is_empty() {
        return Ok(());
    }
    traced("patchPresetDraftBatch", |_| {
        let root = internal_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        /*
         * 插入白名单只放行云端更新新带入的字段（前端按 `sync.notes.addedFields` 算好传下来）：
         * 默认仍拒绝补写缺失键，避免把"这份预设不含这个参数"悄悄改成另一份文件。
         * 撤回（删掉草稿里刚插入的键）也只放行同一份白名单。
         */
        let allow_insert: BTreeSet<String> =
            allow_insert_keys.unwrap_or_default().into_iter().collect();
        for key in &remove {
            if !allow_insert.contains(key) {
                return Err(AppError::invalid_argument(messages::text(
                    "ui.presetdata.patch.292",
                    &[],
                )));
            }
        }
        let field_edits: Vec<crate::presetdata::patch::FieldEdit> = edits
            .into_iter()
            .map(|e| {
                let key = e.param_key;
                if allow_insert.contains(&key) {
                    crate::presetdata::patch::FieldEdit::inserting(key, e.value)
                } else {
                    crate::presetdata::patch::FieldEdit::new(key, e.value)
                }
            })
            .collect();

        /* 来源被外面换过的草稿先作废，不把改动继续往失效草稿上叠 */
        let _ = live_draft(&app)?;
        /* ★ 读改写在同一把锁里（`update_draft`）—— 见它的注释：两次加锁之间就是丢更新的窗口 */
        let result = runtime::app_state::update_draft(&root, |draft| {
            let patched = crate::presetdata::params::apply_param_edits(
                &draft.text,
                &catalog.registry.params,
                &field_edits,
            )?;
            let patched = if remove.is_empty() {
                patched
            } else {
                crate::presetdata::params::remove_param_keys(
                    &patched,
                    &catalog.registry.params,
                    &remove,
                )?
            };
            Ok((patched, ()))
        });
        if result.is_err() {
            tracing::warn!(
                client_version = crate::runtime::structure::APP_VERSION,
                build_fingerprint = %crate::build_fingerprint(),
                channel = %catalog.source_channel.as_deref().unwrap_or("unknown"),
                error_code = "E_PARAM_PATCH_UNKNOWN",
                "参数草稿写入失败"
            );
        }
        result?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/*
 * ---------- 「编辑文件」那条链（2026-10-10：与参数页那条链分开存） ----------
 *
 * 两条链的钥匙不同：参数页那条认 `(origin, file_name, path)`（见
 * [`begin_preset_edit`]），这一条只认**用户线的路径** —— 编辑器只改用户自己的文件。
 */

/// 这份正文相对**它最初那份**少了哪些参数（`key（中文名）`）。
///
/// 基线 = `baseline-local/` 的原文镜像（复制 / 下载 / 导入 / 另存 / 第一次被改写之前存过）。
/// 没有镜像、读不出来、注册表缺失 ⇒ **空**（不检查，不编一个"应该有哪些键"出来）。
fn missing_params_of(root: &std::path::Path, path: &str, text: &str) -> Vec<MissingParamDto> {
    let Ok(Some(origin)) = crate::runtime::baseline::read_origin_copy(root, path) else {
        return Vec::new();
    };
    let Ok(catalog) = crate::runtime::load_released_catalog(root) else {
        return Vec::new();
    };
    crate::presetdata::params::missing_param_keys(&origin, text, &catalog.registry.params)
        .unwrap_or_default()
        .into_iter()
        .map(|(key, label)| {
            let toml_key = catalog
                .registry
                .params
                .iter()
                .find(|p| p.key == key)
                .map(|p| p.toml_key.clone())
                .unwrap_or_default();
            let line = if toml_key.is_empty() {
                None
            } else {
                line_of(text, &toml_key)
            };
            MissingParamDto { key, label, line }
        })
        .collect()
}

/// 与**最初那份**相比，哪些参数的值变了（按参数页顺序）。
///
/// 只认值，不认注释 / 空行 / 键序（与 `diff_param_values` 同一条判据）——
/// 界面上"改了 3 项"说的就是这三项，点开能看见 `旧 → 新`。
fn changed_params_of(
    root: &std::path::Path,
    user: &std::path::Path,
    path: &str,
    text: &str,
) -> Vec<ChangedParamDto> {
    /*
     * 基准 = **最初那份**（`baseline-local/`）；没有镜像的老文件退回**盘上那份**
     * （= 上次保存的版本）—— 否则"与最初那份对比"永远是空的，
     * 而用户恰恰要靠它看"我到底改了哪几项"（2026-10-21 作者截图里那条没出现）。
     */
    let origin = crate::runtime::baseline::read_origin_copy(root, path)
        .ok()
        .flatten()
        .or_else(|| crate::runtime::local::read_preset_text(user, path).ok());
    let Some(origin) = origin else {
        return Vec::new();
    };
    let Ok(catalog) = crate::runtime::load_released_catalog(root) else {
        return Vec::new();
    };
    let Ok(base) = crate::presetdata::params::read_param_values(&origin, &catalog.registry.params)
    else {
        return Vec::new();
    };
    let Ok(now) = crate::presetdata::params::read_param_values(text, &catalog.registry.params)
    else {
        return Vec::new();
    };
    catalog
        .registry
        .params
        .iter()
        .filter_map(|def| {
            let cur = now.get(&def.key)?;
            let old = base.get(&def.key)?;
            if old == cur {
                return None;
            }
            Some(ChangedParamDto {
                key: def.key.clone(),
                label: def.label.clone(),
                from: old.clone(),
                to: cur.clone(),
            })
        })
        .collect()
}

/// 这个 TOML 键在正文里**出现在第几行**（1 起；找不到就是 `None`）。
///
/// 只看"这一串在不在这一行"：粘行时它落在上一行里（被 `#` 吃掉），
/// 于是界面能说"第 102 行"—— 那正是要把两行拆开的那一处。
fn line_of(text: &str, toml_key: &str) -> Option<usize> {
    text.lines()
        .position(|l| l.contains(toml_key))
        .map(|i| i + 1)
}

/// **实时校验一份还没保存的正文**（2026-10-21，作者：「它是实时的吗？……我希望它
/// 那种是比较实时的检测」）。编辑框每停一下打一次，红条跟着文字走。
#[tauri::command]
pub async fn check_preset_text(
    app: AppHandle,
    path: String,
    text: String,
) -> Result<PresetTextCheckDto, AppError> {
    traced("checkPresetText", |_| {
        let root = internal_root(&app)?;
        let user = crate::fsx::paths::user_root(&app)?;
        Ok(PresetTextCheckDto {
            problem: crate::presetdata::patch::toml_problem(&text),
            missing: missing_params_of(&root, &path, &text),
            changed: changed_params_of(&root, &user, &path, &text),
        })
    })
}

/// **开始改一份用户预设的正文**（预设页「编辑文件」）：把当前字节复制进 AppState 的
/// `text_draft` 格，**盘上那份一动不动**。已经有同一份（同路径）的草稿就**接着改**。
///
/// 与 [`begin_preset_edit`] 的两处不同：**正文带着这一份自己的来源记录**（编辑这份时
/// 它们就在文件里，保存时照写回），以及**入口只收用户线**（云端那份要先拷成自己的）。
#[tauri::command]
pub async fn begin_text_edit(
    app: AppHandle,
    file_name: String,
    path: String,
) -> Result<PresetTextDraftDto, AppError> {
    traced("beginTextEdit", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        if runtime::local::kind_of(&file_name) != Some(runtime::catalog::kind::PRESET) {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.local.089",
                &[("file_name", &file_name.to_string())],
            )));
        }

        /* 同一份（路径相同）已经有草稿 → 接着改，不覆盖用户已经敲进去的字 */
        if let Some(draft) = runtime::app_state::text_draft(&root)? {
            if draft.key() == path {
                /* ★ `dirty` = 与盘上字节**比过**（"有草稿"≠"改过"——打开过又关掉也算有草稿）：
                界面拿它决定"重开时要不要直接进编辑模式 + 提醒还没保存"。
                读不出来（这一份被移走 / 删了）保守算脏，宁可多提醒一句。 */
                let dirty = runtime::local::read_preset_text(&user_root, &path)
                    .map(|raw| raw != draft.text)
                    .unwrap_or(true);
                let problem = crate::presetdata::patch::toml_problem(&draft.text);
                let missing = missing_params_of(&root, &draft.path, &draft.text);
                let changed = changed_params_of(&root, &user_root, &draft.path, &draft.text);
                return Ok(PresetTextDraftDto {
                    file_name: draft.file_name,
                    path: draft.path,
                    text: draft.text,
                    updated_unix: draft.updated_unix,
                    reused: true,
                    dirty,
                    problem,
                    missing,
                    changed,
                });
            }
        }

        /* 第九层文件级检查在读的那一步里（读不出来就不许改） */
        let raw = runtime::local::read_preset_text(&user_root, &path)?;
        let draft = runtime::app_state::set_text_draft(&root, &file_name, &path, &raw)?;
        super::notify_app_state(&app);
        let problem = crate::presetdata::patch::toml_problem(&draft.text);
        let missing = missing_params_of(&root, &draft.path, &draft.text);
        let changed = changed_params_of(&root, &user_root, &draft.path, &draft.text);
        Ok(PresetTextDraftDto {
            file_name: draft.file_name,
            path: draft.path,
            text: draft.text,
            updated_unix: draft.updated_unix,
            reused: false,
            /* 新建的草稿 = 盘上字节本身，不脏 */
            dirty: false,
            problem,
            missing,
            changed,
        })
    })
}

/// 把改动写进临时文件（编辑框边改边存）。**只动正文**，[`begin_text_edit`] 那一刻的其它不变。
#[tauri::command]
pub async fn put_text_draft(app: AppHandle, text: String) -> Result<(), AppError> {
    traced("putTextDraft", |_| {
        let root = internal_root(&app)?;
        let draft = runtime::app_state::text_draft(&root)?
            .ok_or_else(|| AppError::invalid_argument(messages::text("ui.ipc.local.090", &[])))?;
        runtime::app_state::set_text_draft(&root, &draft.file_name, &draft.path, &text)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/// **保存正文**（预设页「编辑文件」→「保存」）：把正文草稿**原子地**写回它自己 ——
/// 一次替换**整份文件**（`atomic_write`：先写临时文件、再换上去）。
///
/// 写完丢草稿，并**把参数页那条链的草稿也作废**（同一份文件的另一份草稿已经过期）。
#[tauri::command]
pub async fn commit_text_draft(app: AppHandle) -> Result<CommittedDraftDto, AppError> {
    traced("commitTextDraft", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let draft = runtime::app_state::text_draft(&root)?
            .ok_or_else(|| AppError::invalid_argument(messages::text("ui.ipc.local.091", &[])))?;
        /*
         * ★ **先过语法闸再写盘**（2026-10-21）：手滑敲坏一个键名/引号时，
         * 原来的行为是照样写进盘，等钩子跑起来才报"预设解析失败"——
         * 那时这一盘已经切不成了，而且用户不知道错在"我编辑时多打了个字符"。
         * 坏在这一步、并且带上行号，文件一个字节都不动。
         */
        crate::presetdata::patch::ensure_toml_parses(&draft.text)?;
        /*
         * **语法合法 ≠ 参数还在**（2026-10-21 作者截图：`z_calibration_mode` 被粘进
         * `xy_calibration_mode` 的行尾注释）。那种正文 TOML 读得动，这一项却从参数表里
         * 消失了 —— 切片时静默退回默认值，用户完全无感。
         * 与语法闸同一层：**不许静默丢参数**。
         */
        let lost = missing_params_of(&root, &draft.path, &draft.text);
        if !lost.is_empty() {
            return Err(AppError::invalid_argument(messages::text("ui.ipc.local.092", &[("v1", &lost.len().to_string())]))
            .with_detail(format!(
                "缺的是：{} —— 它们被注释掉了或整行不见了（切片时会静默退回默认值）。补回来再存，或按底栏「恢复默认值」退回上次同步那一版。",
                lost.iter()
                    .map(|m| m.label.clone())
                    .collect::<Vec<_>>()
                    .join("、")
            )));
        }
        /* ★ 手改保存**不碰**原文镜像：手改出来的不是默认值（见 `runtime::baseline`）。
        镜像只在云端内容落盘之后刷新。 */
        runtime::local::write_text(&user_root, &draft.path, &draft.text)?;
        runtime::app_state::clear_text_draft(&root)?;
        /* 另一侧作废：盘上字节换了，参数页手上那份就成了孤儿 */
        runtime::app_state::clear_draft(&root)?;
        super::notify_app_state(&app);
        Ok(CommittedDraftDto {
            path: draft.path.clone(),
            file_name: draft.file_name,
            size: draft.text.len() as u64,
            /* 写回它自己：永远是"盖掉了原来那一版" */
            replaced: true,
        })
    })
}

/// 放弃这次编辑：丢掉临时文件。**天然幂等**（没有草稿也不算错）
#[tauri::command]
pub async fn discard_text_draft(app: AppHandle) -> Result<(), AppError> {
    traced("discardTextDraft", |_| {
        let root = internal_root(&app)?;
        runtime::app_state::clear_text_draft(&root)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/// **这份用户文件的原文**（它最初落到盘上时的那一份）——「编辑文件」模态框那颗
/// 「恢复默认值」读的就是它（作者 2026-10-16：「编辑文件这个也可以有个按钮……
/// 恢复默认值……可能需要你去做一种备份」）。
///
/// 来源 = `baseline-local/` 的路径镜像（见 [`runtime::baseline`] 的模块头）：
/// 下载 / 导入 / 复制 / 另存落盘时写入；更新合并只在逐字节等于云端原文时刷新。
///
/// 都没有 ⇒ `None` —— 界面把那颗按钮禁用（不猜、不编）。路径闸与读正文同一道
/// （[`runtime::baseline::read_origin_copy`] → `check_local_prefix` + 防穿越）。
#[tauri::command]
pub async fn read_local_origin_text(
    app: AppHandle,
    path: String,
) -> Result<Option<String>, AppError> {
    traced("readLocalOriginText", |_| {
        let root = internal_root(&app)?;
        runtime::baseline::read_origin_copy(&root, &path)
    })
}

/// 「恢复默认值」要回到的那一版里的一格参数。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineValueDto {
    pub key: String,
    pub value: String,
}

/// 「恢复默认值」要回到的那一版：**最近一次与云端某一版逐字节一致落盘的原样**。
///
/// `origin` 只说这一份是怎么来的（界面据此解释"回到哪一版"）：
/// - `cloudSync` —— 最近一次云端落盘（下载 / 全采用更新 / 导入 / 另存）；
/// - `migrated`  —— 升级前的老档，按文件尾部末条 sha 从 `content/` 取回了那一版；
/// - `initial`   —— 只有最初那份，没有可迁移的云端原文。
///
/// **绝不回落到注册表的出厂值** —— 那些值是工作台的共用口径（含占位零），
/// 客户端不消费（见 `AGENTS.md`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineSnapshotDto {
    pub values: Vec<BaselineValueDto>,
    /// 这一版的发布时刻（目录 `publishedAt`）—— 来自文件尾部来源记录
    pub at: Option<String>,
    pub catalog_id: Option<String>,
    pub release_tag: Option<String>,
    pub origin: String,
}

/// 参数页与「编辑文件」共用的那一份默认值（两处读同一份字节）。
///
/// 缺镜像且没有可迁移的云端原文 ⇒ `None`：按钮禁用，界面不编一个"默认"出来。
#[tauri::command]
pub async fn read_preset_baseline_values(
    app: AppHandle,
    path: String,
) -> Result<Option<BaselineSnapshotDto>, AppError> {
    traced("readPresetBaselineValues", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        baseline_snapshot_at(&root, &user_root, &path)
    })
}

/// 选哪一份正文当默认：镜像与这份文件现在认的那版一致就用镜像；老档按尾部末条
/// `sha256` 去 `content/` 取那一版；都没有才退回镜像（`initial`）。
fn baseline_snapshot_at(
    root: &std::path::Path,
    user_root: &std::path::Path,
    path: &str,
) -> Result<Option<BaselineSnapshotDto>, AppError> {
    runtime::local::check_local_prefix(path)?;
    let Ok(local_text) = runtime::local::read_preset_text(user_root, path) else {
        return Ok(None);
    };
    let line = runtime::provenance::parse(&local_text).and_then(|p| p.latest_version().cloned());
    let want = line.as_ref().and_then(|v| v.sha256.clone());

    let mirror = runtime::baseline::read_origin_copy(root, path)?;
    let mirror_sha = mirror
        .as_deref()
        .and_then(runtime::provenance::parse)
        .and_then(|p| p.latest_version().and_then(|v| v.sha256.clone()));

    /* 老档迁移要读一次云端原文；有没有由 `pick` 的第三格告诉它 */
    let content_text = match &want {
        Some(sha) => runtime::content::read(root, sha)?,
        None => None,
    };
    let (text, origin) = match runtime::baseline::pick(
        mirror_sha.as_deref(),
        want.as_deref(),
        content_text.is_some(),
    ) {
        runtime::baseline::Pick::Mirror => (mirror.clone().unwrap_or_default(), "cloudSync"),
        runtime::baseline::Pick::Content => (content_text.unwrap_or_default(), "migrated"),
        runtime::baseline::Pick::MirrorOnly => (mirror.clone().unwrap_or_default(), "initial"),
        runtime::baseline::Pick::Nothing => return Ok(None),
    };

    let catalog = runtime::load_released_catalog(root)?;
    let values = crate::presetdata::params::read_param_values(&text, &catalog.registry.params)?
        .into_iter()
        .map(|(key, value)| BaselineValueDto { key, value })
        .collect();

    Ok(Some(BaselineSnapshotDto {
        values,
        at: line.as_ref().and_then(|v| v.at.clone()),
        catalog_id: line.as_ref().and_then(|v| v.catalog.clone()),
        release_tag: line.as_ref().and_then(|v| v.release_tag.clone()),
        origin: origin.to_owned(),
    }))
}

/// **参数草稿的摘要**（预设列表行上的「未保存」标记、"要不要重开"两处用）。
/// **只摘要不正文**；现在没有草稿就是 `null`。
///
/// `dirty` 是"与来源现在的字节比"算出来的，不是"有没有敲进去过" —— 打开之后一个字没改、
/// 或改回原样，都不算脏。比不出来（目录里已经没有它了）时**保守说脏**：有草稿在就别瞒。
#[tauri::command]
pub async fn get_preset_draft_summary(
    app: AppHandle,
) -> Result<Option<PresetDraftSummaryDto>, AppError> {
    traced("getPresetDraftSummary", |_| draft_summary_of(&app))
}

/// 草稿摘要的**唯一口径**（`get_preset_draft_summary` 命令与前端「未保存」标记共用）。
pub(crate) fn draft_summary_of(app: &AppHandle) -> Result<Option<PresetDraftSummaryDto>, AppError> {
    let root = internal_root(app)?;
    let user_root = crate::fsx::paths::user_root(app)?;
    let Some(draft) = live_draft(app)? else {
        return Ok(None);
    };
    let catalog = runtime::load_released_catalog(&root)?;
    /*
     * ★ 改没改只认参数值（统一状态机 `DraftEditState`）：文件被别处换过、草稿正文
     * 陈旧时 `dirty` 也会真，但用户一个字没改 —— 那一档是 `Clean`，更新时跟随重写。
     */
    let (state, changed) = draft_edit_state(&root, &user_root, &catalog, &draft);

    let dirty = match draft.origin {
        runtime::state::ActiveOrigin::Preset => {
            match catalog
                .files
                .iter()
                .find(|f| f.file_name == draft.source_file_name)
            {
                /* 比不出来 == 目录里已经没有它了：有草稿在就保守说"未保存" */
                None => true,
                Some(file) => match runtime::delivery::cloud_text(&root, file) {
                    Ok(base) => draft.text != base,
                    Err(_) => true,
                },
            }
        }
        runtime::state::ActiveOrigin::Local => {
            let rel = draft.path.clone().unwrap_or_default();
            match runtime::local::read_preset_text(&user_root, &rel) {
                /* 打开那一刻给的是**去了来源记录**的正文（两侧同一副样子） */
                Ok(raw) => draft.text != runtime::provenance::strip_for_compare(&raw),
                Err(_) => true,
            }
        }
    };

    Ok(Some(PresetDraftSummaryDto {
        origin: draft.origin,
        source_file_name: draft.source_file_name,
        path: draft.path,
        dirty,
        changed,
        state,
        updated_unix: draft.updated_unix,
    }))
}

/// **身份账本**：「我这边这一份」↔「云端那一版」的对应关系 —— 预设页判"下载区里这
/// 一份我有没有"的唯一依据，也是"更新"找要更新的是哪一份的依据。
///
/// **派生视图，不设持久化账本**（有一条纪律：期望值只来自当前目录）。所以：
/// 只有**现在目录里还活着**的那一版才进账 —— 那一版已被移出版次的（用户文件自己
/// 还能用，只是"跟不上更新"了）不进；没有来源记录的（手工拷的 / 自己写的）也不进。
///
/// # 复制出来的那一份不进（2026-10-20）
///
/// 第十一层「另存为一份新的」是**按字节**复制，那三行 `# based_on*` 来源记录
/// **原样带过去** —— 于是副本光看来源记录与原件一模一样、必然进账，云端行的
/// 「有新版 / 更新」与参数页那整段「云端更新」就落到副本身上了（那些副本
/// 其实跟云端没关系）。
///
/// ⇒ 出口这里按**出处账**（[`runtime::provenance`]，复制那一刻记的一条 `copy`）
/// 把复制件滤掉。**不按名字猜**：名字改了就失效，而出处账的 `to` 跟着改名走。
///
/// 开关「复制出来的也跟着云端更新」打开时不滤（作者：「保留显示也挺方便的」）——
/// 那一档由 [`runtime::app_state::copies_follow_cloud`] 一句话决定，别处没有第二份判据。
#[tauri::command]
pub async fn get_local_preset_index(
    app: AppHandle,
) -> Result<Vec<LocalPresetIdentityDto>, AppError> {
    traced("getLocalPresetIndex", |_| {
        let internal = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let catalog = runtime::load_released_catalog(&internal)?;
        let files = runtime::local::local_files(&user_root);
        let provenance = runtime::source_ledger::load_provenance(&internal);
        let by_path = runtime::source_ledger::index_by_path(&provenance);
        /* 身份对账（批量一次落盘）：索引行的 identityId 不依赖先调过列表 */
        let hints: std::collections::HashMap<String, String> = files
            .iter()
            .filter_map(|f| {
                let entry = by_path.get(f.path.as_str()).copied()?;
                Some((f.path.clone(), legacy_content_id_of(entry, &f.file_name)))
            })
            .collect();
        let mut identities = runtime::identity::load(&internal).unwrap_or_default();
        let mut changed = runtime::identity::reconcile_local_files(
            &mut identities,
            &catalog,
            &files,
            &hints,
            runtime::identity::now_unix(),
        );
        for ident in identities.iter_mut() {
            if runtime::identity::import_legacy_compat(&internal, ident) {
                changed = true;
            }
        }
        let legacy_records = runtime::download_records::load(&internal).unwrap_or_default();
        if runtime::identity::migrate_download_records(&mut identities, &legacy_records) {
            changed = true;
        }
        if changed {
            let _ = runtime::identity::save(&internal, &identities);
        }
        let records_by_path = latest_records_by_path(&legacy_records);
        /* 开关一句话决定；开着就连"是不是拷贝"都不看（仅旧数据未迁移绑定时的兼容） */
        let follow_copies = runtime::app_state::copies_follow_cloud(&internal)?;

        Ok(files
            .into_iter()
            .filter_map(|f| {
                let entry = by_path.get(f.path.as_str()).copied();
                /*
                 * 每实例的后端更新绑定只认 Following：Paused（暂停）与 Detached（完全分离）
                 * 都不被云端行认领；旧数据未登记绑定时回落到旧 own_attribution / 复制件规则。
                 */
                let ident =
                    runtime::identity::resolve_path(&identities, &f.path, f.source.as_ref(), None);
                let binding = ident.and_then(|i| i.update_binding);
                if binding.is_some_and(|b| !b.follows()) {
                    return None;
                }
                /* 旧文件里的永久脱离标记：没有显式绑定时仍不认领 */
                if binding.is_none() && f.source.as_ref().is_some_and(|p| p.own_attribution) {
                    return None;
                }
                /*
                 * 拷贝出来的那一份默认不认领：它是独立的一份，跟云端没关系。
                 * 认的是**账上的 kind**，不按名字猜（名字改了就失效）。
                 */
                if binding.is_none()
                    && !follow_copies
                    && entry.is_some_and(|e| e.kind == OriginKind::Copy)
                {
                    return None;
                }
                /*
                 * 认亲走与替换命令同一个可信映射解析（下载记录 / 来源账 / 身份固定字段 /
                 * 来源尾）；全部缺失或互相矛盾时不造关联，不按文件名猜。
                 */
                let record = records_by_path.get(&f.path);
                let cloud_source = runtime::preset_legacy::trusted_cloud_file(
                    &catalog,
                    record,
                    entry,
                    ident,
                    f.source.as_ref(),
                )?;
                let identity_id =
                    runtime::identity::resolve_path(&identities, &f.path, f.source.as_ref(), None)
                        .map(|i| i.id.clone());
                Some(LocalPresetIdentityDto {
                    id: f.path.clone(),
                    identity_id,
                    file_name: f.file_name.clone(),
                    path: f.path,
                    cloud_source,
                })
            })
            .collect())
    })
}

/// 放弃这次编辑：丢掉临时文件。
///
/// 这一步**天生安全**：云端原件与下载区全程没被碰过，所以"放弃"只是扔掉一份草稿
/// （而且是幂等的 —— 没有草稿时调它也不算错）。
#[tauri::command]
pub async fn discard_preset_draft(app: AppHandle) -> Result<(), AppError> {
    traced("discardPresetDraft", |_| {
        let root = internal_root(&app)?;
        runtime::app_state::clear_draft(&root)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/// **草稿里改过的那几项参数**（参数 key → 草稿现在的值，控件形态）。
///
/// 给界面的**冷启动接草稿层**用（2026-10-19 作者实测的那条）：
///
/// ```text
/// 改了两项 → 直接关掉软件 → 再打开：行上那枚橙点亮着（后端摘要说脏）
///                              ↓ 打开「修改参数」
///                          一个改动都看不见、保存灰着、「放弃并退出」也退不掉
/// ```
///
/// 根因在两头各自都没错：后端那份草稿（`run/app-state.json` 的 `draft` 格）好好躺着，
/// 而界面那一层（`useParams` 的 `draft`）是**进程内存**，关掉就没了 —— `begin_preset_edit`
/// 答 `reused` 只说"还是这一份的草稿"，没说"改了哪几项"。这条命令把参数级差异补上：
/// 判据与参数页的显示层同一套（[`crate::presetdata::params::diff_param_values`]），
/// **值不同才算**，注释 / 空行 / 来源记录那几行都不进账。
///
/// 没有草稿 ⇒ 空表（不是错误）。来源读不出来（云端那份已经不在下载区 / 本地那份被移走）
/// 照实报错：这时"改了什么都算不清"，编一份差异出来比空着更坏。
#[tauri::command]
pub async fn read_preset_draft_changes(
    app: AppHandle,
) -> Result<std::collections::BTreeMap<String, String>, AppError> {
    traced("readPresetDraftChanges", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let Some(draft) = live_draft(&app)? else {
            return Ok(std::collections::BTreeMap::new());
        };
        let catalog = runtime::load_released_catalog(&root)?;
        draft_changes(&root, &user_root, &catalog, &draft)
    })
}

/// 草稿相对来源的**参数级**差异（值不同才算；注释 / 空行 / 来源记录不进账）。
///
/// **唯一实现**：列表行的「未保存」数 `changed`（[`get_preset_draft_summary`]）与
/// 参数页摊开"改了哪几项"（[`read_preset_draft_changes`]）都走这里 ——
/// 两处各写一套迟早漂（一个说"改了 0 处"、另一个亮着未保存）。
fn draft_changes(
    root: &std::path::Path,
    user_root: &std::path::Path,
    catalog: &runtime::catalog::Catalog,
    draft: &runtime::state::PresetDraft,
) -> Result<std::collections::BTreeMap<String, String>, AppError> {
    /* 来源正文：与 `begin_preset_edit` 开场那一刻给草稿的那一份**同一副样子** ——
    云端线是下载区的字节，用户线是去掉来源记录之后的正文 */
    let base = match draft.origin {
        runtime::state::ActiveOrigin::Preset => {
            let file = catalog
                .files
                .iter()
                .find(|f| f.file_name == draft.source_file_name)
                .ok_or_else(|| {
                    AppError::not_found(messages::text(
                        "ui.ipc.local.093",
                        &[("v1", &draft.source_file_name.to_string())],
                    ))
                })?;
            runtime::delivery::cloud_text(root, file)?
        }
        runtime::state::ActiveOrigin::Local => {
            let rel = draft.path.as_deref().unwrap_or_default();
            runtime::provenance::strip_for_compare(&runtime::local::read_text(user_root, rel)?)
        }
    };
    crate::presetdata::params::diff_param_values(&base, &draft.text, &catalog.registry.params)
}

/// 草稿的编辑状态 + 参数级改动处数（**唯一口径**）。
///
/// 列表摘要与云端更新守卫都走这里：值没改 ⇒ `Clean`（字节脏只是正文陈旧，跟随重写），
/// 值真改了 ⇒ `Changed`（拦更新），读不出来源 ⇒ `Unverifiable` 并保守记 1 处。
pub(crate) fn draft_edit_state(
    root: &std::path::Path,
    user_root: &std::path::Path,
    catalog: &runtime::catalog::Catalog,
    draft: &runtime::state::PresetDraft,
) -> (runtime::state::DraftEditState, usize) {
    match draft_changes(root, user_root, catalog, draft)
        .ok()
        .map(|m| m.len())
    {
        None => (runtime::state::DraftEditState::Unverifiable, 1),
        Some(0) => (runtime::state::DraftEditState::Clean, 0),
        Some(n) => (runtime::state::DraftEditState::Changed, n),
    }
}

/// 草稿的来源文件在编辑期间有没有被外面换过。
///
/// 「未保存」这套事务的失效判据：全文 SHA 与打开那一刻记下的 `source_sha256` 不符，
/// 或来源已经读不出来 ⇒ 草稿不再认账（未保存的就没了）。来源还是原件 ⇒ 草稿继续有效，
/// 关窗 / 重开都接着有。客户端自己的手动更新走 [`crate::ipc::param_sync`]，不算外部改。
///
/// 算 SHA 的口径与 `begin_preset_edit` 逐字一致：云端线是下载区正文，用户线是文件全文
/// （含来源记录），不是 `strip_for_compare` 之后那副样子。
pub(crate) fn draft_source_externally_changed(
    root: &std::path::Path,
    user_root: &std::path::Path,
    catalog: &runtime::catalog::Catalog,
    draft: &runtime::state::PresetDraft,
) -> bool {
    let current_sha = match draft.origin {
        runtime::state::ActiveOrigin::Preset => catalog
            .files
            .iter()
            .find(|f| f.file_name == draft.source_file_name)
            .and_then(|f| runtime::delivery::cloud_text(root, f).ok())
            .map(|raw| runtime::provenance::sha256_hex(&raw)),
        runtime::state::ActiveOrigin::Local => draft
            .path
            .as_deref()
            .and_then(|rel| runtime::local::read_preset_text(user_root, rel).ok())
            .map(|raw| runtime::provenance::sha256_hex(&raw)),
    };
    current_sha.as_deref() != Some(draft.source_sha256.as_str())
}

/// 取「还认账」的草稿：来源被外面换过就清掉、当作没有草稿，不留任何提示。
///
/// 所有把草稿当真相来展示 / 接续 / 保存的入口都走这一处，保证「未保存」只有一套失效口径。
pub(crate) fn live_draft(app: &AppHandle) -> Result<Option<runtime::state::PresetDraft>, AppError> {
    let root = internal_root(app)?;
    let user_root = crate::fsx::paths::user_root(app)?;
    let Some(draft) = runtime::app_state::draft(&root)? else {
        return Ok(None);
    };
    let catalog = runtime::load_released_catalog(&root)?;
    if draft_source_externally_changed(&root, &user_root, &catalog, &draft) {
        runtime::app_state::clear_draft(&root)?;
        super::notify_app_state(app);
        return Ok(None);
    }
    Ok(Some(draft))
}

/// **把这一份存进用户根**，然后丢掉草稿。存到哪由**这份草稿改的是哪一份**决定：
///
/// ```text
/// 云端线  另存：presets-local/<原名>（已修改）<后缀>      原件全程不动
/// 用户线  写回：还是原来那条路径（第八层）               不产生第二份
/// ```
///
/// 三件事都不做（这一层的边界）：不碰云端原件、不碰下载区、**不碰使用中指针**
/// （"生效"是另一条线）。云端线再存一次就是**覆盖它自己** —— 用户改的是"我那份"，
/// 不该越存越多（`replaced` 说出来这次是不是盖掉了上一次那份）。
#[tauri::command]
pub async fn commit_preset_draft(app: AppHandle) -> Result<CommittedDraftDto, AppError> {
    traced("commitPresetDraft", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let draft = live_draft(&app)?
            .ok_or_else(|| AppError::invalid_argument(messages::text("ui.ipc.local.094", &[])))?;

        /* 同一道语法闸（见 `commit_text_draft`）：草稿坏了就别往盘上落 */
        crate::presetdata::patch::ensure_toml_parses(&draft.text)?;

        let done = match draft.origin {
            runtime::state::ActiveOrigin::Preset => {
                /*
                 * 来源记录要写进那份用户文件里：来源 = 目录里那一份的 **`catalog.path`**
                 * （`delivery/mkp/presets/A1-standard.toml`，与工作台建副本的"哪一版"同一形状）。
                 *
                 * 目录里已经没有它了（编辑期间换源 / 下线）就只写文件名本身 —— 来源记录还认得出
                 * "从哪一份"，只是少了"在哪"。**不为这个拦住保存**：用户改了半天的东西
                 * 不该被一个地址问题卡住。
                 */
                let based_on = catalog_lookup(&root, &draft.source_file_name)
                    .map(|f| f.path)
                    .unwrap_or_else(|| draft.source_file_name.clone());

                /*
                 * 这一份是从**当前源**派生的 ⇒ 落进当前源的文件夹。
                 * 有 ref 用分支名，自建源用主机 + 路径；没配上源才平铺。
                 */
                let identity = runtime::source::current_identity(&root)?;
                let branch_dir = identity
                    .as_ref()
                    .map(|id| runtime::branch_dir::folder_for(&root, id))
                    .transpose()?
                    .flatten();

                /* 另存本体在 `runtime::local`（纯函数、有判据盯着"云端原件一动不动"） */
                let done = runtime::local::commit_draft_in(
                    &user_root,
                    branch_dir.as_deref(),
                    &draft.source_file_name,
                    &based_on,
                    &draft.text,
                )?;
                /* 原文镜像：新文件**落盘之后**覆盖（刚写进去的就是云端那一版的原样）。
                记不上不影响保存本身 —— 与出处账同一条口径 */
                let _ = runtime::baseline::refresh_origin_copy(&root, &user_root, &done.path);
                /*
                 * **源身份账**（2026-10-27）：这一份是"在哪个源生效时建出来的"。
                 * 没有它，换源之后 SHA 不同就只剩"内容变了"这一种说法 ——
                 * 那正是把用户往旧源上带的那个「有新版」。
                 * 记不上不影响保存（附加信息，与出处账同一条口径）。
                 */
                /*
                 * 来路账：这一份是"在哪个源、哪一代目录下"从云端落成的。
                 * 已经有账（先前下载过、这是编辑保存）⇒ 保留原 kind / 母本，
                 * 只把目录四格推进到当前这一代；没有账 ⇒ 按下载记。
                 */
                if let Ok(catalog) = runtime::load_released_catalog(&root) {
                    /* Tag 必须来自**这份文件自己**的资产发布记录，不能取 first()。 */
                    let release = runtime::asset_resolver::release_of_cloud_file(
                        &catalog,
                        &draft.source_file_name,
                    );
                    let stamp = crate::runtime::source_ledger::CatalogStamp {
                        release_tag: release.as_ref().map(|r| r.tag.as_str()),
                        release_version: release.as_ref().map(|r| r.version.as_str()),
                        source_channel: catalog.source_channel.as_deref(),
                        catalog_id: catalog.catalog_id.as_deref(),
                        revision: &catalog.revision,
                        published_at: catalog.published_at.as_deref(),

                        client_version: None,
                        build_fingerprint: None,
                        matched_release_version: None,
                        fallback_from_version: None,
                        fallback_reason: None,
                    };
                    let _ = runtime::source_ledger::record_baseline(
                        &root,
                        &done.path,
                        identity.as_ref(),
                        &draft.source_file_name,
                        &stamp,
                        None,
                    );
                }
                done
            }
            /*
             * 用户线：**写回它自己**（第八层）—— 同一个路径、同一份文件，
             * 来源记录沿用原来那三行（出处没变）。这一条不查目录、也不需要目录：
             * 我那份的出处写在它自己身上。
             */
            runtime::state::ActiveOrigin::Local => {
                let rel = draft
                    .path
                    .clone()
                    .ok_or_else(|| AppError::corrupted(messages::text("ui.ipc.local.095", &[])))?;
                /* ★ 写回**不碰**原文镜像：手改出来的不是默认值。 */
                runtime::local::save_back(&user_root, &rel, &draft.text)?
            }
        };
        /*
         * **「上次云端值」的第一笔**：这次保存里凡是"与手上那版云端不同"的项，
         * 记下那一版是多少（已有记录的不覆盖）。记不上不影响保存。
         */
        note_first_divergence(&root, &done.path, &draft.text);
        /* 存完就该丢掉草稿：它会盖住下一次「改这份」的"接着上次改" */
        runtime::app_state::clear_draft(&root)?;
        /*
         * 另一侧作废：**「编辑文件」那份草稿也丢掉**（2026-10-10 契约写死）——
         * 盘上字节已经换了，编辑器手上那份正文就成了孤儿，再改一个字就存不上。
         */
        runtime::app_state::clear_text_draft(&root)?;
        super::notify_app_state(&app);

        Ok(CommittedDraftDto {
            path: done.path,
            file_name: done.file_name,
            size: done.size,
            replaced: done.replaced,
        })
    })
}

/// **「上次云端值」的第一笔**（2026-10-31）：这次保存里凡是"与手上那版云端不同"的项，
/// 记下那一版是多少。
///
/// 为什么比的是**来源记录那一版**而不是"当前云端最新"：用户手上这份是从哪一版来的，
/// 才是他改动之前看到的那个数 —— 云端后来发了什么，这一格不该替它改口（那由
/// `apply_at` 的滚动负责，见 `ipc::param_sync::roll_origins`）。
///
/// 三条边界：只记**没有记录**的项（已有记录是更早的那一版，保存不许覆盖）；
/// 没有来源记录 / 那一版正文不在本机 ⇒ 整件事跳过（不编）；记不上不影响保存本身
/// （附加信息，与原文镜像 / 出处账同口径）。
fn note_first_divergence(root: &std::path::Path, rel: &str, text: &str) {
    use crate::presetdata::params as param_alg;

    let Some(sha) = runtime::provenance::parse(text)
        .and_then(|p| p.latest_version().and_then(|v| v.sha256.clone()))
    else {
        return;
    };
    let Ok(Some(base_text)) = runtime::content::read(root, &sha) else {
        return;
    };
    let Ok(catalog) = runtime::load_released_catalog(root) else {
        return;
    };
    let defs = &catalog.registry.params;
    let Ok(local) = param_alg::read_param_values(text, defs) else {
        return;
    };
    let Ok(base) = param_alg::read_param_values(&base_text, defs) else {
        return;
    };
    let existing = runtime::app_state::param_origins(root, rel).unwrap_or_default();
    let mut entries = Vec::new();
    for def in defs {
        let key = def.key.as_str();
        if existing.contains_key(key) {
            continue;
        }
        let (Some(current), Some(before)) = (local.get(key), base.get(key)) else {
            continue;
        };
        if current == before {
            continue;
        }
        entries.push((
            key.to_owned(),
            runtime::app_state::ParamOrigin {
                sha256: Some(sha.clone()),
                value: before.clone(),
            },
        ));
    }
    if let Err(e) = runtime::app_state::record_param_origins(root, rel, &entries) {
        tracing::warn!(error = %e, "「上次云端值」没记上（不影响本次保存）");
    }
}

/// **重命名一份用户文件**（第十层）：只改名字，**字节一个不动** ——
/// 内容、那三行来源记录、TOML 都不重写；改完还是同一份 Preset（判据逐字节盯着）。
///
/// 三件事按顺序做：
/// ① 文件改名（[`runtime::local::rename_file`]：名字的门槛、"不覆盖"、只换名字不换目录都在那里）；
/// ② **使用中指针跟着改**（正指着这一份时才动；指纹原样 —— 字节没变）；
/// ③ **这一份的草稿跟着改**（用户线认路径，「接着上次改」不接丢）。
///
/// 两本状态账**先读出来**：坏档就什么都不做（宁可原地不动，也不留悬空指针）。
/// ②③ 都在文件改名之后；万一它们失败，说清"文件其实已经改了名"，别让用户以为白点了。
#[tauri::command]
pub async fn rename_local_preset(
    app: AppHandle,
    path: String,
    new_name: String,
) -> Result<LocalFileIdentityDto, AppError> {
    traced("renameLocalPreset", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        /* 两本状态账先整份读出来：坏档就什么都不做（宁可原地不动，也不留悬空指针） */
        runtime::app_state::load(&root)?;

        /*
         * ★ 2026-10-31：改名 = **一次多文件事务**（用户文件 + 镜像 + 指针 + 来路账）。
         *
         * 原来这四步是顺序写的：文件名挪了、镜像没搬 / 指针没改 / 来路账没跟上，任何一步
         * 失败都会留下"界面指着一份不存在的文件"。现在先把会动的每一份都列进事务，
         * 中途失败由 `utxn::atomically` 整体回滚。
         *
         * 新路径要过一遍名字规整才定得下来，所以先 `plan_rename`（只算不动盘）。
         */
        let planned = runtime::local::plan_rename(&user_root, &path, &new_name)?;
        let mut tracked = vec![
            user_root.join(&path),
            user_root.join(&planned.path),
            runtime::app_state::file_path(&root),
            root.join("run/source-ledger.json"),
            root.join("run/provenance.json"),
            root.join("run/preset-identities.json"),
        ];
        // 原文镜像跟着搬家（没有镜像就没什么可搬的；路径先算出来，事务才不会漏它）
        if let Ok(p) = runtime::baseline::origin_path(&root, &path) {
            tracked.push(p);
        }
        if let Ok(p) = runtime::baseline::origin_path(&root, &planned.path) {
            tracked.push(p);
        }

        let done = runtime::utxn::atomically("改名用户预设", &tracked, || {
            runtime::local::apply_rename(&user_root, &path, &planned.path)?;
            let _ = runtime::baseline::move_origin_copy(&root, &path, &planned.path);
            /* 使用中指针 + 草稿一起跟着改名走 —— AppState 一次原子写里改两格 */
            runtime::app_state::repoint_local(&root, &path, &planned.path, &planned.file_name)
                .map_err(|e| {
                    AppError::internal(messages::text(
                        "ui.ipc.local.096",
                        &[("v1", &planned.file_name.to_string())],
                    ))
                    .with_detail(e.to_string())
                })?;
            /* 来路账跟着走：自己改名 path 跟走，母本改名 originPath 跟走 */
            let _ = runtime::source_ledger::repath(&root, &path, &planned.path);
            /* 身份跟着走：同一个稳定 ID 只换定位路径，旧路径进别名 */
            runtime::identity::rename_path(&root, &path, &planned.path, &planned.file_name)?;
            Ok(planned)
        })?;
        super::notify_app_state(&app);

        Ok(LocalFileIdentityDto {
            path: done.path,
            file_name: done.file_name,
            adjusted: done.adjusted,
        })
    })
}

/// **另存为一份新的**（第十一层）：把我自己那一份**按字节**复制成同一格里另一份新的用户文件。
///
/// 与第八层"云端 → 本地文件"那条另存分开：这一层是**本地文件 → 本地文件** ——
/// 原文件一个字节不动；内容与那三行 `# based_on*` 来源记录**原样带过去**（来源已经是用户文件，
/// 不重算来源记录 —— 重算会把"从哪一版云端派生"说错）。新名字过同一套门槛、落点已有东西就拒绝
/// （不覆盖、也不自动改名 —— 名字由用户自己换）。
///
/// **一个状态都不碰**：不改使用中指针、不迁移草稿、不建草稿、不进 archive。
/// 它也不读内容、不查状态 —— 名字由 [`runtime::local::copy_as_new`] 那边把关。
#[tauri::command]
pub async fn copy_local_preset(
    app: AppHandle,
    path: String,
    new_name: String,
) -> Result<LocalFileIdentityDto, AppError> {
    traced("copyLocalPreset", |_| {
        let internal = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let done = runtime::local::copy_as_new(&user_root, &path, &new_name)?;
        /*
         * ★ 2026-10-31：副本落盘之后的两步（原文镜像 + 来路账）**不再静默忽略**。
         *
         * 原来它们是 `let _ =`（"记不上不影响拷贝本身"）。但那两种"记不上"的后果是
         * 用户看得见的：没有镜像 ⇒ 副本永远退不回"刚复制出来那样"；没有来路账 ⇒
         * 之后判不出它要不要更新。既然这次要求"要么全成、要么全回原样"，
         * 就把它们当成同一次提交的一部分 —— 失败时把刚写的那份删掉、镜像也撤掉。
         */
        let after = (|| -> Result<(), AppError> {
            /*
             * ★ **用户手动「复制」**：新文件要自己说得出「我是从哪一份复制来的」，
             * 所以母本写进**文件尾部**的来源记录（2026-11-04 裁定：详情页只认文件）。
             * 只有这一条路写 `mother` —— 软件内部的自动拷贝不捏造母本。
             */
            let copied = crate::fsx::paths::resolve_in(&user_root, &done.path)?;
            let text = std::fs::read_to_string(&copied).map_err(|_| {
                AppError::internal(messages::text(
                    "ui.ipc.local.152",
                    &[("rel", &done.path.to_string())],
                ))
            })?;
            let with_mother = runtime::provenance::duplicate_from_local(&text, &path);
            crate::fsx::atomic::atomic_write(&copied, with_mother.as_bytes())?;
            /* 复制件是新身份（母本 ID 记进固定属性），并把新 ID 写回副本文件尾 */
            let catalog = runtime::load_released_catalog(&internal)?;
            let tail = runtime::provenance::parse(&with_mother);
            let mut store = runtime::identity::load(&internal).unwrap_or_default();
            let mother_id = runtime::identity::lookup_id(&store, &path);
            let now = runtime::identity::now_unix();
            let merge = runtime::identity::ensure_for_file(
                &mut store,
                &catalog,
                &done.path,
                &done.file_name,
                tail.as_ref(),
                None,
                now,
            );
            let mother_row = mother_id
                .as_ref()
                .and_then(|mid| store.iter().find(|x| x.id == *mid))
                .cloned();
            let copy_snapshot = match mother_row.as_ref() {
                Some(m) => runtime::identity_ops::copy_snapshot_of(m),
                None => runtime::identity::PresetCopySnapshot {
                    source_file_name: path.rsplit('/').next().map(str::to_owned),
                    source_path: Some(path.clone()),
                    ..Default::default()
                },
            };
            let with_id = runtime::provenance::with_identity_id(&with_mother, &merge.identity_id);
            if let Some(id) = store.iter_mut().find(|x| x.id == merge.identity_id) {
                if id.fixed.mother_identity_id.is_none() {
                    id.fixed.mother_identity_id = mother_id;
                }
                if id.fixed.origin_kind.is_none() {
                    id.fixed.origin_kind = Some("copy".to_owned());
                }
                /* 复制件拥有自己的逻辑身份与独立绑定：上游资产键只留在 based_on / upstream */
                runtime::identity_ops::apply_copy_scope(id, mother_row.as_ref(), tail.as_ref());
                id.append_event(runtime::identity::PresetFileEvent {
                    id: runtime::identity::new_event_id(),
                    kind: "copy".to_owned(),
                    at: now,
                    client_version: Some(runtime::structure::APP_VERSION.to_owned()),
                    client_build_kind: Some(
                        runtime::client_identity::current().as_str().to_owned(),
                    ),
                    build_fingerprint: Some(crate::build_fingerprint()),
                    path: Some(done.path.clone()),
                    file_size: Some(with_id.len() as u64),
                    copy: Some(copy_snapshot),
                    binding: None,
                    rebind: None,
                });
            }
            crate::fsx::atomic::atomic_write(&copied, with_id.as_bytes())?;
            runtime::identity::save(&internal, &store)?;

            /* 原文镜像：副本**落盘之后**覆盖一份（副本没有云端来源，能追溯的就是它诞生那一刻） */
            runtime::baseline::refresh_origin_copy(&internal, &user_root, &done.path)?;
            /*
             * 来路账（程序自己的运行索引）：仍记一笔，供排查与"我怎么来的"那一格；
             * 详情页的来源版本 / 发布线只读文件尾部记录，不读这本账。
             */
            let mother = runtime::source_ledger::provenance_of(&internal, &path);
            runtime::source_ledger::record_copy(&internal, &done.path, &path, mother.as_ref())?;
            Ok(())
        })();

        if let Err(e) = after {
            /* 回滚：刚写出来的那份与它的镜像都撤掉（母本那份一个字节没动过） */
            if let Ok(p) = crate::fsx::paths::resolve_in(&user_root, &done.path) {
                let _ = std::fs::remove_file(p);
            }
            let _ = runtime::baseline::remove_origin_copy(&internal, &done.path);
            return Err(e);
        }
        Ok(LocalFileIdentityDto {
            path: done.path,
            file_name: done.file_name,
            adjusted: done.adjusted,
        })
    })
}

use runtime::preset_scope::{BasedOn, TrackKey, UpdateBinding, UpstreamRef};

/// 一份本地预设当前的四层身份与绑定状态（切换绑定 / 重新绑定后回给界面）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetBindingDto {
    pub identity_id: String,
    pub path: String,
    pub file_name: String,
    pub logical_key: Option<String>,
    pub based_on: Option<BasedOn>,
    pub upstream: Option<UpstreamRef>,
    pub update_binding: UpdateBinding,
    pub track: Option<TrackKey>,
}

fn binding_dto(id: &runtime::identity::PresetIdentity) -> PresetBindingDto {
    PresetBindingDto {
        identity_id: id.id.clone(),
        path: id.path.clone(),
        file_name: id.file_name.clone(),
        logical_key: id.logical_key.clone(),
        based_on: id.based_on.clone(),
        upstream: id.upstream.clone(),
        update_binding: id.effective_binding(),
        track: id.track.clone(),
    }
}

/// 切换「跟随上游更新」绑定：只写身份账，不改预设 TOML、不丢来源与历史。
///
/// 三态：`following` ↔ `paused` 可互相切换；`detached` 只能由普通操作进入，
/// 不能通过这里从 Detached 直接恢复（必须走 [`rebind_preset_upstream`]）。
#[tauri::command]
pub async fn set_preset_update_binding(
    app: AppHandle,
    identity_id: Option<String>,
    path: Option<String>,
    binding: String,
) -> Result<PresetBindingDto, AppError> {
    traced("setPresetUpdateBinding", |_| {
        let internal = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let target_binding = runtime::preset_binding::parse_binding(&binding).ok_or_else(|| {
            AppError::invalid_argument(messages::text("ui.runtime.local.521", &[]))
        })?;
        let updated = runtime::identity_ops::set_update_binding(
            &internal,
            &user_root,
            identity_id.as_deref(),
            path.as_deref(),
            target_binding,
        )?;
        super::notify_app_state(&app);
        Ok(binding_dto(&updated))
    })
}

/// 显式把一份本地预设重新绑定到某个上游资产（必须通过机型 / 版本 / 目录唯一性校验）。
#[tauri::command]
pub async fn rebind_preset_upstream(
    app: AppHandle,
    identity_id: Option<String>,
    path: Option<String>,
    asset_key: String,
) -> Result<PresetBindingDto, AppError> {
    traced("rebindPresetUpstream", |_| {
        let internal = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let updated = runtime::identity_ops::rebind_upstream(
            &internal,
            &user_root,
            identity_id.as_deref(),
            path.as_deref(),
            &asset_key,
        )?;
        super::notify_app_state(&app);
        Ok(binding_dto(&updated))
    })
}

/// 逻辑预设显示名（跨分支共享，不写任何实例文件）；传空清除覆盖。
#[tauri::command]
pub async fn set_logical_preset_name(
    app: AppHandle,
    logical_key: String,
    name: Option<String>,
) -> Result<runtime::logical_presets::LogicalPresetEntry, AppError> {
    traced("setLogicalPresetName", |_| {
        let internal = internal_root(&app)?;
        let entry =
            runtime::logical_presets::set_display_name(&internal, &logical_key, name.as_deref())?;
        super::notify_app_state(&app);
        Ok(entry)
    })
}

/// 一台机型 / 一个版本对应的「本地那份」+ 它带的校准值（校准页的初值与保存落点）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCopyCalibrationDto {
    pub file_name: String,
    /// 相对用户根的落点（`presets-local/…`）—— 保存校准时把它交回来
    pub path: String,
    /// 三轴偏移；缺一个轴就是 `null`（不拿半个基准充数）
    pub axes: Option<crate::ipc::Axes>,
    /// 涂胶速度限速；读不出来是 `null`
    pub speed: Option<f64>,
}

/// **这台机型 / 这个版本，「本地那份」在哪**（按归属匹配，盘当底账）。
///
/// 找法（有先后）：**底账正用着的那一份**（origin=local 且归属匹配）> 用户目录里
/// 第一份匹配的。匹配按**归属**（`# machine:` / `# variant:` 写下的值，目录里对得上
/// 就用规范写法，没写全才回落来源记录，见 [`owner_of`]）；只有能读的 TOML 预设算数
/// （读不出来的那份即便归属对得上也不能用）。
///
/// 两个消费者**共用这一处口径**：校准页取初值 / 存回（[`get_local_copy_for`]）与
/// 首页「复制后处理脚本」拼 `--Toml`（[`super::get_post_process_command`]）。
/// 一份都没有 ⇒ `None`（**不是错误**：还没另存过自己的一份）。
pub(crate) fn local_copy_for(
    internal_root: &std::path::Path,
    user_root: &std::path::Path,
    catalog: &runtime::Catalog,
    machine_id: &str,
    version_id: &str,
) -> Result<Option<runtime::local::LocalFile>, AppError> {
    let files = runtime::local::local_files(user_root);
    /* 候选 = 归属对得上 + 是能读的 TOML（读不出来的那份即便匹配也不能当基准） */
    let matched: Vec<&runtime::local::LocalFile> = files
        .iter()
        .filter(|f| f.kind == Some(runtime::catalog::kind::PRESET))
        .filter(|f| f.state == Some(runtime::local::LocalState::Ok))
        .filter(|f| {
            let owner = runtime::local::owner_of(catalog, f);
            owner.0.as_deref() == Some(machine_id) && owner.1.as_deref() == Some(version_id)
        })
        .collect();

    /*
     * 挑「我那一份」的次序（2026-10-17 定死）：
     *
     *   ① 底账里**正在使用**的那份（用户明确选过它）
     *   ② **最近改过**的那份（mtime 新 → 旧；文件系统没给 mtime 的排最后）
     *   ③ 文件名（同一个 mtime 的平手局，保证结果每次都一样）
     *
     * ★ 原来最后一步是 `matched.first()` —— 那是目录遍历顺序，等于**随机挑一份**。
     *   同一版本下有几份副本（`… copy….toml`）时，首页「预设文件」就会显示成
     *   其中某一份，作者看到的正是这个（「他为什么显示复制出来的」）。
     *   显示层已经改看套餐名（`Preset::bundleName`），但**写校准/后处理用的哪一份**
     *   仍由这里决定 —— 所以这一处必须可复现、且优先挑用户真在用的那份。
     */
    let active = runtime::app_state::active_preset(internal_root)?;
    let by_active = active
        .as_ref()
        .filter(|a| a.origin == runtime::state::ActiveOrigin::Local)
        .and_then(|a| a.path.as_deref())
        .and_then(|p| matched.iter().find(|f| f.path == p).copied());
    let pick = by_active.or_else(|| {
        let mut rest: Vec<&runtime::local::LocalFile> = matched.clone();
        rest.sort_by(|a, b| {
            b.modified_unix
                .cmp(&a.modified_unix)
                .then_with(|| a.path.cmp(&b.path))
        });
        rest.first().copied()
    });
    Ok(pick.cloned())
}

/// **这台机型 / 这个版本，本地那份在哪**（校准页：初值从它读、保存写它）。
///
/// 匹配口径在 [`local_copy_for`]（与首页后处理命令共用同一处）。
/// 一份都没有 / 都读不出来 ⇒ `None`：校准页照旧显示云端默认值，**保存会被拦**
/// （"先下载才有得存"—— 校准的对象是用户的工作副本，云端基线永远不可变）。
#[tauri::command]
pub async fn get_local_copy_for(
    app: AppHandle,
    machine_id: String,
    version_id: String,
) -> Result<Option<LocalCopyCalibrationDto>, AppError> {
    traced("getLocalCopyFor", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        let Some(f) = local_copy_for(&root, &user_root, &catalog, &machine_id, &version_id)? else {
            return Ok(None);
        };

        let text = runtime::local::read_text(&user_root, &f.path)?;
        let calib = runtime::local::calibration_of(&catalog, &text);
        Ok(Some(LocalCopyCalibrationDto {
            file_name: f.file_name.clone(),
            path: f.path.clone(),
            axes: calib.axes().map(|(x, y, z)| crate::ipc::Axes { x, y, z }),
            speed: calib.speed,
        }))
    })
}

/// **把校准值写进「我的那一份」**（2026-10-08 作者改判：偏移随工作副本走，
/// `index/offsets.json` 那个只写不读的孤岛退役）。
///
/// 三个值都从**注册表派生**的位置改（`toolhead.offset.x/y/z` → 对应 TOML 键），
/// [`crate::presetdata::patch`] 只换那个值 —— 注释、键序、来源记录全程一个字节不动；
/// 写完就是那份工作副本的新内容（原子替换）。
///
/// 只认「本地文件」那一格（[`runtime::local::read_text`] / [`runtime::local::write_text`]
/// 的前缀 + 防穿越两道闸）：云端基线不可变 —— 没有副本就先下载，校准不落别处。
#[tauri::command]
pub async fn save_preset_calibration(
    app: AppHandle,
    path: String,
    axes: crate::ipc::Axes,
) -> Result<(), AppError> {
    traced("savePresetCalibration", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let catalog = runtime::load_released_catalog(&root)?;
        let mut text = runtime::local::read_text(&user_root, &path)?;
        for (key, value) in [
            ("toolhead.offset.x", axes.x),
            ("toolhead.offset.y", axes.y),
            ("toolhead.offset.z", axes.z),
        ] {
            text = crate::presetdata::patch::patch_preset_toml(
                &text,
                &catalog.registry.params,
                &crate::presetdata::patch::FieldEdit::new(key, value.to_string()),
            )?;
        }
        /* ★ 校准也是手改：**不碰**原文镜像（手改出来的不是默认值） */
        runtime::local::write_text(&user_root, &path, &text)
    })
}

/// **把一份用户预设移入回收站**（生命周期基准：当前工作区 → 回收站 → 墓碑）。
///
/// 不拦“正在使用 / 有草稿”：用户主动选择即执行。删除前把文件、baseline、来源账、
/// 身份以及备注 / 参数决定 / 历史 / 参数草稿 / 文本草稿完整快照进 `recovery/<id>/`；
/// 随后清 live 指针与账目。任何一步失败用回收快照回滚。
#[tauri::command]
pub async fn delete_local_preset(app: AppHandle, path: String) -> Result<(), AppError> {
    traced("deleteLocalPreset", |_| {
        let root = internal_root(&app)?;
        let user_root = crate::fsx::paths::user_root(&app)?;
        let active = runtime::app_state::active_preset(&root)?;
        let draft = runtime::app_state::draft(&root)?;
        let text_draft = runtime::app_state::text_draft(&root)?;
        let was_active = active.as_ref().is_some_and(|a| {
            a.origin == runtime::state::ActiveOrigin::Local
                && a.path.as_deref() == Some(path.as_str())
        });
        let had_draft = draft.as_ref().is_some_and(|d| {
            d.origin == runtime::state::ActiveOrigin::Local
                && d.path.as_deref() == Some(path.as_str())
        });
        let had_text_draft = text_draft.as_ref().is_some_and(|d| d.path == path.as_str());
        let mut state_cleared = false;

        let provenance = runtime::source_ledger::provenance_of(&root, &path);
        let content_id = provenance.as_ref().map(|p| {
            let release = p
                .release_tag
                .as_deref()
                .or(p.dev_rev.as_deref())
                .unwrap_or("unknown");
            let sha = p
                .source_sha256
                .as_deref()
                .or(p.content_digest.as_deref())
                .unwrap_or("unknown");
            let asset = p.cloud_file.as_deref().unwrap_or(&path);
            crate::runtime::asset_release::content_id(
                crate::runtime::catalog::AssetKind::Mkp,
                asset,
                release,
                sha,
            )
        });
        let tail = runtime::local::read_text(&user_root, &path)
            .ok()
            .and_then(|t| runtime::provenance::parse(&t));
        let identity = runtime::identity::identity_of_path(&root, &path, tail.as_ref())
            .ok()
            .flatten();
        let snapshot = runtime::recovery::snapshot_of(
            &root,
            &user_root,
            &path,
            content_id.as_deref(),
            identity.as_ref(),
        );
        let entry = runtime::recovery::create_with_snapshot(
            &root,
            &user_root,
            &path,
            provenance,
            snapshot.clone(),
        )?;
        if let Some(ident) = &identity {
            let _ = runtime::recovery::attach_identity(&root, &entry.id, ident);
        }

        let after = (|| -> Result<(), AppError> {
            if was_active {
                runtime::app_state::clear_active_preset(&root)?;
                state_cleared = true;
            }
            if had_draft {
                runtime::app_state::clear_draft(&root)?;
                state_cleared = true;
            }
            if had_text_draft {
                runtime::app_state::clear_text_draft(&root)?;
                state_cleared = true;
            }
            /* 来源账同步移除：不删的话，同路径下一份手工放的文件会继承旧来源；
            以这份为母本的直接副本同时永久独立（只保留只读历史） */
            let detached = runtime::source_ledger::remove(&root, &path)?;
            if !detached.is_empty() {
                let _ = runtime::identity_ops::detach_paths(&root, &detached);
            }
            /* 备注 / 参数决定与来源 / 修改历史：先由快照保底，再清 live 账 */
            for key in snapshot.remarks.keys() {
                runtime::remarks::remove(&user_root, key)?;
            }
            let mut decision_keys: BTreeSet<&String> = BTreeSet::new();
            decision_keys.extend(snapshot.param_decisions.keys());
            decision_keys.extend(snapshot.param_origins.keys());
            for key in decision_keys {
                runtime::app_state::forget_param_decisions(&root, key)?;
            }
            for key in snapshot.history.keys() {
                runtime::history::clear(&root, key)?;
            }
            /* 身份从注册表移走（快照已随回收条目保存；恢复时放回同一个 ID） */
            let _ = runtime::identity::remove_identity(
                &root,
                &path,
                identity.as_ref().map(|i| i.id.as_str()),
                None,
            );
            Ok(())
        })();

        if let Err(e) = after {
            let rollback = runtime::recovery::restore(&root, &user_root, &entry.id);
            return match rollback {
                Ok(_) => Err(e),
                Err(rb) => Err(e.with_detail(format!(
                    "移入回收站失败后没能把文件退回原处（回收站里那份 id={}），请到「设置 → 回收站」手动恢复：{rb}",
                    entry.id
                ))),
            };
        }
        if let Err(e) = runtime::content::gc(&root) {
            tracing::warn!("内容清理没跑完（不影响这次删除）：{}", e.message);
        }
        if state_cleared {
            super::notify_app_state(&app);
        }
        Ok(())
    })
}

/// **在文件管理器里显示**（第十三层 · 文件外部管理的第一半）：打开 Finder / 资源管理器
/// 并**选中**这份用户文件 —— 拿出去（复制 / 压缩 / 发人 / 备份）全由用户自己来，
/// 不经过 SupportEase 的业务逻辑（"文件外部管理"的含义就这一句）。
///
/// - 只认「本地文件」：路径先过用户根那两道闸（[`runtime::local::reveal_target`]）；
/// - **读不出来的那份也能显示**（文件管理同族：它只是一份文件，打开文件夹不吃内容）；
/// - **一个状态都不碰**：不改使用中指针、不迁移草稿、不进 archive（它只是打开一个窗口）；
/// - 插件只在 Rust 侧调（`dialog:allow-open` 那种 capability 这里不需要）。
#[tauri::command]
pub async fn reveal_in_folder(app: AppHandle, path: String) -> Result<(), AppError> {
    traced("revealInFolder", |_| {
        let user_root = crate::fsx::paths::user_root(&app)?;
        let target = runtime::local::reveal_target(&user_root, &path)?;
        super::reveal::reveal_file(&app, &target)
    })
}

/* ---------- 备注覆盖账（客户端副标题）+ 改归属（2026-10-07） ---------- */

/// **用户改过的备注**整本给界面（键 = 文件身份，见 [`runtime::remarks`] 模块头）。
///
/// 界面拿它叠加在 catalog 版本备注上：账上有 ⇒ 用用户的；没有 ⇒ 用工作台那句。
#[tauri::command]
pub async fn get_preset_remarks(
    app: AppHandle,
) -> Result<std::collections::BTreeMap<String, String>, AppError> {
    traced("getPresetRemarks", |_| {
        let user_root = crate::fsx::paths::user_root(&app)?;
        Ok(runtime::remarks::load(&user_root))
    })
}

/// **改一份预设的备注**（客户端副标题）。`remark` 为 `null` / 空 = 清掉覆盖，
/// 回到工作台写的那句。只动这一本账 —— 文件字节与目录全程不碰。
#[tauri::command]
pub async fn set_preset_remark(
    app: AppHandle,
    key: String,
    remark: Option<String>,
) -> Result<(), AppError> {
    traced("setPresetRemark", |_| {
        let user_root = crate::fsx::paths::user_root(&app)?;
        runtime::remarks::set(&user_root, &key, remark.as_deref())
    })
}

/// **改一份用户预设的归属**（机型 / 版本）：把文件头的 `# machine:` / `# variant:`
/// 两行换成新值（正文一个字节不动）。复制出来的那份从此在列表的机型 / 版本两列
/// 显示你写的这台。
///
/// 两格都由用户说了算：机型、版本都允许自己写（2026-12-08 作者：「用户自己写的
/// 好像不被接受」）。目录里对得上时才用目录的规范写法，对不上就照原文显示。
///
/// 写盘与广播算一笔：落盘成功后立刻通知 AppState，首页 / 抽屉跟着换身份。
#[tauri::command]
pub async fn set_local_preset_machine_version(
    app: AppHandle,
    path: String,
    machine_id: String,
    version_id: String,
) -> Result<(), AppError> {
    traced("setLocalPresetMachineVersion", |_| {
        let machine_id = machine_id.trim();
        let version_id = version_id.trim();
        if machine_id.is_empty() || version_id.is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.ipc.local.098",
                &[],
            )));
        }
        let user_root = crate::fsx::paths::user_root(&app)?;
        /* ★ 改归属只改文件头两行；不写新永久脱离标记，不改身份/绑定/来源谱系 */
        runtime::local::set_machine_variant(&user_root, &path, machine_id, version_id)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/// 把旧摘要身份的 development 副本重绑到当前完整 commit SHA 快照。
///
/// 只改尾部来源记录（追加一条履历），正文一个字节不动；条件不满足就报错，不猜。
#[tauri::command]
pub async fn rebind_dev_snapshot(app: AppHandle, path: String) -> Result<(), AppError> {
    traced("rebindDevSnapshot", |_| {
        let user_root = crate::fsx::paths::user_root(&app)?;
        let internal = internal_root(&app)?;
        let text = runtime::local::read_text(&user_root, &path)?;
        let prov = runtime::provenance::parse(&text);
        let file_name = prov
            .as_ref()
            .and_then(|p| p.latest_version())
            .and_then(|v| v.file.as_deref())
            .and_then(|f| std::path::Path::new(f).file_name())
            .and_then(|n| n.to_str())
            .map(str::to_owned);
        let catalog = runtime::load_released_catalog(&internal)?;
        let dev_rev = catalog.development_revision.clone();
        let expected_sha = file_name
            .as_deref()
            .and_then(|name| catalog.files.iter().find(|f| f.file_name == name))
            .and_then(|f| f.expected_sha())
            .map(str::to_owned);
        let rebound = runtime::local::rebind_dev_snapshot_text(
            &text,
            dev_rev.as_deref(),
            expected_sha.as_deref(),
        )
        .ok_or_else(|| AppError::invalid_argument(messages::text("ui.ipc.local.101", &[])))?;
        runtime::local::write_text(&user_root, &path, &rebound)?;
        super::notify_app_state(&app);
        Ok(())
    })
}

/// 目录里按文件名找一份交付文件（用来给来源记录写上"来源的落点"）。
/// 读不到目录就 `None` —— 那不该拦住一次保存。
fn catalog_lookup(
    root: &std::path::Path,
    file_name: &str,
) -> Option<runtime::catalog::CatalogFile> {
    runtime::load_released_catalog(root)
        .ok()?
        .files
        .into_iter()
        .find(|f| f.file_name == file_name)
}

/// 读用户自己那份的正文。
///
/// **只认 `presets-local/`**：入参是 [`get_local_preset_files`] 给的那条路径，
/// 这里再核一次前缀（别越到 `exports/` `reports/` 去）并过防穿越。
/// 不是 UTF-8 就如实报错 —— 用户自己的文件也一样，读不出来就说读不出来。
#[tauri::command]
pub async fn read_local_preset_text(app: AppHandle, path: String) -> Result<String, AppError> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        traced("readLocalPresetText", |_| {
            let user_root = crate::fsx::paths::user_root(&app)?;
            let rel = path.trim_start_matches('/').to_owned();
            /* 读正文的三道闸在 `runtime::local::read_text` 一处（两条写路也走它那一套） */
            runtime::local::read_text(&user_root, &rel)
        })
    });
    task.await.map_err(|e| {
        AppError::internal(messages::text("ui.ipc.local.100", &[])).with_detail(e.to_string())
    })?
}

#[cfg(test)]
mod history_tests {
    use super::*;
    use crate::runtime::identity::{IdentityAliases, PresetIdentity};

    #[test]
    fn resolve_history_ref_follows_rename_and_marks_missing_sources() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path();
        std::fs::create_dir_all(user.join("presets-local")).unwrap();
        crate::fsx::atomic::atomic_write(&user.join("presets-local/Source renamed.toml"), b"x")
            .unwrap();
        let identities = vec![PresetIdentity {
            id: "pid_src".to_owned(),
            path: "presets-local/Source renamed.toml".to_owned(),
            file_name: "Source renamed.toml".to_owned(),
            aliases: IdentityAliases {
                paths: vec!["presets-local/Source.toml".to_owned()],
                ..Default::default()
            },
            ..Default::default()
        }];

        /* 按身份 ID 找到改名后的当前位置 */
        let by_id = resolve_history_ref(
            &identities,
            user,
            Some("pid_src"),
            Some("presets-local/Source.toml"),
            Some("Source.toml"),
        );
        assert!(by_id.locatable);
        assert_eq!(
            by_id.path.as_deref(),
            Some("presets-local/Source renamed.toml")
        );
        assert_eq!(by_id.file_name.as_deref(), Some("Source renamed.toml"));

        /* 没有身份 ID 时按旧路径仍能通过身份别名找到 */
        let by_path = resolve_history_ref(
            &identities,
            user,
            None,
            Some("presets-local/Source.toml"),
            Some("Source.toml"),
        );
        assert!(by_path.locatable);
        assert_eq!(by_path.identity_id.as_deref(), Some("pid_src"));

        /* 来源已不在本机：只回记录值，不猜文件 */
        let gone = resolve_history_ref(
            &identities,
            user,
            Some("pid_gone"),
            Some("presets-local/Gone.toml"),
            Some("Gone.toml"),
        );
        assert!(!gone.locatable);
        assert_eq!(gone.file_name.as_deref(), Some("Gone.toml"));
        assert_eq!(gone.path.as_deref(), Some("presets-local/Gone.toml"));
    }
}

#[cfg(test)]
mod draft_source_tests {
    use super::*;

    fn local_draft(path: &str, sha: &str) -> runtime::state::PresetDraft {
        runtime::state::PresetDraft {
            draft_schema: runtime::state::DRAFT_SCHEMA,
            origin: runtime::state::ActiveOrigin::Local,
            source_file_name: "A1.toml".to_owned(),
            path: Some(path.to_owned()),
            content_id: None,
            source_sha256: sha.to_owned(),
            text: String::new(),
            updated_unix: 1,
        }
    }

    fn empty_catalog() -> runtime::catalog::Catalog {
        runtime::catalog::Catalog::default()
    }

    #[test]
    fn a_local_draft_stays_valid_while_its_source_is_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path();
        std::fs::create_dir_all(user.join("presets-local")).unwrap();
        let raw = "speed = 1\n";
        crate::fsx::atomic::atomic_write(&user.join("presets-local/A1.toml"), raw.as_bytes())
            .unwrap();
        let draft = local_draft(
            "presets-local/A1.toml",
            &runtime::provenance::sha256_hex(raw),
        );
        assert!(!draft_source_externally_changed(
            dir.path(),
            user,
            &empty_catalog(),
            &draft
        ));
    }

    #[test]
    fn an_externally_edited_or_removed_source_invalidates_the_draft() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path();
        std::fs::create_dir_all(user.join("presets-local")).unwrap();
        let rel = "presets-local/A1.toml";
        let raw = "speed = 1\n";
        crate::fsx::atomic::atomic_write(&user.join(rel), raw.as_bytes()).unwrap();
        let draft = local_draft(rel, &runtime::provenance::sha256_hex(raw));

        /* 外部改了一个字节 ⇒ 认账失败 */
        crate::fsx::atomic::atomic_write(&user.join(rel), "speed = 2\n".as_bytes()).unwrap();
        assert!(draft_source_externally_changed(
            dir.path(),
            user,
            &empty_catalog(),
            &draft
        ));

        /* 外部把文件删了 ⇒ 同样认账失败 */
        std::fs::remove_file(user.join(rel)).unwrap();
        assert!(draft_source_externally_changed(
            dir.path(),
            user,
            &empty_catalog(),
            &draft
        ));
    }

    #[test]
    fn a_cloud_draft_invalidates_when_its_catalog_entry_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let draft = runtime::state::PresetDraft {
            origin: runtime::state::ActiveOrigin::Preset,
            source_file_name: "A1-fast.toml".to_owned(),
            path: None,
            ..local_draft("", "abc")
        };
        /* 目录里没有这一份 ⇒ 算不出当前指纹 ⇒ 认账失败 */
        assert!(draft_source_externally_changed(
            dir.path(),
            dir.path(),
            &empty_catalog(),
            &draft
        ));
    }
}
