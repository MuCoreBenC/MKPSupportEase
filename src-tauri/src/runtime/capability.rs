//! **客户端能力清单**：客户端自己说自己能干什么。
//!
//! 三份来源，各答一件事，谁也不许替对方说话：
//!
//! | 集合 | 来源 | 回答 |
//! | --- | --- | --- |
//! | `parsed` | `preset::model::parsed_fields()`（结构体反射） | 这个键**能不能解析** |
//! | `editable` | 随包 `catalog.generated.json` 的注册表 | 参数页**能不能编辑** |
//! | `consumed` | 本文件的 `CONSUMED_VERIFIED` + 注册表 | 后处理**有没有真的用它** |
//!
//! 发布方不再登记“客户端认识哪些字段”（旧的 `structure-signatures.clientFields`
//! 已退役）：那份表由发布方写、也被发布方用来判自己，缺独立验证。
//!
//! # 消费的三级证据
//!
//! - `unconsumed`：解析得到、但后处理没有消费声明（例如只用于展示的元数据）；
//! - `declared`：注册表里有这个参数、按约定会被后处理读，但**没有改值验证**；
//! - `verified`：有「改值 → IR 变化」的测试证据。
//!
//! 界面与判定只允许把 `verified` 说成“已验证消费”；`declared` 必须照实写。
//!
//! # 契约哈希
//!
//! 六个集合 + 版本 + 构建类型规范化后取 SHA-256。它回答“两份能力清单是不是同一份”，
//! 不回答“谁更新”——版本号才有先后。

use std::sync::OnceLock;

use serde::Serialize;

/// 后处理消费的证据级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConsumedLevel {
    Unconsumed,
    Declared,
    Verified,
}

impl ConsumedLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unconsumed => "unconsumed",
            Self::Declared => "declared",
            Self::Verified => "verified",
        }
    }
}

/// 一个参数的消费状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumedParam {
    pub name: String,
    pub level: ConsumedLevel,
}

/// 客户端能力清单（编进二进制，运行时只读不改）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityManifest {
    pub version: String,
    pub build_kind: String,
    /// 能读的结构版本（代码常量，不来自目录）
    pub supported_schema_versions: Vec<u32>,
    /// 已实现的功能能力（代码常量）
    pub capabilities: Vec<String>,
    /// 能解析的字段路径（`toolhead.MKP_retract`）
    pub parsed: Vec<String>,
    /// 参数页能编辑的字段（注册表）
    pub editable: Vec<String>,
    /// 每个解析字段的消费级别
    pub consumed: Vec<ConsumedParam>,
    /// 能识别但不可完整处理的字段（旧端投影；当前为空）
    pub projected: Vec<String>,
    /// 上面全部内容的摘要
    pub contract_hash: String,
}

/// **有改值 → IR 变化测试证据**的参数。新增一条必须同时补测试。
///
/// 没进这张表的参数，在注册表里登记了也只算 `declared`。
pub const CONSUMED_VERIFIED: &[&str] = &[
    "toolhead.MKP_retract",
    "toolhead.MKP_extrude",
    "toolhead.MKP_retract_speed",
    "toolhead.MKP_extrude_speed",
    "toolhead.MKP_retract_at",
    "toolhead.MKP_extrude_spread",
    "toolhead.offset_x",
    "toolhead.offset_y",
    "toolhead.offset_z",
    "toolhead.pen_mount_x",
    "toolhead.pen_mount_speed",
    "toolhead.pen_unmount_x",
    "toolhead.pen_unmount_speed",
    "toolhead.glue_z_offset",
    "toolhead.prime_length",
    "wiping.wiper_x",
    "wiping.wiper_y",
    "wiping.wipetower_speed",
    "wiping.have_wiping_components",
    "wiping.user_dry_time",
];

/// 进程内算一次：随包目录解析、注册表取 key、字段清单反射，都是只读。
pub fn manifest() -> &'static CapabilityManifest {
    static CACHE: OnceLock<CapabilityManifest> = OnceLock::new();
    CACHE.get_or_init(build)
}

fn build() -> CapabilityManifest {
    let parsed = preset::model::parsed_fields();
    let editable = editable_params();

    /*
     * 消费级别：verified 表里的是有证据的；注册表里其余参数按约定会被后处理读，
     * 但没有改值验证 ⇒ declared；解析得到却连编辑都没有的字段 ⇒ unconsumed。
     */
    let consumed: Vec<ConsumedParam> = parsed
        .iter()
        .map(|name| {
            let level = if CONSUMED_VERIFIED.contains(&name.as_str()) {
                ConsumedLevel::Verified
            } else if editable.contains(name) {
                ConsumedLevel::Declared
            } else {
                ConsumedLevel::Unconsumed
            };
            ConsumedParam {
                name: name.clone(),
                level,
            }
        })
        .collect();

    let version = crate::runtime::structure::APP_VERSION.to_owned();
    let build_kind = crate::runtime::client_identity::current()
        .as_str()
        .to_owned();
    let supported_schema_versions =
        crate::runtime::asset_resolver::SUPPORTED_SCHEMA_VERSIONS.to_vec();
    let capabilities = crate::runtime::asset_resolver::CAPABILITIES
        .iter()
        .map(|s| (*s).to_owned())
        .collect::<Vec<_>>();
    let projected: Vec<String> = Vec::new();

    let mut out = CapabilityManifest {
        version,
        build_kind,
        supported_schema_versions,
        capabilities,
        parsed,
        editable,
        consumed,
        projected,
        contract_hash: String::new(),
    };
    out.contract_hash = hash_of(&out);
    out
}

/// 注册表里的参数 key（`toolhead.MKP_retract`），来自**随包**目录。
fn editable_params() -> Vec<String> {
    let mut out: Vec<String> = serde_json::from_slice::<crate::runtime::catalog::Catalog>(
        crate::runtime::EMBEDDED_CATALOG,
    )
    /*
     * 注册表的 `key` 是**参数路径**（`toolhead.offset.x`），TOML 里叫
     * `offset_x`。能力清单与 `parsed` 同口径，一律用 `section.tomlKey`。
     */
    .map(|c| {
        c.registry
            .params
            .iter()
            .filter_map(|p| {
                let section = p.key.split('.').next()?;
                Some(format!("{section}.{}", p.toml_key))
            })
            .collect()
    })
    .unwrap_or_default();
    out.sort();
    out.dedup();
    if cfg!(feature = "compat-probe-limited") {
        out.retain(|key| !key.starts_with("toolhead.compatProbe"));
    }
    out
}

fn hash_of(m: &CapabilityManifest) -> String {
    let payload = serde_json::json!({
        "version": m.version,
        "buildKind": m.build_kind,
        "schemas": m.supported_schema_versions,
        "capabilities": m.capabilities,
        "parsed": m.parsed,
        "editable": m.editable,
        "consumed": m.consumed,
        "projected": m.projected,
    });
    let text = serde_json::to_string(&payload).unwrap_or_default();
    crate::runtime::download_tx::hex_sha256(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_covers_the_parser_surface() {
        let m = manifest();
        assert!(m.parsed.len() > 100, "解析面太小：{}", m.parsed.len());
        assert!(!m.editable.is_empty(), "注册表没读到，editable 不该为空");
        assert_eq!(
            m.consumed.len(),
            m.parsed.len(),
            "每个解析字段都要有消费级别"
        );
        assert!(m.parsed.contains(&"toolhead.MKP_retract".to_owned()));
        #[cfg(not(feature = "compat-probe-limited"))]
        assert!(
            m.parsed.iter().any(|p| p == "toolhead.compatProbeA"),
            "parsed 缺 compatProbeA：{:?}",
            m.parsed
                .iter()
                .filter(|p| p.contains("compat"))
                .collect::<Vec<_>>()
        );
        #[cfg(feature = "compat-probe-limited")]
        assert!(
            m.parsed
                .iter()
                .all(|p| !p.starts_with("toolhead.compatProbe")),
            "受限构建的能力清单里不该有探针字段"
        );
        assert_eq!(m.contract_hash.len(), 64, "契约哈希是 SHA-256");
    }

    #[test]
    fn verified_params_are_really_parsed_and_editable() {
        let m = manifest();
        for name in CONSUMED_VERIFIED {
            assert!(
                m.parsed.contains(&name.to_string()),
                "{name} 解析不了却登记了已验证"
            );
            assert!(
                m.editable.contains(&name.to_string()),
                "{name} 不能在参数页编辑"
            );
            let entry = m
                .consumed
                .iter()
                .find(|c| c.name == *name)
                .expect("消费表漏了已验证参数");
            assert_eq!(entry.level, ConsumedLevel::Verified);
        }
    }

    #[test]
    fn levels_are_not_inflated() {
        let m = manifest();
        for entry in &m.consumed {
            if !CONSUMED_VERIFIED.contains(&entry.name.as_str()) {
                assert_ne!(
                    entry.level,
                    ConsumedLevel::Verified,
                    "{} 没有改值证据却标了 verified",
                    entry.name
                );
            }
            if !m.editable.contains(&entry.name) {
                assert_eq!(
                    entry.level,
                    ConsumedLevel::Unconsumed,
                    "{} 不可编辑却标了 declared",
                    entry.name
                );
            }
        }
    }

    #[test]
    fn contract_hash_is_stable_and_sensitive() {
        let a = manifest();
        let b = manifest();
        assert_eq!(
            a.contract_hash, b.contract_hash,
            "同一份能力清单，哈希必须稳定"
        );

        let mut changed = a.clone();
        changed.parsed.push("toolhead.zz_new".to_owned());
        assert_ne!(hash_of(&changed), a.contract_hash, "字段集变了，哈希必须变");
    }
}
