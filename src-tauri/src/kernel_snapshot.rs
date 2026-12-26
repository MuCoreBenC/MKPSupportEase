//! 编译期内核源码快照（2026-12-20）。
//!
//! 快照由 `src-tauri/build.rs` 在编译期从工作区收集、压成确定性的 gzip 包并
//! `include_bytes!` 进二进制；本模块只负责：
//!
//! 1. 暴露这份快照的身份（id / sha256 / 文件数 / commit / dirty / 未提交补丁哈希）；
//! 2. 在归档时把原始字节写进记录目录（`<记录>_kernel-src.tar.gz`）；
//! 3. 提供只读解码与逐文件校验，供测试与复现检查使用。
//!
//! 运行时**不读仓库**（AGENTS §1.7）：所有数据都来自编译期嵌入的字节。

use std::path::Path;

use crate::error::AppError;

/// 编译期嵌入的快照包（gzip；格式见 `build.rs` 的 `emit_kernel_snapshot`）。
pub const KERNEL_SRC_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kernel-src.tar.gz"));

pub const SNAPSHOT_ID: &str = env!("MKPSE_KERNEL_SNAPSHOT_ID");
pub const SNAPSHOT_SHA256: &str = env!("MKPSE_KERNEL_SNAPSHOT_SHA256");
pub const SNAPSHOT_FILES: &str = env!("MKPSE_KERNEL_SNAPSHOT_FILES");
pub const SNAPSHOT_COMMIT: &str = env!("MKPSE_KERNEL_SNAPSHOT_COMMIT");
pub const SNAPSHOT_DIRTY: &str = env!("MKPSE_KERNEL_SNAPSHOT_DIRTY");
pub const SNAPSHOT_DIFF_SHA256: &str = env!("MKPSE_KERNEL_SNAPSHOT_DIFF_SHA256");
pub const SNAPSHOT_VERSION: &str = env!("MKPSE_KERNEL_SNAPSHOT_VERSION");
pub const SNAPSHOT_BUILD_KIND: &str = env!("MKPSE_KERNEL_SNAPSHOT_BUILD_KIND");

/// 记录进 `_meta.json` 的 `kernelSnapshot` 一格（也用于复现校验工具）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelSnapshotInfo {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

impl KernelSnapshotInfo {
    /// 当前二进制的快照身份（文件落点由归档层按记录名补）。
    pub fn current() -> Self {
        Self {
            available: !KERNEL_SRC_GZ.is_empty(),
            id: Some(SNAPSHOT_ID.to_owned()),
            sha256: Some(SNAPSHOT_SHA256.to_owned()),
            size_bytes: Some(KERNEL_SRC_GZ.len() as u64),
            file_count: SNAPSHOT_FILES.parse::<u64>().ok(),
            commit: Some(SNAPSHOT_COMMIT.to_owned()),
            dirty: Some(SNAPSHOT_DIRTY == "true"),
            diff_sha256: if SNAPSHOT_DIFF_SHA256.is_empty() {
                None
            } else {
                Some(SNAPSHOT_DIFF_SHA256.to_owned())
            },
            version: Some(SNAPSHOT_VERSION.to_owned()),
            build_kind: Some(SNAPSHOT_BUILD_KIND.to_owned()),
            unavailable_reason: None,
        }
    }
}

/// 快照包的解析结果（只读；供复现检查与测试）。
#[derive(Debug, Clone)]
pub struct DecodedBundle {
    pub header: serde_json::Value,
    pub files: Vec<DecodedFile>,
    /// 未提交补丁原文（空串 = 工作区干净或拿不到 git）。
    pub uncommitted_patch: String,
}

#[derive(Debug, Clone)]
pub struct DecodedFile {
    pub path: String,
    pub sha256: String,
    pub bytes: Vec<u8>,
}

/// 把编译期嵌入的快照写进记录目录，并核对 gzip 包的 SHA-256。
pub fn write_to(path: &Path) -> Result<(), AppError> {
    let actual = sha256_hex(KERNEL_SRC_GZ);
    if actual != SNAPSHOT_SHA256 {
        return Err(AppError::corrupted(format!(
            "内核源码快照校验失败：期望 {SNAPSHOT_SHA256}，实际 {actual}"
        )));
    }
    crate::fsx::atomic::atomic_write(path, KERNEL_SRC_GZ)
}

/// 解码一份快照包并逐文件校验 SHA-256。
pub fn decode(bytes: &[u8]) -> Result<DecodedBundle, String> {
    use std::io::Read;
    let mut decoder = flate2::read::GzDecoder::new(bytes);
    let mut raw = Vec::new();
    decoder
        .read_to_end(&mut raw)
        .map_err(|e| format!("解压内核源码快照失败: {e}"))?;
    let magic = b"MKPSEKSRC1\n";
    if raw.len() < magic.len() + 8 || &raw[..magic.len()] != magic {
        return Err("内核源码快照魔数不符".to_owned());
    }
    let len_at = magic.len();
    let mut len_bytes = [0u8; 8];
    len_bytes.copy_from_slice(&raw[len_at..len_at + 8]);
    let header_len = u64::from_le_bytes(len_bytes) as usize;
    let header_start = len_at + 8;
    let header_end = header_start
        .checked_add(header_len)
        .ok_or_else(|| "内核源码快照头长度溢出".to_owned())?;
    if header_end > raw.len() {
        return Err("内核源码快照头截断".to_owned());
    }
    let header: serde_json::Value = serde_json::from_slice(&raw[header_start..header_end])
        .map_err(|e| format!("内核源码快照头不是合法 JSON: {e}"))?;
    let payload = &raw[header_end..];
    let mut files = Vec::new();
    let list = header
        .get("files")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "内核源码快照头缺少 files".to_owned())?;
    for item in list {
        let path = item
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "files[] 缺少 path".to_owned())?
            .to_owned();
        let offset = item
            .get("offset")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "files[] 缺少 offset".to_owned())? as usize;
        let size = item
            .get("size")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "files[] 缺少 size".to_owned())? as usize;
        let expect_sha = item
            .get("sha256")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "files[] 缺少 sha256".to_owned())?
            .to_owned();
        let end = offset
            .checked_add(size)
            .ok_or_else(|| "files[] offset+size 溢出".to_owned())?;
        if end > payload.len() {
            return Err(format!("文件 {path} 超出快照负载范围"));
        }
        let data = &payload[offset..end];
        let actual = sha256_hex(data);
        if actual != expect_sha {
            return Err(format!(
                "文件 {path} 校验失败：期望 {expect_sha}，实际 {actual}"
            ));
        }
        files.push(DecodedFile {
            path,
            sha256: expect_sha,
            bytes: data.to_vec(),
        });
    }
    let patch = header
        .get("uncommittedPatch")
        .and_then(|p| {
            let off = p.get("offset")?.as_u64()? as usize;
            let size = p.get("size")?.as_u64()? as usize;
            let end = off.checked_add(size)?;
            payload.get(off..end)
        })
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    Ok(DecodedBundle {
        header,
        files,
        uncommitted_patch: patch,
    })
}

/// 校验记录目录里的快照文件：解包 + 对 `snapshotId`/文件哈希做复核。
pub fn verify_file(path: &Path) -> Result<DecodedBundle, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取快照失败: {e}"))?;
    decode(&bytes)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_snapshot_hashes_and_decodes_deterministically() {
        assert_eq!(sha256_hex(KERNEL_SRC_GZ), SNAPSHOT_SHA256);
        let bundle = decode(KERNEL_SRC_GZ).expect("嵌入的快照应能解码并逐文件校验");
        assert!(
            bundle
                .files
                .iter()
                .any(|f| f.path == "crates/postprocess/src/lib.rs"),
            "快照里应包含内核源码"
        );
        assert!(
            bundle.files.iter().all(|f| !f.path.contains("/workbench/")
                && !f.path.starts_with("src-tauri/src/workbench/")),
            "workbench 子树不进入内核快照"
        );
        assert_eq!(bundle.header["snapshotId"], SNAPSHOT_ID);
    }

    #[test]
    fn write_to_writes_exact_embedded_bundle_and_verifies() {
        let dir = tempfile::tempdir().expect("临时目录");
        let path = dir.path().join("k_kernel-src.tar.gz");
        write_to(&path).expect("写出快照");
        let bytes = std::fs::read(&path).expect("读快照");
        assert_eq!(sha256_hex(&bytes), SNAPSHOT_SHA256);
        let decoded = verify_file(&path).expect("校验快照");
        assert_eq!(decoded.header["snapshotId"], SNAPSHOT_ID);
    }
}
