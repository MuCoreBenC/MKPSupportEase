//! 统一资产解析器 —— 版本选择的**唯一出口**。
//!
//! 任何入口（预设页单独下载、首页套餐下载）都调用 [`resolve_assets`]，不在页面层
//! 自行比较版本。MKP 按客户端兼容性选最新兼容版本；切片器直接取最新。
//!
//! 兼容判据最终只看 `schema_version` + `required_capabilities`；
//! `min_client` / 结构签名只做快速筛选（快速筛选拿不到时也不误判为不兼容）。

use super::asset_release::compare_version;
use super::catalog::{AssetKind, AssetRelease, CompatibilityRule, ReleaseStatus};

/// 客户端能力声明。构建时由代码维护，不由用户填写。
#[derive(Debug, Clone, Default)]
pub struct ClientCapabilities {
    pub supported_schema_versions: Vec<u32>,
    pub capabilities: Vec<String>,
    /// 当前客户端版本（APP_VERSION）。适用范围上下界用；缺就不猜上界。
    pub client_version: Option<String>,
}

impl ClientCapabilities {
    pub fn supports_schema(&self, v: u32) -> bool {
        self.supported_schema_versions.contains(&v)
    }
    pub fn has_capability(&self, name: &str) -> bool {
        self.capabilities.iter().any(|c| c == name)
    }
}

/// 一次解析请求。
#[derive(Debug, Clone)]
pub struct AssetRequest {
    pub asset_kind: AssetKind,
    pub asset_key: String,
}

/// 六档兼容结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatResult {
    Compatible,
    CompatibleWithMigration,
    UnsupportedSchema,
    /// 客户端不在这一版声明的版本范围里（与 Schema 不符是两件事，不许共用一个结果）
    OutOfClientRange,
    MissingCapability,
    InvalidDeclaration,
    InvalidContent,
    /// 没有任何可用候选（撤回 / 通道不符 / 索引为空）
    NoCandidate,
}

impl CompatResult {
    pub fn allows_use(self) -> bool {
        matches!(self, Self::Compatible | Self::CompatibleWithMigration)
    }
}

/// 一份资产的解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub asset_kind: AssetKind,
    pub asset_key: String,
    /// 选中的发布；无兼容候选时为 `None`
    pub chosen: Option<AssetRelease>,
    pub compat: CompatResult,
    /// 发布身份类型（五类稳定词）；未选中时按请求资产推断。
    pub identity: Option<String>,
    /// 字段级兼容详情（工作台用；客户端简洁展示可忽略）
    pub field_verdict: Option<super::structure::FieldVerdict>,
    /// 实际命中的发布版本
    pub matched_release_version: Option<String>,
    /// 从哪个更高版本回落（没有回落为 None）
    pub fallback_from_version: Option<String>,
    /// 回落原因（人读）
    pub fallback_reason: Option<String>,
    /// 命中发布的内容变化类型
    pub content_kind: String,
    /// 候选里按版本最新的发布版本（不管兼容与否）—— 版本发现事实
    pub latest_version: Option<String>,
    /// 最新版本对当前客户端的兼容结果
    pub latest_compat: Option<CompatResult>,
    /// 最新版不能用的原因（人读）
    pub latest_reason: Option<String>,
    /// 最新版声明的适用客户端版本下界
    pub latest_min_client: Option<String>,
    /// 最新版声明的适用客户端版本上界（不含）
    pub latest_max_client_exclusive: Option<String>,
    /// 最新版声明的目标客户端名单
    pub latest_targets: Vec<String>,
}

/// 发布声明的客户端适用范围：发布自带优先，缺了才退目录规则。
fn effective_client_range(
    release: &AssetRelease,
    rules: &[CompatibilityRule],
) -> (Option<String>, Option<String>) {
    let in_rule = release.compatibility.as_ref().and_then(|c| {
        rules.iter().find(|r| {
            r.schema_version == c.schema_version
                && r.required_capabilities == c.required_capabilities
                && !r.min_client.is_empty()
        })
    });
    let declared = release
        .client_version_range
        .as_ref()
        .filter(|r| r.min.is_some() || r.max_exclusive.is_some());
    let min = declared.and_then(|r| r.min.clone()).or_else(|| {
        in_rule
            .map(|r| r.min_client.clone())
            .filter(|s| !s.is_empty())
    });
    let max = declared
        .and_then(|r| r.max_exclusive.clone())
        .or_else(|| in_rule.and_then(|r| r.max_client_exclusive.clone()));
    (min, max)
}

fn blocking_reason(compat: CompatResult, field_reason: Option<&str>) -> Option<String> {
    if compat.allows_use() {
        return None;
    }
    if let Some(reason) = field_reason.filter(|s| !s.is_empty()) {
        return Some(reason.to_owned());
    }
    Some(match compat {
        CompatResult::OutOfClientRange => "当前客户端不在该版本声明的版本范围内".to_owned(),
        CompatResult::UnsupportedSchema => "当前客户端不支持该版本的数据结构".to_owned(),
        CompatResult::MissingCapability => "当前客户端缺少该版本要求的能力".to_owned(),
        CompatResult::InvalidDeclaration => "该版本的兼容声明无效".to_owned(),
        CompatResult::InvalidContent => "该版本内容校验不通过".to_owned(),
        CompatResult::NoCandidate => "没有可用发布".to_owned(),
        CompatResult::Compatible | CompatResult::CompatibleWithMigration => {
            "该版本不兼容当前客户端".to_owned()
        }
    })
}

/// 解析器的全部输入。
pub struct ResolveInput<'a> {
    pub releases: &'a [AssetRelease],
    pub rules: &'a [CompatibilityRule],
    pub channel: Option<&'a str>,
    pub client: &'a ClientCapabilities,
    pub requests: &'a [AssetRequest],
    /// 目录字段清单；缺 = 字段级判定 Unknown
    pub field_manifest: Option<&'a super::structure::FieldManifest>,
}

/// 最终兼容判定：委托 `compat::judge` 四段判，再映射回本模块的结果枚举。
///
/// - 范围：**发布自带优先**（`AssetRelease.client_version_range`），缺了才退目录规则；
/// - 自洽：`required_fields` 必须都在这份发布自己的 manifest 里（缺 ⇒ 声明无效）；
/// - 客户端能力：`required_fields` 必须都在 `capability::manifest().parsed` 里；
/// - 不再读发布方登记的 `clientFields`（已退役）。
fn judge_compatibility(
    compat: &super::catalog::Compatibility,
    rules: &[CompatibilityRule],
    client: &ClientCapabilities,
    catalog_manifest: Option<&super::structure::FieldManifest>,
    release_manifest: Option<&super::structure::FieldManifest>,
    required_fields: &[String],
    declared_range: Option<&super::catalog::ClientVersionRange>,
) -> (CompatResult, Option<super::structure::FieldVerdict>) {
    /* 发布自洽：声明的必需字段必须在发布自己的 manifest 里（缺了是声明无效，不是客户端问题）。 */
    let manifest = release_manifest.or(catalog_manifest);
    if !required_fields.is_empty() {
        let present: std::collections::BTreeSet<&str> = manifest
            .map(|m| {
                m.fields
                    .iter()
                    .filter_map(|f| f.path.rsplit('.').next())
                    .collect()
            })
            .unwrap_or_default();
        let missing: Vec<String> = required_fields
            .iter()
            .filter(|name| !present.contains(name.as_str()))
            .cloned()
            .collect();
        if !missing.is_empty() {
            return (
                CompatResult::InvalidDeclaration,
                Some(super::structure::FieldVerdict {
                    verdict: "Incompatible",
                    missing_fields: missing.clone(),
                    reason: format!(
                        "发布声明要求字段 {}，但这份发布不含它们",
                        missing.join("、")
                    ),
                    ..Default::default()
                }),
            );
        }
    }

    /*
     * 版本范围：发布自带优先，缺了才退目录规则（按 schema_version + capabilities 找条目）。
     * `targetClientVersions` 名单已在 `resolve_one` 的候选过滤里先判过，这里只判区间。
     */
    let in_rule = rules.iter().find(|r| {
        r.schema_version == compat.schema_version
            && r.required_capabilities == compat.required_capabilities
    });
    let declared = declared_range.filter(|r| r.min.is_some() || r.max_exclusive.is_some());
    let min_client = declared
        .and_then(|r| r.min.as_deref())
        .or_else(|| in_rule.map(|r| r.min_client.as_str()));
    let max_exclusive = declared
        .and_then(|r| r.max_exclusive.as_deref())
        .or_else(|| in_rule.and_then(|r| r.max_client_exclusive.as_deref()));

    let caps = super::capability::manifest();
    let facts = super::compat::ClientFacts {
        version: client.client_version.as_deref().unwrap_or(""),
        supported_schema_versions: &client.supported_schema_versions,
        capabilities: &client.capabilities,
        parsed: &caps.parsed,
    };
    let no_targets: Vec<String> = Vec::new();
    let decl = super::compat::Declaration {
        targets: &no_targets,
        min_client,
        max_client_exclusive: max_exclusive,
        schema_version: Some(compat.schema_version),
        required_capabilities: &compat.required_capabilities,
        required_fields,
    };
    let v = super::compat::judge(&decl, &facts);

    /* 段 → 兼容结果：版本不符 / schema 不符 / 缺能力 / 缺字段 各归各的档。 */
    if v.version.pass == Some(false) {
        return (CompatResult::OutOfClientRange, None);
    }
    if v.schema.pass == Some(false) {
        return (CompatResult::UnsupportedSchema, None);
    }
    if v.capability.pass == Some(false) {
        return (CompatResult::MissingCapability, None);
    }
    if v.field.pass == Some(false) {
        return (
            CompatResult::MissingCapability,
            Some(super::structure::FieldVerdict {
                verdict: "Incompatible",
                missing_fields: v.field.missing.clone(),
                reason: format!(
                    "客户端不认识字段 {}，需要更新客户端",
                    v.field.missing.join("、")
                ),
                ..Default::default()
            }),
        );
    }
    (CompatResult::Compatible, None)
}

/// 快速筛选：签名或最低客户端命中即可。只缩小候选，不产生最终结论。
/// 缺规则时返回 true（不因为规则表没登记就把候选全砍掉）——最终判据会兜住。
fn quick_filter(release: &AssetRelease, rules: &[CompatibilityRule]) -> bool {
    let Some(declared) = release.compatibility.as_ref() else {
        return true;
    };
    let Some(rule) = rules.iter().find(|r| {
        r.schema_version == declared.schema_version
            && r.required_capabilities == declared.required_capabilities
    }) else {
        return true;
    };
    // 快速筛选当前没有版本号入参（客户端版本由调用方在索引层声明），
    // 这里只保留"规则存在即候选"，真正的取舍交给最终判据。
    !rule.min_client.is_empty()
}

/// 统一解析入口。选择顺序（Spec §5.2）：
/// 通道 → 资产 → 状态 → 快速筛选 → 最终兼容 → 按系列序号取最大 / 切片器取最新。
pub fn resolve_assets(input: &ResolveInput<'_>) -> Vec<Resolution> {
    input
        .requests
        .iter()
        .map(|req| resolve_one(req, input))
        .collect()
}

fn resolve_one(req: &AssetRequest, input: &ResolveInput<'_>) -> Resolution {
    let candidates: Vec<&AssetRelease> = input
        .releases
        .iter()
        .filter(|r| r.asset_kind == req.asset_kind && r.asset_key == req.asset_key)
        .filter(|r| r.status == ReleaseStatus::Active)
        /* 通道过滤：assetReleases 只登记正式发布的快照（Tag 身份），开发快照不进索引、
        只在 developmentRevision 里滚动。因此索引中的 release 对 official / development
        两种通道都可见——通道差异体现在 based_on 的判定分叉，不在这里砍候选。 */
        .filter(|_| matches!(input.channel, None | Some("official") | Some("development")))
        .filter(|r| quick_filter(r, input.rules))
        .collect();

    if candidates.is_empty() {
        return Resolution {
            asset_kind: req.asset_kind,
            asset_key: req.asset_key.clone(),
            chosen: None,
            compat: CompatResult::NoCandidate,
            identity: None,
            field_verdict: None,
            matched_release_version: None,
            fallback_from_version: None,
            fallback_reason: None,
            content_kind: String::new(),
            latest_version: None,
            latest_compat: None,
            latest_reason: None,
            latest_min_client: None,
            latest_max_client_exclusive: None,
            latest_targets: Vec::new(),
        };
    }

    if req.asset_kind == AssetKind::Slicer {
        let newest = candidates
            .into_iter()
            .max_by(|a, b| compare_version(AssetKind::Slicer, &a.version, &b.version))
            .cloned();
        let identity = newest
            .as_ref()
            .and_then(|r| super::asset_release::parse_identity(&r.tag))
            .map(|id| id.kind().to_owned());
        let latest_version = newest.as_ref().map(|r| r.version.clone());
        return Resolution {
            asset_kind: req.asset_kind,
            asset_key: req.asset_key.clone(),
            chosen: newest,
            compat: CompatResult::Compatible,
            identity,
            field_verdict: None,
            matched_release_version: None,
            fallback_from_version: None,
            fallback_reason: None,
            content_kind: String::new(),
            latest_version,
            latest_compat: None,
            latest_reason: None,
            latest_min_client: None,
            latest_max_client_exclusive: None,
            latest_targets: Vec::new(),
        };
    }

    // MKP：先判兼容，再按 targetClientVersions 选对应发布；命中集合里才取最新。
    let client_version = input.client.client_version.as_deref().unwrap_or("");
    let targets = |r: &AssetRelease| {
        r.target_client_versions.is_empty()
            || r.target_client_versions.iter().any(|v| v == client_version)
    };
    let has_targets = candidates
        .iter()
        .any(|r| !r.target_client_versions.is_empty());
    let all_judged: Vec<(
        &AssetRelease,
        CompatResult,
        Option<super::structure::FieldVerdict>,
    )> = candidates
        .iter()
        .map(|r| {
            let (c, verdict) = match r.compatibility.as_ref() {
                Some(c) => judge_compatibility(
                    c,
                    input.rules,
                    input.client,
                    input.field_manifest,
                    r.field_manifest.as_ref(),
                    &r.required_fields,
                    r.client_version_range.as_ref(),
                ),
                None => (CompatResult::InvalidDeclaration, None),
            };
            (*r, c, verdict)
        })
        .collect();
    /*
     * 版本发现层事实：候选里按版本最新的那一版（不管当前客户端能不能用）。
     * 兼容性判断单独放在 `compat` / `chosen` 里；最新版不可用时把原因与要求范围一起带给前端，
     * 前端不再自己比较版本或从字段里拼兼容结论。
     */
    let latest_meta = all_judged
        .iter()
        .max_by(|a, b| compare_version(AssetKind::Mkp, &a.0.version, &b.0.version))
        .map(|(r, c, v)| {
            let (min, max) = effective_client_range(r, input.rules);
            (
                Some(r.version.clone()),
                Some(*c),
                blocking_reason(*c, v.as_ref().map(|x| x.reason.as_str())),
                min,
                max,
                r.target_client_versions.clone(),
            )
        })
        .unwrap_or((None, None, None, None, None, Vec::new()));
    let (
        latest_version,
        latest_compat,
        latest_reason,
        latest_min_client,
        latest_max_client_exclusive,
        latest_targets,
    ) = latest_meta;

    let mut targeted: Vec<_> = all_judged
        .iter()
        .filter(|(r, _, _)| !has_targets || targets(r))
        .map(|(r, c, v)| (*r, *c, v.clone()))
        .collect();
    targeted.sort_by(|a, b| compare_version(AssetKind::Mkp, &a.0.version, &b.0.version));
    /*
     * 没有可用候选时，把**最高候选的真实原因**留下来（`OutOfClientRange` /
     * `UnsupportedSchema` / `MissingCapability`…），不再一律报 `NoCandidate` 让人查不出卡在哪。
     */
    let reject_reason = targeted
        .iter()
        .max_by(|a, b| compare_version(AssetKind::Mkp, &a.0.version, &b.0.version))
        .map(|(_, c, _)| *c)
        .unwrap_or(CompatResult::NoCandidate);
    if let Some((release, compat, field_verdict)) =
        targeted.into_iter().rfind(|(_, c, _)| c.allows_use())
    {
        /* 回落来源：更高版本被判不可用，且属于当前目标或破坏性删除。 */
        let fallback = all_judged
            .iter()
            .filter(|(r, c, _)| {
                !c.allows_use()
                    && compare_version(AssetKind::Mkp, &r.version, &release.version)
                        == std::cmp::Ordering::Greater
                    && (targets(r) || r.content_kind == "breakingDelete")
            })
            .max_by(|a, b| compare_version(AssetKind::Mkp, &a.0.version, &b.0.version));
        let (fallback_from_version, fallback_reason) = fallback
            .map(|(r, _, v)| {
                (
                    Some(r.version.clone()),
                    Some(
                        v.as_ref()
                            .map(|x| x.reason.clone())
                            .unwrap_or_else(|| format!("{} 发布不适用于当前客户端", r.version)),
                    ),
                )
            })
            .unwrap_or((None, None));
        return Resolution {
            identity: super::asset_release::parse_identity(&release.tag)
                .map(|id| id.kind().to_owned()),
            asset_kind: req.asset_kind,
            asset_key: req.asset_key.clone(),
            chosen: Some(release.clone()),
            compat,
            field_verdict,
            matched_release_version: Some(release.version.clone()),
            fallback_from_version,
            fallback_reason,
            content_kind: release.content_kind.clone(),
            latest_version,
            latest_compat,
            latest_reason,
            latest_min_client,
            latest_max_client_exclusive,
            latest_targets,
        };
    }
    let field_rejected = all_judged
        .iter()
        .find_map(|(_, _, v)| v.as_ref().filter(|v| v.verdict == "Incompatible").cloned());
    Resolution {
        asset_kind: req.asset_kind,
        asset_key: req.asset_key.clone(),
        chosen: None,
        compat: reject_reason,
        identity: None,
        fallback_reason: field_rejected.as_ref().map(|v| v.reason.clone()),
        field_verdict: field_rejected,
        matched_release_version: None,
        fallback_from_version: None,
        content_kind: String::new(),
        // 没有兼容候选时也要保留最新版是谁，不能把「不兼容」说成「没有版本」
        latest_version,
        latest_compat,
        latest_reason: latest_reason.or_else(|| blocking_reason(reject_reason, None)),
        latest_min_client,
        latest_max_client_exclusive,
        latest_targets,
    }
}

/// 本构建支持的结构版本。与前端 `src/api/assetCapabilities.ts` 同一份事实；
/// 新增一代结构时两处一起改，测试钉死同步。
pub const SUPPORTED_SCHEMA_VERSIONS: &[u32] = &[1, 2];

/// 客户端**已实现**的功能能力清单（能力名的唯一来源，代码维护）。
///
/// 发布声明里的 `requiredCapabilities` 只能拿它比；目录/规则表不许再替客户端声明。
/// 目前为空：能力名要在真正实现某项功能时加进来，并同时加一条用例。
pub const CAPABILITIES: &[&str] = &[];

/// 下载闸的结果。索引未就绪时回退（`IndexNotReady`），让现有目录级校验照常工作；
/// 索引已就绪但无兼容候选时拒绝（`NotSupported`），不取字节、不落盘。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateError {
    IndexNotReady,
    NotSupported {
        asset_key: String,
        compat: CompatResult,
    },
}

/// catalog 级兼容闸的错误：读不了这一代目录，取字节之前就停。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogGateError {
    Incompatible,
}

/// 与 [`super::structure::can_read`] 同一判据：结构签名命中，或客户端版本满足最低要求。
/// 空签名是老目录的"没声明"，不据此拒绝；不兼容 ⇒ 不下载、不换目录。
pub fn gate_catalog(catalog: &super::catalog::Catalog) -> Result<(), CatalogGateError> {
    let signature = catalog.structure_signature.as_str();
    if !signature.is_empty()
        && !super::structure::can_read(signature, catalog.min_client_version.as_deref())
    {
        return Err(CatalogGateError::Incompatible);
    }
    /* 适用范围上限：当前签名对应的规则若声明了上限，超出的客户端不许取字节。
    新 Catalog 一定带这条规则；老目录（规则为空）不据此拒绝。 */
    if let Some(rule) = catalog
        .compatibility_rules
        .iter()
        .find(|r| r.signature == signature && !r.signature.is_empty())
    {
        if !rule
            .max_client_exclusive
            .as_deref()
            .unwrap_or("")
            .is_empty()
            && !super::structure::client_in_range(
                super::structure::APP_VERSION,
                &rule.min_client,
                rule.max_client_exclusive.as_deref(),
            )
        {
            return Err(CatalogGateError::Incompatible);
        }
    }
    Ok(())
}

/// 三个下载入口共用的闸：索引非空即严格模式，只放行解析出的兼容版本。
/// 返回的 `AssetRelease.tag` 是这次实际使用的版本身份，供下载记录追溯。
pub fn gate_download_resolution(
    catalog: &super::catalog::Catalog,
    kind: super::catalog::AssetKind,
    asset_key: &str,
) -> Result<Resolution, GateError> {
    if catalog.asset_releases.is_empty() {
        return Err(GateError::IndexNotReady);
    }
    let client = ClientCapabilities {
        supported_schema_versions: SUPPORTED_SCHEMA_VERSIONS.to_vec(),
        capabilities: vec![],
        client_version: Some(super::structure::APP_VERSION.to_owned()),
    };
    let requests = [AssetRequest {
        asset_kind: kind,
        asset_key: asset_key.to_owned(),
    }];
    let mut out = resolve_assets(&ResolveInput {
        releases: &catalog.asset_releases,
        rules: &catalog.compatibility_rules,
        channel: catalog.source_channel.as_deref(),
        client: &client,
        requests: &requests,
        field_manifest: None,
    });
    let res = out.pop().ok_or(GateError::IndexNotReady)?;
    if res.chosen.is_none() {
        return Err(GateError::NotSupported {
            asset_key: asset_key.to_owned(),
            compat: res.compat,
        });
    }
    Ok(res)
}

pub fn gate_download(
    catalog: &super::catalog::Catalog,
    kind: super::catalog::AssetKind,
    asset_key: &str,
) -> Result<super::catalog::AssetRelease, GateError> {
    gate_download_resolution(catalog, kind, asset_key).map(|r| {
        r.chosen
            .expect("gate_download_resolution already checked chosen")
    })
}

/// 按交付文件找它**自己**的资产发布记录（不按兼容过滤，只取该 assetKey 的最新 Active）。
///
/// 来源记录必须用这个函数取值 —— 绝不取 `catalog.asset_releases.first()`：
/// 多资产目录下第一条可能是别的机型，记进来的 Tag 就是假的。
/// 索引为空或该资产没发布过时返回 `None`（照实说不知道，不编）。
pub fn release_of_file(
    catalog: &super::catalog::Catalog,
    file: &super::catalog::CatalogFile,
) -> Option<super::catalog::AssetRelease> {
    let Some(kind) = super::catalog::release_kind(&file.kind) else {
        /* 固定资产不进发布索引；来源记录该如实说“没有版本身份”。 */
        return None;
    };
    if kind == super::catalog::AssetKind::Slicer {
        /* 切片器每份配置独立键（fileName）；旧日期历史仍按 machine_id 存键，
         * 用内容 SHA 匹配到对应文件，避免同一机型两份配置串版本。 */
        let key = file.asset_key();
        let current_sha = file.expected_sha();
        return catalog
            .asset_releases
            .iter()
            .filter(|r| {
                r.asset_kind == kind
                    && r.status == super::catalog::ReleaseStatus::Active
                    && (r.asset_key == key
                        || (r.asset_key == file.machine_id
                            && current_sha.is_some_and(|s| r.sha256 == s)))
            })
            .max_by(|a, b| {
                super::asset_release::compare_version(
                    super::catalog::AssetKind::Slicer,
                    &a.version,
                    &b.version,
                )
            })
            .cloned();
    }
    let asset_key = file.asset_key();
    super::asset_release::newest_active(&catalog.asset_releases, kind, &asset_key, |_| true)
        .cloned()
}

/// 按云端文件名找它自己的发布记录。来源账写 Tag 时**必须**走这里，
/// 不许取 `asset_releases.first()`（多资产目录下那是别的机型的身份）。
pub fn release_of_cloud_file(
    catalog: &super::catalog::Catalog,
    file_name: &str,
) -> Option<super::catalog::AssetRelease> {
    let file = catalog.files.iter().find(|f| f.file_name == file_name)?;
    release_of_file(catalog, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::asset_release::{make_release, parse_mkp_version};
    use crate::runtime::catalog::{Catalog, Compatibility};

    #[test]
    fn gate_falls_back_when_index_not_ready() {
        let c = Catalog::default();
        assert_eq!(
            gate_download(&c, AssetKind::Mkp, "A1/fast"),
            Err(GateError::IndexNotReady),
        );
    }

    #[test]
    fn catalog_gate_uses_the_same_rule_as_can_read() {
        assert_eq!(
            gate_catalog(&Catalog::default()),
            Ok(()),
            "空签名不据此拒绝"
        );

        let mut c = Catalog {
            structure_signature: "unknown-signature".to_owned(),
            ..Catalog::default()
        };
        assert_eq!(gate_catalog(&c), Err(CatalogGateError::Incompatible));

        c.min_client_version = Some("0.0.1".to_owned());
        assert_eq!(
            gate_catalog(&c),
            Ok(()),
            "与 can_read 同口径：最低版本够也放行"
        );

        let c = Catalog {
            structure_signature: super::super::structure::SUPPORTED_SIGNATURES[1].to_owned(),
            ..Catalog::default()
        };
        assert_eq!(gate_catalog(&c), Ok(()));
    }

    #[test]
    fn gate_allows_compatible_and_rejects_incompatible() {
        let c = Catalog {
            asset_releases: vec![mkp("0.19.1.8", 1), mkp("0.21.1.0", 3)],
            ..Catalog::default()
        };
        let ok = gate_download(&c, AssetKind::Mkp, "A1_MINI-fast").unwrap();
        assert_eq!(ok.version, "0.19.1.8", "旧客户端拿到最后兼容版");

        let mut strict = c;
        strict.asset_releases = vec![mkp("0.21.1.0", 3)];
        assert!(matches!(
            gate_download(&strict, AssetKind::Mkp, "A1_MINI-fast"),
            Err(GateError::NotSupported { .. }),
        ));
    }

    /// M6：套餐一次请求多资产 与 单独下载逐个请求，Resolution 必须逐字段相等。
    /// 套餐不参与版本选择——它只是把多个资产请求打包送进同一个解析器。
    #[test]
    fn bundle_and_single_download_yield_identical_resolutions() {
        let catalog = Catalog {
            asset_releases: vec![mkp("0.19.1.8", 1), slicer("3")],
            ..Catalog::default()
        };
        let caps = ClientCapabilities {
            supported_schema_versions: vec![1, 2, 3],
            capabilities: vec![],
            client_version: None,
        };
        let bundle = resolve_assets(&ResolveInput {
            releases: &catalog.asset_releases,
            rules: &catalog.compatibility_rules,
            channel: None,
            client: &caps,
            requests: &[
                AssetRequest {
                    asset_kind: AssetKind::Mkp,
                    asset_key: "A1_MINI-fast".to_owned(),
                },
                AssetRequest {
                    asset_kind: AssetKind::Slicer,
                    asset_key: "core".to_owned(),
                },
            ],
            field_manifest: None,
        });
        let singles: Vec<_> = bundle
            .iter()
            .map(|b| {
                resolve_assets(&ResolveInput {
                    releases: &catalog.asset_releases,
                    rules: &catalog.compatibility_rules,
                    channel: None,
                    client: &caps,
                    requests: &[AssetRequest {
                        asset_kind: b.asset_kind,
                        asset_key: b.asset_key.clone(),
                    }],

                    field_manifest: None,
                })
                .remove(0)
            })
            .collect();
        assert_eq!(bundle.len(), 2, "套餐解析出 MKP + 切片器两项");
        assert_eq!(
            bundle, singles,
            "套餐与单独下载逐字段一致（版本/Tag/SHA/兼容结果）"
        );
        assert_eq!(bundle[0].chosen.as_ref().unwrap().tag, "preset-v0.19.1.8");
        assert_eq!(bundle[1].chosen.as_ref().unwrap().tag, "slicer-v3");
    }

    /// 回归：多资产目录下，按文件名查到的 Tag 必须属于**那个文件自己的资产**，
    /// 绝不取 `asset_releases.first()`（首项 A1_MINI、目标 P1S 时会记错身份）。
    #[test]
    fn source_tag_comes_from_the_target_asset_not_the_first_release() {
        use crate::runtime::catalog::CatalogFile;
        let a1 = make_release(
            AssetKind::Mkp,
            "A1_MINI/fast",
            "0.19.1.8",
            "preset-v0.19.1.8",
            "c1",
            "d1",
            "2026-01-01T00:00:00Z",
            Some("0.19.1".to_owned()),
            Some(Compatibility {
                schema_version: 1,
                required_capabilities: vec![],
                client_version_hint: None,
            }),
        );
        let p1s = make_release(
            AssetKind::Mkp,
            "P1S/lite",
            "0.21.1.0",
            "preset-v0.21.1.0",
            "c2",
            "d2",
            "2026-02-01T00:00:00Z",
            Some("0.21.1".to_owned()),
            Some(Compatibility {
                schema_version: 3,
                required_capabilities: vec![],
                client_version_hint: None,
            }),
        );
        let catalog = Catalog {
            asset_releases: vec![a1, p1s], // A1 在前，P1S 在后 —— 模拟 first() 陷阱
            files: vec![CatalogFile {
                kind: crate::runtime::catalog::kind::PRESET.to_owned(),
                file_name: "P1S-lite.toml".to_owned(),
                path: "mkp/presets/P1S-lite.toml".to_owned(),
                machine_id: "P1S".to_owned(),
                version_id: "lite".to_owned(),
                sha256: Some("d2".to_owned()),
                size: Some(10),
                ..Default::default()
            }],
            ..Catalog::default()
        };
        let got = release_of_cloud_file(&catalog, "P1S-lite.toml").expect("P1S 有自己的发布记录");
        assert_eq!(
            got.tag, "preset-v0.21.1.0",
            "Tag 必须来自目标资产 P1S，而非第一条 A1_MINI"
        );
        assert_eq!(got.asset_key, "P1S/lite");
        assert_eq!(got.sha256, "d2");
        assert!(
            release_of_cloud_file(&catalog, "nonexistent.toml").is_none(),
            "查不到就照实说"
        );
    }

    fn mkp(v: &str, schema: u32) -> AssetRelease {
        let (base, _) = parse_mkp_version(v).unwrap();
        make_release(
            AssetKind::Mkp,
            "A1_MINI-fast",
            v,
            format!("preset-v{v}"),
            "c",
            "d",
            "2026-01-01T00:00:00Z",
            Some(base.to_owned()),
            Some(Compatibility {
                schema_version: schema,
                required_capabilities: vec![],
                client_version_hint: None,
            }),
        )
    }

    fn slicer(v: &str) -> AssetRelease {
        make_release(
            AssetKind::Slicer,
            "core",
            v,
            format!("slicer-v{v}"),
            "c",
            "d",
            "2026-01-01T00:00:00Z",
            None,
            None,
        )
    }

    #[test]
    fn out_of_client_range_latest_still_reported_with_last_compatible() {
        let mut v6 = mkp("0.0.20.6", 2);
        v6.client_version_range = Some(crate::runtime::catalog::ClientVersionRange {
            min: Some("0.0.20".to_owned()),
            max_exclusive: Some("0.0.21".to_owned()),
        });
        let mut v7 = mkp("0.0.20.7", 2);
        v7.client_version_range = Some(crate::runtime::catalog::ClientVersionRange {
            min: Some("0.0.20".to_owned()),
            max_exclusive: Some("0.0.21".to_owned()),
        });
        let mut v8 = mkp("0.0.21.0", 2);
        v8.client_version_range = Some(crate::runtime::catalog::ClientVersionRange {
            min: Some("0.0.21".to_owned()),
            max_exclusive: Some("0.0.22".to_owned()),
        });
        v8.target_client_versions = vec!["0.0.21".to_owned()];
        let releases = vec![v6, v7, v8];
        let client = ClientCapabilities {
            supported_schema_versions: vec![2],
            capabilities: vec![],
            client_version: Some("0.0.20.1".to_owned()),
        };
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &[],
            channel: None,
            client: &client,
            requests: &[AssetRequest {
                asset_kind: AssetKind::Mkp,
                asset_key: "A1_MINI-fast".to_owned(),
            }],
            field_manifest: None,
        });
        let r = &out[0];
        assert_eq!(
            r.chosen.as_ref().unwrap().version,
            "0.0.20.7",
            "最后兼容版本"
        );
        assert_eq!(
            r.latest_version.as_deref(),
            Some("0.0.21.0"),
            "最新版本事实不因不兼容隐藏"
        );
        assert_eq!(r.latest_compat, Some(CompatResult::OutOfClientRange));
        assert_eq!(r.latest_min_client.as_deref(), Some("0.0.21"));
        assert_eq!(r.latest_max_client_exclusive.as_deref(), Some("0.0.22"));
        assert_eq!(r.latest_targets, vec!["0.0.21".to_owned()]);
        assert!(r.latest_reason.is_some());
    }

    #[test]
    fn s1_old_client_gets_last_compatible_mkp_and_newest_slicer() {
        let releases = vec![
            mkp("0.19.1.0", 1),
            mkp("0.19.1.8", 1),
            mkp("0.21.1.0", 3),
            slicer("1"),
            slicer("2"),
            slicer("3"),
        ];
        let client = ClientCapabilities {
            supported_schema_versions: vec![1, 2],
            capabilities: vec![],
            client_version: None,
        };
        let requests = vec![
            AssetRequest {
                asset_kind: AssetKind::Mkp,
                asset_key: "A1_MINI-fast".into(),
            },
            AssetRequest {
                asset_kind: AssetKind::Slicer,
                asset_key: "core".into(),
            },
        ];
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &[],
            channel: Some("official"),
            client: &client,
            requests: &requests,
            field_manifest: None,
        });
        assert_eq!(out[0].chosen.as_ref().unwrap().version, "0.19.1.8");
        assert_eq!(out[1].chosen.as_ref().unwrap().version, "3");
    }

    #[test]
    fn s1_new_client_gets_newest_mkp_and_same_slicer() {
        let releases = vec![
            mkp("0.19.1.8", 1),
            mkp("0.21.1.0", 3),
            slicer("1"),
            slicer("3"),
        ];
        let client = ClientCapabilities {
            supported_schema_versions: vec![1, 2, 3],
            capabilities: vec![],
            client_version: None,
        };
        let requests = vec![
            AssetRequest {
                asset_kind: AssetKind::Mkp,
                asset_key: "A1_MINI-fast".into(),
            },
            AssetRequest {
                asset_kind: AssetKind::Slicer,
                asset_key: "core".into(),
            },
        ];
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &[],
            channel: Some("official"),
            client: &client,
            requests: &requests,
            field_manifest: None,
        });
        assert_eq!(out[0].chosen.as_ref().unwrap().version, "0.21.1.0");
        assert_eq!(out[1].chosen.as_ref().unwrap().version, "3");
    }

    #[test]
    fn source_channel_does_not_change_resolution() {
        let releases = vec![mkp("0.19.1.8", 1), mkp("0.21.1.0", 3)];
        let client = ClientCapabilities {
            supported_schema_versions: vec![1, 2],
            capabilities: vec![],
            client_version: None,
        };
        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let resolve_with = |channel: Option<&str>| {
            resolve_assets(&ResolveInput {
                releases: &releases,
                rules: &[],
                channel,
                client: &client,
                requests: &requests,
                field_manifest: None,
            })
        };
        let official = resolve_with(Some("official"));
        let development = resolve_with(Some("development"));
        assert_eq!(official, development);
        assert_eq!(official[0].chosen.as_ref().unwrap().version, "0.19.1.8");
    }

    #[test]
    fn missing_capability_is_rejected_not_filled() {
        let mut r = mkp("0.21.1.0", 3);
        r.compatibility = Some(Compatibility {
            schema_version: 3,
            required_capabilities: vec!["preset.advanced-processing".into()],
            client_version_hint: None,
        });
        let client = ClientCapabilities {
            supported_schema_versions: vec![3],
            capabilities: vec![],
            client_version: None,
        };
        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let out = resolve_assets(&ResolveInput {
            releases: &[r],
            rules: &[],
            channel: Some("official"),
            client: &client,
            requests: &requests,
            field_manifest: None,
        });
        assert!(out[0].chosen.is_none());
    }

    #[test]
    fn withdrawn_versions_are_not_recommended() {
        let mut latest = mkp("0.21.1.0", 3);
        latest.status = ReleaseStatus::Withdrawn;
        let releases = vec![mkp("0.19.1.8", 3), latest];
        let client = ClientCapabilities {
            supported_schema_versions: vec![3],
            capabilities: vec![],
            client_version: None,
        };
        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &[],
            channel: Some("official"),
            client: &client,
            requests: &requests,
            field_manifest: None,
        });
        assert_eq!(out[0].chosen.as_ref().unwrap().version, "0.19.1.8");
    }

    /// 适用范围上限进入真实判定：超界客户端解析不到资产，界内可解析。
    #[test]
    fn client_range_limits_resolution() {
        use crate::runtime::catalog::CompatibilityRule;

        let release = mkp("0.20.1.0", 2);
        let rules = vec![CompatibilityRule {
            signature: "2242174c52e8a9b6".to_owned(),
            schema_version: 2,
            required_capabilities: vec![],
            baseline_fields: Vec::new(),
            min_client: "0.0.19".to_owned(),
            max_client_exclusive: Some("0.0.21".to_owned()),
            preview_min_client: None,
            preview_max_client_exclusive: None,
            note: String::new(),
        }];
        let requests = [AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let run = |version: &str| {
            let client = ClientCapabilities {
                supported_schema_versions: vec![1, 2],
                capabilities: vec![],
                client_version: Some(version.to_owned()),
            };
            resolve_assets(&ResolveInput {
                releases: std::slice::from_ref(&release),
                rules: &rules,
                channel: None,
                client: &client,
                requests: &requests,
                field_manifest: None,
            })
            .pop()
            .unwrap()
        };
        assert!(run("0.0.20").chosen.is_some());
        let outside = run("0.0.21");
        assert!(outside.chosen.is_none());
        assert!(!outside.compat.allows_use(), "超界客户端不能解析和下载");
    }

    #[test]
    fn field_requirement_checks_client_capability_not_provider_profile() {
        use super::*;
        use crate::runtime::structure::{FieldManifest, FieldMeta};

        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let client = ClientCapabilities {
            supported_schema_versions: vec![1, 2],
            capabilities: vec![],
            client_version: Some("0.0.20".to_owned()),
        };
        let rule = CompatibilityRule {
            signature: "2242174c52e8a9b6".to_owned(),
            schema_version: 2,
            required_capabilities: vec![],
            baseline_fields: vec![],
            min_client: "0.0.6".to_owned(),
            max_client_exclusive: None,
            preview_min_client: None,
            preview_max_client_exclusive: None,
            note: String::new(),
        };
        let rules = vec![rule];

        let manifest = |names: &[&str]| FieldManifest {
            signature: "2242174c52e8a9b6".to_owned(),
            baseline_fields: vec![],
            fields: names
                .iter()
                .map(|n| FieldMeta {
                    path: format!("toolhead.{n}"),
                    shape: "string".to_owned(),
                    required: false,
                })
                .collect(),
        };
        let run = |required: Vec<String>, names: &[&str]| {
            let mut r = mkp("0.20.1.0", 2);
            r.required_fields = required;
            r.field_manifest = Some(manifest(names));
            resolve_assets(&ResolveInput {
                releases: std::slice::from_ref(&r),
                rules: &rules,
                channel: None,
                client: &client,
                requests: &requests,
                field_manifest: None,
            })
            .pop()
            .unwrap()
        };

        /* 客户端真能解析的字段（`TomlConfig` 里有）⇒ 兼容 */
        let ok = run(vec!["compatProbeA".into()], &["compatProbeA"]);
        #[cfg(not(feature = "compat-probe-limited"))]
        {
            assert_eq!(
                ok.compat,
                CompatResult::Compatible,
                "field={:?}",
                ok.field_verdict
            );
            assert!(ok.chosen.is_some());
        }
        #[cfg(feature = "compat-probe-limited")]
        {
            assert_eq!(ok.compat, CompatResult::MissingCapability);
            assert_eq!(
                ok.field_verdict.as_ref().unwrap().missing_fields,
                vec!["compatProbeA".to_owned()],
                "受限构建真的少了探针字段，字段段必须点名"
            );
            assert!(ok.chosen.is_none());
        }

        /* 客户端不认识的字段 ⇒ 不兼容，并点名缺哪个 */
        let missing = run(vec!["futureField".into()], &["futureField"]);
        assert_eq!(missing.compat, CompatResult::MissingCapability);
        assert_eq!(
            missing.field_verdict.as_ref().unwrap().missing_fields,
            vec!["futureField".to_owned()]
        );
        assert!(missing.chosen.is_none());

        /* 发布自洽：声明要求了 manifest 里没有的字段 ⇒ 声明无效 */
        let invalid = run(vec!["ghostField".into()], &["compatProbeA"]);
        assert_eq!(invalid.compat, CompatResult::InvalidDeclaration);
        assert!(invalid.chosen.is_none());
    }

    #[test]
    fn incompatible_newest_release_falls_back_to_last_compatible() {
        use super::*;
        use crate::runtime::structure::{FieldManifest, FieldMeta};

        let fields = |names: &[&str]| FieldManifest {
            signature: "2242174c52e8a9b6".to_owned(),
            baseline_fields: vec![],
            fields: names
                .iter()
                .map(|n| FieldMeta {
                    path: format!("toolhead.{n}"),
                    shape: "string".to_owned(),
                    required: false,
                })
                .collect(),
        };
        let v4 = mkp("0.20.1.0", 2);
        let mut v5 = mkp("0.20.2.0", 2);
        v5.field_manifest = Some(fields(&["futureField"]));
        v5.required_fields = vec!["futureField".to_owned()];
        let rules = vec![CompatibilityRule {
            signature: "2242174c52e8a9b6".to_owned(),
            schema_version: 2,
            required_capabilities: vec![],
            baseline_fields: vec![],
            min_client: "0.0.6".to_owned(),
            max_client_exclusive: None,
            preview_min_client: None,
            preview_max_client_exclusive: None,
            note: String::new(),
        }];
        let client = ClientCapabilities {
            supported_schema_versions: vec![2],
            capabilities: vec![],
            client_version: Some("0.0.20-preview.4".to_owned()),
        };
        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let out = resolve_assets(&ResolveInput {
            releases: &[v4.clone(), v5.clone()],
            rules: &rules,
            channel: None,
            client: &client,
            requests: &requests,
            field_manifest: None,
        });
        assert_eq!(
            out[0].chosen.as_ref().unwrap().version,
            "0.20.1.0",
            "新版要求客户端不认识的字段，回落到最后兼容版"
        );
        assert!(
            out[0].field_verdict.is_none(),
            "旧版没声明字段要求，兼容时不再产 profile 判定"
        );
    }

    /// 版本不在范围里必须是 `OutOfClientRange`，不许再冒充 `UnsupportedSchema`。
    #[test]
    fn out_of_client_range_is_its_own_result() {
        let releases = vec![mkp("0.19.1.8", 2)];
        let rule = CompatibilityRule {
            signature: "sig".into(),
            schema_version: 2,
            required_capabilities: vec![],
            baseline_fields: vec![],
            min_client: "0.19.1".into(),
            max_client_exclusive: Some("0.21.0".into()),
            preview_min_client: None,
            preview_max_client_exclusive: None,
            note: String::new(),
        };
        let rules = vec![rule];
        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];

        let old_client = ClientCapabilities {
            supported_schema_versions: vec![1, 2],
            capabilities: vec![],
            client_version: Some("0.19.0".into()),
        };
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &rules,
            channel: None,
            client: &old_client,
            requests: &requests,
            field_manifest: None,
        });
        assert_eq!(
            out[0].compat,
            CompatResult::OutOfClientRange,
            "版本不符要单独一档，不能混成 schema 不支持"
        );
        assert!(out[0].chosen.is_none());

        let in_range = ClientCapabilities {
            supported_schema_versions: vec![1, 2],
            capabilities: vec![],
            client_version: Some("0.19.1".into()),
        };
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &rules,
            channel: None,
            client: &in_range,
            requests: &requests,
            field_manifest: None,
        });
        assert!(out[0].chosen.is_some());
        assert_eq!(out[0].compat, CompatResult::Compatible);
    }

    /// 发布自带范围优先于目录规则：规则说不过、发布说在范围内 ⇒ 能用。
    #[test]
    fn release_declared_range_wins_over_catalog_rule() {
        let mut release = mkp("0.19.1.8", 2);
        release.client_version_range = Some(crate::runtime::catalog::ClientVersionRange {
            min: Some("0.19.0".into()),
            max_exclusive: Some("0.20.0".into()),
        });
        let rule = CompatibilityRule {
            signature: "sig".into(),
            schema_version: 2,
            required_capabilities: vec![],
            baseline_fields: vec![],
            min_client: "0.19.1".into(),
            max_client_exclusive: Some("0.21.0".into()),
            preview_min_client: None,
            preview_max_client_exclusive: None,
            note: String::new(),
        };
        let rules = vec![rule];
        let releases = vec![release];
        let client = ClientCapabilities {
            supported_schema_versions: vec![1, 2],
            capabilities: vec![],
            client_version: Some("0.19.0".into()),
        };
        let requests = vec![AssetRequest {
            asset_kind: AssetKind::Mkp,
            asset_key: "A1_MINI-fast".into(),
        }];
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &rules,
            channel: None,
            client: &client,
            requests: &requests,
            field_manifest: None,
        });
        assert_eq!(
            out[0].compat,
            CompatResult::Compatible,
            "发布自带范围说在范围内，不该被目录规则判 OUT"
        );
        assert!(out[0].chosen.is_some());
    }
}
