//! **软件发布清单验签**（每平台一份清单 + 分离 `.sig`）。
//!
//! # 信任链
//!
//! ```text
//! 编译期公钥（release_pubkey.txt）→ 验清单原始字节签名 → 清单内 version / size / sha256 / URL
//! 获得私钥背书 → 下载后按 sha256 校验 → 资产名含版本二道防线 → 安装
//! ```
//!
//! 公钥编译期 `include_str!` 随包，**绝不从网上取**，也不从清单里读；私钥只在发布侧
//! （`MKP_RELEASE_SIGNING_KEY`）。于是「拿到发布权限就能同时改包和 sha256」这条同源
//! 缺口被独立密钥根堵住：改了清单就得重签，而重签需要私钥。
//!
//! # 为什么不重序列化
//!
//! 签的是**原始字节**。换行、空格、字段顺序差一个字节都会破坏签名，所以先验签、再
//! 把同一份字节交给 [`super::release_info::parse_verified`]，绝不经 JSON 解析再拼回去。

use base64::Engine as _;
use ed25519_dalek::{Signature, VerifyingKey};
use postprocess::diag::messages;

use crate::error::AppError;

/// 编译期随包的 Ed25519 公钥（base64 编码的 32 字节）。
/// 换密钥必须随新客户端发版 —— 旧在线版本不认新公钥。
pub const PUBKEY_B64: &str = include_str!("release_pubkey.txt");

const KEY_MISSING: &str = "ui.runtime.updater.493";
const KEY_INVALID: &str = "ui.runtime.updater.494";
const KEY_MALFORMED: &str = "ui.runtime.updater.495";

fn coded(key: &str) -> AppError {
    AppError::corrupted(messages::text(key, &[]))
        .with_message_code(messages::code_of(key).unwrap_or_default())
}

/// `.sig` 缺失（没取到分离签名文件）时的错误。
pub fn missing_signature() -> AppError {
    coded(KEY_MISSING)
}

/// 以编译期公钥验清单**原始字节**的 Ed25519 签名。
///
/// - `.sig` 不是合法 base64 / 不是 64 字节 → 「签名格式不对」（`E_UPDATE_SIG_MALFORMED_001`）；
/// - 签名与公钥对不上 → 「签名不匹配」（`E_UPDATE_SIG_INVALID_001`）；
/// - 通过 → `Ok(())`。
pub fn verify_manifest(bytes: &[u8], signature_b64: &str) -> Result<(), AppError> {
    verify_with_pubkey(bytes, signature_b64, PUBKEY_B64)
}

/// 以指定公钥验签（单测注入测试密钥对用，生产只走 [`verify_manifest`]）。
pub fn verify_with_pubkey(
    bytes: &[u8],
    signature_b64: &str,
    pubkey_b64: &str,
) -> Result<(), AppError> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let sig_bytes = b64
        .decode(signature_b64.trim())
        .map_err(|_| coded(KEY_MALFORMED))?;
    let sig_bytes: [u8; 64] = sig_bytes.try_into().map_err(|_| coded(KEY_MALFORMED))?;
    let sig = Signature::from_bytes(&sig_bytes);
    let pk_bytes = b64
        .decode(pubkey_b64.trim())
        .map_err(|e| AppError::internal("编译期公钥损坏").with_detail(e.to_string()))?;
    let pk_bytes: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| AppError::internal("编译期公钥长度不对"))?;
    let key = VerifyingKey::from_bytes(&pk_bytes)
        .map_err(|e| AppError::internal("编译期公钥不可用").with_detail(e.to_string()))?;
    key.verify_strict(bytes, &sig)
        .map_err(|_| coded(KEY_INVALID))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer as _, SigningKey};

    /// **测试专用**密钥对（绝不是真发布密钥 —— 真私钥只在发布机/CI 环境变量里，不进仓库）。
    const TEST_SEED: [u8; 32] = [
        0x58, 0x87, 0x5c, 0xac, 0x60, 0x26, 0x97, 0xcc, 0xa2, 0xac, 0xb0, 0xce, 0x9a, 0xdb, 0xee,
        0x11, 0x68, 0x6c, 0x7a, 0x46, 0x42, 0x2a, 0x0a, 0xee, 0x49, 0xf9, 0xec, 0x13, 0xed, 0x91,
        0x31, 0x26,
    ];
    const TEST_PUB: &str = "HpokyvMr/Zh1eObCFluI5iOcNcy6btfwI8kyatJGVdo=";

    fn sign(bytes: &[u8]) -> String {
        let key = SigningKey::from_bytes(&TEST_SEED);
        base64::engine::general_purpose::STANDARD.encode(key.sign(bytes).to_bytes())
    }

    fn verify(bytes: &[u8], sig: &str) -> Result<(), AppError> {
        verify_with_pubkey(bytes, sig, TEST_PUB)
    }

    #[test]
    fn a_valid_signature_passes() {
        let bytes = br#"{"releaseSchema":1,"version":"0.0.19","assets":[]}"#;
        assert!(verify(bytes, &sign(bytes)).is_ok());
    }

    #[test]
    fn a_tampered_manifest_is_refused() {
        let bytes = br#"{"releaseSchema":1,"version":"0.0.19","assets":[]}"#;
        let sig = sign(bytes);
        let tampered = br#"{"releaseSchema":1,"version":"0.0.20","assets":[]}"#;
        let err = verify(tampered, &sig).expect_err("改过字节就该拒");
        assert!(err.message.contains("签名不匹配"), "{}", err.message);
        assert_eq!(
            err.message_code.as_deref(),
            Some("E_UPDATE_SIG_INVALID_001")
        );
    }

    #[test]
    fn malformed_signatures_are_refused() {
        let bytes = b"anything";
        for bad in ["", "not-base64!!!", "AAAA", &sign(bytes)[..8]] {
            let err = verify(bytes, bad).expect_err("格式坏的签名该拒");
            assert_eq!(
                err.message_code.as_deref(),
                Some("E_UPDATE_SIG_MALFORMED_001")
            );
        }
    }

    /// 编译期公钥是合法 Ed25519  verifying key（不碰真私钥）。
    #[test]
    fn the_compiled_pubkey_is_a_valid_verifying_key() {
        let key = SigningKey::from_bytes(&TEST_SEED);
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(key.verifying_key().to_bytes()),
            TEST_PUB,
            "测试公钥与测试 seed 要成对"
        );
        let real = base64::engine::general_purpose::STANDARD
            .decode(PUBKEY_B64.trim())
            .expect("编译期公钥应是合法 base64");
        assert_eq!(real.len(), 32);
        VerifyingKey::from_bytes(&real.try_into().unwrap()).expect("编译期公钥应可用");
    }
}
