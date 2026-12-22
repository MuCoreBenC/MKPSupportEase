//! **软件发布清单签发**（工作台发布链专用，客户端不编这个模块）。
//!
//! 私钥是 `scripts/generate-release-key.mjs` 生成的本机密钥文件（缺省 `~/.MKPSupportEase/release.key`，
//! 权限 0600、不进仓库、不打印内容）。`MKP_RELEASE_SIGNING_KEY` 指向该私钥文件，或直接给
//! base64 32 字节 Ed25519 seed（CI secret 用）。签发读的是文件/环境变量里的字节，绝不写进
//! 日志与回执。缺私钥 = 拒绝发布，不兜底、不跳过签名。
//! 公钥编译期烤进客户端（`runtime::release_signature::PUBKEY_B64`），换密钥须随新客户端交付。

use std::path::{Path, PathBuf};

use base64::Engine as _;
use ed25519_dalek::{Signer as _, SigningKey};

use crate::error::AppError;

/// 私钥环境变量名：可指向私钥文件，或直接是 base64 seed。
pub const KEY_ENV: &str = "MKP_RELEASE_SIGNING_KEY";

/// 缺省私钥文件路径（`~` 由读取方展开，见 `signing_key`）。
const DEFAULT_KEY_REL: &str = ".MKPSupportEase/release.key";

/// 缺私钥的稳定错误码（工作台是开发/发布链，按已有惯例给错误码，文案直接写在本模块）。
const KEY_MISSING_CODE: &str = "E_RELEASE_SIGNING_KEY_MISSING_001";

/// 展开 `~` 为 home 目录（跨平台：Unix 读 HOME，Windows 读 USERPROFILE）。
fn expand_home(raw: &str) -> std::path::PathBuf {
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .unwrap_or_default();
        return Path::new(&home).join(rest);
    }
    PathBuf::from(raw)
}

/// 读私钥：优先 `MKP_RELEASE_SIGNING_KEY`（文件或内联 seed），都没设则看缺省密钥文件。
/// 缺它 / 格式坏都如实报错（不兜底、不打印任何密钥内容）。
fn signing_key() -> Result<SigningKey, AppError> {
    let raw = std::env::var(KEY_ENV)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let seed = match raw {
        Some(v) if Path::new(&v).is_file() => read_seed_file(&v)?,
        Some(v) => v,
        None => {
            let home = std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .unwrap_or_default();
            let default = Path::new(&home).join(DEFAULT_KEY_REL);
            if default.is_file() {
                read_seed_file(&default.display().to_string())?
            } else {
                return Err(AppError::permission_denied(format!(
                    "发布清单需要私钥：设 {KEY_ENV} 指向私钥文件（或跑 node scripts/generate-release-key.mjs 生成缺省的 {}）—— 缺它就不能签发，不跳过",
                    default.display()
                ))
                .with_message_code(KEY_MISSING_CODE));
            }
        }
    };
    key_from_seed(&seed)
}

fn read_seed_file(path: &str) -> Result<String, AppError> {
    std::fs::read_to_string(expand_home(path))
        .map(|s| s.trim().to_owned())
        .map_err(|e| {
            AppError::permission_denied(format!("读不到私钥文件 {path}")).with_detail(e.to_string())
        })
}

/// 纯函数：base64 seed → 私钥；格式坏如实报错。单测直连它，避免与演练的进程环境变量抢。
fn key_from_seed(raw: &str) -> Result<SigningKey, AppError> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .map_err(|e| {
            AppError::invalid_argument(format!("{KEY_ENV} 不是合法 base64"))
                .with_detail(e.to_string())
        })?;
    let bytes: [u8; 32] = bytes.try_into().map_err(|_| {
        AppError::invalid_argument(format!("{KEY_ENV} 解出来不是 32 字节的 Ed25519 seed"))
    })?;
    Ok(SigningKey::from_bytes(&bytes))
}

/// 对**清单文本原始字节**签发 Ed25519 签名（base64，单行）。
///
/// 与客户端 `release_signature::verify_manifest` 同一份字节 —— 签名后不许再改清单一个字节。
pub fn sign_manifest(text: &str) -> Result<String, AppError> {
    let key = signing_key()?;
    Ok(base64::engine::general_purpose::STANDARD.encode(
        key.sign(text.as_bytes()).to_bytes(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer as _;

    /// 空 seed / 格式坏如实报错、不兜底（直连纯函数，不碰进程环境变量）。
    #[test]
    fn a_missing_or_malformed_seed_is_refused() {
        for bad in ["", "not-base64!!!", "AAAA"] {
            assert!(key_from_seed(bad).is_err(), "{bad:?} 不该被当成合法私钥");
        }
    }

    /// 合法 seed 能签发，且验签接口认得过（用测试专用密钥对，真私钥不进仓库）。
    #[test]
    fn a_valid_seed_signs_a_verifiable_manifest() {
        const TEST_SEED: &str = "WIdcrGAml8yirLDOmtvuEWhsekZCKgruSfnsE+2RMSY=";
        const TEST_PUB: &str = "HpokyvMr/Zh1eObCFluI5iOcNcy6btfwI8kyatJGVdo=";
        let key = key_from_seed(TEST_SEED).unwrap();
        let text = "清单原文";
        let sig = base64::engine::general_purpose::STANDARD.encode(key.sign(text.as_bytes()).to_bytes());
        crate::runtime::release_signature::verify_with_pubkey(text.as_bytes(), &sig, TEST_PUB)
            .unwrap();
    }
}
