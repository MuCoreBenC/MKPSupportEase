//! 模态框图片教程：`presets/tutorials.toml`。
//!
//! 客户端 `TutorialModal` 的标题、开头一句、编号步骤、结尾补充与有序图片页都来自这里。
//! 文案四语言分别维护（中文打底，`*En` / `*Ja` / `*Tw` 留空回落中文）。
//!
//! 这一层只做读、校验与写回；进 catalog 的投影在 `runtime::catalog` 里抄一份。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write;

use super::Assets;

/// 定义文件（`presets/` 下）
pub const TUTORIALS_FILE: &str = "tutorials.toml";

/// 一页图（序号 = 在 [`Tutorial::pages`] 里的位置 + 1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TutorialPage {
    /// 资产 id（台账里 `type = 'guide'` 的那一条）
    pub asset: String,
    /// 对应第几步（1 起，指向 [`Tutorial::steps`]）；缺省 = 这页没有对应步骤
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    /// 只在这个平台露图：`macos` / `windows`；缺省 = 跟教程级
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// 这页的说明（也是客户端放大图的 alt）
    pub caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_tw: Option<String>,
    /// 行内小缩略图（工艺页放在文字段落里）：`true` 时不进右侧图栏
    #[serde(default, skip_serializing_if = "is_false")]
    pub inline: bool,
}

/// 编号步骤的一条：正文 + 可选小字。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TutorialStep {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_tw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_tw: Option<String>,
}

/// 「要改的项」一行（工艺页参数表；字段键沿用 BBS 工艺预设的键名，方便维护）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TutorialItem {
    /// 字段键，如 `enable_support` / `support_style` / `support_top_z_distance`
    pub key: String,
    /// 渲染类型：`text`（默认，显示 value 文字）/ `check`（自绘复选框，不看 value）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// 工作台显隐开关；缺省 = 显示（`false` 才不显示）
    #[serde(default = "default_true")]
    pub visible: bool,
    /// 参数名（中文打底，四语其余留空回落中文）
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_tw: Option<String>,
    /// 改后的值文字（`check` 类型留空）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_tw: Option<String>,
    /// 这一行下面的小字备注（可选；四语同上）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_tw: Option<String>,
}

fn default_true() -> bool {
    true
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_true(v: &bool) -> bool {
    *v
}

/// 一个「支撑样式」小节（混合树 / 普通支撑）：小标题 + 自己的参数表行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TutorialSection {
    /// 稳定 id（如 `hybrid-tree` / `normal`），客户端/工作台按它认小节
    pub id: String,
    /// 小节名（中文打底，四语其余留空回落中文）
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_tw: Option<String>,
    /// 「要改的项」表格行（顺序即显示顺序）
    #[serde(default)]
    pub items: Vec<TutorialItem>,
}

/// 一个「方案」（下拉选项，如 0.2 喷嘴 / 0.4 喷嘴）：下面同时展开多套样式小节。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TutorialProfile {
    /// 稳定 id（如 `0.2` / `0.4`）
    pub id: String,
    /// 下拉里显示的名字（中文打底，四语其余留空回落中文）
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_tw: Option<String>,
    #[serde(default)]
    pub sections: Vec<TutorialSection>,
}

/// 一扇模态框教程（工艺页也走这条 OTA 链路，用 `profiles` 放下拉方案与参数表）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tutorial {
    /// 客户端按 id 取（`postproc` / `material` / `support-guide`）
    pub id: String,
    /// 工作台里显示的名字（不进客户端弹窗标题）
    pub name: String,
    /// 只在对应平台露图：`macos` / `windows`；缺省 = 所有平台
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_tw: Option<String>,
    pub lead: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_tw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_tw: Option<String>,
    /// 多方案（工艺页下拉）：每个方案下同时展开多套样式小节与参数行；缺省 = 空数组，老条目不受影响
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<TutorialProfile>,
    /// 工作台显隐开关：工艺页顶部「喷嘴方案」下拉这一行是否显示；缺省 = 显示
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub profiles_visible: bool,
    /// 编号步骤（顺序即序号）
    #[serde(default)]
    pub steps: Vec<TutorialStep>,
    /// 有序图片页（顺序即序号）
    #[serde(default)]
    pub pages: Vec<TutorialPage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TutorialsFile {
    #[serde(default)]
    tutorials: Vec<Tutorial>,
}

/// 缺文件 / 没有头部注释时写出去的那段说明。
pub const DEFAULT_HEADER: &str = "\
# 模态框图片教程（唯一权威源）
#
# 文案四语言分别维护：中文打底，其余三册写 `*En` / `*Ja` / `*Tw`（留空回落中文）。
";

/// 文件头部注释：第一个 `[[` 之前的所有内容（含空行）。
pub fn header_of(text: &str) -> String {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("[[") {
            break;
        }
        offset += line.len();
    }
    let head = &text[..offset];
    if head.trim().is_empty() {
        DEFAULT_HEADER.to_owned()
    } else if head.ends_with('\n') {
        head.to_owned()
    } else {
        format!("{head}\n")
    }
}

fn empty_to_none(v: &mut Option<String>) {
    if v.as_deref().is_some_and(|s| s.trim().is_empty()) {
        *v = None;
    }
}

impl Tutorial {
    fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.platform = self
            .platform
            .take()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        for v in [
            &mut self.title_en,
            &mut self.title_ja,
            &mut self.title_tw,
            &mut self.lead_en,
            &mut self.lead_ja,
            &mut self.lead_tw,
            &mut self.note_en,
            &mut self.note_ja,
            &mut self.note_tw,
            &mut self.note,
        ] {
            empty_to_none(v);
        }
        for s in &mut self.steps {
            empty_to_none(&mut s.note);
            for v in [
                &mut s.text_en,
                &mut s.text_ja,
                &mut s.text_tw,
                &mut s.note_en,
                &mut s.note_ja,
                &mut s.note_tw,
            ] {
                empty_to_none(v);
            }
        }
        for p in &mut self.pages {
            p.platform = p
                .platform
                .take()
                .map(|x| x.trim().to_owned())
                .filter(|x| !x.is_empty());
            for v in [&mut p.caption_en, &mut p.caption_ja, &mut p.caption_tw] {
                empty_to_none(v);
            }
        }
        for pr in &mut self.profiles {
            pr.id = pr.id.trim().to_owned();
            pr.label = pr.label.trim().to_owned();
            for v in [&mut pr.label_en, &mut pr.label_ja, &mut pr.label_tw] {
                empty_to_none(v);
            }
            for sc in &mut pr.sections {
                sc.id = sc.id.trim().to_owned();
                sc.label = sc.label.trim().to_owned();
                for v in [&mut sc.label_en, &mut sc.label_ja, &mut sc.label_tw] {
                    empty_to_none(v);
                }
                for it in &mut sc.items {
                    normalize_item(it);
                }
            }
        }
    }
}

fn normalize_item(it: &mut TutorialItem) {
    it.key = it.key.trim().to_owned();
    it.kind = it.kind.trim().to_owned();
    it.label = it.label.trim().to_owned();
    it.value = it.value.trim().to_owned();
    for v in [
        &mut it.label_en,
        &mut it.label_ja,
        &mut it.label_tw,
        &mut it.value_en,
        &mut it.value_ja,
        &mut it.value_tw,
        &mut it.hint,
        &mut it.hint_en,
        &mut it.hint_ja,
        &mut it.hint_tw,
    ] {
        empty_to_none(v);
    }
}

/// 全部教程（按文件顺序）。
#[derive(Debug, Clone)]
pub struct Tutorials {
    items: Vec<Tutorial>,
    file: PathBuf,
    header: String,
}

impl Tutorials {
    pub fn load_from(root: &Path) -> Result<Self, AppError> {
        let file = root.join(TUTORIALS_FILE);
        let text = super::read(&file)?;
        let parsed: TutorialsFile = toml_edit::de::from_str(&text).map_err(|e| {
            AppError::corrupted(format!("{} 不是合法的教程定义", file.display()))
                .with_detail(e.to_string())
        })?;
        let out = Self {
            items: parsed.tutorials,
            header: header_of(&text),
            file,
        };
        out.check_shape()?;
        Ok(out)
    }

    pub fn items(&self) -> &[Tutorial] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&Tutorial> {
        let want = id.trim().to_lowercase();
        self.items.iter().find(|t| t.id.to_lowercase() == want)
    }

    /// 自身形状校验（不查资产引用；那条在 [`Self::check_assets`]）。
    pub fn check_shape(&self) -> Result<(), AppError> {
        check_shape(&self.items)
    }

    pub fn check_assets(&self, assets: &Assets) -> Result<(), AppError> {
        check_assets(&self.items, assets)
    }

    pub fn to_toml(&self) -> Result<String, AppError> {
        render_toml(&self.items, &self.header)
    }

    /// 替换全部条目并落盘（先校验形状，失败一个字节都不写）。
    pub fn replace_all(&mut self, mut items: Vec<Tutorial>) -> Result<(), AppError> {
        for t in &mut items {
            t.normalize();
        }
        check_shape(&items)?;
        let text = render_toml(&items, &self.header)?;
        atomic_write(&self.file, text.as_bytes())
            .map_err(|e| AppError::io(format!("写不进 {}：{}", self.file.display(), e.message)))?;
        self.items = items;
        Ok(())
    }
}

/// 写出去的整份文本：头部注释 + 手写的 `[[tutorials]]` / `[[tutorials.steps]]` /
/// `[[tutorials.pages]]` 表数组（与源文件同一形态，不压成内联数组）。
pub fn render_toml(items: &[Tutorial], header: &str) -> Result<String, AppError> {
    fn put(table: &mut toml_edit::Table, key: &str, value: &str) {
        table[key] = super::literal_str(value);
    }
    fn put_opt(table: &mut toml_edit::Table, key: &str, value: Option<&str>) {
        if let Some(v) = value {
            if !v.is_empty() {
                table[key] = super::literal_str(v);
            }
        }
    }

    let mut normalized = items.to_vec();
    for t in &mut normalized {
        t.normalize();
    }
    let mut arr = toml_edit::ArrayOfTables::new();
    for t in &normalized {
        let mut tbl = toml_edit::Table::new();
        put(&mut tbl, "id", &t.id);
        put(&mut tbl, "name", &t.name);
        put_opt(&mut tbl, "platform", t.platform.as_deref());
        put(&mut tbl, "title", &t.title);
        put_opt(&mut tbl, "titleEn", t.title_en.as_deref());
        put_opt(&mut tbl, "titleJa", t.title_ja.as_deref());
        put_opt(&mut tbl, "titleTw", t.title_tw.as_deref());
        put(&mut tbl, "lead", &t.lead);
        put_opt(&mut tbl, "leadEn", t.lead_en.as_deref());
        put_opt(&mut tbl, "leadJa", t.lead_ja.as_deref());
        put_opt(&mut tbl, "leadTw", t.lead_tw.as_deref());
        put_opt(&mut tbl, "note", t.note.as_deref());
        put_opt(&mut tbl, "noteEn", t.note_en.as_deref());
        put_opt(&mut tbl, "noteJa", t.note_ja.as_deref());
        put_opt(&mut tbl, "noteTw", t.note_tw.as_deref());
        if !t.profiles_visible {
            tbl["profilesVisible"] = toml_edit::value(false);
        }
        let fill_item = |itt: &mut toml_edit::Table, it: &TutorialItem| {
            put(itt, "key", &it.key);
            put_opt(
                itt,
                "kind",
                if it.kind.is_empty() {
                    None
                } else {
                    Some(it.kind.as_str())
                },
            );
            if !it.visible {
                itt["visible"] = toml_edit::value(false);
            }
            put(itt, "label", &it.label);
            put_opt(itt, "labelEn", it.label_en.as_deref());
            put_opt(itt, "labelJa", it.label_ja.as_deref());
            put_opt(itt, "labelTw", it.label_tw.as_deref());
            put_opt(
                itt,
                "value",
                if it.value.is_empty() {
                    None
                } else {
                    Some(it.value.as_str())
                },
            );
            put_opt(itt, "valueEn", it.value_en.as_deref());
            put_opt(itt, "valueJa", it.value_ja.as_deref());
            put_opt(itt, "valueTw", it.value_tw.as_deref());
            put_opt(itt, "hint", it.hint.as_deref());
            put_opt(itt, "hintEn", it.hint_en.as_deref());
            put_opt(itt, "hintJa", it.hint_ja.as_deref());
            put_opt(itt, "hintTw", it.hint_tw.as_deref());
        };
        if !t.profiles.is_empty() {
            let mut profiles = toml_edit::ArrayOfTables::new();
            for pr in &t.profiles {
                let mut prt = toml_edit::Table::new();
                put(&mut prt, "id", &pr.id);
                put(&mut prt, "label", &pr.label);
                put_opt(&mut prt, "labelEn", pr.label_en.as_deref());
                put_opt(&mut prt, "labelJa", pr.label_ja.as_deref());
                put_opt(&mut prt, "labelTw", pr.label_tw.as_deref());
                if !pr.sections.is_empty() {
                    let mut sections = toml_edit::ArrayOfTables::new();
                    for sc in &pr.sections {
                        let mut sct = toml_edit::Table::new();
                        put(&mut sct, "id", &sc.id);
                        put(&mut sct, "label", &sc.label);
                        put_opt(&mut sct, "labelEn", sc.label_en.as_deref());
                        put_opt(&mut sct, "labelJa", sc.label_ja.as_deref());
                        put_opt(&mut sct, "labelTw", sc.label_tw.as_deref());
                        if !sc.items.is_empty() {
                            let mut items = toml_edit::ArrayOfTables::new();
                            for it in &sc.items {
                                let mut itt = toml_edit::Table::new();
                                fill_item(&mut itt, it);
                                items.push(itt);
                            }
                            sct["items"] = toml_edit::Item::ArrayOfTables(items);
                        }
                        sections.push(sct);
                    }
                    prt["sections"] = toml_edit::Item::ArrayOfTables(sections);
                }
                profiles.push(prt);
            }
            tbl["profiles"] = toml_edit::Item::ArrayOfTables(profiles);
        }
        if !t.steps.is_empty() {
            let mut steps = toml_edit::ArrayOfTables::new();
            for s in &t.steps {
                let mut st = toml_edit::Table::new();
                put(&mut st, "text", &s.text);
                put_opt(&mut st, "textEn", s.text_en.as_deref());
                put_opt(&mut st, "textJa", s.text_ja.as_deref());
                put_opt(&mut st, "textTw", s.text_tw.as_deref());
                put_opt(&mut st, "note", s.note.as_deref());
                put_opt(&mut st, "noteEn", s.note_en.as_deref());
                put_opt(&mut st, "noteJa", s.note_ja.as_deref());
                put_opt(&mut st, "noteTw", s.note_tw.as_deref());
                steps.push(st);
            }
            tbl["steps"] = toml_edit::Item::ArrayOfTables(steps);
        }
        if !t.pages.is_empty() {
            let mut pages = toml_edit::ArrayOfTables::new();
            for p in &t.pages {
                let mut pt = toml_edit::Table::new();
                put(&mut pt, "asset", &p.asset);
                if let Some(n) = p.step {
                    pt["step"] = toml_edit::value(n as i64);
                }
                put_opt(&mut pt, "platform", p.platform.as_deref());
                put(&mut pt, "caption", &p.caption);
                put_opt(&mut pt, "captionEn", p.caption_en.as_deref());
                put_opt(&mut pt, "captionJa", p.caption_ja.as_deref());
                put_opt(&mut pt, "captionTw", p.caption_tw.as_deref());
                if p.inline {
                    pt["inline"] = toml_edit::value(true);
                }
                pages.push(pt);
            }
            tbl["pages"] = toml_edit::Item::ArrayOfTables(pages);
        }
        arr.push(tbl);
    }
    let mut doc = toml_edit::DocumentMut::new();
    if !arr.is_empty() {
        doc["tutorials"] = toml_edit::Item::ArrayOfTables(arr);
    }
    let body = doc.to_string();

    let mut out = header.to_owned();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.trim().is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(&body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// 形状校验（加载 / 保存共用）。
pub fn check_shape(items: &[Tutorial]) -> Result<(), AppError> {
    let mut seen: Vec<String> = Vec::new();
    for t in items {
        let id = t.id.trim();
        if id.is_empty() {
            return Err(AppError::corrupted("教程缺少 id".to_owned()));
        }
        let low = id.to_lowercase();
        if seen.contains(&low) {
            return Err(AppError::corrupted(format!("教程 id 重复：{id}")));
        }
        seen.push(low);
        if t.name.trim().is_empty() {
            return Err(AppError::corrupted(format!("教程 {id} 缺少 name")));
        }
        if t.title.trim().is_empty() {
            return Err(AppError::corrupted(format!("教程 {id} 缺少中文标题")));
        }
        if t.lead.trim().is_empty() {
            return Err(AppError::corrupted(format!("教程 {id} 缺少中文开头")));
        }
        if let Some(p) = t.platform.as_deref() {
            if p != "macos" && p != "windows" {
                return Err(AppError::corrupted(format!(
                    "教程 {id} 的 platform 只认 macos / windows，读到 {p}"
                )));
            }
        }
        for (i, s) in t.steps.iter().enumerate() {
            if s.text.trim().is_empty() {
                return Err(AppError::corrupted(format!(
                    "教程 {id} 的第 {} 步缺少中文正文",
                    i + 1
                )));
            }
        }
        for (pi, pr) in t.profiles.iter().enumerate() {
            if pr.id.trim().is_empty() {
                return Err(AppError::corrupted(format!(
                    "教程 {id} 的第 {} 个方案缺少 id",
                    pi + 1
                )));
            }
            if pr.label.trim().is_empty() {
                return Err(AppError::corrupted(format!(
                    "教程 {id} 的第 {} 个方案缺少中文名",
                    pi + 1
                )));
            }
            for (si, sc) in pr.sections.iter().enumerate() {
                if sc.id.trim().is_empty() {
                    return Err(AppError::corrupted(format!(
                        "教程 {id} 的方案 {} 第 {} 个小节缺少 id",
                        pr.id,
                        si + 1
                    )));
                }
                if sc.label.trim().is_empty() {
                    return Err(AppError::corrupted(format!(
                        "教程 {id} 的方案 {} 第 {} 个小节缺少中文名",
                        pr.id,
                        si + 1
                    )));
                }
                for (i, it) in sc.items.iter().enumerate() {
                    if it.key.trim().is_empty() {
                        return Err(AppError::corrupted(format!(
                            "教程 {id} 的方案 {} 小节 {} 第 {} 项缺少 key",
                            pr.id,
                            sc.id,
                            i + 1
                        )));
                    }
                    if it.label.trim().is_empty() {
                        return Err(AppError::corrupted(format!(
                            "教程 {id} 的方案 {} 小节 {} 第 {} 项缺少中文名",
                            pr.id,
                            sc.id,
                            i + 1
                        )));
                    }
                    if !matches!(it.kind.as_str(), "" | "text" | "check") {
                        return Err(AppError::corrupted(format!(
                            "教程 {id} 的方案 {} 小节 {} 第 {} 项 kind 只认 text / check，读到 {}",
                            pr.id,
                            sc.id,
                            i + 1,
                            it.kind
                        )));
                    }
                }
            }
        }
        for (i, p) in t.pages.iter().enumerate() {
            if p.asset.trim().is_empty() {
                return Err(AppError::corrupted(format!(
                    "教程 {id} 的第 {} 页缺少 asset",
                    i + 1
                )));
            }
            if p.caption.trim().is_empty() {
                return Err(AppError::corrupted(format!(
                    "教程 {id} 的第 {} 页缺少中文说明",
                    i + 1
                )));
            }
            if let Some(n) = p.step {
                if n == 0 || n as usize > t.steps.len() {
                    return Err(AppError::corrupted(format!(
                        "教程 {id} 的第 {} 页指向步骤 {n}，但只有 {} 步",
                        i + 1,
                        t.steps.len()
                    )));
                }
            }
            if let Some(pl) = p.platform.as_deref() {
                if pl != "macos" && pl != "windows" {
                    return Err(AppError::corrupted(format!(
                        "教程 {id} 的第 {} 页 platform 只认 macos / windows，读到 {pl}",
                        i + 1
                    )));
                }
            }
        }
    }
    Ok(())
}

/// 资产引用校验：每页的 `asset` 必须是台账里 `type = 'guide'` 的那一条。
pub fn check_assets(items: &[Tutorial], assets: &Assets) -> Result<(), AppError> {
    for t in items {
        for (i, p) in t.pages.iter().enumerate() {
            match assets.get(&p.asset) {
                None => {
                    return Err(AppError::corrupted(format!(
                        "教程 {} 的第 {} 页引用了不存在的资产：{}",
                        t.id,
                        i + 1,
                        p.asset
                    )))
                }
                Some(a) if a.kind != super::AssetKind::Guide => {
                    return Err(AppError::corrupted(format!(
                        "教程 {} 的第 {} 页引用的资产 {} 不是 guide",
                        t.id,
                        i + 1,
                        p.asset
                    )))
                }
                Some(_) => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Tutorial> {
        vec![Tutorial {
            id: "demo".to_owned(),
            name: "演示".to_owned(),
            platform: Some("macos".to_owned()),
            title: "标题".to_owned(),
            title_en: Some("Title".to_owned()),
            title_ja: None,
            title_tw: None,
            lead: "开头".to_owned(),
            lead_en: None,
            lead_ja: None,
            lead_tw: None,
            note: Some("补充".to_owned()),
            note_en: None,
            note_ja: None,
            note_tw: None,
            profiles: vec![TutorialProfile {
                id: "0.2".to_owned(),
                label: "0.2 喷嘴".to_owned(),
                label_en: Some("0.2 nozzle".to_owned()),
                label_ja: None,
                label_tw: None,
                sections: vec![TutorialSection {
                    id: "hybrid-tree".to_owned(),
                    label: "混合树".to_owned(),
                    label_en: None,
                    label_ja: None,
                    label_tw: None,
                    items: vec![TutorialItem {
                        key: "support_style".to_owned(),
                        kind: "text".to_owned(),
                        visible: true,
                        label: "样式".to_owned(),
                        label_en: Some("Style".to_owned()),
                        label_ja: None,
                        label_tw: None,
                        value: "混合树".to_owned(),
                        value_en: None,
                        value_ja: None,
                        value_tw: None,
                        hint: None,
                        hint_en: None,
                        hint_ja: None,
                        hint_tw: None,
                    }],
                }],
            }],
            profiles_visible: true,
            steps: vec![TutorialStep {
                text: "第一步".to_owned(),
                text_en: Some("Step one".to_owned()),
                text_ja: None,
                text_tw: None,
                note: Some("小字".to_owned()),
                note_en: None,
                note_ja: None,
                note_tw: None,
            }],
            pages: vec![TutorialPage {
                asset: "guide-demo".to_owned(),
                step: Some(1),
                platform: None,
                caption: "这一页".to_owned(),
                caption_en: None,
                caption_ja: None,
                caption_tw: None,
                inline: true,
            }],
        }]
    }

    #[test]
    fn render_roundtrips_through_toml() {
        let text = render_toml(&sample(), DEFAULT_HEADER).expect("序列化");
        assert!(text.starts_with("# 模态框图片教程"));
        let parsed: TutorialsFile = toml_edit::de::from_str(&text).expect("读回");
        assert_eq!(parsed.tutorials, sample());
        assert!(text.contains("[[tutorials.profiles]]"));
        assert!(text.contains("profiles.sections"));
        assert!(text.contains("[[tutorials.steps]]"));
        assert!(text.contains("[[tutorials.pages]]"));
        assert!(text.contains("inline = true"));
    }

    #[test]
    fn page_platform_roundtrips_and_validates() {
        let mut items = sample();
        items[0].pages[0].platform = Some("macos".to_owned());
        let text = render_toml(&items, DEFAULT_HEADER).expect("序列化");
        assert!(text.contains("platform = 'macos'"));
        let parsed: TutorialsFile = toml_edit::de::from_str(&text).expect("读回");
        assert_eq!(parsed.tutorials, items);
        items[0].pages[0].platform = Some("linux".to_owned());
        assert!(check_shape(&items).is_err());
    }

    #[test]
    fn profiles_visible_written_only_when_hidden() {
        let text = render_toml(&sample(), DEFAULT_HEADER).expect("序列化");
        assert!(!text.contains("profilesVisible"));
        let mut hidden = sample();
        hidden[0].profiles_visible = false;
        let text = render_toml(&hidden, DEFAULT_HEADER).expect("序列化");
        assert!(text.contains("profilesVisible = false"));
        let parsed: TutorialsFile = toml_edit::de::from_str(&text).expect("读回");
        assert_eq!(parsed.tutorials, hidden);
    }

    #[test]
    fn header_is_kept_on_rewrite() {
        let old = "# 说明\n# 第二行\n\n[[tutorials]]\nid = 'x'\n";
        assert_eq!(header_of(old), "# 说明\n# 第二行\n\n");
        let rendered = render_toml(&sample(), &header_of(old)).expect("序列化");
        assert!(rendered.starts_with("# 说明\n# 第二行\n\n[[tutorials]]"));
    }

    #[test]
    fn shape_rejects_bad_refs_and_duplicates() {
        let mut items = sample();
        items[0].pages[0].step = Some(2);
        assert!(check_shape(&items).is_err());
        let mut items = sample();
        items.push(items[0].clone());
        assert!(check_shape(&items).is_err());
    }

    #[test]
    fn shape_checks_items() {
        let mut items = sample();
        items[0].profiles[0].sections[0].items[0].kind = "slider".to_owned();
        assert!(check_shape(&items).is_err());
        let mut items = sample();
        items[0].profiles[0].sections[0].items[0].label = "  ".to_owned();
        assert!(check_shape(&items).is_err());
        let mut items = sample();
        items[0].profiles[0].sections[0].items[0].key = String::new();
        assert!(check_shape(&items).is_err());
        let mut items = sample();
        items[0].profiles[0].label = " ".to_owned();
        assert!(check_shape(&items).is_err());
        let mut items = sample();
        items[0].profiles[0].sections[0].id = String::new();
        assert!(check_shape(&items).is_err());
    }
}
