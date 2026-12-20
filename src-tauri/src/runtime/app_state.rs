//! **应用持久化状态（AppState）**——`run/app-state.json` 的唯一读写入口。
//!
//! # 这是 2026-10-06 的架构决策（作者裁决，见 `docs/APP-STATE.md`）
//!
//! 推翻 [`super::state`] 模块头那条「一种状态一个文件」：以前"使用中指针 / 编辑中草稿 /
//! 数据源设置"各占一个文件，读端却各自缓存、回页签对账 —— 文件只有一个真相，
//! 应用里到处是副本（A3 根治验收钉出来的）。现在**一个应用一个 AppState**：
//!
//! ```text
//! run/app-state.json          ← 「应用当前记住的全部持久化状态」（一个文件）
//!        ▲
//!        │ 读-改-写（进程内互斥串行，整份原子替换）
//!        │
//!    app_state.rs（唯一读写入口）—— 页面 / 命令不得另立状态文件、不得直读写状态文件
//!        │
//!        ├── activePreset   使用中指针（原 run/active-preset.json）
//!        ├── draftPreset    编辑中草稿（原 run/draft-preset.json）
//!        └── presetSource   数据源设置（原 run/preset-source.json）
//! ```
//!
//! # 规矩（从旧四条里继承三条，第一条被本决策取代）
//!
//! 1. ~~一种状态一个文件~~ → **一个应用一个状态文件**，里面一格一个状态；
//! 2. 住在内部根 `run/` 下，用户能看见、能单独删（删 `app-state.json` = 重置全部状态）；
//! 3. 写走 [`crate::fsx::atomic::atomic_write`] —— 全仓唯一写盘出口，没有例外；
//! 4. 坏档不静默 —— 读出来解析不了就报 `CORRUPTED`。静默吞状态是编数据的近亲。
//!
//! # 迁移（一次性、惰性，不设启动顺序）
//!
//! - **读**：`app-state.json` 在 → 只信它；不在 → 按格读三个旧文件拼快照
//!   （缺席 = None，坏档照旧响）；
//! - **写**：第一次写时若 `app-state.json` 不在，先把旧文件的内容并进来一起写下去，
//!   写成功后删掉旧文件 —— 从这一刻起旧文件退役。写失败什么都不动（含不删旧文件）。
//!
//! # 与内容的关系
//!
//! AppState 只存**指针与状态**，不存内容：`activePreset` 说的是"用哪一份"，
//! 预设正文仍在交付区 / `presets-local/`。事件账、出处账、下载文件、图片模型
//! 都不进这里（它们是业务数据 / 历史记录，各有各的落点）。

use postprocess::diag::messages;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write_json;

use super::catalog::{hex, CatalogFile};
use super::source::PresetSource;
use super::state::{ActiveOrigin, ActivePreset, DraftSubject, PresetDraft, PresetTextDraft};

/// 一次「云端更新」的处理决定（逐参数）。
///
/// 用户世界里只有一份自己的预设；云端那一版默认值住在**隐藏 baseline** 里
/// （[`super::baseline`]，按摘要寻址）。于是"这一项我处理过了"这件事盘上不存在，
/// 只能记在这里 —— 它回答的是**程序当前怎么管理这一份**（不是"这个预设文件是什么"），
/// 所以照 [`super::provenance`] 定的那条界，它属于 `run/`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamDecisionKind {
    /// 采用了云端的新值（文件里那一项已经写成云端新值）
    Adopt,
    /// 明确保持本地值（文件里那一项一个字没动）
    Hold,
}

/// 一个参数上"我做过的那次决定"。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamDecision {
    /// 做决定那一刻的云端版本（正文全文 sha256）。
    ///
    /// 它同时是**这一项"处理到哪一版了"的水位**：下次云端再改，云端当前版的摘要与它不同，
    /// 这一项就会重新进入待处理 —— 云端连着发几版也不需要在本地存历史。
    pub sha256: String,
    pub kind: ParamDecisionKind,
}

/// 一个参数的「**上次云端值**」（2026-10-31，作者定的滚动记账）。
///
/// 与 [`ParamDecision`] 回答的是两件事：那一格是"我处理到哪一版"（会被采用/保持推进），
/// 这一格是"**我上次从云端拿到的是多少**"—— 它只在两个时刻动：
///
/// ```text
/// ① 用户第一次把这一项改成与手上那版云端不同 ⇒ 记下那版的值（A）
/// ② 整份对齐到新云端（下载/更新）            ⇒ 滚成"被换下来的那版"（A → … → C）
/// ```
///
/// 例：下载 A → 改成 B（记 A）→ 云端发 C，界面「上次云端 A / 最新 C」
///     → 云端发 D，界面「上次云端 C / 最新 D」。
///
/// 之所以不跟着决定账的水位走：水位一推到当前版，旧值就等于新值了，
/// 界面上那两格变成同义反复（2026-10-31 排查确认）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamOrigin {
    /// 记下这一刻的那版云端摘要（排查 / 去重用；拿不到时为 `None`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// 那一刻云端里这一项的值 —— 界面「上次云端」显示的就是它
    pub value: String,
}

/// **界面主题档位**（2026-10-12 整套客户端做深色模式那一刀）。
///
/// 三档，与前端 `src/api/contract.ts` 的 `ThemePref` 一一对应 —— **id 是契约**
/// （盘上 / 界面 / 前端都认它，换名字要三处一起改）：
///
/// - `light` / `dark`：用户点名的那一档，界面照它切；
/// - `system`：跟随系统深浅 —— 程序**不猜**操作系统此刻是深是浅，那是界面的事
///   （webview 的 `prefers-color-scheme` 才是真值，这里只记"用户选了跟随"）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    Light,
    Dark,
    System,
}

impl ThemePref {
    /// 线上字符串 → 枚举；认不出给 `None`（调用方如实报错，**不静默回落到浅色**）
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "system" => Some(Self::System),
            _ => None,
        }
    }

    /// 枚举 → 线上字符串。只写这一处（盘上 / DTO / 前端共用同一个字面量）
    pub fn wire(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }
}

/// **界面语言档位**（2026-10-25「全站 i18n」）。
///
/// 三档，与前端 `src/api/contract.ts` 的 `LocalePref` 一一对应 —— **id 是契约**
/// （盘上 / 界面 / 前端都认它，换名字要三处一起改）：
///
/// - `zh-cn` / `en`：用户点名的那一档；
/// - `system`：跟随系统 —— 与主题同一套读法：**程序不猜**，由
///   [`messages::resolve_system_lang`] 在需要的那一处翻译一次。
///
/// ★ `None`（还没选过）与 `Some(System)` 意思不同，与 `theme` 那一格同理：
///   前者是"从没选过"，后者是"用户明确点了跟随系统"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalePref {
    #[serde(rename = "system")]
    System,
    /// ★ 大写 `CN`：BCP 47 的写法，**不是** serde 默认会生成的那个小写
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// 繁體中文（台灣用字，2026-10-30 加）
    #[serde(rename = "zh-TW")]
    ZhTw,
    /// 日本語（2026-10-30 加）
    Ja,
    #[serde(rename = "en")]
    En,
}

impl LocalePref {
    /// 线上字符串 → 枚举；认不出给 `None`（调用方如实报错，**不静默回落成中文**）
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "system" => Some(Self::System),
            "zh-CN" => Some(Self::ZhCn),
            "zh-TW" => Some(Self::ZhTw),
            "ja" => Some(Self::Ja),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    /// 枚举 → 线上字符串。只写这一处（盘上 / DTO / 前端共用同一个字面量）
    pub fn wire(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::Ja => "ja",
            Self::En => "en",
        }
    }

    /// 这一档**此刻**是哪种语言。`system` 问一次系统语言（只在真正要翻的时候问）。
    ///
    /// 这是"语言档 → 真语言"的**唯一**落地点（后端这一侧）：界面那一条同构的规则
    /// 住 `src/i18n/index.ts` 的 `resolveLocale`，两边都在"跟随系统"这一档上分叉，
    /// 但各自只回答自己那一侧（前端要 `zh-CN`/`en` 的字面量，后端要 `Lang`）。
    pub fn lang(self) -> messages::Lang {
        match self {
            Self::ZhCn => messages::Lang::Zh,
            Self::ZhTw => messages::Lang::ZhTw,
            Self::Ja => messages::Lang::Ja,
            Self::En => messages::Lang::En,
            Self::System => messages::resolve_system_lang(),
        }
    }
}

/// 「还没选过」在语言这一格上的落地 = `presets/client-defaults.toml` 的 `[Client] Locale`。
///
/// 出厂是「跟随系统」：新装的机器上后端那几句提示跟着系统语言走；用户点过一次之后照他点的来。
pub fn apply_lang(pref: Option<LocalePref>) {
    let fallback = super::client_defaults::client_defaults().locale;
    messages::set_lang(pref.unwrap_or(fallback).lang());
}

/// **主窗置顶档位**（2026-10-17「工艺页加一颗置顶开关」那一刀）。
///
/// 三档，与前端 `src/api/contract.ts` 的 `PinPref` 一一对应 —— **id 是契约**：
///
/// - `off`：不置顶；
/// - `page`：**只有工艺页置顶** —— 切到别的页签自动解除，切回来又浮上去（**没选过是这一档**）；
/// - `always`：任何页面都置顶。
///
/// ★ 出厂 = `page`（2026-11-17 作者：「工艺页面也是默认本页置顶」）：工艺页的用法就是
///   摆到切片器旁边对着看，不置顶就会被切片器盖住。别的页签不受影响。
///
/// ★ 为什么是一格三档、不是两个 bool：两个开关能拼出"关着又始终"这种非法态，
///   而"该不该真置顶"是**算出来的**（见 `ipc::window_layout::apply_pin`），不落盘。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PinPref {
    Off,
    Page,
    Always,
}

impl PinPref {
    /// 线上字符串 → 枚举；认不出给 `None`（调用方如实报错，**不静默回落到不置顶**）
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "off" => Some(Self::Off),
            "page" => Some(Self::Page),
            "always" => Some(Self::Always),
            _ => None,
        }
    }

    /// 枚举 → 线上字符串。只写这一处（盘上 / DTO / 前端共用同一个字面量）
    pub fn wire(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Page => "page",
            Self::Always => "always",
        }
    }
}

/// **后处理这一层怎么看、怎么跑**（2026-10-17）：`run/app-state.json` 的 `postproc` 格。
///
/// # 为什么住在应用状态里、不塞进预设
///
/// 预设（`presets-local/*.toml`）描述的是**这一台机器的工艺**：机型、涂胶量、擦料塔……
/// 而这一格描述的是**用户想怎么看 / 想额外做点什么**：跑完发不发系统通知、开不开独立窗、
/// 要不要跳过震动检测、热床涂不涂胶。同一台机器换一份预设，这些偏好**不该跟着变**；
/// 反过来把用户偏好写进预设，会让"导出预设给别人"时把别人的界面习惯也带过去。
///
/// 所以它是**应用级偏好**，与 `theme` / `pin` / `auto_clean_history` 同一族。
///
/// # 每一项都是 `Option`
///
/// `None` = **这一项从没动过** ⇒ 用 [`Self::default`] 里那个出厂档。
/// 分得开"没动过"与"明确选了出厂档"，将来若要改默认值，前者能跟着变、后者不跟着变
/// —— 与 `theme` 那一格的读法完全一致。
///
/// # 它们落到哪儿
///
/// 前两项（通知 / 界面）只影响**界面行为**，进管线时不起作用；
/// 后面那几项由 `runtime::postproc_prefs::apply_to_ir` 写进 `Ir`，**真改变切出来的 G-code**。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostprocPrefs {
    /// 跑完发不发系统通知（点通知能打开结果那一屏）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notify_on_finish: Option<bool>,
    /// 界面形态：`"silent"`（后台静默，不显示任何窗口）/ `"gui"`（独立窗口显示进度）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_mode: Option<PostprocUiMode>,
    /// **这一屏在等回答时把主窗置顶**（出厂 = 开）。
    ///
    /// 那一屏是切片器拉起来的：用户切回切片器看模型时它会被盖住，等到超时都没人看见
    /// （钩子按"不跑"收场）。开着 ⇒ 有待答的问句时窗口浮在最前；答完 / 收起来就落回
    /// 原本那一档置顶（见 `ipc::window_layout::apply_pin`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_top_on_ask: Option<bool>,
    /// **支撑面底面涂胶**：在支撑面下方一层也涂（比主涂胶低一个层高）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glue_bottom_enabled: Option<bool>,
    /// **下方支撑余量（实验）**：涂胶段离笔下方支撑边界够远时就不抬高。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under_support_enabled: Option<bool>,
    /// 下方支撑余量的阈值（mm）。`None` = 出厂 0.5。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under_support_mm: Option<f64>,
    /// **跳过震动补偿校准检测**（G-code 里的 M970/M974），省掉打印准备时间。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_vibration_calibration: Option<bool>,
    /// **屏蔽收尾退料**（AMS / AMS lite / BMCU）：出厂开 —— 收尾的退料与切丝段整段不写。
    ///
    /// 退料那一段要在热态喷嘴下才走得完；校准件为了不让喷嘴滴料会先降到 30 °C，
    /// 留着它机器会卡在加热等待上。关掉这一档时校准块会被挪到退料之后、趁热先退料。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppress_ams_unload: Option<bool>,
    /// **直接校准不装料**：出厂开 —— 那一趟不打模型，起始段的 AMS 装料整段不写。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_skip_load: Option<bool>,
    /// **直接校准跳过调平**：出厂开 —— 删掉起始段的 `;===== bed leveling =====`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_skip_bed_leveling: Option<bool>,
    /// **收尾再收一次笔**：AMS 退料段之后把笔送回笔架。
    ///
    /// 复用开头那一块的机型表，区别是**不归零、不碰 Z** —— 收尾开头切片器已经
    /// 抬到最高层之上，这里再动 Z 就是往下撞。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_stage_retract_enabled: Option<bool>,
    /// **开始阶段收笔**：在原版抬 Z 段之后插入收笔序列（补抬 Z、归零 X、收笔）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub begin_stage_retract_enabled: Option<bool>,
    /// 收笔块自己抬 Z 的高度（mm）。`None` = 出厂 30。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub begin_stage_retract_z_lift_mm: Option<i64>,
    /// **校准「切笔」的安全抬升量**（mm，6–20）。`None` = 出厂 10。
    ///
    /// 校准块的挂笔前 / 收笔前 / 进块前都抬到
    /// `首层 + 笔偏移 + 这一格`，三种校准共用一个值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_safe_lift_mm: Option<i64>,
    /// **调试模式**：切片只产出「只跑落笔/收笔」的骨架，不打印模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_mode_enabled: Option<bool>,
    /// 调试动作的驻点位 X。`None` = 出厂 20（喷嘴待命位）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_wait_x: Option<f64>,
    /// 落笔等待位 X。`None` = 跟随驻点位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_mount_wait_x: Option<f64>,
    /// 调试动作的落笔位 X。`None` = 出厂 267（A1 系列）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_mount_x: Option<f64>,
    /// 收笔等待位 X。`None` = 跟随驻点位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_unmount_wait_x: Option<f64>,
    /// 调试动作的收笔位 X。`None` = 出厂 276（A1 系列）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_unmount_x: Option<f64>,
    /// 调试动作的移动速度（mm/min）。`None` = 出厂 10000。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_speed: Option<f64>,
    /// 驻点位的 Y 坐标。只有勾了「移动 Y」才进产物。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_wait_y: Option<f64>,
    /// 落笔等待位的 Y。`None` = 跟随驻点位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_mount_wait_y: Option<f64>,
    /// 落笔位的 Y。`None` = 跟随落笔等待位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_mount_y: Option<f64>,
    /// 收笔等待位的 Y。`None` = 跟随驻点位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_unmount_wait_y: Option<f64>,
    /// 收笔位的 Y。`None` = 跟随收笔等待位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_unmount_y: Option<f64>,
    /// **高级模式：整段动作块自己写**。`None` = 按字段生成。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_custom_gcode: Option<String>,
    /// 到驻点 / 回驻点的速度（mm/min）。`None` = 20000。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_travel_speed: Option<f64>,
    /// 要不要单独用驻点速度。`None` = false（全用落笔速度）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_use_travel_speed: Option<bool>,
    /// **这一趟重复几遍**。`None` = 1。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_repeat: Option<u32>,
    /// **动作到位后停几秒**。`None` = 不停（那一格开关就是它）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_dwell_sec: Option<f64>,
    /// **调试时动不动 Y 轴**。`None` = 出厂 false（Y 保持原地）。
    /// 不按机型猜：猜错就是把工具头横甩到某个 Y 上。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_move_y: Option<bool>,
    /// Z 轴校准每层测量后的停留秒数（1–20）。`None` = 出厂 2。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z_calibration_dwell_sec: Option<i64>,
    /// XY 轴校准每条线测量后的停留秒数（1–10）。`None` = 出厂 3。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xy_calibration_dwell_sec: Option<i64>,
    /// **热床预涂胶**（危险操作：可能划伤打印板，出厂关）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bed_glue_enabled: Option<bool>,
    /// 热床涂胶是**只涂擦料塔位置**（`false`，出厂）还是**所有模型首层都涂**（`true`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bed_glue_all_models: Option<bool>,
    /// 自定义预涂胶走笔速度开关。缺字段时按历史数值推导（> 0 ⇒ 开），避免旧盘失效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_bed_glue_speed_enabled: Option<bool>,
    /// 热床预涂胶走笔速度（mm/s），仅当 `custom_bed_glue_speed_enabled` 为真时生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bed_glue_speed_mm_s: Option<f64>,
    /// 自定义涂胶前预热温度开关。缺字段时按历史数值推导（> 0 ⇒ 开）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_bed_glue_preheat_temp_enabled: Option<bool>,
    /// 涂胶前热床预热温度（°C），仅当 `custom_bed_glue_preheat_temp_enabled` 为真时生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bed_glue_preheat_temp_c: Option<f64>,
    /// 预涂胶完成后等待多久再开始第一层（秒）；0 = 不等待。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bed_glue_wait_seconds: Option<f64>,
    /// **强制校准模式**（2026-11-12）：不看 3MF 里那条身份，只按模型实测外形认校准件。
    ///
    /// 用途是"手上只有模型文件、不是从我们这里下的"那一类 —— 3MF 里没有
    /// `MKPSE:Calibration`，但有对应的 STL/3MF。打开后：
    /// - 外形命中某块校准板 ⇒ 按那一档跑；
    /// - 几块都对不上 ⇒ **停下**（原文件不动），报「不是校准件」并提示关掉这个开关。
    ///
    /// ★ 出厂 `false`：普通模型永远不该被外形猜成校准件，所以必须用户显式打开。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_calibration_mode: Option<bool>,
    /// **智能塔位置**（2026-10-18 引入，2026-11-04 改成三档）：模型与擦料塔相撞时怎么办。
    ///
    /// | 档 | 撞了之后 | 用户看到 |
    /// |---|---|---|
    /// | `ask`（**出厂**） | 停下问一句（"自动挪塔 / 我自己挪模型"） | 那一屏两幅俯视图 |
    /// | `auto`（开关的"开"） | **不问**，直接按算出来的位置挪塔，挪完复检，接着跑完这一趟 | 进度条停一下就走 |
    /// | `off` | 停下、原文件不动 | 与没有这一格时一字不差 |
    ///
    /// ★ 语义是**互斥三档**，不是两个布尔：`(开关 × 还问不问)` 能拼出"关着又问"这种
    ///   非法态。与 [`PinPref`] 同一条理由（作者 2026-11-04：「做成切换的开关，
    ///   就是关就是关，开就是开」—— 真正的开 = 直接替用户确认、直接挪）。
    /// ★ 出厂是 `ask`（2026-11-04 作者：「软件安装的时候默认就是问」）—— 新装用户第一次
    ///   撞上时能看见"可以自动挪"这件事，而不是静默停下。
    /// ★ 只改这一趟的 IR，预设文件一个字不动。
    ///
    /// ★★ **这一格自己读得懂上一代写下的布尔**（2026-11-18 真机白窗那一刀）：
    /// 2026-11-04 之前它是 `Option<bool>`，盘上真写着 `"autoTowerPosition": true`。
    /// serde 是**整份结构一个字段错就整份失败**的，于是老档一升级就是"应用状态读不出来"
    /// （所有读 AppState 的命令一起报 `CORRUPTED`，自动清理也跟着停跑）。
    /// 旧真值映射见 [`de_tower_mode`]：`true` = 当年那个"开"（`auto`）、`false` = `off`。
    /// 只管**读**：写回一律三档字符串，老档在第一次写入时自然归一（不另设迁移步骤）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_tower_mode"
    )]
    pub auto_tower_position: Option<TowerRelocateMode>,
}

/// 「模型与擦料塔相撞时怎么办」三档（2026-11-04 把原来的 `bool` 换成它）。
///
/// ★ 线上字符串是**契约**：`off` / `auto` / `ask`，盘上、DTO、前端共用同一个字面量。
///   `auto` 才是"开" —— 不开就问是上一代的口径，作者明确否掉了（"开就是开"）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TowerRelocateMode {
    /// 关：撞了就按碰撞停下
    Off,
    /// 开：撞了就**直接**把塔挪到不撞的位置（不问），挪完复检、接着跑完
    Auto,
    /// 问：撞了就停下来问一句「自动挪塔 / 我自己挪模型」——
    /// **出厂档**（2026-11-04 作者：「软件安装的时候默认就是问」）
    #[default]
    Ask,
}

impl TowerRelocateMode {
    /// 枚举 → 线上字符串。只写这一处（盘上 / DTO / 前端共用同一个字面量）
    pub fn wire(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Ask => "ask",
        }
    }
}

/// 读「智能塔位置」那一格：**三档字符串照常，也认上一代的布尔**。
///
/// 2026-11-04 之前这一格是 `Option<bool>`，盘上留下的就是 `true` / `false`。
/// 当年的语义与现在这一档一一对应：`true` = 撞了就自动挪（= 今天的 `auto`）、
/// `false` = 不管（= 今天的 `off`）。**不猜成 `ask`** —— 用户当年关掉是有意的，
/// 替他打开"撞了就问我"会在真机上多停一次。
///
/// 三档字符串 / 缺键 / 显式 `null` 都按原样走（缺键与 `null` 都是"没动过" ⇒ 出厂档）。
fn de_tower_mode<'de, D>(d: D) -> Result<Option<TowerRelocateMode>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error as _;
    match Option::<serde_json::Value>::deserialize(d)? {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Bool(on)) => Ok(Some(if on {
            TowerRelocateMode::Auto
        } else {
            TowerRelocateMode::Off
        })),
        Some(other) => serde_json::from_value(other)
            .map(Some)
            .map_err(D::Error::custom),
    }
}

/// 「跑完这一趟界面怎么摆」。
///
/// ★ `silent` 不是"把窗口藏起来"—— 它是**根本不起那一扇窗**：后处理照样跑完、照样改
/// G-code，只是不给用户看进度。作者 2026-10-17 的原始文案：「后台静默运行，不显示任何窗口」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PostprocUiMode {
    /// 后台静默：不显示任何窗口
    Silent,
    /// 独立窗口：显示处理进度和详细信息（出厂）
    Gui,
}

impl PostprocUiMode {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Silent => "silent",
            Self::Gui => "gui",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "silent" => Some(Self::Silent),
            "gui" => Some(Self::Gui),
            _ => None,
        }
    }
}

impl PostprocPrefs {
    /// 每一项的**出厂档**（`None` 的落点）。
    ///
    /// 与内核 `PrefsIr::default()` 读**同一份** `presets/client-defaults.toml`，
    /// 本文件不再写字面量 —— 要改默认值只有那一个地方。
    ///
    /// 通知 / 显示方式 / 置顶 / 强制校准这四项不在 `[Prefs]` 段（它们不改 G-code），
    /// 出厂档取自同一份文件的 `[Client]` 段（[`super::client_defaults`]）。
    pub fn resolved(&self) -> ResolvedPostprocPrefs {
        let d = postprocess::ir::client_prefs_default();
        let c = super::client_defaults::client_defaults();
        ResolvedPostprocPrefs {
            notify_on_finish: self.notify_on_finish.unwrap_or(c.notify_on_finish),
            ui_mode: self.ui_mode.unwrap_or(c.ui_mode),
            auto_top_on_ask: self.auto_top_on_ask.unwrap_or(c.auto_top_on_ask),
            glue_bottom_enabled: self.glue_bottom_enabled.unwrap_or(d.glue_bottom_enabled),
            under_support_enabled: self
                .under_support_enabled
                .unwrap_or(d.under_support_enabled),
            under_support_mm: self
                .under_support_mm
                .unwrap_or(d.under_support_mm)
                .clamp(UNDER_SUPPORT_MM_MIN, UNDER_SUPPORT_MM_MAX),
            skip_vibration_calibration: self
                .skip_vibration_calibration
                .unwrap_or(d.skip_vibration_calibration),
            suppress_ams_unload: self.suppress_ams_unload.unwrap_or(d.suppress_ams_unload),
            direct_skip_load: self.direct_skip_load.unwrap_or(d.direct_skip_load),
            direct_skip_bed_leveling: self
                .direct_skip_bed_leveling
                .unwrap_or(d.direct_skip_bed_leveling),
            end_stage_retract_enabled: self
                .end_stage_retract_enabled
                .unwrap_or(d.end_stage_retract_enabled),
            begin_stage_retract_enabled: self
                .begin_stage_retract_enabled
                .unwrap_or(d.begin_stage_retract_enabled),
            begin_stage_retract_z_lift_mm: self
                .begin_stage_retract_z_lift_mm
                .unwrap_or(d.begin_stage_retract_z_lift_mm)
                .clamp(
                    BEGIN_STAGE_RETRACT_Z_LIFT_MIN,
                    BEGIN_STAGE_RETRACT_Z_LIFT_MAX,
                ),
            calibration_safe_lift_mm: self
                .calibration_safe_lift_mm
                .unwrap_or(d.calibration_safe_lift_mm as i64)
                .clamp(CALIBRATION_SAFE_LIFT_MM_MIN, CALIBRATION_SAFE_LIFT_MM_MAX),
            debug_mode_enabled: self.debug_mode_enabled.unwrap_or(false),
            debug_wait_x: self.debug_wait_x.unwrap_or(DEBUG_WAIT_X_DEFAULT),
            debug_mount_wait_x: self.debug_mount_wait_x,
            debug_mount_x: self.debug_mount_x.unwrap_or(DEBUG_MOUNT_X_DEFAULT),
            debug_unmount_wait_x: self.debug_unmount_wait_x,
            debug_unmount_x: self.debug_unmount_x.unwrap_or(DEBUG_UNMOUNT_X_DEFAULT),
            debug_speed: self.debug_speed.unwrap_or(DEBUG_SPEED_DEFAULT),
            debug_wait_y: self.debug_wait_y.unwrap_or(0.0),
            debug_mount_wait_y: self.debug_mount_wait_y,
            debug_mount_y: self.debug_mount_y,
            debug_unmount_wait_y: self.debug_unmount_wait_y,
            debug_unmount_y: self.debug_unmount_y,
            debug_custom_gcode: self.debug_custom_gcode.clone(),
            debug_travel_speed: self
                .debug_travel_speed
                .unwrap_or(DEBUG_TRAVEL_SPEED_DEFAULT),
            debug_use_travel_speed: self.debug_use_travel_speed.unwrap_or(false),
            debug_repeat: self.debug_repeat.unwrap_or(1),
            /* 等待那一格：没选过 = 出厂 2 秒（开）；显式 0 = 用户关了 */
            debug_dwell_sec: match self.debug_dwell_sec {
                Some(v) if v > 0.0 => Some(v),
                Some(_) => None,
                None => Some(DEBUG_DWELL_SEC_DEFAULT),
            },
            debug_move_y: self.debug_move_y.unwrap_or(false),
            z_calibration_dwell_sec: self
                .z_calibration_dwell_sec
                .unwrap_or(d.z_calibration_dwell_sec)
                .clamp(Z_DWELL_MIN, Z_DWELL_MAX),
            xy_calibration_dwell_sec: self
                .xy_calibration_dwell_sec
                .unwrap_or(d.xy_calibration_dwell_sec)
                .clamp(XY_DWELL_MIN, XY_DWELL_MAX),
            bed_glue_enabled: self.bed_glue_enabled.unwrap_or(d.bed_glue_enabled),
            bed_glue_all_models: self.bed_glue_all_models.unwrap_or(d.bed_glue_all_models),
            /* 旧盘没有开关字段：历史数值 > 0 时推导开关为开，保留改前行为；
             * 新盘显式给了开关则以开关为准，数值 0 不再表示「跟随」。 */
            custom_bed_glue_speed_enabled: self
                .custom_bed_glue_speed_enabled
                .unwrap_or(self.bed_glue_speed_mm_s.unwrap_or(d.bed_glue_speed_mm_s) > 0.0),
            bed_glue_speed_mm_s: self
                .bed_glue_speed_mm_s
                .unwrap_or(d.bed_glue_speed_mm_s)
                .clamp(BED_GLUE_SPEED_MM_S_MIN, BED_GLUE_SPEED_MM_S_MAX),
            custom_bed_glue_preheat_temp_enabled: self
                .custom_bed_glue_preheat_temp_enabled
                .unwrap_or(
                    self.bed_glue_preheat_temp_c
                        .unwrap_or(d.bed_glue_preheat_temp_c)
                        > 0.0,
                ),
            bed_glue_preheat_temp_c: self
                .bed_glue_preheat_temp_c
                .unwrap_or(d.bed_glue_preheat_temp_c)
                .clamp(BED_GLUE_PREHEAT_TEMP_C_MIN, BED_GLUE_PREHEAT_TEMP_C_MAX),
            bed_glue_wait_seconds: self
                .bed_glue_wait_seconds
                .unwrap_or(d.bed_glue_wait_seconds)
                .clamp(BED_GLUE_WAIT_SECONDS_MIN, BED_GLUE_WAIT_SECONDS_MAX),
            force_calibration_mode: self
                .force_calibration_mode
                .unwrap_or(c.force_calibration_mode),
            /* 三档一一对应；映射写在这里，别再各写一份默认值 */
            auto_tower_position: self
                .auto_tower_position
                .unwrap_or(match d.auto_tower_position {
                    postprocess::ir::TowerRelocateModeIr::Off => TowerRelocateMode::Off,
                    postprocess::ir::TowerRelocateModeIr::Auto => TowerRelocateMode::Auto,
                    postprocess::ir::TowerRelocateModeIr::Ask => TowerRelocateMode::Ask,
                }),
        }
    }
}

/// **预设这一页怎么算**（2026-10-20）：这一格里都是"界面该怎么算"的偏好，
/// 与后处理那一格同族（用户点出来的、不改业务数据），但服务的是预设页。
///
/// 与 [`PostprocPrefs`] 同一套写法：整格 `None` = 一项都没动过 ⇒ 全部出厂档；
/// 每一项自己也是 `Option`（"没动过"与"明确选了出厂档"分得开）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetPrefs {
    /// **复制出来的那一份跟不跟云端**（出厂 = 关）。
    ///
    /// 关 ⇒ 复制件是独立的一份：它不认领任何云端条目（预设页不出「有新版 / 更新」），
    /// 参数页打开它时整段「云端更新」不画，点「更新」也永远不会动它。
    /// 开 ⇒ 复制件与原件同权（来源记录照旧指向那个云端条目）。
    ///
    /// ★ 判据落在身份账本那一道闸上（[`crate::ipc::local::get_local_preset_index`]），
    ///   **前端不按名字猜**（名字改了就失效）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies_follow_cloud: Option<bool>,

    /// **换上一份预设之后，自动把它的后处理脚本复制到剪贴板**（出厂 = 开）。
    ///
    /// 开 ⇒ 只要「使用中」从一个文件换到另一个文件，就把**新的那一份**的后处理命令
    /// 抄进剪贴板并发一条通知（作者 2026-11-01：「只要变了那个使用的状态，就从一个
    /// 文件变成另外一个文件的时候，就复制那一个正在使用的后处理脚本」）。
    ///
    /// ★ 这一格**不改任何产物**：它只决定前端那一条"换完之后顺手抄一下"要不要跑。
    ///   所以判据只有一个读者 —— `src/app/postprocess/autoCopy.ts`，后端不参与。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_copy_script: Option<bool>,

    /// **下载之后自动设为使用中**（出厂 = 开）。
    ///
    /// 开 ⇒ 在「云端 → MKP 配置」那一行点「下载」之后，除了落一份本地文件，还把它
    /// 设为使用中（与首页「下载并使用」的第二步是同一件事）。
    ///
    /// ★ 与切片器配置无关：那一档的「生效」是放进切片器目录，下载时本来就会放。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_use_after_download: Option<bool>,
}

/// Z 轴校准停留时间的**出厂值镜像**与量程（秒）。
///
/// 出厂值的真值在 `presets/client-defaults.toml`（`resolved()` 与内核 `PrefsIr::default()`
/// 都读它）；这里的常量只为判据服务 —— 两边一旦漂，`the_two_default_sets_agree` 会红。
pub const Z_DWELL_DEFAULT: i64 = 2;
pub const Z_DWELL_MIN: i64 = 1;
pub const Z_DWELL_MAX: i64 = 20;

/// XY 轴校准停留时间的**出厂值镜像**与量程（秒）。理同上。
pub const XY_DWELL_DEFAULT: i64 = 3;
pub const XY_DWELL_MIN: i64 = 1;
pub const XY_DWELL_MAX: i64 = 10;

/// 下方支撑余量的**出厂值镜像**与量程（mm）。上限 2mm 与设置页滑杆一致。理同上。
pub const UNDER_SUPPORT_MM_DEFAULT: f64 = 0.5;
pub const UNDER_SUPPORT_MM_MIN: f64 = 0.0;
pub const UNDER_SUPPORT_MM_MAX: f64 = 2.0;

/// 热床预涂胶自定义值的出厂镜像与量程；是否覆盖预设由布尔开关决定，不再用 0 当哨兵。
pub const BED_GLUE_SPEED_MM_S_DEFAULT: f64 = 0.0;
pub const BED_GLUE_SPEED_MM_S_MIN: f64 = 0.0;
pub const BED_GLUE_SPEED_MM_S_MAX: f64 = 100.0;
pub const BED_GLUE_PREHEAT_TEMP_C_DEFAULT: f64 = 0.0;
pub const BED_GLUE_PREHEAT_TEMP_C_MIN: f64 = 0.0;
pub const BED_GLUE_PREHEAT_TEMP_C_MAX: f64 = 60.0;
/// 预涂胶后等待时间（秒）：0 表示不等待，是真实数值。
pub const BED_GLUE_WAIT_SECONDS_DEFAULT: f64 = 0.0;
pub const BED_GLUE_WAIT_SECONDS_MIN: f64 = 0.0;
pub const BED_GLUE_WAIT_SECONDS_MAX: f64 = 300.0;

/// 开始阶段收笔在原版抬 Z 之上再补抬的相对高度（mm）的**出厂值镜像**与量程。
///
/// ★ 量程必须与内核那一份（`postprocess::pipeline::hooks::BEGIN_STAGE_RETRACT_Z_LIFT_*_MM`）
///   一致：管线对越界值不是夹取、而是**回落到下限 5**（原厂口径）。界面这边要是宽容到 300，
///   用户填 150 就会看到"设置里写着 150、切出来却是 5" —— 由 `postproc_prefs` 的测试咬住。
pub const BEGIN_STAGE_RETRACT_Z_LIFT_DEFAULT: i64 = 5;
pub const BEGIN_STAGE_RETRACT_Z_LIFT_MIN: i64 = 5;
pub const BEGIN_STAGE_RETRACT_Z_LIFT_MAX: i64 = 30;

/// 校准「切笔」安全抬升量的**出厂值镜像**与量程（mm）。
///
/// 出厂值的真值在 `presets/client-defaults.toml`；量程的真值在内核
/// （`postprocess::postproc::disk::{CALIBRATION_SAFE_LIFT_MIN_MM, ...}`），
/// 两处一致由 `postproc_prefs` 的测试咬住。
pub const CALIBRATION_SAFE_LIFT_MM_DEFAULT: i64 = 10;
pub const CALIBRATION_SAFE_LIFT_MM_MIN: i64 = 6;
pub const CALIBRATION_SAFE_LIFT_MM_MAX: i64 = 20;

/// 调试动作的出厂值 —— A1 系列那一组（驻点 `X20`、落笔 `X267`、收笔 `X276`、`F10000`）。
///
/// 与 `hooks.rs` 里那三组硬编码收笔位是**两件事**：那里是「开始阶段收笔」用的固定序列，
/// 这里是调试弹窗的初值，用户可以现场改。默认值只是让第一次打开有理可依。
pub const DEBUG_WAIT_X_DEFAULT: f64 = 20.0;
pub const DEBUG_MOUNT_X_DEFAULT: f64 = 267.0;
pub const DEBUG_UNMOUNT_X_DEFAULT: f64 = 276.0;
pub const DEBUG_SPEED_DEFAULT: f64 = 10000.0;
/// 驻点速度的出厂值：三万太吵，两万够快又不吓人。
pub const DEBUG_TRAVEL_SPEED_DEFAULT: f64 = 20000.0;
/// 「动作后等待」的出厂秒数：没选过就是开、2 秒。
///
/// 显式 `0` 是「用户关了」——与「没选过」分得开（见 `resolved()` 里那一支）。
pub const DEBUG_DWELL_SEC_DEFAULT: f64 = 2.0;

/// [`PostprocPrefs::resolved`] 的结果：每一项都是**确定的**值（`Option` 已经解掉、量程已经夹住）。
///
/// 管线只认这个类型 —— 于是"量程/默认值"这一层判断只在这里做一次，
/// 下游不会各夹各的。
/*
 * 不 derive `Eq`：调试那几个坐标是 `f64`，浮点没有全序 —— 有它反而给不了任何保证。
 *
 * 不 derive `Copy`（2026-11-11）：高级模式那一格是 `Option<String>`
 * （用户直接写的那段动作块），字符串不是 `Copy`。按值搬的地方改 `clone()`。
 */
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPostprocPrefs {
    pub notify_on_finish: bool,
    pub ui_mode: PostprocUiMode,
    /// 有待答的问句时把主窗置顶（见 [`PostprocPrefs::auto_top_on_ask`]）
    pub auto_top_on_ask: bool,
    pub glue_bottom_enabled: bool,
    /// **下方支撑余量（实验）**：见 [`PostprocPrefs::under_support_enabled`]
    pub under_support_enabled: bool,
    /// 余量阈值（mm），量程 `UNDER_SUPPORT_MM_*`
    pub under_support_mm: f64,
    pub skip_vibration_calibration: bool,
    /// 是否屏蔽收尾退料（AMS / AMS lite / BMCU）
    pub suppress_ams_unload: bool,
    /// 直接校准是否跳过 AMS 装料
    pub direct_skip_load: bool,
    /// 直接校准是否跳过热床调平
    pub direct_skip_bed_leveling: bool,
    /// 收尾是否再收一次笔（只动笔架，不归零、不碰 Z）
    pub end_stage_retract_enabled: bool,
    pub begin_stage_retract_enabled: bool,
    pub begin_stage_retract_z_lift_mm: i64,
    /// 校准「切笔」的安全抬升量（mm），量程 `CALIBRATION_SAFE_LIFT_MM_*`
    pub calibration_safe_lift_mm: i64,
    pub debug_mode_enabled: bool,
    pub debug_wait_x: f64,
    /// `None` = 跟随驻点位
    pub debug_mount_wait_x: Option<f64>,
    pub debug_mount_x: f64,
    /// `None` = 跟随驻点位
    pub debug_unmount_wait_x: Option<f64>,
    pub debug_unmount_x: f64,
    pub debug_speed: f64,
    pub debug_wait_y: f64,
    /// `None` = 跟随驻点位
    pub debug_mount_wait_y: Option<f64>,
    /// `None` = 跟随落笔等待位
    pub debug_mount_y: Option<f64>,
    /// `None` = 跟随驻点位
    pub debug_unmount_wait_y: Option<f64>,
    /// `None` = 跟随收笔等待位
    pub debug_unmount_y: Option<f64>,
    pub debug_custom_gcode: Option<String>,
    pub debug_travel_speed: f64,
    pub debug_use_travel_speed: bool,
    pub debug_repeat: u32,
    /// `None` = 不停（见 [`PostprocPrefs::debug_dwell_sec`]）
    pub debug_dwell_sec: Option<f64>,
    pub debug_move_y: bool,
    pub z_calibration_dwell_sec: i64,
    pub xy_calibration_dwell_sec: i64,
    pub bed_glue_enabled: bool,
    pub bed_glue_all_models: bool,
    /// 自定义速度开关（见 [`PostprocPrefs::custom_bed_glue_speed_enabled`]）
    pub custom_bed_glue_speed_enabled: bool,
    pub bed_glue_speed_mm_s: f64,
    /// 自定义预热温度开关（见 [`PostprocPrefs::custom_bed_glue_preheat_temp_enabled`]）
    pub custom_bed_glue_preheat_temp_enabled: bool,
    pub bed_glue_preheat_temp_c: f64,
    pub bed_glue_wait_seconds: f64,
    /// **强制校准模式**：只看外形认校准件（见 [`PostprocPrefs::force_calibration_mode`]）
    pub force_calibration_mode: bool,
    /// 撞塔三档（见 [`TowerRelocateMode`]）：`Off` / `Auto` / `Ask`
    pub auto_tower_position: TowerRelocateMode,
}

/// **上一次由我们拉起来的切片器窗口**（2026-11-12）。
///
/// 为什么要记 PID 而不是按名字找：用户可能同时开着几个切片器，按名字激活会拉到
/// 别人的那一个。只在"我们启的那个还活着"时才有意义 —— 它关掉之后这一格清掉，
/// 下次照常启动。
///
/// ★ 只记**我们启的**：用户自己从程序坞开的那个不进这一格（那正是作者要求的
///   「如果是用户自己手动从其他地方打开的，我们就不要拿其他那个新的」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlicerWindow {
    pub pid: u32,
}

/// 一次窗口几何（**逻辑点**，左上角 + 宽高）：`run/app-state.json` 的 `lastWindowBox` 格。
///
/// 它回答的是"用户上一次自己把窗口摆成什么样"，唯一用途 = 退出窄窗时还原。
/// ★ 只记**普通态**（非最大化 / 非全屏 / 非窄窗）—— 最大化不是"摆放"，
///   把它记成还原点的话，用户拉一下最大化就把"原本的位置和尺寸"弄丢了。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 应用状态格式的代次。加 section / 加字段不升号，改语义才升（与 catalog 同一条）。
///
/// 代次史：
/// - `1` —— 最初的整份状态（使用中指针 / 草稿 / 正文草稿 / 数据源 / 逐参数账 / 主题 / 自动清理）。
///   那一代里 `activePreset.origin` 写作 `"cloud"`（更早还写过 `"mine"`），
///   本地文件落点在 `presets-mine/…`。
/// - `2`（2026-10-14）—— 两条线的名字定成 `"preset"` / `"local"`，本地文件落点
///   `presets-local/…`。**盘上那份 1 代状态必须原地升上来**：读的时候按
///   [`migrate_state`] 转（指针与草稿里的旧枚举值、旧落点前缀），随后第一次写落盘
///   就是 2 代。不升号、只靠 serde 别名的话，指针里那个 `presets-mine/…` 路径会一直
///   留在盘上，而 [`super::local::check_local_prefix`] 只认新前缀 ⇒ 那份本地预设
///   在界面上从此不可见（作者 2026-10-14 实测到的那个状态）。
pub const APP_STATE_SCHEMA: u32 = 2;

/// 迁移前的旧本地预设目录前缀。**只有迁移读它**（`presets-mine/…` → `presets-local/…`）；
/// 业务代码一律走 [`super::paths::LOCAL_DIR`]，别在别处再写这个字面量。
const LEGACY_LOCAL_DIR: &str = "presets-mine";

const STATE_FILE: &str = "run/app-state.json";

/// **应用持久化状态**（整份）。每格 `Option` + `serde(default)`：
/// 没有就是"这一格还没状态"，合法。
///
/// # 加新字段的机械规矩（2026-11-21）
///
/// 1. **偏好**（界面状态）：字段进 [`PREF_FIELDS`] 登记，并在 [`AppStateFile::heal`]
///    里给出"缺省值怎么算"。旧文件读出来当场补成显式值，下一次写操作落盘。
/// 2. **业务数据**：不进 [`PREF_FIELDS`]，由各自的读取方决定"缺席 = 什么"。
/// 3. **语义变了**（不是单纯多一格）：升 [`APP_STATE_SCHEMA`] 并在 [`migrate_state`]
///    里加一步；只加格不升号。
///
/// 判据 [`every_persisted_key_is_either_a_registered_pref_or_business_data`] 盯着第 1、2 条：
/// 新加一格不同步登记表，测试就红。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateFile {
    pub app_state_schema: u32,
    /// 使用中指针：当前用的是哪一份预设
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_preset: Option<ActivePreset>,
    /// 编辑中的那一份（临时文件账：改的是谁、正文到哪了）—— **参数页**那条链
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<PresetDraft>,
    /// 「编辑文件」那条链的草稿（2026-10-10：与参数草稿**分开存**、互不覆盖）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_draft: Option<PresetTextDraft>,
    /// 数据源设置：当前用哪个远端
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_source: Option<PresetSource>,
    /// **逐参数「云端更新」处理账**：`presets-local/…` 相对路径 → `参数 key → 决定`。
    ///
    /// 空的格不写进文件（`skip_serializing_if`）—— 没处理过云端更新的应用，状态文件与以前一样。
    /// 删掉/改名一份用户文件时这本账跟着走（[`forget_param_decisions`] / [`repoint_local`]）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_decisions: BTreeMap<String, BTreeMap<String, ParamDecision>>,
    /// **逐参数「上次云端值」**：`presets-local/…` → `参数 key → 那一版的值`。
    ///
    /// 与上面那一格同族（都住 `run/`，都回答"程序怎么管理这一份"），但语义不同：
    /// 决定账记"我处理到哪一版"（会被采用/保持推进），这一格记"我上次拿到的是多少"，
    /// 只在"第一次改得与云端不同"与"整份对齐到新云端"两个时刻动 —— 见 [`ParamOrigin`]。
    ///
    /// 空的格不写进文件（`skip_serializing_if`）—— 没改过参数的应用，状态文件与以前一样。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_origins: BTreeMap<String, BTreeMap<String, ParamOrigin>>,
    /// **界面主题偏好**（浅 / 深 / 跟随系统）。`None` = 还没选过 ⇒ `[Client] Theme`
    /// （出厂「跟随系统」，见 [`super::client_defaults`]）。
    ///
    /// 它是"应用当前记着的界面状态"，不是另一份偏好文件 —— 所以照
    /// [`super::provenance`] 那条界住在这里；前端也不另存副本（读口只有
    /// `src/app/state/appState.ts` 一处，与 activePreset 同一套广播）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemePref>,
    /// **界面语言**（2026-10-25）。`None` = 还没选过 ⇒ `[Client] Locale`（出厂跟随系统）。
    ///
    /// 与 `theme` 同一族（"用户点出来的界面状态"）：它记在盘上是因为**重启后还要生效**，
    /// 而且后端那几句提示（`messages::text`）用的是同一个值 —— 语言只有一个真值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<LocalePref>,
    /// **后处理记录自动清理**（2026-10-13）：开着时按「条数 + 空间」双限静默清掉最旧的
    /// 执行记录（见 [`crate::retention`]）。
    ///
    /// `None` = **还没选过 ⇒ `[Client] AutoCleanHistory`**（出厂开着）。与主题那一格
    /// 同一个读法（"没选过"与"明确选了"要分得开），但默认值不同 —— 盘空间是稀缺的那一侧。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_clean_history: Option<bool>,
    /// **自动检查软件更新**（2026-11-05）：`None` = 还没选过 ⇒ `[Client] AutoCheckUpdate`（出厂开）。
    ///
    /// 开 = 客户端**成功拉到云端目录之后**，顺路查一次 `release.json`；发现新版
    /// 在右上角通知里弹一条（点击跳设置页「软件更新」）。查失败一律静默。
    /// **不进启动 / 首屏路径**（铁律 2：启动零网络），也不做定时轮询 ——
    /// 拉目录本来就要联网，搭这一趟，用户多了也不会把公共仓库打爆。
    /// 读者是 [`crate::runtime::update_check`]；设置页那一格走 `ipc::prefs` 的命令。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_check_update: Option<bool>,
    /// **联网功能**：关掉之后这个程序一个字节都不出网。
    /// `None` = 还没选过 ⇒ `[Client] Online`（出厂开）。
    ///
    /// ★ 它不是"只关统计"这一格 —— 预设 / 模型下载、检查更新、匿名统计
    ///   全都读这一条（闸在各 IPC 命令开头，见 [`online`]）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
    /// **更新渠道**（2026-11-20）：设置页「更新渠道」选的是哪一路。
    /// `None` = 还没选过 ⇒ 正式版。
    ///
    /// ★ 它必须住盘上：自动检查读完清单要按这条挑通道 —— 只记在前端的话，
    ///   选「测试版」重启就忘，自动检查永远只查正式版。
    ///   读者是 [`crate::runtime::update_check`]；设置页那一格走 `ipc::prefs`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<super::release_info::UpdateChannel>,
    /// **retired（2026-11-22）**：更新结论已搬到 `run/update-state.json`
    /// （[`crate::runtime::update_state`]）。这一格只在**迁移**时读一次
    /// （见 `update_check::startup`），搬完立刻置 `None` —— 除迁移外没有任何
    /// 读写点，下一次写状态文件它就不在盘上了。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_update: Option<String>,
    /// **主窗置顶档位**（2026-10-17）：`None` = 还没选过 ⇒ `off`。
    ///
    /// 它是"用户点出来的界面状态"，与 `theme` 同一族 —— 所以住在这里，
    /// 前端不另存一份（读口只有 `src/app/state/appState.ts`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<PinPref>,
    /// **主窗在窄窗态吗**（2026-10-17）：`None` = 还没选过 ⇒ 不在。
    ///
    /// 它是"窗口现在长什么样"的账，不是业务数据；重启时按它把窗口摆回去，
    /// 于是"关掉软件再打开还是那个小窗"成立。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<bool>,
    /// **上一次手动摆放的位置与尺寸**（2026-10-17，见 [`WindowBox`]）。
    ///
    /// 写入点只有一个：主窗 `Moved` / `Resized` 且**不在**程序自己搬窗的那一小段、
    /// 也不在最大化 / 全屏 / 窄窗态里（`ipc::window_layout::note_manual_geometry`）。
    /// 读它的只有"退出窄窗"那一下。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_window_box: Option<WindowBox>,
    /// 上一次由**我们**拉起来的切片器窗口（见 [`SlicerWindow`]）。
    ///
    /// 只用来回答一件事："点打开模型时，要不要把那个窗口拉到前台（而不是重新打开文件）"。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slicer_window: Option<SlicerWindow>,
    /// **进窄窗之前用户自己选的那一档置顶**（2026-10-17）。
    ///
    /// 窄窗会替用户打开置顶（作者：「点击窄窗的时候自动置顶」），退出时要把置顶
    /// **放回原来那一档**（「还原的时候置顶也还原成原本的」）—— 所以原档要记下来。
    /// 它是"这一趟窄窗的还原点"，与 [`WindowBox`] 同族：`None` = 不在窄窗 / 没有可还原的档。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_before_compact: Option<PinPref>,
    /// **后处理这一层怎么看、怎么跑**（2026-10-17，见 [`PostprocPrefs`]）。
    ///
    /// 它是"用户点出来的偏好"，不是业务数据 —— 与 `theme` / `pin` 同族，住在这里。
    /// 整格 `None` = **还没动过任何一项** ⇒ 全按 [`PostprocPrefs::default`]（出厂档）。
    /// 这一格里每一项自己也是 `Option`（"没动过"与"明确选了出厂档"要分得开）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub postproc: Option<PostprocPrefs>,
    /// **预设这一页的偏好**（2026-10-20，见 [`PresetPrefs`]）。
    ///
    /// 与后处理那一格同族：用户点出来的、不是业务数据，住在这里；
    /// 整格 `None` = 一项都没动过 ⇒ 全按出厂档。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presets: Option<PresetPrefs>,
}

impl Default for AppStateFile {
    fn default() -> Self {
        Self {
            app_state_schema: APP_STATE_SCHEMA,
            active_preset: None,
            draft: None,
            text_draft: None,
            preset_source: None,
            param_decisions: BTreeMap::new(),
            param_origins: BTreeMap::new(),
            theme: None,
            locale: None,
            auto_clean_history: None,
            auto_check_update: None,
            online: None,
            update_channel: None,
            pending_update: None,
            pin: None,
            compact: None,
            last_window_box: None,
            slicer_window: None,
            pin_before_compact: None,
            postproc: None,
            presets: None,
        }
    }
}

impl AppStateFile {
    /// 把**还没选过**的界面偏好按当前解析出来的默认补成显式值。
    ///
    /// 只补偏好（主题 / 语言 / 三个开关 / 更新渠道 / 置顶 / 窄窗），**业务数据一格不动**
    /// （使用中指针、草稿、数据源、逐参数账都不在这里）。
    ///
    /// 这是"加新字段"的机械承诺之一：新偏好只要进 [`PREF_FIELDS`] 登记，旧文件读出来
    /// 就一定有值，不会出现"旧安装一直没有这一格"。
    /// 返回"补过吗"：补过就由调用方**立刻写回**，用户什么都不点，盘上也是新版要的完整形状。
    fn heal(&mut self) -> bool {
        let d = super::client_defaults::client_defaults();
        let mut changed = false;
        macro_rules! fill {
            ($field:expr, $value:expr) => {
                if $field.is_none() {
                    $field = Some($value);
                    changed = true;
                }
            };
        }
        fill!(self.theme, d.theme);
        fill!(self.locale, d.locale);
        fill!(self.auto_clean_history, d.auto_clean_history);
        fill!(self.auto_check_update, d.auto_check_update);
        fill!(self.online, d.online);
        fill!(self.update_channel, default_update_channel());
        /* 与 `pin()` 的权威口径一致：没选过 = 本页置顶（不是 Off）。
        补成 Off 会让全新安装一上来就不置顶，而测试与 pin() 都说是 Page。 */
        fill!(self.pin, PinPref::Page);
        fill!(self.compact, false);
        /* 自检：登记过的偏好补完必须都在。漏补一格，开发构建当场炸 ——
        比等到用户那边"旧档一直没有"早得多。 */
        #[cfg(debug_assertions)]
        {
            let v = serde_json::to_value(&*self).unwrap_or_default();
            for key in PREF_FIELDS {
                debug_assert!(
                    v.get(key).is_some(),
                    "偏好 `{key}` 登记了却没在 heal 里补上"
                );
            }
        }
        changed
    }
}

/// 没选过渠道时的那一档：**跑的是预览构建就查预览**，正式构建查正式版。
///
/// 测试的人装的就是 `-preview.N`，还要先去设置页切一次才收得到通知，纯属多余。
fn default_update_channel() -> super::release_info::UpdateChannel {
    if crate::runtime::structure::APP_VERSION.contains("-preview") {
        super::release_info::UpdateChannel::Preview
    } else {
        super::release_info::UpdateChannel::Stable
    }
}

/// **加新偏好必须在这里登记**：序列化键名（`app-state.json` 里的那个写法）。
///
/// 判据 `every_persisted_key_is_either_a_registered_pref_or_business_data` 拿它和整份状态
/// 序列化出来的键对账 ——
/// 只加字段不登记，测试就红。登记之后还要回答两件事：缺省值怎么算（[`AppStateFile::heal`]）、
/// 语义变了要不要升 [`APP_STATE_SCHEMA`]。
const PREF_FIELDS: &[&str] = &[
    "theme",
    "locale",
    "autoCleanHistory",
    "autoCheckUpdate",
    "online",
    "updateChannel",
    "pin",
    "compact",
];

fn state_file(root: &Path) -> PathBuf {
    root.join(STATE_FILE)
}

/// 状态账的落点（给多文件事务声明用，2026-10-31）。
///
/// 改名那一路要同时动「用户文件 + 镜像 + 指针 + 来路账」，事务得先把这几份都列出来
/// 才能在失败时整体回滚 —— 这个访问器就是让它不用自己拼路径。
pub fn file_path(root: &Path) -> PathBuf {
    state_file(root)
}

/// 迁移完成后要退役的旧文件（读端已不再看它们；写端首次写成功后顺手删掉）。
fn legacy_files(root: &Path) -> [PathBuf; 3] {
    [
        root.join(super::state::ACTIVE_FILE),
        root.join(super::state::DRAFT_FILE),
        root.join(super::paths::SOURCE_FILE),
    ]
}

/// 进程内互斥：AppState 的每次读-改-写都必须整份进行，
/// 两个并发写（比如连点两次「应用」）不许互相踩掉对方的格。
fn state_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 读整份状态（**唯一读入口**）。`app-state.json` 在 → 只信它；
/// 不在 → 按格读旧文件拼快照（缺席 = None）。
///
/// 两件事要分清：
/// - **文件不存在**：读不落盘（没写过的应用不留状态文件）；
/// - **文件在、但缺新版要的偏好**：补齐后**立刻写回**（升级到新版第一次打开就对表）。
pub fn load(root: &Path) -> Result<AppStateFile, AppError> {
    let _guard = state_lock();
    load_locked(root)
}

fn load_locked(root: &Path) -> Result<AppStateFile, AppError> {
    let bytes = match std::fs::read(state_file(root)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            /* 还没有 app-state.json：按旧三文件拼出来、补齐，但**不落盘**
            （"没写过的应用不留状态文件"这条规矩优先，第一次写操作才建） */
            let mut s = legacy_snapshot(root)?;
            let _ = s.heal();
            return Ok(s);
        }
        Err(e) => {
            return Err(
                AppError::io(messages::text("ui.runtime.app_state.345", &[]))
                    .with_detail(e.to_string()),
            )
        }
    };
    /*
     * **先探代次、低代次先迁、迁完再解析**：`1` 代文件里可能有**已经退役的枚举值**
     * （`"origin":"mine"`），直接 `from_slice` 会先失败 ⇒ 迁移就没机会跑。
     * 探不出代次的（坏 JSON / 没有 `appStateSchema`）交给下面如实报错。
     */
    let mut value = serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| {
        AppError::corrupted(messages::text("ui.runtime.app_state.346", &[]))
            .with_detail(e.to_string())
    })?;
    migrate_state(&mut value)?;
    let mut state: AppStateFile = serde_json::from_value(value).map_err(|e| {
        AppError::corrupted(messages::text("ui.runtime.app_state.347", &[]))
            .with_detail(e.to_string())
    })?;
    /* 旧文件里"还没有这一格"的偏好，按**此刻的解析默认**补成显式值；补过就立刻写回。
    装了新版第一次打开，盘上那份就和"新版认识的形状"对齐了 —— 用户什么都不用点，
    他自己的数据（使用中指针 / 草稿 / 数据源 / 逐参数账）一个字节没动。 */
    if state.heal() {
        if let Err(e) = crate::fsx::atomic::atomic_write_json(&state_file(root), &state) {
            /* 写不回去不算读失败：内存里已经是补齐的那一份，下一次写操作还会再试 */
            tracing::warn!("补齐后的状态没写回去：{}", e.message);
        }
    }
    Ok(state)
}

/// **已知代次 → 当前代次**的升级（就地改 JSON 树，只在内存里转，不落盘）。
///
/// 三条判据（缺一条都会变成"要么静默丢数据、要么把新数据当旧数据改"）：
/// - **当前代次**：原样返回；
/// - **低代次（已知）**：按明确路径逐代升。到 2026-10-14 只有一条 `1 → 2`：
///   指针与草稿里的旧枚举值改成现名、本地线落点从 `presets-mine/…` 改成
///   `presets-local/…`（**纯重命名**：文件本体在盘上的位置不动，动的是记在哪）；
/// - **未来代次**：**拒绝**，如实报错。降级程序按旧结构去读新文件，越读越糟；
///   代次认不了就不动手，原文件一个字节不改。
fn migrate_state(value: &mut serde_json::Value) -> Result<(), AppError> {
    let Some(schema) = value
        .get("appStateSchema")
        .and_then(serde_json::Value::as_u64)
    else {
        return Err(AppError::corrupted(messages::text(
            "ui.runtime.app_state.348",
            &[],
        )));
    };
    if schema > u64::from(APP_STATE_SCHEMA) {
        return Err(AppError::corrupted(messages::text(
            "ui.runtime.app_state.349",
            &[
                ("schema", &schema.to_string()),
                ("APP_STATE_SCHEMA", &APP_STATE_SCHEMA.to_string()),
            ],
        )));
    }
    if schema < 2 {
        migrate_v1_to_v2(value);
    }
    value["appStateSchema"] = serde_json::Value::from(APP_STATE_SCHEMA);
    Ok(())
}

/// `1 → 2`：本地线落点换代（`presets-mine/` → `presets-local/`），
/// **外加**把那一代里已经退役的枚举值（`"mine"`）改写成现名。
///
/// 为什么在 `serde_json::Value` 上做、而不是在结构体上做：`"mine"` 那条别名已经退役
/// （见 [`super::state::ActiveOrigin`]），**硬解析会先失败** ⇒ 结构体那条路根本走不到。
/// 先按 JSON 树把两件事做完（旧枚举值改现名 + 路径换前缀），再交给 serde 判定一次：
/// 改完还解析不了，那就是真坏档，照旧 `CORRUPTED`。
///
/// 只动**确实在旧前缀下**的那些路径、以及**确实写着旧枚举值**的那种字段，其余原样。
fn migrate_v1_to_v2(value: &mut serde_json::Value) {
    let prefix = format!("{LEGACY_LOCAL_DIR}/");
    /* 前缀改指与旧三文件那条路**共用同一处实现**（同一事实一套规则） */
    let to_new = |rel: &str| -> String { repoint_legacy_prefix(rel) };

    /* 指针与草稿：枚举值（"mine" → "local"）+ 落点前缀（正文草稿只认路径，没有枚举） */
    for key in ["activePreset", "draft", "textDraft"] {
        let Some(section) = value
            .get_mut(key)
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        if section.get("origin").and_then(serde_json::Value::as_str) == Some("mine") {
            section.insert("origin".into(), serde_json::Value::from("local"));
        }
        if let Some(rel) = section.get("path").and_then(serde_json::Value::as_str) {
            let moved = to_new(rel);
            section.insert("path".into(), serde_json::Value::from(moved));
        }
    }

    /*
     * 逐参数「云端更新」处理账的键是**本地线路径**（与草稿同一把钥匙，见 [`repoint_local`]）：
     * 不跟着改的话，"这一项我已经处理过了"会凭空消失，云端下一次发布又全翻出来。
     */
    if let Some(books) = value
        .get_mut("paramDecisions")
        .and_then(serde_json::Value::as_object_mut)
    {
        let moved: Vec<(String, String, serde_json::Value)> = books
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(k, v)| (k.clone(), to_new(k), v.clone()))
            .collect();
        for (old_key, new_key, book) in moved {
            books.remove(&old_key);
            books.insert(new_key, book);
        }
    }
}

/// 迁移的读半边：`app-state.json` 还不在时，按格读三个旧文件拼出快照。
/// 旧文件缺席 = `None`（合法）；坏档照旧 `CORRUPTED` —— 迁移不降低"坏档不静默"。
fn legacy_snapshot(root: &Path) -> Result<AppStateFile, AppError> {
    let mut snapshot = AppStateFile {
        app_state_schema: APP_STATE_SCHEMA,
        active_preset: super::state::read_active_file(root)?,
        draft: super::state::read_draft_file(root)?,
        /* 正文草稿这一格是 2026-10-10 才有的：旧档里本来就没有它 */
        text_draft: None,
        preset_source: super::source::read_source_file(root)?,
        /* 逐参数决定账是 2026-10-09 才有的格：旧档里本来就没有它 */
        param_decisions: BTreeMap::new(),
        /* 「上次云端值」是 2026-10-31 才有的格：旧档里本来就没有它 */
        param_origins: BTreeMap::new(),
        /* 主题这一格是 2026-10-12 才有的：旧档里本来就没有它（没选过 = None） */
        theme: None,
        /* 界面语言这一格是 2026-10-25 才有的：旧档里本来就没有它（没选过 = 跟随系统） */
        locale: None,
        /* 自动清理这一格是 2026-10-13 才有的：旧档里本来就没有它（没选过 = 开着） */
        auto_clean_history: None,
        /* 自动检查更新是 2026-11-05 才有的：旧档里本来就没有它（没选过 = 开着） */
        auto_check_update: None,
        /* 联网功能同理：旧档里没有它（没选过 = 开着） */
        online: None,
        /* 更新渠道是 2026-11-20 才有的：旧档里没有（没选过 = 正式版） */
        update_channel: None,
        pending_update: None,
        /* 窗口置顶 / 窄窗 / 上一次手动几何是 2026-10-17 才有的格：旧档里没有 */
        pin: None,
        compact: None,
        last_window_box: None,
        /* 切片器窗口这一格是 2026-11-12 才有的：旧档里本来就没有它（没记过 = None） */
        slicer_window: None,
        pin_before_compact: None,
        /* 后处理偏好这一格是 2026-10-17 才有的：旧档里本来就没有它（没动过 = 出厂档） */
        postproc: None,
        /* 预设页偏好这一格是 2026-10-20 才有的：旧档里本来就没有它（没动过 = 出厂档） */
        presets: None,
    };
    retire_legacy_paths(&mut snapshot);
    Ok(snapshot)
}

/* ---------- 旧目录前缀的读写半边（**只服务迁移**，别在别处再用这个字面量） ---------- */

/// 把 `presets-mine/…` 改成 `presets-local/…`；不在旧前缀下就原样返回。
///
/// 两处调用：`1 → 2`（读老 `app-state.json`）与 [`retire_legacy_paths`]（旧三文件那条路）。
/// 抽成一处是因为这两条路上的判据必须**一字不差地一样** —— 同一事实两处实现，
/// 早晚有一天只有一处被改（这个仓库在别处已经踩过）。
fn repoint_legacy_prefix(rel: &str) -> String {
    let prefix = format!("{LEGACY_LOCAL_DIR}/");
    match rel.strip_prefix(&prefix) {
        Some(rest) => format!("{}/{rest}", crate::fsx::paths::LOCAL_DIR),
        None => rel.to_owned(),
    }
}

/// 旧三文件那条路（[`legacy_snapshot`]）的**补正**：把路径从旧目录前缀换成新前缀。
///
/// 为什么需要它：那三个文件（`run/active-preset.json` / `run/draft-preset.json`）
/// 是 **1 代之前**的"一种状态一个文件"时代的产物，里面写的路径是**当时的**目录名
/// `presets-mine/…`；而今天 [`super::local::check_local_prefix`] 只认 `presets-local/…`
/// ⇒ 不换的话，那份"我自己的预设"在界面上是**隐形的**（列表里没有它，指针也解析不到）。
///
/// 与 `1 → 2` 是同一个语义、同一套规则，只是入口不同（那条在读 `app-state.json`，
/// 这条在读老三文件），所以共用 [`repoint_legacy_prefix`]。
fn retire_legacy_paths(state: &mut AppStateFile) {
    if let Some(active) = state.active_preset.as_mut() {
        if active.origin == super::state::ActiveOrigin::Local {
            if let Some(rel) = active.path.as_deref() {
                active.path = Some(repoint_legacy_prefix(rel));
            }
        }
    }
    if let Some(draft) = state.draft.as_mut() {
        if draft.origin == super::state::ActiveOrigin::Local {
            if let Some(rel) = draft.path.as_deref() {
                draft.path = Some(repoint_legacy_prefix(rel));
            }
        }
    }
}

/// AppState 的**唯一写入口**：读出整份 → 改这一格 → 整份原子写回。
/// `app-state.json` 不在时先把旧文件并进来（惰性迁移），写成功后退役旧文件；
/// `f` 失败则什么都不写、什么都不删。
fn with_state<T>(
    root: &Path,
    f: impl FnOnce(&mut AppStateFile) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = state_lock();
    let migrating = !state_file(root).exists();
    let mut state = load_locked(root)?;
    let out = f(&mut state)?;
    atomic_write_json(&state_file(root), &state)?;
    if migrating {
        for legacy in legacy_files(root) {
            match std::fs::remove_file(&legacy) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!(
                    path = %legacy.display(),
                    detail = %e,
                    "旧状态文件没删掉（不影响：读端只认 app-state.json）"
                ),
            }
        }
    }
    Ok(out)
}

/* ---------- activePreset：使用中指针 ---------- */

/// 当前使用的是哪一份。`None` = 还没用任何一份（合法状态，不是错误）
pub fn active_preset(root: &Path) -> Result<Option<ActivePreset>, AppError> {
    Ok(load(root)?.active_preset)
}

/// 记下"用这一份云端的"。`file` 来自 catalog；
/// 指纹优先用目录登记的期望值，没登记就对盘上真字节算一次（算不出 = 文件不在，报错）。
pub fn set_active_preset(root: &Path, file: &CatalogFile) -> Result<ActivePreset, AppError> {
    let sha256 = match file.expected_sha() {
        Some(want) => want.to_owned(),
        None => {
            let bytes = super::delivery::stored_bytes(root, file).ok_or_else(|| {
                AppError::not_found(messages::text(
                    "ui.runtime.app_state.350",
                    &[("v1", &file.file_name.to_string())],
                ))
            })?;
            hex(&Sha256::digest(&bytes))
        }
    };
    with_state(root, |state| {
        let active = ActivePreset {
            active_schema: super::state::ACTIVE_SCHEMA,
            origin: ActiveOrigin::Preset,
            file_name: file.file_name.clone(),
            sha256,
            path: None,
            content_id: None,
            identity_id: None,
        };
        state.active_preset = Some(active.clone());
        Ok(active)
    })
}

/// 记下"用我自己那一份"（`presets-local/…`）。`rel` 是相对用户根的路径，
/// `sha256` 是应用那一刻它的字节摘要（用户后来自己改它就是"漂了"—— 对用户线是正常事）。
pub fn set_active_local(
    root: &Path,
    rel: &str,
    sha256: &str,
    content_id: Option<&str>,
) -> Result<ActivePreset, AppError> {
    set_active_local_with_identity(root, rel, sha256, content_id, None)
}

/// 带稳定身份的「使用」落指针（历史接口保留旧签名，新写路径走它）。
pub fn set_active_local_with_identity(
    root: &Path,
    rel: &str,
    sha256: &str,
    content_id: Option<&str>,
    identity_id: Option<&str>,
) -> Result<ActivePreset, AppError> {
    let file_name = Path::new(rel)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel.to_owned());
    with_state(root, |state| {
        let active = ActivePreset {
            active_schema: super::state::ACTIVE_SCHEMA,
            origin: ActiveOrigin::Local,
            file_name,
            sha256: sha256.to_owned(),
            path: Some(rel.to_owned()),
            content_id: content_id.map(str::to_owned),
            identity_id: identity_id.map(str::to_owned),
        };
        state.active_preset = Some(active.clone());
        Ok(active)
    })
}

/// 撤销使用。幂等：本来就没在用也不报错。
pub fn clear_active_preset(root: &Path) -> Result<(), AppError> {
    with_state(root, |state| {
        state.active_preset = None;
        Ok(())
    })
}

/* ---------- draft：编辑中的那一份 ---------- */

/// 读草稿。没有 → `None`（还没开始改就是这个状态）
pub fn draft(root: &Path) -> Result<Option<PresetDraft>, AppError> {
    Ok(load(root)?.draft)
}

/// 落一份草稿（整份替换旧的 —— 同一时刻只改一份，写新的自然盖旧的）
pub fn set_draft(
    root: &Path,
    subject: &DraftSubject,
    source_sha256: &str,
    text: &str,
) -> Result<PresetDraft, AppError> {
    with_state(root, |state| {
        let draft = PresetDraft {
            draft_schema: super::state::DRAFT_SCHEMA,
            origin: subject.origin,
            source_file_name: subject.file_name.clone(),
            path: subject.path.clone(),
            content_id: subject.content_id.clone(),
            source_sha256: source_sha256.to_owned(),
            text: text.to_owned(),
            updated_unix: now_unix(),
        };
        state.draft = Some(draft.clone());
        Ok(draft)
    })
}

/// **一次性读改写草稿**（2026-10-21）：闭包拿到的永远是**此刻**的正文，返回 `Err` 整次不写。
///
/// # 为什么必须有这一条
///
/// `draft()` 与 `set_draft()` 各自加锁（[`state_lock`]），中间那一段**不设防**。
/// 而参数页一次手势会连发多条字段改动（拖一下擦料塔 = X + Y 两条），两条命令交错时
/// 都是"读旧正文 → 改一项 → 写回"，后写的那条把先写的那条冲掉。
/// 真机症状（2026-10-21 作者报的）：把塔拖到 (101, 85)，保存后重进只剩 Y=85、X 还是 20；
/// 修改历史里两项都记着 —— 内存里对、盘上丢了一半。
///
/// 所以凡是"读出来算一下再写回去"的路径，一律走这一条（锁内完成）。
pub fn update_draft<T>(
    root: &Path,
    f: impl FnOnce(&PresetDraft) -> Result<(String, T), AppError>,
) -> Result<T, AppError> {
    with_state(root, |state| {
        let draft = state.draft.as_ref().ok_or_else(|| {
            AppError::invalid_argument(messages::text("ui.runtime.app_state.351", &[]))
        })?;
        let (text, out) = f(draft)?;
        /* 只换正文：来源与打开那一刻的指纹保持不动（与 `put_preset_draft` 同一条规矩） */
        if let Some(d) = state.draft.as_mut() {
            d.text = text;
            d.updated_unix = now_unix();
        }
        Ok(out)
    })
}

/// 丢掉草稿（放弃 / 保存完之后）。没有草稿也不算错（幂等）
pub fn clear_draft(root: &Path) -> Result<(), AppError> {
    with_state(root, |state| {
        state.draft = None;
        Ok(())
    })
}

/* ---------- text_draft：「编辑文件」那条链（2026-10-10） ---------- */

/// 读正文草稿。没有 → `None`（编辑器没开就是这个状态）
pub fn text_draft(root: &Path) -> Result<Option<PresetTextDraft>, AppError> {
    Ok(load(root)?.text_draft)
}

/// 落一份正文草稿（整份替换 —— 同一时刻只改一份）
pub fn set_text_draft(
    root: &Path,
    file_name: &str,
    path: &str,
    text: &str,
) -> Result<PresetTextDraft, AppError> {
    with_state(root, |state| {
        let draft = PresetTextDraft {
            draft_schema: super::state::DRAFT_SCHEMA,
            file_name: file_name.to_owned(),
            path: path.to_owned(),
            text: text.to_owned(),
            updated_unix: now_unix(),
        };
        state.text_draft = Some(draft.clone());
        Ok(draft)
    })
}

/// 丢掉正文草稿（放弃 / 保存完 / 被另一侧作废）。没有也不算错（幂等）
pub fn clear_text_draft(root: &Path) -> Result<(), AppError> {
    with_state(root, |state| {
        state.text_draft = None;
        Ok(())
    })
}

/// **用户文件改过名之后，两本状态账跟着走**（使用中指针 + 草稿，一次写里一起改 ——
/// 以前是两个文件各写各的，现在合并成一次原子替换）。只动"正指着这一份 / 改的是这一份"
/// 的**用户线**条目：路径与文件名换成新的，指纹与正文原样（文件一个字节没动）。
/// 返回 `(指针跟了, 草稿跟了)`。
pub fn repoint_local(
    root: &Path,
    old_rel: &str,
    new_rel: &str,
    new_file_name: &str,
) -> Result<(bool, bool), AppError> {
    with_state(root, |state| {
        let mut active_followed = false;
        if let Some(active) = state.active_preset.as_mut() {
            if active.origin == ActiveOrigin::Local && active.path.as_deref() == Some(old_rel) {
                active.file_name = new_file_name.to_owned();
                active.path = Some(new_rel.to_owned());
                active_followed = true;
            }
        }
        let mut draft_followed = false;
        if let Some(draft) = state.draft.as_mut() {
            if draft.origin == ActiveOrigin::Local && draft.path.as_deref() == Some(old_rel) {
                draft.source_file_name = new_file_name.to_owned();
                draft.path = Some(new_rel.to_owned());
                draft_followed = true;
            }
        }
        /*
         * 逐参数决定账按**路径**认这一份（与草稿同一条钥匙）：改名之后它得跟到新路径上，
         * 否则"这项云端更新我已经处理过了"会凭空消失，云端下一次发布又把它们全翻出来。
         */
        if let Some(book) = state.param_decisions.remove(old_rel) {
            state.param_decisions.insert(new_rel.to_owned(), book);
        }
        /* 「上次云端值」按同一条钥匙跟着走：改名不该让"我上次拿到的是 A"凭空消失 */
        if let Some(book) = state.param_origins.remove(old_rel) {
            state.param_origins.insert(new_rel.to_owned(), book);
        }
        Ok((active_followed, draft_followed))
    })
}

/* ---------- paramDecisions：逐参数「云端更新」处理账 ---------- */

/// 这一份用户预设上，**我做过的那些决定**（参数 key → 决定）。没有处理过就是空表。
pub fn param_decisions(
    root: &Path,
    rel: &str,
) -> Result<BTreeMap<String, ParamDecision>, AppError> {
    Ok(load(root)?
        .param_decisions
        .get(rel)
        .cloned()
        .unwrap_or_default())
}

/// 记下/覆盖若干项决定（同一份文件上的**合并写**，别的项一个不动）。
///
/// 幂等：同样的决定记两次结果一样。一次写里整份状态原子替换 ——
/// 「采用」这种一次改几十项的动作也只有一个中间的态。
pub fn record_param_decisions(
    root: &Path,
    rel: &str,
    entries: &[(String, ParamDecision)],
) -> Result<(), AppError> {
    if entries.is_empty() {
        return Ok(());
    }
    with_state(root, |state| {
        let book = state.param_decisions.entry(rel.to_owned()).or_default();
        for (key, decision) in entries {
            book.insert(key.clone(), decision.clone());
        }
        Ok(())
    })
}

/// 忘掉这一份的整本决定账（文件被删掉时用）。没有账也不报错（幂等）。
pub fn forget_param_decisions(root: &Path, rel: &str) -> Result<(), AppError> {
    with_state(root, |state| {
        state.param_decisions.remove(rel);
        /* 「上次云端值」与它同生共死：文件都不在了，那一版的值也不该留着占位置 */
        state.param_origins.remove(rel);
        Ok(())
    })
}

/* ---------- paramOrigins：逐参数「上次云端值」（2026-10-31） ---------- */

/// 这一份用户预设上，**我上次从云端拿到的那些值**（参数 key → 那一版的值）。
/// 没改过参数就是空表。
pub fn param_origins(root: &Path, rel: &str) -> Result<BTreeMap<String, ParamOrigin>, AppError> {
    Ok(load(root)?
        .param_origins
        .get(rel)
        .cloned()
        .unwrap_or_default())
}

/// 记下/覆盖若干项的「上次云端值」（同一份文件上的**合并写**，别的项一个不动）。
///
/// ★ **写不写由调用方判**（只有两个时刻，见 [`ParamOrigin`]）—— 这里只管合并与落盘，
/// 不在这里另做一套"该不该"的判断（判据只留一处）。
pub fn record_param_origins(
    root: &Path,
    rel: &str,
    entries: &[(String, ParamOrigin)],
) -> Result<(), AppError> {
    if entries.is_empty() {
        return Ok(());
    }
    with_state(root, |state| {
        let book = state.param_origins.entry(rel.to_owned()).or_default();
        for (key, origin) in entries {
            book.insert(key.clone(), origin.clone());
        }
        Ok(())
    })
}

/* ---------- 客户端壳偏好的「恢复默认」（2026-11-18） ---------- */

/// 「恢复默认」的另一半：把**客户端壳那几格**清回"没选过"（`None`）。
///
/// 写死出厂值会让以后改 `presets/client-defaults.toml` 不再惠及老用户 ——
/// 清 `None` 与后处理那 15 项同一条口径（`null` = 没设过 ⇒ 读出厂）。
///
/// 动的是：主题、语言、自动清理、自动检查更新、预设页那三项（整格 `presets`）、
/// 数据源覆盖。**不动**窗口几何 / 置顶 / 使用中指针 / 草稿 —— 那些是"现在长什么样"，
/// 不是偏好。
pub fn clear_client_prefs(root: &Path) -> Result<(), AppError> {
    with_state(root, |state| {
        state.theme = None;
        state.locale = None;
        state.auto_clean_history = None;
        state.auto_check_update = None;
        state.online = None;
        state.presets = None;
        state.preset_source = None;
        Ok(())
    })
}

/* ---------- presetSource：数据源设置 ---------- */

/// 读数据源设置。没有 → `None`（**没配过是合法状态**）
pub fn preset_source(root: &Path) -> Result<Option<PresetSource>, AppError> {
    Ok(load(root)?.preset_source)
}

/// 记下"当前用这个源"（校验在 [`super::source::make_source`]，这里只管落盘）
pub fn set_preset_source(root: &Path, source: PresetSource) -> Result<PresetSource, AppError> {
    with_state(root, |state| {
        state.preset_source = Some(source.clone());
        Ok(source)
    })
}

/// 撤掉用户覆盖：这一格清空（幂等）。「回到内置默认」只有这一条路。
pub fn clear_preset_source(root: &Path) -> Result<(), AppError> {
    with_state(root, |state| {
        state.preset_source = None;
        Ok(())
    })
}

/* ---------- theme：界面主题偏好 ---------- */

/// 读主题偏好。**还没选过** ⇒ `[Client] Theme` 那一格（出厂「跟随系统」）。
///
/// 盘上"没选过"与"选了跟随系统"仍是两码事（见 [`ThemePref`] 的模块注释），只是
/// 出口这里已经把前一种解成了出厂档 —— 界面不必拿 `null` 自己猜（猜的那一份迟早与
/// 后端落地的那一份漂开）。
pub fn theme(root: &Path) -> Result<Option<ThemePref>, AppError> {
    let fallback = super::client_defaults::client_defaults().theme;
    Ok(Some(load(root)?.theme.unwrap_or(fallback)))
}

/// 记下主题偏好（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
pub fn set_theme(root: &Path, pref: ThemePref) -> Result<ThemePref, AppError> {
    with_state(root, |state| {
        state.theme = Some(pref);
        Ok(pref)
    })
}

/* ---------- locale：界面语言 ---------- */

/// 界面语言偏好。**还没选过** ⇒ `[Client] Locale` 那一格（出厂「跟随系统」），与 [`theme`] 同一条。
pub fn locale(root: &Path) -> Result<Option<LocalePref>, AppError> {
    let fallback = super::client_defaults::client_defaults().locale;
    Ok(Some(load(root)?.locale.unwrap_or(fallback)))
}

/// 记下界面语言（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
///
/// ★ 这一层只落盘、**不翻进程内的语言** —— 那一步在 `ipc::prefs::set_locale` 里
/// （写成功之后才翻，否则盘上写失败、界面却已经换了一套字，两处就不一致了）。
pub fn set_locale(root: &Path, pref: LocalePref) -> Result<LocalePref, AppError> {
    with_state(root, |state| {
        state.locale = Some(pref);
        Ok(pref)
    })
}

/* ---------- autoCleanHistory：执行记录的自动清理开关 ---------- */

/// 自动清理开着吗。**还没选过 ⇒ `[Client] AutoCleanHistory`**（出厂开）。
///
/// 读者是清理那两条入口（[`crate::retention`]）—— 界面不直接读它，
/// 设置页那一格走 `ipc::prefs` 的命令。
pub fn auto_clean_history(root: &Path) -> Result<bool, AppError> {
    let fallback = super::client_defaults::client_defaults().auto_clean_history;
    Ok(load(root)?.auto_clean_history.unwrap_or(fallback))
}

/// 记下自动清理开关（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
pub fn set_auto_clean_history(root: &Path, enabled: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        state.auto_clean_history = Some(enabled);
        Ok(enabled)
    })
}

/* ---------- autoCheckUpdate：软件更新的自动检查开关 ---------- */

/// 自动检查开着吗。**还没选过 ⇒ `[Client] AutoCheckUpdate`**（出厂开）。
///
/// 读者是 [`crate::runtime::update_check`] —— 界面不直接读它，设置页那格走 `ipc::prefs`。
/// **联网功能开着吗**。还没选过 ⇒ `[Client] Online`（出厂开）。
///
/// 它是「这个程序出不出网」的唯一判据：预设 / 模型下载、检查更新、匿名统计
/// 都在自己的命令开头问这一句（见各命令的 `online_guard`）。
pub fn online(root: &Path) -> Result<bool, AppError> {
    let fallback = super::client_defaults::client_defaults().online;
    Ok(load(root)?.online.unwrap_or(fallback))
}

/// 开关联网功能。落盘成功即生效 —— 已经发出的请求不撤回，之后的不再发。
pub fn set_online(root: &Path, enabled: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        state.online = Some(enabled);
        Ok(enabled)
    })
}

pub fn auto_check_update(root: &Path) -> Result<bool, AppError> {
    let fallback = super::client_defaults::client_defaults().auto_check_update;
    Ok(load(root)?.auto_check_update.unwrap_or(fallback))
}

/// 记下自动检查开关（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
pub fn set_auto_check_update(root: &Path, enabled: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        state.auto_check_update = Some(enabled);
        Ok(enabled)
    })
}

/* ---------- updateChannel：自动检查按哪一路查 ---------- */

/// 用户选的更新渠道。**还没选过 ⇒ 按当前构建决定**（见 [`default_update_channel`]）。
///
/// 读者是 [`crate::runtime::update_check`]（自动检查挑哪份清单）；设置页那格走 `ipc::prefs`。
pub fn update_channel(root: &Path) -> Result<super::release_info::UpdateChannel, AppError> {
    /* `load` 已经 heal 过：这里读到的一定是 `Some`；兜底只为"以前写过的旧档"这条退路。 */
    Ok(load(root)?
        .update_channel
        .unwrap_or_else(default_update_channel))
}

/// 记下更新渠道（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
pub fn set_update_channel(
    root: &Path,
    channel: super::release_info::UpdateChannel,
) -> Result<super::release_info::UpdateChannel, AppError> {
    with_state(root, |state| {
        state.update_channel = Some(channel);
        Ok(channel)
    })
}

/* ---------- pendingUpdate（retired）：只服务一次性迁移 ---------- */

/// 旧账那一格（**只给迁移读**，界面与检查事务都不再读它）。
pub fn pending_update(root: &Path) -> Result<Option<String>, AppError> {
    Ok(load(root)?.pending_update)
}

/// 迁移搬完、新快照落盘之后把它清掉（写整份状态时该键本就不再序列化）。
pub fn set_pending_update(root: &Path, version: Option<&str>) -> Result<(), AppError> {
    with_state(root, |state| {
        state.pending_update = version.map(str::to_owned);
        Ok(())
    })
}

/* ---------- postproc：后处理这一层怎么看、怎么跑（2026-10-17） ---------- */

/// 读后处理偏好。**整格 `None` = 一项都没动过** —— 调用方用 [`PostprocPrefs::default`]
/// 顶上（它的 [`PostprocPrefs::resolved`] 就是出厂档，见类型注释）。
pub fn postproc_prefs(root: &Path) -> Result<PostprocPrefs, AppError> {
    Ok(load(root)?.postproc.unwrap_or_default())
}

/// 记下后处理偏好（整份状态原子替换，别的格一个不动）。
///
/// **整格覆盖**：界面上那些开关是"一次改一项"，但传进来的永远是**改完之后的全量**
/// （界面手里就有全量，见 `src/app/settings/PageSettings.tsx`）——
/// 这样"清掉某一项回到出厂"能表达出来（传 `None` 进来），而"改一项"只是把那一项填上。
/// 逐项合并的写法做不到"清回出厂"。
pub fn set_postproc_prefs(root: &Path, prefs: PostprocPrefs) -> Result<PostprocPrefs, AppError> {
    with_state(root, |state| {
        state.postproc = Some(prefs.clone());
        Ok(prefs)
    })
}

/* ---------- 切片器窗口：我们启的那一个（2026-11-12） ---------- */

/// 上一次由我们拉起来的切片器 PID（`None` = 没记过）。
pub fn slicer_window_pid(root: &Path) -> Result<Option<u32>, AppError> {
    Ok(load(root)?.slicer_window.map(|w| w.pid))
}

/// 记下 / 清掉那个 PID（整份状态原子替换，别的格一个不动）。
pub fn set_slicer_window_pid(root: &Path, pid: Option<u32>) -> Result<(), AppError> {
    with_state(root, |state| {
        state.slicer_window = pid.map(|pid| SlicerWindow { pid });
        Ok(())
    })
}

/* ---------- presets：预设这一页的偏好（2026-10-20） ---------- */

/// 读预设页偏好。整格 `None` = 一项都没动过 ⇒ [`PresetPrefs::default`]（全出厂档）。
pub fn preset_prefs(root: &Path) -> Result<PresetPrefs, AppError> {
    Ok(load(root)?.presets.unwrap_or_default())
}

/// **复制出来的那一份跟不跟云端**（出厂见 `presets/client-defaults.toml` 的 `[Client]`）。
///
/// ★ 回的是**解析后的 `bool`**：盘上"没选过"是 `None`，而"没选过"该怎么解释是
/// **后端的事** —— 界面不自己拿 `null` 去猜（猜出来的那一档迟早与真正执行排除的
/// 那一侧漂开）。与 [`auto_clean_history`] 同一条口径。
pub fn copies_follow_cloud(root: &Path) -> Result<bool, AppError> {
    let fallback = super::client_defaults::client_defaults().copies_follow_cloud;
    Ok(preset_prefs(root)?.copies_follow_cloud.unwrap_or(fallback))
}

/// 记下「复制出来的也跟着云端更新」（整份状态原子替换，别的格一个不动）。
pub fn set_copies_follow_cloud(root: &Path, enabled: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        let mut prefs = state.presets.clone().unwrap_or_default();
        prefs.copies_follow_cloud = Some(enabled);
        state.presets = Some(prefs);
        Ok(enabled)
    })
}

/// **换上一份预设之后自动复制它的后处理脚本**（出厂见 `presets/client-defaults.toml`）。
///
/// 与 [`copies_follow_cloud`] 同一条口径：盘上"没选过"是 `None`，
/// "没选过怎么解释"是后端的事，界面不拿 `null` 去猜。
pub fn auto_copy_script(root: &Path) -> Result<bool, AppError> {
    let fallback = super::client_defaults::client_defaults().auto_copy_script;
    Ok(preset_prefs(root)?.auto_copy_script.unwrap_or(fallback))
}

/// 记下「使用之后自动复制后处理脚本」（整份状态原子替换，别的格一个不动）。
pub fn set_auto_copy_script(root: &Path, enabled: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        let mut prefs = state.presets.clone().unwrap_or_default();
        prefs.auto_copy_script = Some(enabled);
        state.presets = Some(prefs);
        Ok(enabled)
    })
}

/// **下载之后自动设为使用中**（出厂见 `presets/client-defaults.toml`）。
pub fn auto_use_after_download(root: &Path) -> Result<bool, AppError> {
    let fallback = super::client_defaults::client_defaults().auto_use_after_download;
    Ok(preset_prefs(root)?
        .auto_use_after_download
        .unwrap_or(fallback))
}

/// 记下「下载之后自动设为使用中」（整份状态原子替换，别的格一个不动）。
pub fn set_auto_use_after_download(root: &Path, enabled: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        let mut prefs = state.presets.clone().unwrap_or_default();
        prefs.auto_use_after_download = Some(enabled);
        state.presets = Some(prefs);
        Ok(enabled)
    })
}

/// 管线要的那一份（已解掉 `None`、已夹量程）。
pub fn resolved_postproc_prefs(root: &Path) -> Result<ResolvedPostprocPrefs, AppError> {
    Ok(postproc_prefs(root)?.resolved())
}

/* ---------- pin / compact / lastWindowBox：窗口怎么摆（2026-10-17） ---------- */

/// 主窗置顶档位。**`None` = 还没选过 ⇒ `page`**（见 [`PinPref`]）。
pub fn pin(root: &Path) -> Result<PinPref, AppError> {
    Ok(load(root)?.pin.unwrap_or(PinPref::Page))
}

/// 记下置顶档位（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
pub fn set_pin(root: &Path, pref: PinPref) -> Result<PinPref, AppError> {
    with_state(root, |state| {
        state.pin = Some(pref);
        Ok(pref)
    })
}

/// 主窗在不在窄窗态。**`None` = 还没选过 ⇒ 不在**。
pub fn compact(root: &Path) -> Result<bool, AppError> {
    Ok(load(root)?.compact.unwrap_or(false))
}

/// 记下窄窗态（整份状态原子替换，别的格一个不动）。返回写进去的那一档。
pub fn set_compact(root: &Path, on: bool) -> Result<bool, AppError> {
    with_state(root, |state| {
        state.compact = Some(on);
        Ok(on)
    })
}

/// 上一次手动摆放的窗口几何（没记过 = `None`，退出窄窗时按出厂尺寸居中兜底）。
pub fn last_window_box(root: &Path) -> Result<Option<WindowBox>, AppError> {
    Ok(load(root)?.last_window_box)
}

/// 记下这一次手动摆放。**高频调用**（拖窗 / 拉窗），调用方要自己防抖 ——
/// 这里只管"整份状态原子替换"，不替谁攒批。
pub fn set_last_window_box(root: &Path, b: WindowBox) -> Result<(), AppError> {
    with_state(root, |state| {
        state.last_window_box = Some(b);
        Ok(())
    })
}

/// 进窄窗之前的置顶档（`None` = 没有可还原的 —— 不在窄窗，或那一趟本来就没记）。
pub fn pin_before_compact(root: &Path) -> Result<Option<PinPref>, AppError> {
    Ok(load(root)?.pin_before_compact)
}

/// 记下 / 清掉"进窄窗之前的置顶档"。退出窄窗还原完就该清掉（`None`），
/// 否则下一次进窄窗会拿一个过期的原档去还原。
pub fn set_pin_before_compact(root: &Path, pref: Option<PinPref>) -> Result<(), AppError> {
    with_state(root, |state| {
        state.pin_before_compact = pref;
        Ok(())
    })
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::{paths, source, state};
    use super::*;
    use crate::error::ErrorCode;
    use crate::fsx::atomic::atomic_write;

    fn entry(name: &str, content: &[u8]) -> CatalogFile {
        CatalogFile {
            kind: "mkp_preset".to_owned(),
            file_name: name.to_owned(),
            /* 真实布局：交付根相对路径 = 客户端落点（都是 `mkp/presets/…`） */
            path: format!("mkp/presets/{name}"),
            machine_id: "A1".to_owned(),
            version_id: "STANDARD".to_owned(),
            sha256: Some(hex(&Sha256::digest(content))),
            size: Some(content.len() as u64),
            ..Default::default()
        }
    }

    /// 「动作后等待」的出厂档是开、2 秒；显式 0 表示用户关了（不是"等 0 秒"）。
    #[test]
    fn the_default_dwell_is_two_seconds_and_zero_means_off() {
        let d = PostprocPrefs::default().resolved();
        assert_eq!(d.debug_dwell_sec, Some(DEBUG_DWELL_SEC_DEFAULT));

        let off = PostprocPrefs {
            debug_dwell_sec: Some(0.0),
            ..Default::default()
        }
        .resolved();
        assert_eq!(off.debug_dwell_sec, None, "0 秒是关，不是一条 G4 S0");

        let on = PostprocPrefs {
            debug_dwell_sec: Some(5.0),
            ..Default::default()
        }
        .resolved();
        assert_eq!(on.debug_dwell_sec, Some(5.0));
    }

    /// 「恢复默认」清的是"没设过"，不是写死出厂值。清完那几格在盘上是 `None`；
    /// 读回来会经 `heal()` 补成 `client-defaults.toml` 那一档，所以判据是"不带用户覆盖值"
    /// 而不是 `None`——以后改默认值仍能惠及它。
    #[test]
    fn clearing_client_prefs_returns_to_the_shipped_defaults() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        set_theme(root, ThemePref::Dark).unwrap();
        set_locale(root, LocalePref::En).unwrap();
        set_auto_clean_history(root, false).unwrap();
        set_auto_check_update(root, false).unwrap();
        set_copies_follow_cloud(root, true).unwrap();
        set_preset_source(
            root,
            crate::runtime::source::make_source(
                crate::runtime::source::SourceMode::Custom,
                Some("https://example.com/preset-data/production/delivery"),
                crate::runtime::source::CustomShape::Unset,
            )
            .unwrap(),
        )
        .unwrap();

        clear_client_prefs(root).unwrap();
        /* 清完先看**盘上**：那几格写回的是 null（没设过）。 */
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(state_file(root)).unwrap()).unwrap();
        for key in [
            "theme",
            "locale",
            "autoCleanHistory",
            "autoCheckUpdate",
            "presets",
            "presetSource",
        ] {
            assert!(raw.get(key).is_none(), "{key} 清完不该有覆盖值");
        }

        /* 读回来经 heal 补成出厂默认：判据是"用户设过的值不在了"。 */
        let file = load(root).unwrap();
        assert_eq!(file.theme, Some(ThemePref::System));
        assert_eq!(file.locale, Some(LocalePref::System));
        assert!(file.auto_clean_history.unwrap());
        assert!(file.auto_check_update.unwrap());
        assert!(file.presets.is_none(), "预设页三项不在这里补");
        assert!(file.preset_source.is_none(), "数据源覆盖该撤掉");
    }

    /// **`parse` 与 `wire` 必须互相对得上**：`wire()` 出来的一定要 `parse` 得回去。
    ///
    /// 2026-10-30 加 `zh-TW` 时正是漏了 `parse` 那一支 —— `wire` 认、`parse` 不认，
    /// 界面上点「繁體中文」直接报「认不出的界面语言：zh-TW」，而且报错里那句
    /// `只能是 system / zh-CN / en` 也跟着把人带偏。这条判据就是钉这个不对称的。
    #[test]
    fn every_locale_wire_round_trips_through_parse() {
        for p in [
            LocalePref::System,
            LocalePref::ZhCn,
            LocalePref::ZhTw,
            LocalePref::En,
        ] {
            assert_eq!(
                LocalePref::parse(p.wire()),
                Some(p),
                "{} 写得出来却认不回来（parse 漏了一支）",
                p.wire()
            );
        }
        /* 认不出的**不许**静默回落成中文：那会让人以为自己点没反应 */
        assert_eq!(LocalePref::parse("zh-Hans"), None);
        assert_eq!(LocalePref::parse(""), None);
    }

    /* ---------- 整份状态文件的规矩 ---------- */

    /// 什么都没写过：整份状态 = 全 None，且**读不落盘**（没写过的应用不留状态文件）
    #[test]
    fn fresh_app_reads_an_all_none_state_without_writing() {
        let d = tempfile::tempdir().unwrap();
        let state = load(d.path()).unwrap();
        assert!(state.active_preset.is_none());
        assert!(state.draft.is_none());
        assert!(state.preset_source.is_none());
        assert_eq!(state.app_state_schema, APP_STATE_SCHEMA);
        assert!(!state_file(d.path()).exists(), "读不落盘");
    }

    /// **加新偏好必须有登记**：整份状态序列化出来的每个键，要么是已登记的偏好
    /// （[`PREF_FIELDS`]），要么是业务数据。新加一格不改这张表，这里就红 ——
    /// 逼着作者回答"旧档怎么补、要不要升代次"，而不是让旧安装一直缺那一格。
    #[test]
    fn every_persisted_key_is_either_a_registered_pref_or_business_data() {
        const BUSINESS: &[&str] = &[
            "appStateSchema",
            "activePreset",
            "draft",
            "textDraft",
            "presetSource",
            "paramDecisions",
            "paramOrigins",
            "pendingUpdate",
            "lastWindowBox",
            "slicerWindow",
            "pinBeforeCompact",
            "postproc",
            "presets",
        ];
        let mut state = AppStateFile::default();
        state.heal();
        let v = serde_json::to_value(&state).unwrap();
        for key in v.as_object().unwrap().keys() {
            assert!(
                PREF_FIELDS.contains(&key.as_str()) || BUSINESS.contains(&key.as_str()),
                "新加的格 `{key}` 没登记：偏好放进 PREF_FIELDS，业务数据放进 BUSINESS，并想清楚旧档怎么补"
            );
        }
    }

    /// 旧文件缺新偏好时：**读到就补齐并写回盘**，用户的业务数据原样保留。
    #[test]
    fn an_old_file_is_written_back_with_the_new_prefs() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        let old = r#"{ "appStateSchema": 2,
              "theme": "dark",
              "activePreset": { "activeSchema": 1, "origin": "local",
                "fileName": "A1-fast.toml", "sha256": "abc",
                "path": "presets-local/A1-fast.toml" } }"#;
        atomic_write(&state_file(d.path()), old.as_bytes()).unwrap();

        let _ = load(d.path()).unwrap();

        let disk = std::fs::read_to_string(state_file(d.path())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&disk).unwrap();
        assert_eq!(v["theme"], "dark", "用户自己选的主题不许被改");
        assert_eq!(
            v["activePreset"]["fileName"], "A1-fast.toml",
            "业务数据原样保留"
        );
        for key in PREF_FIELDS {
            assert!(
                v.get(*key).is_some(),
                "`{key}` 该在第一次读到时补进盘上那份"
            );
        }
    }

    /// 旧文件里**只有代次**时，读出来每个偏好都得有值 —— 不是 `None` 一直挂着。
    #[test]
    fn a_minimal_legacy_file_gets_every_pref_filled() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(&state_file(d.path()), br#"{"appStateSchema":2}"#).unwrap();

        let s = load(d.path()).unwrap();
        assert!(s.theme.is_some(), "主题该补上");
        assert!(s.locale.is_some(), "语言该补上");
        assert!(s.auto_clean_history.is_some(), "自动清理该补上");
        assert!(s.auto_check_update.is_some(), "自动检查该补上");
        assert!(s.update_channel.is_some(), "更新渠道该补上");
        assert!(s.pin.is_some(), "置顶该补上");
        assert!(s.compact.is_some(), "窄窗该补上");
    }

    /// 坏档不静默：解析不了要响，不能装作"没有"
    #[test]
    fn corrupted_state_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(&state_file(d.path()), "{ 不是 JSON }".as_bytes()).unwrap();
        assert_eq!(load(d.path()).unwrap_err().code, ErrorCode::Corrupted);
    }

    /* ---------- update_draft：一次锁里的读改写（2026-10-21） ---------- */

    /// ★ 参数页那个 bug 的机制：一次手势带多项（拖擦料塔 = X + Y），
    /// 分两条命令各发一次"读草稿 → 只改一项 → 写回"会互相冲掉。
    /// `update_draft` 把读改写收进同一把锁 ⇒ 两个线程各加一行，两行都必须在。
    #[test]
    fn update_draft_never_loses_a_concurrent_edit() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().to_path_buf();
        let subject = DraftSubject::local("x.toml", "presets-local/x.toml");
        set_draft(&root, &subject, "sha", "a = 1\n").unwrap();

        let mut handles = Vec::new();
        for tag in ["x", "y"] {
            let root = root.clone();
            handles.push(std::thread::spawn(move || {
                update_draft(&root, |draft| {
                    Ok((format!("{}{tag} = 1\n", draft.text), ()))
                })
                .unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        let text = draft(&root).unwrap().unwrap().text;
        assert!(text.contains("x = 1"), "丢了 x：{text}");
        assert!(text.contains("y = 1"), "丢了 y：{text}");
    }

    /// 闭包返回 `Err` ⇒ 正文一个字节都不动（与 [`with_state`] 同一条规矩）
    #[test]
    fn update_draft_leaves_the_text_alone_on_error() {
        let d = tempfile::tempdir().unwrap();
        let subject = DraftSubject::local("x.toml", "presets-local/x.toml");
        set_draft(d.path(), &subject, "sha", "a = 1\n").unwrap();
        let err: Result<(), AppError> = update_draft(d.path(), |_| {
            Err(AppError::invalid_argument("这一项改不动"))
        });
        assert!(err.is_err());
        assert_eq!(draft(d.path()).unwrap().unwrap().text, "a = 1\n");
    }

    /// 没有草稿 ⇒ 如实说"没有正在改的那一份"，不造一份空白的出来
    #[test]
    fn update_draft_without_a_draft_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        let err: Result<(), AppError> = update_draft(d.path(), |_| Ok(("不会用到".to_owned(), ())));
        assert_eq!(err.unwrap_err().code, ErrorCode::InvalidArgument);
    }

    /// `1 → 2`：老盘那份（本地线落点还是 `presets-mine/…`）读进来**自动升代次、换前缀**。
    /// 盘上写回的是**补过偏好之后的 2 代**（heal 明确"补过就立刻写回"）；
    /// 判据落在**用户数据逐字不丢**上，而不是"读不落盘"。
    #[test]
    fn schema_one_is_migrated_in_memory_and_paths_are_repointed() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        let json = r#"{ "appStateSchema": 1,
               "activePreset": { "activeSchema": 1, "origin": "mine",
                 "fileName": "A1-fast.toml", "sha256": "abc",
                 "path": "presets-mine/A1-fast.toml" },
               "draft": { "draftSchema": 1, "origin": "mine",
                 "sourceFileName": "A1-fast.toml", "path": "presets-mine/A1-fast.toml",
                 "sourceSha256": "abc",
                 "text": "涂胶 = 1", "updatedUnix": 1 },
               "textDraft": { "draftSchema": 1, "fileName": "A1-fast.toml",
                 "path": "presets-mine/A1-fast.toml", "text": "涂胶 = 1",
                 "updatedUnix": 1 },
               "paramDecisions": { "presets-mine/A1-fast.toml": { "a":
                 { "sha256": "abc", "kind": "adopt" } } } }"#;
        atomic_write(&state_file(d.path()), json.as_bytes()).unwrap();

        let state = load(d.path()).unwrap();
        assert_eq!(state.app_state_schema, APP_STATE_SCHEMA);
        let active = state.active_preset.expect("指针该读得进");
        assert_eq!(
            active.path.as_deref(),
            Some("presets-local/A1-fast.toml"),
            "本地线落点该换成新目录"
        );
        let draft = state.draft.expect("草稿该读得进");
        assert_eq!(draft.path.as_deref(), Some("presets-local/A1-fast.toml"));
        assert!(
            state
                .param_decisions
                .contains_key("presets-local/A1-fast.toml"),
            "逐参数账按同一把路径钥匙存，也得跟着走"
        );
        assert!(!state
            .param_decisions
            .contains_key("presets-mine/A1-fast.toml"));
        let on_disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(state_file(d.path())).unwrap()).unwrap();
        assert_eq!(
            on_disk.get("appStateSchema").and_then(|v| v.as_u64()),
            Some(u64::from(APP_STATE_SCHEMA)),
            "heal 补过偏好就立刻写回，盘上该是 2 代"
        );
    }

    /// 2 代再读一次：**不重复动手**（幂等），值原样。
    #[test]
    fn migrating_twice_is_a_no_op() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        let json = r#"{ "appStateSchema": 2,
               "activePreset": { "activeSchema": 1, "origin": "local",
                 "fileName": "A1-fast.toml", "sha256": "abc",
                 "path": "presets-local/A1-fast.toml" } }"#;
        atomic_write(&state_file(d.path()), json.as_bytes()).unwrap();

        for _ in 0..2 {
            let state = load(d.path()).unwrap();
            assert_eq!(state.app_state_schema, 2);
            assert_eq!(
                state.active_preset.unwrap().path.as_deref(),
                Some("presets-local/A1-fast.toml"),
                "已经在新目录里的路径不该被再改一次"
            );
        }
    }

    /// 迁移**不改盘**：失败路径（这里是坏 JSON）要如实报错，原文件一个字节不动。
    #[test]
    fn a_failed_parse_leaves_the_original_file_alone() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        let broken = "{ \"appStateSchema\": 1, \"activePreset\": { 不是 JSON }".as_bytes();
        atomic_write(&state_file(d.path()), broken).unwrap();

        assert_eq!(load(d.path()).unwrap_err().code, ErrorCode::Corrupted);
        assert_eq!(
            std::fs::read(state_file(d.path())).unwrap(),
            broken,
            "报错不写盘、不重置"
        );
    }

    /// **上一代写下的布尔 `autoTowerPosition` 不许把整份状态带塌**（2026-11-18 真机白窗）。
    ///
    /// 2026-11-04 之前这一格是 `Option<bool>`，盘上真写着 `true`。serde 一个字段错就整份
    /// 解析失败 ⇒ 所有读 AppState 的命令一起报 `CORRUPTED`、自动清理停跑、白窗。
    /// 这里同时咬住：布尔按老语义落到档上（`true` = 直接挪），并且**同格的其他项也读得进**。
    #[test]
    fn a_legacy_bool_tower_mode_still_reads() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        let json = r#"{ "appStateSchema": 2,
               "postproc": { "uiMode": "gui", "autoTowerPosition": true } }"#;
        atomic_write(&state_file(d.path()), json.as_bytes()).unwrap();

        let st = load(d.path()).expect("老布尔必须读得动，不能整份 Corrupted");
        let post = st.postproc.expect("postproc 那一格在");
        assert_eq!(post.ui_mode, Some(PostprocUiMode::Gui));
        assert_eq!(
            post.auto_tower_position,
            Some(TowerRelocateMode::Auto),
            "当年那个 true 就是「撞了直接挪」"
        );

        /* 反过来也得认：`false` = 当年关着，不许替用户打开「撞了就问」 */
        let json = r#"{ "appStateSchema": 2, "postproc": { "autoTowerPosition": false } }"#;
        atomic_write(&state_file(d.path()), json.as_bytes()).unwrap();
        let st = load(d.path()).expect("false 同样读得动");
        assert_eq!(
            st.postproc.unwrap().auto_tower_position,
            Some(TowerRelocateMode::Off)
        );

        /* 三档字符串照旧（写回去的那一份就是它） */
        let json = r#"{ "appStateSchema": 2, "postproc": { "autoTowerPosition": "ask" } }"#;
        atomic_write(&state_file(d.path()), json.as_bytes()).unwrap();
        let st = load(d.path()).expect("三档字符串是现役写法");
        assert_eq!(
            st.postproc.unwrap().auto_tower_position,
            Some(TowerRelocateMode::Ask)
        );
    }

    /// **旧三文件那条路也要改前缀**：`run/active-preset.json` 是 1 代之前写下的，
    /// 里面那条路径是**当时的目录名** `presets-mine/…` —— 不改的话
    /// `check_local_prefix` 认不出来，那份"我自己的预设"在界面上永远是隐形的。
    #[test]
    fn the_legacy_three_files_path_also_gets_repointed() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        /* 只造"使用中"那一个旧文件（另外两个缺席 = None，合法） */
        let active_schema = state::ACTIVE_SCHEMA;
        let json = format!(
            "{{ \"activeSchema\": {active_schema}, \"origin\": \"local\", \
             \"fileName\": \"A1_MINE.toml\", \"sha256\": \"abc\", \
             \"path\": \"presets-mine/A1_MINE.toml\" }}"
        );
        atomic_write(
            &d.path().join(super::super::state::ACTIVE_FILE),
            json.as_bytes(),
        )
        .unwrap();

        let state = load(d.path()).unwrap();
        assert_eq!(
            state.active_preset.unwrap().path.as_deref(),
            Some("presets-local/A1_MINE.toml")
        );
        /* 读旧三文件这条路也**不落盘**：老三文件还在原处、没有 app-state.json */
        assert!(d.path().join(super::super::state::ACTIVE_FILE).exists());
        assert!(!state_file(d.path()).exists());
    }

    /// 云端线**不存路径**：那条路上没有东西要改，别把 `None` 变成空串。
    #[test]
    fn repointing_leaves_the_cloud_line_alone() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        let active_schema = state::ACTIVE_SCHEMA;
        let json = format!(
            "{{ \"activeSchema\": {active_schema}, \"origin\": \"cloud\", \
             \"fileName\": \"A1_MINE.toml\", \"sha256\": \"abc\" }}"
        );
        atomic_write(
            &d.path().join(super::super::state::ACTIVE_FILE),
            json.as_bytes(),
        )
        .unwrap();

        assert!(load(d.path())
            .unwrap()
            .active_preset
            .unwrap()
            .path
            .is_none());
    }

    /// 前置换代的**判据本身**：只认那一个旧前缀，别的一字不改（含已经在新时代的路径、
    /// 以及"名字里恰好含 presets-mine 但不在开头"的那种）。
    #[test]
    fn the_legacy_prefix_rewrite_is_exact() {
        assert_eq!(
            repoint_legacy_prefix("presets-mine/A1.toml"),
            "presets-local/A1.toml"
        );
        assert_eq!(
            repoint_legacy_prefix("presets-mine/子目录/A1.toml"),
            "presets-local/子目录/A1.toml",
            "用户自己分的文件夹结构要保住"
        );
        assert_eq!(
            repoint_legacy_prefix("presets-local/A1.toml"),
            "presets-local/A1.toml",
            "已经在新前缀下的不动"
        );
        assert_eq!(
            repoint_legacy_prefix("exports/presets-mine/A1.toml"),
            "exports/presets-mine/A1.toml",
            "只有开头的那个前缀算数"
        );
    }

    /// 代次认不出同样是坏档
    #[test]
    fn future_schema_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(
            &state_file(d.path()),
            format!("{{ \"appStateSchema\": {} }}", APP_STATE_SCHEMA + 1).as_bytes(),
        )
        .unwrap();
        assert_eq!(load(d.path()).unwrap_err().code, ErrorCode::Corrupted);
    }

    /// 各格互不干扰：存草稿 / 丢草稿都不动使用中指针，反之亦然
    #[test]
    fn sections_do_not_interfere() {
        let d = tempfile::tempdir().unwrap();
        set_active_preset(d.path(), &entry("A1-standard.toml", b"a")).unwrap();
        set_draft(
            d.path(),
            &DraftSubject::preset("A1-fast.toml"),
            "x",
            "涂胶 = 2",
        )
        .unwrap();

        assert_eq!(
            active_preset(d.path()).unwrap().unwrap().file_name,
            "A1-standard.toml",
            "存草稿不动使用中指针"
        );
        clear_draft(d.path()).unwrap();
        assert!(
            active_preset(d.path()).unwrap().is_some(),
            "丢草稿也不动使用中指针"
        );
        clear_active_preset(d.path()).unwrap();
        assert!(draft(d.path()).unwrap().is_none(), "撤使用中不动草稿");
    }

    /* ---------- activePreset ---------- */

    #[test]
    fn save_then_load_roundtrips() {
        let d = tempfile::tempdir().unwrap();
        let saved = set_active_preset(d.path(), &entry("A1-standard.toml", b"content")).unwrap();
        let loaded = active_preset(d.path()).unwrap().expect("该读回来");

        assert_eq!(saved.file_name, loaded.file_name);
        assert_eq!(saved.sha256, loaded.sha256);
        assert_eq!(loaded.active_schema, state::ACTIVE_SCHEMA);
    }

    /// 全局唯一的"应用"：写新的自然盖旧的，构造上没有两份并存的可能
    #[test]
    fn applying_another_replaces_the_first() {
        let d = tempfile::tempdir().unwrap();
        set_active_preset(d.path(), &entry("A1-standard.toml", b"a")).unwrap();
        set_active_preset(d.path(), &entry("A1-fast.toml", b"b")).unwrap();
        assert_eq!(
            active_preset(d.path()).unwrap().unwrap().file_name,
            "A1-fast.toml",
            "后应用的赢"
        );
    }

    #[test]
    fn clear_is_idempotent() {
        let d = tempfile::tempdir().unwrap();
        set_active_preset(d.path(), &entry("A1-standard.toml", b"a")).unwrap();
        clear_active_preset(d.path()).unwrap();
        assert!(active_preset(d.path()).unwrap().is_none());
        clear_active_preset(d.path()).unwrap(); // 再撤一次也不报错
    }

    /* ---------- draft ---------- */

    /// 草稿存得下、读得回、丢掉之后就是 None（幂等）
    #[test]
    fn draft_roundtrips_and_clears() {
        let d = tempfile::tempdir().unwrap();
        let subject = DraftSubject::preset("A1-fast.toml");
        let saved = set_draft(d.path(), &subject, "abc", "涂胶 = 1.2").unwrap();
        let loaded = draft(d.path()).unwrap().expect("该读回来");

        assert_eq!(loaded.source_file_name, "A1-fast.toml");
        assert_eq!(loaded.source_sha256, "abc", "打开那一刻的指纹要留着");
        assert_eq!(loaded.text, "涂胶 = 1.2");
        assert_eq!(loaded.updated_unix, saved.updated_unix);

        clear_draft(d.path()).unwrap();
        assert!(draft(d.path()).unwrap().is_none());
        clear_draft(d.path()).unwrap(); // 再丢一次也不报错
    }

    /// 两条线的钥匙不同：用户目录里两份文件同名很正常（他自己分文件夹），
    /// 只比文件名会把 A 的草稿接到 B 上
    #[test]
    fn a_draft_knows_which_line_it_belongs_to() {
        let d = tempfile::tempdir().unwrap();
        set_draft(d.path(), &DraftSubject::preset("A1-fast.toml"), "a", "云端").unwrap();
        let local = DraftSubject::local("A1-fast.toml", "presets-local/本地/A1-fast.toml");
        set_draft(d.path(), &local, "b", "本地").unwrap();

        let loaded = draft(d.path()).unwrap().expect("该读回来");
        assert_eq!(loaded.text, "本地");
        assert_eq!(loaded.subject(), local, "改的是我自己那份");
        assert!(
            !loaded
                .subject()
                .matches(&DraftSubject::preset("A1-fast.toml")),
            "同名不同线 ≠ 同一份：「接着改」不许接错"
        );
    }

    /// 改名跟随：指针与草稿**都只跟"正指着这一份 / 改的是这一份"**，
    /// 别的条目（云端线、指着别人那份的）一概不动；一次写里两格一起跟
    #[test]
    fn repoint_local_follows_only_the_matching_entries() {
        let d = tempfile::tempdir().unwrap();
        set_active_local(d.path(), "presets-local/A1.toml", "sha", None).unwrap();
        set_active_preset(d.path(), &entry("A1-standard.toml", b"a")).unwrap(); // 这一下把指针换成云端了
        set_active_local(d.path(), "presets-local/A1.toml", "sha", None).unwrap(); // 换回本地
        set_draft(
            d.path(),
            &DraftSubject::local("A1.toml", "presets-local/A1.toml"),
            "sha",
            "改到一半",
        )
        .unwrap();

        let (active, draft_followed) = repoint_local(
            d.path(),
            "presets-local/A1.toml",
            "presets-local/A2.toml",
            "A2.toml",
        )
        .unwrap();
        assert!(active && draft_followed, "两格都该跟走");

        let active = active_preset(d.path()).unwrap().unwrap();
        assert_eq!(active.file_name, "A2.toml");
        assert_eq!(active.path.as_deref(), Some("presets-local/A2.toml"));
        assert_eq!(active.sha256, "sha", "文件一个字节没动，指纹原样");
        let draft = draft(d.path()).unwrap().unwrap();
        assert_eq!(draft.source_file_name, "A2.toml");
        assert_eq!(draft.text, "改到一半", "正文原样");
    }

    /* ---------- paramDecisions ---------- */

    fn adopt(sha: &str) -> ParamDecision {
        ParamDecision {
            sha256: sha.to_owned(),
            kind: ParamDecisionKind::Adopt,
        }
    }

    /// 记下 → 读回 → 合并写（同一份的别的项一个不动）；没记过的份是空表
    #[test]
    fn param_decisions_roundtrip_and_merge() {
        let d = tempfile::tempdir().unwrap();
        let rel = "presets-local/A1-fast.toml";
        assert!(
            param_decisions(d.path(), rel).unwrap().is_empty(),
            "没处理过 = 空表"
        );

        record_param_decisions(
            d.path(),
            rel,
            &[("toolhead.offset.x".to_owned(), adopt("aa"))],
        )
        .unwrap();
        record_param_decisions(
            d.path(),
            rel,
            &[(
                "wiping.glue_pass_count".to_owned(),
                ParamDecision {
                    sha256: "aa".to_owned(),
                    kind: ParamDecisionKind::Hold,
                },
            )],
        )
        .unwrap();

        let book = param_decisions(d.path(), rel).unwrap();
        assert_eq!(book.len(), 2, "两次记的都在");
        assert_eq!(book["toolhead.offset.x"], adopt("aa"));
        assert_eq!(book["wiping.glue_pass_count"].kind, ParamDecisionKind::Hold);

        /* 同一项再记一次 = 覆盖，不是多一条 */
        record_param_decisions(
            d.path(),
            rel,
            &[("toolhead.offset.x".to_owned(), adopt("bb"))],
        )
        .unwrap();
        let book = param_decisions(d.path(), rel).unwrap();
        assert_eq!(book.len(), 2);
        assert_eq!(book["toolhead.offset.x"].sha256, "bb");
    }

    /// 决定账**不干扰**别的格：存决定不动使用中指针与草稿
    #[test]
    fn param_decisions_do_not_touch_other_sections() {
        let d = tempfile::tempdir().unwrap();
        set_active_preset(d.path(), &entry("A1-standard.toml", b"a")).unwrap();
        record_param_decisions(
            d.path(),
            "presets-local/A1.toml",
            &[("toolhead.offset.x".to_owned(), adopt("aa"))],
        )
        .unwrap();
        assert_eq!(
            active_preset(d.path()).unwrap().unwrap().file_name,
            "A1-standard.toml"
        );
        assert!(draft(d.path()).unwrap().is_none());
    }

    /// 删掉那一份文件 → 决定账跟着忘（幂等）
    #[test]
    fn forgetting_a_book_is_idempotent() {
        let d = tempfile::tempdir().unwrap();
        let rel = "presets-local/A1.toml";
        record_param_decisions(
            d.path(),
            rel,
            &[("toolhead.offset.x".to_owned(), adopt("aa"))],
        )
        .unwrap();
        forget_param_decisions(d.path(), rel).unwrap();
        assert!(param_decisions(d.path(), rel).unwrap().is_empty());
        forget_param_decisions(d.path(), rel).unwrap(); // 再忘一次也不报错
    }

    /// 改名之后决定账**跟到新路径**：不跟的话云端下一次发布会把处理过的项全翻出来
    #[test]
    fn renaming_moves_the_book_to_the_new_path() {
        let d = tempfile::tempdir().unwrap();
        let old = "presets-local/A1.toml";
        let new = "presets-local/A2.toml";
        record_param_decisions(
            d.path(),
            old,
            &[("toolhead.offset.x".to_owned(), adopt("aa"))],
        )
        .unwrap();

        repoint_local(d.path(), old, new, "A2.toml").unwrap();

        assert!(
            param_decisions(d.path(), old).unwrap().is_empty(),
            "旧路径上不该还留着"
        );
        assert_eq!(
            param_decisions(d.path(), new).unwrap()["toolhead.offset.x"],
            adopt("aa")
        );
    }

    /* ---------- presetSource ---------- */

    #[test]
    fn source_roundtrips_and_clears() {
        let d = tempfile::tempdir().unwrap();
        let source = source::make_source(
            source::SourceMode::Custom,
            Some("https://cdn.example.com/mkp/"),
            source::CustomShape::Unset,
        )
        .unwrap();
        let saved = set_preset_source(d.path(), source).unwrap();
        assert_eq!(preset_source(d.path()).unwrap(), Some(saved));

        clear_preset_source(d.path()).unwrap();
        assert_eq!(preset_source(d.path()).unwrap(), None);
        clear_preset_source(d.path()).unwrap(); // 幂等
    }

    /* ---------- theme ---------- */

    /// 存得下、读得回、覆盖得住；**没选过 = 出厂档**（`[Client] Theme`，出厂「跟随系统」）——
    /// 出口已经解成出厂值，界面不必拿 `null` 自己猜（`ipc::prefs` 那两条命令的口径）
    #[test]
    fn theme_roundtrips_and_starts_at_the_shipped_default() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            theme(d.path()).unwrap(),
            Some(ThemePref::System),
            "没选过就是出厂档（跟随系统）"
        );

        assert_eq!(
            set_theme(d.path(), ThemePref::Dark).unwrap(),
            ThemePref::Dark
        );
        assert_eq!(theme(d.path()).unwrap(), Some(ThemePref::Dark));

        set_theme(d.path(), ThemePref::System).unwrap();
        assert_eq!(theme(d.path()).unwrap(), Some(ThemePref::System));
    }

    /* ---------- autoCleanHistory ---------- */

    /// **没选过 = 开着**（出厂默认 —— 与主题那一格刻意相反：盘空间才是稀缺的那一侧）；
    /// 关掉能记住、能再打开，别的格一个不动
    #[test]
    fn auto_clean_starts_on_and_roundtrips() {
        let d = tempfile::tempdir().unwrap();
        assert!(auto_clean_history(d.path()).unwrap(), "没选过就该是开着");

        assert!(!set_auto_clean_history(d.path(), false).unwrap());
        assert!(!auto_clean_history(d.path()).unwrap());

        assert!(set_auto_clean_history(d.path(), true).unwrap());
        assert!(auto_clean_history(d.path()).unwrap());
        /* 与主题那格互不踩：关掉自动清理不该动主题 */
        assert_eq!(theme(d.path()).unwrap(), Some(ThemePref::System));
    }

    /* ---------- autoCheckUpdate（2026-11-05） ---------- */

    /// **没选过 = 开着**（出厂默认）；关掉能记住、能再打开，且**不踩**自动清理那格
    #[test]
    fn auto_check_update_starts_on_and_roundtrips() {
        let d = tempfile::tempdir().unwrap();
        assert!(auto_check_update(d.path()).unwrap(), "没选过就该是开着");

        assert!(!set_auto_check_update(d.path(), false).unwrap());
        assert!(!auto_check_update(d.path()).unwrap());
        assert!(
            auto_clean_history(d.path()).unwrap(),
            "关自动检查不该顺手把自动清理也关了"
        );

        assert!(set_auto_check_update(d.path(), true).unwrap());
        assert!(auto_check_update(d.path()).unwrap());
    }

    /// 待更新账能写能清（docs/SOFTWARE-UPDATE-SPEC.md S3 / S4 的落盘那一半）：
    /// 关自动检查 / 换渠道时命令层调 `set_pending_update(None)`，清完标题栏胶囊就没了依据。
    #[test]
    fn pending_update_roundtrips_and_can_be_cleared() {
        let d = tempfile::tempdir().unwrap();
        assert!(pending_update(d.path()).unwrap().is_none());

        set_pending_update(d.path(), Some("0.0.12-preview.1")).unwrap();
        assert_eq!(
            pending_update(d.path()).unwrap().as_deref(),
            Some("0.0.12-preview.1")
        );

        set_pending_update(d.path(), None).unwrap();
        assert!(pending_update(d.path()).unwrap().is_none());
    }

    /// **认字符串是契约**：只认三个字面量（盘上 / 界面 / 前端都认它），
    /// 别的给 None —— 调用方据此如实拒绝，不静默回落到浅色
    #[test]
    fn theme_wire_ids_are_the_contract() {
        assert_eq!(ThemePref::parse("dark"), Some(ThemePref::Dark));
        assert_eq!(ThemePref::parse(" light "), Some(ThemePref::Light));
        assert_eq!(ThemePref::parse("system"), Some(ThemePref::System));
        assert_eq!(ThemePref::Dark.wire(), "dark");
        assert!(ThemePref::parse("黑").is_none());
        assert!(ThemePref::parse("").is_none());
    }

    /* ---------- pin / compact / lastWindowBox ---------- */

    /// 三格都是"没写过 = 出厂那一档"：本页置顶、不在窄窗、没有还原点；
    /// 写过之后各自读得回来，**互不踩**（三格同一次原子替换里）
    #[test]
    fn window_prefs_start_at_default_and_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(pin(d.path()).unwrap(), PinPref::Page, "没选过 = 本页置顶");
        assert!(!compact(d.path()).unwrap(), "没选过 = 不在窄窗");
        assert_eq!(
            last_window_box(d.path()).unwrap(),
            None,
            "没记过 = 没有还原点"
        );

        set_pin(d.path(), PinPref::Always).unwrap();
        set_compact(d.path(), true).unwrap();
        let box_ = WindowBox {
            x: 1280.0,
            y: 80.0,
            width: 600.0,
            height: 864.0,
        };
        set_last_window_box(d.path(), box_).unwrap();

        assert_eq!(pin(d.path()).unwrap(), PinPref::Always);
        assert!(compact(d.path()).unwrap());
        assert_eq!(last_window_box(d.path()).unwrap(), Some(box_));
        /* 三格同住一份状态文件，但一个都不许被邻居改写 */
        assert_eq!(theme(d.path()).unwrap(), Some(ThemePref::System));
        assert!(auto_clean_history(d.path()).unwrap());

        set_pin(d.path(), PinPref::Page).unwrap();
        assert_eq!(pin(d.path()).unwrap(), PinPref::Page);
        assert!(compact(d.path()).unwrap(), "改置顶档不该把窄窗态带掉");
    }

    /// **窄窗的置顶还原点**（2026-10-17 作者：「点击窄窗的时候自动置顶…还原的时候置顶也还原成原本的」）：
    /// 记得住、清得掉，且与 `pin` 那一格互不踩
    #[test]
    fn pin_before_compact_remembers_and_clears() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            pin_before_compact(d.path()).unwrap(),
            None,
            "没进过窄窗 = 没有可还原的档"
        );

        set_pin(d.path(), PinPref::Off).unwrap();
        set_pin_before_compact(d.path(), Some(PinPref::Off)).unwrap();
        set_pin(d.path(), PinPref::Always).unwrap();
        assert_eq!(
            pin_before_compact(d.path()).unwrap(),
            Some(PinPref::Off),
            "置顶被顶成 always 之后，原档要还在"
        );
        assert_eq!(pin(d.path()).unwrap(), PinPref::Always);

        set_pin(d.path(), PinPref::Off).unwrap();
        set_pin_before_compact(d.path(), None).unwrap();
        assert_eq!(
            pin_before_compact(d.path()).unwrap(),
            None,
            "还原完就该清掉，免得下一次拿过期的原档"
        );
    }

    /// **认字符串是契约**（与主题那一条同一个口径）：只认三个字面量，别的给 None
    #[test]
    fn pin_wire_ids_are_the_contract() {
        assert_eq!(PinPref::parse("off"), Some(PinPref::Off));
        assert_eq!(PinPref::parse(" page "), Some(PinPref::Page));
        assert_eq!(PinPref::parse("always"), Some(PinPref::Always));
        assert_eq!(PinPref::Page.wire(), "page");
        assert!(PinPref::parse("auto").is_none());
        assert!(PinPref::parse("").is_none());
    }

    /* ---------- 迁移（一次性、惰性） ---------- */

    /// `app-state.json` 不在时，读端按格拼旧文件 —— 三格都能被读到
    #[test]
    fn reads_fall_back_to_legacy_files() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(
            &d.path().join(state::ACTIVE_FILE),
            r#"{ "activeSchema": 1, "origin": "local", "fileName": "本地 A1.toml",
                  "sha256": "abc", "path": "presets-local/本地 A1.toml" }"#
                .as_bytes(),
        )
        .unwrap();
        atomic_write(
            &d.path().join(paths::SOURCE_FILE),
            br#"{ "sourceSchema": 2, "mode": "github" }"#,
        )
        .unwrap();

        let state = load(d.path()).unwrap();
        assert_eq!(
            state.active_preset.unwrap().file_name,
            "本地 A1.toml",
            "使用中指针从旧文件读到"
        );
        assert!(state.draft.is_none(), "没有的格就是 None");
        assert!(state.preset_source.unwrap().mode == source::SourceMode::Github);
        assert!(!state_file(d.path()).exists(), "迁移在读这半边不落盘");
    }

    /// 1 代数据源老档（只有 baseUrl）也救得回 —— 语义正好是自定义源
    #[test]
    fn a_v1_source_legacy_file_still_reads_as_custom() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(
            &d.path().join(paths::SOURCE_FILE),
            br#"{"sourceSchema":1,"baseUrl":"https://example.com/preset-data/production/delivery/"}"#,
        )
        .unwrap();
        let source = preset_source(d.path()).unwrap().expect("老档该读得出来");
        assert_eq!(source.mode, source::SourceMode::Custom);
    }

    /// ★ 迁移的写半边：首次写把旧文件并进来，写成功后**旧文件退役**；
    /// 之后的读只认 app-state.json
    #[test]
    fn first_write_absorbs_legacy_files_and_retires_them() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(
            &d.path().join(state::ACTIVE_FILE),
            br#"{ "activeSchema": 1, "fileName": "A1-standard.toml", "sha256": "old" }"#,
        )
        .unwrap();
        atomic_write(
            &d.path().join(state::DRAFT_FILE),
            r#"{ "draftSchema": 1, "sourceFileName": "A1-fast.toml", "sourceSha256": "s",
                  "text": "旧草稿", "updatedUnix": 1 }"#
                .as_bytes(),
        )
        .unwrap();

        // 首次写：动的是 presetSource 这一格，但 active / draft 也一起并进来
        let source =
            source::make_source(source::SourceMode::Github, None, source::CustomShape::Unset)
                .unwrap();
        set_preset_source(d.path(), source).unwrap();

        assert!(state_file(d.path()).exists());
        assert!(
            !d.path().join(state::ACTIVE_FILE).exists()
                && !d.path().join(state::DRAFT_FILE).exists()
                && !d.path().join(paths::SOURCE_FILE).exists(),
            "旧文件全部退役"
        );

        let state = load(d.path()).unwrap();
        assert_eq!(
            state.active_preset.unwrap().file_name,
            "A1-standard.toml",
            "旧的使用中指针并进来了"
        );
        assert_eq!(
            state.draft.unwrap().text,
            "旧草稿",
            "旧的草稿也并进来了（语义原样搬家）"
        );
        assert!(state.preset_source.is_some());
    }

    /// 写失败什么都不动：不写 app-state.json、不删旧文件
    #[test]
    fn a_failed_write_touches_nothing() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(
            &d.path().join(state::ACTIVE_FILE),
            br#"{ "activeSchema": 1, "fileName": "A1-standard.toml", "sha256": "old" }"#,
        )
        .unwrap();

        // 云端应用在目录**没登记期望值**时要读盘上真字节；文件不在就失败 —— 状态一格不动
        let mut unregistered = entry("A1-fast.toml", b"b");
        unregistered.sha256 = None;
        let e = set_active_preset(d.path(), &unregistered).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert!(!state_file(d.path()).exists(), "失败不落新档");
        assert!(d.path().join(state::ACTIVE_FILE).exists(), "失败也不删旧档");
        assert_eq!(
            active_preset(d.path()).unwrap().unwrap().file_name,
            "A1-standard.toml",
            "状态还是旧的那份"
        );
    }

    /// 旧档坏了要响：迁移不把"坏档不静默"一起迁没
    #[test]
    fn corrupted_legacy_file_is_loud() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("run")).unwrap();
        atomic_write(
            &d.path().join(state::ACTIVE_FILE),
            "{ 不是 JSON }".as_bytes(),
        )
        .unwrap();
        assert_eq!(load(d.path()).unwrap_err().code, ErrorCode::Corrupted);
    }
}
