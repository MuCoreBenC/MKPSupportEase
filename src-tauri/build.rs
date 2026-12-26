/*
 * 构建脚本 —— **把两个云端源（Bootstrap）地址注入二进制**。
 *
 * # 值的来源与优先级（2026-10-02 第十七刀）
 *
 *   ① 环境变量 `MKPSE_PRESET_SOURCE` / `MKPSE_PRESET_SOURCE_GITEE`：构建方显式覆盖
 *      （CI 打测试包用的就是它，也有权覆盖一切）——**在就不动它**；
 *   ② 工作台配置 `<repo>/workbench/bootstrap.json`（`wb_set_bootstrap` 写的，入库）：
 *      `npm run tauri dev` 与正式构建都从这里自动拿到云端源；
 *   ③ 都没有 → 二进制里没有那个默认地址，联网命令诚实回答「还没配置」，
 *      **不编一个 URL 出来假装能下**。
 *
 * # 语义
 *
 * 这两个值都是 **Bootstrap 地址**（指向发布产物里的 `source.json`），不是"直接根" ——
 * 客户端读它拿到 catalog 与文件下载根的地址（见 `runtime::source::resolve_source`）。
 *
 * ★ **两个都是云端源**（2026-10-05，作者拍"国内走 Gitee"）：`bootstrapUrl` = GitHub
 *   （默认），`giteeBootstrapUrl` = Gitee。**各自独立注入**：Gitee 那边没配就少一个
 *   选项（界面不出现它），不影响 GitHub 那个。
 *
 * # 改了配置什么时候生效
 *
 * 它是**编译期**注入：改完 `workbench/bootstrap.json` 要重新构建（dev 下重启
 * `tauri dev`）；`rerun-if-changed` 登记了它，cargo 会帮忙看见变化。
 */

/* ---------- 构建指纹（2026-11-02） ----------
 *
 * 为什么要有：作者反复被问「你是不是没重新编译后端」—— 而这个问题**以前只能靠猜**。
 * 光看文件日期也不可靠（`target/debug` 与 `target-workbench/debug` 是两份，
 * 谁新谁旧一眼看不出来，而且「编了但没重启」的进程还在跑旧字节）。
 *
 * 所以每次编译把两格刻进二进制，启动时打一行日志：
 *
 * | 格 | 回答什么 |
 * |---|---|
 * | `GIT_COMMIT` | 编的是哪个提交（`-dirty` 后缀 = 有未提交改动） |
 * | `FEATURES` | 带没带 `workbench` —— 两档是同一个可执行文件名，光看名字分不出 |
 *
 * # ★ 时间那格的三次迭代（2026-11-03 很重要，别再往回改）
 *
 * **第一版**：build.rs 跑的那一刻当「编译于」。两个死穴 ——
 * ① 它跑在**链接之前**，必然比 exe 早（实测差 1 分钟）；
 * ② cargo 判定"产物已是最新"时**根本不跑它** ⇒ 印出来的是上一次的时间
 *    （实测差 11 小时）。而「你是不是没重新编译」正是靠这一格回答的，
 * 它一过期，这句话就变成没有证据的指责（作者原话：「我实际上早就编译了，
 * 只不过它的时间是错的」）。
 *
 * **第二版**：改成运行时读 `current_exe()` 的 mtime
 * （`lib.rs::exe_modified_local`）—— 那是链接完成那一刻，不会过期。
 *
 * **第三版（现在）**：把 `MKPSE_BUILD_TIME` 这个 `rustc-env` **删掉**。
 * 理由：`rustc-env` 一变，整个 app crate 就失效重编；而下面
 * `rerun-if-changed=src` 让 build.rs 每次改 Rust 都跑 ⇒ 每次注入的时间戳都不同
 * ⇒ **改一行 Rust 就要把 `mkp_support_ease_lib` 全量 codegen 一遍**。
 * 作者原话：「我感觉我每次编译时间也挺长的」—— 就是它。
 * 时间那格既然改由运行时读 exe，这条注入已经没有任何用处，只剩拖慢编译。
 *
 * 源码登记（`src` / `../crates`）**保留**：build.rs 重跑只做几次 `git` 调用
 * （毫秒级）；只要它输出的 `GIT_COMMIT` 不变，cargo 就不会因此重编。
 *
 * ★ 不再登记 `.git/HEAD` / `.git/index`（2026-12-18）：每次 `git add`/`git commit`/
 *   `git status` 刷新 index 都会让 build.rs 重跑；当工作区 dirty 状态变化时
 *   `GIT_COMMIT`（带 `-dirty` 后缀）随之变化，导致**与源码无关的全量重编译**——
 *   只同步预设数据（生成物提交）也会每次都重编两分多钟。构建指纹的提交号只需在
 *   源码/config 变化触发重建时更新；数据快照提交不应触发 Rust 代码重编。
 * - `Cargo.toml`：改了依赖或版本，指纹也该更新。
 */
fn main() {
    println!("cargo:rerun-if-env-changed=MKPSE_PRESET_SOURCE");
    println!("cargo:rerun-if-env-changed=MKPSE_PRESET_SOURCE_GITEE");
    println!("cargo:rerun-if-env-changed=MKPSE_DATA_SPACE");
    /* 切档必须重编：同一条命令 + 缓存不能沿用上一次的构建类型。 */
    println!("cargo:rerun-if-env-changed=MKPSE_BUILD_KIND");
    println!("cargo:rerun-if-changed=../workbench/data-space.json");
    println!("cargo:rerun-if-changed=../workbench/data-spaces.json");
    println!("cargo:rerun-if-changed=Cargo.toml");
    // 源码也登记：build.rs 因此会随源码重跑（它只做几次 git 调用，毫秒级）。
    // **但它不再注入时间戳** —— 所以这个重跑不会让整个 crate 失效重编（见上）。
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../crates");
    println!("cargo:rerun-if-changed=../Cargo.toml");
    println!("cargo:rerun-if-changed=../Cargo.lock");
    println!("cargo:rerun-if-changed=../rust-toolchain.toml");
    emit_build_fingerprint();
    emit_build_kind();
    emit_kernel_snapshot();

    /* M0：唯一数据空间选择。env 优先，其次 workbench/data-space.json；
    两处都没有 / 非法值 ⇒ 构建失败，绝不隐式回退到旧 presets/delivery，
    也不按客户端版本或 feature 猜目录。 */
    let space = select_data_space();
    println!("cargo:rustc-env=MKPSE_DATA_SPACE={space}");

    /* 显式数据源身份：workbench/data-spaces.json 声明每空间 owner/repo/branch/path。
    不再从旧 bootstrap 推导；两份配置职责分离。 */
    let cfg = std::fs::read_to_string("../workbench/data-spaces.json")
        .unwrap_or_else(|e| panic!("读取 workbench/data-spaces.json 失败: {e}"));
    fn identity(text: &str, space: &str, platform: &str) -> (String, String, String, String) {
        let (mut ins, mut inp) = (false, false);
        let (mut o, mut r, mut b, mut p) =
            (String::new(), String::new(), String::new(), String::new());
        for line in text.lines() {
            let t = line.trim();
            if !ins && t == format!("\"{space}\": {{") {
                ins = true;
                continue;
            }
            if !ins {
                continue;
            }
            if !inp && t == format!("\"{platform}\": {{") {
                inp = true;
                continue;
            }
            if inp {
                let pick = |k: &str| -> Option<String> {
                    let pre = format!("\"{k}\": \"");
                    t.strip_prefix(&pre)
                        .and_then(|v| v.find('"').map(|n| v[..n].to_owned()))
                };
                if let Some(v) = pick("owner") {
                    o = v;
                    continue;
                }
                if let Some(v) = pick("repo") {
                    r = v;
                    continue;
                }
                if let Some(v) = pick("branch") {
                    b = v;
                    continue;
                }
                if let Some(v) = pick("path") {
                    p = v;
                    continue;
                }
                if t == "}" && !o.is_empty() && !r.is_empty() && !b.is_empty() && !p.is_empty() {
                    return (o, r, b, p);
                }
            }
        }
        panic!("data-spaces.json 缺少 {space}/{platform} 的 owner/repo/branch/path");
    }
    let (go, gr, gb, gp) = identity(&cfg, space, "github");
    let (to, tr, tb, tp) = identity(&cfg, space, "gitee");
    let gh_default = format!("https://raw.githubusercontent.com/{go}/{gr}/{gb}/{gp}");
    /* Gitee raw 不接受分支名里的裸 '/'：必须写成 %2F，否则入口 source.json 404。 */
    let gt_branch = tb.replace('/', "%2F");
    let gt_default = format!("https://gitee.com/{to}/{tr}/raw/{gt_branch}/{tp}");

    /* 显式 URL 覆盖：解析后四段全匹配才允许，否则构建失败（失败关闭）。 */
    fn url_id(url: &str) -> Option<(String, String, String, String)> {
        let url = url.trim_end_matches('/');
        let at = url.find("preset-data/")?;
        let path = &url[at..];
        if !path.ends_with("/delivery/source.json") {
            return None;
        }
        let suffix = format!("/{path}");
        if let Some(v) = url.strip_prefix("https://raw.githubusercontent.com/") {
            let mut it = v.splitn(3, '/');
            let owner = it.next()?;
            let repo = it.next()?;
            let tail = it.next()?;
            if !tail.ends_with(&suffix) {
                return None;
            }
            let branch = &tail[..tail.len() - suffix.len()];
            if branch.is_empty() {
                return None;
            }
            Some((owner.into(), repo.into(), branch.into(), path.into()))
        } else if let Some(v) = url.strip_prefix("https://gitee.com/") {
            let (head, tail) = v.split_once("/raw/")?;
            let mut owners = head.split('/');
            let owner = owners.next()?;
            let repo = owners.next()?;
            if owners.next().is_some() {
                return None;
            }
            if !tail.ends_with(&suffix) {
                return None;
            }
            let raw_branch = &tail[..tail.len() - suffix.len()];
            /* Gitee raw URL 把分支里的 `/` 编成 `%2F`，而 data-spaces.json 里是解码后的分支名。
            四段比对前先还原，否则同一身份的两种写法被误判为不符。 */
            let branch = raw_branch.replace("%2F", "/").replace("%2f", "/");
            if branch.is_empty() {
                return None;
            }
            Some((owner.into(), repo.into(), branch, path.into()))
        } else {
            None
        }
    }
    let pick = |explicit: Option<String>,
                expected: &(String, String, String, String),
                default: String|
     -> String {
        match explicit {
            Some(u) if url_id(&u).as_ref() == Some(expected) => u,
            Some(u) => {
                panic!("显式源 URL 与 {space} 身份不符（owner/repo/branch/path 需全匹配）: {u}")
            }
            None => default,
        }
    };
    let github = pick(
        std::env::var("MKPSE_PRESET_SOURCE").ok(),
        &(go.clone(), gr.clone(), gb.clone(), gp.clone()),
        gh_default,
    );
    let gitee = pick(
        std::env::var("MKPSE_PRESET_SOURCE_GITEE").ok(),
        &(to.clone(), tr.clone(), tb.clone(), tp.clone()),
        gt_default,
    );
    println!("cargo:rustc-env=MKPSE_PRESET_SOURCE={github}");
    println!("cargo:rustc-env=MKPSE_PRESET_SOURCE_GITEE={gitee}");
    /* 运行时覆盖校验用：把当前空间的四段身份刻进二进制（两份配置各一份）。 */
    println!(
        "cargo:rustc-env=MKPSE_SPACE_IDS={}|{}|{}|{},{}|{}|{}|{}",
        go, gr, gb, gp, to, tr, gt_branch, tp
    );

    tauri_build::build()
}

/// 编译期内核源码快照（2026-12-20）。
///
/// # 为什么要刻进二进制
///
/// 每次后处理都要留下当时实际参与处理的内核源码，将来才能「同一份输入 + 同一份参数 +
/// 同一份内核」重跑出逐字节一致的结果。二进制运行时不能回仓库读（AGENTS §1.7），
/// 所以源码在编译期收集、确定性压缩、`include_bytes!` 带进二进制；运行时只做写出与校验。
///
/// # 收什么、不收什么
///
/// - 收：内核与钩子调用链的 Rust 源码（`crates/postprocess/src`、`crates/preset/src`、
///   `src-tauri/src` 去掉 workbench / bin）、它们的 `Cargo.toml`、工作区 `Cargo.toml` /
///   `Cargo.lock` / `rust-toolchain.toml`，以及源码里 `include_str!` 的少量文本
///   （消息表 / 塔模板 / 注册表 / 默认参数）；
/// - 工作区未提交修改：`git diff HEAD` 的补丁正文与哈希，随包保存（未跟踪源码文件本身
///   就在上面的文件集合里，所以脏工作取出来就是当时真实状态）；
/// - 不收：`target/`、`node_modules/`、模型/图片/前端资源/`preset-data/` 交付物与 EMB
///   等无关内容。
///
/// # 确定性
///
/// 文件按路径排序；gzip 头写死 mtime=0（`GzBuilder::mtime(0)`），同一份源码得到同一份
/// 字节与同一个 `snapshotId`。内容没变时 `rustc-env` 不变，不会额外触发重编。
#[allow(clippy::disallowed_methods)] // 构建脚本写 OUT_DIR：`.part` 原子写在 cargo 构建脚本里不可用（也不该走运行期写盘模块）
fn emit_kernel_snapshot() {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::path::{Path, PathBuf};

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let root = manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| manifest_dir.clone());

    fn sha256_hex(bytes: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(bytes);
        format!("{:x}", h.finalize())
    }

    fn walk_rs(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>, skip: &[&str]) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        items.sort();
        for path in items {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                if skip.contains(&name) {
                    continue;
                }
                walk_rs(&path, base, out, skip);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(rel) = path.strip_prefix(base) {
                    out.push((rel.to_string_lossy().replace('\\', "/"), path.clone()));
                }
            }
        }
    }

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for rel in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "src-tauri/Cargo.toml",
        "src-tauri/build.rs",
        "crates/postprocess/Cargo.toml",
        "crates/postprocess/messages.toml",
        "crates/postprocess/templates/tower_layer.gcode",
        "crates/preset/Cargo.toml",
        "presets/client-defaults.toml",
        "presets/registry/param_registry.toml",
    ] {
        let p = root.join(rel);
        if p.is_file() {
            files.push((rel.to_string(), p));
        }
    }
    walk_rs(&root.join("crates/postprocess/src"), &root, &mut files, &[]);
    walk_rs(&root.join("crates/preset/src"), &root, &mut files, &[]);
    walk_rs(
        &root.join("src-tauri/src"),
        &root,
        &mut files,
        &["workbench", "bin"],
    );
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files.dedup_by(|a, b| a.0 == b.0);

    let git = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    };
    let commit = git(&["rev-parse", "--short", "HEAD"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let dirty = git(&[
        "status",
        "--porcelain",
        "--",
        "crates",
        "src-tauri",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "presets",
    ])
    .map(|s| !s.trim().is_empty())
    .unwrap_or(false);
    let diff_paths = [
        "crates/postprocess",
        "crates/preset",
        "src-tauri/src",
        "src-tauri/Cargo.toml",
        "src-tauri/build.rs",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "presets/client-defaults.toml",
        "presets/registry/param_registry.toml",
    ];
    let mut diff_args: Vec<&str> = vec!["diff", "--no-color", "--no-ext-diff", "HEAD", "--"];
    diff_args.extend(diff_paths.iter().copied());
    let patch = git(&diff_args).unwrap_or_default();
    let patch = patch
        .replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string()
        + "\n";
    let diff_sha = if patch.trim().is_empty() {
        String::new()
    } else {
        sha256_hex(patch.as_bytes())
    };

    // 读入文件 + 逐文件哈希
    let mut entries: Vec<(String, Vec<u8>, String)> = Vec::new();
    for (rel, path) in &files {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let sha = sha256_hex(&bytes);
        entries.push((rel.clone(), bytes, sha));
    }
    // 快照身份：commit + 逐文件 path/sha + 未提交补丁哈希。文件内容变了身份必变。
    let mut id_hasher = Sha256::new();
    id_hasher.update(commit.as_bytes());
    id_hasher.update([0u8]);
    id_hasher.update(diff_sha.as_bytes());
    for (rel, _, sha) in &entries {
        id_hasher.update(rel.as_bytes());
        id_hasher.update([0u8]);
        id_hasher.update(sha.as_bytes());
        id_hasher.update(b"\n");
    }
    let snapshot_id = format!("{:x}", id_hasher.finalize());

    // payload：文件按顺序直连；header 记 offset/size/sha
    let mut payload: Vec<u8> = Vec::new();
    let mut header_files: Vec<serde_json::Value> = Vec::new();
    for (rel, bytes, sha) in &entries {
        let offset = payload.len();
        payload.extend_from_slice(bytes);
        header_files.push(serde_json::json!({
            "path": rel,
            "size": bytes.len(),
            "sha256": sha,
            "offset": offset,
        }));
    }
    let patch_offset = payload.len();
    if !patch.trim().is_empty() {
        payload.extend_from_slice(patch.as_bytes());
    }
    let build_kind = std::env::var("MKPSE_BUILD_KIND").unwrap_or_else(|_| "dev".to_owned());
    let header = serde_json::json!({
        "schemaVersion": 1,
        "snapshotId": snapshot_id,
        "commit": commit,
        "version": std::env::var("CARGO_PKG_VERSION").unwrap_or_default(),
        "buildKind": build_kind,
        "dirty": dirty,
        "diffSha256": diff_sha,
        "uncommittedPatch": {
            "offset": patch_offset,
            "size": patch.len(),
            "sha256": if patch.trim().is_empty() { String::new() } else { sha256_hex(patch.as_bytes()) },
        },
        "files": header_files,
    });
    let header_bytes = serde_json::to_vec(&header).unwrap_or_else(|_| b"{}".to_vec());
    let magic = b"MKPSEKSRC1\n";
    let mut bundle: Vec<u8> =
        Vec::with_capacity(magic.len() + 8 + header_bytes.len() + payload.len());
    bundle.extend_from_slice(magic);
    bundle.extend_from_slice(&(header_bytes.len() as u64).to_le_bytes());
    bundle.extend_from_slice(&header_bytes);
    bundle.extend_from_slice(&payload);

    // 确定性 gzip：mtime 固定为 0
    let mut encoder = flate2::GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(&bundle)
        .expect("写入内核源码快照缓冲失败");
    let gz = encoder.finish().expect("压缩内核源码快照失败");
    let gz_sha = sha256_hex(&gz);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let out_path = out_dir.join("kernel-src.tar.gz");
    if std::fs::write(&out_path, &gz).is_err() {
        // 写不出就让构建失败：快照是判据的一部分，不静默产出缺快照的二进制
        panic!("写不出内核源码快照: {}", out_path.display());
    }
    println!("cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_ID={snapshot_id}");
    println!("cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_SHA256={gz_sha}");
    println!(
        "cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_FILES={}",
        entries.len()
    );
    println!("cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_COMMIT={commit}");
    println!("cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_DIRTY={dirty}");
    println!("cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_DIFF_SHA256={diff_sha}");
    println!(
        "cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_VERSION={}",
        std::env::var("CARGO_PKG_VERSION").unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=MKPSE_KERNEL_SNAPSHOT_BUILD_KIND={}",
        std::env::var("MKPSE_BUILD_KIND").unwrap_or_else(|_| "dev".to_owned())
    );
}

/// 唯一的数据空间：production（main 分支的 `preset-data/production/delivery/`）。
/// 分支本身就是隔离，不再叠第二层空间；env / data-space.json 只允许 production，
/// 其它值直接 panic（构建失败），不隐式回退、也不读旧 presets/delivery。
fn select_data_space() -> &'static str {
    let chosen = std::env::var("MKPSE_DATA_SPACE").ok().or_else(|| {
        let text = std::fs::read_to_string("../workbench/data-space.json").ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        v.get("dataSpace")?.as_str().map(str::to_owned)
    });
    match chosen.as_deref() {
        None | Some("production") => "production",
        Some(other) => {
            panic!("非法数据空间 '{other}'：只允许 production（分支即隔离，不再叠空间）")
        }
    }
}

/// 把「这一次编译」的两格刻进二进制（见上方那段说明）。
///
/// **时间那格故意不在这里**：它由 `lib.rs::exe_modified_local` 在运行时读 exe 的
/// mtime —— 那是链接完成那一刻，既不会早、也不会因为 build.rs 没跑而过期。
/// 全部失败都不挡构建：拿不到就用 `unknown`，**绝不编一个看起来像真的值**。
fn emit_build_fingerprint() {
    // ① 提交号 + 有没有未提交改动。`--always` 让无 tag 的浅克隆也给短 sha
    let git = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir("..")
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8(out.stdout).ok()?.trim().to_owned();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    };
    let mut commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
    if git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty()) {
        commit.push_str("-dirty");
    }
    println!("cargo:rustc-env=MKPSE_GIT_COMMIT={commit}");

    // ② 这一档带没带 workbench。两档共用可执行文件名，光看进程名分不出
    let features = std::env::var("CARGO_FEATURE_WORKBENCH").is_ok();
    println!(
        "cargo:rustc-env=MKPSE_BUILD_TIER={}",
        if features { "workbench" } else { "client" }
    );
}

/// 这一次编译是哪一种客户端身份：`dev` / `installed` / `portable`。
///
/// 只认显式声明（构建入口注入的 `MKPSE_BUILD_KIND`），不按版本号、安装路径或
/// 调试文件推断。两条例外都来自构建配置本身，不是猜：
/// - 带 `workbench` feature 的是开发者工具，一律 `dev`；
/// - `debug` profile 没有注入时回落 `dev`（IDE 直跑 / 单测），并打 `cargo:warning`；
/// - `release` profile 没有注入 = 发布物身份不明 ⇒ 构建失败，不编一个看起来像真的值。
fn emit_build_kind() {
    let workbench = std::env::var("CARGO_FEATURE_WORKBENCH").is_ok();
    let declared = std::env::var("MKPSE_BUILD_KIND").ok();
    let profile = std::env::var("PROFILE").unwrap_or_default();
    let kind = match resolve_build_kind(workbench, declared.as_deref(), &profile) {
        Ok(kind) => kind,
        Err(e) => panic!("{e}"),
    };
    if declared.is_none() && !workbench && profile != "release" {
        println!("cargo:warning=未声明 MKPSE_BUILD_KIND，debug 构建按 dev 记；发布构建必须先声明");
    }
    println!("cargo:rustc-env=MKPSE_BUILD_KIND={kind}");
}

/// 构建类型的判决本体（纯函数，便于单测）。
///
/// 优先级：workbench 档一律 `dev` > 显式声明 > debug profile 回落 `dev`。
/// release 没有声明是错误，不是回落。
fn resolve_build_kind(
    workbench: bool,
    declared: Option<&str>,
    profile: &str,
) -> Result<&'static str, String> {
    if workbench {
        return match declared {
            Some("dev") | None => Ok("dev"),
            Some(other) => Err(format!(
                "工作台档只能是 dev，不允许 MKPSE_BUILD_KIND={other}"
            )),
        };
    }
    match declared {
        Some("dev") => Ok("dev"),
        Some("installed") => Ok("installed"),
        Some("portable") => Ok("portable"),
        Some(other) => Err(format!(
            "非法构建类型 '{other}'：只允许 dev / installed / portable"
        )),
        None if profile == "release" => Err(
            "发布构建必须显式声明 MKPSE_BUILD_KIND（dev/installed/portable），不隐式回退"
                .to_owned(),
        ),
        None => Ok("dev"),
    }
}

/* 旧 workbench/bootstrap.json 的两格 URL 仍由旧客户端消费（见 docs/PRESET-DATA-SPACES-SPEC.md §2.3），
新架构的空间源已改由 workbench/data-spaces.json 显式声明，构建期不再读取 bootstrap.json。 */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitee_raw_url_decodes_branch_before_identity_check() {
        let url = "https://gitee.com/MuCoreBenC/MKPSupportEase/raw/feat%2Fsome-branch/preset-data/production/delivery/source.json";
        let got = url_id(url).expect("gitee raw URL 应能解析");
        assert_eq!(got.0, "MuCoreBenC");
        assert_eq!(got.1, "MKPSupportEase");
        assert_eq!(got.2, "feat/some-branch", "分支必须解码后比对");
        assert_eq!(got.3, "preset-data/production/delivery/source.json");
    }

    /* 构建类型只认声明；release 缺声明是错误，debug 才回落。 */
    #[test]
    fn build_kind_comes_from_the_declaration() {
        assert_eq!(resolve_build_kind(false, Some("dev"), "release"), Ok("dev"));
        assert_eq!(
            resolve_build_kind(false, Some("installed"), "release"),
            Ok("installed")
        );
        assert_eq!(
            resolve_build_kind(false, Some("portable"), "release"),
            Ok("portable")
        );
        assert!(resolve_build_kind(false, Some("local"), "release").is_err());
        assert!(resolve_build_kind(false, None, "release").is_err());
        assert_eq!(resolve_build_kind(false, None, "debug"), Ok("dev"));
    }

    /* 工作台是开发者工具，不能被声明成安装版 / 绿色版。 */
    #[test]
    fn workbench_is_always_dev() {
        assert_eq!(resolve_build_kind(true, None, "release"), Ok("dev"));
        assert_eq!(resolve_build_kind(true, Some("dev"), "release"), Ok("dev"));
        assert!(resolve_build_kind(true, Some("installed"), "release").is_err());
    }
}
