//! 下载内容的真实格式校验（M7-A）。
//!
//! SHA / size 只证明"字节没坏"，不证明"这份内容本客户端读得懂"。
//! 这里在 staging 之前用真实解析器验一遍：MKP 走 `preset::read`，
//! 切片器 JSON 走 `serde_json`。坏格式在 Prepared 之前就被拒，不进事务。

use crate::error::AppError;
use crate::runtime::catalog::{self, CatalogFile};

/// 校验下载字节是不是它自称的那种资产。
pub fn validate_downloaded(file: &CatalogFile, bytes: &[u8]) -> Result<(), AppError> {
    match file.kind.as_str() {
        catalog::kind::PRESET => {
            let text = std::str::from_utf8(bytes).map_err(|e| {
                AppError::corrupted(format!("MKP 预设不是 UTF-8：{e}"))
                    .with_message_code("E_FORMAT_UTF8_001")
            })?;
            preset::read::read_preset_from_bytes(text.to_owned())
                .map(|_| ())
                .map_err(|e| {
                    AppError::corrupted(format!("MKP 预设格式不合法：{e}"))
                        .with_message_code("E_FORMAT_MKP_001")
                })
        }
        catalog::kind::BBS_CONFIG => serde_json::from_slice::<serde_json::Value>(bytes)
            .map(|_| ())
            .map_err(|e| {
                AppError::corrupted(format!("切片器 JSON 格式不合法：{e}"))
                    .with_message_code("E_FORMAT_BBS_001")
            }),
        catalog::kind::CALIBRATION_TABLE => {
            let text = std::str::from_utf8(bytes).map_err(|e| {
                AppError::corrupted(format!("校准档表不是 UTF-8：{e}"))
                    .with_message_code("E_FORMAT_CALIB_001")
            })?;
            postprocess::postproc::calib_models::parse(text, "OTA 校准档表")
                .map(|_| ())
                .map_err(|e| {
                    AppError::corrupted(format!("校准档表校验没过：{e}"))
                        .with_message_code("E_FORMAT_CALIB_002")
                })
        }
        /* MODEL 及其它二进制资源：SHA/size 已验，格式交给各自消费者，这里不猜。 */
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(kind: &str) -> CatalogFile {
        CatalogFile {
            kind: kind.to_owned(),
            file_name: "x".to_owned(),
            path: "x".to_owned(),
            machine_id: "A1".to_owned(),
            version_id: String::new(),
            sha256: None,
            size: None,
            ..Default::default()
        }
    }

    #[test]
    fn valid_mkp_passes() {
        let toml = "# machine: A1\n[toolhead]\noffset_x = 0.0\n";
        assert!(validate_downloaded(&file(catalog::kind::PRESET), toml.as_bytes()).is_ok());
    }

    #[test]
    fn bad_mkp_is_rejected() {
        let bad = "not valid toml ===== [[";
        assert!(validate_downloaded(&file(catalog::kind::PRESET), bad.as_bytes()).is_err());
    }

    #[test]
    fn bbs_json_validation() {
        assert!(validate_downloaded(&file(catalog::kind::BBS_CONFIG), br#"{"a":1}"#).is_ok());
        assert!(validate_downloaded(&file(catalog::kind::BBS_CONFIG), b"not json").is_err());
    }

    #[test]
    fn unknown_kind_is_not_guessed() {
        assert!(validate_downloaded(&file(catalog::kind::MODEL), b"\x00\x01binary").is_ok());
    }
}
