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
#[derive(Debug, Clone)]
pub struct Resolution {
    pub asset_kind: AssetKind,
    pub asset_key: String,
    /// 选中的发布；无兼容候选时为 `None`
    pub chosen: Option<AssetRelease>,
    pub compat: CompatResult,
}

/// 解析器的全部输入。
pub struct ResolveInput<'a> {
    pub releases: &'a [AssetRelease],
    pub rules: &'a [CompatibilityRule],
    pub channel: Option<&'a str>,
    pub client: &'a ClientCapabilities,
    pub requests: &'a [AssetRequest],
}

/// 最终兼容判定：结构版本 + 必需能力。客户端版本提示从不参与。
fn judge_compatibility(
    compat: &super::catalog::Compatibility,
    client: &ClientCapabilities,
) -> CompatResult {
    if !client.supports_schema(compat.schema_version) {
        return CompatResult::UnsupportedSchema;
    }
    for need in &compat.required_capabilities {
        if !client.has_capability(need) {
            return CompatResult::MissingCapability;
        }
    }
    CompatResult::Compatible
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
        };
    }

    if req.asset_kind == AssetKind::Slicer {
        let newest = candidates
            .into_iter()
            .max_by(|a, b| compare_version(AssetKind::Slicer, &a.version, &b.version))
            .cloned();
        return Resolution {
            asset_kind: req.asset_kind,
            asset_key: req.asset_key.clone(),
            chosen: newest,
            compat: CompatResult::Compatible,
        };
    }

    // MKP：先做最终兼容判定，只在可用候选里选最新；无效声明直接拒绝。
    let mut judged: Vec<(&AssetRelease, CompatResult)> = candidates
        .iter()
        .map(|r| {
            let c = match r.compatibility.as_ref() {
                Some(c) => judge_compatibility(c, input.client),
                None => CompatResult::InvalidDeclaration,
            };
            (*r, c)
        })
        .filter(|(_, c)| c.allows_use())
        .collect();

    judged.sort_by(|a, b| compare_version(AssetKind::Mkp, &a.0.version, &b.0.version));
    match judged.pop() {
        Some((release, compat)) => Resolution {
            asset_kind: req.asset_kind,
            asset_key: req.asset_key.clone(),
            chosen: Some(release.clone()),
            compat,
        },
        None => Resolution {
            asset_kind: req.asset_kind,
            asset_key: req.asset_key.clone(),
            chosen: None,
            compat: CompatResult::UnsupportedSchema,
        },
    }
}

/// 本构建支持的结构版本。与前端 `src/api/assetCapabilities.ts` 同一份事实；
/// 新增一代结构时两处一起改，测试钉死同步。
pub const SUPPORTED_SCHEMA_VERSIONS: &[u32] = &[1, 2];

/// 下载闸的结果。索引未就绪时回退（`IndexNotReady`），让现有目录级校验照常工作；
/// 索引已就绪但无兼容候选时拒绝（`NotSupported`），不取字节、不落盘。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateError {
    IndexNotReady,
    NotSupported { asset_key: String, compat: CompatResult },
}

/// 三个下载入口共用的闸：索引非空即严格模式，只放行解析出的兼容版本。
/// 返回的 `AssetRelease.tag` 是这次实际使用的版本身份，供下载记录追溯。
pub fn gate_download(
    catalog: &super::catalog::Catalog,
    kind: super::catalog::AssetKind,
    asset_key: &str,
) -> Result<super::catalog::AssetRelease, GateError> {
    if catalog.asset_releases.is_empty() {
        return Err(GateError::IndexNotReady);
    }
    let client = ClientCapabilities {
        supported_schema_versions: SUPPORTED_SCHEMA_VERSIONS.to_vec(),
        capabilities: vec![],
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
    });
    let res = out.pop().ok_or(GateError::IndexNotReady)?;
    match res.chosen {
        Some(release) => Ok(release),
        None => Err(GateError::NotSupported {
            asset_key: asset_key.to_owned(),
            compat: res.compat,
        }),
    }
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
        };
        let requests = vec![
            AssetRequest { asset_kind: AssetKind::Mkp, asset_key: "A1_MINI-fast".into() },
            AssetRequest { asset_kind: AssetKind::Slicer, asset_key: "core".into() },
        ];
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &[],
            channel: Some("official"),
            client: &client,
            requests: &requests,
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
        };
        let requests = vec![
            AssetRequest { asset_kind: AssetKind::Mkp, asset_key: "A1_MINI-fast".into() },
            AssetRequest { asset_kind: AssetKind::Slicer, asset_key: "core".into() },
        ];
        let out = resolve_assets(&ResolveInput {
            releases: &releases,
            rules: &[],
            channel: Some("official"),
            client: &client,
            requests: &requests,
        });
        assert_eq!(out[0].chosen.as_ref().unwrap().version, "0.21.1.0");
        assert_eq!(out[1].chosen.as_ref().unwrap().version, "3");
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
        };
        let requests = vec![AssetRequest { asset_kind: AssetKind::Mkp, asset_key: "A1_MINI-fast".into() }];
        let out = resolve_assets(&ResolveInput {
            releases: &[r], rules: &[], channel: Some("official"), client: &client, requests: &requests,
        });
        assert!(out[0].chosen.is_none());
    }

    #[test]
    fn withdrawn_versions_are_not_recommended() {
        let mut latest = mkp("0.21.1.0", 3);
        latest.status = ReleaseStatus::Withdrawn;
        let releases = vec![mkp("0.19.1.8", 3), latest];
        let client = ClientCapabilities { supported_schema_versions: vec![3], capabilities: vec![] };
        let requests = vec![AssetRequest { asset_kind: AssetKind::Mkp, asset_key: "A1_MINI-fast".into() }];
        let out = resolve_assets(&ResolveInput {
            releases: &releases, rules: &[], channel: Some("official"), client: &client, requests: &requests,
        });
        assert_eq!(out[0].chosen.as_ref().unwrap().version, "0.19.1.8");
    }
}
