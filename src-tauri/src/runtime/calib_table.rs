//! 校准档表 OTA 的**原子来源裁决**（2026-12-24）。
//!
//! # 两份文件，二选一，绝不混用
//!
//! - **出厂份**：`EMBEDDED_CALIBRATION_MODELS`（`include_str!` 编译期钉进二进制）——
//!   基线，永远可用，随客户端版本走。
//! - **OTA 份**：catalog 里 `kind = calibration_table` 的一条 `CatalogFile`，走内容寻址
//!   下载 + sha256 校验，独立于出厂份。改档表参数只需更新这份并重算目录，不用重编客户端。
//!
//! 钩子启动时调 [`resolve`] 一次，**整份**裁决：OTA 份逐关通过就整份用它；任一关失败就
//! 整份回落出厂份，并记录回落原因。绝不把两份的 `[[models]]` 混起来，也不留半份 ——
//! 装进 `machine_dims` 的永远是一份完整的 `Vec<ModelProfile>`。
//!
//! # OTA 份的关卡（缺一不可）
//!
//! 1. 已发布 catalog 里找得到 `calibration_table` 条目，且给了期望 `sha256`；
//! 2. 内容库里读得到字节，且实算 sha256 与期望值一致（`content::read_bytes` 也会核一次）；
//! 3. UTF-8 解码成功；
//! 4. `calib_models::parse` 严格校验通过（尺寸为正、档位唯一、footprint 不重叠、
//!    centroid 必填、glue 配置合法、`schemaVersion` 不高于本客户端支持）。
//!
//! 第 4 条也是**版本门控**：旧客户端遇到含新字段 / 新版本的 OTA 档表会解析失败，
//! 于是整份回落出厂份，不会因为看不懂而算错几何。
//!
//! 生效来源、sha256 与回落原因存进进程级 [`facts`]（归档写结论与日志读它）。

use std::path::Path;
use std::sync::OnceLock;

use postprocess::postproc::calib_models::{self, ModelProfile};

use super::catalog::{self, kind};

/// 档表生效来源：`"bundled"` = 出厂份，`"ota"` = OTA 份。
pub mod source {
    pub const BUNDLED: &str = "bundled";
    pub const OTA: &str = "ota";
}

/// 一次裁决的事实（写进日志与报告结论）。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationTableFacts {
    /// 生效来源：`bundled` / `ota`。
    pub source: &'static str,
    /// 生效那份档表的 sha256（出厂份是编译期那份的哈希，OTA 份是实测字节的哈希）。
    pub sha256: String,
    /// 回落原因。OTA 生效时为 `None`；走了出厂份且确实尝试过 OTA 时说明为什么回落。
    /// 首次启动、目录里还没有 OTA 档表条目时也走出厂份，这里记「目录尚无 OTA 档表」。
    pub fallback_reason: Option<String>,
}

static FACTS: OnceLock<CalibrationTableFacts> = OnceLock::new();

/// 记录本次进程裁决出的档表事实（只装一次，与 `machine_dims::install` 同生命周期）。
pub fn record(facts: CalibrationTableFacts) {
    let _ = FACTS.set(facts);
}

/// 本次进程生效的档表事实。
pub fn facts() -> Option<&'static CalibrationTableFacts> {
    FACTS.get()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    catalog::hex(&Sha256::digest(bytes))
}

/// 尝试从 OTA 份取一份完整档表；`Err` 就是回落原因。
fn try_ota(root: &Path) -> Result<(Vec<ModelProfile>, String), String> {
    let cat = super::load_released_catalog(root)
        .map_err(|e| format!("读不到已发布目录：{}", e.message))?;
    let file = cat
        .files
        .iter()
        .find(|f| f.kind == kind::CALIBRATION_TABLE)
        .ok_or_else(|| "目录里没有 OTA 校准档表条目".to_string())?;
    let want = file
        .expected_sha()
        .ok_or_else(|| "OTA 校准档表条目没有 sha256 期望值".to_string())?
        .to_owned();

    let bytes = super::delivery::stored_bytes(root, file)
        .ok_or_else(|| "OTA 校准档表还没下载或内容库缺失".to_string())?;
    let got = sha256_hex(&bytes);
    if !got.eq_ignore_ascii_case(&want) {
        return Err(format!(
            "OTA 校准档表 sha256 不符（期望 {}，实际 {}）",
            want, got
        ));
    }
    let text = String::from_utf8(bytes).map_err(|e| format!("OTA 校准档表不是 UTF-8：{e}"))?;
    let profiles = calib_models::parse(&text, "OTA 校准档表")
        .map_err(|e| format!("OTA 校准档表校验没过：{e}"))?;
    Ok((profiles, got))
}

/// 原子裁决：返回**完整的一份** `Vec<ModelProfile>` 及其来源事实。
///
/// `root` 是内部数据根；`None` 表示拿不到数据根（此时直接走出厂份，不猜路径）。
/// `embedded` 是编译期钉进二进制的出厂份正文，由调用方传入（便于测试注入）。
pub fn resolve(root: Option<&Path>, embedded: &str) -> (Vec<ModelProfile>, CalibrationTableFacts) {
    let embedded_sha = sha256_hex(embedded.as_bytes());
    let bundled = || {
        calib_models::parse(embedded, "随包校准档表")
            .expect("出厂份校准档表必须合法 —— 这是编译期钉死的那一份")
    };

    match root
        .ok_or_else(|| "拿不到内部数据根".to_string())
        .and_then(try_ota)
    {
        Ok((profiles, sha)) => {
            let facts = CalibrationTableFacts {
                source: source::OTA,
                sha256: sha,
                fallback_reason: None,
            };
            tracing::info!(
                source = facts.source,
                sha256 = %facts.sha256,
                "校准档表生效来源：OTA 份"
            );
            (profiles, facts)
        }
        Err(reason) => {
            let facts = CalibrationTableFacts {
                source: source::BUNDLED,
                sha256: embedded_sha,
                fallback_reason: Some(reason.clone()),
            };
            tracing::warn!(
                source = facts.source,
                sha256 = %facts.sha256,
                reason = %reason,
                "校准档表回落出厂份（整份，不与 OTA 混用）"
            );
            (bundled(), facts)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::content;

    fn embedded_raw() -> &'static str {
        "[[models]]\nid = 'z'\nmode = ['ZOffset']\nfootprintW = 10.0\nfootprintH = 2.0\ndatumX = 0.1\ndatumY = 0.1\nsquareSpacing = 1.0\nsquareCount = 1\n\n[models.centroid]\ndxSign = 1\ndySign = 0\nminRatio = 0.01\nsquare = false\n"
    }

    fn ota_raw() -> &'static str {
        "[[models]]\nid = 'ease2'\nmode = ['ZOffset']\nfootprintW = 115.6\nfootprintH = 25.5\ndatumX = 0.1\ndatumY = 0.1\nsquareSpacing = 1.0\nsquareCount = 1\n\n[models.centroid]\ndxSign = 1\ndySign = 0\nminRatio = 0.01\nsquare = false\n"
    }

    fn put_ota(root: &Path, bytes: &[u8]) {
        let sha = sha256_hex(bytes);
        content::ensure(root, &sha, bytes).unwrap();
        let file = catalog::CatalogFile {
            kind: kind::CALIBRATION_TABLE.to_owned(),
            path: "assets/calibration/calibration_models.toml".to_owned(),
            file_name: "calibration_models.toml".to_owned(),
            sha256: Some(sha.clone()),
            size: Some(bytes.len() as u64),
            ..Default::default()
        };
        crate::runtime::delivery_index::record_content(
            root,
            kind::CALIBRATION_TABLE,
            &file.path,
            &sha,
            Some(bytes.len() as u64),
        )
        .unwrap();
        // 写一份 released catalog 让它被 `load_released_catalog` 读到
        let cat = catalog::Catalog {
            catalog_schema: catalog::CATALOG_SCHEMA,
            files: vec![file],
            ..Default::default()
        };
        let path = crate::runtime::paths::catalog_file(root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::fsx::atomic::atomic_write(&path, cat.to_pretty_json().unwrap().as_bytes()).unwrap();
    }

    #[test]
    fn ota_valid_wins_whole_table() {
        let root = tempfile::tempdir().unwrap();
        put_ota(root.path(), ota_raw().as_bytes());
        let (profiles, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(
            facts.source,
            source::OTA,
            "reason={:?}",
            facts.fallback_reason
        );
        assert_eq!(facts.fallback_reason, None);
        assert_eq!(facts.sha256, sha256_hex(ota_raw().as_bytes()));
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, "ease2");
    }

    #[test]
    fn bad_sha_falls_back_to_bundled_whole_table() {
        let root = tempfile::tempdir().unwrap();
        put_ota(root.path(), ota_raw().as_bytes());
        // 改内容库里的字节，名字（sha）不动 → 哈希校验失败
        let sha = sha256_hex(ota_raw().as_bytes());
        let p = content::content_path(root.path(), &sha);
        crate::fsx::atomic::atomic_write(&p, b"tampered").unwrap();
        let (profiles, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        let reason = facts.fallback_reason.as_deref().unwrap();
        assert!(
            reason.contains("sha256") || reason.contains("内容库"),
            "篡改字节应因哈希校验失败回落：{reason}"
        );
        assert_eq!(profiles[0].id, "z");
    }

    #[test]
    fn invalid_ota_falls_back_to_bundled() {
        let root = tempfile::tempdir().unwrap();
        put_ota(root.path(), b"not a valid calibration table");
        let (profiles, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        assert!(facts.fallback_reason.is_some());
        assert_eq!(profiles[0].id, "z");
    }

    #[test]
    fn no_root_or_no_ota_entry_falls_back_to_bundled() {
        let root = tempfile::tempdir().unwrap();
        let (profiles, facts) = resolve(Some(root.path()), embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
        assert_eq!(profiles[0].id, "z");
        let (_, facts) = resolve(None, embedded_raw());
        assert_eq!(facts.source, source::BUNDLED);
    }
}
