//! 「标注台」的**源稿**（2026-10-16，作者要的那一份"像 PS 那样能再编辑、跟着仓库走"）。
//!
//! > 「那个源文件吧，就像 PS 里面的那种源文件呢，可以再次编辑的那一种，你也应该保存到
//! >   我的工作台那里面吧，而且我希望它是**随着这个项目仓库**的，而不是说到我本地的。
//! >   这样，我换了设备也可以继续编辑生成新的图片」
//!
//! # 它住哪儿，为什么
//!
//! `presets/assets/guides/open-with.anno.json` —— **与它描述的那两张图同层**（作者定的）。
//! 好处是换图 / 重裁时它就在旁边：一眼能看出"这份标注属于哪一对图"，也最容易发现
//! "换了图却没重量坐标"（那是 2026-10-16 真栽过的事故，见 `openWithGuide.ts` 头注）。
//!
//! | | |
//! |---|---|
//! | 谁读 | 工作台「标注台」；**客户端不读**（它读的是 `openWithGuide.ts` 里导出的那一段） |
//! | 进不进发布 | **不进**：它不是 `[[assets]]` 条目、不进 `files[]` ⇒ 天然不在交付集合里（判据另有） |
//! | 谁写 | 只有本模块这两条命令（`fsx::atomic::atomic_write`，坏值拒绝） |
//! | 时间 | `updatedAt` 由**后端**盖（`workbench::clock`）——前端不自己造时间 |
//!
//! # 为什么路径由后端算
//!
//! 前端只给**资产 id**，落点从台账那条资产的 `path` 派生（[`Assets::resolve`] 本来就会
//! 挡住越界路径）。前端要是能自己拼路径，"标注写哪儿"就有了第二个真相源 —— 与
//! 「文件名由谁定、路径就从谁那个源取」是同一条纪律。
//!
//! # 一张图一份（2026-12-06 作者：「建了组也可以自己用自己的呀」）
//!
//! 源稿的落点按**这张图自己**算：`guides/open-with-light.rendered.webp` ⇒
//! `guides/open-with-light.anno.json`。浅 / 深、mac / win 各存各的，互不影响。
//! 分组（`[[groups]]`）只管归类与先后，**不参与**标注归属 —— 组里深色那张自己有一份、
//! 浅色那张也有自己的一份；同一套布局想复用，就手工把 JSON 复制过去再微调。
//!
//! 客户端**不读源稿**：它吃的是渲好的成品图（`*.rendered.webp`），所以这条改动
//! 客户端一个字节都不用动。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::fsx::atomic::atomic_write_json;
use crate::ipc::traced;
use crate::workbench::clock;

use super::with_ctx;

/// 标注的格式代次。不认就拒 —— 与 catalog / 其它入库产物同一条规矩：
/// 往前（旧版读新版）与往后（新版读旧版）都不许静默错读。
///
/// 2 = **池子里的一份**（2026-12-06）：`id / name / assetIds` 取代了旧的
/// `source.images`（那份记的是"画在哪几张路径上"，现在是"谁在用它"这个引用表）。
pub const ANNO_SCHEMA: u32 = 2;

/// 标注文件的扩展名（池子里一份一个文件：`annotations/<id>.anno.json`）
const ANNO_EXT: &str = ".anno.json";

/// 标注池的目录（相对资产根）
const POOL_DIR: &str = "annotations";

/// 坐标的百分比范围（留一点点浮点余量：`left + width` 允许到 100.5）
const PCT_MAX: f64 = 100.0;
const PCT_SLOP: f64 = 0.5;
/// 样式值的上限（px）。给个"一眼就知道填错了"的天花板，不是精确判据
const STYLE_MAX: f64 = 400.0;
/// 文字标注的字号范围（屏幕 px；按参考显示比例换算到图上像素）
const TEXT_SIZE_MIN: f64 = 8.0;
const TEXT_SIZE_MAX: f64 = 200.0;
/// 单条文字 / 框标签的长度上限（防止整屏糊成一片）
const LABEL_MAX_CHARS: usize = 120;
const TEXT_MAX_CHARS: usize = 300;

/// 一个框的位置与大小（**百分比**，相对整张图 —— 与客户端 `GuideMark.at` 同形）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoBox {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// 独立文字在图上左上角的位置（百分比，相对整张图）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoPoint {
    pub left: f64,
    pub top: f64,
}

/// 一条标注画出来什么样（全可选；一个都不写 = 站点缺省：圆角 8 / 线宽 2 / 编号 18）。
/// ★ 颜色不在这儿：颜色必须跟主题走（浅深两套 token），写进标注会和主题系统打架。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<f64>,
    /// 框旁标签的字号（屏幕 px）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_size: Option<f64>,
    /// 框旁标签放在框的哪一侧：top / right / bottom / left（缺省 top）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_pos: Option<String>,
}

/// 图上的一块标注
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoMark {
    /// 框角上那颗编号（从 1 起，一份里不许重号）
    pub step: u32,
    pub at: AnnoBox,
    /// 给自己看的名字（只进导出那行注释，不进客户端契约）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// 烧进成品图的框文字（贴在编号右边；空 = 只有编号）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<AnnoStyle>,
}

/// 图上独立的一段文字（不绑框；左上角定位，可换行）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoText {
    pub text: String,
    pub at: AnnoPoint,
    /// 字号（屏幕 px）；缺省 16
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoSize {
    pub w: u32,
    pub h: u32,
}

/// **池子里的一份标注**（2026-12-06 作者：「有一个池子放所有标注」）。
///
/// 标注不隶属某张图：**谁在用**记在 [`AnnoDoc::asset_ids`] 里，指向**资产 id**
/// （路径会改、id 不改）。一张图当前用的就是"`asset_ids` 里有它的那一份"。
///
/// 同一份可以被多张图引用（跨组也行）—— 前提是你自己认它们布局一样（位置 / 大小 /
/// 序号都对得上）。**复用是手选的**，不是程序把"碰巧一样"的两张自动合成一份。
///
/// 改动即新份：被多张引用的这一份一被编辑（哪怕差 1 像素），保存时**另存一份新的**
/// （只挂当前这张图），原来那份照旧给其它图用 —— 见 [`wb_anno_write`]。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnnoDoc {
    pub anno_schema: u32,
    /// 池子里的主键，同时是文件名：`annotations/<id>.anno.json`
    pub id: String,
    /// 给人看的名字；可重命名（改它不动 id、不动文件名）
    pub name: String,
    /// **谁在用**（资产 id；空 = 没人用，可清理）
    pub asset_ids: Vec<String>,
    /// 量这份标注时图的原生尺寸 —— 换图 / 重裁之后对一下就知道"框会飘"
    pub size: AnnoSize,
    pub marks: Vec<AnnoMark>,
    /// 独立文字（旧源稿没有这一格 ⇒ 空数组）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<AnnoText>,
    /// 后端盖的时间（UTC、秒级、带 `Z`）
    pub updated_at: String,
}

/// 池子里的一条（界面列的：名字 / 几个框 / 谁在用 / 是不是没人用）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnoPoolEntry {
    pub id: String,
    pub name: String,
    /// 这份标注量在多大的图上 —— 复用到别的图之前先对一下（不一样框会飘）
    pub size: AnnoSize,
    pub mark_count: usize,
    pub updated_at: String,
    /// 引用它的资产（只列台账里**还在**的）
    pub assets: Vec<AnnoUse>,
    /// 台账里**不在了**的引用条数（删图片之后留下的痕迹）
    pub missing: usize,
    /// **没人用**：没有任何还活着的资产引用它 —— 可以清理
    pub orphan: bool,
}

/// 谁在用：一张引用某份标注的图
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnoUse {
    pub id: String,
    pub display: String,
}

/// 读回来的样子：源稿 + 它在仓库里的落点（界面要显示"这份在哪"）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnoView {
    /// **没有源稿是合法状态**（第一次进标注台、或还没拖过的那张图）⇒ `null`，不报错
    pub doc: Option<AnnoDoc>,
    /// 相对资产根的落点，例如 `guides/open-with.anno.json`
    pub path: String,
    /// **标注台该显示的那张图**（相对资产根）—— **原图**，不是台账那条成品图
    /// （2026-10-16 方案 A：台账 `path` 指成品 `.rendered.webp`，框已烧进像素；
    /// 在它上面再画框就是"框上叠框"）。
    ///
    /// 判据（唯一一处，见 [`source_image_rel_of`]）：原图在**同层 `source/` 子目录**里、
    /// 同名同后缀；找不到就回落台账那条（老数据没挪过 source/ 时仍能标）。
    pub source_image: String,
    /// **客户视角该看的那张**（相对资产根）—— 这份标注烧出来的成品落点
    /// （`guides/source/x.png` ⇒ `guides/x.rendered.webp`，唯一实现
    /// [`super::render::rendered_rel_of`]）。
    ///
    /// 与台账那条 `path` **不是一回事**：台账可能指着原图（同族里切到了原图），
    /// 那一条客户端拿到的就是**没有框**的原图。客户视角要说的是"保存会写出什么"。
    pub rendered_image: String,
}

/// 标注台该显示的那张**原图**（相对资产根）。
///
/// 判据只有一条：台账那条（成品 `.rendered.webp` / 派生 `.frame.webp`）按**干名**
/// 找到同层 `source/` 里的 `.png`；台账那条本来就在 `source/` 里就原位换后缀。
///
/// ★★★ **绝不返回成品图**（2026-10-16 作者：「标注台显示的不是原本的图片」）。
/// 所以这里从不看台账那条的扩展名，只认干名去 `source/` 找 —— 成品路径进来也只会得到原图。
fn source_image_rel_of(asset_rel: &str) -> String {
    let base = std::path::Path::new(asset_rel)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = std::path::Path::new(&base)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    /* 抹派生后缀（`.rendered` / `.frame` / `.compressed`）—— 与台账 `anno_stem_of` 同一个函数 */
    let want = crate::presetdata::assets::base_stem(&stem);

    let p = std::path::Path::new(asset_rel);
    let dir = p.parent().unwrap_or_else(|| std::path::Path::new(""));
    let cand = if dir.file_name().and_then(|s| s.to_str()) == Some(super::render::SOURCE_SUBDIR) {
        /* 台账那条本来就在 source/ 里（老数据）⇒ 同干名换 .png 原位找 */
        dir.join(format!("{want}.png"))
    } else {
        dir.join(super::render::SOURCE_SUBDIR)
            .join(format!("{want}.png"))
    };
    cand.to_string_lossy().replace('\\', "/")
}

/// 池子里那份标注的相对落点：`annotations/<id>.anno.json`
fn pool_rel_of(id: &str) -> String {
    format!("{}/{id}{ANNO_EXT}", super::annotation::POOL_DIR)
}

/// 池子目录的绝对路径（没有资产载荷根就报错，不猜）
fn pool_dir(root: &Path) -> PathBuf {
    root.join(POOL_DIR)
}

/// 池子里某一份的文件（`root/annotations/<id>.anno.json`）
fn pool_file(root: &Path, id: &str) -> PathBuf {
    pool_dir(root).join(format!("{id}{ANNO_EXT}"))
}

/// 把池子里每一份读进来。**读不了就报错**（哪一份坏、坏在哪都要说清）——
/// 静默跳过会让"我刚存的那份哪去了"变成谜案。
fn read_pool(root: &Path) -> Result<Vec<AnnoDoc>, AppError> {
    let dir = pool_dir(root);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        /* 还没建过池子 = 一份都没有（合法） */
        return Ok(Vec::new());
    };
    let mut out: Vec<AnnoDoc> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if !name.ends_with(ANNO_EXT) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|e| {
            AppError::io(format!("读不了标注 {}", path.display())).with_detail(e.to_string())
        })?;
        let doc: AnnoDoc = serde_json::from_slice(&bytes).map_err(|e| {
            AppError::corrupted(format!("标注 {name} 读不出来")).with_detail(e.to_string())
        })?;
        /* 文件名就是 id：对不上说明有人手改过文件名，按文件为准（id 跟着文件名走） */
        let stem = name.trim_end_matches(ANNO_EXT);
        let mut doc = doc;
        if doc.id != stem {
            doc.id = stem.to_owned();
        }
        out.push(doc);
    }
    out.sort_by_key(|a| a.id.to_lowercase());
    Ok(out)
}

/// 这张图当前用的那份标注（池子里**只有一份**能引用它）
fn doc_for_asset<'a>(docs: &'a [AnnoDoc], asset_id: &str) -> Option<&'a AnnoDoc> {
    let want = asset_id.trim().to_lowercase();
    docs.iter()
        .find(|d| d.asset_ids.iter().any(|x| x.trim().to_lowercase() == want))
}

/// 一个能当文件名、且池子里没被占的 id
fn fresh_id(docs: &[AnnoDoc], want: &str) -> String {
    let base: String = want
        .trim()
        .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .trim_matches(['.', '-'])
        .chars()
        .take(60)
        .collect();
    let base = if base.is_empty() {
        "anno".to_owned()
    } else {
        base
    };
    let taken = |id: &str| docs.iter().any(|d| d.id.eq_ignore_ascii_case(id));
    if !taken(&base) {
        return base;
    }
    for n in 2..1000 {
        let cand = format!("{base}-{n}");
        if !taken(&cand) {
            return cand;
        }
    }
    format!("{base}-{}", clock::now_iso8601())
}

/// 落盘一份（原子写；目录不在就建）
fn write_doc(root: &Path, doc: &AnnoDoc) -> Result<(), AppError> {
    let file = pool_file(root, &doc.id);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| {
            AppError::io(format!("建不了目录 {}", dir.display())).with_detail(e.to_string())
        })?;
    }
    atomic_write_json(&file, doc)
}

/// 入库前的完整校验：池子里那一份先要有身份（id / 名字），再查内容。
fn check(doc: &AnnoDoc) -> Result<(), AppError> {
    if doc.id.trim().is_empty() || doc.name.trim().is_empty() {
        return Err(AppError::invalid_argument("标注没写 id 或名字"));
    }
    if doc.id.contains(['/', '\\']) || doc.id.trim() != doc.id {
        return Err(AppError::invalid_argument(format!(
            "标注 id 不能带路径分隔符或首尾空白：{}",
            doc.id
        )));
    }
    check_content(doc)
}

/// 内容校验（格式代次 / 尺寸 / 引用 / 框 / 文字）：不含池子身份 `id` / `name`。
///
/// 预览的临时标注还没入库、也不会写盘（`wb_anno_render`）⇒ 不必先有身份；
/// 保存走 [`check`]，身份由 `wb_anno_write` 分配并一起校验。
fn check_content(doc: &AnnoDoc) -> Result<(), AppError> {
    if doc.anno_schema != ANNO_SCHEMA {
        return Err(
            AppError::invalid_argument(format!("标注格式代次不认：{}", doc.anno_schema))
                .with_detail(format!("这一版只认 {ANNO_SCHEMA}")),
        );
    }
    if doc.size.w == 0 || doc.size.h == 0 {
        return Err(AppError::invalid_argument("标注没记图的尺寸"));
    }
    if doc.asset_ids.iter().any(|p| p.trim().is_empty()) {
        return Err(AppError::invalid_argument("标注里有一条引用没写资产 id"));
    }

    let mut seen: Vec<u32> = Vec::new();
    for (i, m) in doc.marks.iter().enumerate() {
        let n = i + 1;
        let bad = |why: &str| AppError::invalid_argument(format!("第 {n} 个框{why}"));
        if m.step == 0 || m.step > 99 {
            return Err(bad("的编号不在 1..99"));
        }
        if seen.contains(&m.step) {
            return Err(bad("的编号和别的框重了"));
        }
        seen.push(m.step);

        let at = &m.at;
        if !at.left.is_finite()
            || !at.top.is_finite()
            || !at.width.is_finite()
            || !at.height.is_finite()
        {
            return Err(bad("的坐标不是数"));
        }
        if at.width <= 0.0 || at.height <= 0.0 {
            return Err(bad("宽或高不是正数"));
        }
        if at.left < 0.0 || at.top < 0.0 {
            return Err(bad("跑到图外面去了（左 / 上是负的）"));
        }
        if at.left + at.width > PCT_MAX + PCT_SLOP || at.top + at.height > PCT_MAX + PCT_SLOP {
            return Err(bad("跑到图外面去了（超出 100%）"));
        }

        if let Some(style) = &m.style {
            if let Some(pos) = &style.label_pos {
                if !matches!(pos.as_str(), "top" | "right" | "bottom" | "left") {
                    return Err(bad("的标签位置只能是 top / right / bottom / left"));
                }
            }
            for (what, v) in [
                ("圆角", style.radius),
                ("线宽", style.stroke),
                ("编号直径", style.badge),
                ("标签字号", style.label_size),
            ] {
                if let Some(v) = v {
                    if !v.is_finite() || v <= 0.0 || v > STYLE_MAX {
                        return Err(bad(&format!("的{what}不在 0~{STYLE_MAX} 之间")));
                    }
                }
            }
        }

        let label_chars = m.label.chars().count();
        if label_chars > LABEL_MAX_CHARS {
            return Err(bad(&format!(
                "的文字标签太长（{label_chars} 字，最多 {LABEL_MAX_CHARS}）"
            )));
        }
        if m.label.chars().any(|c| c.is_control() && c != '\n') {
            return Err(bad("的文字标签里有控制字符"));
        }
    }

    for (i, t) in doc.texts.iter().enumerate() {
        let n = i + 1;
        let bad = |why: &str| AppError::invalid_argument(format!("第 {n} 条文字{why}"));
        if t.text.trim().is_empty() {
            return Err(bad("是空的"));
        }
        let chars = t.text.chars().count();
        if chars > TEXT_MAX_CHARS {
            return Err(bad(&format!("太长（{chars} 字，最多 {TEXT_MAX_CHARS}）")));
        }
        if t.text.chars().any(|c| c.is_control() && c != '\n') {
            return Err(bad("里有控制字符"));
        }
        if !t.at.left.is_finite() || !t.at.top.is_finite() {
            return Err(bad("的坐标不是数"));
        }
        if t.at.left < 0.0 || t.at.top < 0.0 || t.at.left > PCT_MAX || t.at.top > PCT_MAX {
            return Err(bad("跑到图外面去了（坐标要在 0~100%）"));
        }
        if let Some(size) = t.size {
            if !size.is_finite() || !(TEXT_SIZE_MIN..=TEXT_SIZE_MAX).contains(&size) {
                return Err(bad(&format!(
                    "的字号不在 {TEXT_SIZE_MIN}~{TEXT_SIZE_MAX} 之间"
                )));
            }
        }
    }
    Ok(())
}

/// 读这张图**当前用的那份标注**。**没有不是错误**（返回 `null`）—— 第一次进标注台就是这样。
#[tauri::command(async)]
pub fn wb_anno_read(asset_id: String) -> Result<AnnoView, AppError> {
    traced("wb_anno_read", |_| {
        with_ctx(|ctx| {
            let asset =
                ctx.presets.assets.get(&asset_id).ok_or_else(|| {
                    AppError::not_found(format!("台账里没有这条资产：{asset_id}"))
                })?;
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，读不了标注池"))?
                .to_path_buf();
            let docs = read_pool(&root)?;
            let doc = doc_for_asset(&docs, &asset.id).cloned();
            Ok(AnnoView {
                rendered_image: super::render::rendered_rel_of(&asset.path),
                path: doc.as_ref().map(|d| pool_rel_of(&d.id)).unwrap_or_default(),
                source_image: source_image_rel_of(&asset.path),
                doc,
            })
        })
    })
}

/// 把这份标注**按参考显示比例**烘成成品图字节：`(原图相对路径, 成品相对路径, webp 字节)`。
///
/// **只烧这张图自己**（一张图一份成品图）：输入走 [`source_image_rel_of`]（永远原图，
/// 绝不拿上一版成品当输入），输出落在它台账那条的成品位置上
/// （`guides/x.source.png` ⇒ `guides/x.rendered.webp`，唯一实现 [`super::render::rendered_rel_of`]）。
///
/// `display_scale` = **这份成品图的参考显示比例**（客户端把这张图显示多大，
/// 即 `314 / 图宽`）—— 见 `render::render_webp`。**与标注台当前缩放无关**。
///
/// ★★★ `root` = **资产载荷根，由调用方从已经借到的 `ctx` 里取好传进来** ——
/// 这个函数**自己绝不 `with_ctx`**（那是 `Mutex`，不可重入：调用方已经在 `with_ctx` 里，
/// 这里再借一次就是**自己等自己** ⇒ 永久卡住。2026-10-16 作者实测「一点生成预览它就一直转圈」）。
///
/// 渲不出来那一张**只喊一声、不整次失败**（原图被挪走之类 —— 不该把调用方拖红）。
fn render_one(
    root: &Path,
    doc: &AnnoDoc,
    asset_path: &str,
    display_scale: f64,
) -> Result<Vec<(String, String, Vec<u8>)>, AppError> {
    let original = source_image_rel_of(asset_path);
    let out_rel = super::render::rendered_rel_of(asset_path);
    let src = root.join(&original);
    if !src.is_file() {
        eprintln!("[anno] 原图不在，跳过渲成品图：{}", src.display());
        return Ok(Vec::new());
    }
    let bytes = match std::fs::read(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[anno] 原图读不出来（{}）：{e}", src.display());
            return Ok(Vec::new());
        }
    };
    match super::render::render_webp(&bytes, doc, &original, display_scale) {
        Ok(webp) => Ok(vec![(original, out_rel, webp)]),
        Err(e) => {
            eprintln!("[anno] 渲成品图失败（{original}）：{e}");
            Ok(Vec::new())
        }
    }
}

/// **离线把池子里的标注全量重渲成成品图**（给 `presets render-annotations` 用）：
/// 只读 `presets/` 真源、按每份标注的 `assetIds` 找资产原图与成品落点，写回同层成品 webp。
/// 与工作台「保存」走同一个 [`render_one`]，不会出现第二套渲染口径。
pub fn render_pool_from_disk(presets_root: &Path) -> Result<Vec<String>, AppError> {
    let mut assets = crate::presetdata::Assets::load_from(presets_root)?;
    let root = presets_root.join("assets");
    assets.set_asset_root(&root);
    let docs = read_pool(&root)?;
    let mut changed: Vec<String> = Vec::new();
    for doc in &docs {
        check(doc)?;
        for asset_id in &doc.asset_ids {
            let asset = assets
                .get(asset_id)
                .ok_or_else(|| AppError::not_found(format!("台账里没有这条资产：{asset_id}")))?;
            /* 只重渲「台账 path 本身就是 rendered 落点」的图；`.compressed.webp` 那类
             * 成品是另一道压缩产物，硬写 `.compressed.rendered.webp` 只会多出没人引用的文件 */
            if super::render::rendered_rel_of(&asset.path) != asset.path {
                continue;
            }
            /* 与标注台同一个参考显示比例：314 / 图宽（框线 / 标签 / 文字按屏幕尺寸烧） */
            let scale = if doc.size.w > 0 {
                314.0 / doc.size.w as f64
            } else {
                1.0
            };
            let shots = render_one(&root, doc, &asset.path, scale)?;
            for (_, out_rel, webp) in shots {
                let out = root.join(&out_rel);
                if let Some(dir) = out.parent() {
                    std::fs::create_dir_all(dir)
                        .map_err(|e| AppError::io(format!("建不了目录 {}：{e}", dir.display())))?;
                }
                crate::fsx::atomic::atomic_write(&out, &webp)?;
                changed.push(out_rel);
            }
        }
    }
    changed.sort();
    changed.dedup();
    Ok(changed)
}

/// **生成预览**（2026-10-16 作者：「就是我觉得它生成一个预览的，然后我在客户视角下去看没问题了。
/// 我点保存它就存进去，不然它就只是一个临时的……就等于说渲染一样啊，拍一张照只是不存回
/// 我们的相册这种感觉」）。
///
/// 按**参考显示比例**（`display_scale`，与标注台当前缩放**无关**）把标注烘成成品图，
/// **只回字节、一个盘都不写** —— 前端拿去做 `blob:` URL，在「客户视角」里预览。
/// 这就是"拍照不存相册"。
#[tauri::command(async)]
pub fn wb_anno_render(
    asset_id: String,
    doc: AnnoDoc,
    display_scale: f64,
) -> Result<Vec<RenderedShot>, AppError> {
    traced("wb_anno_render", |_| {
        with_ctx(|ctx| {
            let asset =
                ctx.presets.assets.get(&asset_id).ok_or_else(|| {
                    AppError::not_found(format!("台账里没有这条资产：{asset_id}"))
                })?;
            /* 预览也要过一遍内容校验 —— 免得给一张框飘出画布的"预览照"。
             * 还没保存的新标注没有 id / name（不落盘），预览不靠它们，走内容校验即可 */
            check_content(&doc)?;
            /* ★ `root` 从**已经借到的** `ctx` 里取（`render_one` 自己不再 `with_ctx`，见它的头注） */
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，渲不了成品图"))?
                .to_path_buf();
            let shots = render_one(&root, &doc, &asset.path, display_scale)?;
            Ok(shots
                .into_iter()
                .map(|(original, out_rel, webp)| RenderedShot {
                    original,
                    out: out_rel,
                    /* 前端拿去做 `new Blob([...])` —— 这里给 base64（IPC 只能传 JSON） */
                    bytes_b64: b64(&webp),
                })
                .collect())
        })
    })
}

/// 一张烘好的图：原图是谁、成品该落哪、字节（base64）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedShot {
    /// 输入用哪张原图（相对资产根）
    pub original: String,
    /// 成品该落在哪（相对资产根）—— 预览时前端只当标识，保存时后端照这个写
    pub out: String,
    /// webp 字节（base64）
    pub bytes_b64: String,
}

/// 极简 base64（只给预览回传用；不引依赖）
pub(super) fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// **保存这张图的标注**（入库的那一份）＋ **同趟烘这一张的成品图**。
///
/// # 改动即新份（2026-12-06）
///
/// 要保存的那份这时可能被**好几张图**共用。共用时直接改它 = 悄悄把别人的框也改了，
/// 所以这里按作者的口径办：**另存一份新的**（只挂当前这张），原来那份照旧给其它图用。
/// 没与人共用、或这份本来就只挂自己 ⇒ 原地更新。
///
/// `updatedAt` 由这里盖章（前端不造时间）；坏值拒绝、不写下去。
#[tauri::command(async)]
pub fn wb_anno_write(
    asset_id: String,
    doc: AnnoDoc,
    display_scale: f64,
) -> Result<AnnoView, AppError> {
    traced("wb_anno_write", |_| {
        with_ctx(|ctx| {
            let asset =
                ctx.presets.assets.get(&asset_id).ok_or_else(|| {
                    AppError::not_found(format!("台账里没有这条资产：{asset_id}"))
                })?;
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，存不了标注"))?
                .to_path_buf();
            let docs = read_pool(&root)?;
            let current = doc_for_asset(&docs, &asset.id).cloned();

            let mut doc = doc;
            doc.updated_at = clock::now_iso8601();
            doc.asset_ids = vec![asset.id.clone()];
            match &current {
                Some(cur) => {
                    if cur.asset_ids.len() > 1 {
                        /*
                         * 共用 ⇒ 另存一份。名字默认跟着"原标注名 · 这张图"走，作者能在池子里
                         * 再改名；id 从名字派生（池子里不撞就行）。
                         */
                        let display = super::assets::display_name(&ctx.presets, asset);
                        let name = if doc.name.trim().is_empty() || doc.name.trim() == cur.name {
                            /* 图名已经带着这套的名字（「打开方式引导 · 浅色」）就只用图名 */
                            if display.starts_with(cur.name.as_str()) {
                                display
                            } else {
                                format!("{} · {}", cur.name, display)
                            }
                        } else {
                            doc.name.trim().to_owned()
                        };
                        doc.id = fresh_id(&docs, &name);
                        doc.name = name;

                        /* 原来那份只划掉这张图（别人继续用） */
                        let mut rest = cur.clone();
                        rest.asset_ids
                            .retain(|x| !x.trim().eq_ignore_ascii_case(&asset.id));
                        rest.updated_at = doc.updated_at.clone();
                        check(&rest)?;
                        write_doc(&root, &rest)?;
                    } else {
                        /* 只挂自己 ⇒ 原地更新（id / 名字保持） */
                        doc.id = cur.id.clone();
                        if doc.name.trim().is_empty() {
                            doc.name = cur.name.clone();
                        }
                    }
                }
                None => {
                    /* 第一次给它存 ⇒ 新开一份，名字默认用图名 */
                    if doc.name.trim().is_empty() {
                        doc.name = super::assets::display_name(&ctx.presets, asset);
                    }
                    doc.id = fresh_id(&docs, doc.name.trim());
                }
            }
            check(&doc)?;
            write_doc(&root, &doc)?;

            /* 同趟烘成品图（只这张）：源稿先落、成品后渲；渲不出来只喊一声，不回滚源稿 */
            match render_one(&root, &doc, &asset.path, display_scale) {
                Ok(shots) => {
                    for (_, out_rel, webp) in shots {
                        let out = root.join(&out_rel);
                        if let Some(dir) = out.parent() {
                            if let Err(e) = std::fs::create_dir_all(dir) {
                                eprintln!("[anno] 建不了目录 {}：{e}", dir.display());
                                continue;
                            }
                        }
                        if let Err(e) = crate::fsx::atomic::atomic_write(&out, &webp) {
                            eprintln!("[anno] 成品图写不进去（{out_rel}）：{e}");
                        }
                    }
                }
                Err(e) => eprintln!("[anno] 这一趟没烘成品图：{e}"),
            }

            Ok(AnnoView {
                rendered_image: super::render::rendered_rel_of(&asset.path),
                source_image: source_image_rel_of(&asset.path),
                path: pool_rel_of(&doc.id),
                doc: Some(doc),
            })
        })
    })
}

/// **标注池**：所有标注 + 谁在用（`orphan` = 没人用，可清理）。
///
/// 判据（"没人用"）只有这一处，界面不再自己数：引用表里一个还活着的资产都没有
/// 就是没人用（删掉图片之后留下的那些引用也算 —— `missing` 报个数）。
#[tauri::command(async)]
pub fn wb_anno_pool() -> Result<Vec<AnnoPoolEntry>, AppError> {
    traced("wb_anno_pool", |_| {
        with_ctx(|ctx| {
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，读不了标注池"))?
                .to_path_buf();
            let docs = read_pool(&root)?;
            Ok(docs
                .into_iter()
                .map(|d| {
                    let mut assets = Vec::new();
                    let mut missing = 0usize;
                    for id in &d.asset_ids {
                        match ctx.presets.assets.get(id) {
                            Some(a) => assets.push(AnnoUse {
                                id: a.id.clone(),
                                display: super::assets::display_name(&ctx.presets, a),
                            }),
                            None => missing += 1,
                        }
                    }
                    AnnoPoolEntry {
                        orphan: assets.is_empty(),
                        id: d.id,
                        name: d.name,
                        size: d.size,
                        mark_count: d.marks.len(),
                        updated_at: d.updated_at,
                        assets,
                        missing,
                    }
                })
                .collect())
        })
    })
}

/// **换一份标注**：把这张图从旧那份里划掉、挂到 `anno_id` 那份上，并重烘它的成品图。
#[tauri::command(async)]
pub fn wb_anno_use(
    asset_id: String,
    anno_id: String,
    display_scale: f64,
) -> Result<AnnoView, AppError> {
    traced("wb_anno_use", |_| {
        with_ctx(|ctx| {
            let asset =
                ctx.presets.assets.get(&asset_id).ok_or_else(|| {
                    AppError::not_found(format!("台账里没有这条资产：{asset_id}"))
                })?;
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，换不了标注"))?
                .to_path_buf();
            let docs = read_pool(&root)?;
            let mut target = docs
                .iter()
                .find(|d| d.id.eq_ignore_ascii_case(anno_id.trim()))
                .cloned()
                .ok_or_else(|| AppError::not_found(format!("标注池里没有这一份：{anno_id}")))?;

            /* 旧那份划掉这张图（它可能就此变成"没人用"，留着让人自己清） */
            if let Some(old) = doc_for_asset(&docs, &asset.id).cloned() {
                if !old.id.eq_ignore_ascii_case(&target.id) {
                    let mut rest = old;
                    rest.asset_ids
                        .retain(|x| !x.trim().eq_ignore_ascii_case(&asset.id));
                    write_doc(&root, &rest)?;
                }
            }
            if !target
                .asset_ids
                .iter()
                .any(|x| x.trim().eq_ignore_ascii_case(&asset.id))
            {
                target.asset_ids.push(asset.id.clone());
            }
            check(&target)?;
            write_doc(&root, &target)?;

            /* 换过来之后这张图的成品图要按新标注重烘，否则客户端还看旧的 */
            match render_one(&root, &target, &asset.path, display_scale) {
                Ok(shots) => {
                    for (_, out_rel, webp) in shots {
                        let out = root.join(&out_rel);
                        if let Some(dir) = out.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        if let Err(e) = crate::fsx::atomic::atomic_write(&out, &webp) {
                            eprintln!("[anno] 成品图写不进去（{out_rel}）：{e}");
                        }
                    }
                }
                Err(e) => eprintln!("[anno] 换标注后没烘成品图：{e}"),
            }

            Ok(AnnoView {
                rendered_image: super::render::rendered_rel_of(&asset.path),
                source_image: source_image_rel_of(&asset.path),
                path: pool_rel_of(&target.id),
                doc: Some(target),
            })
        })
    })
}

/// **给一份标注改名**（id 与文件名不动 —— 那是主键，改了引用就断）。
#[tauri::command(async)]
pub fn wb_anno_rename(anno_id: String, name: String) -> Result<(), AppError> {
    traced("wb_anno_rename", |_| {
        with_ctx(|ctx| {
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，改不了标注名"))?
                .to_path_buf();
            let docs = read_pool(&root)?;
            let mut doc = docs
                .iter()
                .find(|d| d.id.eq_ignore_ascii_case(anno_id.trim()))
                .cloned()
                .ok_or_else(|| AppError::not_found(format!("标注池里没有这一份：{anno_id}")))?;
            let name = name.trim();
            if name.is_empty() {
                return Err(AppError::invalid_argument("标注名不能为空"));
            }
            doc.name = name.to_owned();
            check(&doc)?;
            write_doc(&root, &doc)
        })
    })
}

/// **删掉一份没人用的标注**。还有人用就拒绝 —— 那会把某张图变成"没有标注"。
#[tauri::command(async)]
pub fn wb_anno_remove(anno_id: String) -> Result<(), AppError> {
    traced("wb_anno_remove", |_| {
        with_ctx(|ctx| {
            let root = ctx
                .presets
                .assets
                .asset_root()
                .ok_or_else(|| AppError::io("这一侧没有资产载荷根，删不了标注"))?
                .to_path_buf();
            let docs = read_pool(&root)?;
            let doc = docs
                .iter()
                .find(|d| d.id.eq_ignore_ascii_case(anno_id.trim()))
                .cloned()
                .ok_or_else(|| AppError::not_found(format!("标注池里没有这一份：{anno_id}")))?;
            let alive = doc
                .asset_ids
                .iter()
                .filter(|id| ctx.presets.assets.get(id).is_some())
                .count();
            if alive > 0 {
                return Err(AppError::invalid_argument(format!(
                    "这份标注还有 {alive} 张图在用，不能删"
                ))
                .with_detail("先把那些图换成别的标注，或者删掉那些图".to_owned()));
            }
            let file = pool_file(&root, &doc.id);
            std::fs::remove_file(&file).map_err(|e| {
                AppError::io(format!("删不掉 {}", file.display())).with_detail(e.to_string())
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_of(marks: Vec<AnnoMark>) -> AnnoDoc {
        AnnoDoc {
            anno_schema: ANNO_SCHEMA,
            id: "open-with".into(),
            name: "打开方式引导".into(),
            asset_ids: vec!["guide-open-with-light".into()],
            size: AnnoSize { w: 754, h: 904 },
            marks,
            texts: Vec::new(),
            updated_at: "2026-10-16T00:00:00Z".into(),
        }
    }

    fn mark(step: u32, left: f64, top: f64, w: f64, h: f64) -> AnnoMark {
        AnnoMark {
            step,
            at: AnnoBox {
                left,
                top,
                width: w,
                height: h,
            },
            note: String::new(),
            label: String::new(),
            style: None,
        }
    }

    /// 标注台该显示**原图**：台账 path 是成品 `.rendered.webp`，原图在同层 `source/` 下
    #[test]
    fn the_annotate_page_points_at_the_source_image_not_the_rendered_one() {
        assert_eq!(
            source_image_rel_of("guides/open-with-light.rendered.webp"),
            "guides/source/open-with-light.png"
        );
        /* 台账那条本来就在 source/ 里（老数据）⇒ 原位换 .png */
        assert_eq!(
            source_image_rel_of("guides/source/open-with-light.png"),
            "guides/source/open-with-light.png"
        );
        /* 派生后缀一并抹掉：`.compressed` / `.frame` 都是一个干名 */
        assert_eq!(
            source_image_rel_of("guides/bambu-menu.rendered.frame.webp"),
            "guides/source/bambu-menu.png"
        );
    }

    /// **同一份标注被几张图用**：`doc_for_asset` 找得到；别人那份不算
    #[test]
    fn the_pool_finds_the_document_that_names_this_asset() {
        let mut a = doc_of(vec![]);
        a.asset_ids = vec![
            "guide-open-with-light".into(),
            "guide-open-with-dark".into(),
        ];
        let mut b = doc_of(vec![]);
        b.asset_ids = vec!["guide-bambu-menu".into()];
        let docs = vec![a, b];
        assert_eq!(
            doc_for_asset(&docs, "guide-open-with-dark").map(|d| d.id.as_str()),
            Some("open-with")
        );
        assert_eq!(
            doc_for_asset(&docs, "guide-bambu-menu").map(|d| d.id.as_str()),
            Some("open-with"),
            "两份都叫 open-with 时先到先得 —— 池子里 id 唯一由 fresh_id 保着"
        );
    }

    /// **另存一份时 id 不撞**（同一个名字连按两次保存也不会覆盖）
    #[test]
    fn a_forked_document_gets_a_free_id() {
        let mut a = doc_of(vec![]);
        a.id = "打开方式引导".into();
        let docs = vec![a];
        assert_eq!(fresh_id(&docs, "别的名字"), "别的名字");
        assert_eq!(fresh_id(&docs, "打开方式引导"), "打开方式引导-2");
    }

    /// 坏值拒绝：id / 名字 / 尺寸 / 框越界
    #[test]
    fn check_rejects_broken_documents() {
        assert!(check(&doc_of(vec![mark(1, 10.0, 10.0, 5.0, 5.0)])).is_ok());

        let mut no_id = doc_of(vec![]);
        no_id.id = "  ".into();
        assert!(check(&no_id).is_err(), "id 不能空");

        let mut pathy = doc_of(vec![]);
        pathy.id = "../x".into();
        assert!(check(&pathy).is_err(), "id 不许带路径");

        let mut no_name = doc_of(vec![]);
        no_name.name = String::new();
        assert!(check(&no_name).is_err(), "名字不能空");

        let mut no_size = doc_of(vec![]);
        no_size.size = AnnoSize { w: 0, h: 904 };
        assert!(check(&no_size).is_err(), "没记尺寸要拒（换图时全靠它提醒）");

        let mut outside = doc_of(vec![mark(1, 90.0, 10.0, 30.0, 5.0)]);
        outside.marks[0].at.left = 90.0;
        assert!(check(&outside).is_err(), "框跑出画布要拒");

        let mut dup = doc_of(vec![
            mark(1, 10.0, 10.0, 5.0, 5.0),
            mark(1, 20.0, 20.0, 5.0, 5.0),
        ]);
        dup.marks[1].step = 1;
        assert!(check(&dup).is_err(), "编号不许重");

        let mut bad_pos = doc_of(vec![mark(1, 10.0, 10.0, 5.0, 5.0)]);
        bad_pos.marks[0].label = "说明".into();
        bad_pos.marks[0].style = Some(AnnoStyle {
            label_pos: Some("diagonal".into()),
            ..Default::default()
        });
        assert!(check(&bad_pos).is_err(), "标签位置只认四个方向");

        let mut bad_text = doc_of(vec![]);
        bad_text.texts = vec![AnnoText {
            text: "   ".into(),
            at: AnnoPoint {
                left: 10.0,
                top: 10.0,
            },
            size: Some(12.0),
        }];
        assert!(check(&bad_text).is_err(), "空文字要拒");
    }

    /// 未保存的新标注（没有 id / 名字）也能过预览的内容校验；内容坏了照拒；
    /// 入库那道 `check` 仍然要身份字段。
    #[test]
    fn preview_content_check_does_not_need_pool_identity() {
        let mut fresh = doc_of(vec![mark(1, 10.0, 10.0, 5.0, 5.0)]);
        fresh.id = String::new();
        fresh.name = String::new();
        assert!(check(&fresh).is_err(), "入库仍要 id / 名字");
        assert!(
            check_content(&fresh).is_ok(),
            "预览还没入库，不该被身份字段挡住"
        );

        fresh.marks.push(mark(1, 20.0, 20.0, 5.0, 5.0));
        assert!(check_content(&fresh).is_err(), "预览仍要过内容校验");
    }

    /// ★★★ **渲成品图不许自己再借一次 ctx**（2026-10-16 作者实测「一点生成预览就卡住转圈」）。
    ///
    /// `with_ctx` 是 `Mutex`、**不可重入** —— 调用方已经在 `with_ctx` 里，里面再借一次
    /// 就是自己等自己、**永久阻塞**。这条用一个带超时的线程把那个死锁钉死。
    #[test]
    fn render_one_does_not_reenter_the_session_lock() {
        use std::sync::mpsc;
        use std::time::Duration;

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let out = super::with_ctx(|ctx| {
                let root = ctx
                    .presets
                    .assets
                    .asset_root()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| std::path::PathBuf::from("/nonexistent"));
                let d = AnnoDoc {
                    anno_schema: ANNO_SCHEMA,
                    id: "x".into(),
                    name: "X".into(),
                    asset_ids: vec!["guide-open-with-light".into()],
                    size: AnnoSize { w: 10, h: 10 },
                    marks: vec![],
                    texts: Vec::new(),
                    updated_at: "2026-10-16T00:00:00Z".into(),
                };
                let _ = super::render_one(&root, &d, "guides/x.rendered.webp", 1.0);
                Ok(())
            });
            let _ = tx.send(out.is_ok());
        });

        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(ok) => assert!(ok, "render_one 在 ctx 里跑挂了"),
            Err(_) => panic!("render_one 在 `with_ctx` 里重入取锁 ⇒ 永久阻塞（死锁回归）"),
        }
    }

    /// **仓库里那几份真的标注**要能读、能过校验（`presets/assets/annotations/*.anno.json`）。
    ///
    /// 与"真台账读得通"同一条纪律：入库的东西由判据盯着 —— 手改坏了（或字段名改了）
    /// 当场红，而不是等下一次在标注台里打开才发现读不出来。
    #[test]
    fn the_real_pool_parses_and_passes_checks() {
        let presets = crate::workbench::load_presets().expect("真 presets 读得通");
        let root = presets
            .assets
            .asset_root()
            .expect("真仓库有资产载荷根")
            .to_path_buf();
        let docs = read_pool(&root).expect("标注池读得通");
        for d in &docs {
            check(d).unwrap_or_else(|e| panic!("{} 过不了校验：{}", d.id, e.message));
            assert_eq!(d.id, d.id.trim(), "id 不许带首尾空白");
        }
        /* 池子里那份「打开方式引导」应当同时挂着浅 / 深两张（复用） */
        let shared = docs
            .iter()
            .find(|d| d.asset_ids.len() > 1)
            .expect("池子里至少要有一份被多张图共用的标注");
        assert!(
            shared
                .asset_ids
                .iter()
                .any(|x| x.contains("open-with-light"))
                && shared
                    .asset_ids
                    .iter()
                    .any(|x| x.contains("open-with-dark")),
            "共用那份该是浅 / 深一对：{:?}",
            shared.asset_ids
        );
    }
}
