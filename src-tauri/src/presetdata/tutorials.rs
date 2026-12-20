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
    /// 这页的说明（也是客户端放大图的 alt）
    pub caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_tw: Option<String>,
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

/// 一扇模态框教程。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tutorial {
    /// 客户端按 id 取（`postproc` / `material`）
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
            for v in [&mut p.caption_en, &mut p.caption_ja, &mut p.caption_tw] {
                empty_to_none(v);
            }
        }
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
                put(&mut pt, "caption", &p.caption);
                put_opt(&mut pt, "captionEn", p.caption_en.as_deref());
                put_opt(&mut pt, "captionJa", p.caption_ja.as_deref());
                put_opt(&mut pt, "captionTw", p.caption_tw.as_deref());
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
                caption: "这一页".to_owned(),
                caption_en: None,
                caption_ja: None,
                caption_tw: None,
            }],
        }]
    }

    #[test]
    fn render_roundtrips_through_toml() {
        let text = render_toml(&sample(), DEFAULT_HEADER).expect("序列化");
        assert!(text.starts_with("# 模态框图片教程"));
        let parsed: TutorialsFile = toml_edit::de::from_str(&text).expect("读回");
        assert_eq!(parsed.tutorials, sample());
        assert!(text.contains("[[tutorials.steps]]"));
        assert!(text.contains("[[tutorials.pages]]"));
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
}
