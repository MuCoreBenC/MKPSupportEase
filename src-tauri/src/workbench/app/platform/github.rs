//! **GitHub** 平台实现 —— PR / CI 回读，走 REST API（`ureq`，SupportEase 自持 Token）。
//!
//! # 认证
//!
//! Token 从本机凭据文件来（[`super::super::credentials`]），构造本结构时注入。
//! Header 用 `Authorization: Bearer <token>`（GitHub 推荐）+ `Accept: application/vnd.github+json`。
//!
//! # 网络
//!
//! 这是被批准的网络出口之一（见 [`super`] 模块文档）。所有 HTTP 都走 `ureq`，
//! 与 `runtime/net.rs` 同一套库（依赖已在，不新增 HTTP crate）。
//!
//! # 状态映射
//!
//! - PR state：`open`/`closed`/`merged`（`merged` 要看 `merged` 字段，`state` 只有 open/closed）
//!   → [`collapse_state`]
//! - CI：先取 `GET /repos/{o}/{r}/commits/{sha}/status`（综合 status），
//!   fallback 到 check-runs 时先压成 `pending`/`success`/`failure`/`none` → [`collapse_checks`]

use serde_json::Value;

use crate::error::AppError;

use super::{
    collapse_checks, collapse_state, AssetUpload, ChecksSummary, Hosting, MergeMethod, ReleaseSpec,
    ReleaseSummary, ReleaseUpdate, ReleaseView, RemoteAsset, RemoteRelease, RemoteReview, ReviewId,
    ReviewSpec, UploadedAsset,
};

/// GitHub API 基址（可用环境变量覆盖给企业版 / 测试假服务器）。
fn api_base() -> String {
    std::env::var("MKPSE_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".to_owned())
}

/// **上传**基址（GitHub 的二进制上传走另一个主机：`uploads.github.com`）。
///
/// 与 [`api_base`] 分开，环境变量也分开覆盖 —— 自建 / 假服务器时两个主机不一定同源，
/// 合成一个会让人没法单独指另一个。
fn uploads_base() -> String {
    std::env::var("MKPSE_GITHUB_UPLOADS")
        .unwrap_or_else(|_| "https://uploads.github.com".to_owned())
}

/// 一个绑定了 Token 的 GitHub 客户端。
pub struct GitHub {
    token: String,
}

impl GitHub {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
        }
    }

    /// 认证自检：`GET /user` 拿登录名。设置页"验证凭据"用它。
    pub fn authenticate(&self) -> Result<String, AppError> {
        let v = self.get("/user")?;
        v.get("login")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                AppError::internal("GitHub /user 返回里没有 login").with_detail(v.to_string())
            })
    }

    /// GET 一个 API 路径，解析成 JSON。
    fn get(&self, path: &str) -> Result<Value, AppError> {
        let url = format!("{}{}", api_base(), path);
        // ★ 走带超时的 Agent（[`super::agent`]）—— 裸 `ureq::get` 没有超时，
        //   网络不给答案就会一直挂着（发布事务"没有尽头"的第二种死法）。
        let resp = super::agent()
            .get(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .call()
            .map_err(transport)?;
        read_json(resp)
    }

    /// POST 一个 API 路径（带 JSON body）。
    fn post(&self, path: &str, body: Value) -> Result<Value, AppError> {
        let url = format!("{}{}", api_base(), path);
        let resp = super::agent()
            .post(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(transport)?;
        read_json(resp)
    }

    /// PUT 一个 API 路径（带 JSON body）—— 合并 PR 用它。
    fn put(&self, path: &str, body: Value) -> Result<Value, AppError> {
        let url = format!("{}{}", api_base(), path);
        let resp = super::agent()
            .put(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(transport)?;
        read_json(resp)
    }

    /// PATCH 一个 API 路径 —— 发布草稿 / 换 tag 用它。
    fn patch(&self, path: &str, body: Value) -> Result<Value, AppError> {
        let url = format!("{}{}", api_base(), path);
        let resp = super::agent()
            .patch(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(transport)?;
        read_json(resp)
    }

    /// DELETE 一个 API 路径。成功以状态码为准，不读 body。
    fn delete(&self, path: &str) -> Result<(), AppError> {
        let url = format!("{}{}", api_base(), path);
        super::agent()
            .delete(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .call()
            .map_err(transport)?;
        Ok(())
    }
}

/// 读一个 `ureq` 响应体并解析成 JSON（与 `runtime/net.rs` 同一条 `into_reader` 取法）。
fn read_json(resp: ureq::http::Response<ureq::Body>) -> Result<Value, AppError> {
    let mut reader = resp.into_body().into_reader();
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut body)
        .map_err(|e| AppError::io("读 GitHub 响应失败").with_detail(e.to_string()))?;
    serde_json::from_slice(&body)
        .map_err(|e| AppError::corrupted("GitHub 响应不是合法 JSON").with_detail(e.to_string()))
}

impl Hosting for GitHub {
    fn kind(&self) -> &'static str {
        "github"
    }

    fn create_review(&self, spec: &ReviewSpec) -> Result<RemoteReview, AppError> {
        let body = serde_json::json!({
            "title": spec.title,
            "head": spec.head,
            "base": spec.base,
            "body": spec.body,
        });
        let path = format!("/repos/{}/{}/pulls", spec.owner, spec.repo);
        let v = self.post(&path, body)?;
        review_from_json(&v)
    }

    fn commit_checks(&self, owner: &str, repo: &str, sha: &str) -> Result<ChecksSummary, AppError> {
        self.checks_for_sha(owner, repo, sha)
    }

    fn get_review(&self, id: &ReviewId) -> Result<RemoteReview, AppError> {
        let mut review = review_from_json(&self.get(&format!(
            "/repos/{}/{}/pulls/{}",
            id.owner, id.repo, id.number
        ))?)?;
        // 检查状态单独一个端点：拿 head sha 的综合 status
        if let Some(sha) = self.pr_head_sha(id)? {
            review.checks = self.checks_for_sha(&id.owner, &id.repo, &sha)?;
        }
        Ok(review)
    }

    fn merge_review(&self, id: &ReviewId, method: MergeMethod) -> Result<RemoteReview, AppError> {
        // `PUT /repos/{o}/{r}/pulls/{n}/merge`，body `{"merge_method":"squash"}`。
        // 平台拒合（不可合并 / 有保护规则 / head 变了）会落成 4xx → `transport` 如实报错。
        let body = serde_json::json!({ "merge_method": method.wire_name() });
        self.put(&super::merge_path(&id.owner, &id.repo, id.number), body)?;
        // 合完**回读**一份：调用方拿到的是"合并之后的真状态"，不是我们自己拼的
        self.get_review(id)
    }

    fn find_open_review(
        &self,
        owner: &str,
        repo: &str,
        head: &str,
        base: &str,
    ) -> Result<Option<RemoteReview>, AppError> {
        // `GET /repos/{o}/{r}/pulls?state=open&head={o}:{branch}&base={base}` → 数组
        let path = format!(
            "/repos/{owner}/{repo}{}",
            super::open_reviews_query(owner, head, base)
        );
        let list = self.get(&path)?;
        let Some(first) = list.as_array().and_then(|a| a.first()) else {
            return Ok(None);
        };
        let mut review = review_from_json(first)?;
        // 顺手把 CI 档位也带上（回执 / 历史要显示它）—— 与 get_review 同一取法
        if let Some(sha) = first
            .get("head")
            .and_then(|h| h.get("sha"))
            .and_then(Value::as_str)
        {
            review.checks = self.checks_for_sha(owner, repo, sha)?;
        }
        Ok(Some(review))
    }

    fn create_release(&self, spec: &ReleaseSpec) -> Result<RemoteRelease, AppError> {
        // `POST /repos/{o}/{r}/releases`。草稿由 spec 决定：暂存那一段 `draft: true`
        // （GitHub 到发布那一刻才真正创建 tag），正式封版那一段 `draft: false`。
        let mut body = serde_json::json!({
            "tag_name": spec.tag_name,
            "name": spec.name,
            "body": spec.body,
            "draft": spec.draft,
            // 预览版标 prerelease（2026-11-05）—— GitHub 这条发布面在断代后只作历史，
            // 但同一套 spec 喂进来时语义必须一致。
            "prerelease": spec.prerelease,
        });
        if let Some(c) = &spec.target_commitish {
            body["target_commitish"] = Value::String(c.clone());
        }
        match self.post(
            &format!("/repos/{}/{}/releases", spec.owner, spec.repo),
            body,
        ) {
            Ok(v) => release_from_json(&v),
            /* **幂等回读**（与 Gitee 同一写法）：镜像可能重跑（上一趟死在传附件），
            按 tag 找回那一份接着传，别让"已存在"挡住发版。 */
            Err(e) => match self.get(&format!(
                "/repos/{}/{}/releases/tags/{}",
                spec.owner, spec.repo, spec.tag_name
            )) {
                Ok(v) => release_from_json(&v),
                Err(_) => Err(e),
            },
        }
    }

    /// 这个 tag 的 Release 上挂了哪些附件（`assets[].name`）。
    ///
    /// ★ 与 Gitee 同一语义：**没有那个 Release = 一个答案**（空表），不是故障 ——
    ///   同一版本要发第二个平台时靠它回答"本平台发过没有"。
    fn release_assets(&self, owner: &str, repo: &str, tag: &str) -> Result<Vec<String>, AppError> {
        match self.get(&format!("/repos/{owner}/{repo}/releases/tags/{tag}")) {
            Ok(v) => Ok(v
                .get("assets")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|a| a.get("name").and_then(Value::as_str))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()),
            Err(e) if e.code == crate::error::ErrorCode::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn list_releases(&self, owner: &str, repo: &str) -> Result<Vec<ReleaseSummary>, AppError> {
        let v = self.get(&format!("/repos/{owner}/{repo}/releases?per_page=100"))?;
        Ok(v.as_array()
            .map(|list| list.iter().map(summary_of).collect())
            .unwrap_or_default())
    }

    /* ---------- 发布内核 2.0 ---------- */

    /// 下载一份资产（草稿的附件也要带认证头）。302 到对象存储时**不外发令牌**。
    fn download_asset(
        &self,
        _owner: &str,
        _repo: &str,
        url: &str,
        dest: &std::path::Path,
    ) -> Result<u64, AppError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(super::UPLOAD_TIMEOUT))
            .timeout_connect(Some(super::API_CONNECT_TIMEOUT))
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::SameHost)
            .build()
            .into();
        let resp = agent
            .get(url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/octet-stream")
            .header("User-Agent", "SupportEase")
            .call()
            .map_err(transport)?;
        let mut reader = resp.into_body().into_reader();
        let mut written: u64 = 0;
        crate::fsx::atomic::atomic_write_stream(dest, |file| {
            written = std::io::copy(&mut reader, file)
                .map_err(|e| AppError::io("下载资产失败").with_detail(e.to_string()))?;
            Ok(())
        })?;
        Ok(written)
    }

    fn find_release(
        &self,
        owner: &str,
        repo: &str,
        tag: &str,
    ) -> Result<Option<ReleaseView>, AppError> {
        match self.release_json(owner, repo, tag)? {
            Some(v) => Ok(Some(view_of(&v)?)),
            None => Ok(None),
        }
    }

    /// GitHub 的 Release 响应**自带** `assets[].size` / `digest` / `id` —— 一次读齐。
    fn assets(&self, owner: &str, repo: &str, tag: &str) -> Result<Vec<RemoteAsset>, AppError> {
        let Some(v) = self.release_json(owner, repo, tag)? else {
            return Ok(Vec::new());
        };
        Ok(v.get("assets")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|a| {
                        Some(RemoteAsset {
                            name: a.get("name").and_then(Value::as_str)?.to_owned(),
                            size: a.get("size").and_then(Value::as_u64),
                            // `digest` 形如 `sha256:abc…`；只取十六进制那一段
                            sha256: a
                                .get("digest")
                                .and_then(Value::as_str)
                                .and_then(|d| d.strip_prefix("sha256:"))
                                .map(|s| s.to_ascii_lowercase()),
                            id: a.get("id").and_then(Value::as_u64),
                            url: a
                                .get("browser_download_url")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn update_release(&self, up: &ReleaseUpdate) -> Result<RemoteRelease, AppError> {
        let mut body = serde_json::Map::new();
        if let Some(t) = &up.tag_name {
            body.insert("tag_name".to_owned(), Value::String(t.clone()));
        }
        if let Some(n) = &up.name {
            body.insert("name".to_owned(), Value::String(n.clone()));
        }
        if let Some(b) = &up.body {
            body.insert("body".to_owned(), Value::String(b.clone()));
        }
        if let Some(p) = up.prerelease {
            body.insert("prerelease".to_owned(), Value::Bool(p));
        }
        if let Some(d) = up.draft {
            body.insert("draft".to_owned(), Value::Bool(d));
        }
        let v = self.patch(
            &format!("/repos/{}/{}/releases/{}", up.owner, up.repo, up.release_id),
            Value::Object(body),
        )?;
        release_from_json(&v)
    }

    fn delete_release(&self, owner: &str, repo: &str, release_id: u64) -> Result<(), AppError> {
        self.delete(&format!("/repos/{owner}/{repo}/releases/{release_id}"))
    }

    fn delete_asset(
        &self,
        owner: &str,
        repo: &str,
        _release_id: u64,
        asset_id: u64,
    ) -> Result<(), AppError> {
        self.delete(&format!("/repos/{owner}/{repo}/releases/assets/{asset_id}"))
    }

    fn upload_asset(&self, up: &AssetUpload) -> Result<UploadedAsset, AppError> {
        /* 同名先清（等价 `gh release upload --clobber`）：重编同一版时 GitHub 会拒同名，
        而"跳过"会留下旧字节 —— 清单里的 SHA 与远端就对不上。 */
        self.clear_same_name(up)?;
        // `POST https://uploads.github.com/repos/{o}/{r}/releases/{id}/assets?name=<name>`
        // —— 文件名在**查询串**里，body 是裸字节。与 JSON 出口不是一回事：
        // 这里不 `send(json)`，也不 `read_json`（响应仍是 JSON，但要单独读）。
        let size = std::fs::metadata(&up.path)
            .map_err(|e| {
                AppError::io("读不到要上传的安装包")
                    .with_detail(format!("{}：{e}", up.path.display()))
            })?
            .len();
        // ★ 流式：把文件句柄交给 ureq，不整个读进内存（dmg 几十 MB）
        let file = std::fs::File::open(&up.path).map_err(|e| {
            AppError::io("打不开要上传的安装包").with_detail(format!("{}：{e}", up.path.display()))
        })?;
        let name = url_encode(&up.name);
        let url = format!(
            "{}/repos/{}/{}/releases/{}/assets?name={name}",
            uploads_base(),
            up.owner,
            up.repo,
            up.release_id
        );
        let resp = super::upload_agent()
            .post(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .header("Content-Type", &up.content_type)
            // ★ 显式给长度：chunked 编码在 Release asset 这个端点上会被拒
            .header("Content-Length", &size.to_string())
            // ★ 直接把文件句柄交给 ureq（`AsSendBody for File`）—— 流式，不整个读进内存。
            //   长度上面显式给了，所以不会退化成 chunked（那个端点不收 chunked）。
            .send(file)
            .map_err(transport)?;
        let v = read_json(resp)?;
        Ok(UploadedAsset {
            name: v
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&up.name)
                .to_owned(),
            size,
            url: v
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        })
    }
}

/// URL 查询串里的最小转义（文件名里有空格 / 加号会直接把请求打歪）。
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Release JSON → [`ReleaseView`]（含 draft 与标题）。
fn view_of(v: &Value) -> Result<ReleaseView, AppError> {
    let r = release_from_json(v)?;
    Ok(ReleaseView {
        platform: r.platform,
        id: r.id,
        tag_name: r.tag_name,
        name: v
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        draft: v.get("draft").and_then(Value::as_bool).unwrap_or(false),
        prerelease: v
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        url: r.url,
    })
}

/// Release JSON → [`RemoteRelease`]。
fn release_from_json(v: &Value) -> Result<RemoteRelease, AppError> {
    let id = v.get("id").and_then(Value::as_u64).ok_or_else(|| {
        AppError::corrupted("GitHub Release 响应里没有 id").with_detail(v.to_string())
    })?;
    Ok(RemoteRelease {
        platform: "github".to_owned(),
        id,
        tag_name: v
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        url: v
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

impl GitHub {
    /* ---------- 发布内核 2.0 ---------- */

    /// 按 tag 找 Release —— **草稿也要找得到**。
    ///
    /// GitHub 的 `/releases/tags/<tag>` **不返回草稿**（草稿还没有 tag），而我们的暂存面
    /// 正是草稿：只查那个端点会把"已经上传好了"看成"还没上传"（2026-11-22 真机）。
    /// 404 时把 Release 列表拉一遍（认证请求里草稿也会出现），按 `tag_name` 认它。
    fn release_json(&self, owner: &str, repo: &str, tag: &str) -> Result<Option<Value>, AppError> {
        match self.get(&format!("/repos/{owner}/{repo}/releases/tags/{tag}")) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code == crate::error::ErrorCode::NotFound => {
                let list = self.get(&format!("/repos/{owner}/{repo}/releases?per_page=100"))?;
                Ok(list.as_array().and_then(|all| {
                    all.iter()
                        .find(|r| r.get("tag_name").and_then(Value::as_str) == Some(tag))
                        .cloned()
                }))
            }
            Err(e) => Err(e),
        }
    }

    /// 把这个 Release 上**同名的**旧资产删掉（没有就是 no-op）。
    ///
    /// 这是"同一份字节再传一次"能成立的前提：GitHub 不收同名附件，而跳过会留下旧文件。
    fn clear_same_name(&self, up: &AssetUpload) -> Result<(), AppError> {
        let v = self.get(&format!(
            "/repos/{}/{}/releases/{}/assets",
            up.owner, up.repo, up.release_id
        ))?;
        let Some(id) = v
            .as_array()
            .and_then(|list| {
                list.iter()
                    .find(|a| a.get("name").and_then(Value::as_str) == Some(up.name.as_str()))
            })
            .and_then(|a| a.get("id").and_then(Value::as_u64))
        else {
            return Ok(());
        };
        let url = format!(
            "{}/repos/{}/{}/releases/assets/{id}",
            api_base(),
            up.owner,
            up.repo
        );
        // 成功是 204（没有 body），所以这里只 `.call()`，不 `read_json`。
        super::agent()
            .delete(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "SupportEase")
            .call()
            .map_err(transport)?;
        Ok(())
    }

    /// 取 PR 的 head sha（`GET /pulls/{n}` 的 head.sha）。
    fn pr_head_sha(&self, id: &ReviewId) -> Result<Option<String>, AppError> {
        let v = self.get(&format!(
            "/repos/{}/{}/pulls/{}",
            id.owner, id.repo, id.number
        ))?;
        Ok(v.get("head")
            .and_then(|h| h.get("sha"))
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    /// 一个 sha 的 CI 汇总（`GET /commits/{sha}/status` 的 `state` 字段）。
    /// 这一笔提交的 CI 结论。
    ///
    /// **先看 check-runs，再看 commit status**：GitHub Actions 的检查落在
    /// `/commits/{sha}/check-runs`（check-run），不落在 `/commits/{sha}/status`
    /// （那是旧的 commit status）。只读后者会把"三个 job 都绿了"判成 None，
    /// 等 CI 那一步就永远等下去（2026-11-23 真机：清单 PR 全绿，内核还在"等 CI"）。
    fn checks_for_sha(
        &self,
        owner: &str,
        repo: &str,
        sha: &str,
    ) -> Result<ChecksSummary, AppError> {
        let runs = self.get(&format!(
            "/repos/{owner}/{repo}/commits/{sha}/check-runs?per_page=100"
        ))?;
        let list = runs
            .get("check_runs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !list.is_empty() {
            let pairs: Vec<(String, String)> = list
                .iter()
                .map(|r| {
                    (
                        r.get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        r.get("conclusion")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    )
                })
                .collect();
            return Ok(super::collapse_check_runs(&pairs));
        }
        /* 没有 check-run 时退回旧的 commit status（有的仓库只用 status） */
        let v = self.get(&format!("/repos/{owner}/{repo}/commits/{sha}/status"))?;
        let total = v.get("total_count").and_then(Value::as_u64).unwrap_or(0);
        if total == 0 {
            return Ok(ChecksSummary::None);
        }
        let raw = v.get("state").and_then(Value::as_str).unwrap_or("");
        Ok(collapse_checks(raw))
    }
}

/// PR JSON → [`RemoteReview`]。`merged` 要从 `merged` 布尔字段看（`state` 只有 open/closed）。
fn review_from_json(v: &Value) -> Result<RemoteReview, AppError> {
    let number = v.get("number").and_then(Value::as_u64).ok_or_else(|| {
        AppError::corrupted("GitHub PR 响应里没有 number").with_detail(v.to_string())
    })?;
    let url = v
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let head = v
        .get("head")
        .and_then(|h| h.get("ref"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let base = v
        .get("base")
        .and_then(|b| b.get("ref"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let merged = v.get("merged").and_then(Value::as_bool).unwrap_or(false);
    let raw_state = v.get("state").and_then(Value::as_str).unwrap_or("");
    let state = if merged {
        super::ReviewState::Merged
    } else {
        collapse_state(raw_state)
    };
    Ok(RemoteReview {
        platform: "github".to_owned(),
        number,
        url,
        state,
        // 检查状态由调用方另取（create 时不查，get 时补）
        checks: ChecksSummary::Unknown,
        title,
        head,
        base,
    })
}

/// `ureq` 的错误 → `AppError`。**分类**：4xx 是"你给的东西不对"（不重试），
/// 5xx / 网络是运输类（调用方可以重试）—— 与 `runtime/net.rs` 同一取向。
fn transport(e: ureq::Error) -> AppError {
    match e {
        ureq::Error::StatusCode(code) => {
            if code == 404 {
                // ★ 404 单独成一档（2026-10-07）：它常常**是一个答案** —— "这个 tag 上没有
                //   Release"就是 404。按 IO 报的话 [`Hosting::release_assets`] 分不出来。
                AppError::not_found("GitHub 上没有这一份（HTTP 404）")
            } else if (400..500).contains(&code) {
                AppError::io(format!("GitHub 请求被拒（HTTP {code}）"))
            } else {
                AppError::io(format!("GitHub 服务端错误（HTTP {code}）"))
            }
        }
        other => AppError::io("连不上 GitHub").with_detail(other.to_string()),
    }
}

/// 一条 Release 摘要。GitHub 的 `assets[].size` 是有值的（Gitee 那边没有）。
fn summary_of(v: &Value) -> ReleaseSummary {
    let assets = v
        .get("assets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    ReleaseSummary {
        tag: v
            .get("tag_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        name: v
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        prerelease: v
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        assets: assets.len(),
        bytes: Some(
            assets
                .iter()
                .filter_map(|a| a.get("size").and_then(Value::as_u64))
                .sum(),
        ),
        at: v
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        url: v
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PR JSON（已合并）→ `RemoteReview`：**merged 看布尔字段，不看 state**。
    #[test]
    fn a_merged_pr_maps_to_the_merged_state() {
        let v = serde_json::json!({
            "number": 12,
            "html_url": "https://github.com/o/r/pull/12",
            "title": "发布 0.0.2",
            "state": "closed",
            "merged": true,
            "head": { "ref": "publish/0.0.2", "sha": "abc" },
            "base": { "ref": "main" }
        });
        let r = review_from_json(&v).unwrap();
        assert_eq!(r.number, 12);
        assert_eq!(r.state, super::super::ReviewState::Merged);
        assert_eq!(r.head, "publish/0.0.2");
        assert_eq!(r.base, "main");
        assert_eq!(r.platform, "github");
    }

    /// 开着的 PR → Open。
    #[test]
    fn an_open_pr_maps_to_open() {
        let v = serde_json::json!({
            "number": 1, "html_url": "", "title": "t", "state": "open", "merged": false,
            "head": { "ref": "h" }, "base": { "ref": "main" }
        });
        assert_eq!(
            review_from_json(&v).unwrap().state,
            super::super::ReviewState::Open
        );
    }

    /// 缺 number = 坏响应（不猜）。
    #[test]
    fn a_response_without_a_number_is_corrupted() {
        let v = serde_json::json!({ "html_url": "x" });
        assert_eq!(
            review_from_json(&v).unwrap_err().code,
            crate::error::ErrorCode::Corrupted
        );
    }
}
