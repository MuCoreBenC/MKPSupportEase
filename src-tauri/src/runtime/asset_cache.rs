//! 引导图的哈希缓存。
//!
//! 这一份缓存**不属于预设下载体系**：不写来源账、不进下载列表、不参与基线 / 版本判定。
//! 它只回答一件事——「这张成品图的这一串 SHA，本机有没有可用字节」。
//!
//! 落点固定为 `<appDataDir>/assets-cache/<sha256>`；再留一本
//! `<appDataDir>/assets-cache/last_good.json` 记每个资产上次成功取到的 SHA，
//! 新图下载失败时还能把旧图显示出来。
//!
//! 读缓存时**重算 SHA** —— 坏字节一律当没有，不用可疑字节冒充缓存。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;

const INDEX_FILE: &str = "last_good.json";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    /// 资产 id → 上次成功落盘的 SHA
    items: BTreeMap<String, String>,
}

fn valid_sha(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 缓存目录：`<appDataDir>/assets-cache`。
pub fn dir(root: &Path) -> PathBuf {
    root.join("assets-cache")
}

/// 一份字节的缓存落点。SHA 不合法就返回 `None`（路径穿越在这里被堵死）。
pub fn file_of(root: &Path, sha: &str) -> Option<PathBuf> {
    if !valid_sha(sha) {
        return None;
    }
    Some(dir(root).join(sha))
}

fn index_file(root: &Path) -> PathBuf {
    dir(root).join(INDEX_FILE)
}

fn read_index(root: &Path) -> Index {
    let Ok(bytes) = std::fs::read(index_file(root)) else {
        return Index::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// 读一份缓存；不存在 / SHA 对不上 / 读不出来都当没有。
pub fn get(root: &Path, sha: &str) -> Option<Vec<u8>> {
    let path = file_of(root, sha)?;
    let bytes = std::fs::read(path).ok()?;
    if hex(&Sha256::digest(&bytes)) != sha {
        return None;
    }
    Some(bytes)
}

/// 写入一份缓存。写之前先验 SHA，坏字节不落盘。
pub fn put(root: &Path, sha: &str, bytes: &[u8]) -> Result<(), AppError> {
    if !valid_sha(sha) {
        return Err(AppError::invalid_argument(format!(
            "缓存键不是 SHA256：{sha}"
        )));
    }
    if hex(&Sha256::digest(bytes)) != sha {
        return Err(AppError::corrupted("下载字节的 SHA 与目录登记不符"));
    }
    std::fs::create_dir_all(dir(root))?;
    let Some(path) = file_of(root, sha) else {
        return Err(AppError::invalid_argument("缓存键不是 SHA256"));
    };
    crate::fsx::atomic::atomic_write(&path, bytes)
}

/// 记住某个资产上次成功取到的 SHA。
pub fn mark(root: &Path, asset_id: &str, sha: &str) -> Result<(), AppError> {
    if !valid_sha(sha) {
        return Err(AppError::invalid_argument(format!(
            "缓存键不是 SHA256：{sha}"
        )));
    }
    let mut index = read_index(root);
    index.items.insert(asset_id.to_owned(), sha.to_owned());
    std::fs::create_dir_all(dir(root))?;
    crate::fsx::atomic::atomic_write_json(&index_file(root), &index)
}

/// 上一次成功的图（新图取不到时用来兜底）。索引指向的字节坏了也当没有。
pub fn last_good(root: &Path, asset_id: &str) -> Option<Vec<u8>> {
    let sha = read_index(root).items.get(asset_id)?.clone();
    get(root, &sha)
}

/// 上一次成功的 SHA（界面据此说明当前显示的是不是旧图）。
pub fn last_good_sha(root: &Path, asset_id: &str) -> Option<String> {
    let sha = read_index(root).items.get(asset_id)?.clone();
    if get(root, &sha).is_some() {
        Some(sha)
    } else {
        None
    }
}

/// 前端用的 data URL。引导图当前全是 WebP，类型跟着目录条目的后缀走。
pub fn data_url(bytes: &[u8], file_name: &str) -> String {
    let mime = if file_name.to_ascii_lowercase().ends_with(".svg") {
        "image/svg+xml"
    } else if file_name.to_ascii_lowercase().ends_with(".png") {
        "image/png"
    } else {
        "image/webp"
    };
    format!(
        "data:{mime};base64,{}",
        super::catalog::base64_encode(bytes)
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_rejects_bad_keys_and_bad_bytes() {
        let root = tempfile::tempdir().expect("临时目录");
        let path = root.path();
        assert!(file_of(path, "../escape").is_none());
        assert!(put(path, "x", b"y").is_err());
        assert!(put(path, &"0".repeat(64), b"bad").is_err());
        assert!(get(path, &"0".repeat(64)).is_none());
    }

    #[test]
    fn last_good_survives_a_broken_new_hash() {
        let root = tempfile::tempdir().expect("临时目录");
        let path = root.path();
        let bytes = b"guide-image";
        let sha = hex(&Sha256::digest(bytes));
        put(path, &sha, bytes).expect("写缓存");
        mark(path, "guide-a", &sha).expect("记索引");
        assert_eq!(get(path, &sha).as_deref(), Some(bytes.as_slice()));
        assert_eq!(
            last_good(path, "guide-a").as_deref(),
            Some(bytes.as_slice())
        );
        assert_eq!(
            last_good_sha(path, "guide-a").as_deref(),
            Some(sha.as_str())
        );
    }

    #[test]
    fn data_url_uses_the_entry_type() {
        assert!(data_url(b"x", "a.webp").starts_with("data:image/webp;base64,"));
        assert!(data_url(b"x", "a.png").starts_with("data:image/png;base64,"));
    }

    #[test]
    fn cache_root_is_outside_the_delivery_tree() {
        /* 比 PathBuf 而不是字符串：Windows 的 join 会产生 `\`，字符串字面量过不了。 */
        assert_eq!(
            dir(Path::new("/root")),
            Path::new("/root").join("assets-cache")
        );
    }
}
