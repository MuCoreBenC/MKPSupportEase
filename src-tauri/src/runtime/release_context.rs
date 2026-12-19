//! **发布上下文**（`ReleaseContext`）：一次下载 / 取回 / 替换实际依据的那一版云端信息。
//!
//! 文件尾 `[mkp_source]`、身份 `current_version`、下载事务与来源账全部从这一份上下文派生，
//! 不在各处各拼一份字段。缺必填项时由 [`ReleaseContext::missing_fields`] 明确列出来，
//! 写入路径据此拒绝落残缺来源记录。

use preset::model::{DownloadStamp, SourceRef};

use super::catalog::{AssetRelease, Catalog, CatalogFile};
use super::local::CatalogLine;
use super::provenance as source_record;
use super::source_identity::SourceIdentity;

/// 一次写入对应的完整来源上下文。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseContext {
    pub source: Option<SourceIdentity>,
    pub catalog_id: Option<String>,
    pub revision: String,
    pub published_at: Option<String>,
    pub generated_at: Option<String>,
    pub source_channel: Option<String>,
    pub dev_rev: Option<String>,
    pub asset_key: Option<String>,
    pub asset_kind: Option<String>,
    pub release_tag: Option<String>,
    pub release_version: Option<String>,
    pub content_digest: Option<String>,
    pub source_sha256: Option<String>,
    pub identity_kind: Option<String>,
    pub snapshot_sha: Option<String>,
    pub download: Option<DownloadStamp>,
}

impl ReleaseContext {
    /// 从目录、目录行、发布条目、文件与已取回的云端原文解析出唯一上下文。
    pub fn resolve(
        catalog: &Catalog,
        line: Option<&CatalogLine>,
        release: Option<&AssetRelease>,
        file: &CatalogFile,
        identity: Option<&SourceIdentity>,
        download: Option<DownloadStamp>,
        cloud_text: &str,
    ) -> Self {
        let dev_rev = line
            .filter(|l| l.is_development())
            .and_then(|l| l.dev_rev.clone());
        let snapshot_sha = dev_rev
            .as_deref()
            .and_then(|rev| rev.strip_prefix(super::asset_release::DEV_REV_PREFIX))
            .filter(|sha| super::asset_release::is_full_sha(sha))
            .map(str::to_owned);
        let identity_kind = if dev_rev.is_some() {
            Some("mkp-dev".to_owned())
        } else {
            release.map(|r| match super::asset_release::parse_identity(&r.tag) {
                Some(id) => id.kind().to_owned(),
                None => "mkp-formal".to_owned(),
            })
        };
        let asset_key = release
            .map(|r| r.asset_key.clone())
            .or_else(|| {
                if file.machine_id.is_empty() {
                    None
                } else if file.version_id.is_empty() {
                    Some(file.machine_id.clone())
                } else {
                    Some(format!("{}/{}", file.machine_id, file.version_id))
                }
            })
            .filter(|k| !k.is_empty());
        let source_sha256 = file
            .expected_sha()
            .map(str::to_owned)
            .or_else(|| Some(source_record::sha256_hex(cloud_text)));
        Self {
            source: identity.cloned(),
            catalog_id: line.map(|l| l.catalog_id.clone()),
            revision: catalog.revision.clone(),
            published_at: line.and_then(|l| l.published_at.clone()),
            generated_at: line.and_then(|l| l.generated_at.clone()),
            source_channel: line.and_then(|l| l.source_channel.clone()),
            dev_rev,
            asset_key,
            asset_kind: release.map(|_| "mkp".to_owned()),
            release_tag: release.map(|r| r.tag.clone()),
            release_version: release.map(|r| r.version.clone()),
            content_digest: release.map(|r| r.sha256.clone()),
            source_sha256,
            identity_kind,
            snapshot_sha,
            download,
        }
    }

    /// 必填项缺失清单（空 = 可以完整写入来源记录）。
    ///
    /// 正式 / 开发通道要求不同：正式必须有发布 Tag、版本与资产键；开发必须有完整快照身份。
    pub fn missing_fields(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.source.is_none() {
            missing.push("source");
        }
        if self.catalog_id.as_deref().map_or(true, str::is_empty) {
            missing.push("catalogId");
        }
        if self.revision.trim().is_empty() {
            missing.push("revision");
        }
        if self.published_at.as_deref().map_or(true, str::is_empty) {
            missing.push("publishedAt");
        }
        if self.asset_key.as_deref().map_or(true, str::is_empty) {
            missing.push("assetKey");
        }
        if self.source_sha256.as_deref().map_or(true, str::is_empty) {
            missing.push("sourceSha256");
        }
        let dev = self.dev_rev.is_some() || self.source_channel.as_deref() == Some("development");
        if dev {
            if self.dev_rev.as_deref().map_or(true, str::is_empty)
                || self.snapshot_sha.as_deref().map_or(true, str::is_empty)
            {
                missing.push("devIdentity");
            }
        } else {
            if self.release_tag.as_deref().map_or(true, str::is_empty) {
                missing.push("releaseTag");
            }
            if self.release_version.as_deref().map_or(true, str::is_empty) {
                missing.push("releaseVersion");
            }
            if self.content_digest.as_deref().map_or(true, str::is_empty) {
                missing.push("contentDigest");
            }
        }
        missing
    }

    pub fn is_complete(&self) -> bool {
        self.missing_fields().is_empty()
    }

    /// 文件头 `[mkp_source]` 尾块的 origin 与 version 两段。
    pub fn source_refs(&self) -> (SourceRef, SourceRef) {
        let sha = self
            .source_sha256
            .clone()
            .or_else(|| Some(source_record::sha256_hex("")));
        let version = SourceRef {
            file: None,
            platform: self.source.as_ref().map(|s| s.platform.clone()),
            repo: self.source.as_ref().map(|s| s.repo.clone()),
            branch: self.source.as_ref().map(|s| s.git_ref.clone()),
            at: self.published_at.clone(),
            generated_at: self.generated_at.clone(),
            sha256: sha,
            catalog: self.catalog_id.clone(),
            release_tag: self.release_tag.clone(),
            release_version: self.release_version.clone(),
            content_digest: self.content_digest.clone(),
            asset_kind: self.asset_kind.clone(),
            asset_key: self.asset_key.clone(),
            identity_kind: self.identity_kind.clone(),
            dev_rev: self.dev_rev.clone(),
            snapshot_sha: self.snapshot_sha.clone(),
            ..SourceRef::default()
        };
        let origin = SourceRef {
            kind: Some("download".to_owned()),
            ..version.clone()
        };
        (origin, version)
    }

    /// 生成云端原文 + 完整尾部来源记录。
    pub fn render(&self, cloud_text: &str, file_path: &str) -> String {
        let (mut origin, mut version) = self.source_refs();
        origin.file = Some(file_path.to_owned());
        version.file = Some(file_path.to_owned());
        source_record::copy_with_download(cloud_text, origin, version, self.download.clone())
    }

    /// 从完整身份 / 来源记录补全文件尾（普通更新 / 下载的元数据修复）。
    ///
    /// 只补空字段，不覆盖已有值；没有变化返回 `None`。
    pub fn repair_tail(&self, text: &str) -> Option<String> {
        let existing = source_record::parse(text)?;
        let (mut origin, mut version) = self.source_refs();
        let file = existing
            .latest_version()
            .and_then(|v| v.file.clone())
            .or_else(|| existing.origin.as_ref().and_then(|o| o.file.clone()));
        origin.file = file.clone();
        version.file = file;
        let mut filled = existing.clone();
        if let Some(v) = filled.history.last_mut() {
            fill_ref(v, &version);
        } else if let Some(o) = filled.origin.as_mut() {
            fill_ref(o, &origin);
        }
        if filled.download.is_none() {
            filled.download = self.download.clone();
        }
        if filled == existing {
            None
        } else {
            Some(preset::provenance::write(
                &source_record::strip_for_compare(text),
                &filled,
            ))
        }
    }
}

fn fill_ref(target: &mut SourceRef, next: &SourceRef) {
    let set = |slot: &mut Option<String>, val: &Option<String>| {
        if slot.as_deref().map_or(true, str::is_empty) {
            *slot = val.clone();
        }
    };
    set(&mut target.file, &next.file);
    set(&mut target.platform, &next.platform);
    set(&mut target.repo, &next.repo);
    set(&mut target.branch, &next.branch);
    set(&mut target.at, &next.at);
    set(&mut target.generated_at, &next.generated_at);
    set(&mut target.sha256, &next.sha256);
    set(&mut target.catalog, &next.catalog);
    set(&mut target.release_tag, &next.release_tag);
    set(&mut target.release_version, &next.release_version);
    set(&mut target.content_digest, &next.content_digest);
    set(&mut target.asset_kind, &next.asset_kind);
    set(&mut target.asset_key, &next.asset_key);
    set(&mut target.identity_kind, &next.identity_kind);
    set(&mut target.dev_rev, &next.dev_rev);
    set(&mut target.snapshot_sha, &next.snapshot_sha);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::catalog::Catalog;

    fn catalog() -> Catalog {
        Catalog::parse(
            br#"{
              "catalogSchema":1,
              "revision":"r1",
              "catalogId":"support-ease",
              "publishedAt":"2026-12-18T00:00:00Z",
              "files":[{"kind":"mkp_preset","fileName":"A1-standard.toml","path":"delivery/mkp/presets/A1-standard.toml","machineId":"A1","versionId":"standard","sha256":"abc"}],
              "assetReleases":[{"assetKind":"mkp","assetKey":"A1/standard","tag":"preset-v0.0.20.8","commitSha":"c","version":"0.0.20.8","sha256":"abc","publishedAt":"2026-12-18T00:00:00Z"}]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn complete_context_renders_every_source_field() {
        let cat = catalog();
        let file = &cat.files[0];
        let line = CatalogLine::of(&cat).unwrap();
        let release = &cat.asset_releases[0];
        let source = SourceIdentity {
            platform: "github".to_owned(),
            repo: "o/r".to_owned(),
            git_ref: "main".to_owned(),
        };
        let ctx = ReleaseContext::resolve(
            &cat,
            Some(&line),
            Some(release),
            file,
            Some(&source),
            None,
            "body",
        );
        assert_eq!(ctx.missing_fields(), Vec::<&str>::new());
        let rendered = ctx.render("body", &file.path);
        let tail = crate::runtime::provenance::parse(&rendered).unwrap();
        let version = tail.latest_version().unwrap();
        assert_eq!(version.asset_key.as_deref(), Some("A1/standard"));
        assert_eq!(version.release_tag.as_deref(), Some("preset-v0.0.20.8"));
        assert_eq!(version.release_version.as_deref(), Some("0.0.20.8"));
        assert_eq!(version.catalog.as_deref(), Some("support-ease"));
    }

    #[test]
    fn missing_release_is_reported_not_silently_written() {
        let cat = catalog();
        let file = &cat.files[0];
        let line = CatalogLine::of(&cat).unwrap();
        let ctx = ReleaseContext::resolve(
            &cat,
            Some(&line),
            None,
            file,
            Some(&SourceIdentity {
                platform: "github".to_owned(),
                repo: "o/r".to_owned(),
                git_ref: "main".to_owned(),
            }),
            None,
            "body",
        );
        let missing = ctx.missing_fields();
        assert!(missing.contains(&"releaseTag"), "{missing:?}");
        assert!(missing.contains(&"releaseVersion"), "{missing:?}");
    }
}
