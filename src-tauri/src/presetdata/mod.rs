//! 我们自己那份预设数据 —— `<repo>/presets/*.toml` 的读写。
//!
//! # 这一层为什么存在
//!
//! 它**取代**旧的 `upstream/`（那一层读 `mkpse-presets/content/*.json`，也就是别人的构建产物）。
//! 前提变了两次，记在旧 spec（`.comate/specs/b04-panel-successor/doc.md`，2026-10-11 删，git 历史可查）：
//!
//! 1. `content/*.json` 是产物，源是 `source/*.toml` —— 实测 `source/machines/A1.toml`
//!    与 `content/machine_catalog.json` 逐字段对应。
//! 2. mkppanel 与旧客户端都退役 ⇒ 没有现存消费者 ⇒ **不欠任何人字节级兼容**。
//!
//! 所以数据搬进我们项目（`<repo>/presets/`），这一层**读它也写它**。
//!
//! # 现在切到哪一步了（b05 Task 10）
//!
//! | 谁 | 读哪一层 |
//! |---|---|
//! | 机型与版本的**清单**（有哪些机型、每台有哪些版本、版本六个元字段） | **这一层** |
//! | 资产定义（21 条）、套餐定义（5 条） | **这一层** |
//! | 字段定义（74 条）、界面布局 | **这一层**（b04 Task 9 起） |
//! | `preset_registry.toml`（交付索引：`nozzle` / `layerHeight`） | 还没搬 —— Task 12 |
//!
//! 清单换源的后果一句话：**清单是可写的**。「加一个版本」保存之后它真的出现在树上，
//! 而不是留下一个谁都不认的孤儿文件（那是换源之前的死胡同，见 `app/storage.rs` 里
//! `a_new_version_shows_up_on_the_tree_after_saving`）。
//!
//! 剩下那半边（三层取值改读这一层的 `[params.machineVariants]`、删掉我们自造的
//! `workbench/machines|versions/*.json`）是 Task 8 后面几步。
//!
//! # 一条判据先于一切写入
//!
//! **读进来不改再写出去，字节必须不变。**
//!
//! 它保护的是我们自己的数据：否则第一次点保存就可能把六个机型文件的格式搅乱，
//! 而那种损坏在 diff 里是一片红 —— 真正改了什么反而看不出来。
//!
//! 实现上它不是靠"我复刻了原作者的 writer"，而是靠 [`toml_edit`] 保留原文：
//! 只有被改的那一处会变，别处连空行和引号风格都不动。**保真在构造上成立，不靠自觉。**

pub mod assets;
pub mod bundles;
pub mod catalog;
/// **「这一版跟不跟基底」的唯一判据**（2026-11-03）。徽章 / 写值 / 日志三处共用
pub mod follows;
/// **源 TOML 的机械化重排**（2026-11-03）。纯计算，不碰盘；写盘由 `presets normalize` 做
pub mod normalize;
/// 参数值的**只读抽取**与批量结构保真写回（对比台与「恢复默认」共用）。**纯计算**，不碰盘
pub mod params;
/// 按**参数 key** 改一份 MKP 预设 TOML 里的一个值（保真写回）。参数页底座 ②
pub mod patch;
pub mod registry;
/// 三层取值（出厂 → 机型基底 → 版本覆盖）与来源层。**纯计算**，不碰盘。
///
/// 原住 `workbench/domain/layer.rs`。搬过来的理由：客户端预设页要显示每项参数的
/// 有效值与来源，而那正是这一份算法 —— **代码共用一份，两边各自的数据根喂给它**。
pub mod resolve;
/// 模态框图片教程：`presets/tutorials.toml`（四语文案 + 有序图片页）
pub mod tutorials;

/// 测试用的最小 presets 树（演练型判据的自造输入）。
///
/// 只编进测试：生产代码拿不到它，也就不会有人顺手把业务数据塞进来。
#[cfg(test)]
pub(crate) mod testdata;

use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

use crate::error::AppError;
use postprocess::diag::messages;

pub use assets::{Asset, AssetKind, Assets, Group, GroupMember};
pub use bundles::{Bundle, Bundles};
pub use catalog::{
    Brand, BrandField, Catalog, Dimensions, Machine, MachineField, MachineVersion, Plate,
    PlateFrame, VersionField, Zone,
};
pub use registry::{
    LayoutTab, ParamDef, ParamRegistry, RawIntLiteral, SectionMeta, ShowOp, ShowWhen, TabMeta,
    UiComponent, ValueType,
};
pub use resolve::{no_overrides, Layers, Level, Origin, Overrides, ValueOrigin};
pub use tutorials::{
    Tutorial, TutorialItem, TutorialPage, TutorialProfile, TutorialSection, TutorialStep, Tutorials,
};

/// **测试专用的**仓库预设根：`<repo>/presets`。
///
/// 这一层**不决定数据根** —— 根由调用方给（[`Presets::load_from`]）。这个函数只为
/// 「拿真数据当判据」的测试存在，且 `CARGO_MANIFEST_DIR` 是编译期的仓库路径，
/// **运行时不会有任何人调用它**（正式客户端跑在没有仓库的机器上）。
#[cfg(test)]
pub(crate) fn repo_presets_root() -> Option<PathBuf> {
    // CARGO_MANIFEST_DIR = <repo>/src-tauri
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()?
        .join("presets");
    // 判据是**标志文件**而不是 `is_dir()`：一个同名空目录不该骗过定位
    root.join("registry")
        .join("param_registry.toml")
        .is_file()
        .then_some(root)
}

/// **测试专用的**仓库资产载荷根：`<repo>/presets/assets`。
///
/// 与 [`repo_presets_root`] 同一条理由：只为"拿真数据当判据"的测试存在。
/// 定义与载荷都在 `presets/` 下（`presets/assets.toml` ↔ `presets/assets/<kind>/`，
/// 2026-10-03 起同根），但运行时的载荷根**仍由调用方给**
/// （[`Presets::set_asset_root`]）—— 客户端那一侧根本没有载荷根。
#[cfg(test)]
pub(crate) fn repo_assets_root() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()?
        .join("presets")
        .join("assets");
    root.is_dir().then_some(root)
}

/// 读一个源文件。读不到要**说出是哪个文件** —— 只说"读不到"没法据以行动
pub(crate) fn read(path: &Path) -> Result<String, AppError> {
    std::fs::read_to_string(path).map_err(|e| {
        AppError::not_found(format!("读不到 {}", path.display())).with_detail(e.to_string())
    })
}

/// 解析成保留原文的文档。**文本已经在手上时用这个**，别为了解析再读一遍盘 ——
/// 读两遍之间文件可能变，那种不一致查起来最费劲
pub(crate) fn parse_text(text: &str, path: &Path) -> Result<DocumentMut, AppError> {
    text.parse::<DocumentMut>().map_err(|e| {
        AppError::corrupted(format!("{} 不是合法 TOML", path.display())).with_detail(e.to_string())
    })
}

/// 把字符串包成一个**单引号（字面量）表示**的 TOML 值。
///
/// # 为什么不能直接用 `toml_edit::value(s)`
///
/// 它输出双引号，而真数据的字符串**全用单引号**（`name = '标准版'`）。
/// 每改一个字段就多一处不一致，文件会**逐渐漂成混合风格** —— 那是不可逆的熵增，
/// 而且每次 diff 都多一行噪音。
///
/// 这一条不是审美：`one_edit_only` 那条判据说的是「别处没动」，
/// 而引号属于「这一处」，所以它**通得过** —— 但保真的本意是
/// 「只有我改的那个值变了」，不包括表示形式。
/// 这个漂移是靠一条专门去问的断言才发现的，测试全绿并不代表它没发生。
///
/// # 怎么做到的
///
/// `toml_edit` 没有公开 API 能直接设置「表示形式」（`set_repr_unchecked` 是私有的），
/// 所以走一条更朴素的路：**解析一小段 `k = '值'`**，让 `toml_edit` 自己按原文建出带
/// 单引号表示的值，再把它取出来。
///
/// 这条路比私有 API 更可靠：**解析成功本身就证明那个表示是合法的**。
/// 解析失败（说明 `can_be_literal` 判漏了）就退回双引号 —— 自带兜底，不会写出坏 TOML。
///
/// # 退回双引号的条件
///
/// TOML 的字面量字符串**不支持任何转义**：里面不能有单引号，也不能跨行或含控制字符。
/// 含这些的值只能用双引号 + 转义 —— 那时风格让位于正确。
/// 多行 G-code 走的就是这一支（真数据里它们本来就是带 `\n` 转义的双引号字符串）。
pub(crate) fn literal_str(s: &str) -> toml_edit::Item {
    if can_be_literal(s) {
        if let Ok(doc) = format!("k = '{s}'").parse::<DocumentMut>() {
            if let Some(item) = doc.get("k") {
                return item.clone();
            }
        }
    }
    toml_edit::value(s)
}

pub(crate) fn can_be_literal(s: &str) -> bool {
    !s.contains('\'') && !s.chars().any(char::is_control)
}

/// MKP 产物的文件名：`<机型 id>-<版本 id 小写>.toml`（`A1` + `FASTV3.3` → `A1-fastv3.3.toml`）。
///
/// # 为什么这里有一份副本
///
/// 权威实现在 `crates/preset/src/generate.rs::file_name`（由 `preset_file_name` 重导出），
/// 工作台那一侧转调它。**客户端不能转调** —— 那个 crate 挂在 `workbench` feature 下，
/// 是个 optional 依赖，正式客户端里根本不存在。
///
/// 所以这里放一份**逐字副本**，由 [`tests::mkp_file_name_matches_the_generator`]
/// 钉住 `generate.rs` 自己那几条样例。漂移的表现很硬：消费端按这个名字找不到文件，
/// 而界面上只表现为"这个版本没有产物"，没有任何一步会报错。
pub fn mkp_file_name(machine: &str, version: &str) -> String {
    format!("{machine}-{}.toml", version.to_lowercase())
}

/// 一个"可选引用"字段：**trim 后非空才算引用**。
///
/// 空串与 `None` 同义（"没有"），这是 8.6 定下的口径 —— 旧数据里 `recommendedBundle = ''`
/// 读成"填过但填了个空"，查存在性时必须跳过而不是报错
fn non_empty(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// 一次编辑只动了一处：**除了中间那一段，前后都逐字节不变。**
///
/// 返回 `(被删掉的那段, 被插入的那段)`。
///
/// # 为什么不用「新文本以旧文本为前缀」
///
/// 那一条把**实现细节**写进了判据 —— 它说的是「改动发生在末尾」，
/// 而我们真正想验的是「别处没动」。两句话在"追加"这个场景下碰巧等价，
/// 换成**删除**或**中间插入**就分道扬镳：删一个 `[[versions]]` 块时前缀断言直接失效，
/// 那时候只能退而写一条更弱的判据，而更弱的判据放得过真正的损坏。
///
/// 这一条对三种改动都成立，所以新增 / 删除 / 改一个字段可以共用它 ——
/// 机型文件与 `param_registry.toml` 也共用同一条（b04 Task 10 起）。
#[cfg(test)]
pub(crate) fn one_edit_only(before: &str, after: &str) -> (String, String) {
    let pre = before
        .bytes()
        .zip(after.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(before.len().min(after.len()));
    let max_suf = before.len().min(after.len()) - pre;
    let suf = (0..max_suf)
        .position(|i| {
            before.as_bytes()[before.len() - 1 - i] != after.as_bytes()[after.len() - 1 - i]
        })
        .unwrap_or(max_suf);

    // 切在字符边界上，否则中文会被劈成半个字
    let cut = |s: &str, lo: usize, hi: usize| {
        let mut lo = lo;
        while lo < s.len() && !s.is_char_boundary(lo) {
            lo -= 1;
        }
        let mut hi = hi;
        while hi > lo && !s.is_char_boundary(hi) {
            hi += 1;
        }
        s[lo..hi].to_owned()
    };
    (
        cut(before, pre, before.len() - suf),
        cut(after, pre, after.len() - suf),
    )
}

/// 一条资产被谁引用（b05 Task 9.4，套餐那一档 Task 10）。
///
/// **没有 `versions` 字段**：版本今天不直接引用资产（`recommendedBundle` → 套餐 → 资产，
/// 是间接的）。留一个永远为空的字段比说清"还没有"更糟 —— 它会被当成"查过了，没有版本在用"。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetUsage {
    /// 直接引用它的机型（`image` / `icon` 字段写着这个 id）
    pub machines: Vec<String>,
    /// 引用它的套餐（`assetRefs` 写着这个 id 的套餐 id）。
    /// **归属不是引用**：`p1s-icon` 归 P1S，但引用它的是 P1S / P2S / X1C 三台 ——
    /// 这里列的是后者
    pub bundles: Vec<String>,
}

/// 改一个版本的 id 时，跟着搬到新 uid 的那批记录。
#[derive(Debug, Clone, Default)]
pub struct VersionRenamed {
    /// 搬到新 uid 的参数记录（字段 key）—— 参数四张表里的 `A1:OLD`
    pub params: Vec<String>,
    /// 归属跟着搬的资产 id（`mkPreset` 的 `versionId`）
    pub assets: Vec<String>,
}

/// 删一个版本时，它那批资产记录的去向。
///
/// 返回"摘了谁的引用、删了谁"两件事：日志与界面提示要能说清这一趟动了什么，
/// 而不是只报一个数量。
#[derive(Debug, Clone, Default)]
pub struct VersionAssetsRemoved {
    /// 真删掉的资产 id
    pub removed: Vec<String>,
    /// 从套餐里摘掉的引用：`(套餐 id, 资产 id)`
    pub detached: Vec<(String, String)>,
}

/// 一次加载的全部预设数据。
///
/// 现在是机型目录 + 资产定义 + 套餐定义 + 字段定义 + 界面布局。还没搬的只有
/// `preset_registry.toml` —— 它是**交付索引**（消费端按 `nozzle` / `layerHeight` 挑预设），
/// 属于 Task 12；在这里存一份就是第二份会过期的真相。
///
/// 机型文件里的 `defaultBundle` / `recommendedBundle` 在 Task 10 之前是**刻意的悬空引用**
/// （只是字符串）；现在它们必须能解析到 `bundles.toml` 里的一条套餐，
/// 加载期查（[`Self::check_bundle_refs`]）。
/// 一次值写入要**对那一行做什么**。
#[derive(Debug, Clone, PartialEq)]
pub enum ValueAction {
    /// 写这个值（`machineVariants` 里那一行就变成它）
    Write(serde_json::Value),
    /// 删掉这一行（＝回到上一层的继承）
    Clear,
    /// 不动这一行的值 —— 只改跟随状态时用它
    Keep,
}

/// 一条值改动：**写什么** + 要不要同时改「这一版跟不跟基底」。
///
/// 两件事写在同一个结构里，是因为它们必须**同一次落盘**（见 [`Presets::apply_values`]）。
/// 老代码那种 `(key, owner, Option<值>)` 三元组仍能传：`Some` → [`ValueAction::Write`]、
/// `None` → [`ValueAction::Clear`]，跟随状态按下面的默认规则补。
#[derive(Debug, Clone, PartialEq)]
pub struct ValueEdit {
    pub key: String,
    pub owner: String,
    pub action: ValueAction,
    /// 显式指定的跟随状态。`None` = 按 [`Self::resolved_follows`] 的默认规则
    pub follows: Option<bool>,
}

impl ValueEdit {
    pub fn write(key: impl Into<String>, owner: impl Into<String>, v: serde_json::Value) -> Self {
        Self {
            key: key.into(),
            owner: owner.into(),
            action: ValueAction::Write(v),
            follows: None,
        }
    }

    /// 只改跟随状态，一个字节的值都不动
    pub fn keep(key: impl Into<String>, owner: impl Into<String>, follows: bool) -> Self {
        Self {
            key: key.into(),
            owner: owner.into(),
            action: ValueAction::Keep,
            follows: Some(follows),
        }
    }

    pub fn with_follows(mut self, on: bool) -> Self {
        self.follows = Some(on);
        self
    }

    /// 这一笔到底要不要改跟随状态；`None` = 不动。
    ///
    /// 默认规则只有两条（**写值 = 这一格归自己；删行 = 回到继承**）：
    ///
    /// ```text
    /// 版本层写值（Write）  ⇒ 不跟随  —— 「改过就不跟随」的老口径，现在写进状态里
    /// 版本层删键（Clear）  ⇒ 跟随    —— 删掉的意思是"回到上一层"
    /// 机型基底 / Keep      ⇒ 不动    —— 基底是根，谈不上跟谁
    /// ```
    ///
    /// **归并连带那一条必须显式写 `with_follows(true)`**：改基底时跟着变的版本
    /// 本来就处于"跟随"，让默认规则（写值 ⇒ 不跟随）套上去会把它们全变成独立值，
    /// 下一次改基底就再也带不动了。所以"写值"与"改状态"这两件事在
    /// `app::storage::plan_value_edits_why` 里是分开决定的。
    pub fn resolved_follows(&self) -> Option<bool> {
        if let Some(on) = self.follows {
            return Some(on);
        }
        if !self.owner.contains(':') {
            return None; // 机型基底不参与（那是这条链的根）
        }
        match self.action {
            ValueAction::Write(_) => Some(false),
            ValueAction::Clear => Some(true),
            ValueAction::Keep => None,
        }
    }
}

impl From<(String, String, Option<serde_json::Value>)> for ValueEdit {
    fn from((key, owner, value): (String, String, Option<serde_json::Value>)) -> Self {
        Self {
            key,
            owner,
            action: match value {
                Some(v) => ValueAction::Write(v),
                None => ValueAction::Clear,
            },
            follows: None,
        }
    }
}

/// [`Presets::copy_version_with_bundle`] 建出来的两样东西。
///
/// 只给日志 / 调用方回执用；**界面读的是清单里的值**，不靠这份回执。
pub struct CopiedVersionBundle {
    /// 新套餐 id（`{机型}_{新版本 id}`）
    pub bundle_id: String,
    /// 新登记的 MKP 预设资产 id；模板套餐本来就没有 MKP 登记时为 `None`
    pub asset_id: Option<String>,
}

pub struct Presets {
    pub catalog: Catalog,
    /// 资产域①层（b05 Task 8）
    pub assets: Assets,
    /// 套餐域①层（b05 Task 10）。`defaultBundle` / `recommendedBundle` 指向的是它的条目
    pub bundles: Bundles,
    pub registry: ParamRegistry,
    /// 模态框图片教程（`tutorials.toml`）
    pub tutorials: Tutorials,
    root: PathBuf,
}

impl Presets {
    /// 从一个**由调用方给定的**根读进来。
    ///
    /// # 为什么不在这里决定根
    ///
    /// 这是客户端与工作台之间那条边界的落点：**代码共用一份，数据根必须是两套**。
    ///
    /// - 工作台：`Presets::load_from(<repo>/presets)` —— 仓库里的开发源数据；
    /// - 客户端：**不再走这里**（2026-10-01 换源收口）——它只读释放进内部根的 catalog，
    ///   definition 由发布构建从同一批源算出并序列化（类型直接复用本层的 serde 形态）。
    ///
    /// 这一层只要一个 root，**不猜、不 fallback、不读环境变量**。定位根的职责
    /// 分别住在 `workbench::paths`（仓库）与 `runtime::release`（catalog 释放）。
    ///
    /// # 读不到就报错，不用空数据装成能跑
    ///
    /// 空的机型列表与"读不出来"是两件事，后者要能被说出来。
    pub fn load_from(root: &Path) -> Result<Self, AppError> {
        let out = Self {
            catalog: Catalog::load_from(root)?,
            assets: Assets::load_from(root)?,
            bundles: Bundles::load_from(root)?,
            registry: ParamRegistry::load_from(root)?,
            tutorials: Tutorials::load_from(root)?,
            root: root.to_path_buf(),
        };
        out.check_cross_consistency()?;
        Ok(out)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /* ---------- 交付面：停用机型整支退出（2026-11-07 作者口径） ---------- */

    /// 这台机型停用了吗（`enabled = false`）。查不到的机型**不算停用** ——
    /// "认不出这台"是加载期的错，不在这里兜底。
    pub fn machine_disabled(&self, machine_id: &str) -> bool {
        self.catalog.machine(machine_id).is_some_and(|m| !m.enabled)
    }

    /// **进交付面的套餐**：停用机型的套餐一起停用。
    ///
    /// 作者口径：「这个机型它包含套餐，包含文件 —— 停用机型，也就是说它的套餐也一起停用」。
    /// 停用**不是删除**：`bundles.toml` 照留、工作台的套餐编辑照看得见，
    /// 只有交付面（目录 / 内容 JSON / 清单）里不再有它们。
    pub fn delivery_bundles(&self) -> Vec<&crate::presetdata::bundles::Bundle> {
        self.bundles
            .items()
            .iter()
            .filter(|b| !self.machine_disabled(&b.machine_id))
            .collect()
    }

    /// 被套餐引用到的资产 id（**小写**，与 `Asset.id` 比对时同一条口径）。
    ///
    /// 覆盖**全部**套餐，含停用机型的 —— 它答的是"这条资产进没进套餐"。
    /// "这次会不会交付"是另一问（看 [`Self::delivery_bundles`] 那一侧）。
    /// 交付检查与资产视图都读这一处：各写一遍的话，"不交付"与"检查说它已进套餐"
    /// 会同时对同一份文件成立。
    pub fn bundled_asset_ids(&self) -> std::collections::BTreeSet<String> {
        self.bundles
            .items()
            .iter()
            .flat_map(|b| b.asset_refs.iter().map(|r| r.trim().to_lowercase()))
            .collect()
    }

    /// **进交付面的资产**：归属机型停用的资产也不进 —— 除非启用侧还在引用它
    /// （共享资产：`p1s-icon` 归 P1S，P2S / X1C 的 `icon` 也指向它）。
    pub fn delivery_assets(&self) -> Vec<&crate::presetdata::assets::Asset> {
        let used = self.referenced_by_enabled();
        self.assets
            .items()
            .iter()
            .filter(|a| {
                let Some(owner) = a
                    .machine_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return true; // 全局资产（品牌图 / 模型）不归某台机型
                };
                !self.machine_disabled(owner) || used.contains(&a.id.to_lowercase())
            })
            .collect()
    }

    /// 启用侧还在引用哪些资产（机型的 image / icon / imageVariant + 进交付的套餐引用）。
    fn referenced_by_enabled(&self) -> std::collections::BTreeSet<String> {
        let mut used: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut push = |id: Option<&str>| {
            if let Some(id) = id.map(str::trim).filter(|s| !s.is_empty()) {
                used.insert(id.to_lowercase());
            }
        };
        for m in self.catalog.machines().iter().filter(|m| m.enabled) {
            push(m.image.as_deref());
            push(m.icon.as_deref());
            push(m.image_variant.as_deref());
        }
        for b in self.delivery_bundles() {
            for r in &b.asset_refs {
                push(Some(r));
            }
        }
        used
    }

    /// 重读**同一个根**，载荷根跟着走。
    ///
    /// 重读只有这一条出口：盘上刚被别处改过（机型页直接写 `presets/`）时要靠它刷新。
    /// 走 [`Self::load_from`] 重新拼一个的话，**载荷根会悄悄丢掉** ——
    /// 表现是全部资产突然变成"文件不在"，而那种错查起来最费劲。
    pub fn reload(&self) -> Result<Self, AppError> {
        let mut p = Self::load_from(&self.root)?;
        if let Some(asset_root) = self.assets.asset_root() {
            p.set_asset_root(asset_root);
        }
        /* 草稿载荷根同样跟着走：改名还没保存时文件只活在影子里，
        撤销 / 重做后重读这一份还得找得到它（见 `Assets::locate`） */
        if let Some(draft_root) = self.assets.draft_root() {
            p.set_draft_asset_root(draft_root);
        }
        Ok(p)
    }

    /// 资产**载荷**根（`path` 那一栏的基准）。**可选，且由调用方给**。
    ///
    /// 定义（`presets/assets.toml`）与载荷（资产文件本体）是两个概念，即使今天同根：
    /// 工作台给的载荷根是仓库的 `presets/assets/`，而客户端这一轮
    /// **只释放定义、不释放文件本体**，所以它压根没有载荷根 —— 这时
    /// [`Assets::present`] 一律为 false，界面上表现为"文件还没到"，
    /// 而不是一个查不出来的状态。
    pub fn set_asset_root(&mut self, root: &Path) {
        self.assets.set_asset_root(root);
    }

    /// 资产的**草稿载荷根**（工作台影子树里那一份）。客户端不调 —— 它没有草稿
    pub fn set_draft_asset_root(&mut self, root: &Path) {
        self.assets.set_draft_root(root);
    }

    /// 写一个机型 / 版本的值，**写完落盘**（原子写）。
    ///
    /// 单条入口。**一次保存改一批值时不要循环调它** —— 那会把 56 KB 的
    /// `param_registry.toml` 写 N 遍，而且中途失败会留下"改了一半"的文件。
    /// 批量走 [`Self::apply_values`]。
    ///
    /// # 为什么 owner 必须在这一层查
    ///
    /// `machineVariants` 的键指向机型与版本，而那两样在另一个文件里。
    /// 写进一个不存在的键之后，下一次 [`Self::load_from`] 会被
    /// [`Self::check_cross_consistency`] 判成 `Corrupted` —— **整个工作台起不来**。
    /// 所以这一步不是"顺手校验"，是防止把数据写成一个自己都读不回来的状态。
    ///
    /// 写完**重读盘再由调用方返回界面**：界面显示的必须是落盘结果（doc §1 头一条纪律）
    pub fn set_variant(
        &mut self,
        key: &str,
        owner: &str,
        value: &serde_json::Value,
    ) -> Result<(), AppError> {
        self.apply_values(&[(key.to_owned(), owner.to_owned(), Some(value.clone()))])
    }

    /// 清空一个机型 / 版本的值（删键），写完落盘
    pub fn clear_variant(&mut self, key: &str, owner: &str) -> Result<(), AppError> {
        self.apply_values(&[(key.to_owned(), owner.to_owned(), None)])
    }

    /// 一批值一次落盘。元素可以是老式的 `(字段 key, owner, 值)` 三元组，
    /// 也可以是带跟随状态的 [`ValueEdit`]。
    ///
    /// # 为什么要有批量入口
    ///
    /// 一次「保存」常常是一片改动（改了一个机型基底，顺带调了三个版本）。
    /// 逐条调 [`Self::set_variant`] 的代价是把 56 KB 的文件写 N 遍 ——
    /// 不只是慢：**中途失败会留下一个"改了前三条、没改后两条"的文件**，
    /// 而那种状态没有任何判据能描述它。
    ///
    /// 这里的做法是：**先把 owner 全部校验完，再改内存里的文档，最后写一次**。
    /// 任何一条 owner 不合法 → 一个字节都不写。
    ///
    /// # 值与本版状态必须同一次落盘（2026-11-03）
    ///
    /// 「这一版跟不跟基底」现在是一条**写在文件里的状态**（`[params.follows]`），
    /// 它必须和值走**同一个 `write_back`**：分成两次写的话，中途失败会留下
    /// "值改了、状态还是跟随"，下一次改基底就把它覆盖回去 —— 那正是作者报的那个 bug。
    ///
    /// 注意「改内存」这一步之后若写盘失败，内存与盘会不一致 ——
    /// 调用方（`app::Ctx`）在保存后一律重读盘，所以那个窗口不会被看见
    pub fn apply_values<T>(&mut self, edits: &[T]) -> Result<(), AppError>
    where
        T: Clone + Into<ValueEdit>,
    {
        self.cast_values(edits)?;
        self.registry.write_back()
    }

    /// **只改内存里的文档，不写文件**（2026-11-03，内存编辑模型）。
    ///
    /// 校验规则、值与跟随状态一起落地，都与 [`Self::apply_values`] 逐字相同；
    /// 唯一差别是最后那一步 `write_back` 不在这里 —— 编辑时改内存、保存时才写盘。
    /// 见 `docs/WORKBENCH-EDITOR-MODEL.md` §1 / §3。
    pub fn cast_values<T>(&mut self, edits: &[T]) -> Result<(), AppError>
    where
        T: Clone + Into<ValueEdit>,
    {
        let edits: Vec<ValueEdit> = edits.iter().cloned().map(Into::into).collect();
        if edits.is_empty() {
            return Ok(());
        }
        // **先全查一遍再动手**：一条不合法就整批不写
        for e in &edits {
            self.check_owner_exists(&e.owner)?;
            if self.registry.param(&e.key).is_none() {
                return Err(AppError::invalid_argument(format!(
                    "字段定义里没有 {}",
                    e.key
                )));
            }
        }
        for e in &edits {
            match &e.action {
                ValueAction::Write(v) => self.registry.set_variant(&e.key, &e.owner, v)?,
                ValueAction::Clear => self.registry.clear_variant(&e.key, &e.owner)?,
                ValueAction::Keep => {}
            }
            if let Some(on) = e.resolved_follows() {
                self.registry.set_following(&e.key, &e.owner, on)?;
            }
        }
        Ok(())
    }

    /// **把内存里的文档写回盘**（2026-11-03）：保存那一步唯一的写文件动作。
    ///
    /// 与 [`Self::apply_values`] 拆开，是因为编辑期只改内存（[`Self::cast_values`]），
    /// 写盘只发生在「保存」。两者合起来才是老 `apply_values` 的语义 ——
    /// 谁要是把 `cast_values` 单独当保存用，改的东西就只停在内存里。
    pub fn write_back(&self) -> Result<(), AppError> {
        self.registry.write_back()
    }

    /// `A1` 要是真机型，`A1:FAST` 要是真机型的真版本
    fn check_owner_exists(&self, owner: &str) -> Result<(), AppError> {
        let (machine, version) = match owner.split_once(':') {
            Some((m, v)) => (m, Some(v)),
            None => (owner, None),
        };
        let m = self.catalog.machine(machine).ok_or_else(|| {
            AppError::not_found(format!("没有机型 {machine}")).with_detail(
                "值只能写在真机型或真版本上 —— 写别的会让下一次加载直接失败".to_owned(),
            )
        })?;
        if let Some(v) = version {
            if !m.versions.iter().any(|x| x.id == v) {
                return Err(AppError::not_found(format!("{machine} 没有版本 {v}"))
                    .with_detail("版本清单在机型文件的 [[versions]] 里".to_owned()));
            }
        }
        Ok(())
    }

    /// **机型引用的资产 id 必须存在**（b05 Task 9 / 8.6）。
    ///
    /// 今天机型的 `image` **一律为空**（整机图 2026-10-01 从台账剥离、搬进
    /// `src/app/assets/`），实际走这条的是 `icon`；image 这一支留着是因为字段还在，
    /// 哪天有产品级的机型图要登记回来（那时 `kind_of_asset` 也得跟着放开）。
    ///
    /// 存在性**分两级**（Task 11.6 同一口径）：
    ///
    /// - id 认不出来 ⇒ **error**。那是打错了字，与 `machineVariants` 的键写错同一类：
    ///   界面上只会表现为"那张图没了"，没有任何东西报错；
    /// - id 认得出、但文件还没搬进来 ⇒ **warning**（Task 11.1）。允许"先把关联建起来、
    ///   文件后补"（导入一张图之前就要能选机型），但**不许静默** ——
    ///   现在由 `wb_assets` 的 `present: false` 说出来，校验层接手后升成一条 warning。
    fn check_asset_refs(&self) -> Result<(), AppError> {
        for m in self.catalog.machines() {
            for (field, value) in [
                ("image", &m.image),
                ("imageVariant", &m.image_variant),
                ("icon", &m.icon),
            ] {
                let Some(id) = value.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                if self.assets.get(id).is_none() {
                    return Err(AppError::corrupted(format!(
                        "机型 {} 的 {field} 指向一个不存在的资产：{id}",
                        m.id
                    ))
                    .with_detail(
                        "资产定义在 presets/assets.toml。id 打错的后果是那张图/图标静默消失"
                            .to_owned(),
                    ));
                }
            }
            /* 版本级那一格（`[[versions]] image`）与机型级同一把尺：打错字的后果一样
            —— 那一版的图静默回落成机型图，看不出是打错了还是没配 */
            for v in &m.versions {
                let Some(id) = v.image.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                if self.assets.get(id).is_none() {
                    return Err(AppError::corrupted(format!(
                        "机型 {} 的版本 {} 的 image 指向一个不存在的资产：{id}",
                        m.id, v.id
                    ))
                    .with_detail(
                        "资产定义在 presets/assets.toml。版本图打错的后果是**静默回落成机型图** \
                         —— 界面上看不出是打错了字还是压根没配"
                            .to_owned(),
                    ));
                }
            }
        }
        /* 品牌图（`brands.toml` 的 `logo`）同样是跨文件引用：打错字的后果是**静默回落内置字标** */
        for b in self.catalog.brands() {
            let Some(id) = b.logo.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if self.assets.get(id).is_none() {
                return Err(AppError::corrupted(format!(
                    "品牌 {} 的 logo 指向一个不存在的资产：{id}",
                    b.id
                ))
                .with_detail(
                    "资产定义在 presets/assets.toml。品牌图打错的后果是**静默回落成内置字标** \
                     —— 界面上看不出是打错了字还是压根没配"
                        .to_owned(),
                ));
            }
        }
        Ok(())
    }

    /// **机型引用的板必须都能落地**（2026-10-02，与 [`Self::check_asset_refs`] 同一范式）。
    ///
    /// 三条：
    ///
    /// 1. `plateIds` 的每一项都要解析到 `presets/plates/*.toml` 里一块真实的板 ——
    ///    悬空引用只表现为「塔地图那层不出」，没有任何东西报错，所以升级成 error；
    /// 2. `defaultPlateId` 若写了，必须在 `plateIds` 里（默认板不在可用板列表里是打字错误）；
    /// 3. `defaultPlateId` 若写了，必须解析到真实板（同第 1 条）。
    ///    没有 `plateIds` 却写了 `defaultPlateId` 也归到第 2 条 —— 那条默认板无处可依。
    fn check_plate_refs(&self) -> Result<(), AppError> {
        for m in self.catalog.machines() {
            for id in &m.plate_ids {
                if self.catalog.plate(id).is_none() {
                    return Err(AppError::corrupted(format!(
                        "机型 {} 的 plateIds 指向一个不存在的板：{id}",
                        m.id
                    ))
                    .with_detail(
                        "板定义在 presets/plates/*.toml（一板一文件）。\
                         id 打错的后果是塔地图那一层静默消失"
                            .to_owned(),
                    ));
                }
            }
            let Some(default) = m
                .default_plate_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if !m.plate_ids.iter().any(|id| id == default) {
                return Err(AppError::corrupted(format!(
                    "机型 {} 的 defaultPlateId（{default}）不在 plateIds 里",
                    m.id
                ))
                .with_detail(
                    "默认板必须是这台机型 plateIds 里的一块 —— 否则塔地图会去选一块这台机器用不了的板"
                        .to_owned(),
                ));
            }
            if self.catalog.plate(default).is_none() {
                return Err(AppError::corrupted(format!(
                    "机型 {} 的 defaultPlateId 指向一个不存在的板：{default}",
                    m.id
                ))
                .with_detail("板定义在 presets/plates/*.toml（一板一文件）".to_owned()));
            }
        }
        Ok(())
    }

    /// **套餐域的引用必须都能落地**（b05 Task 10.5 / 10.7 / 10.8）。
    ///
    /// 三条，方向各不同：
    ///
    /// 1. **机型与版本 → 套餐**（10.5：悬空引用消除）。`defaultBundle` 与每个版本的
    ///    `recommendedBundle` 写着的 id 必须能在 `bundles.toml` 里查到 —— 悬空的时候
    ///    它们只是字符串，查不到只表现为"那台机器没有推荐套餐"，现在升级成 error
    ///    （doc §9：套餐定义落地后转为 error）。**空串跳过**（旧数据里那台四个字段皆空），
    ///    与 [`Self::check_asset_refs`] 同一口径 —— "没有"就该不写那一行；
    /// 2. **套餐 → 机型**（归属必须真实）。套餐的 `machineId` 指着不存在的机型，
    ///    与资产条目的假归属是同一类错（Task 8.8 那条的反方向）；
    /// 3. **套餐 → 资产**（10.7 后半 + 10.8）。每个 `assetRef` 必须解析到一条真实资产，
    ///    且**至少一条是 BBS 预设**（10.8）：MKP 侧 `use_ironing_path = true` 只在 BBS 侧
    ///    那组值成立时才有意义（doc §12.4），发了 MKP 不发 BBS，用户打出来的结果是错的。
    ///    这一条要看得见资产定义，所以放在这里而不是 [`super::bundles`] 的单文件检查里
    fn check_bundle_refs(&self) -> Result<(), AppError> {
        for m in self.catalog.machines() {
            if let Some(id) = non_empty(&m.default_bundle) {
                self.bundles.get(id).ok_or_else(|| {
                    AppError::corrupted(format!(
                        "机型 {} 的 defaultBundle 指向一个不存在的套餐：{id}",
                        m.id
                    ))
                    .with_detail("套餐定义在 presets/bundles.toml".to_owned())
                })?;
            }
            for v in &m.versions {
                if let Some(id) = non_empty(&v.recommended_bundle) {
                    self.bundles.get(id).ok_or_else(|| {
                        AppError::corrupted(format!(
                            "机型 {} 版本 {} 的 recommendedBundle 指向一个不存在的套餐：{id}",
                            m.id, v.id
                        ))
                        .with_detail("套餐定义在 presets/bundles.toml".to_owned())
                    })?;
                }
            }
        }

        for b in self.bundles.items() {
            self.catalog.machine(&b.machine_id).ok_or_else(|| {
                AppError::corrupted(format!(
                    "套餐 {} 的 machineId 指向一个不存在的机型：{}",
                    b.id, b.machine_id
                ))
            })?;

            let mut has_bbs = false;
            for r in &b.asset_refs {
                let a = self.assets.get(r).ok_or_else(|| {
                    AppError::corrupted(format!(
                        "套餐 {} 的 assetRefs 指向一个不存在的资产：{r}",
                        b.id
                    ))
                    .with_detail(
                        "资产定义在 presets/assets.toml；id 打错的后果是这套 BBS 预设静默缺席"
                            .to_owned(),
                    )
                })?;
                if a.kind == AssetKind::SlicerProfile && a.slicer.as_deref() == Some("bbs") {
                    has_bbs = true;
                }
            }
            if !has_bbs {
                return Err(AppError::corrupted(format!(
                    "套餐 {} 的 assetRefs 里没有一条 BBS 预设",
                    b.id
                ))
                .with_detail(
                    "套餐的内容就是 BBS 引用（doc §12.4）：MKP 预设与其配套 BBS 预设必须\
                     成套配发，发了 MKP 不发 BBS，用户打出来的结果是错的"
                        .to_owned(),
                ));
            }
        }
        Ok(())
    }

    /// 改一份套餐的文件清单（b05 Task 14 / P4：套餐内容编辑的领域入口）。
    ///
    /// 跨文件的两条判据在这里拦（加载期 [`Self::check_bundle_refs`] 的同款，方向相反：
    /// 那边拦「已写坏的定义读进来」，这边拦「写出去之前就不合格」）：
    ///
    /// 1. 每个 `assetRef` 必须解析到一条真实资产 —— id 打错的后果是这套 BBS 预设静默缺席；
    /// 2. 改完**至少一条 BBS 预设**（10.8：MKP 与 BBS 成套配发，发 MKP 不发 BBS，
    ///    用户打出来的结果是错的）。
    ///
    /// 全部通过才落一个文件（`bundles.toml`），由 [`super::bundles::Bundles::set_refs`]
    /// 保证内存与文档面一起改。内容没变就不写 —— `updatedAt` 不能被一次空操作刷新。
    ///
    /// `now_iso8601` 由**调用方**给（工作台给 `workbench::clock::now_iso8601()`）：
    /// 这一层不该为了写一个日期而把时间源也认下来 —— 与"根由调用方给"同一条纪律。
    pub fn set_bundle_refs(
        &mut self,
        bundle_id: &str,
        refs: &[String],
        now_iso8601: &str,
    ) -> Result<bool, AppError> {
        let Some(cur) = self.bundles.get(bundle_id) else {
            return Err(AppError::not_found(format!("查无此套餐：{bundle_id}")));
        };
        let same = |a: &[String], b: &[String]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|(x, y)| x.trim().to_lowercase() == y.trim().to_lowercase())
        };
        if same(&cur.asset_refs, refs) {
            return Ok(false);
        }

        // 先整套查一遍再动手：任何一条不合格就一个字节都不写（同 remove_asset 的纪律）
        let mut has_bbs = false;
        for r in refs {
            let a = self.assets.get(r.trim()).ok_or_else(|| {
                AppError::invalid_argument(format!(
                    "套餐 {bundle_id} 的 assetRef 指向一个不存在的资产：{r}"
                ))
                .with_detail("资产定义在 presets/assets.toml；引用必须先在资产库里登记".to_owned())
            })?;
            if a.kind == AssetKind::SlicerProfile && a.slicer.as_deref() == Some("bbs") {
                has_bbs = true;
            }
        }
        if !has_bbs {
            return Err(AppError::invalid_argument(format!(
                "套餐 {bundle_id} 的 assetRefs 里没有一条 BBS 预设"
            ))
            .with_detail(
                "套餐的内容就是 BBS 引用（doc §12.4）：MKP 预设与其配套 BBS 预设必须\
                 成套配发，发了 MKP 不发 BBS，用户打出来的结果是错的"
                    .to_owned(),
            ));
        }

        self.bundles.set_refs(bundle_id, refs, now_iso8601)?;
        self.bundles.write()?;
        Ok(true)
    }

    /// **新建一条套餐**（作者 2026-10-03：套餐页补 CRUD —— C15 的能力，产品侧真写）。
    ///
    /// 同 [`Self::set_bundle_refs`] 的两道闸：引用都要解析得到、至少一条 BBS
    /// （10.8 成套配发 —— 所以新建时就得挑内容，不能落一份空套餐出去）。
    /// id 走 [`bundles::check_bundle_id`] 的门槛且不与现有套餐撞（大小写不敏感）。
    pub fn add_bundle(
        &mut self,
        id: &str,
        machine_id: &str,
        display: &str,
        refs: &[String],
        now_iso8601: &str,
    ) -> Result<(), AppError> {
        bundles::check_bundle_id(id)?;
        if self.bundles.get(id).is_some() {
            return Err(AppError::invalid_argument(format!(
                "套餐 id 已经存在：{id}"
            )));
        }
        if self.catalog.machine(machine_id).is_none() {
            return Err(AppError::not_found(format!("没有机型 {machine_id}")));
        }
        if display.trim().is_empty() {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.bundle_display_missing",
                &[],
            )));
        }
        self.check_bundle_content(id, refs)?;
        self.bundles.add(Bundle {
            id: id.trim().to_owned(),
            display: display.trim().to_owned(),
            machine_id: machine_id.trim().to_owned(),
            asset_refs: refs.iter().map(|s| s.trim().to_owned()).collect(),
            updated_at: Some(now_iso8601.get(..10).unwrap_or(now_iso8601).to_owned()),
        })?;
        self.bundles.write()?;
        Ok(())
    }

    /// **改一条套餐的 id 与/或显示名**。
    ///
    /// id 被机型文件引用着（`defaultBundle` / `recommendedBundle`）—— 改 id 就要
    /// **连带重指**那 14 处引用，否则那些机型文件指向一条不存在的套餐（静默损坏）。
    /// 先改本文件、再逐台重指重写，两边都过了才算改了。
    pub fn rename_bundle(
        &mut self,
        id: &str,
        new_id: &str,
        display: Option<&str>,
        now_iso8601: &str,
    ) -> Result<(), AppError> {
        self.bundles.rename(id, new_id, display, now_iso8601)?;
        // 引用重指（大小写不敏感对上旧 id 的都换）。先在内存里改、逐台落盘
        let old = id.trim().to_lowercase();
        let same =
            |v: &Option<String>| v.as_deref().is_some_and(|s| s.trim().to_lowercase() == old);
        let touched: Vec<String> = self
            .catalog
            .machines()
            .iter()
            .filter(|m| {
                same(&m.default_bundle) || m.versions.iter().any(|v| same(&v.recommended_bundle))
            })
            .map(|m| m.id.clone())
            .collect();
        for mid in &touched {
            {
                let m = self.catalog.machine_mut(mid)?;
                if same(&m.default_bundle) {
                    m.set_default_bundle(Some(new_id))?;
                }
                let vids: Vec<String> = m
                    .versions
                    .iter()
                    .filter(|v| same(&v.recommended_bundle))
                    .map(|v| v.id.clone())
                    .collect();
                for vid in vids {
                    m.set_version_field(&vid, VersionField::RecommendedBundle, Some(new_id))?;
                }
            }
            self.catalog.write_machine(mid)?;
        }
        self.bundles.write()?;
        Ok(())
    }

    /// **复制一条套餐**：内容（assetRefs）与归属沿用，id 必须是新的。
    /// 复制出来的那份**不被任何版本指着** —— 指向是要人显式改的动作
    pub fn copy_bundle(
        &mut self,
        id: &str,
        new_id: &str,
        display: Option<&str>,
        now_iso8601: &str,
    ) -> Result<(), AppError> {
        bundles::check_bundle_id(new_id)?;
        let src = self
            .bundles
            .get(id)
            .ok_or_else(|| AppError::not_found(format!("查无此套餐：{id}")))?
            .clone();
        if self.bundles.get(new_id).is_some() {
            return Err(AppError::invalid_argument(format!(
                "套餐 id 已经存在：{new_id}"
            )));
        }
        self.bundles.add(Bundle {
            id: new_id.trim().to_owned(),
            display: display
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&src.display)
                .to_owned(),
            machine_id: src.machine_id.clone(),
            asset_refs: src.asset_refs.clone(),
            updated_at: Some(now_iso8601.get(..10).unwrap_or(now_iso8601).to_owned()),
        })?;
        self.bundles.write()?;
        Ok(())
    }

    /// **复制版本时顺手复制它指向的套餐**（2026-11-12，作者定「一版一套」）。
    ///
    /// 三步，任何一步失败整笔拒绝（内存改了一半的由命令层 `run_struct` 回滚）：
    ///
    /// 1. 版本定义沿用（[`Catalog::copy_version`]，行为不变，指针先沿用）；
    /// 2. 模板套餐复制一份，id = `{机型}_{新版本 id}`；
    /// 3. 套餐里**属于模板版本**的 `mkPreset` 登记换成本版本自己的
    ///    （新 id = `{机型小写}-{新版本小写}`，与现有 `a1-fastv3.3` 同形），
    ///    新版本 `recommendedBundle` 指过去。
    ///
    /// 模板没有套餐时什么都不建（`Ok(None)`）；模板套餐本来就没有 MKP 登记时沿用引用、
    /// 不造第二份（历史数据允许这种形状）；有登记但**不属于模板版本**时整笔拒绝 ——
    /// 把别的版本的登记挂到新版本上是错归属，不能猜。
    #[allow(clippy::too_many_arguments)]
    pub fn copy_version_with_bundle(
        &mut self,
        machine_id: &str,
        template_version_id: &str,
        new_version_id: &str,
        name: &str,
        tag: Option<&str>,
        description: Option<&str>,
        now_iso8601: &str,
    ) -> Result<Option<CopiedVersionBundle>, AppError> {
        let machine_id = machine_id.trim();
        let template_vid = template_version_id.trim();
        let new_vid = new_version_id.trim();

        /* 模板指着哪份套餐 —— 必须在写版本之前读：`copy_version` 会把它沿用到新版本上 */
        let template_bundle = self
            .catalog
            .machine(machine_id)
            .ok_or_else(|| AppError::not_found(format!("没有机型 {machine_id}")))?
            .versions
            .iter()
            .find(|v| v.id == template_vid)
            .and_then(|v| v.recommended_bundle.clone())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        self.catalog.machine_mut(machine_id)?.copy_version(
            template_vid,
            new_vid,
            name,
            tag,
            description,
        )?;

        let Some(src_bundle_id) = template_bundle else {
            return Ok(None);
        };
        let src = self.bundles.get(&src_bundle_id).cloned().ok_or_else(|| {
            AppError::corrupted(format!(
                "版本 {machine_id}/{template_vid} 的 recommendedBundle 指向一个不存在的套餐：{src_bundle_id}"
            ))
        })?;

        let bundle_id = format!("{machine_id}_{new_vid}");
        let new_asset_id = format!("{}-{}", machine_id.to_lowercase(), new_vid.to_lowercase());
        if self.bundles.get(&bundle_id).is_some() {
            return Err(AppError::invalid_argument(format!(
                "套餐 id 已经存在：{bundle_id}"
            )));
        }
        if self.assets.get(&new_asset_id).is_some() {
            return Err(AppError::invalid_argument(format!(
                "资产 id 已经存在：{new_asset_id}"
            )));
        }

        /* 模板套餐里的 MKP 登记：只认 `mkPreset`；有一条不属于模板版本就拒绝 */
        let mk_refs: Vec<&str> = src
            .asset_refs
            .iter()
            .map(String::as_str)
            .filter(|r| {
                self.assets
                    .get(r)
                    .is_some_and(|a| a.kind == AssetKind::MkPreset)
            })
            .collect();
        if !mk_refs.is_empty() {
            let all_belong = mk_refs.iter().all(|r| {
                self.assets.get(r).is_some_and(|a| {
                    a.version_id
                        .as_deref()
                        .is_some_and(|v| v.trim().eq_ignore_ascii_case(template_vid))
                })
            });
            if !all_belong {
                return Err(AppError::invalid_argument(format!(
                    "模板套餐 {src_bundle_id} 里有不属于版本 {template_vid} 的 MKP 登记"
                ))
                .with_detail(
                    "一版一套：套餐的 mkPreset 应当只归属模板版本 —— 换一份套餐再复制".to_owned(),
                ));
            }
        }

        let asset_id = if mk_refs.is_empty() {
            None
        } else {
            self.assets.add(Asset {
                id: new_asset_id.clone(),
                kind: AssetKind::MkPreset,
                machine_id: Some(machine_id.to_owned()),
                name: format!("{machine_id} {} 预设", name.trim()),
                path: String::new(),
                version_id: Some(new_vid.to_owned()),
                slicer: None,
                profile: None,
                delivery: Default::default(),
                calibration: String::new(),
                variants: Vec::new(),
            })?;
            Some(new_asset_id)
        };

        let refs: Vec<String> = src
            .asset_refs
            .iter()
            .map(|r| match &asset_id {
                Some(new_asset)
                    if self
                        .assets
                        .get(r)
                        .is_some_and(|a| a.kind == AssetKind::MkPreset) =>
                {
                    new_asset.clone()
                }
                _ => r.clone(),
            })
            .collect();
        self.bundles.add(Bundle {
            id: bundle_id.clone(),
            display: format!("{machine_id} {}", name.trim()),
            machine_id: machine_id.to_owned(),
            asset_refs: refs,
            updated_at: Some(now_iso8601.get(..10).unwrap_or(now_iso8601).to_owned()),
        })?;
        self.catalog.machine_mut(machine_id)?.set_version_field(
            new_vid,
            VersionField::RecommendedBundle,
            Some(&bundle_id),
        )?;

        Ok(Some(CopiedVersionBundle {
            bundle_id,
            asset_id,
        }))
    }

    /// **改版本 id 之后，把它独占的套餐一起改名**（2026-11-12）。
    ///
    /// 三条同时成立才动手，否则原样返回 `None`：
    ///
    /// 1. 这一版指着套餐（`recommendedBundle`）；
    /// 2. 套餐 id 就是 `{机型}_{旧版本 id}` 这个约定形状；
    /// 3. **只有这一版**指着它 —— 共用的套餐不跟着改，否则会把别的版本的指向一起改掉。
    ///
    /// 改名走 [`Self::rename_bundle`]：套餐 id 与机型文件里那几处引用一起换。
    pub fn rename_version_bundle(
        &mut self,
        machine_id: &str,
        old_vid: &str,
        new_vid: &str,
        now_iso8601: &str,
    ) -> Result<Option<(String, String)>, AppError> {
        let machine_id = machine_id.trim();
        let new_vid = new_vid.trim();
        let current = self
            .catalog
            .machine(machine_id)
            .ok_or_else(|| AppError::not_found(format!("没有机型 {machine_id}")))?
            .versions
            .iter()
            .find(|v| v.id == new_vid)
            .and_then(|v| v.recommended_bundle.clone())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let Some(bundle_id) = current else {
            return Ok(None);
        };
        let want = format!("{machine_id}_{}", old_vid.trim());
        if !bundle_id.eq_ignore_ascii_case(&want) {
            return Ok(None);
        }
        let users = self
            .catalog
            .machines()
            .iter()
            .flat_map(|m| m.versions.iter())
            .filter(|v| {
                v.recommended_bundle
                    .as_deref()
                    .is_some_and(|b| b.trim().eq_ignore_ascii_case(&bundle_id))
            })
            .count();
        if users != 1 {
            return Ok(None);
        }
        let new_id = format!("{machine_id}_{new_vid}");
        self.rename_bundle(&bundle_id, &new_id, None, now_iso8601)?;
        Ok(Some((bundle_id, new_id)))
    }

    /// **删一条套餐**。被机型默认或任何版本指着时**整次拒绝**并点名 ——
    /// 静默删掉会让那些版本生成时一条 BBS 都拿不到（10.8 的静默漏洞）。
    /// 出路：去套餐页把指向逐个取消（版本回到机型默认），或改指别的套餐
    pub fn remove_bundle(&mut self, id: &str) -> Result<(), AppError> {
        let want = id.trim().to_lowercase();
        let same = |v: &Option<String>| {
            v.as_deref()
                .is_some_and(|s| s.trim().to_lowercase() == want)
        };
        let mut holders: Vec<String> = Vec::new();
        for m in self.catalog.machines() {
            if same(&m.default_bundle) {
                holders.push(format!("机型 {} 的 defaultBundle", m.id));
            }
            for v in &m.versions {
                if same(&v.recommended_bundle) {
                    holders.push(format!("版本 {}/{}", m.id, v.id));
                }
            }
        }
        if !holders.is_empty() {
            return Err(
                AppError::invalid_argument(format!("套餐 {id} 还被引用着，不能删"))
                    .with_detail(holders.join("、")),
            );
        }
        self.bundles.remove(id)?;
        self.bundles.write()?;
        Ok(())
    }

    /// 改一条资产的**交付档位**（`download` ↔ `bundled`），落盘。
    /// 守卫在 [`Assets::set_delivery`]（mkPreset 不许随包）
    /// 把某条资产的 `path` 换成新图（旧图进同族），并落盘台账。
    pub fn adopt_asset_path(&mut self, id: &str, new_rel: &str) -> Result<(), AppError> {
        self.assets.adopt_path(id, new_rel)?;
        self.assets.write()?;
        Ok(())
    }

    /// 把一个新产出的派生件记进同族留档（不改当前选用）。
    pub fn add_asset_variant(&mut self, id: &str, rel: &str) -> Result<(), AppError> {
        self.assets.add_variant(id, rel)?;
        self.assets.write()?;
        Ok(())
    }

    /// 从留档里抹掉一项。
    pub fn drop_asset_variant(&mut self, id: &str, rel: &str) -> Result<(), AppError> {
        self.assets.remove_variant(id, rel)?;
        self.assets.write()?;
        Ok(())
    }

    /// 切换同族里"当前选用"的那张，并落盘台账。
    pub fn switch_asset_variant(&mut self, id: &str, rel: &str) -> Result<(), AppError> {
        self.assets.switch_variant(id, rel)?;
        self.assets.write()?;
        Ok(())
    }

    pub fn set_asset_delivery(&mut self, id: &str, delivery: &str) -> Result<(), AppError> {
        let d = match delivery.trim() {
            "download" => crate::presetdata::assets::Delivery::Download,
            "bundled" => crate::presetdata::assets::Delivery::Bundled,
            other => {
                return Err(AppError::invalid_argument(format!(
                    "交付档位只有 download / bundled，收到：{other}"
                )))
            }
        };
        self.assets.set_delivery(id, d)?;
        self.assets.write()?;
        Ok(())
    }

    /// **给一批资产改名**（作者 2026-11-19）：一条命令 = 一条撤销 = 一次保存才落盘。
    ///
    /// 这里只改台账（`path` / `name` 那一格）—— 资产文件本体的搬动在命令层
    /// （`workbench::app::assets::wb_rename_assets`），这一层看不见影子树。
    /// 名字 → 路径的换算复用 [`crate::presetdata::assets::renamed_path`]，
    /// 不在这里再写一遍。
    pub fn rename_assets(&mut self, items: &[(String, String)]) -> Result<(), AppError> {
        if items.is_empty() {
            return Ok(());
        }
        for (id, name) in items {
            self.assets.rename(id, name)?;
        }
        /* 改名可能让"未分组资产的干名"与某个组 id 撞车（check_groups 第 6 条）——
        写盘前先过一遍，坏值整次拒绝（内存那一半由命令层回滚） */
        self.assets.check_after_edit()?;
        self.assets.write()
    }

    /// **新建或改写一个分组**（作者 2026-10-16），落盘。
    ///
    /// 守卫全在 [`Assets::upsert_group`]（成员必须在同一目录 / 一张资产至多属一组 /
    /// id 得能当文件名）—— 这里只管"改完就写"。
    pub fn set_group(
        &mut self,
        group: crate::presetdata::Group,
        order: Option<usize>,
    ) -> Result<(), AppError> {
        self.assets.upsert_group_at(group, order)?;
        self.assets.write()?;
        Ok(())
    }

    /// 删掉一个分组，落盘。**成员原地变回"未分组"** —— 资产一条不动
    /// （分组是登记，不是归属：删组不该顺手把图删了）。
    pub fn remove_group(&mut self, id: &str) -> Result<(), AppError> {
        self.assets.remove_group(id)?;
        self.assets.write()?;
        Ok(())
    }

    /// 新建套餐那两道闸（[`Self::add_bundle`] 与 [`Self::set_bundle_refs`] 共用）：
    /// 每条引用都解析得到、至少一条 BBS
    fn check_bundle_content(&self, bundle_id: &str, refs: &[String]) -> Result<(), AppError> {
        let mut has_bbs = false;
        for r in refs {
            let a = self.assets.get(r.trim()).ok_or_else(|| {
                AppError::invalid_argument(format!(
                    "套餐 {bundle_id} 的 assetRef 指向一个不存在的资产：{r}"
                ))
                .with_detail("资产定义在 presets/assets.toml；引用必须先在资产库里登记".to_owned())
            })?;
            if a.kind == AssetKind::SlicerProfile && a.slicer.as_deref() == Some("bbs") {
                has_bbs = true;
            }
        }
        if !has_bbs {
            return Err(AppError::invalid_argument(format!(
                "套餐 {bundle_id} 的 assetRefs 里没有一条 BBS 预设"
            ))
            .with_detail(
                "套餐的内容就是 BBS 引用（doc §12.4）：MKP 预设与其配套 BBS 预设必须\
                 成套配发，发了 MKP 不发 BBS，用户打出来的结果是错的"
                    .to_owned(),
            ));
        }
        Ok(())
    }

    /// **把一批版本指到这份套餐**（作者 2026-10-03：多选 + 确认）。
    ///
    /// 一次手势 = 一次落盘序列：逐台机型文件改 `recommendedBundle`，
    /// **已经指着它的跳过**（空操作不写盘）。返回真正改动的 uid 列表 ——
    /// 界面拿它回答「哪些被影响了」。
    ///
    /// **不限机型**（作者：「不应该限制」）：一版一套的约束只有「一个版本只指
    /// 一个套餐」，套餐可以被任何版本指向。
    pub fn assign_versions(
        &mut self,
        bundle_id: &str,
        uids: &[String],
    ) -> Result<Vec<String>, AppError> {
        if self.bundles.get(bundle_id).is_none() {
            return Err(AppError::not_found(format!("查无此套餐：{bundle_id}")));
        }
        // 先整套查一遍：任何一条不合格就一个字节都不写（同 set_bundle_refs 的纪律）
        let mut plan: Vec<(String, String, String)> = Vec::new();
        for uid in uids {
            let (mid, vid) = uid.trim().split_once('/').ok_or_else(|| {
                AppError::invalid_argument(format!("版本 uid 形状不对：{uid}（要 机型/版本）"))
            })?;
            let m = self
                .catalog
                .machine(mid)
                .ok_or_else(|| AppError::not_found(format!("版本 {uid} 的机型 {mid} 不存在")))?;
            if !m.versions.iter().any(|v| v.id == vid) {
                return Err(AppError::not_found(format!("{mid} 没有叫 {vid} 的版本")));
            }
            plan.push((mid.to_owned(), vid.to_owned(), uid.trim().to_owned()));
        }

        let mut changed: Vec<String> = Vec::new();
        for (mid, vid, uid) in plan {
            {
                let m = self.catalog.machine_mut(&mid)?;
                if m.versions
                    .iter()
                    .find(|v| v.id == vid)
                    .and_then(|v| v.recommended_bundle.as_deref())
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case(bundle_id))
                {
                    continue; // 已经指着它 —— 空操作
                }
                m.set_version_field(&vid, VersionField::RecommendedBundle, Some(bundle_id))?;
            }
            self.catalog.write_machine(&mid)?;
            changed.push(uid);
        }
        Ok(changed)
    }

    /// **谁在用它**（b05 Task 9.4，套餐那一档 b05 Task 10）：删资产之前必须先问这一条。
    ///
    /// 删掉一张还被机型引用着的图，界面上只表现为"那台机型的图没了" ——
    /// 与 `machineVariants` 的孤儿同一类：不报错，只是没了。
    pub fn asset_usage(&self, id: &str) -> Result<AssetUsage, AppError> {
        if self.assets.get(id).is_none() {
            return Err(AppError::not_found(format!("没有资产 {id}")));
        }
        let want = id.trim().to_lowercase();
        let same = |v: &Option<String>| {
            v.as_deref()
                .is_some_and(|s| s.trim().to_lowercase() == want)
        };

        let machines: Vec<String> = self
            .catalog
            .machines()
            .iter()
            .filter(|m| same(&m.image) || same(&m.icon))
            .map(|m| m.id.clone())
            .collect();

        // 引用它的套餐：`assetRefs` 里写着这个 id 的。反查的是**套餐 id**，
        // 因为那是机型文件引用的东西 —— 人拿着它去机型文件里能找到出处
        let bundles: Vec<String> = self
            .bundles
            .items()
            .iter()
            .filter(|b| b.asset_refs.iter().any(|r| r.trim().to_lowercase() == want))
            .map(|b| b.id.clone())
            .collect();

        Ok(AssetUsage { machines, bundles })
    }

    /// 反查这个资产还有谁在用；有人用就拒绝，并说出是谁（b05 Task 9.5）
    fn refuse_if_used(&self, id: &str) -> Result<(), AppError> {
        let usage = self.asset_usage(id)?;
        if usage.machines.is_empty() && usage.bundles.is_empty() {
            return Ok(());
        }
        Err(
            AppError::invalid_argument(format!("资产 {id} 还被引用着，不能删")).with_detail(
                format!(
                    "引用它的机型：{}；套餐：{}",
                    if usage.machines.is_empty() {
                        "（无）".to_owned()
                    } else {
                        usage.machines.join("、")
                    },
                    if usage.bundles.is_empty() {
                        "（无）".to_owned()
                    } else {
                        usage.bundles.join("、")
                    }
                ),
            ),
        )
    }

    /// 删一条资产，**先反查**（b05 Task 9.5）：有人引用就拒绝，并说出是谁
    pub fn remove_asset(&mut self, id: &str) -> Result<(), AppError> {
        self.refuse_if_used(id)?;
        self.assets.remove(id)?;
        self.assets.write()
    }

    /// 归属这一版的资产 id（`mkPreset` 那类，靠「机型 + 版本」定位产物）。
    ///
    /// 与 [`Self::remove_assets_of_version`] 同一个筛选口 —— 确认框列出来的那一批
    /// 必须就是删除时真会动的那一批，两处各写一遍迟早会分叉。
    pub fn assets_of_version(&self, machine_id: &str, version_id: &str) -> Vec<String> {
        self.assets
            .items()
            .iter()
            .filter(|a| a.kind == AssetKind::MkPreset)
            .filter(|a| {
                a.machine_id.as_deref().map(str::trim) == Some(machine_id.trim())
                    && a.version_id.as_deref().map(str::trim) == Some(version_id.trim())
            })
            .map(|a| a.id.clone())
            .collect()
    }

    /// 删掉归属这一版的资产记录（**删版本时的连带**）：先从套餐里摘掉引用，再删记录。
    ///
    /// 版本没了，这些记录就指着一个不存在的对象 —— [`Self::check_cross_consistency`]
    /// 会把整份数据判成 Corrupted，工作台下次启动直接起不来。所以不能留在盘上。
    ///
    /// # 为什么先摘套餐的引用
    ///
    /// 套餐的 `assetRefs` 指向这一版的 MKP 预设。版本一删那条引用就指向空气，
    /// 加载期 [`Self::check_bundle_refs`] 当场判错。让用户自己去套餐页摘，
    /// 是把一次删除拆成两次体力活；这里替他摘掉，确认框已经列给用户看过。
    ///
    /// 摘引用走 [`Self::set_bundle_refs`]，所以「至少一条 BBS」（10.8 成套配发）
    /// 那道闸照样生效：**摘成空套餐时整次拒绝** —— 那条套餐该由人去处理，
    /// 不是这里替它决定留一份没有 BBS 的套餐。
    ///
    /// 仍被机型引用的**不删**：与 [`Self::remove_asset`] 同一道闸（MKP 预设
    /// 不会被机型直接引用，留着这条是为了"归属 ≠ 引用"两种关系不混）。
    ///
    /// 这一版本来就没有归属资产时返回空结果（不是错误）。
    pub fn remove_assets_of_version(
        &mut self,
        machine_id: &str,
        version_id: &str,
        now_iso8601: &str,
    ) -> Result<VersionAssetsRemoved, AppError> {
        let owned = self.assets_of_version(machine_id, version_id);
        if owned.is_empty() {
            return Ok(VersionAssetsRemoved::default());
        }

        /* ① 先把要摘的套餐算清楚，再动手：中途失败会留下"套餐改了一半、资产还在" */
        let mut plan: Vec<(String, Vec<String>)> = Vec::new();
        let mut detached: Vec<(String, String)> = Vec::new();
        for b in self.bundles.items() {
            let dropped: Vec<String> = owned
                .iter()
                .filter(|o| {
                    b.asset_refs
                        .iter()
                        .any(|r| r.trim().eq_ignore_ascii_case(o))
                })
                .cloned()
                .collect();
            if dropped.is_empty() {
                continue;
            }
            let next: Vec<String> = b
                .asset_refs
                .iter()
                .filter(|r| !owned.iter().any(|o| r.trim().eq_ignore_ascii_case(o)))
                .cloned()
                .collect();
            for a in dropped {
                detached.push((b.id.clone(), a));
            }
            plan.push((b.id.clone(), next));
        }
        for (bid, refs) in plan {
            self.set_bundle_refs(&bid, &refs, now_iso8601)?;
        }

        /* ② 摘完之后还会被机型引用的不删（与 remove_asset 同一道闸） */
        for id in &owned {
            self.refuse_if_used(id)?;
        }
        for id in &owned {
            self.assets.remove(id)?;
        }
        self.assets.write()?;
        Ok(VersionAssetsRemoved {
            removed: owned,
            detached,
        })
    }

    /// 删掉这个版本在所有参数表里的记录（值 / 范围 / 跟随），返回动过的字段 key。
    ///
    /// 与 [`Self::remove_assets_of_version`] 同一条理由：版本没了，`A1:FAST` 这样的键
    /// 就指向不存在的对象，下一次加载判 Corrupted。写盘由调用方做 ——
    /// 删版本要一次提交三个文件（机型 / 参数注册表 / 资产台账）。
    pub fn drop_version_overrides(
        &mut self,
        machine_id: &str,
        version_id: &str,
    ) -> Result<Vec<String>, AppError> {
        self.registry
            .drop_owner(&format!("{machine_id}:{version_id}"))
    }

    /// 改一个版本的 id：机型文件那一格 + 参数四张表的键 + 归属资产的 `versionId`。
    ///
    /// 三处必须一起改：`A1:OLD` 这种键散在参数表与资产归属里，漏一处下一次加载
    /// [`Self::check_cross_consistency`] 就判 `Corrupted`（整个工作台起不来）。
    /// 写盘由调用方做 —— 一条命令三份文件，失败由 `run_struct` 按 before 回滚。
    ///
    /// 顺序是先过机型那一关（主键合法性、机型内重名）：它不合法就一个字节都不动。
    /// 参数与资产只是"跟着搬"，不会反过来让 id 变合法。
    pub fn rename_version_uid(
        &mut self,
        machine_id: &str,
        old_version_id: &str,
        new_version_id: &str,
    ) -> Result<VersionRenamed, AppError> {
        let old_vid = old_version_id.trim();
        let new_vid = new_version_id.trim();
        self.catalog
            .machine_mut(machine_id)?
            .rename_version(old_vid, new_vid)?;

        if old_vid == new_vid {
            return Ok(VersionRenamed::default());
        }
        let old_uid = format!("{machine_id}:{old_vid}");
        let new_uid = format!("{machine_id}:{new_vid}");
        let params = self.registry.rename_owner(&old_uid, &new_uid)?;
        let assets = self
            .assets
            .rename_version_owner(machine_id, old_vid, new_vid)?;
        Ok(VersionRenamed { params, assets })
    }

    /// 跨文件那一条：`machineVariants` 的键必须是真的机型或真的机型版本。
    ///
    /// 这是**最容易悄悄坏掉**的一条。键写错一个字母（`"A1_Mini:FAST"`）不会有任何报错 ——
    /// 三步归并（doc §3.3）会把它当成一台不存在的机型的覆盖，然后它既不进任何机型的基底、
    /// 也不进任何版本的覆盖，那个值就凭空消失了。界面上看起来只是"这一项用的是出厂默认"。
    ///
    /// 它只能在这一层查：字段定义在 `registry`，机型与版本在 `catalog`，
    /// 分开读的话没有任何时刻能把两边放在一起看
    pub fn check_cross_consistency(&self) -> Result<(), AppError> {
        let machines: Vec<&str> = self
            .catalog
            .machines()
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        let keys = self.catalog.machine_keys();

        // 资产条目归属的机型必须存在（b05 Task 8）。与下面那条同一类错：
        // 写一个不存在的机型 id，界面上只表现为"这台机型的图没了"，没有任何东西报错
        self.assets.check_against_machines(&machines)?;
        // MKP 预设的「归属版本」必须真实存在（作者 2026-10-03：这一类靠
        // machineId + versionId 定位那一版的产物）—— 指向不存在的版本，界面上只会
        // 表现为「这一版没有徽章」，而没有任何东西报错
        for a in self.assets.items() {
            if a.kind != crate::presetdata::AssetKind::MkPreset {
                continue;
            }
            let (Some(mid), Some(vid)) = (
                a.machine_id.as_deref().map(str::trim),
                a.version_id.as_deref().map(str::trim),
            ) else {
                continue; // 形状那条（check_one）已经报过了
            };
            let known = self
                .catalog
                .machine(mid)
                .is_some_and(|m| m.versions.iter().any(|v| v.id == vid));
            if !known {
                return Err(AppError::corrupted(format!(
                    "资产 {} 归属的版本不存在：{mid}/{vid}",
                    a.id
                ))
                .with_detail(
                    "MKP 预设在台账里靠「机型 + 版本」定位那一版的产物 —— \
                     版本 id 写错的话它指向的是空气"
                        .to_owned(),
                ));
            }
        }
        // 反方向：机型引用的资产 id 必须存在（b05 Task 9 / 8.6）
        self.check_asset_refs()?;
        // 机型引用的板 id 必须存在（2026-10-02，与 check_asset_refs 同一范式）
        self.check_plate_refs()?;
        // 套餐域：机型/版本 → 套餐、套餐 → 机型、套餐 → 资产（b05 Task 10.5/10.7/10.8）
        self.check_bundle_refs()?;
        // 图片教程：每一页引用的资产必须是台账里的 guide
        self.tutorials.check_assets(&self.assets)?;

        for p in self.registry.params() {
            /* `[params.follows]` 与 `machineVariants` 同一口径：认不出的版本写在里面，
            界面会显示「跟随」而作者以为他刚点了「不跟随」—— 静默的错状态比报错更贵 */
            if let Some(uid) =
                crate::presetdata::follows::unknown_uids(&p.follows, |u| keys.contains(u)).first()
            {
                return Err(AppError::corrupted(format!(
                    "{} 的 follows 里有一个认不出的版本：{uid}",
                    p.key
                ))
                .with_detail(
                    "只有真机型版本能记跟随状态（形状是 `机型:版本id`）。\
                     认不出的 uid 永远不会生效，界面上会显示「跟随基底」，而其实那条记录谁都不读",
                ));
            }
            for (name, map) in [
                ("machineVariants", &p.machine_variants),
                ("machineMinVariants", &p.machine_min_variants),
                ("machineMaxVariants", &p.machine_max_variants),
            ] {
                for k in map.keys() {
                    let ok = if k.contains(':') {
                        keys.contains(k)
                    } else {
                        machines.contains(&k.as_str())
                    };
                    if !ok {
                        return Err(AppError::corrupted(format!(
                            "{} 的 {name} 里有一个认不出的键：{k}",
                            p.key
                        ))
                        .with_detail(
                            "键要么是机型 id（A1），要么是机型:版本（A1:FASTV3.3）。\
                             认不出的键会在归并时凭空消失，界面上只看得到「这一项用的是出厂默认」",
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// 删掉这个版本会**一起清掉**哪些参数记录。
    ///
    /// # 为什么这件事必须跨层问
    ///
    /// `[params.machineVariants]` 的键有两种形状：`A1`（整台机型）和 `A1:STANDARD`（某一版）。
    /// 后者指向一个具体版本 —— **版本删了，键还在**，于是它成了指向不存在对象的引用。
    ///
    /// 这种损坏的恶性在于它**不报错**：解析照样通过，只是那一项在那台机器上悄悄不生效了。
    /// 但真到了删的时候，这些键**必须一起删掉**（见 [`Self::drop_version_overrides`]）——
    /// 留着它们下一次加载会判 Corrupted。所以这里返回的是"会跟着消失的那几项"，
    /// 删之前先摆给人看：那是他钉在这一版上的参数值。
    ///
    /// 返回的是**字段的 key**（`wiping.wiper_x` 这种），因为那是用户能据以行动的单位。
    /// 判据与 [`Self::drop_version_overrides`] 同一套（四张表）。
    pub fn orphans_if_version_removed(&self, machine_id: &str, version_id: &str) -> Vec<String> {
        let needle = format!("{machine_id}:{version_id}");
        self.registry
            .params()
            .iter()
            .filter(|p| {
                p.machine_variants.contains_key(&needle)
                    || p.machine_min_variants.contains_key(&needle)
                    || p.machine_max_variants.contains_key(&needle)
                    || p.follows.contains_key(&needle)
            })
            .map(|p| p.key.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真数据上的对齐检查。定位不到就**说清楚这条没执行**，不当成通过 ——
    /// 静默 skip 是这个项目里反复踩过的坑
    fn real() -> Option<Presets> {
        let root = repo_presets_root()?;
        Some(Presets::load_from(&root).expect("presets/ 里的机型目录读不齐"))
    }

    /* ---------- 套餐 CRUD（2026-10-03，夹具级） ---------- *
     * 全部写在 `workbench` feature 下：夹具与时间源都住在工作台那一侧，
     * 这一层刻意不认它们（写路径的日期由调用方给）—— 与
     * `set_bundle_refs_replaces_the_list_or_refuses` 同一条理由 */

    #[cfg(feature = "workbench")]
    fn now() -> String {
        crate::workbench::clock::now_iso8601()
    }

    /// 新建的四道闸 + 正路径。**新建时就得挑内容**：落一份空套餐出去，
    /// 下一次加载就会被「成套配发」判据拦住 —— 所以闸在写之前而不是读的时候
    #[cfg(feature = "workbench")]
    #[test]
    fn a_new_bundle_needs_a_bbs_a_real_machine_and_a_free_id() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;

        // 空内容 / 没有 BBS / 引用不存在 / 机型不存在 / id 撞 —— 各拦一次
        assert!(p.add_bundle("A1_NEW", "A1", "新套餐", &[], &now()).is_err());
        assert!(p
            .add_bundle("A1_NEW", "A1", "新套餐", &["a1-icon".to_owned()], &now())
            .is_err());
        assert!(p
            .add_bundle("A1_NEW", "A1", "新套餐", &["ghost".to_owned()], &now())
            .is_err());
        assert!(p
            .add_bundle(
                "A1_NEW",
                "NOPE",
                "新套餐",
                &["a1-bbs-04-020".to_owned()],
                &now()
            )
            .is_err());
        assert!(p
            .add_bundle(
                "A1_default",
                "A1",
                "新套餐",
                &["a1-bbs-04-020".to_owned()],
                &now()
            )
            .is_err());

        // 正路径：落盘重读真的有了，refs 沿用
        p.add_bundle(
            "A1_NEW",
            "A1",
            "新套餐",
            &[
                "a1-standard-bbs-placeholder".to_owned(),
                "a1-bbs-04-020".to_owned(),
            ],
            &now(),
        )
        .expect_err("夹具里没有 mkPreset 资产，先只用 BBS");
        p.add_bundle(
            "A1_NEW",
            "A1",
            "新套餐",
            &["a1-bbs-04-020".to_owned(), "p1s-bbs-02-010".to_owned()],
            &now(),
        )
        .expect("新建");
        let again = Presets::load_from(p.root()).expect("重读");
        let b = again.bundles.get("A1_NEW").expect("落盘之后重读得到");
        assert_eq!(b.machine_id, "A1");
        assert_eq!(b.asset_refs.len(), 2);
    }

    /// **改 id 要连带重指机型文件**：defaultBundle 与各版本的 recommendedBundle
    /// 一起换、一起落盘 —— 只改 bundles.toml 的话，机型文件指向一条不存在的套餐
    /// （静默损坏：生成时那条 BBS 就没了）
    #[cfg(feature = "workbench")]
    #[test]
    fn renaming_a_bundle_repoints_the_machine_files() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;

        p.rename_bundle("A1_default", "A1_BASE", Some("基础套餐"), &now())
            .expect("改名");
        let again = Presets::load_from(p.root()).expect("重读");
        let a1 = again.catalog.machine("A1").expect("A1 在");
        assert_eq!(
            a1.default_bundle.as_deref(),
            Some("A1_BASE"),
            "机型默认跟着改"
        );
        for v in &a1.versions {
            assert_eq!(
                v.recommended_bundle.as_deref(),
                Some("A1_BASE"),
                "版本 {} 的指向跟着改",
                v.id
            );
        }
        assert_eq!(
            again.bundles.get("A1_BASE").expect("新 id 在").display,
            "基础套餐"
        );
        assert!(again.bundles.get("A1_default").is_none(), "旧 id 没了");
        let expected_today = now();
        assert_eq!(
            again.bundles.get("A1_BASE").unwrap().updated_at.as_deref(),
            Some(expected_today[..10].to_owned()).as_deref(),
            "内容变了 updatedAt 要盖今天"
        );
    }

    /// 复制：内容沿用、id 必须是新的、**复制出来的那份没人指着**
    #[cfg(feature = "workbench")]
    #[test]
    fn copying_a_bundle_keeps_the_refs_and_stays_unreferenced() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;
        p.copy_bundle("A1_default", "A1_COPY", None, &now())
            .expect("复制");
        let mut again = Presets::load_from(p.root()).expect("重读");
        let src = again.bundles.get("A1_default").expect("原份还在");
        let copied = again.bundles.get("A1_COPY").expect("新份在");
        assert_eq!(copied.asset_refs, src.asset_refs, "内容照抄");
        assert_eq!(copied.machine_id, src.machine_id);
        // 没有任何机型 / 版本指着它
        for m in again.catalog.machines() {
            assert_ne!(m.default_bundle.as_deref(), Some("A1_COPY"));
            for v in &m.versions {
                assert_ne!(v.recommended_bundle.as_deref(), Some("A1_COPY"));
            }
        }
        assert!(
            again
                .copy_bundle("A1_default", "A1_COPY", None, &now())
                .is_err(),
            "撞 id 拒"
        );
    }

    /// 给夹具里的 `A1/FAST` 造一份**它自己的套餐**：BBS + 属于它自己的 MKP 登记。
    /// 形状照真数据（`A1_FASTV3.3` = `a1-fastv3.3` + `a1-bbs-04-020`）。
    #[cfg(feature = "workbench")]
    fn give_a1_fast_its_own_bundle(p: &mut Presets) {
        p.assets
            .add(Asset {
                id: "a1-fast".to_owned(),
                kind: AssetKind::MkPreset,
                machine_id: Some("A1".to_owned()),
                name: "A1 高速版 预设".to_owned(),
                path: String::new(),
                version_id: Some("FAST".to_owned()),
                slicer: None,
                profile: None,
                delivery: Default::default(),
                calibration: String::new(),
                variants: Vec::new(),
            })
            .expect("mkPreset 登记");
        p.bundles
            .add(Bundle {
                id: "A1_FAST".to_owned(),
                display: "A1 高速版".to_owned(),
                machine_id: "A1".to_owned(),
                asset_refs: vec!["a1-fast".to_owned(), "a1-bbs-04-020".to_owned()],
                updated_at: Some("2026-07-12".to_owned()),
            })
            .expect("套餐");
        p.catalog
            .machine_mut("A1")
            .unwrap()
            .set_version_field("FAST", VersionField::RecommendedBundle, Some("A1_FAST"))
            .expect("指向");
    }

    /// **复制版本时顺手复制它的套餐**（2026-11-12，「一版一套」）。
    ///
    /// 新套餐 id = `{机型}_{新版本}`，MKP 登记换成本版本自己的（`{机型小写}-{版本小写}`），
    /// 模板那份一个字节不动。写回去还要能读回来 —— `mkPreset` 带 `path` 会被加载期拦住。
    #[cfg(feature = "workbench")]
    #[test]
    fn copying_a_version_also_copies_its_bundle_and_mkp_registration() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;
        give_a1_fast_its_own_bundle(&mut p);

        let copied = p
            .copy_version_with_bundle("A1", "FAST", "COPYTEST", "复制测试", None, None, &now())
            .expect("复制")
            .expect("模板有套餐 → 必须建一份");

        assert_eq!(copied.bundle_id, "A1_COPYTEST");
        assert_eq!(copied.asset_id.as_deref(), Some("a1-copytest"));

        let v = p
            .catalog
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == "COPYTEST")
            .expect("新版本在");
        assert_eq!(v.recommended_bundle.as_deref(), Some("A1_COPYTEST"));

        let b = p.bundles.get("A1_COPYTEST").expect("新套餐在");
        assert_eq!(b.display, "A1 复制测试");
        assert_eq!(
            b.asset_refs,
            vec!["a1-copytest".to_owned(), "a1-bbs-04-020".to_owned()],
            "BBS 照抄；MKP 登记换成新版本自己的"
        );

        let a = p.assets.get("a1-copytest").expect("新登记在");
        assert_eq!(a.kind, AssetKind::MkPreset);
        assert_eq!(a.version_id.as_deref(), Some("COPYTEST"));
        assert_eq!(a.path, "", "mkPreset 不写 path");

        /* 模板那份不动 */
        assert_eq!(
            p.bundles.get("A1_FAST").unwrap().asset_refs,
            vec!["a1-fast".to_owned(), "a1-bbs-04-020".to_owned()]
        );
        assert_eq!(
            p.assets.get("a1-fast").unwrap().version_id.as_deref(),
            Some("FAST")
        );

        /* 写回去再读：`mkPreset` 的 `path` / `versionId` 形状由加载期判据钉着 */
        p.catalog.write_machine("A1").unwrap();
        p.bundles.write().unwrap();
        p.assets.write().unwrap();
        let again = Presets::load_from(p.root()).expect("写回去要还能读回来");
        assert_eq!(
            again
                .assets
                .get("a1-copytest")
                .and_then(|a| a.version_id.clone())
                .as_deref(),
            Some("COPYTEST")
        );
    }

    /// **改版本 id 时，它独占的套餐跟着改名**（2026-11-12）；多版共用的不碰。
    #[cfg(feature = "workbench")]
    #[test]
    fn renaming_a_version_renames_only_its_own_bundle() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;
        give_a1_fast_its_own_bundle(&mut p);

        p.rename_version_uid("A1", "FAST", "FAST_NEW").unwrap();
        let moved = p
            .rename_version_bundle("A1", "FAST", "FAST_NEW", &now())
            .expect("改名");
        assert_eq!(
            moved,
            Some(("A1_FAST".to_owned(), "A1_FAST_NEW".to_owned()))
        );
        assert!(p.bundles.get("A1_FAST").is_none(), "旧 id 不该留着");
        let v = p
            .catalog
            .machine("A1")
            .unwrap()
            .versions
            .iter()
            .find(|v| v.id == "FAST_NEW")
            .expect("版本在");
        assert_eq!(
            v.recommended_bundle.as_deref(),
            Some("A1_FAST_NEW"),
            "机型文件里的指向要跟着换"
        );

        /* 再复制一版共用同一份套餐 → 改名不再动它（别人的指向不能被一起改掉） */
        p.catalog
            .machine_mut("A1")
            .unwrap()
            .add_version("SHARE", "共用版")
            .unwrap();
        p.catalog
            .machine_mut("A1")
            .unwrap()
            .set_version_field(
                "SHARE",
                VersionField::RecommendedBundle,
                Some("A1_FAST_NEW"),
            )
            .unwrap();
        p.rename_version_uid("A1", "FAST_NEW", "FAST_NEW2").unwrap();
        assert_eq!(
            p.rename_version_bundle("A1", "FAST_NEW", "FAST_NEW2", &now())
                .expect("共用时照样返回"),
            None,
            "两版共用的套餐不跟着改名"
        );
        assert!(p.bundles.get("A1_FAST_NEW").is_some());
    }

    /// 删除：被机型默认或版本指着时整次拒绝并点名；解除之后真删掉
    #[cfg(feature = "workbench")]
    #[test]
    fn removing_a_bundle_refuses_while_pointed_at() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;
        let err = p
            .remove_bundle("A1_default")
            .expect_err("夹具里 A1 的默认与两版都指着它");
        assert!(err
            .detail
            .clone()
            .unwrap_or_default()
            .contains("A1/STANDARD"));
        // 解除所有指向之后删得掉，重读真没了
        for vid in ["STANDARD", "FAST"] {
            p.catalog
                .machine_mut("A1")
                .unwrap()
                .set_version_field(vid, VersionField::RecommendedBundle, None)
                .unwrap();
        }
        p.catalog
            .machine_mut("A1")
            .unwrap()
            .set_default_bundle(None)
            .unwrap();
        p.catalog.write_machine("A1").unwrap();
        p.remove_bundle("A1_default").expect("删掉");
        assert!(Presets::load_from(p.root())
            .expect("重读")
            .bundles
            .get("A1_default")
            .is_none());
    }

    /// 交付档位：download ↔ bundled 一起改内存与文档面；mkPreset 不许随包
    #[cfg(feature = "workbench")]
    #[test]
    fn assigning_versions_moves_a_batch_and_skips_the_ones_already_there() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;

        // 坏输入整次拒绝：套餐不存在 / uid 形状不对 / 机型或版本不存在
        assert!(p
            .assign_versions("no_such", &["P1S/LITE".to_owned()])
            .is_err());
        assert!(p
            .assign_versions("A1_default", &["P1S".to_owned()])
            .is_err());
        assert!(p
            .assign_versions("A1_default", &["GHOST/LITE".to_owned()])
            .is_err());
        assert!(p
            .assign_versions("A1_default", &["P1S/NOPE".to_owned()])
            .is_err());

        // 跨机型批量：夹具里 A1 两版本来就指着 A1_default（所以它们是「跳过」那两档），
        // 真正改的只有 P1S/LITE
        let changed = p
            .assign_versions(
                "A1_default",
                &[
                    "P1S/LITE".to_owned(),
                    "A1/FAST".to_owned(),
                    "A1/STANDARD".to_owned(),
                ],
            )
            .expect("批量指向");
        assert_eq!(changed, vec!["P1S/LITE".to_owned()], "已指着的不算改动");

        let again = Presets::load_from(p.root()).expect("重读");
        assert_eq!(
            again
                .catalog
                .machine("P1S")
                .unwrap()
                .versions
                .first()
                .unwrap()
                .recommended_bundle
                .as_deref(),
            Some("A1_default"),
            "跨机型也指得过去（作者：不应该限制）"
        );
        // 全都指过来之后再指一次 = 空操作，一个字节都不动
        let before = std::fs::read_to_string(p.catalog.machine("P1S").unwrap().file()).unwrap();
        let again_changed = p
            .assign_versions("A1_default", &["P1S/LITE".to_owned()])
            .expect("再指一次");
        assert!(again_changed.is_empty(), "已经指着的不算改动");
        assert_eq!(
            std::fs::read_to_string(p.catalog.machine("P1S").unwrap().file()).unwrap(),
            before,
            "空操作不该动文件"
        );
    }

    #[cfg(feature = "workbench")]
    #[test]
    fn set_delivery_moves_between_tiers_and_refuses_mk_preset() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut p = f.presets;
        p.set_asset_delivery("a1-icon", "bundled").expect("设随包");
        let again = Presets::load_from(p.root()).expect("重读");
        assert_eq!(
            again.assets.get("a1-icon").expect("在").delivery,
            crate::presetdata::assets::Delivery::Bundled,
            "落盘之后重读得到"
        );
        // 改回去：文档面上那条键被删掉（回到缺省 download）
        p.set_asset_delivery("a1-icon", "download").expect("改回");
        assert_eq!(
            Presets::load_from(p.root())
                .expect("重读")
                .assets
                .get("a1-icon")
                .expect("在")
                .delivery,
            crate::presetdata::assets::Delivery::Download
        );

        // mkPreset 不许设成随包（产物不在资产根，没有随包复制这条路径）——
        // 造一份只有 mkPreset 的台账来验这道闸
        let dir = tempfile::tempdir().unwrap();
        crate::fsx::atomic::atomic_write(
            &dir.path().join(assets::ASSETS_FILE),
            "[[assets]]\nid = 'a1-std'\ntype = 'mkPreset'\nmachineId = 'A1'\nversionId = 'STANDARD'\nname = 'A1 标准版预设'\n".as_bytes(),
        )
        .unwrap();
        let mut assets = assets::Assets::load_from(dir.path()).unwrap();
        assert!(
            assets
                .set_delivery("a1-std", crate::presetdata::assets::Delivery::Bundled)
                .is_err(),
            "mkPreset 设随包必须被拦"
        );
        assert!(
            assets
                .set_delivery("a1-std", crate::presetdata::assets::Delivery::Download)
                .is_ok(),
            "mkPreset 保持按需下载是合法动作"
        );
    }

    /// **产物命名规则的那份副本必须与生成器一致。**
    ///
    /// 样例逐字取自 `crates/preset/src/generate.rs` 自己的测试。客户端里没有那个 crate
    /// （它挂在 `workbench` feature 下），所以只能靠这一条钉住 —— 漂移的时候产物名对不上，
    /// 消费端会以为"这个版本没有文件"。
    #[test]
    fn mkp_file_name_matches_the_generator() {
        assert_eq!(mkp_file_name("A1", "FASTV3.3"), "A1-fastv3.3.toml");
        assert_eq!(mkp_file_name("A1", "fastv3.3"), "A1-fastv3.3.toml");
        assert_eq!(
            mkp_file_name("A1_MINI", "STANDARD"),
            "A1_MINI-standard.toml"
        );
        assert_eq!(mkp_file_name("P1S", "lite"), "P1S-lite.toml");
        // 大小写不敏感：命名规则只把版本那段小写，机型 id 原样
        assert_eq!(mkp_file_name("A1", "Fast"), mkp_file_name("A1", "FAST"));
    }

    #[test]
    fn the_real_catalog_loads() {
        let Some(p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        // 搬进来的是 5 个机型
        assert_eq!(p.catalog.machines().len(), 5, "搬进来的机型数");
        assert!(!p.catalog.brands().is_empty());

        let a1 = p.catalog.machine("A1").expect("A1 必须在");
        assert_eq!(a1.display, "A1");
        assert_eq!(a1.brand, "Bambu Lab");
        assert_eq!(a1.versions.len(), 3, "A1 三个版本");
        assert_eq!(a1.versions[0].id, "STANDARD");
        assert_eq!(a1.versions[0].name, "标准版");
        assert_eq!(a1.external_aliases, vec!["A1C", "A1F"]);

        // 禁区只有三台机器有
        assert!(p.catalog.zones("P1S").is_some());
        assert!(p.catalog.zones("A1").is_none(), "A1 没有禁区文件");
    }

    /// 孤儿查询：**这是删版本独有的风险判据**。
    ///
    /// 它验的不是"删对了"，而是"删之前说得出会坏掉什么" ——
    /// `[params.machineVariants]` 里 `A1:FAST` 这样的键在版本删掉之后会变成
    /// 指向不存在对象的引用，而那种损坏**不报错**：解析照样通过，
    /// 只是那一项在那台机器上悄悄不生效了
    #[test]
    fn removing_a_referenced_version_reports_what_will_be_orphaned() {
        let Some(p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };

        // 先在真数据里找一个「机型:版本」形状的键，用它来验 —— 找不到就说明前提变了
        let sample = p
            .registry
            .params()
            .iter()
            .flat_map(|x| x.machine_variants.keys())
            .find(|k| k.contains(':'))
            .cloned();
        let Some(key) = sample else {
            panic!("真数据里一个 `机型:版本` 形状的 machineVariants 键都没有 —— 这条判据失去对象，要重写");
        };
        let (machine, version) = key.split_once(':').expect("刚判过含冒号");

        let orphans = p.orphans_if_version_removed(machine, version);
        assert!(
            !orphans.is_empty(),
            "{key} 明明被引用着，却报不出任何会变成孤儿的字段"
        );
        // 报出来的必须是真字段的 key（用户要据此去那一页处理）
        for k in &orphans {
            assert!(p.registry.param(k).is_some(), "{k} 不是一个真字段");
        }

        // 反空转：一个不存在的版本**不该**报出任何孤儿。
        // 少了这一条，一个「永远返回全部字段」的实现也会让上面那句通过
        let none = p.orphans_if_version_removed(machine, "NO_SUCH_VERSION_XYZ");
        assert!(none.is_empty(), "不存在的版本却报出了孤儿：{none:?}");
        // 同理：整台机型那种键（没有冒号）不该被算成某一版的引用
        let whole = p.orphans_if_version_removed(machine, "");
        assert!(whole.is_empty(), "空版本号匹配到了东西：{whole:?}");
    }

    /// 递归收 `.toml`（`registry/` 与 `forbidden_zones/` 都在子目录里）。
    /// **跳过 `dist/`** —— 那是机器生成的产物目录，不是手维护的源
    fn collect_toml(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                // 交付目录里的产物 TOML 不是源：跳过（旧名 dist 也一并认，防历史检出）
                if p.file_name()
                    .is_some_and(|n| n == "dist" || n == "delivery")
                {
                    continue;
                }
                collect_toml(&p, out);
            } else if p.extension().is_some_and(|x| x == "toml") {
                out.push(p);
            }
        }
    }

    /// **①层的数据文件必须是 LF 换行。**
    ///
    /// 为什么值得一条判据：`toml_edit` 写回时把换行统一成 LF，于是一个 CRLF 的文件
    /// **读进来没事，第一次保存就整份被改写** —— diff 里一片红，而真正改了什么反而看不出来。
    /// `.gitattributes` 管得住入库那一份，管不住工作区里手写或工具生成的那一份
    /// （真踩过：新加的定义文件被工具按 CRLF 写出来，正是这条判据把它抓出来的）。
    ///
    /// 扫 `presets/` 下全部 `.toml`。**不看 `*.json`** —— 那些是上游产物，不在我们写回的面上。
    #[test]
    fn the_source_files_keep_lf_line_endings() {
        let Some(root) = repo_presets_root() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let mut files = Vec::new();
        collect_toml(&root, &mut files);
        assert!(
            files.len() >= 10,
            "只扫到 {} 个 .toml —— 路径大概不对，这条判据在空转",
            files.len()
        );

        let mut bad: Vec<String> = Vec::new();
        for p in &files {
            let bytes = std::fs::read(p).expect("读得到");
            if bytes.contains(&b'\r') {
                bad.push(p.strip_prefix(&root).unwrap_or(p).display().to_string());
            }
        }
        assert!(
            bad.is_empty(),
            "这些 .toml 是 CRLF：{bad:?}\n\
             读进来没事，但第一次保存会被 toml_edit 整份改写成 LF —— diff 一片红，\
             真正改了什么反而看不出来。存成 LF（本仓 .gitattributes 也是这么规定的）"
        );
    }

    /// **机型引用的资产必须能解析到真实文件**（b05 Task 9.7）。
    ///
    /// 与上面那条加载期检查的分工：加载期只管"id 认不认得出来"（打错字是 error），
    /// 这条管"文件真的在不在" —— 那是搬运的验收，也是 Task 11.1 的 warning 级。
    #[test]
    fn every_machine_asset_ref_points_at_a_real_file() {
        let Some(mut p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let Some(asset_root) = repo_assets_root() else {
            eprintln!("没定位到 <repo>/presets/assets，这条检查未执行（不是通过）");
            return;
        };
        p.set_asset_root(&asset_root);
        let mut checked = 0usize;
        for m in p.catalog.machines() {
            for (field, value) in [
                ("image", &m.image),
                ("imageVariant", &m.image_variant),
                ("icon", &m.icon),
            ] {
                let Some(id) = value.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let a = p
                    .assets
                    .get(id)
                    .unwrap_or_else(|| panic!("{} 的 {field} 指向一个不存在的资产 {id}", m.id));
                assert!(
                    p.assets.present(a),
                    "资产 {id}（{}）的文件不在：{}",
                    a.path,
                    p.assets
                        .resolve(a)
                        .map(|x| x.display().to_string())
                        .unwrap_or_else(|e| format!("解析失败：{e}"))
                );
                checked += 1;
            }
        }
        // 反空转：真数据里 5 条图标引用（整机图 2026-10-01 剥离台账后不再占这一档）
        // —— 少于 5 条就是漏查了
        assert!(checked >= 5, "只查了 {checked} 条引用 —— 这条判据在空转");
    }

    /// **机型引用的板必须能解析到真实的一块板**（2026-10-02，③）。
    ///
    /// 真数据里 5 台机型各引 1 块板（A1/P1S/P2S/X1C → 单卡舌，A1_MINI → 双卡舌），
    /// 目录里恰好 2 块（去重后）。这条同时钉住「引用可解析」与「去重生效」。
    #[test]
    fn every_machine_plate_ref_points_at_a_real_plate() {
        let Some(p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        // 目录里 2 块板，id 是稳定主键
        let ids: Vec<&str> = p.catalog.plates().map(|x| x.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["dual-latch-180", "single-latch-256"],
            "去重后 2 块板"
        );

        let mut checked = 0usize;
        for m in p.catalog.machines() {
            for id in &m.plate_ids {
                assert!(
                    p.catalog.plate(id).is_some(),
                    "{} 的 plateIds 指向一个不存在的板 {id}",
                    m.id
                );
                checked += 1;
            }
            if let Some(default) = m.default_plate_id.as_deref() {
                assert!(
                    m.plate_ids.iter().any(|id| id == default),
                    "{} 的默认板 {default} 不在自己的 plateIds 里",
                    m.id
                );
                assert!(p.catalog.plate(default).is_some(), "默认板要能被解析");
            }
        }
        assert_eq!(checked, 5, "5 台机型各引一块板 —— 少查就是空转");
    }

    /// **改一份套餐的文件清单**（b05 Task 14 / P4）：真写盘 + `updatedAt` 盖新值、
    /// 内容没变不写、悬空引用与「没有一条 BBS」被整拦下。
    ///
    /// 用夹具而不是真数据：写路径的测试不许动真仓库（ bundles.toml 是真源，别的
    /// 测试还在并行读它）。
    ///
    /// 写在 `workbench` feature 下：夹具与时间源都住在工作台那一侧，而这一层
    /// 刻意不认它们（写路径的日期由调用方给）。
    #[cfg(feature = "workbench")]
    #[test]
    fn set_bundle_refs_replaces_the_list_or_refuses() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut presets = f.presets;
        let file = presets.bundles.file().to_path_buf();
        let original = std::fs::read_to_string(&file).expect("读夹具原文");
        let now = || crate::workbench::clock::now_iso8601();

        // 内容没变：Ok(false)，文件一个字节都不动（updatedAt 不许被空操作刷新）
        let changed = presets
            .set_bundle_refs("A1_default", &["a1-bbs-04-020".to_owned()], &now())
            .expect("没变也是成功的");
        assert!(!changed);
        assert_eq!(
            std::fs::read_to_string(&file).expect("重读"),
            original,
            "空操作不该写盘"
        );

        // 换内容：返回 true，落盘重读真的变了、日期盖今天（原来那格是迁移沿用的 2026-07-12）
        let changed = presets
            .set_bundle_refs(
                "a1_default",
                &["p1s-bbs-02-010".to_owned(), "a1-bbs-04-020".to_owned()],
                &now(),
            )
            .expect("换内容");
        assert!(changed);
        let on_disk = std::fs::read_to_string(&file).expect("读盘");
        assert!(
            on_disk.contains("p1s-bbs-02-010"),
            "要真落盘，不能只在内存里：{on_disk}"
        );
        let today = crate::workbench::clock::now_iso8601()[..10].to_owned();
        assert!(on_disk.contains(&today), "updatedAt 要盖上今天：{on_disk}");
        assert!(
            presets.bundles.get("A1_default").is_some(),
            "id 查询大小写不敏感，改过的那条还在"
        );
        assert_eq!(
            presets.bundles.get("A1_default").unwrap().asset_refs.len(),
            2,
            "内存里也要跟上 —— 下一次 write 才不会把旧值写回去"
        );

        // 悬空引用被拦；拦下之后文件还是刚才那份
        let err = presets
            .set_bundle_refs("A1_default", &["ghost-asset".to_owned()], &now())
            .expect_err("悬空引用必须被拦");
        assert!(err.message.contains("不存在"), "实测：{}", err.message);
        assert_eq!(
            std::fs::read_to_string(&file).expect("重读"),
            on_disk,
            "被拦下就不该动文件"
        );

        // 只装图片不装 BBS 也被拦（10.8 成套配发）
        let err = presets
            .set_bundle_refs("A1_default", &["a1-image".to_owned()], &now())
            .expect_err("没有 BBS 必须被拦");
        assert!(err.message.contains("BBS"), "实测：{}", err.message);

        // 空列表同一条判据的另一端：加载期拦空 assetRefs，这里拦写出去的空套餐
        let err = presets
            .set_bundle_refs("A1_default", &[], &now())
            .expect_err("空套餐必须被拦");
        assert!(err.message.contains("BBS"), "实测：{}", err.message);

        // 查无此套餐
        assert!(presets
            .set_bundle_refs("no_such", &["a1-bbs-04-020".to_owned()], &now())
            .is_err());
    }

    /// **反查与删除守卫**（b05 Task 9.4 / 9.5，套餐那一档 b05 Task 10）。
    ///
    /// 用夹具而不是真数据：真数据里删东西是破坏性的，而这里要验的正是"删"这条路径。
    #[cfg(feature = "workbench")]
    #[test]
    fn an_asset_that_is_still_used_cannot_be_removed() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut presets = f.presets;

        // 反查说得出是谁：夹具里 A1 的 `image` 指着它
        let usage = presets.asset_usage("a1-image").expect("反查");
        assert_eq!(usage.machines, vec!["A1".to_owned()]);
        assert!(usage.bundles.is_empty(), "机型图不该被任何套餐引用");

        let err = presets
            .remove_asset("a1-image")
            .expect_err("有人引用就不能删");
        assert!(err.message.contains("还被引用"), "实测：{}", err.message);
        assert!(
            err.detail.unwrap_or_default().contains("A1"),
            "要说清是谁在用，不然人只能一个个机型去翻"
        );
        assert!(presets.assets.get("a1-image").is_some(), "被拦下就不该真删");

        // 大小写不敏感：换个写法同样拦得住
        presets
            .remove_asset("A1-IMAGE")
            .expect_err("id 查询是大小写不敏感的，删除守卫也该是");

        // **被套餐引用的 BBS 也删不掉**（b05 Task 10）：它一没，套餐里那台机器的
        // `use_ironing_path` 就成了没人配套的孤招 —— 守卫要说得出是哪条套餐在用
        let usage = presets.asset_usage("a1-bbs-04-020").expect("反查");
        assert!(usage.machines.is_empty(), "BBS 预设不被机型直接引用");
        assert_eq!(
            usage.bundles,
            vec!["A1_default".to_owned()],
            "套餐那一档必须说得出是谁"
        );
        let err = presets
            .remove_asset("a1-bbs-04-020")
            .expect_err("被套餐引用就不能删");
        let detail = err.detail.clone().unwrap_or_default();
        assert!(
            detail.contains("A1_default"),
            "要报出套餐 id，实测：{detail:?}"
        );
        assert!(
            presets.assets.get("a1-bbs-04-020").is_some(),
            "被拦下就不该真删"
        );

        // 没人引用的一条：删得掉，而且落盘后重读确实少了它
        let before = presets.assets.items().len();
        presets
            .remove_asset("a1-extra-image")
            .expect("没人引用就该删得掉");
        assert_eq!(presets.assets.items().len(), before - 1);
        let again = Presets::load_from(presets.root()).expect("重读");
        assert!(
            again.assets.get("a1-extra-image").is_none(),
            "删了要真的落盘，不能只改内存"
        );
        assert!(
            again.assets.get("a1-icon").is_some(),
            "别的条目一个都不许少"
        );
    }

    /// **删版本要把 `A1:FAST` 的参数记录一起清掉**（2026-11-11）。
    ///
    /// 不清会怎样：`machineVariants` 里那个键指向一个不存在的版本，
    /// 下一次 `load_from` 判 Corrupted —— 真机上的样子就是"删版本报错，
    /// 机型文件已经被改了一半"（写盘在校验之前）。
    #[cfg(feature = "workbench")]
    #[test]
    fn dropping_a_version_clears_its_param_records_and_still_loads() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut presets = f.presets;
        let listed = presets.orphans_if_version_removed("A1", "FAST");
        assert!(!listed.is_empty(), "夹具里 A1/FAST 该有钉过的参数");

        let dropped = presets
            .drop_version_overrides("A1", "FAST")
            .expect("清记录");
        assert_eq!(dropped, listed, "确认框列出来的与真删的是同一批");
        presets.registry.write_back().expect("写参数注册表");
        presets
            .catalog
            .machine_mut("A1")
            .expect("A1 在")
            .remove_version("FAST")
            .expect("删版本");
        presets.catalog.write_machine("A1").expect("写机型");

        let again = Presets::load_from(presets.root()).expect("清干净之后必须读得回来");
        assert!(
            again
                .catalog
                .machine("A1")
                .expect("A1 在")
                .versions
                .iter()
                .all(|v| v.id != "FAST"),
            "版本真的没了"
        );
        assert!(
            again.orphans_if_version_removed("A1", "FAST").is_empty(),
            "四张表里的 A1:FAST 都要清干净"
        );
    }

    /// **真数据副本上的删版本演练**（2026-11-11）。
    ///
    /// 钉三件事：
    ///
    /// 1. 套餐里指向它的那条引用**自动摘掉**（不用人先去套餐页）；
    /// 2. 摘完之后套餐本身还在（它还有别的资产，比如 BBS）；
    /// 3. 三份文件一起清干净，`load_from` 还能读回来。
    ///
    /// 样本按前提**动态定位**（有参数记录 + 有归属资产），不写死机型与版本 id；
    /// 写的是临时副本，所以演练本身仍是可控的。
    #[test]
    fn removing_a_version_on_a_copy_of_the_real_data_also_detaches_it_from_bundles() {
        let tree = crate::presetdata::testdata::minimal_presets_tree();
        let (machine, version) = (tree.machine.clone(), tree.version_with_assets.clone());
        let mut p = Presets::load_from(tree.path()).expect("最小树读得通");

        let before_assets = p.assets_of_version(&machine, &version);
        let mut before_params = p.orphans_if_version_removed(&machine, &version);
        assert_eq!(
            before_assets,
            vec![tree.asset_of_version.clone()],
            "构造器只给这一个版本配归属资产"
        );
        assert!(
            !before_params.is_empty(),
            "构造器在版本层钉过参数：{before_params:?}"
        );

        let out = p
            .remove_assets_of_version(&machine, &version, "2026-11-11")
            .expect("归属资产跟着版本一起删");
        assert_eq!(out.removed, before_assets, "归属资产要全部删掉");
        assert_eq!(
            out.detached,
            vec![(tree.bundle.clone(), tree.asset_of_version.clone())],
            "套餐里那条引用要摘掉"
        );
        assert_eq!(
            p.bundles.get(&tree.bundle).expect("套餐还在").asset_refs,
            vec![tree.bbs_asset.clone()],
            "摘掉 MKP 预设之后还剩它的 BBS"
        );

        let mut dropped = p
            .drop_version_overrides(&machine, &version)
            .expect("清参数记录");
        dropped.sort();
        before_params.sort();
        assert_eq!(dropped, before_params, "四张表里的记录要一条不剩地清掉");
        p.registry.write_back().expect("写参数注册表");
        p.catalog
            .machine_mut(&machine)
            .expect("机型在")
            .remove_version(&version)
            .expect("删版本");
        p.catalog.write_machine(&machine).expect("写机型");

        // 重读：清干净了才读得回来（少清一张表就是 Corrupted）
        let again = Presets::load_from(tree.path()).expect("清干净之后必须读得回来");
        assert!(
            again
                .catalog
                .machine(&machine)
                .expect("机型在")
                .versions
                .iter()
                .all(|v| v.id != version),
            "{machine}/{version} 版本真的没了"
        );
        assert!(
            again.assets.get(&tree.asset_of_version).is_none(),
            "归属资产也删了"
        );
        assert!(
            again
                .orphans_if_version_removed(&machine, &version)
                .is_empty(),
            "参数记录一条都不剩"
        );
    }

    /// **真数据副本上的改版本 id 演练**（2026-11-12）。
    ///
    /// 改 id 时两样都得跟着搬：四张参数表里的键、资产台账的归属。
    /// 否则键指向不存在的版本、资产指向不存在的版本 —— 下一次 `load_from` 判 Corrupted。
    /// 这条同时钉住"名字与写法"：新 id 大小写原样、机型文件里只改那一格。
    ///
    /// 样本按前提**动态定位**，新 id 由旧 id 派生，并用断言先确认它原本不存在。
    #[test]
    fn renaming_a_version_moves_its_param_records_and_assets() {
        let tree = crate::presetdata::testdata::minimal_presets_tree();
        let (machine, version) = (tree.machine.clone(), tree.version_with_assets.clone());
        let new_id = "V1_RENAMED".to_owned();
        let mut p = Presets::load_from(tree.path()).expect("最小树读得通");

        let mut before = p.orphans_if_version_removed(&machine, &version);
        assert!(!before.is_empty(), "构造器在版本层钉过参数");
        let before_assets = p.assets_of_version(&machine, &version);
        assert_eq!(before_assets, vec![tree.asset_of_version.clone()]);

        let out = p
            .rename_version_uid(&machine, &version, &new_id)
            .expect("改 id");
        let mut moved = out.params.clone();
        moved.sort();
        before.sort();
        assert_eq!(moved, before, "四张表里的键要原样搬过去");
        assert_eq!(out.assets, before_assets, "归属资产跟着搬");

        p.registry.write_back().expect("写参数注册表");
        p.assets.write().expect("写资产台账");
        p.catalog.write_machine(&machine).expect("写机型");

        let again = Presets::load_from(tree.path()).expect("改完必须读得回来");
        let versions = &again.catalog.machine(&machine).expect("机型在").versions;
        assert!(
            versions.iter().any(|v| v.id == new_id),
            "新 id 在机型文件里"
        );
        assert!(
            versions.iter().all(|v| v.id != version),
            "旧 id 不能同时留着"
        );
        assert!(
            again
                .orphans_if_version_removed(&machine, &version)
                .is_empty(),
            "旧 uid 的参数记录一条不剩"
        );
        let mut moved_back = again.orphans_if_version_removed(&machine, &new_id);
        moved_back.sort();
        assert_eq!(moved_back, before, "参数记录原样搬到新 uid 上");
        assert_eq!(
            again
                .assets
                .get(&tree.asset_of_version)
                .expect("资产还在")
                .version_id
                .as_deref(),
            Some(new_id.as_str()),
            "资产归属也要跟着改"
        );
    }

    /// 改 id 撞上同一台机型里已有的版本必须拒绝，且文件一个字节都不动
    #[test]
    fn renaming_a_version_onto_an_existing_id_is_refused() {
        let tree = crate::presetdata::testdata::minimal_presets_tree();
        let mut p = Presets::load_from(tree.path()).expect("最小树读得通");

        let err = p
            .rename_version_uid(
                &tree.machine,
                &tree.version_with_assets,
                &tree.other_version,
            )
            .expect_err("撞上已有版本必须拒绝");
        assert!(
            err.message.contains(&tree.other_version) || err.message.contains("已存在"),
            "要说出撞的是哪个 id（{}），实测：{}",
            tree.other_version,
            err.message
        );
        assert!(
            p.catalog
                .machine(&tree.machine)
                .expect("机型在")
                .versions
                .iter()
                .any(|v| v.id == tree.version_with_assets),
            "被拒之后旧 id 一个都不该动"
        );
    }

    /// 删一个不存在的资产要**报"没有"**，而不是静默成功
    #[cfg(feature = "workbench")]
    #[test]
    fn removing_an_unknown_asset_says_so() {
        let f = crate::workbench::domain::testkit::Fixture::load();
        let mut presets = f.presets;
        let err = presets.remove_asset("no-such-asset").expect_err("必须报错");
        assert!(err.message.contains("没有资产"), "实测：{}", err.message);
    }

    /// 别名不许和任何机型 ID 相撞 —— 撞了的话"按 ID 找机型"会有两个答案
    #[test]
    fn aliases_do_not_collide_with_machine_ids() {
        let Some(p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        for m in p.catalog.machines() {
            for a in &m.external_aliases {
                assert!(
                    p.catalog.machine(a).is_none(),
                    "别名 {a}（{}）和一个真机型 ID 撞了",
                    m.id
                );
            }
        }
    }

    /// **机型与版本引用的每个 bundle id 都存在**（b05 Task 10.5 / 10.7，真数据）。
    ///
    /// 加载期检查（[`Self::check_bundle_refs`]）在 `real()` 里已经跑过一遍，
    /// 这里要的是**能看见数字**：引用了多少处、指向了哪几条套餐 ——
    /// 一条全靠"加载没报错"的判据分不清"检查过了"和"检查在空转"。
    #[test]
    fn the_real_bundle_references_resolve() {
        let Some(p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let mut checked = 0usize;
        let mut named = std::collections::BTreeSet::new();
        for m in p.catalog.machines() {
            // 机型层只有 defaultBundle 一格（版本层是 recommendedBundle）——
            // 写成单元素循环会被 clippy（新版 stable）判 single_element_loop
            if let Some(id) = m
                .default_bundle
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let b = p
                    .bundles
                    .get(id)
                    .unwrap_or_else(|| panic!("{} 的 defaultBundle 指向不存在的套餐 {id}", m.id));
                assert_eq!(b.machine_id, m.id, "套餐归属与引用它的机型不一致");
                checked += 1;
                named.insert(id.to_owned());
            }
            for v in &m.versions {
                if let Some(id) = v
                    .recommended_bundle
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    p.bundles.get(id).unwrap_or_else(|| {
                        panic!(
                            "{} 版本 {} 的 recommendedBundle 指向不存在的套餐 {id}",
                            m.id, v.id
                        )
                    });
                    checked += 1;
                    named.insert(id.to_owned());
                }
            }
        }
        // 反空转：真数据实测 14 处非空引用（5 defaultBundle + 9 recommendedBundle；
        // A2L 的空串不算）。少于它就是机型文件变了 —— 说清为什么再改这个数
        assert!(
            checked >= 14,
            "只查了 {checked} 处 bundle 引用 —— 这条判据在空转"
        );
        // 一版一套（2026-10-03）：9 份套餐各被引用着，条数变了要在提交里说清为什么
        assert_eq!(
            named.len(),
            9,
            "引用到的套餐数：{named:?} —— A1 / A1_MINI 各三份 + P1S / P2S / X1C 各一份"
        );
    }

    /// **套餐引用的每个 assetRef 都能解析，且每条套餐至少一条 BBS**
    /// （b05 Task 10.7 / 10.8，真数据）。
    ///
    /// 与加载期检查的分工同 9.7 那条：加载期只管"id 认不认得出来"，
    /// 这里把**归属也对上**（套餐的 machineId ↔ 资产的 machineId）并点出数字。
    #[test]
    fn the_real_bundle_asset_refs_resolve() {
        let Some(p) = real() else {
            eprintln!("没定位到 <repo>/presets，这条检查未执行（不是通过）");
            return;
        };
        let items = p.bundles.items();
        assert_eq!(
            items.len(),
            9,
            "一版一套（2026-10-03，照 C15 模型重排）—— 条数变了就在提交里说清为什么"
        );

        let mut bbs_total = 0usize;
        for b in items {
            assert_eq!(
                p.catalog.machine(&b.machine_id).map(|m| m.id.as_str()),
                Some(b.machine_id.as_str()),
                "套餐 {} 的归属机型不存在",
                b.id
            );
            assert!(
                !b.asset_refs.is_empty(),
                "套餐 {} 的 assetRefs 是空的 —— 加载期就该拦下，到这里还在说明检查没接上",
                b.id
            );
            for r in &b.asset_refs {
                let a = p
                    .assets
                    .get(r)
                    .unwrap_or_else(|| panic!("套餐 {} 引用不存在的资产 {r}", b.id));
                if a.kind == AssetKind::SlicerProfile && a.slicer.as_deref() == Some("bbs") {
                    bbs_total += 1;
                    assert_eq!(
                        a.machine_id.as_deref(),
                        Some(b.machine_id.as_str()),
                        "套餐 {}（{}）引用了别家机型的 BBS：{r}（{}）",
                        b.id,
                        b.machine_id,
                        a.machine_id.as_deref().unwrap_or("（无归属）")
                    );
                }
            }
        }
        // 反空转：9 条套餐各引 1 条 BBS（实测），BBS 引用总数为 0 说明上面的判定路径没走通
        assert!(
            bbs_total >= 9,
            "9 条套餐只对上 {bbs_total} 条 BBS 引用 —— 10.8 的判定在空转"
        );

        /* **反查一致性**（10.4 判据的反向）：挑一条被最多的套餐引用的资产，
        反查结果必须等于「遍历所有套餐扫出来的那份」—— 两边都是真数据算的，
        不写死是哪一条资产、哪几份套餐。 */
        let expected = p
            .bundles
            .items()
            .iter()
            .flat_map(|b| {
                b.asset_refs
                    .iter()
                    .map(move |r| (r.trim().to_lowercase(), b.id.clone()))
            })
            .fold(
                std::collections::BTreeMap::<String, Vec<String>>::new(),
                |mut acc, (a, b)| {
                    acc.entry(a).or_default().push(b);
                    acc
                },
            )
            .into_iter()
            .max_by_key(|(_, v)| v.len())
            .expect("套餐里总该有资产引用");
        let (asset_id, mut want) = expected;
        want.sort();

        let u = p.asset_usage(&asset_id).expect("反查");
        let mut got = u.bundles.clone();
        got.sort();
        assert_eq!(got, want, "反查结果要与遍历套餐得出的一致");
        // 换个大小写查同一个资产，结果必须一致
        let u2 = p
            .asset_usage(&asset_id.to_uppercase())
            .expect("反查（大写）");
        assert_eq!(u, u2, "反查是大小写不敏感的");

        // 图标那一档不被套餐引用：归属 ≠ 引用
        let icon = p
            .assets
            .items()
            .iter()
            .find(|a| !p.bundled_asset_ids().contains(&a.id.to_lowercase()))
            .expect("真数据里该有没进套餐的资产（图标那一类）");
        let u = p.asset_usage(&icon.id).expect("反查");
        assert!(!u.machines.is_empty(), "它该有归属");
        assert!(
            u.bundles.is_empty(),
            "没进套餐的资产不该出现在 assetRefs 里"
        );
    }
}
