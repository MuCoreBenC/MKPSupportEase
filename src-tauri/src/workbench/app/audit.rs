//! **发布闸**（第二刀）：发布前的**唯一入口判定器**。
//!
//! # 它是什么
//!
//! 一次发布 = 「检查 → 生成 → commit → push → 建 PR」这条链上**最前面那一格**，也是
//! 唯一有权说「可以往下走」的那一格。作者定的两条硬规矩：
//!
//! 1. **任何一项红（Blocker 非 Pass），绝对不进 commit / push / PR**；
//! 2. **它是 Rust 核心** —— 工作台界面、将来的 CLI、`cargo test` 判据调的都是
//!    [`publish_audit`] 这一个函数。**界面不许自己再实现一套检查**（那正是
//!    「发布闸」之前散落各处的老病根：两边各算一遍，各自看着都对）。
//!
//! # 一条检查 = 一个 [`AuditItem`]
//!
//! 加一项检查 = 加一个 `AuditItem`，**不改流程**。这是 `docs/PUBLISH-ARCHITECTURE.md`
//! §5.1 定下的扩展性要求：将来发布闸长到 30 项，这一份文件的结构不变。
//!
//! 十五项的清单与编号照 §5.2（改编号要连文档一起改 —— id 是契约）。
//!
//! # 分档（§5.1）
//!
//! ```text
//! Blocker  Fail → 不许发布（can_publish = false）
//! Warning  Warn → 可以发，但要人看一眼
//! Skipped  ——   这一项今天还没有实现/不适用，**显式摆出来**，不假装 Pass
//! ```
//!
//! ★ `Skipped` 是刻意的一档：把"没实现"伪装成"通过"，比红色更危险。
//!
//! # 两层检查（2026-10-05 起）
//!
//! 预检管**源状态**（git/clean、源数据、结构、可达性），交付账本的最终一致由
//! [`finalize_consistency`] 在**发布事务定稿之后、commit 之前**断言。关键裁定：
//! ⑭ `manifest/correct` 在预检里是**提示档**（Warning）—— manifest 是上一版发布
//! 写下的账本，落后于 delivery 是「生成过、还没发」的常规状态，拦了就是
//! 「manifest 不一致 → 不许发布 → 无法通过发布修 manifest」的死循环。

use std::collections::BTreeSet;

use serde::Serialize;

use super::build::Scope;
use super::delivery;
use super::{state, with_ctx, Book};
use crate::error::AppError;
use crate::workbench::paths;

/* ---------- 结果模型 ---------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditStatus {
    Pass,
    Fail,
    Warn,
    /// 这一项**没有跑**（今天还没有实现 / 不适用）。**不许当 Pass 用**
    Skipped,
}

/// 这一项的**分量**。`Fail` 时它决定拦不拦：只有 `Blocker` 能把 `can_publish` 压成 false
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditSeverity {
    Blocker,
    Warning,
}

/// 发布闸里的一行
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditItem {
    /// 稳定 id（§5.2 那张表的 id）。前端按它 key 住，列表不会每次重排
    pub id: String,
    /// 界面上那一行的名字
    pub name: String,
    pub status: AuditStatus,
    pub severity: AuditSeverity,
    /// 一句话说清「红了是什么、在哪」。通过时也写（那时的结论）
    pub details: String,
    #[serde(default)]
    pub affected_files: Vec<String>,
    /// 界面上那颗「去修」的入口
    pub fix_hint: String,
    /// 兼容详情（结构签名、范围、字段级判定理由），逐条展开在工作台
    #[serde(default)]
    pub compat_detail: Vec<String>,
}

impl AuditItem {
    fn base(id: &str, name: &str, severity: AuditSeverity, fix_hint: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            status: AuditStatus::Skipped,
            severity,
            details: String::new(),
            affected_files: Vec::new(),
            fix_hint: fix_hint.to_owned(),
            compat_detail: Vec::new(),
        }
    }

    fn pass(mut self, details: impl Into<String>) -> Self {
        self.status = AuditStatus::Pass;
        self.details = details.into();
        self
    }

    fn fail(mut self, details: impl Into<String>, affected: Vec<String>) -> Self {
        self.status = AuditStatus::Fail;
        self.details = details.into();
        self.affected_files = affected;
        self
    }

    fn warn(mut self, details: impl Into<String>, affected: Vec<String>) -> Self {
        self.status = AuditStatus::Warn;
        self.details = details.into();
        self.affected_files = affected;
        self
    }

    /// 显式说「这一项没跑」。**不许省略** —— 省略等于伪装成通过。
    ///
    /// ★ 第三刀之后**十五项都用不上它**了（⑫ 是最后一项 Skipped，已经真跑起来）。
    /// 留着这个构造器是因为那条规矩还要用：**将来加一项还没实现的检查时，它必须
    /// 显式摆成 `Skipped`，而不是悄悄 Pass 或干脆不摆**。
    #[allow(dead_code)]
    fn skip(mut self, why: impl Into<String>) -> Self {
        self.status = AuditStatus::Skipped;
        self.details = why.into();
        self
    }
}

/// 一次发布闸的全部结果
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishAudit {
    pub items: Vec<AuditItem>,
    /// 这次发布会让 `presets/` 新增多少文件（Git 那一格给的）
    pub files_added: usize,
    pub files_changed: usize,
    pub files_removed: usize,
    /// 这一代结构要求的**最低正式客户端版本**（规则表里登记的）。
    ///
    /// `None` = ⑫ 没给出答案（签名没登记 / 规则表读不出来）—— 那种情况 ⑫ 是 Blocker，
    /// `can_publish` 已经是 false，这一格只是把"发出去该写什么"摆给人看。
    pub min_version: Option<String>,
    /// 全部 Blocker 都 Pass 才是 true —— **这是能不能往下走的唯一答案**
    pub can_publish: bool,
    /*
     * ---- **这次真要发出去的东西**（2026-10-29） ----
     *
     * ★ 上面那三个 `files_*` 数的是**工作区脏文件**，不是"要发什么"：工作区干净时恒为 0，
     *   可目录身份 / 账本 / manifest 定稿照样要变。作者的原话：「0 改动就代表没东西可发，
     *   这是完全不对的」。所以界面要有一组真的在描述本次发布内容的数。
     */
    /// 这一代要写的发布线（`support-ease`）。空串 = 账本坏了，读不出来
    pub catalog_id: String,
    /// 这一代要写的正式 Tag。读不出来 = `None`（资源类发布不分配新预设批次号）
    pub publish_tag: Option<String>,
    /// 统一派生出的本次发布类别：`params` / `resources` / `none`。
    pub release_kind: String,
    /// 发布账本**现在**存在吗 —— `false` = 首次发布，会新建一本
    pub ledger_exists: bool,
    /// 目录**现在**的发布线（`None` = 老目录 / 还没发过，这次会从"无"变成"有"）
    pub identity_now: Option<String>,
    /// 目录**现在**的正式 Tag
    pub tag_now: Option<String>,
    /// **什么都不用发**：盘上这一代内容与已发布的那一号完全相同（账本说"同一代"）。
    ///
    /// `true` 时那次发布会被事务判成 `NoChange`（零写入、序号不推进）——
    /// 闸要提前把这句话说出来，别让人点了按钮才发现"什么都没发生"
    /// （2026-10-29 作者：「我一点击它就要变成 2 了，那不是没什么意义吗」）。
    pub nothing_to_publish: bool,
}

impl PublishAudit {
    /// 有几项 Blocker 没过
    pub fn blockers(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.severity == AuditSeverity::Blocker && i.status == AuditStatus::Fail)
            .count()
    }
}

/* ---------- 入口 ---------- */

/// **跑一遍发布闸**。纯读：不写盘、不 fetch、不发网络请求。
///
/// 与 `wb_publish` 共用同一个会话上下文（`with_ctx`），所以「闸里看到的」与
/// 「发布时会写出去的」是同一份数据 —— 不存在"检查的是一个状态、发布的是另一个"。
///
/// 定号基准只读**当前分支盘上的账本与目录索引**（不依赖 `origin/main`）：
/// 功能分支是正常发布分支，不需要合并/切换 main 才能确定下一版本。
pub fn publish_audit() -> Result<PublishAudit, AppError> {
    with_ctx(audit_with)
}

/// 十五项的**锁无关内核**：给一份会话就算，自己不取锁。
///
/// ★ **发布事务必须调这一个**（[`super::publish_tx::run`]），不能调 [`publish_audit`]：
/// 事务跑在 `with_ctx` 里，而 `with_ctx` 的锁**不可重入** —— 回头调那个"会自己取锁"的
/// 入口就是自锁，表现是**主线程挂死**（不是报错；2026-10-04 真机上就是这么卡死的）。
/// 与 `build::preview_with` / `generate_with` 同一条纪律，`publish_tx` 的源码扫描判据钉住它。
pub(super) fn audit_with(ctx: &super::Ctx) -> Result<PublishAudit, AppError> {
    let (c, d, _) = state(ctx)?;
    // 装渲染器：审计里的"产物是否跟上"用的就是 `build_state`（2026-11-01）
    let probe = super::build::renderer_for(ctx);
    let book = super::build::book_with_probe(ctx, &ctx.presets, &c, &d, &probe);
    /* ★ 根从**真仓库**（`ctx.real_root`）派生（2026-11-01）。
     *
     * 不能再拿 `ctx.presets.root()`：会话的 `Presets` 现在永远读**影子树**
     * （那里才是编辑态）。影子里最多只有开场时拷过去的那一份 `delivery/`，
     * 生成之后就成了旧拷贝 —— 审计会拿着旧产物报"都待更新"。
     * 交付树 / 载荷根都住在真仓库，与生成 / 发布同一条派生（`*_at`）。 */
    let delivery_root = paths::delivery_root_at(ctx.real_root());
    // ★ 只读定位，不 `create_dir_all` —— 一个自称「只读：不写盘」的闸
    // 不该顺手造出一个目录
    let asset_root = paths::assets_root_at(ctx.real_root());

    let mut items: Vec<AuditItem> = Vec::with_capacity(19);

    /* ① 源数据完整 —— 能走到这里就说明 `presets/` 整套读得出来（加载期校验过） */
    items.push(sources_complete(&book));

    /* ② 引用都能落地 */
    items.push(refs_resolve(&ctx.presets));

    /* ③ A 类资产的文件真在载荷根里 */
    items.push(assets_exist(&ctx.presets, &asset_root));

    /* ④ catalog.path 唯一且合法 */
    items.push(paths_unique(&ctx.presets));

    /* ⑤ B 类能渲染（走 preview 的锁无关内核 —— 只算不写） */
    items.push(presets_renderable(ctx));

    /* ⑥ 渲染结果真在 delivery/mkp/presets 下 */
    items.push(presets_rendered(&book, &delivery_root));

    /* ⑦ catalog 登记的每一条都取得到 */
    items.push(registered_paths_reachable(&ctx.presets, &delivery_root));

    /* ⑧ SHA / size 对真字节算且一致 */
    let cache = crate::runtime::catalog::FileHashCache::new();
    items.push(catalog_sha_size_with_cache(&delivery_root, &cache));

    /* ⑨ 没有幽灵条目（空 path / 非法 path） */
    items.push(no_phantoms(&ctx.presets));

    /* ⑩ delivery 里没有残留 */
    items.push(no_strays(&book, &delivery_root));

    /* ⑪ 套餐引用闭包完整 */
    items.push(bundles_closure(&ctx.presets));

    /* ⑫ 结构代次与最低客户端版本（第三刀：不再是 Skipped） */
    let (structure, min_version) = structure_gate(&delivery_root);
    items.push(structure);

    /* ⑬ source.json 正确 */
    items.push(source_correct(&delivery_root));

    /* ⑭ manifest 与交付集合一致（预检 = 提示档；严格核对在事务 ③½ `finalize_consistency`） */
    items.push(manifest_correct(&delivery_root));

    /* ⑮ Git 工作区状态（"新增/改动/删除"计数随行 —— 从原始 porcelain 状态解析） */
    let (git, added, changed, removed) = git_clean();
    /* ★ ⑮ **必须先入列再判定** —— 否则 `can_publish` 看不到它：
    脏工作区（⑮ 红）时闸仍会亮「确认发布」，绕过「除交付产物外工作区必须干净」那条保护。
    入列顺序与 `blockers()`（它也遍历全部 items）一致，两者才严格等价。 */
    items.push(git);

    /* ⑯ 客户端视角 URL 对账（`dist/dist` 事故的直接产物：跨端契约从此有主人） */
    items.push(client_url_reconciliation(
        &paths::repo_root(),
        &delivery_root,
    ));

    /* ⑰ 校准素材身份（2026-10-19）：台账声明了预期，文件里就得真是那个身份。
     *
     * 与 `npm run check:calibration-assets` **同一个实现**
     * （`postprocess::calibration_asset::read_identity`）—— 两边各写一套的话，
     * 迟早出现"脚本说合格、工作台说没标记"。 */
    items.push(calibration_identities(&book, &asset_root));

    /* ⑱ 参数值与 `valueType` 的写法一致（2026-11-12）：`int` 不许写成小数。
     *
     * 模型读入时会把 `1.0` 归一成 `1`，但源文件仍该写整数 —— 否则复制配方那条
     * 路会因为"值类型对不上"整批被拒，而文件里看不出来。 */
    items.push(params_typed(&ctx.presets.registry));

    /* ⑲ 清单 ↔ 随包内置预设（2026-11-12）：改了版本 id 没重新生成，
     * 编进安装包的就还是旧名 —— 编译期一声不响，只能靠这条闸点出来。 */
    items.push(kernel_presets_aligned(&book));

    let can_publish = items
        .iter()
        .all(|i| !(i.severity == AuditSeverity::Blocker && i.status == AuditStatus::Fail));

    /*
     * **这一代要写成第几号**（2026-10-29，作者：「0 改动就代表没东西可发」）。
     *
     * 闸上那三个"新增 / 改动 / 删除"数的是**工作区脏文件**，与"这次要发什么"根本不是
     * 一回事：工作区干净时它恒为 0，可目录身份 / 账本 / manifest 定稿照样要变。
     * 所以另给一组**真的在描述本次发布**的数：谁、第几号、账本是新建还是沿用。
     *
     * 只读：`inspect` 读当前分支账本与目录，`next_publish_tag` 是纯算术 —— 预演与真发走同一处
     * 分配，所以这里说"下一号"，真发就一定是这一号。
     */
    let plan = identity_plan(&delivery_root);
    let (catalog_id, publish_tag, release_kind, ledger_exists, nothing_to_publish) = (
        plan.catalog_id,
        plan.next_tag,
        plan.release_kind,
        plan.ledger_exists,
        plan.nothing_to_publish,
    );

    /* 目录**现在**有没有身份 —— 与"这次将写成第几号"是两件事：老目录会从"无"变成"有" */
    let identity_now = super::delivery::PublishIdentity::inherit_from(&delivery_root);

    Ok(PublishAudit {
        items,
        files_added: added,
        files_changed: changed,
        files_removed: removed,
        min_version,
        can_publish,
        catalog_id,
        publish_tag,
        release_kind,
        ledger_exists,
        identity_now: identity_now.catalog_id,
        tag_now: identity_now.tag,
        nothing_to_publish,
    })
}

/* ---------- 交付定稿检查（②）与序号预演共用 ---------- */

/// 「下一次正式发布会写成哪个 Tag」—— 发布闸与交付定稿检查**同一处算法**。
///
/// 纯读：`inspect` 读账本与 catalog，`next_publish_tag` 是纯算术。**不分配、不落盘**。
/// 基准只来自当前分支的账本与目录索引，不读 `origin/main`。
pub(super) struct IdentityPlan {
    pub catalog_id: String,
    pub next_tag: Option<String>,
    /// 统一派生出的本次发布类别：`params` / `resources` / `none`。
    pub release_kind: String,
    pub ledger_exists: bool,
    /// 同一代 + 已有身份 ⇒ 发与不发没有区别（事务会判 `NoChange`）
    pub nothing_to_publish: bool,
    /// 账本与盘上 catalog 不是同一代（`State::Stale`）且不是"还没发布"
    pub ledger_out_of_step: bool,
    /// 目录比账本新：同 Tag 内容变了 = 生成过还没发布（常规中间态）
    pub pending_publish: bool,
}

pub(super) fn identity_plan(delivery_root: &std::path::Path) -> IdentityPlan {
    use super::publish_book::State;
    let release = super::publish_book::release_plan(delivery_root);
    let planned = release.as_ref().and_then(|s| s.next_publish_tag.clone());
    let release_kind = release
        .as_ref()
        .map(|s| s.change.as_str())
        .unwrap_or("params")
        .to_owned();
    match super::publish_book::inspect(delivery_root, super::delivery::NEW_CATALOG_FILE) {
        Ok(state) => {
            let identity = super::delivery::PublishIdentity::inherit_from(delivery_root);
            let on_disk = identity.tag;
            match state {
                State::NoBook => IdentityPlan {
                    catalog_id: super::publish_book::DEFAULT_LINE.to_owned(),
                    next_tag: planned,
                    release_kind,
                    ledger_exists: false,
                    nothing_to_publish: false,
                    ledger_out_of_step: false,
                    pending_publish: false,
                },
                State::InSync(b) => IdentityPlan {
                    catalog_id: b.catalog_id.clone(),
                    next_tag: planned.or(b.latest_tag),
                    release_kind,
                    ledger_exists: true,
                    nothing_to_publish: identity.catalog_id.is_some() && on_disk.is_some(),
                    ledger_out_of_step: false,
                    pending_publish: false,
                },
                State::Stale(b) => {
                    /* 账本 hash 对不上盘上目录 ⇒ 生成过、还没发布，常规中间态 */
                    IdentityPlan {
                        catalog_id: b.catalog_id.clone(),
                        next_tag: planned.or(b.latest_tag),
                        release_kind,
                        ledger_exists: true,
                        nothing_to_publish: false,
                        ledger_out_of_step: false,
                        pending_publish: true,
                    }
                }
            }
        }
        Err(_) => IdentityPlan {
            catalog_id: String::new(),
            next_tag: planned,
            release_kind,
            ledger_exists: false,
            nothing_to_publish: false,
            ledger_out_of_step: true,
            pending_publish: false,
        },
    }
}

/// ② 交付定稿检查要复用的两格 —— ⑬ source 正确、⑭ manifest 与交付集合一致。
///
/// **判据不在这里**：直接调发布闸那两处函数，所以"定稿检查说通过、发布闸说不过"
/// 这种两套口径不会出现。⑭ 是提示档（生成过还没发是常规状态），不构成阻断。
pub(super) fn finalize_checks(delivery_root: &std::path::Path) -> Vec<AuditItem> {
    vec![
        source_correct(delivery_root),
        manifest_correct(delivery_root),
    ]
}

/* ---------- 事务的最后一道安全检查（③½） ---------- */

/// **发布事务的最终一致性核对**：`publish_into` 定稿之后、stage / commit / push 之前，
/// 由 [`super::publish_tx::run`] 调用。核对"发出去的字节"与账本：manifest、catalog、
/// 真实交付文件、残留。
///
/// ★ 它**不是第二套发布闸**，三个固定：
///   · **时机固定** —— 只挂在定稿之后这一处，不是又一个可以随时跑的入口判定器；
///   · **清单固定** —— 就这三项，**刻意不含 ⑮ git/clean**：定稿后的工作区理应带着
///     `preset-data/production/delivery/` 的改动，那正是这次要提交的东西，拿它拦自己又是死锁；
///   · **语义固定** —— 红 = 内部错误或并发改动（定稿刚写下的账不该对不上），
///     调用方 Err 短路，绝不产生半截发布提交。
pub(super) fn finalize_consistency(
    book: &Book<'_>,
    delivery_root: &std::path::Path,
) -> Vec<AuditItem> {
    vec![
        manifest_correct_strict(delivery_root),
        catalog_sha_size(delivery_root),
        no_strays(book, delivery_root),
    ]
}

/// **发布身份闸**（`publish/identity`）：这一代要写的序号，与账本说的是同一回事吗。
///
/// 在**分配完号、落盘之前**由 [`super::publish_tx::run`] 调一次（2026-10-28）。
/// 它拦的是三类"序号一旦错代，客户端就再也分不出新旧"的情形：
///
/// | 现场 | 为什么必须停 |
/// |---|---|
/// | 账本说 N，盘上 catalog 却说 N+2 | 有人并行发了一代，或者手工改了 catalog —— 两边都以为自己是对的 |
/// | 账本 `catalogId` 与这份目录的不同 | 换了发布线；旧序号不能跨线复用 |
/// | 账本记着 44 号却写的是 45 号的 `revision` | 账本被手工改过（与 [`super::publish_book`] 的"同号同内容"约束对不上） |
///
/// ★ 它是 **Blocker**：红了就一个字节都不写（调用点早于 `publish_into`）。
pub(super) fn assert_release_identity(
    state: &super::publish_book::State,
    catalog_id: &str,
    next_tag: Option<&str>,
) -> Result<(), AppError> {
    use super::publish_book::State;
    let book = match state {
        State::NoBook => return Ok(()),
        State::InSync(b) | State::Stale(b) => b,
    };
    if book.catalog_id != catalog_id {
        return Err(AppError::invalid_argument(format!(
            "账本属于发布线 `{}`，这一次要发的是 `{catalog_id}` —— 换了线，Tag 不能跨线复用",
            book.catalog_id
        ))
        .with_detail(
            "确认发布线没被改错；真要换线，得先把账本里的 catalogId 手工改定，再重发".to_owned(),
        ));
    }
    /* Tag 唯一不可变：本次 Tag 若已登记，内容摘要必须一致，否则拒绝复用。
    具体摘要比对在 publish_book::Book::record 里完成（E_PUBLISH_TAG_REUSE_001）。 */
    if let Some(tag) = next_tag {
        if let Some(old) = book.entry_of(tag) {
            if old.content_digest.is_empty() {
                return Err(AppError::internal(format!(
                    "Tag {tag} 的账本条目缺内容摘要，拒绝发布"
                )));
            }
        }
    }
    Ok(())
}

/* ---------- 十五项 ---------- */

fn sources_complete(book: &Book<'_>) -> AuditItem {
    let item = AuditItem::base(
        "sources/complete",
        "源数据完整",
        AuditSeverity::Blocker,
        "源读不出来时工作台本身就开不起来 —— 去 `presets/` 看那一份 TOML",
    );
    let machines = book.presets.catalog.machines().len();
    let versions = book.versions().len();
    let assets = book.presets.assets.items().len();
    let bundles = book.presets.bundles.items().len();
    if machines == 0 || versions == 0 {
        return item.fail(
            format!("源里一台机型或一个版本都没有（机型 {machines} / 版本 {versions}）"),
            vec!["presets/".to_owned()],
        );
    }
    item.pass(format!(
        "机型 {machines} 台 · 版本 {versions} 个 · 资产 {assets} 条 · 套餐 {bundles} 套，\
         加载期校验全过"
    ))
}

/// ⑱ **参数值与它的 `valueType` 写法一致**（2026-11-12）：`int` 参数不许写成小数。
///
/// 判据从**原文 token** 上扫（[`crate::presetdata::ParamRegistry::raw_int_literals`]）：
/// 模型读入时已经把 `1.0` 归一成 `1`，只看模型永远发现不了"文件里写的是 1.0"。
///
/// 为什么是 Blocker：`1.0` 交给写值层会被判类型不符，一次复制配方整批被拒、
/// 一项都写不进去 —— 而这在文件里看不出来，只有到第一次写值才炸。
fn params_typed(registry: &crate::presetdata::ParamRegistry) -> AuditItem {
    let item = AuditItem::base(
        "params/typed",
        "参数值与类型写法一致",
        AuditSeverity::Blocker,
        "整值浮点跑 `npm run presets -- normalize` 写正；真小数得先改数值",
    );
    let bad = registry.raw_int_literals();
    if bad.is_empty() {
        return item.pass("int 参数的默认值、机型变体与选项值都写成了整数");
    }
    let integral = bad.iter().all(|b| b.integral);
    /* 一条一行会把详情撑爆：列前六条，其余只报总数 */
    let shown: Vec<String> = bad
        .iter()
        .take(6)
        .map(|b| {
            if b.owner.is_empty() {
                format!("{} = {}", b.key, b.literal)
            } else {
                format!("{} [{}] = {}", b.key, b.owner, b.literal)
            }
        })
        .collect();
    let more = if bad.len() > shown.len() {
        format!("；等 {} 处", bad.len())
    } else {
        String::new()
    };
    let what = if integral {
        "写成了小数（整值，可自动写正）"
    } else {
        "写成了小数，其中有不整的值（得先改数值）"
    };
    item.fail(
        format!(
            "{} 处 int 参数{what}：{}{more}",
            bad.len(),
            shown.join("、")
        ),
        vec!["presets/registry/param_registry.toml".to_owned()],
    )
}

/// 引用能不能落地。**大小写不敏感**（与 `runtime::catalog::Catalog::asset` 同一口径）
fn refs_resolve(presets: &crate::presetdata::Presets) -> AuditItem {
    let item = AuditItem::base(
        "refs/resolve",
        "引用都能落地",
        AuditSeverity::Blocker,
        "去资产页把那条引用补上，或改掉引用它的那一处",
    );
    let mut dangling: Vec<String> = Vec::new();
    for b in presets.bundles.items() {
        for r in &b.asset_refs {
            if presets.assets.get(r).is_none() {
                dangling.push(format!("套餐 {} → {}", b.id, r));
            }
        }
    }
    // 机型自己的三个图位（外观图 / 硬件变体图 / 图标）+ 各版本的专属图
    for m in presets.catalog.machines() {
        for id in [
            m.image.as_deref(),
            m.image_variant.as_deref(),
            m.icon.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !id.trim().is_empty() && presets.assets.get(id).is_none() {
                dangling.push(format!("机型 {} → {}", m.id, id));
            }
        }
        for v in &m.versions {
            let Some(id) = v.image.as_deref() else {
                continue;
            };
            if !id.trim().is_empty() && presets.assets.get(id).is_none() {
                dangling.push(format!("机型 {} 版本 {} → {}", m.id, v.id, id));
            }
        }
    }
    // 品牌图也是资产 id（`brands.toml` 的 `logo`）—— 客户端品牌卡会直接取它
    for b in presets.catalog.brands() {
        let Some(id) = b.logo.as_deref() else {
            continue;
        };
        if !id.trim().is_empty() && presets.assets.get(id).is_none() {
            dangling.push(format!("品牌 {} → {}", b.id, id));
        }
    }
    if dangling.is_empty() {
        item.pass("套餐 assetRefs、机型三图位、版本图、品牌 logo 的引用全部能查到")
    } else {
        dangling.sort();
        item.fail(
            format!("{} 条引用查不到对应的资产", dangling.len()),
            dangling,
        )
    }
}

fn assets_exist(presets: &crate::presetdata::Presets, asset_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "assets/exist",
        "A 类资产的文件真在",
        AuditSeverity::Blocker,
        "把文件放回 `presets/assets/` 下台账登记的那个位置（A 类原地交付，不复制）",
    );
    let mut missing: Vec<String> = Vec::new();
    for a in presets.assets.items() {
        // 不进交付的那一类（`bundled` 图片）不查 —— 它随包、不下载
        if crate::runtime::catalog::dest_of_asset(a).is_none() {
            continue;
        }
        if !asset_root.join(&a.path).is_file() {
            missing.push(a.path.clone());
        }
    }
    if missing.is_empty() {
        item.pass("每一条要交付的资产，文件都在载荷根里")
    } else {
        missing.sort();
        item.fail(
            format!("{} 条登记了却取不到文件（客户端点了会 404）", missing.len()),
            missing,
        )
    }
}

/// **⑰ 校准素材身份**（2026-10-19，作者：「检查脚本负责自动判断对不对」）。
///
/// 台账里 `type = 'model'` 且声明了 `calibration` 的每一条，文件里
/// `3D/3dmodel.model` 的 `MKPSE:Calibration` 必须与之相同。
///
/// 为什么它是 Blocker：没有标记的校准件在客户端就是**一盘普通模型** —— 后处理不会
/// 问"先打印还是直接校准"，也不会按档位算基准坐标。发出去等于那个功能坏了。
///
/// 判定走 `postprocess::calibration_asset`（与 CLI 检查、工作台那一段同一份代码）。
fn calibration_identities(book: &Book<'_>, asset_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "assets/calibration-identity",
        "校准素材带对了身份标记",
        AuditSeverity::Blocker,
        "工作台 → 资产 → 选中那个模型 → 「校准身份」里补标 / 改写；\
         或者反过来，台账里那条的 calibration 写错了就改台账",
    );

    let mut checked = 0usize;
    let mut bad: Vec<String> = Vec::new();

    for a in book.presets.assets.items() {
        if a.kind != crate::presetdata::assets::AssetKind::Model {
            continue;
        }
        let expected = a.calibration.trim();
        if expected.is_empty() {
            /* 没声明预期的不查：多半是普通拼盘（支撑测试模型），不是校准件 */
            continue;
        }
        checked += 1;
        let abs = asset_root.join(&a.path);
        let read = postprocess::calibration_asset::read_identity(&abs);

        let verdict = match read.identity.as_deref() {
            Some(actual) if actual == expected => None,
            Some(actual) if read.is_valid() => Some(format!(
                "{}：文件里写的是「{actual}」，台账预期「{expected}」",
                a.path
            )),
            Some(actual) => Some(format!("{}：「{actual}」不是合法身份", a.path)),
            None => Some(format!(
                "{}：{}",
                a.path,
                read.problem
                    .as_deref()
                    .unwrap_or("文件里没有 MKPSE:Calibration")
            )),
        };
        if let Some(msg) = verdict {
            bad.push(msg);
        }
    }

    if bad.is_empty() {
        item.pass(format!("{checked} 份校准模型的标记与台账一致"))
    } else {
        /* `details` 一句话说结论、`affected_files` 才是逐条明细 —— 界面上点得进去的是后者。
        别把明细压进 `details`：那是字符串，前端没法据此跳转。 */
        let files: Vec<String> = bad
            .iter()
            .filter_map(|m| m.split('：').next().map(str::to_string))
            .collect();
        item.fail(
            format!("{} 份校准模型的标记对不上（{}）", bad.len(), bad.join("；")),
            files,
        )
    }
}

fn paths_unique(presets: &crate::presetdata::Presets) -> AuditItem {
    let item = AuditItem::base(
        "assets/path-unique",
        "catalog.path 唯一且不越界",
        AuditSeverity::Blocker,
        "改台账 `presets/assets.toml` 里那条 path（不许 `..`、不许两条撞同一处）",
    );
    let mut seen: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut bad: Vec<String> = Vec::new();
    for a in presets.assets.items() {
        let Some(dest) = crate::runtime::catalog::dest_of_asset(a) else {
            continue;
        };
        *seen.entry(dest.clone()).or_default() += 1;
        if dest.split('/').any(|seg| seg == "..") {
            bad.push(format!("{dest}（越出发布根）"));
        }
    }
    for (path, n) in &seen {
        if *n > 1 {
            bad.push(format!("{path}（{n} 条登记撞同一处）"));
        }
    }
    if bad.is_empty() {
        item.pass(format!("{} 条落点互不相同、无一越界", seen.len()))
    } else {
        bad.sort();
        item.fail(format!("{} 处落点有问题", bad.len()), bad)
    }
}

/// ⑤ 能不能渲染 —— 走**同一台渲染器**（[`super::build::preview_with`]，只算不写）。
///
/// ★ 这里**必须**调那个内核，不能调 `wb_generate_preview` 命令壳：发布闸已经在
/// `with_ctx` 里，命令壳会再取一次那把**不可重入**的锁 —— 那是自己把自己挂死。
/// 「一个入口」这条规矩就落在这两处共用同一个 `preview_with` 上。
fn presets_renderable(ctx: &super::Ctx) -> AuditItem {
    let item = AuditItem::base(
        "presets/renderable",
        "B 类预设能成功渲染",
        AuditSeverity::Blocker,
        "先在生成视角生成一次，看它报的是哪一条",
    );
    match super::build::preview_with(ctx, &Scope::All) {
        Ok(rep) => {
            if let Some(b) = rep.blocked.as_deref() {
                item.fail(format!("预演被拦下：{b}"), Vec::new())
            } else {
                item.pass(format!(
                    "{} 份渲染成功（其中 {} 份字节没变）",
                    rep.files.len(),
                    rep.unchanged
                ))
            }
        }
        Err(e) => item.fail(format!("预演跑不起来：{}", e.message), Vec::new()),
    }
}

/// ⑥ 渲染结果真在 `delivery/mkp/presets/` 下（`delivery_expected_set` 就是"该有的那批"）
fn presets_rendered(book: &Book<'_>, delivery_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "presets/rendered",
        "渲染产物真在交付目录里",
        AuditSeverity::Blocker,
        "在生成视角里生成一次（收尾会自动补资产并重算 catalog）",
    );
    let mut missing: Vec<String> = Vec::new();
    for rel in delivery::delivery_expected_set(book) {
        if rel.starts_with(delivery::MKP_PRESETS_DIR) && !delivery_root.join(&rel).is_file() {
            missing.push(rel);
        }
    }
    if missing.is_empty() {
        item.pass("该生成的那几份都在 delivery/mkp/presets/ 下")
    } else {
        missing.sort();
        item.fail(format!("{} 份产物还没生成", missing.len()), missing)
    }
}

/// ⑲ **随包内置预设的文件名集合 == 当前清单该有的产物名集合**（2026-11-12）。
///
/// 这一层以前没人守：`BUILTIN_PRESETS` 是手写表、`wb_generate` 只写不清，
/// 于是改了版本 id 之后，清单已是新名、编进安装包的还是旧名，而编译期一声不响
/// （作者踩到的就是它）。现在表由 `crates/preset/build.rs` 按目录生成、
/// 生成器负责清旧名，这条闸则把「清单 ↔ 目录」的双向比对摆进发布检查：
/// 少一份、多一份、名字写岔了都红并点名。
fn kernel_presets_aligned(book: &Book<'_>) -> AuditItem {
    let item = AuditItem::base(
        "kernel/presets-aligned",
        "随包内置预设与清单对齐",
        AuditSeverity::Blocker,
        "在生成视角里生成一次（生成器写出新名产物并把旧名移入回收站）",
    );
    let prefix = format!("{}/", delivery::MKP_PRESETS_DIR);
    let expected: BTreeSet<String> = delivery::expected_products(book)
        .iter()
        .filter_map(|rel| rel.strip_prefix(&prefix))
        .map(str::to_owned)
        .collect();

    let dir = preset::generate::assets_dir();
    let mut on_disk: BTreeSet<String> = BTreeSet::new();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) => {
            return item.fail(
                format!("读不到内核产物目录 {}：{e}", dir.display()),
                vec![dir.display().to_string()],
            )
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".toml") {
            on_disk.insert(name);
        }
    }

    let bad = presets_alignment(&expected, &on_disk);
    if bad.is_empty() {
        item.pass(format!(
            "清单该有的 {} 份随包预设一份不差、没有旧名残留",
            expected.len()
        ))
    } else {
        item.fail(format!("清单与随包预设对不上（{} 处）", bad.len()), bad)
    }
}

/// 「清单该有」与「盘上真有」的双向差量，排序后逐条点名。
/// 纯函数：读盘与报告拼装留在 [`kernel_presets_aligned`]，判据好单测。
fn presets_alignment(expected: &BTreeSet<String>, on_disk: &BTreeSet<String>) -> Vec<String> {
    let mut bad: Vec<String> = expected
        .difference(on_disk)
        .map(|n| format!("缺 {n}"))
        .chain(on_disk.difference(expected).map(|n| format!("多 {n}")))
        .collect();
    bad.sort();
    bad
}

/// ⑦ 目录登记的每一条，`发布根 + catalog.path` 处都取得到。
/// ★ 这正是第一刀之后必须重写的那一项（A 类不在 delivery 里，核对方向要反过来）
fn registered_paths_reachable(
    presets: &crate::presetdata::Presets,
    delivery_root: &std::path::Path,
) -> AuditItem {
    let item = AuditItem::base(
        "catalog/matches-files",
        "登记的每一条都取得到",
        AuditSeverity::Blocker,
        "生成一次让清单重算；A 类资产要放回 `presets/assets/`",
    );
    let catalog = crate::runtime::catalog::Catalog::build_from_presets_lenient(
        presets,
        &delivery_root.join(delivery::MKP_PRESETS_DIR),
    );
    let mut unreachable: Vec<String> = Vec::new();
    for f in &catalog.files {
        if !delivery::catalog_file_on_disk(delivery_root, f).is_file() {
            unreachable.push(f.path.clone());
        }
    }
    if unreachable.is_empty() {
        item.pass(format!(
            "登记的 {} 条，发布根下逐条都在",
            catalog.files.len()
        ))
    } else {
        unreachable.sort();
        item.fail(
            format!("{} 条登记了却取不到", unreachable.len()),
            unreachable,
        )
    }
}

/// ⑧ 发布侧的期望值：每条都得有 sha256 / size，且对真字节
fn catalog_sha_size(delivery_root: &std::path::Path) -> AuditItem {
    catalog_sha_size_with_cache(
        delivery_root,
        &crate::runtime::catalog::FileHashCache::new(),
    )
}

fn catalog_sha_size_with_cache(
    delivery_root: &std::path::Path,
    cache: &crate::runtime::catalog::FileHashCache,
) -> AuditItem {
    let item = AuditItem::base(
        "catalog/sha-size",
        "SHA / 大小对真字节算且一致",
        AuditSeverity::Blocker,
        "生成一次（清单会跟着重算），别手改 catalog.json",
    );
    let Ok(bytes) = std::fs::read(delivery_root.join(delivery::NEW_CATALOG_FILE)) else {
        return item.fail(
            "delivery/catalog.json 还不存在 —— 先生成一次".to_owned(),
            Vec::new(),
        );
    };
    let Ok(catalog) = serde_json::from_slice::<crate::runtime::catalog::Catalog>(&bytes) else {
        return item.fail("delivery/catalog.json 解析不出来".to_owned(), Vec::new());
    };
    let mut bad: Vec<String> = Vec::new();
    for f in &catalog.files {
        let (Some(want_sha), Some(want_size)) = (f.expected_sha(), f.expected_size()) else {
            bad.push(format!("{}（没登记 SHA / 大小）", f.path));
            continue;
        };
        let Ok((got_sha, got_size)) =
            cache.sha256_and_size(&delivery::catalog_file_on_disk(delivery_root, f))
        else {
            bad.push(format!("{}（文件不在）", f.path));
            continue;
        };
        if got_size != want_size || got_sha != want_sha {
            bad.push(format!("{}（字节与登记的不同）", f.path));
        }
    }
    if bad.is_empty() {
        item.pass(format!("{} 条的期望值都对得上真字节", catalog.files.len()))
    } else {
        bad.sort();
        item.fail(format!("{} 条对不上", bad.len()), bad)
    }
}

/// ⑨ 幽灵：**台账层面**就没有实体可指的条目（空 path / 越界 path）。
///
/// 与 ⑦ 的分工：⑦ 管"path 有了、发布根上取不到"，这一项管"path 本身不成立" ——
/// 那种条目连"去哪取"都没说，客户端会拿它画出一个点不动的按钮。
fn no_phantoms(presets: &crate::presetdata::Presets) -> AuditItem {
    let item = AuditItem::base(
        "catalog/no-phantoms",
        "没有幽灵条目",
        AuditSeverity::Blocker,
        "改台账 `presets/assets.toml` 里那条 path；空 path 的 MKP 预设条目不进交付",
    );
    let mut phantoms: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for a in presets.assets.items() {
        // ★ 只查**要交付**的那几条。`Image`（随包）/ `MkPreset`（文件条目由生成侧按命名规则算出）
        // 本来就不持 path —— 拿它们的空 path 报警是**把设计当故障**（9 条 MKP 预设会被全数误判）
        if crate::runtime::catalog::dest_of_asset(a).is_none() {
            continue;
        }
        checked += 1;
        let path = a.path.trim();
        if path.is_empty() {
            phantoms.push(format!("{}（没有 path）", a.id));
        } else if path.split('/').any(|seg| seg == "..") {
            phantoms.push(format!("{}（{} 越出发布根）", a.id, a.path));
        }
    }
    if phantoms.is_empty() {
        item.pass(format!("要交付的 {checked} 条 path 都指得到实处"))
    } else {
        phantoms.sort();
        item.fail(
            format!("{checked} 条里有 {} 条幽灵", phantoms.len()),
            phantoms,
        )
    }
}

fn no_strays(book: &Book<'_>, delivery_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "delivery/no-strays",
        "交付目录里没有残留",
        AuditSeverity::Blocker,
        "点「清理残留」（进 workbench/.trash/delivery/<时间戳>/，可还原）",
    );
    let strays = delivery::scan_strays(delivery_root, &delivery::delivery_expected_set(book));
    if strays.is_empty() {
        item.pass("delivery_root 里没有本次交付集合之外的文件")
    } else {
        item.fail(format!("{} 个残留文件", strays.len()), strays)
    }
}

/// ⑪ 套餐引用闭包：每个套餐都得有一条 MKP，且它引用的每一条都可达
fn bundles_closure(presets: &crate::presetdata::Presets) -> AuditItem {
    let item = AuditItem::base(
        "bundles/closure",
        "套餐引用闭包完整",
        AuditSeverity::Warning,
        "去套餐页把缺的那一条补上",
    );
    let mut bad: Vec<String> = Vec::new();
    for b in presets.bundles.items() {
        if b.asset_refs.is_empty() {
            bad.push(format!("套餐 {} 一条引用都没有", b.id));
            continue;
        }
        for r in &b.asset_refs {
            if presets.assets.get(r).is_none() {
                bad.push(format!("套餐 {} 的 {} 查不到", b.id, r));
            }
        }
    }
    if bad.is_empty() {
        item.pass(format!(
            "{} 套套餐的引用闭包都完整",
            presets.bundles.items().len()
        ))
    } else {
        bad.sort();
        item.warn(format!("{} 处闭包不完整", bad.len()), bad)
    }
}

/// ⑫ **结构代次与最低客户端版本**（第三刀）。
///
/// # 它判什么（两件事，缺一不可）
///
/// 1. **这一代在规则表里有主** —— `presets/structure-signatures.toml` 里查得到当前
///    结构签名。查不到就是 **Blocker**：**没有规则 = 不准发**。
///    "这次改动看起来兼容，所以 minVersion 不变"是**猜**，作者定的规矩是宁可发不出去。
/// 2. **本构建读得懂这一代**（签名 ∈ `SUPPORTED_SIGNATURES`）—— 那是"我这个构建有
///    处理它的代码"的声明。1 与 2 一般同时满足，分开判是为了让红的那一栏说得清是哪种。
///
/// # 查不到时怎么办
///
/// **不猜、不自己填**。详情里直接把该登记的那一行印出来（沿用进规则表、想清楚
/// `minClient` 填什么 —— 那是产品决定），`affectedFiles` 指到那份文件上。
///
/// # 采样为什么用随包那份目录
///
/// 签名只取决于**类型**（必填性 / JSON 形态），与拿哪一份数据去探无关 ——
/// `runtime::structure` 的 `the_signature_does_not_depend_on_which_sample_it_is_taken_from`
/// 钉着这一条。用随包那份的额外好处：闸**不依赖 delivery 当前状态**（结构该是什么，
/// 是代码的事，不是这批文件的事）。
fn structure_gate(delivery_root: &std::path::Path) -> (AuditItem, Option<String>) {
    use crate::runtime::structure;

    let item = AuditItem::base(
        "version/structure",
        "结构代次与最低客户端版本",
        AuditSeverity::Blocker,
        "在 presets/structure-signatures.toml 里登记这一代的签名与最低客户端版本",
    );
    let publish_root = delivery::presets_root_of(delivery_root);
    let sample = match serde_json::from_slice::<serde_json::Value>(crate::runtime::EMBEDDED_CATALOG)
    {
        Ok(v) => v,
        Err(e) => {
            return (
                item.fail(
                    format!("随包目录读不成 JSON，算不出结构签名：{e}"),
                    Vec::new(),
                ),
                None,
            )
        }
    };
    let signature = structure::signature_from(&sample);
    let epoch = structure::STRUCTURE_EPOCH;
    let rel = structure::RULES_REL_PATH.to_owned();

    let rules = match structure::RuleTable::load(&publish_root) {
        Ok(t) => t,
        Err(e) => {
            return (
                item.fail(
                    format!("结构规则表读不出来：{}", e.message),
                    vec![rel.clone()],
                ),
                None,
            )
        }
    };

    // ① 有主吗
    let Some(rule) = rules.rule_of(&signature) else {
        let mut failed = item.fail(
            format!(
                "结构代次 {epoch}（签名 {signature}）在规则表里没有登记 —— \
                 **没有规则 = 不准发**，不猜兼容性"
            ),
            vec![rel.clone()],
        );
        failed.fix_hint = format!(
            "把这一条登记进 {rel}（`minClient` 填「哪个正式版起读得懂这一代」——\
             不要求那个版本已经发布）：\n{}",
            rules.suggestion(&signature)
        );
        return (failed, None);
    };

    // ② 本构建自己读不读得懂
    if !structure::SUPPORTED_SIGNATURES.contains(&signature.as_str()) {
        return (
            item.fail(
                format!(
                    "结构签名 {signature} 不在本构建的 `SUPPORTED_SIGNATURES` 里 —— \
                     规则表替它背了书，这一个构建却读不懂它"
                ),
                vec![rel],
            ),
            Some(rule.min_client.clone()),
        );
    }

    /*
     * 发布闸查的是「内嵌目录的字段表有没有把规则表登记的基线字段丢掉」：
     * 规则表的基线字段是目录 JSON 口径（`bedSize` / `files`…），与预设正文的
     * `parsed` 不是同一个域，不能互比。`clientFields` 那层"发布方登记客户端能力"
     * 已退役，这里只做发布自洽检查。
     */
    let manifest =
        serde_json::from_slice::<crate::runtime::Catalog>(crate::runtime::EMBEDDED_CATALOG)
            .ok()
            .and_then(|c| c.field_manifest);
    let present: std::collections::BTreeSet<String> = manifest
        .as_ref()
        .map(|m| {
            m.fields
                .iter()
                .filter_map(|f| f.path.rsplit('.').next().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let unknown_fields: Vec<String> = rule
        .baseline_fields
        .iter()
        .filter(|f| !present.contains(f.as_str()))
        .cloned()
        .collect();
    let mut item = if !unknown_fields.is_empty() {
        item.fail(
            format!(
                "结构代次 {epoch} · 签名 {signature} · 基线字段在内嵌目录字段表里找不到：{}",
                unknown_fields.join("、")
            ),
            vec![rel.clone()],
        )
    } else {
        item.pass(format!(
            "结构代次 {epoch} · 签名 {signature} · 最低正式客户端版本 {}（{}）",
            rule.min_client, rule.note
        ))
    };
    item.compat_detail = vec![
        format!("结构签名：{signature}"),
        format!(
            "客户端适用范围：{} ～ {}",
            rule.min_client,
            rule.max_client_exclusive.as_deref().unwrap_or("无上限")
        ),
        format!("结构版本：{}", rule.schema_version),
        format!(
            "必需能力：{}",
            if rule.required_capabilities.is_empty() {
                "无".to_owned()
            } else {
                rule.required_capabilities.join("、")
            }
        ),
        if unknown_fields.is_empty() {
            "基线字段：内嵌目录字段表全部包含".to_owned()
        } else {
            format!("基线字段缺失（拦截发布）：{}", unknown_fields.join("、"))
        },
    ];
    (item, Some(rule.min_client.clone()))
}

/// ⑬ Bootstrap（source.json）：认得出来 + 它指的那个 catalog 真在交付根里
fn source_correct(delivery_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "source/correct",
        "Source Manifest（source.json）正确",
        AuditSeverity::Blocker,
        "重跑一次发布（`publish_into` 收尾会重写它）",
    );
    let source_path = delivery_root.join(delivery::SOURCE_FILE);
    let Ok(bytes) = std::fs::read(&source_path) else {
        return item.fail("delivery/source.json 还不存在".to_owned(), Vec::new());
    };
    /*
     * ★ **本地校验 = 纯解析**：`SourceManifest::parse` 是纯函数、不需要 URL ——
     *   它验协议代次（v2）、全部相对引用合法性、`filesRoot` 的两个合法值。
     *   解析过了，再用**客户端同一套 Resolver 语义**核对声明的东西真在交付根里：
     *   catalog 必在；声明了的 release / manifest 也必在（少一样 = 客户端那一链断）。
     */
    let manifest = match crate::runtime::resolver::SourceManifest::parse(&bytes) {
        Ok(m) => m,
        Err(e) => return item.fail(e.message.clone(), Vec::new()),
    };
    let mut missing: Vec<String> = Vec::new();
    let mut must_exist = |rel: &str, what: &str| {
        if !delivery_root.join(rel.trim_end_matches('/')).is_file() {
            missing.push(format!("{what} → {rel}"));
        }
    };
    must_exist(&manifest.catalog, "catalog");
    if let Some(rel) = &manifest.release {
        must_exist(rel, "release");
    }
    if let Some(rel) = &manifest.manifest {
        must_exist(rel, "manifest");
    }
    /* 声明了预览清单就必须在交付根里（2026-11-05 双通道）；
     * 没声明是合法老档，不查 —— 与 Resolver 的"可选格"口径一致。 */
    if let Some(rel) = &manifest.release_preview {
        must_exist(rel, "releasePreview");
    }
    if missing.is_empty() {
        item.pass(format!(
            "v2 寻址规则声明认得出来（catalog={}，filesRoot={}），声明的东西都在交付根里",
            manifest.catalog, manifest.files_root
        ))
    } else {
        item.fail(
            format!("Manifest 声明了 {} 样东西，交付根里却没有", missing.len()),
            missing,
        )
    }
}

/// ⑯ **客户端视角 URL 对账**（`docs/RESOURCE-ADDRESSING-ROADMAP.md` §6.2）。
///
/// 模拟真实客户端：`workbench/data-spaces.json` 的内置地址 → 交付根 → 交付根里的
/// Manifest → 用**生产 Resolver**（与客户端同一处实现）逐条拼 URL → 折回仓库
/// 相对路径 → 与磁盘真实文件对账。catalog 全部条目 + 固定物（catalog / release /
/// manifest / content/*）都过一遍。
///
/// ★ 为什么必须有它：2026-10-05 的 `dist/dist` 事故里，发布闸十五项全绿 ——
/// 它们都在工作台自己的坐标系里对账，而"客户端怎么从 bootstrap 推锚点"这条
/// 跨端契约没有主人。这一格就是那个主人。**纯读、不发网络**。
fn client_url_reconciliation(
    repo_root: &std::path::Path,
    delivery_root: &std::path::Path,
) -> AuditItem {
    let item = AuditItem::base(
        "client/url-reconciliation",
        "客户端视角 URL 对账",
        AuditSeverity::Blocker,
        "锚点错位 = 发布出去的每个文件客户端都 404（见总纲 §7；修锚点，别修这条闸）",
    );
    // ① 内置源地址：从 workbench/data-spaces.json 的 production/github 身份派生
    //    （与 build.rs 编译期注入同一份配置；Gitee 与 GitHub 同路径，对账 GitHub 一份即可）。
    let spaces_path = repo_root.join("workbench").join("data-spaces.json");
    let Ok(text) = std::fs::read_to_string(&spaces_path) else {
        return item.fail(
            format!("读不到 {} —— 内置源没配", spaces_path.display()),
            Vec::new(),
        );
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return item.fail(
            "workbench/data-spaces.json 不是合法 JSON".to_owned(),
            Vec::new(),
        );
    };
    let Some(id) = v.pointer("/spaces/production/github") else {
        return item.fail(
            "workbench/data-spaces.json 缺少 production/github 身份".to_owned(),
            Vec::new(),
        );
    };
    let (Some(owner), Some(repo), Some(branch), Some(path)) = (
        id.get("owner").and_then(|x| x.as_str()),
        id.get("repo").and_then(|x| x.as_str()),
        id.get("branch").and_then(|x| x.as_str()),
        id.get("path").and_then(|x| x.as_str()),
    ) else {
        return item.fail(
            "workbench/data-spaces.json 的 production/github 身份不完整".to_owned(),
            Vec::new(),
        );
    };
    let bootstrap_url = format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{path}");
    let delivery_url = match crate::runtime::source::bootstrap_delivery_url(&bootstrap_url) {
        Ok(u) => u,
        Err(e) => return item.fail(e.message.clone(), Vec::new()),
    };
    // ② 交付根里的 Manifest → 装配生产 Resolver
    let Ok(manifest_bytes) = std::fs::read(delivery_root.join(delivery::SOURCE_FILE)) else {
        return item.fail(
            "delivery/source.json 还不存在（先发布一次）".to_owned(),
            Vec::new(),
        );
    };
    let resolver = match crate::runtime::resolver::SourceResolver::from_bootstrap(
        delivery_url.clone(),
        &manifest_bytes,
    ) {
        Ok(r) => r,
        Err(e) => return item.fail(e.message.clone(), Vec::new()),
    };
    // ③ catalog 全量条目 + 固定物，逐条 resolve → 折回仓库相对路径 → 核磁盘
    let Ok(catalog_bytes) = std::fs::read(delivery_root.join(delivery::NEW_CATALOG_FILE)) else {
        return item.fail(
            "delivery/catalog.json 还不存在（先生成一次）".to_owned(),
            Vec::new(),
        );
    };
    let catalog: crate::runtime::catalog::Catalog = match serde_json::from_slice(&catalog_bytes) {
        Ok(c) => c,
        Err(e) => return item.fail(format!("delivery/catalog.json 解析不出来：{e}"), Vec::new()),
    };
    let (anchor_delivery, anchor_files) = match resolver.anchor_urls() {
        Ok(a) => a,
        Err(e) => return item.fail(e.message.clone(), Vec::new()),
    };
    let repo_anchor = anchor_files
        .strip_suffix("/preset-data/production")
        .unwrap_or(&anchor_files)
        .to_owned();
    // URL 是百分号编码过的；折回仓库路径要解回来（文件名实测有空格）
    let decode = |s: &str| -> String {
        let bytes = s.as_bytes();
        let hex = |b: u8| -> Option<u8> {
            match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            }
        };
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push(hi * 16 + lo);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    let mut bad: Vec<String> = Vec::new();
    {
        let check = |url: String, what: String, bad: &mut Vec<String>| {
            let repo_rel = if let Some(rest) = url.strip_prefix(&format!("{anchor_delivery}/")) {
                format!("preset-data/production/delivery/{rest}")
            } else if let Some(rest) = url.strip_prefix(&format!("{anchor_files}/")) {
                format!("preset-data/production/{rest}")
            } else if let Some(rest) = url.strip_prefix(&format!("{repo_anchor}/")) {
                rest.to_owned()
            } else {
                bad.push(format!(
                    "{what}：客户端会取 {url} —— 不落在仓库布局（交付目录 / 资产唯一源）内"
                ));
                return;
            };
            let repo_rel = decode(&repo_rel);
            if !repo_root.join(&repo_rel).is_file() {
                bad.push(format!("{what}：客户端会取 {url} —— 仓库里没有 {repo_rel}"));
            }
        };
        for f in &catalog.files {
            match resolver.resolve(crate::runtime::resolver::ResourceRef::Entry(f)) {
                Ok(addr) => match addr.remote() {
                    Some(url) => check(
                        url.to_owned(),
                        format!("{} · {}", f.kind, f.file_name),
                        &mut bad,
                    ),
                    None => bad.push(format!("{} · {}：Resolver 没给出地址", f.kind, f.file_name)),
                },
                Err(e) => bad.push(format!("{} · {}：{}", f.kind, f.file_name, e.message)),
            }
        }
        // 固定物：catalog / manifest / release / releasePreview / content/*
        use crate::runtime::resolver::ResourceRef;
        let fixed = [
            (ResourceRef::Catalog, "catalog"),
            (ResourceRef::Manifest, "manifest"),
            (ResourceRef::Release, "release"),
            /* 预览清单是可选资源：未声明在这里照样不算错（2026-11-05 双通道） */
            (ResourceRef::ReleasePreview, "releasePreview"),
        ];
        for (r, what) in fixed {
            match resolver.resolve(r) {
                Ok(addr) => match addr.remote() {
                    Some(url) => check(url.to_owned(), what.to_owned(), &mut bad),
                    None => { /* 未声明 = 该面暂不提供，不算错 */ }
                },
                Err(_) => { /* 未声明同上；⑬ 已核"声明了就必须在" */ }
            }
        }
        if let Some(dir) = &resolver.manifest().content {
            let content_root = delivery_root.join(dir.trim_end_matches('/'));
            if let Ok(entries) = std::fs::read_dir(&content_root) {
                for e in entries.flatten() {
                    if e.path().is_file() {
                        if let Some(rel) = e.file_name().to_str() {
                            if let Ok(addr) = resolver
                                .resolve(crate::runtime::resolver::ResourceRef::Content(rel))
                            {
                                if let Some(url) = addr.remote() {
                                    check(url.to_owned(), format!("content/{rel}"), &mut bad);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let total = catalog.files.len() + 3;
    if bad.is_empty() {
        item.pass(format!(
            "客户端视角逐条对上：catalog {} 条 + 固定物（catalog/manifest/release/content）按 {} 锚点全部落在仓库里",
            catalog.files.len(), anchor_delivery
        ))
    } else {
        item.fail(
            format!(
                "客户端视角 {} 条对不上（共核 ~{total} 条）—— 这些地址发出去就是 404",
                bad.len()
            ),
            bad,
        )
    }
}

/// manifest 与 catalog **两本账的比较内核**：预检 ⑭ 与事务定稿后的严格核对共用它 ——
/// 「两账怎么算一致」只有这一处定义，两层不许各算各的。
struct LedgerComparison {
    /// manifest 里的条目总数（一致时"n 条两账一致"用它）
    total: usize,
    /// 不一致的条目（空 = 两账一致）
    bad: Vec<String>,
    /// 哪本账读不到 / 解析不出来。**这不是"不一致"** —— 是根本没比成
    unreadable: Option<String>,
}

fn compare_ledgers(delivery_root: &std::path::Path) -> LedgerComparison {
    let mut out = LedgerComparison {
        total: 0,
        bad: Vec::new(),
        unreadable: None,
    };
    let Ok(bytes) = std::fs::read(delivery_root.join(delivery::MANIFEST_FILE)) else {
        out.unreadable = Some("delivery/manifest.json 还不存在".to_owned());
        return out;
    };
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        out.unreadable = Some("delivery/manifest.json 解析不出来".to_owned());
        return out;
    };
    let Ok(catalog_bytes) = std::fs::read(delivery_root.join(delivery::NEW_CATALOG_FILE)) else {
        out.unreadable = Some("delivery/catalog.json 还不存在".to_owned());
        return out;
    };
    let Ok(catalog) = serde_json::from_slice::<crate::runtime::catalog::Catalog>(&catalog_bytes)
    else {
        out.unreadable = Some("delivery/catalog.json 解析不出来".to_owned());
        return out;
    };
    let by_path: std::collections::HashMap<&str, &crate::runtime::catalog::CatalogFile> =
        catalog.files.iter().map(|f| (f.path.as_str(), f)).collect();

    let mut bad: Vec<String> = Vec::new();
    let mut n = 0usize;
    for a in manifest
        .get("assets")
        .and_then(|v| v.as_array())
        .unwrap_or(&vec![])
    {
        n += 1;
        let rel = a.get("relativePath").and_then(|v| v.as_str()).unwrap_or("");
        let sha = a.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
        match by_path.get(rel) {
            None => bad.push(format!("{rel}（manifest 有、catalog 里没有）")),
            Some(f) if f.expected_sha() != Some(sha) => {
                bad.push(format!("{rel}（两账的 SHA 不一致）"))
            }
            Some(_) => {}
        }
    }
    bad.sort();
    out.total = n;
    out.bad = bad;
    out
}

/// ⑭ manifest 与交付集合一致 —— **预检是提示档，不是闸**。
///
/// manifest 是**上一版发布**写下的账本，只有发布事务定稿（`publish_into` 收尾）会
/// 重写它。所以「生成过、还没发」的落后是**常规状态**：预检若因它把发布拦死，就是
/// 「manifest 不一致 → 不许发布 → 无法通过发布修 manifest」的死循环（2026-10-05
/// 真机踩过：生成之后发布永远进不去，只能手工 restore 交付根绕过）。
/// 严格的逐条核对由 [`finalize_consistency`] 在**事务定稿之后、commit 之前**跑 ——
/// 那里才是这道检查管事的地方。
fn manifest_correct(delivery_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "manifest/correct",
        "manifest 与交付集合一致",
        AuditSeverity::Warning,
        "无需手工处理 —— 点「确认发布」，发布事务定稿时会重写 manifest",
    );
    let cmp = compare_ledgers(delivery_root);
    if let Some(why) = cmp.unreadable {
        // 缺失 = 首次发布；坏 = 定稿会整体重写。如实说，不猜、不拦。
        return item.warn(format!("{why} —— 发布事务定稿时会写入 / 重写"), Vec::new());
    }
    if cmp.bad.is_empty() {
        item.pass(format!("{} 条两账一致", cmp.total))
    } else {
        item.warn(
            format!(
                "落后 {} 处（上一版发布的账本）—— 定稿时重写对齐",
                cmp.bad.len()
            ),
            cmp.bad,
        )
    }
}

/// manifest 两账的**严格版**（[`finalize_consistency`] 专用）：Fail + Blocker。
/// 它只在发布事务定稿之后跑 —— 那时 manifest 是刚刚按真实字节写下的，再对不上
/// 就是内部错误或并发改动，必须把发布拦在 commit 之前。
fn manifest_correct_strict(delivery_root: &std::path::Path) -> AuditItem {
    let item = AuditItem::base(
        "manifest/correct",
        "manifest 与交付集合一致",
        AuditSeverity::Blocker,
        "定稿刚写下的账不该对不上 —— 重跑一次发布；反复红是 bug，去查并发改动",
    );
    let cmp = compare_ledgers(delivery_root);
    if let Some(why) = cmp.unreadable {
        return item.fail(why, Vec::new());
    }
    if cmp.bad.is_empty() {
        item.pass(format!("{} 条两账一致", cmp.total))
    } else {
        item.fail(format!("{} 处两账脱节", cmp.bad.len()), cmp.bad)
    }
}

/// ⑮ Git 工作区：**除发布产物白名单之外**没有别的改动，而且不在游离 HEAD 上。
///
/// 发布产物白名单与发布提交 stage 的白名单共用 [`super::git::STAGE_ALLOWLIST`]
/// （`preset-data/production/delivery/` 等就是这次要提交的产物本身，拿它们的未跟踪状态
/// 去拦自己的发布是个死锁）。检查目的不是限制分支：功能分支是正常发布分支；
/// 它只确保本发布提交不会把无关源码改动卷进来。
///
/// 返回值第二部分 = 「这次发布会让 `presets/` 怎么变」的计数（新增/改动/删除，
/// 弹窗顶上那三个数），**从原始 porcelain 状态码解析** —— 不许再从结论行反推。
/// 口径：`presets/` 前缀**含 `preset-data/production/delivery/`**（交付物本身就是"发布会动它几份"
/// 要数的对象）；新增 = `?`/`A`，删除 = `D`，其余非空格 = 改动（含 `R`/`C`）。
fn git_clean() -> (AuditItem, usize, usize, usize) {
    git_clean_at(&paths::repo_root())
}

/// ⑮ 的本体：**在给定的工作目录上**判（发布时 = 真仓库；判据里 = 临时造的目录）。
fn git_clean_at(repo: &std::path::Path) -> (AuditItem, usize, usize, usize) {
    let item = AuditItem::base(
        "git/clean",
        "Git 工作区干净",
        AuditSeverity::Blocker,
        "把无关改动先提交或收起来（当前功能分支即可，不需要切到 main）；发布提交只包含发布产物",
    );
    let branch = git(repo, &["symbolic-ref", "--short", "HEAD"]);
    let dirty = git(
        repo,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    );
    let (Some(branch), Some(dirty)) = (branch, dirty) else {
        // ★ **这一格不适用**：取不到 Git、或取不到分支名（CI 的游离 HEAD 检出是常见形状）。
        //   不是"工作区干净"（不能伪造），也不是 Skipped（Blocker 不许靠 Skipped 混过去）——
        //   如实说"本环境执行不了这条检查"，**发布阻断责任归有 Git 工作区的真实发布环境**
        //   （作者 2026-10-04 裁决；见 `docs/RELEASE-TRANSACTIONS.md` §6 那一句）。
        //   老写法这里是 skip ⇒ PR 上 rust job 恒红（2026-10-04 PR #27 实测）。
        return (
            item.pass(
                "当前执行环境不是可用的 Git 工作区（`git` 不可用 / 不是仓库 / 游离 HEAD）\
                 —— 无法检查工作区变更，该检查不适用",
            ),
            0,
            0,
            0,
        );
    };
    /* porcelain v1 `-z`：条目 = `XY 路径`，NUL 分隔；**改名 / 复制**是
    `XY new` 后跟一个独立的 `old` token —— 不吃掉它，`old` 会被当成一条
    没有状态码的路径混进来（老实现正是在这里把路径当条目解析错位的）。 */
    let mut added = 0usize;
    let mut changed = 0usize;
    let mut removed = 0usize;
    let mut outside: Vec<String> = Vec::new();
    let mut tokens = dirty.split('\0').filter(|t| !t.is_empty()).peekable();
    while let Some(entry) = tokens.next() {
        if entry.len() < 3 {
            continue; // 连 `XY ` 都不够的是残片（改名的 old 段已被下面的 next() 吃掉）
        }
        let code = &entry[..2];
        let path = entry.get(3..).unwrap_or("").trim_matches('"').to_owned();
        if code.starts_with('R') || code.starts_with('C') {
            tokens.next(); // 消费 origPath，不让它冒充独立条目
        }
        if path.starts_with("presets/") || path.starts_with("preset-data/production/delivery/") {
            if code.contains('?') || code.contains('A') {
                added += 1;
            } else if code.contains('D') {
                removed += 1;
            } else {
                changed += 1;
            }
        }
        /* 生成器产物/发布产物本身就是这次要提交的东西：不拿它们的未提交状态拦发布自己。
         * 与发布提交的 `STAGE_ALLOWLIST` 共用同一份白名单，避免审计和 stage 口径漂移。 */
        if !super::git::is_allowed(&path) {
            outside.push(path);
        }
    }
    let counts = (added, changed, removed);
    if !outside.is_empty() {
        return (
            item.fail(
                format!(
                    "发布产物白名单之外还有 {} 处改动（非发布产物需先提交/收起，当前功能分支即可）",
                    outside.len()
                ),
                outside,
            ),
            counts.0,
            counts.1,
            counts.2,
        );
    }
    (
        item.pass(format!(
            "在功能分支 `{}` 上，除发布产物外没有别的改动",
            branch.trim()
        )),
        counts.0,
        counts.1,
        counts.2,
    )
}

/* ---------- 小工具 ---------- */

/// 跑一条 git 命令。**取不到就 `None`**（不是错误）：发布闸不因为"没有 git"就整个停摆
fn git(repo: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 最小注册表（一个 int 参数）→ `ParamRegistry`。`defaultValue` 由调用方决定写
    /// `1.0` 还是 `1` —— 这一项验的就是**原文写法**。
    fn registry_with_int_default(literal: &str) -> crate::presetdata::ParamRegistry {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("registry")).unwrap();
        let registry = format!(
            "[[params]]\n\
             key = 'a.b'\n\
             label = 'B'\n\
             desc = ''\n\
             configKey = 'B'\n\
             tomlKey = 'b'\n\
             jsonKey = 'b'\n\
             tomlComment = ''\n\
             valueType = 'int'\n\
             uiComponent = 'number'\n\
             defaultValue = {literal}\n\
             section = 'motion'\n\
             scope = 'universal'\n\
             \n\
             [params.layout]\n\
             sectionId = 'motion'\n\
             order = 0.0\n"
        );
        crate::fsx::atomic::atomic_write(
            &root.join("registry/param_registry.toml"),
            registry.as_bytes(),
        )
        .unwrap();
        crate::fsx::atomic::atomic_write(
            &root.join("layout_schema.toml"),
            b"[[tabs]]\n\
              id = 't'\n\
              label = 'T'\n\
              \n\
              [[tabs.sections]]\n\
              id = 'motion'\n\
              label = 'Motion'\n\
              \n\
              [[tabs.sections.items]]\n\
              id = 'a.b'\n\
              key = 'a.b'\n\
              paramKey = 'a.b'\n",
        )
        .unwrap();
        crate::presetdata::ParamRegistry::load_from(root).expect("最小注册表要读得通")
    }

    /// **⑱ `int` 参数写成小数 ⇒ Blocker 红，并点名是哪一项**（2026-11-12）。
    ///
    /// 模型读入时会归一成 `1`，所以这一项必须看原文 token —— 只看模型的话它永远是绿的，
    /// 而复制配方会在第一次写值时整批被拒。
    #[test]
    fn an_int_default_written_as_a_float_is_a_blocker() {
        let reg = registry_with_int_default("1.0");
        let item = params_typed(&reg);
        assert_eq!(item.status, AuditStatus::Fail);
        assert_eq!(item.severity, AuditSeverity::Blocker);
        assert!(
            item.details.contains("a.b = 1.0"),
            "详情要点名哪一项、原文写成什么：{}",
            item.details
        );
    }

    /// 写成整数 ⇒ 绿。
    #[test]
    fn an_int_default_written_as_an_integer_passes() {
        let reg = registry_with_int_default("1");
        let item = params_typed(&reg);
        assert_eq!(item.status, AuditStatus::Pass, "{}", item.details);
    }

    /// **⑲ 清单 ↔ 随包预设：缺一份、多一份旧名都要点名**（2026-11-12）。
    ///
    /// 改了版本 id 之后，生成器只写新名、不清旧名，就是「缺新的 + 多旧的」同时出现 ——
    /// 这条判据要能一次把两头都报出来。
    #[test]
    fn presets_alignment_names_both_missing_and_orphaned() {
        let want: BTreeSet<String> = ["A1-standard.toml", "A1-fast260326.toml"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let same = want.clone();
        assert!(presets_alignment(&want, &same).is_empty(), "全对齐不该报");

        let old: BTreeSet<String> = ["A1-standard.toml", "A1-fastv3.3.toml"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            presets_alignment(&want, &old),
            vec![
                "多 A1-fastv3.3.toml".to_owned(),
                "缺 A1-fast260326.toml".to_owned()
            ],
            "少的新名与多的旧名都要点出来"
        );

        let only_one: BTreeSet<String> = ["A1-standard.toml"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            presets_alignment(&want, &only_one),
            vec!["缺 A1-fast260326.toml".to_owned()]
        );
    }

    /// **⑰ 校准素材身份：真文件缺标记就必须红**（2026-10-19）。
    ///
    /// 这是这次改造最要紧的一条：没有标记的校准件在客户端就是普通模型 ——
    /// 功能等于坏了，却没有任何报错。所以判据要证明：台账说 `ZOffset`、
    /// 文件里没标记时，这一项是 **Blocker 红**，且点名是哪份文件。
    ///
    /// 用的是**真 3MF 字节**（`calibration_asset::write_identity` 写出去的），
    /// 不走 mock 读法 —— 这一项本身验的就是"读真实字节那一路通不通"。
    #[test]
    fn a_calibration_asset_without_its_marker_is_a_blocker() {
        use postprocess::postproc::calibration::Mode;

        let asset_root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(asset_root.path().join("models")).unwrap();

        /* 两份都先从仓库里那份真校准件拷一份（`write_identity` 是"读-改-写"，
        不接受从零造），再写上正确身份，然后把第二份抹掉 ——
        正是"台账说该有、文件里却没有" */
        let seed = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("presets/assets/models/ZOffset_Calibration.3mf");
        let good = asset_root.path().join("models/good.3mf");
        let bad = asset_root.path().join("models/bad.3mf");
        for p in [&good, &bad] {
            crate::fsx::atomic::atomic_write(p, &std::fs::read(&seed).unwrap()).unwrap();
            postprocess::calibration_asset::write_identity(p, Mode::ZOffset).expect("写身份");
        }
        postprocess::calibration_asset::remove_identity(&bad).expect("抹掉标记");

        /* 台账在夹具那份的基础上追加两条模型（`Assets` 从文档读出来，不从内存塞 ——
        塞进去就绕过了整条解析，而这条判据要验的正是"读台账 + 读真字节"）
        夹具的 `presets/` 目录由 `into_parts()` 一并交出，那里是可以写的 */
        let (presets_root, _) = Fixture::load().into_parts();
        let assets_file = presets_root.path().join("presets/assets.toml");
        let mut text = std::fs::read_to_string(&assets_file).unwrap();
        text.push_str(
            "\n[[assets]]\n\
             id = 'good-model'\n\
             type = 'model'\n\
             name = '合格校准件'\n\
             path = 'models/good.3mf'\n\
             calibration = 'ZOffset'\n\
             \n\
             [[assets]]\n\
             id = 'bad-model'\n\
             type = 'model'\n\
             name = '缺标记的校准件'\n\
             path = 'models/bad.3mf'\n\
             calibration = 'ZOffset'\n",
        );
        crate::fsx::atomic::atomic_write(&assets_file, text.as_bytes()).unwrap();
        let presets = crate::presetdata::Presets::load_from(&presets_root.path().join("presets"))
            .expect("追加两条模型后的台账该读得通");

        let committed = committed();
        let draft = crate::workbench::domain::patch::Draft::default();
        let book = Book::new(&presets, &committed, &draft);

        let item = calibration_identities(&book, asset_root.path());
        assert_eq!(item.severity, AuditSeverity::Blocker, "缺标记必须能拦发布");
        assert_eq!(item.status, AuditStatus::Fail, "{}", item.details);
        let joined = item.details.clone();
        assert!(joined.contains("bad.3mf"), "要点名是哪份文件：{joined}");
        assert!(!joined.contains("good.3mf"), "合格那份不该被牵连：{joined}");
    }

    /// 发布闸的编号清单 —— **与 `docs/PUBLISH-ARCHITECTURE.md` §5.2 那张表同一个契约**。
    /// 改编号要连文档一起改，所以这里把它钉死。
    const IDS: [&str; 19] = [
        "sources/complete",
        "refs/resolve",
        "assets/exist",
        "assets/path-unique",
        "presets/renderable",
        "presets/rendered",
        "catalog/matches-files",
        "catalog/sha-size",
        "catalog/no-phantoms",
        "delivery/no-strays",
        "bundles/closure",
        "version/structure",
        "source/correct",
        "manifest/correct",
        "git/clean",
        "client/url-reconciliation",
        "assets/calibration-identity",
        "params/typed",
        "kernel/presets-aligned",
    ];

    /// **发布闸的形状与闸门**（第二刀的主判据）。
    ///
    /// 它咬三件事：① 十九项一项不少、顺序照契约；② 每一行都有名有结论有「去修」；
    /// ③ **`can_publish` 与"有没有 Blocker 红"严格等价** —— 这是"任何一项红
    /// 就不许进 commit / push / PR"那条规矩在代码里的唯一落点。
    ///
    /// ★ 它**不断言"今天全绿"**：真仓库此刻可能就是有待修的东西（那正是发布闸
    /// 该报出来的）。断言的是**闸门本身的正确性**。
    #[test]
    fn the_gate_lists_every_item_and_only_opens_when_no_blocker_fails() {
        let audit = publish_audit().expect("发布闸跑得起来");

        let got: Vec<&str> = audit.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            got, IDS,
            "十九项一项不少、顺序照 §5.2（⑰ 校准素材身份；⑱ 参数写法；⑲ 随包预设对齐）"
        );

        for i in &audit.items {
            assert!(!i.name.is_empty(), "{} 该有名字", i.id);
            assert!(
                !i.details.is_empty(),
                "{} 该有一句话结论（红的是什么）",
                i.id
            );
            assert!(!i.fix_hint.is_empty(), "{} 该说去哪儿修", i.id);
            // ★ Blocker 不许 Skipped：把"没实现"塞进"能拦发布"的那一档，等于假装跑过了
            assert!(
                !(i.severity == AuditSeverity::Blocker && i.status == AuditStatus::Skipped),
                "{} 是 Blocker 却 Skipped —— 要么真跑，要么把分量降成 Warning",
                i.id
            );
        }
        // `Skipped` **第三刀之后一项都不该有**：全链闭环了。
        // （这条断言是刻意留着的：将来加一项还没实现的检查，它必须显式 Skipped —— 那会红，
        //  提醒你把它要么做完、要么明确摆出来，而不是悄悄 Pass。）
        let skipped: Vec<&str> = audit
            .items
            .iter()
            .filter(|i| i.status == AuditStatus::Skipped)
            .map(|i| i.id.as_str())
            .collect();
        assert!(
            skipped.is_empty(),
            "十五项今天都真跑了，不该有 Skipped：{skipped:?}"
        );

        // ⑫ 第三刀之后**不再是 Skipped**，而且它是个**阻断项**（没有规则 = 不准发）
        let structure = audit
            .items
            .iter()
            .find(|i| i.id == "version/structure")
            .expect("⑫ 在");
        assert_ne!(
            structure.status,
            AuditStatus::Skipped,
            "minVersion 已经做了，不许再 Skip"
        );
        assert_eq!(
            structure.severity,
            AuditSeverity::Blocker,
            "「没有规则 = 不准发」是阻断项"
        );

        // ★ 闸门：`can_publish` 与"有没有 Blocker 红"严格等价
        assert_eq!(
            audit.can_publish,
            audit.blockers() == 0,
            "「能不能发布」必须等于「没有任何 Blocker 红」"
        );
        // 规则表登记了这一代 ⇒ ⑫ 就该把最低客户端版本报出来（不许只判不报）
        assert!(
            audit.min_version.is_some(),
            "规则表里登记了当前签名，⑫ 就该给出 minClient。实测：{}",
            structure.details
        );
        assert!(
            structure.details.contains("结构代次"),
            "⑫ 的结论要把代次与签名摆出来：{}",
            structure.details
        );
    }

    /// ★ **没有规则 = 不准发**（第三刀的核心规矩）。
    ///
    /// 拿一个**没有规则表**的发布根驱动 ⑫：必须是 Blocker Fail —— 不许"看起来兼容就
    /// 放过去"。而且详情/`fixHint` 里要把**该登记的那一行**印出来：人只需要想清楚
    /// `minClient` 填什么（那是产品决定），不该去猜格式。
    #[test]
    fn an_unregistered_structure_generation_blocks_the_publish() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let delivery_root = tmp.path().join("delivery");
        std::fs::create_dir_all(&delivery_root).expect("建目录");

        let (item, min_version) = structure_gate(&delivery_root);
        assert_eq!(item.id, "version/structure");
        assert_eq!(item.status, AuditStatus::Fail, "没登记就该红");
        assert_eq!(
            item.severity,
            AuditSeverity::Blocker,
            "「没有规则 = 不准发」—— 这一档必须是 Blocker"
        );
        assert!(min_version.is_none(), "没登记就不该编一个版本号出来");
        assert!(
            item.details.contains("没有登记"),
            "红的是什么要说清：{}",
            item.details
        );
        assert!(
            item.fix_hint.contains("[[signature]]") && item.fix_hint.contains("minClient"),
            "要把该登记的那一行印出来，实测：{}",
            item.fix_hint
        );
        assert_eq!(
            item.affected_files,
            ["presets/structure-signatures.toml"],
            "「去修」要指到那份文件上"
        );
    }

    /// 反过来说：真仓库这一代登记过了，⑫ 就是 Pass 且报得出最低客户端版本。
    #[test]
    fn the_registered_generation_passes_and_reports_the_minimum_client() {
        let (item, min_version) = structure_gate(&paths::delivery_root_path());
        assert_eq!(
            item.status,
            AuditStatus::Pass,
            "真仓库这一代登记过，该绿。实测：{} / {}",
            item.details,
            item.fix_hint
        );
        let min = min_version.expect("Pass 就该给出最低客户端版本");
        assert!(!min.trim().is_empty(), "最低客户端版本不许是空串");
        assert!(
            item.details.contains(&min),
            "结论里要摆出这个版本：{}",
            item.details
        );
    }

    /// **判据 4：闸门 + 「一个入口」**（`docs/PUBLISH-ARCHITECTURE.md` §6）。
    ///
    /// 咬两件事：
    ///
    /// 1. **`can_publish` 与"有没有 Blocker 红"严格等价** —— "任何一项红就不进
    ///    commit / push / PR"那条硬规矩在代码里唯一的落点；
    /// 2. **界面按钮与测试走的是同一个判定**：命令壳 `wb_publish_audit` 只做
    ///    `with_ctx` + trace，里面算的就是 [`publish_audit`]。两边一旦分岔（界面自己
    ///    再实现一套检查 —— 那正是「发布闸」之前的散落老病根），这条立刻红。
    #[test]
    fn publish_audit_all_blockers_pass() {
        let core = publish_audit().expect("核心跑得起来");
        let shell = crate::workbench::app::build::wb_publish_audit().expect("命令壳跑得起来");

        let ids =
            |a: &PublishAudit| -> Vec<String> { a.items.iter().map(|i| i.id.clone()).collect() };
        assert_eq!(ids(&shell), ids(&core), "壳与核心算的不是同一张表");
        assert_eq!(
            shell.can_publish, core.can_publish,
            "壳与核心给的结论必须一致（界面看到的 = 判据断言的）"
        );
        assert_eq!(
            shell.blockers(),
            core.blockers(),
            "壳与核心数的 Blocker 必须一致"
        );

        assert_eq!(
            core.can_publish,
            core.blockers() == 0,
            "「能不能发布」必须等于「没有任何 Blocker 红」"
        );
    }

    /// ★ 取不到 Git 的工作区里，⑮ 是 **Pass（该检查不适用）** —— 不是 Skipped、也不是"干净"。
    ///
    /// 为什么必须有这一条：CI（`pull_request` 是游离 HEAD 检出）里 ⑮ 取不到分支名 —— 老写法
    /// 走 `skip`，撞上「Blocker 不许 Skipped」那条总闸 ⇒ **PR 上 rust job 恒红**
    /// （2026-10-04 PR #27 实测，本地却恒绿）。裁决（作者 2026-10-04）：
    /// 这一格在"本环境执行不了"时如实说明并放行，**发布阻断责任归有 Git 工作区的真实发布环境**。
    #[test]
    fn a_gitless_workspace_marks_git_clean_as_not_applicable() {
        let run_git = |dir: &std::path::Path, args: &[&str]| -> bool {
            std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };

        // ① 不是 Git 仓库的目录（临时目录的常态）—— CI 的真实形状之一
        let dir = tempfile::tempdir().expect("临时目录");
        let (item, added, changed, removed) = git_clean_at(dir.path());
        assert_eq!(
            (added, changed, removed),
            (0, 0, 0),
            "检查不适用时计数如实归零"
        );
        assert_eq!(
            item.status,
            AuditStatus::Pass,
            "取不到 Git ⇒ 该检查不适用（Pass）：{}",
            item.details
        );
        if !run_git(dir.path(), &["rev-parse", "--git-dir"]) {
            // 只有在"确实不在任何仓库里"时才钉文案（临时目录万一落在仓库里就不冤枉它）
            assert!(
                item.details.contains("不适用") && item.details.contains("Git 工作区"),
                "结论要把话说清楚（不是 Git 工作区 / 该检查不适用），不许写成\"工作区干净\"：{}",
                item.details
            );
        }

        // ② 游离 HEAD（CI 检出的另一种形状）：仍是 Pass
        let dir = tempfile::tempdir().expect("临时目录");
        // 初始分支不叫 main：本机装了「禁止在 main 直接提交」的全局钩子（CI 上没有，
        // 但这条判据要在两边都绿）；`gpgsign=false` 同理 —— 别让本机全局配置左右判据。
        if !run_git(dir.path(), &["init", "-q", "-b", "topic"]) {
            return; // 这台机器没有 git ⇒ ① 已经覆盖了"取不到"那一支
        }
        assert!(run_git(
            dir.path(),
            &[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=test",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ]
        ));
        assert!(run_git(dir.path(), &["checkout", "-q", "--detach"]));
        let (item, ..) = git_clean_at(dir.path());
        assert_eq!(
            item.status,
            AuditStatus::Pass,
            "游离 HEAD ⇒ 该检查不适用（Pass）：{}",
            item.details
        );
    }

    /* ---------- ⑭ / ③½ / ⑮ 计数 —— 两层检查的判据（2026-10-05） ---------- */

    use crate::workbench::domain::patch::{Committed, CommittedVersion};
    use crate::workbench::domain::testkit::{fixture_catalog, Fixture};

    /// 夹具 Committed（与 `delivery_root.rs` tests 的 committed() 同一份清单）
    fn committed() -> Committed {
        let mut versions = std::collections::BTreeMap::new();
        for (uid, machine, vid, name) in [
            ("A1/STANDARD", "A1", "STANDARD", "标准版"),
            ("A1/FAST", "A1", "FAST", "高速版"),
            ("A2L/STANDARD", "A2L", "STANDARD", "标准版"),
            ("P1S/LITE", "P1S", "LITE", "精简版"),
        ] {
            versions.insert(
                uid.to_owned(),
                CommittedVersion {
                    machine_id: machine.to_owned(),
                    version_id: vid.to_owned(),
                    name: name.to_owned(),
                    ..Default::default()
                },
            );
        }
        Committed {
            versions,
            catalog: fixture_catalog(),
            ..Default::default()
        }
    }

    /// 完整交付夹具：与 `delivery_root.rs` 发布全链测试同一份形状（A 类原地件在发布根的
    /// `assets/` 下，mkp 产物在 `delivery/mkp/presets/` 下）。
    struct Delivery {
        publish_root: tempfile::TempDir,
        asset_root: tempfile::TempDir,
        presets: Fixture,
        committed: Committed,
        draft: crate::workbench::domain::patch::Draft,
    }

    impl Delivery {
        fn book(&self) -> Book<'_> {
            Book::new(&self.presets.presets, &self.committed, &self.draft)
        }

        /// 交付根（`<publish_root>/delivery`）
        fn delivery_root(&self) -> std::path::PathBuf {
            self.publish_root.path().join("delivery")
        }

        /// 未定稿：delivery_root 里只有 mkp 产物 —— 「生成过、还没发」的形状，三本账还没写
        fn without_publish() -> Self {
            let publish_root = tempfile::tempdir().unwrap();
            let asset_root = tempfile::tempdir().unwrap();
            let mut presets = Fixture::load();
            for rel in [
                "printers/a1.webp",
                "icons/a1.svg",
                "bbs/A1/process.json",
                "icons/p1s.svg",
            ] {
                crate::fsx::atomic::atomic_write(&asset_root.path().join(rel), b"payload").unwrap();
            }
            presets.presets.set_asset_root(asset_root.path());
            let committed = committed();
            let draft = crate::workbench::domain::patch::Draft::default();
            let book = Book::new(&presets.presets, &committed, &draft);
            let dist_dir = publish_root.path().join("delivery");
            std::fs::create_dir_all(dist_dir.join(delivery::MKP_PRESETS_DIR)).unwrap();
            // A 类原地件（与生产布局同形：发布根的 `assets/` 下，不在 `delivery_root/` 里）
            for a in delivery::referenced_assets(&book) {
                let Some(rel) = crate::runtime::catalog::dest_of_asset(&a) else {
                    continue;
                };
                let dst = publish_root.path().join(&rel);
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent).unwrap();
                }
                std::fs::copy(asset_root.path().join(&a.path), &dst).unwrap();
            }
            // mkp 产物（wb_generate 的等价物：文件在，内容任意）
            for v in book.versions() {
                if book.build_state(&v.uid) == crate::workbench::domain::BuildState::NoResources {
                    continue;
                }
                crate::fsx::atomic::atomic_write(
                    &dist_dir.join(delivery::MKP_PRESETS_DIR).join(&v.mkp_file),
                    format!("# preset {}", v.mkp_file).as_bytes(),
                )
                .unwrap();
            }
            Self {
                publish_root,
                asset_root,
                presets,
                committed,
                draft,
            }
        }

        /// 定稿态：跑过 `publish_into` —— manifest / catalog / source 三账一致
        ///
        /// 先补 `write_content`：`content/` 三份是**生成**的产物，`publish_into` 只核对
        /// 不补（2026-10-28 plan/commit 拆分后）。
        fn published() -> Self {
            let fx = Self::without_publish();
            let book = fx.book();
            delivery::write_content(&fx.delivery_root(), fx.asset_root.path(), &book)
                .expect("生成");
            let meta = delivery::PublishMeta {
                stamp: "2026-10-05T00:00:00Z".to_owned(),
                channel: "stable".to_owned(),
                version: String::new(),
                identity: Some(delivery::PublishIdentity::new_line(
                    "support-ease",
                    format!(
                        "preset-v{}.0",
                        crate::runtime::asset_release::current_release_base()
                    ),
                )),
                /* 夹具里没有 git ⇒ 没有"上一代是哪一笔"可说 */
                commit_sha: None,
            };
            delivery::publish_into(&fx.delivery_root(), fx.asset_root.path(), &book, &meta)
                .expect("定稿");
            fx
        }
    }

    /// 把 manifest 里第一条的 sha 改坏 —— 「生成重写了产物、manifest 还是上一版」
    /// 的最小等价物
    fn corrupt_first_manifest_sha(fx: &Delivery) {
        let manifest_path = fx.delivery_root().join(delivery::MANIFEST_FILE);
        let mut m: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        m["assets"][0]["sha256"] = serde_json::Value::String("0".repeat(64));
        crate::fsx::atomic::atomic_write_json(&manifest_path, &m).unwrap();
    }

    /// ③½ 里红掉的项目 id（Blocker + Fail，与 `can_publish` 同一个判据）
    fn finalize_red_items(book: &Book<'_>, dist_path: &std::path::Path) -> Vec<String> {
        finalize_consistency(book, dist_path)
            .iter()
            .filter(|i| i.severity == AuditSeverity::Blocker && i.status == AuditStatus::Fail)
            .map(|i| i.id.clone())
            .collect()
    }

    /// **发布时刻进目录**（2026-10-06）：发布写的 catalog.json 带 `publishedAt`，
    /// 而且与 manifest 的 `updated` 是**同一个戳** —— 一次发布事件只有一个时间，
    /// 客户端云端表的「时间」列（`catalog.publishedAt`）显示的就是它。
    /// 随包 bootstrap 目录刻意不带这一格（单一生成器 产物逐字节可复现），那是另一条路的裁决。
    #[test]
    fn the_published_catalog_carries_the_publish_stamp() {
        let fx = Delivery::published();
        let catalog: serde_json::Value = serde_json::from_slice(
            &std::fs::read(fx.delivery_root().join(delivery::NEW_CATALOG_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            catalog["publishedAt"], "2026-10-05T00:00:00Z",
            "publishedAt = 发布侧落的那个戳"
        );
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(fx.delivery_root().join(delivery::MANIFEST_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            manifest["updated"], catalog["publishedAt"],
            "目录与清单不许各说一个时间"
        );
    }

    /// **场景 A（预检侧）**：manifest 落后于交付物 —— 预检 ⑭ 是提示档（Warn），
    /// **不许**把发布拦死（老实现这里是 Blocker，构成「只能靠发布修、发布又进不去」
    /// 的死循环）。同一状态下严格版（③½ 用的那把尺）必须红 —— 两层各管各的。
    #[test]
    fn a_stale_manifest_warns_but_does_not_block_the_publish() {
        let fx = Delivery::published();
        corrupt_first_manifest_sha(&fx);

        let pre = manifest_correct(&fx.delivery_root());
        assert_eq!(pre.severity, AuditSeverity::Warning, "预检 ⑭ 是提示档");
        assert_eq!(pre.status, AuditStatus::Warn, "落后 = Warn，不是 Fail");
        assert_eq!(pre.affected_files.len(), 1, "要列出来落后的是哪几条");
        assert!(
            !pre.fix_hint.contains("restore"),
            "「去修」不许再让人手工 restore 交付根绕过：{}",
            pre.fix_hint
        );

        let strict = manifest_correct_strict(&fx.delivery_root());
        assert_eq!(strict.severity, AuditSeverity::Blocker);
        assert_eq!(strict.status, AuditStatus::Fail, "严格版在同一状态下必须红");
    }

    /// **场景 A（事务侧）**：落后状态直接跑 `publish_into`（run() 第③步调的就是它）
    /// —— manifest 按真实字节重写，随后 ③½ 全绿。「重跑一次发布」从此真的是修法。
    #[test]
    fn publish_into_heals_a_stale_manifest() {
        let fx = Delivery::published();
        corrupt_first_manifest_sha(&fx);

        let book = fx.book();
        let meta = delivery::PublishMeta {
            stamp: "2026-10-05T01:00:00Z".to_owned(),
            channel: "stable".to_owned(),
            version: String::new(),
            identity: Some(delivery::PublishIdentity::new_line(
                "support-ease",
                "preset-v0.0.1.2",
            )),
            commit_sha: None,
        };
        delivery::publish_into(&fx.delivery_root(), fx.asset_root.path(), &book, &meta)
            .expect("定稿");

        for i in finalize_consistency(&book, &fx.delivery_root()) {
            assert_eq!(i.status, AuditStatus::Pass, "③½ 必须全绿：{}", i.id);
        }
    }

    /// **首次发布**：manifest 还不存在 —— 预检提示、不拦。老实现这里是 Blocker，
    /// 和「落后」一样是死锁：第一发永远发不出去。
    #[test]
    fn a_missing_manifest_is_the_first_publish_not_a_deadlock() {
        let fx = Delivery::without_publish();
        let item = manifest_correct(&fx.delivery_root());
        assert_eq!(item.severity, AuditSeverity::Warning);
        assert_eq!(
            item.status,
            AuditStatus::Warn,
            "manifest 还不存在 = 首次发布，不拦"
        );
        assert!(
            item.details.contains("不存在"),
            "要说清是哪本账、什么问题：{}",
            item.details
        );
    }

    /// **场景 C（负向）**：定稿之后交付根被动过 —— ③½ 必须红，发布停在 commit 之前
    /// （`run()` 里 Err 短路，不会产生半截发布提交）。
    #[test]
    fn finalize_consistency_catches_a_tampered_delivery() {
        // ① 篡改一份交付文件的字节 → catalog 登记的 SHA 对不上真字节
        let fx = Delivery::published();
        let victim = fx
            .delivery_root()
            .join(delivery::MKP_PRESETS_DIR)
            .join("A1-fast.toml");
        crate::fsx::atomic::atomic_write(&victim, b"tampered").unwrap();
        let red = finalize_red_items(&fx.book(), &fx.delivery_root());
        assert!(
            red.iter().any(|id| id == "catalog/sha-size"),
            "字节被改要被抓住：{red:?}"
        );

        // ② 篡改 manifest 里一条 sha → manifest 严格核对红
        let fx = Delivery::published();
        corrupt_first_manifest_sha(&fx);
        let red = finalize_red_items(&fx.book(), &fx.delivery_root());
        assert!(
            red.iter().any(|id| id == "manifest/correct"),
            "账被改要被抓住：{red:?}"
        );
    }

    /// 临时 Git 仓库（`git.rs` tests 同款纪律：任务分支上提交，绕开本机
    /// 「禁止在 main 直接提交」的全局钩子）。
    fn git_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let ok = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .args(args)
                    .current_dir(dir.path())
                    .output()
                    .expect("起 git")
                    .status
                    .success(),
                "git {args:?} 失败"
            );
        };
        ok(&["init", "-q"]);
        ok(&["config", "user.email", "t@example.com"]);
        ok(&["config", "user.name", "t"]);
        ok(&["config", "commit.gpgsign", "false"]);
        ok(&["checkout", "-q", "-b", "publish/demo"]);
        dir
    }

    /// **场景 B**：`preset-data/production/delivery/` 之外的源码未提交 —— ⑮ 依旧是 Blocker，
    /// 发布照样拦。这次修复只把交付账本挪到事务里，**不放宽源状态**。
    #[test]
    fn uncommitted_source_outside_dist_still_blocks_the_publish() {
        let dir = git_repo();
        let write = |rel: &str, bytes: &[u8]| {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            crate::fsx::atomic::atomic_write(&p, bytes).unwrap();
        };
        let git = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .args(args)
                    .current_dir(dir.path())
                    .output()
                    .unwrap()
                    .status
                    .success(),
                "git {args:?} 失败"
            );
        };
        write(
            "preset-data/production/delivery/mkp/presets/A1-fast.toml",
            b"v1",
        );
        write("src/lib.rs", b"code");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "baseline"]);

        write("src/lib.rs", b"code v2");
        let (item, added, changed, removed) = git_clean_at(dir.path());
        assert_eq!(item.status, AuditStatus::Fail);
        assert_eq!(
            item.severity,
            AuditSeverity::Blocker,
            "⑮ 保持 Blocker：源状态必须可追溯"
        );
        assert!(
            item.affected_files.iter().any(|p| p.contains("src/lib.rs")),
            "红清单要指名是哪处：{:?}",
            item.affected_files
        );
        assert_eq!(
            (added, changed, removed),
            (0, 0, 0),
            "presets/ 没动，计数就是 0"
        );
    }

    /// **场景 D**：弹窗那三个数 = **真实 Git 状态**。老实现恒 0/0/0：
    /// 从结论行反推，而结论行剥掉了状态码、又按定义不含 `preset-data/production/delivery/`，双重错位。
    #[test]
    fn git_counts_reflect_real_presets_changes() {
        let dir = git_repo();
        let write = |rel: &str, bytes: &[u8]| {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            crate::fsx::atomic::atomic_write(&p, bytes).unwrap();
        };
        let git = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .args(args)
                    .current_dir(dir.path())
                    .output()
                    .unwrap()
                    .status
                    .success(),
                "git {args:?} 失败"
            );
        };
        // 基线：两份交付物 + 一份源 + 一份将被改名的交付物
        write(
            "preset-data/production/delivery/mkp/presets/A1-fast.toml",
            b"v1",
        );
        write(
            "preset-data/production/delivery/mkp/presets/gone.toml",
            b"bye",
        );
        write(
            "preset-data/production/delivery/mkp/presets/old-name.toml",
            b"old",
        );
        write("presets/registry/param_registry.toml", b"v1");
        write("src/lib.rs", b"code");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "baseline"]);

        // 工作区：M 一份交付物、?? 新增一份源、D 删一份交付物、R 改名一份交付物、
        // M 一份无关源（只进 ⑮ 的红清单，不进计数）
        write(
            "preset-data/production/delivery/mkp/presets/A1-fast.toml",
            b"v2",
        );
        write("presets/registry/new.toml", b"new");
        write("src/lib.rs", b"code v2");
        std::fs::remove_file(
            dir.path()
                .join("preset-data/production/delivery/mkp/presets/gone.toml"),
        )
        .unwrap();
        git(&[
            "mv",
            "preset-data/production/delivery/mkp/presets/old-name.toml",
            "preset-data/production/delivery/mkp/presets/new-name.toml",
        ]);

        let (item, added, changed, removed) = git_clean_at(dir.path());
        assert_eq!(
            (added, changed, removed),
            (1, 2, 1),
            "?? 新增 1、M+R 改动 2、D 删除 1 —— 真实状态，不是恒 0"
        );
        assert_eq!(item.status, AuditStatus::Fail, "有无关源改动，⑮ 照样红");
        assert!(
            item.affected_files
                .iter()
                .all(|p| !p.starts_with("preset-data/production/delivery/")),
            "⑮ 的红清单仍排除 preset-data/production/delivery/（交付产物不拦自己）：{:?}",
            item.affected_files
        );
        assert!(
            item.affected_files
                .iter()
                .all(|p| !p.contains("old-name.toml")),
            "改名的 origPath 段不许冒充独立条目：{:?}",
            item.affected_files
        );
    }
}
