//! **兼容判定**：版本段与结构段各自判一次，再合成结论。
//!
//! 四段互不顶替：
//!
//! | 段 | 回答 | 输入 |
//! | --- | --- | --- |
//! | `version` | 当前客户端在不在发布声明的范围里 | `targets` / `[min, maxExclusive)` |
//! | `schema` | 客户端能不能读这个结构版本 | `supported_schema_versions` |
//! | `capability` | 客户端有没有实现必需能力 | `capabilities` |
//! | `field` | 客户端能不能解析必需字段 | `parsed` |
//!
//! 合成规则只有一条：**四段全过才叫兼容**。任一段不过都要说明卡在哪、
//! 缺哪几项；声明缺字段（判不了）时该段是 `None`，整体给 `unknown`，
//! 不许默认兼容。
//!
//! 这里只做判定，不读盘、不读目录、不认版本号推能力。

use serde::Serialize;

/// 一段的结论。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentVerdict {
    /// `None` = 声明缺这一格，判不了
    pub pass: Option<bool>,
    /// 稳定原因词：`outOfRange` / `unsupportedSchema` / `missingCapability` / `missingField`
    pub reason: Option<&'static str>,
    /// 缺的能力名或字段名
    pub missing: Vec<String>,
}

impl SegmentVerdict {
    fn ok() -> Self {
        Self {
            pass: Some(true),
            reason: None,
            missing: Vec::new(),
        }
    }

    fn fail(reason: &'static str, missing: Vec<String>) -> Self {
        Self {
            pass: Some(false),
            reason: Some(reason),
            missing,
        }
    }

    fn unknown() -> Self {
        Self {
            pass: None,
            reason: None,
            missing: Vec::new(),
        }
    }
}

/// 客户端在这一刻的事实（能力清单的子集，判定只读这些）。
#[derive(Debug, Clone)]
pub struct ClientFacts<'a> {
    pub version: &'a str,
    pub supported_schema_versions: &'a [u32],
    pub capabilities: &'a [String],
    pub parsed: &'a [String],
}

/// 发布声明（当前从目录规则 + `AssetRelease` 冻结而来；M2 后续改为发布自带）。
#[derive(Debug, Clone, Default)]
pub struct Declaration<'a> {
    pub targets: &'a [String],
    pub min_client: Option<&'a str>,
    pub max_client_exclusive: Option<&'a str>,
    pub schema_version: Option<u32>,
    pub required_capabilities: &'a [String],
    pub required_fields: &'a [String],
}

/// 四段结论 + 合成。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatVerdict {
    pub version: SegmentVerdict,
    pub schema: SegmentVerdict,
    pub capability: SegmentVerdict,
    pub field: SegmentVerdict,
    /// 四段全过 ⇒ 兼容；任一不过 ⇒ 不兼容；有段判不了 ⇒ unknown
    pub compatible: Option<bool>,
}

/// 用一份**冻结的契约快照** + 当前客户端能力重判四段。
///
/// 快照里只存发布声明（范围 / schema / 能力 / 字段），不存兼容结论；客户端升级
/// 只换 `client`，快照与 `contract_hash` 一个字节不动。
pub fn judge_snapshot(
    snapshot: &crate::runtime::download_records::CompatSnapshot,
    client: &ClientFacts<'_>,
) -> CompatVerdict {
    let decl = Declaration {
        targets: &snapshot.target_client_versions,
        min_client: snapshot.min_client.as_deref(),
        max_client_exclusive: snapshot.max_client_exclusive.as_deref(),
        schema_version: snapshot.schema_version,
        required_capabilities: &snapshot.required_capabilities,
        required_fields: &snapshot.required_fields,
    };
    judge(&decl, client)
}

/// 用**当前运行客户端**重判一份快照（客户端能力来自编译期清单）。
pub fn judge_snapshot_now(
    snapshot: &crate::runtime::download_records::CompatSnapshot,
) -> CompatVerdict {
    let caps = crate::runtime::capability::manifest();
    let client = ClientFacts {
        version: crate::runtime::structure::APP_VERSION,
        supported_schema_versions: &caps.supported_schema_versions,
        capabilities: &caps.capabilities,
        parsed: &caps.parsed,
    };
    judge_snapshot(snapshot, &client)
}

pub fn judge(decl: &Declaration<'_>, client: &ClientFacts<'_>) -> CompatVerdict {
    let version = judge_version(decl, client.version);
    let schema = judge_schema(decl, client);
    let capability = judge_capability(decl, client);
    let field = judge_field(decl, client);

    let segments = [&version, &schema, &capability, &field];
    let compatible = if segments.iter().any(|s| s.pass == Some(false)) {
        Some(false)
    } else if segments.iter().any(|s| s.pass.is_none()) {
        /* 有段判不了：不声称兼容，也不声称不兼容 */
        None
    } else {
        Some(true)
    };

    CompatVerdict {
        version,
        schema,
        capability,
        field,
        compatible,
    }
}

/// 版本段：`targets` 精确名单优先；没有名单才用 `[min, maxExclusive)`。
fn judge_version(decl: &Declaration<'_>, client_version: &str) -> SegmentVerdict {
    if client_version.is_empty() {
        return SegmentVerdict::unknown();
    }
    if !decl.targets.is_empty() {
        return if decl.targets.iter().any(|v| v == client_version) {
            SegmentVerdict::ok()
        } else {
            SegmentVerdict::fail("outOfRange", Vec::new())
        };
    }
    match (decl.min_client, decl.max_client_exclusive) {
        (None, None) => SegmentVerdict::unknown(),
        (min, max) => {
            let min_ok = min.map_or(true, |m| {
                crate::runtime::structure::version_at_least(client_version, m)
            });
            let max_ok = max.map_or(true, |m| {
                !crate::runtime::structure::version_at_least(client_version, m)
            });
            if min_ok && max_ok {
                SegmentVerdict::ok()
            } else {
                SegmentVerdict::fail("outOfRange", Vec::new())
            }
        }
    }
}

/// 结构段：客户端支持的 schema 版本是否包含声明要求的那个。
fn judge_schema(decl: &Declaration<'_>, client: &ClientFacts<'_>) -> SegmentVerdict {
    let Some(need) = decl.schema_version else {
        return SegmentVerdict::unknown();
    };
    if client.supported_schema_versions.contains(&need) {
        SegmentVerdict::ok()
    } else {
        SegmentVerdict::fail("unsupportedSchema", vec![need.to_string()])
    }
}

/// 能力段：声明要求的每个能力，客户端都要有。
fn judge_capability(decl: &Declaration<'_>, client: &ClientFacts<'_>) -> SegmentVerdict {
    if decl.required_capabilities.is_empty() {
        return SegmentVerdict::ok();
    }
    let missing: Vec<String> = decl
        .required_capabilities
        .iter()
        .filter(|need| !client.capabilities.iter().any(|c| c == *need))
        .cloned()
        .collect();
    if missing.is_empty() {
        SegmentVerdict::ok()
    } else {
        SegmentVerdict::fail("missingCapability", missing)
    }
}

/// 字段段：声明要求客户端能解析的字段，都要在 `parsed` 里。
fn judge_field(decl: &Declaration<'_>, client: &ClientFacts<'_>) -> SegmentVerdict {
    if decl.required_fields.is_empty() {
        return SegmentVerdict::ok();
    }
    /*
     * 比较口径统一到**末段**：`requiredFields` 历史上是裸名（`compatProbeA`），
     * 能力清单 `parsed` 是 `section.key`（`toolhead.compatProbeA`）。
     * 参数名跨 section 唯一，末段足够；只比路径会让两边永远不相等。
     */
    fn leaf(p: &str) -> &str {
        p.rsplit('.').next().unwrap_or(p)
    }
    let missing: Vec<String> = decl
        .required_fields
        .iter()
        .filter(|need| {
            let want = leaf(need);
            !client.parsed.iter().any(|p| leaf(p) == want)
        })
        .cloned()
        .collect();
    if missing.is_empty() {
        SegmentVerdict::ok()
    } else {
        SegmentVerdict::fail("missingField", missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client<'a>(
        version: &'a str,
        schemas: &'a [u32],
        caps: &'a [String],
        parsed: &'a [String],
    ) -> ClientFacts<'a> {
        ClientFacts {
            version,
            supported_schema_versions: schemas,
            capabilities: caps,
            parsed,
        }
    }

    fn decl<'a>(
        targets: &'a [String],
        schema: Option<u32>,
        caps: &'a [String],
        fields: &'a [String],
    ) -> Declaration<'a> {
        Declaration {
            targets,
            min_client: None,
            max_client_exclusive: None,
            schema_version: schema,
            required_capabilities: caps,
            required_fields: fields,
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn all_four_pass_is_compatible() {
        let t = names(&["0.0.20-preview.8"]);
        let caps = names(&["glue"]);
        let fields = names(&["toolhead.MKP_retract"]);
        let parsed = names(&["toolhead.MKP_retract", "wiping.wiper_x"]);
        let c = names(&["glue"]);
        let v = judge(
            &decl(&t, Some(2), &caps, &fields),
            &client("0.0.20-preview.8", &[1, 2], &c, &parsed),
        );
        assert_eq!(v.compatible, Some(true));
        assert_eq!(v.version.pass, Some(true));
        assert_eq!(v.schema.pass, Some(true));
    }

    #[test]
    fn version_ok_but_structure_fails() {
        let t = names(&["0.0.20-preview.8"]);
        let caps = names(&["glue"]);
        let fields = names(&["toolhead.MKP_retract"]);
        let parsed = names(&["toolhead.MKP_retract"]);
        let c = names(&["glue"]);
        let v = judge(
            &decl(&t, Some(3), &caps, &fields),
            &client("0.0.20-preview.8", &[1, 2], &c, &parsed),
        );
        assert_eq!(v.version.pass, Some(true), "版本段照常说在范围内");
        assert_eq!(v.schema.pass, Some(false));
        assert_eq!(v.schema.reason, Some("unsupportedSchema"));
        assert_eq!(v.compatible, Some(false));
    }

    #[test]
    fn structure_ok_but_version_fails() {
        let t = names(&["0.0.20-preview.8"]);
        let caps: Vec<String> = Vec::new();
        let fields: Vec<String> = Vec::new();
        let parsed: Vec<String> = Vec::new();
        let c: Vec<String> = Vec::new();
        let v = judge(
            &decl(&t, Some(2), &caps, &fields),
            &client("0.0.20-preview.6", &[1, 2], &c, &parsed),
        );
        assert_eq!(v.version.pass, Some(false));
        assert_eq!(v.version.reason, Some("outOfRange"));
        assert_eq!(v.schema.pass, Some(true));
        assert_eq!(v.compatible, Some(false));
    }

    #[test]
    fn missing_capability_and_field_are_reported_by_name() {
        let t: Vec<String> = Vec::new();
        let caps = names(&["glue", "ironing"]);
        let fields = names(&["toolhead.MKP_retract", "wiping.wiper_x"]);
        let parsed = names(&["toolhead.MKP_retract"]);
        let c = names(&["glue"]);
        let v = judge(
            &decl(&t, Some(2), &caps, &fields),
            &client("0.0.20-preview.8", &[1, 2], &c, &parsed),
        );
        assert_eq!(v.capability.reason, Some("missingCapability"));
        assert_eq!(v.capability.missing, vec!["ironing".to_owned()]);
        assert_eq!(v.field.reason, Some("missingField"));
        assert_eq!(v.field.missing, vec!["wiping.wiper_x".to_owned()]);
        assert_eq!(v.compatible, Some(false));
    }

    #[test]
    fn missing_declaration_is_unknown_not_compatible() {
        let t: Vec<String> = Vec::new();
        let caps: Vec<String> = Vec::new();
        let fields: Vec<String> = Vec::new();
        let parsed: Vec<String> = Vec::new();
        let c: Vec<String> = Vec::new();
        /* 没有 schema 声明、没有版本上下界 ⇒ 判不了 */
        let v = judge(
            &decl(&t, None, &caps, &fields),
            &client("0.0.20-preview.8", &[1, 2], &c, &parsed),
        );
        assert_eq!(v.schema.pass, None);
        assert_eq!(v.version.pass, None);
        assert_eq!(v.compatible, None, "判不了就不许说兼容");
    }

    #[test]
    fn version_range_is_half_open() {
        let t: Vec<String> = Vec::new();
        let caps: Vec<String> = Vec::new();
        let fields: Vec<String> = Vec::new();
        let parsed: Vec<String> = Vec::new();
        let c: Vec<String> = Vec::new();
        let d = Declaration {
            targets: &t,
            min_client: Some("0.0.20"),
            max_client_exclusive: Some("0.0.22"),
            schema_version: Some(2),
            required_capabilities: &caps,
            required_fields: &fields,
        };
        assert_eq!(
            judge(&d, &client("0.0.20-preview.8", &[1, 2], &c, &parsed))
                .version
                .pass,
            Some(true),
            "下界含"
        );
        assert_eq!(
            judge(&d, &client("0.0.21", &[1, 2], &c, &parsed))
                .version
                .pass,
            Some(true)
        );
        assert_eq!(
            judge(&d, &client("0.0.22", &[1, 2], &c, &parsed))
                .version
                .pass,
            Some(false),
            "上界不含"
        );
        assert_eq!(
            judge(&d, &client("0.0.19", &[1, 2], &c, &parsed))
                .version
                .pass,
            Some(false)
        );
    }

    /// `requiredFields` 是裸名（`compatProbeA`），能力清单是 `section.key`：
    /// 按末段比较，两者同名即满足。
    #[test]
    fn field_requirements_match_by_leaf_name() {
        let t = names(&["0.0.20-preview.8"]);
        let caps: Vec<String> = Vec::new();
        let fields = names(&["compatProbeA"]);
        let parsed = names(&["toolhead.compatProbeA", "wiping.wiper_x"]);
        let c: Vec<String> = Vec::new();
        let v = judge(
            &decl(&t, Some(2), &caps, &fields),
            &client("0.0.20-preview.8", &[1, 2], &c, &parsed),
        );
        assert_eq!(v.field.pass, Some(true));
        assert_eq!(v.compatible, Some(true));
    }

    /// 客户端升级后重新判定：结论可以变，但冻结的契约快照与哈希不变。
    #[test]
    fn client_upgrade_rejudges_but_the_frozen_declaration_does_not_change() {
        use crate::runtime::download_records::{declaration_hash, CompatSnapshot, DeclaredFrom};
        let mut snap = CompatSnapshot {
            declared_from: DeclaredFrom::Release,
            contract_hash: String::new(),
            schema_version: Some(2),
            required_capabilities: vec!["glue".into()],
            min_client: Some("0.0.6".into()),
            max_client_exclusive: None,
            target_client_versions: vec!["0.0.20-preview.8".into(), "0.0.21".into()],
            required_fields: vec!["compatProbeA".into()],
            signature: Some("sig".into()),
        };
        snap.contract_hash = declaration_hash(&snap);
        let frozen = snap.clone();

        let parsed = names(&["toolhead.compatProbeA"]);
        let old_caps = names(&["glue"]);
        let before = judge_snapshot(
            &snap,
            &client("0.0.20-preview.8", &[1, 2], &old_caps, &parsed),
        );
        assert_eq!(before.compatible, Some(true));
        assert_eq!(before.capability.pass, Some(true));

        /* 升级后的客户端能力清单少了 glue ⇒ 重新判定为不兼容，版本段仍成立 */
        let new_caps: Vec<String> = Vec::new();
        let after = judge_snapshot(&snap, &client("0.0.21", &[1, 2], &new_caps, &parsed));
        assert_eq!(after.compatible, Some(false));
        assert_eq!(after.capability.reason, Some("missingCapability"));
        assert_eq!(after.capability.missing, vec!["glue".to_owned()]);
        assert_eq!(after.version.pass, Some(true));

        assert_eq!(snap, frozen, "重判不改冻结的契约");
        assert_eq!(declaration_hash(&snap), frozen.contract_hash);
    }
}
