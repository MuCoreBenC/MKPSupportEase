//! 旧来源记录 → 下载流水的**一次性**回填。
//!
//! 老文件只有文件尾的 `[mkp_source]`（没有 `download` 那一块），旧运行索引还可能
//! 被同版重下覆盖过。这里**不伪造"最初下载时间 / 当时客户端"**：
//!
//! - 从履历末条拿得到的，如实写成 `Derived` 条目（版本 / 发布 Tag / 摘要）；
//! - 拿不到的时间与客户端身份留 `null`，界面按「构建类型未知」显示；
//! - `Derived` 的 `at` 只是排查用，**不进「下载时间」那一格**（见 `situation`）。
//!
//! 幂等：条目 id 由（路径 + 摘要）派生，重跑不会重复；完成标记只在整趟走完才写，
//! 中途失败就保留原状、下次继续。

use std::path::Path;

use crate::error::AppError;
use crate::runtime::download_records::{self, DownloadRecord, RecordKind};

/// 完成标记（相对内部根）
const MARKER: &str = "run/records-v1.json";

/// 跑一次回填。返回 `true` = 这一趟真做了事；`false` = 早就做完了。
pub fn run(internal_root: &Path, user_root: &Path) -> Result<bool, AppError> {
    let marker = crate::fsx::paths::resolve_in(internal_root, MARKER)?;
    if marker.is_file() {
        return Ok(false);
    }

    let mut written = 0usize;
    for f in crate::runtime::local::local_files(user_root) {
        let Some(source) = f.source.as_ref() else {
            /* 连来源记录都没有：不写流水（写了就是编），留给界面说「记录缺失」 */
            continue;
        };

        /* 新下载已经由事务写过：文件尾指着的流水在，就跳过 */
        if let Some(id) = source
            .download
            .as_ref()
            .and_then(|d| d.record_id.as_deref())
        {
            if download_records::by_id(internal_root, id)?.is_some() {
                continue;
            }
        }

        let Some(version) = source.latest_version() else {
            continue;
        };
        let sha = version.sha256.clone().unwrap_or_default();
        /* 同一份输入永远得到同一个 id：删标记重跑也不会多出一条 */
        let at = f.modified_unix.unwrap_or(0);
        let id = download_records::derived_id(RecordKind::Derived, &f.path, &sha, at);
        if download_records::by_id(internal_root, &id)?.is_some() {
            continue;
        }

        let source_ref = match (&version.platform, &version.repo, &version.branch) {
            (Some(p), Some(r), Some(b)) => Some(format!("{p}#{r}@{b}")),
            _ => None,
        };
        let record = DownloadRecord {
            id,
            kind: RecordKind::Derived,
            /* 只给排查用；`situation` 不会拿它当下载时间 */
            at,
            path: f.path.clone(),
            cloud_file: version
                .file
                .as_deref()
                .and_then(|p| p.rsplit('/').next())
                .map(str::to_owned),
            preset_id: None,
            preset_version: version.release_version.clone(),
            release_tag: version.release_tag.clone(),
            catalog_id: version.catalog.clone(),
            revision: None,
            published_at: version.at.clone(),
            source_channel: None,
            source_ref,
            content_sha256: sha,
            /* 当时是哪个客户端 / 哪种构建：旧记录里没有，不许拿当前反推 */
            client_version: None,
            client_build_kind: None,
            build_fingerprint: None,
            compatibility: None,
            via: "migrated".to_owned(),
            derived_from: None,
        };
        download_records::append(internal_root, &record)?;
        written += 1;
    }

    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let body = serde_json::json!({ "at": at, "written": written });
    crate::fsx::atomic::atomic_write(&marker, &serde_json::to_vec_pretty(&body)?)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_preset(root: &Path, name: &str, text: &str) {
        let rel = format!("presets-local/{name}");
        let abs = crate::fsx::paths::resolve_in(root, &rel).unwrap();
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        crate::fsx::atomic::atomic_write(&abs, text.as_bytes()).unwrap();
    }

    fn old_preset(version: Option<&str>, sha: Option<&str>) -> String {
        let mut s = String::from("# machine: A1\n\n[params]\nx = 1\n\n[mkp_source]\nschema = 1\n");
        s.push_str("\n[[mkp_source.history]]\n");
        if let Some(v) = version {
            s.push_str(&format!("release_version = \"{v}\"\n"));
        }
        if let Some(sh) = sha {
            s.push_str(&format!("sha256 = \"{sh}\"\n"));
        }
        s
    }

    #[test]
    fn legacy_files_become_derived_records_without_inventing_client() {
        let d = tempfile::tempdir().unwrap();
        let (root, user) = (d.path(), d.path());
        write_preset(
            user,
            "old.toml",
            &old_preset(Some("0.0.19.4"), Some(&"a".repeat(64))),
        );

        assert!(run(root, user).unwrap());
        let all = download_records::load(root).unwrap();
        assert_eq!(all.len(), 1);
        let rec = &all[0];
        assert_eq!(rec.kind, RecordKind::Derived);
        assert_eq!(rec.preset_version.as_deref(), Some("0.0.19.4"));
        assert!(rec.client_version.is_none(), "不许拿当前客户端反推");
        assert!(rec.client_build_kind.is_none());

        /* 再跑一次：标记在 ⇒ 不重复写；删标记重跑也不重复（id 稳定） */
        assert!(!run(root, user).unwrap());
        std::fs::remove_file(crate::fsx::paths::resolve_in(root, MARKER).unwrap()).unwrap();
        run(root, user).unwrap();
        assert_eq!(download_records::load(root).unwrap().len(), 1);
    }

    #[test]
    fn file_without_provenance_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let (root, user) = (d.path(), d.path());
        write_preset(user, "bare.toml", "# machine: A1\n\n[params]\nx = 1\n");
        assert!(run(root, user).unwrap());
        assert!(download_records::load(root).unwrap().is_empty());
        /* 标记照写：这类文件没有可回填的东西，不该每次启动都重扫 */
        assert!(crate::fsx::paths::resolve_in(root, MARKER)
            .unwrap()
            .is_file());
    }

    #[test]
    fn new_download_is_not_duplicated() {
        let d = tempfile::tempdir().unwrap();
        let (root, user) = (d.path(), d.path());
        let rec = DownloadRecord {
            id: "rec-new".to_owned(),
            kind: RecordKind::Transaction,
            at: 9,
            path: "presets-local/new.toml".to_owned(),
            cloud_file: Some("new.toml".to_owned()),
            preset_id: Some("A1/STANDARD".to_owned()),
            preset_version: Some("0.0.20.8".to_owned()),
            release_tag: None,
            catalog_id: None,
            revision: None,
            published_at: None,
            source_channel: None,
            source_ref: None,
            content_sha256: "b".repeat(64),
            client_version: Some("0.0.20-preview.8".to_owned()),
            client_build_kind: Some("dev".to_owned()),
            build_fingerprint: None,
            compatibility: None,
            via: "preset".to_owned(),
            derived_from: None,
        };
        download_records::append(root, &rec).unwrap();
        let text = String::from(
            "# machine: A1\n\n[params]\nx = 1\n\n[mkp_source]\nschema = 1\n\n[mkp_source.download]\nrecord_id = \"rec-new\"\nclient_version = \"0.0.20-preview.8\"\nclient_build = \"dev\"\nat = 9\n"
        );
        write_preset(user, "new.toml", &text);

        run(root, user).unwrap();
        let all = download_records::load(root).unwrap();
        assert_eq!(all.len(), 1, "已有事务条目就不再回填");
        assert_eq!(all[0].kind, RecordKind::Transaction);
    }
}
