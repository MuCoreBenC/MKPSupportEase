//! **本机参数使用统计**：只读汇总 `run/preset-history/*.json`，不复制、不上传。
//!
//! - 同一保存批次、同一参数只算一次有效调整（滑块拖动 / 反复开关仍保留原始条数）；
//! - 只认 `state == "saved"` 且 `!from_sync` 的条目；
//! - 时间窗口由调用方给（0 = 全部，7 / 30 = 近 N 天）；
//! - 文件损坏 / 旧 schema 忽略并 warn，目录不存在返回空统计；
//! - 缓存按目录文件指纹失效，`ipc::history` 写入 / 清空后主动清理。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::runtime::history::{self, HistoryFile};

/// 一个参数的统计结果（历史原始信息；当前 registry 的标签/归属由 IPC 层补齐）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamUsageEntry {
    pub key: String,
    pub label: String,
    pub tab: String,
    pub section: String,
    pub unit: Option<String>,
    /// 真正发生过调整的保存批次数（同一批去重）。
    pub batches: u32,
    /// 原始改值条目数（滑块拖动会多于批次数）。
    pub raw_changes: u32,
    pub first_ts: i64,
    pub last_ts: i64,
    pub last_from: String,
    pub last_to: String,
}

/// 一次统计扫描的结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamUsageReport {
    pub window_days: u32,
    pub generated_at: i64,
    pub files: u32,
    pub ignored_files: u32,
    pub total_entries: u64,
    pub params: Vec<ParamUsageEntry>,
}

#[derive(Debug, Clone)]
struct CachedBooks {
    fingerprint: Vec<(String, u64, u128)>,
    books: Vec<HistoryFile>,
    files: u32,
    ignored_files: u32,
}

static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedBooks>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<PathBuf, CachedBooks>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 历史账本被写入 / 清空后清掉统计缓存（指纹也能兜底，这里保证立即失效）。
pub fn invalidate_cache() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}

fn dir_fingerprint(dir: &Path) -> Vec<(String, u64, u128)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let meta = entry.metadata().ok();
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        out.push((name.to_owned(), len, mtime));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn parse_books(dir: &Path) -> (Vec<HistoryFile>, u32, u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (Vec::new(), 0, 0);
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            names.push((name.to_owned(), path));
        }
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    let mut books = Vec::new();
    let mut files = 0u32;
    let mut ignored = 0u32;
    for (name, path) in names {
        let Ok(bytes) = std::fs::read(&path) else {
            ignored = ignored.saturating_add(1);
            tracing::warn!(file = %name, "读不到本机参数历史，已忽略");
            continue;
        };
        match serde_json::from_slice::<HistoryFile>(&bytes) {
            Ok(book) => {
                files = files.saturating_add(1);
                books.push(book);
            }
            Err(err) => {
                ignored = ignored.saturating_add(1);
                tracing::warn!(file = %name, error = %err, "本机参数历史格式损坏，已忽略");
            }
        }
    }
    (books, files, ignored)
}

fn books_for(root: &Path, use_cache: bool) -> (Vec<HistoryFile>, u32, u32) {
    let dir = history::history_dir(root);
    if !use_cache {
        return parse_books(&dir);
    }
    let fingerprint = dir_fingerprint(&dir);
    if let Ok(guard) = cache().lock() {
        if let Some(hit) = guard.get(root) {
            if hit.fingerprint == fingerprint {
                return (hit.books.clone(), hit.files, hit.ignored_files);
            }
        }
    }
    let (books, files, ignored) = parse_books(&dir);
    if let Ok(mut guard) = cache().lock() {
        guard.insert(
            root.to_path_buf(),
            CachedBooks {
                fingerprint,
                books: books.clone(),
                files,
                ignored_files: ignored,
            },
        );
    }
    (books, files, ignored)
}

/// 统计实现（`now_unix` / `use_cache` 可注入，便于测试稳定）。
pub fn stats_with(
    root: &Path,
    window_days: u32,
    now_unix: i64,
    use_cache: bool,
) -> ParamUsageReport {
    let cutoff = if window_days > 0 {
        now_unix.saturating_sub(i64::from(window_days) * 86_400)
    } else {
        i64::MIN
    };
    let (books, files, ignored_files) = books_for(root, use_cache);
    let mut acc: BTreeMap<String, (ParamUsageEntry, HashSet<(u32, i64)>)> = BTreeMap::new();
    let mut total_entries = 0u64;

    for (file_idx, book) in books.iter().enumerate() {
        for entry in &book.entries {
            if entry.state != "saved" || entry.from_sync {
                continue;
            }
            if entry.ts_unix > 0 && entry.ts_unix < cutoff {
                continue;
            }
            if window_days > 0 && entry.ts_unix <= 0 {
                continue;
            }
            let batch_id = match entry.batch {
                Some(b) => i64::from(b),
                None => -entry.id.saturating_sub(1),
            };
            for item in &entry.items {
                if item.key.trim().is_empty() {
                    continue;
                }
                total_entries = total_entries.saturating_add(1);
                let slot = acc.entry(item.key.clone()).or_insert_with(|| {
                    (
                        ParamUsageEntry {
                            key: item.key.clone(),
                            label: item.label.clone(),
                            tab: item.tab.clone(),
                            section: item.section.clone(),
                            unit: item.unit.clone(),
                            batches: 0,
                            raw_changes: 0,
                            first_ts: 0,
                            last_ts: 0,
                            last_from: String::new(),
                            last_to: String::new(),
                        },
                        HashSet::new(),
                    )
                });
                let (stat, seen_batches) = slot;
                stat.raw_changes = stat.raw_changes.saturating_add(1);
                if seen_batches.insert((file_idx as u32, batch_id)) {
                    stat.batches = stat.batches.saturating_add(1);
                }
                let ts = entry.ts_unix.max(0);
                if stat.first_ts == 0 || (ts > 0 && ts < stat.first_ts) {
                    stat.first_ts = ts;
                }
                let is_newer = ts >= stat.last_ts;
                if is_newer {
                    stat.last_ts = ts;
                    stat.last_from = item.from.clone();
                    stat.last_to = item.to.clone();
                    if !item.label.is_empty() {
                        stat.label = item.label.clone();
                    }
                    if !item.tab.is_empty() {
                        stat.tab = item.tab.clone();
                    }
                    if !item.section.is_empty() {
                        stat.section = item.section.clone();
                    }
                    stat.unit = item.unit.clone();
                }
            }
        }
    }

    let mut params: Vec<ParamUsageEntry> = acc.into_values().map(|(entry, _)| entry).collect();
    params.sort_by(|a, b| {
        b.batches
            .cmp(&a.batches)
            .then_with(|| b.last_ts.cmp(&a.last_ts))
            .then_with(|| a.key.cmp(&b.key))
    });
    ParamUsageReport {
        window_days,
        generated_at: now_unix,
        files,
        ignored_files,
        total_entries,
        params,
    }
}

/// 以当前时间做本机统计（带上文件指纹缓存）。
pub fn stats(root: &Path, window_days: u32) -> ParamUsageReport {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    stats_with(root, window_days, now, true)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;
    use crate::runtime::history::{key_of, write, HistoryEntry, HistoryFile, HistoryItem};

    fn item(key: &str, from: &str, to: &str) -> HistoryItem {
        HistoryItem {
            key: key.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
            label: format!("label-{key}"),
            tab: "tab".to_owned(),
            section: "section".to_owned(),
            unit: None,
        }
    }

    fn entry(ts: i64, batch: Option<u32>, state: &str, items: Vec<HistoryItem>) -> HistoryEntry {
        HistoryEntry {
            id: ts,
            no: ts,
            action: "test".to_owned(),
            ts_unix: ts,
            state: state.to_owned(),
            batch,
            from_sync: false,
            items,
        }
    }

    #[test]
    fn deduplicates_slider_batches_and_skips_unsaved_and_sync() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let now = 1_800_000_000i64;
        let book = HistoryFile {
            batches: 2,
            entries: vec![
                entry(
                    now - 10,
                    Some(1),
                    "saved",
                    vec![item("a", "1", "2"), item("a", "2", "3")],
                ),
                entry(
                    now - 5,
                    Some(1),
                    "saved",
                    vec![item("a", "3", "4"), item("b", "1", "2")],
                ),
                entry(now - 4, Some(2), "saved", vec![item("a", "4", "5")]),
                entry(now - 3, Some(2), "undone", vec![item("c", "1", "2")]),
                HistoryEntry {
                    from_sync: true,
                    ..entry(now - 2, Some(2), "saved", vec![item("c", "2", "3")])
                },
            ],
            ..HistoryFile::default()
        };
        write(root, &key_of("local", "presets-local/a.toml"), &book).unwrap();

        let report = stats_with(root, 30, now, false);
        assert_eq!(report.files, 1);
        assert_eq!(report.ignored_files, 0);
        assert_eq!(report.total_entries, 5);
        assert_eq!(report.params.len(), 2);
        let a = report.params.iter().find(|p| p.key == "a").unwrap();
        assert_eq!(a.batches, 2, "同一保存批号的拖动只算一批");
        assert_eq!(a.raw_changes, 4);
        assert_eq!(a.last_to, "5");
        assert_eq!(a.last_from, "4");
        let b = report.params.iter().find(|p| p.key == "b").unwrap();
        assert_eq!(b.batches, 1);
        assert_eq!(b.raw_changes, 1);
    }

    #[test]
    fn merges_files_and_filters_window_and_corruption() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let now = 1_800_000_000i64;
        let day = 86_400i64;
        let old = HistoryFile {
            batches: 1,
            entries: vec![entry(
                now - 40 * day,
                Some(1),
                "saved",
                vec![item("old", "1", "2")],
            )],
            ..HistoryFile::default()
        };
        let recent = HistoryFile {
            batches: 1,
            entries: vec![entry(
                now - 2 * day,
                Some(1),
                "saved",
                vec![item("new", "1", "2")],
            )],
            ..HistoryFile::default()
        };
        write(root, &key_of("local", "presets-local/a.toml"), &old).unwrap();
        write(root, &key_of("local", "presets-local/b.toml"), &recent).unwrap();
        let bad_dir = history::history_dir(root);
        std::fs::write(bad_dir.join("bad.json"), b"{not json").unwrap();

        let all = stats_with(root, 0, now, false);
        assert_eq!(all.files, 2);
        assert_eq!(all.ignored_files, 1);
        assert_eq!(all.params.len(), 2);
        let w30 = stats_with(root, 30, now, false);
        assert_eq!(w30.params.len(), 1);
        assert_eq!(w30.params[0].key, "new");
        let w7 = stats_with(root, 7, now, false);
        assert_eq!(w7.params.len(), 1);
        assert_eq!(w7.params[0].key, "new");
    }

    #[test]
    fn missing_dir_is_empty_and_cache_sees_changes() {
        let d = tempfile::tempdir().unwrap();
        let now = 1_800_000_000i64;
        let empty = stats_with(d.path(), 0, now, true);
        assert_eq!(empty.files, 0);
        assert_eq!(empty.params.len(), 0);

        let book = HistoryFile {
            batches: 1,
            entries: vec![entry(now, Some(1), "saved", vec![item("a", "1", "2")])],
            ..HistoryFile::default()
        };
        write(d.path(), &key_of("local", "presets-local/a.toml"), &book).unwrap();
        invalidate_cache();
        let after = stats_with(d.path(), 0, now, true);
        assert_eq!(after.params.len(), 1);
        assert_eq!(after.params[0].key, "a");
    }
}
