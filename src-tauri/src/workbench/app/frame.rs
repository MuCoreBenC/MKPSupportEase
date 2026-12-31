//! 给一张图加上「macOS 截图那种」观感：内容缩小居中、圆角、四周透明、底下一层柔和投影。
//!
//! # 它产出的是**新图**，不改原图
//!
//! 与 `render.rs`（把标注烧进像素）同一路子：读进来、算出一张新的 `RgbaImage`、编码成
//! 无损 WebP 交回去。落盘、登记变体是命令层的事（`assets.rs` 的 `wb_frame_apply`），
//! 这个文件只管像素。
//!
//! # 画布尺寸**不变**
//!
//! 输出宽高等于输入宽高 —— 客户端那边所有 `max-width`、宽高比、`<img>` 的占位都不用动，
//! 换图前后版式不会跳。做法是把内容按 [`FrameParams`] 缩进中间，四周留给阴影；四角天然
//! 透明，所以不需要抠图，也不存在"底色跟主题不一致"的问题。
//!
//! # 内容**等比**缩放，上下留白分开
//!
//! 2026-12-03 作者：「做不出原生 mac 的效果，比如下面部分的留白更多」。
//! 病根有两个，都是"几何"上的：
//!
//!  1. 早先宽高**各缩各的**（`resize(src, cw, ch)`）—— 左右 2%、上下 6% 的时候，
//!     内容被横向拉宽 4%，截图里的字会胖一圈。mac 的窗口截图不会变形，所以这里改成
//!     **一个比例同时管宽高**（`min` 取更紧的那一边），多出来的空间给留白。
//!  2. 上下留白原先**一样多**，而阴影是往下沉的 —— 视觉上底部就"挤"。现在上、下
//!     分开填（`inset_top` / `inset_bottom`），按两者的**比例**分配画布上的余量，
//!     默认上 4%、下 13%（≈1:3.3），下方那圈阴影才有地方落。
//!
//! # 可以直接吃「已经烧过标注的成品图」
//!
//! 这里是**纯栅格操作**，不认识标注：拿 `.rendered.webp` 进来，框会跟着图一起缩小。
//! 所以"先标注再圆角"就是再跑一次，"先圆角再标注"就是拿圆角图去标注台重渲一次 ——
//! **两条路都不需要动 `AnnoDoc` 的坐标**。谁要是在这里加坐标换算，那是把简单的事做复杂了。
//!
//! # 阴影为什么不引依赖
//!
//! `image` crate 没有模糊。三次盒式模糊在观感上已经等于高斯，代价是三遍可分离卷积
//! （先横后纵）。**每一遍都走滑动窗口（前缀和）**，每像素常数次加法 —— 早先那版是
//! 每像素再扫 `2r+1` 个邻居，`blur = 46` 时一张 1500×2000 的图要算十几秒，作者反馈
//! 「渲染得太慢」就是它。现在同一张图是几十毫秒。
//!
//! 为这点事引一个 C 依赖不值得 —— `render.rs` 的头注里已经为「三平台都能编」定过同样的调子。
//!
//! # 半透明原图（mac 截图四角就是透明的）
//!
//! 缩放前先**预乘 alpha**、缩完再还原。不这么做的话，透明角上那些 RGB=0 的像素会被
//! Lanczos 混进可见区，圆角外沿出现一圈脏灰 —— 放大看非常明显。

use image::{imageops::FilterType, RgbaImage};

#[cfg(test)]
use image::Rgba;

use crate::error::AppError;

/// 进度事件名。前端 `listen` 这一个；载荷见 [`FrameProgress`]。
///
/// 与后处理那条 `postprocess-progress` 同一种形状（阶段 + 阶段内比例），
/// 全局百分比由前端按阶段权重合成 —— 这里给的 `fraction` 已经是 0~1 的全局值，
/// 因为这条链的步数少、顺序固定，没必要再让界面对表。
pub const FRAME_PROGRESS_EVENT: &str = "frame-progress";

/// 预览的最长边。界面上那两块预览最大也就 ~520 CSS px（Retina 2x ≈ 1040），
/// 1400 留了余量，同时把 4000×5000 的原图压到 1400 —— 编码与模糊的像素数少一个数量级。
pub const PREVIEW_MAX_DIM: u32 = 1400;

/// 一条进度。`step` 是稳定串（不是给人看的），`fraction` 是 0~1。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameProgress {
    /// `decode` / `resize` / `mask` / `shadow` / `compose` / `encode`
    pub step: &'static str,
    /// 这一步**完成时**的全局比例（0~1）。前端拿它当百分比，不再自己估。
    pub fraction: f32,
}

/// 这次渲染的**几何**（按原图像素），给界面报"多少 px、比例多少"（2026-12-03）。
///
/// 作者的原话：「你可以给我一个展开折叠的，像素多少，比例多少」。他量的是
/// 左右到底留了几个像素、两张图的宽高比是不是同一个 —— 这些数只有算布局的人知道，
/// 不该让前端拿百分比反推（反推就得复刻一遍取整与 clamp，迟早对不上）。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameLayout {
    /// 画布像素。自由画布下**大于原图**（内容 1:1，画布往外长）
    pub width: u32,
    pub height: u32,
    /// 原图像素（画布不一定等于它）
    pub src_width: u32,
    pub src_height: u32,
    /// 内容区像素（锁定画布时会等比缩过）
    pub content_width: u32,
    pub content_height: u32,
    /// 四边实际留白（像素）—— **不是请求值**：取整与余量都在这里落定
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
    /// 内容相对原图的缩放（自由画布恒为 1）
    pub scale: f64,
    /// **画到内容框上的圆角**（内容坐标，已经乘过缩放）+ 平滑度 ——
    /// 参考线要照着这条真实曲线画，不是照着直角框画
    pub radius: f64,
    pub smooth: f64,
}

/// 从一张**已经带好留白**的图反推出来的四边边距与圆角（调参台的「量留白」）。
///
/// 只量留白与圆角，**不推阴影**：阴影是两层模糊叠出来的，从一张成品图反解
/// "模糊半径 / 偏移 / 浓度"是欠定问题（同一张图有无数组合）—— 作者也说「推阴影麻烦就别做」。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameMeasure {
    /// 原图像素
    pub width: u32,
    pub height: u32,
    /// 内容区离四边的像素
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    /// 四个留白比例（占画布），可直接塞进 [`FrameParams`]
    pub inset_x: f64,
    pub inset_right: f64,
    pub inset_top: f64,
    pub inset_bottom: f64,
    /// 圆角：像素，以及**占内容短边**的比例（跨尺寸套用要用比例）
    pub radius_px: f64,
    pub radius_ratio: f64,
    /// 平滑度（0~1，`n = 2 + 4*smooth`）
    pub smooth: f64,
    /// 四角拟合的半径分歧（像素）；大了说明量不准，界面据此不信这个角
    pub corner_dev: f64,
    /// 反推出来的阴影（两层：接触 + 环境）
    pub shadow: FrameShadow,
    /// 内容按什么认出来的：`alpha`（透明边）/ `color`（同色底）
    pub basis: &'static str,
}

/// 预览的返回：图 + 几何。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FramePreview {
    /// base64 无损 WebP
    pub image: String,
    /// 按**原图**算的几何（预览图可能已经缩到 [`PREVIEW_MAX_DIM`]）
    pub layout: FrameLayout,
}

/// 这一道工序的旋钮。**默认值就是"观感"本身**，觉得偏松偏紧改 [`Default`]。
///
/// 值从界面传进来（`wb_frame_preview` / `wb_frame_apply` 的 `params`），
/// 但落进算法之前一律过 [`FrameParams::sanitized`]：前端给 `inset = 3` 或 `blur = -9`
/// 也不至于把图画成一片空。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameParams {
    /// **左**留白的比例（相对画布宽）。与 [`Self::inset_right`] 各占一格
    pub inset_x: f64,
    /// **右**留白的比例（相对画布宽）。旧预设缺这一格时归一成 `inset_x`（对称）
    pub inset_right: f64,
    /// 上留白的比例（相对画布高）。**小**：阴影往下沉，顶上不需要那么多
    pub inset_top: f64,
    /// 下留白的比例（相对画布高）。**大**：接触阴影与环境光都落在这边
    pub inset_bottom: f64,
    /// 内容圆角（像素）。按内容缩放比例缩过，所以大小图看起来一致
    pub radius: f64,
    /// 圆角的**平滑度**（0~1）：`n = 2 + 4*smooth`。0 = 纯圆弧，0.5 = 苹果那种连续曲率
    pub smooth: f64,
    /// **自由画布**：画布 = 内容 + 四边留白（内容 1:1 不缩放，输出比例不跟原图绑）
    pub free_canvas: bool,
    /// 阴影模糊半径（像素，盒式三遍近似高斯）
    pub blur: i32,
    /// 阴影向下偏移（像素，可以是负的 = 往上）
    pub offset_y: i32,
    /// 阴影浓度（0~1）。纯黑乘这个值当 alpha —— **接触阴影**那一层
    pub alpha: f64,
    /// 环境光：模糊半径（像素）。大而淡的那一层决定"离地多高"
    pub blur_ambient: i32,
    /// 环境光：向下偏移（像素）
    pub offset_ambient_y: i32,
    /// 环境光：浓度（0~1）
    pub alpha_ambient: f64,
}

impl Default for FrameParams {
    fn default() -> Self {
        Self {
            /* 2026-12-31：默认改按作者调好的「桌面 2x」观感（工作台加投影预设里的那一套）：
            - 左右留白 15%、上 19% / 下 36.9%，四边留足空间让模糊阴影有地方淡出；
            - 圆角 48px、平滑 0.28（n ≈ 3.12）；
            - 接触层 12/4/34%、环境层 40/18/20%（两层阴影数值不变）。
            `guide-frame` 不带参数时按这一套出图，与工作台默认一致。 */
            inset_x: 0.15,
            inset_right: 0.15,
            inset_top: 0.19,
            inset_bottom: 0.369,
            radius: 48.0,
            smooth: 0.28,
            /* 默认自由画布：四边各自独立、内容一像素不缩（作者要的就是这个） */
            free_canvas: true,
            blur: 12,
            offset_y: 4,
            alpha: 0.34,
            blur_ambient: 40,
            offset_ambient_y: 18,
            alpha_ambient: 0.2,
        }
    }
}

impl FrameParams {
    /// 夹到能算的范围。**上界不是审美，是安全**：留白超过 45% 内容就没地方了。
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        let finite = |v: f64, fallback: f64| if v.is_finite() { v } else { fallback };
        let mut top = finite(self.inset_top, d.inset_top).clamp(0.0, 0.45);
        let mut bottom = finite(self.inset_bottom, d.inset_bottom).clamp(0.0, 0.45);
        /* 两个加起来不许把内容挤没：多的那一边往回让，比例还在 */
        let sum = top + bottom;
        if sum > 0.9 {
            top *= 0.9 / sum;
            bottom *= 0.9 / sum;
        }
        let (mut left, mut right) = (
            finite(self.inset_x, d.inset_x).clamp(0.0, 0.45),
            finite(self.inset_right, d.inset_right).clamp(0.0, 0.45),
        );
        /* 左右同理：和超过 90% 内容就没了（自由画布下画布会被撑到原图的十倍） */
        let lr = left + right;
        if lr > 0.9 {
            left *= 0.9 / lr;
            right *= 0.9 / lr;
        }
        Self {
            inset_x: left,
            inset_right: right,
            inset_top: top,
            inset_bottom: bottom,
            radius: finite(self.radius, d.radius).clamp(0.0, 512.0),
            smooth: finite(self.smooth, d.smooth).clamp(0.0, 1.0),
            free_canvas: self.free_canvas,
            blur: self.blur.clamp(0, 160),
            offset_y: self.offset_y.clamp(-300, 300),
            alpha: finite(self.alpha, d.alpha).clamp(0.0, 1.0),
            blur_ambient: self.blur_ambient.clamp(0, 200),
            offset_ambient_y: self.offset_ambient_y.clamp(-400, 400),
            alpha_ambient: finite(self.alpha_ambient, d.alpha_ambient).clamp(0.0, 1.0),
        }
    }
}

/// 给一张图加圆角 + 留白 + 投影（用默认那套观感）。**输出宽高与输入相同**。
pub fn frame_image(src: &RgbaImage) -> RgbaImage {
    frame_image_with(src, &FrameParams::default())
}

/// 同上，但旋钮由调用方给（会先过一遍 [`FrameParams::sanitized`]）。
pub fn frame_image_with(src: &RgbaImage, params: &FrameParams) -> RgbaImage {
    frame_image_with_progress(src, params, &mut |_, _| {})
}

/// 同上，外加一条进度回调：`(阶段, 全局比例 0~1)`。
///
/// **进度在阶段"完成时"报**，不是开始时 —— 界面拿到 45% 就该看到阴影已经铺好。
/// 回调跑在渲染线程里，只许做 `emit` 这种不阻塞的事（命令层就是这么用的）。
pub fn frame_image_with_progress(
    src: &RgbaImage,
    params: &FrameParams,
    progress: &mut dyn FnMut(&'static str, f32),
) -> RgbaImage {
    frame_image_measured(src, params, progress).0
}

/// 同上，但把这次的几何一并交回来（界面要显示像素与比例）。
pub fn frame_image_measured(
    src: &RgbaImage,
    params: &FrameParams,
    progress: &mut dyn FnMut(&'static str, f32),
) -> (RgbaImage, FrameLayout) {
    let p = params.clone().sanitized();
    let (w, h) = (src.width(), src.height());
    if w < 4 || h < 4 {
        // 小到没有"内容区"可言，原样捧回去 —— 别为了几像素的图把半径算成负数。
        return (src.clone(), layout(w, h, &p).public(w, h));
    }

    progress("layout", 0.12);
    let at = layout(w, h, &p);
    let (canvas_w, canvas_h) = (at.canvas_w, at.canvas_h);

    /* 内容：**等比**缩放到内容区（一个比例管两个方向），再按圆角蒙版削掉四角。
    CatmullRom 而不是 Lanczos3：这条链只会**缩小**（scale ≤ 1），Lanczos3 在
    0.85 附近就开始振铃（边缘出现一圈浅晕），而且慢一倍。
    自由画布下 scale 恒为 1，这一趟直接省掉（内容就是原图）。 */
    let scaled = if at.cw == w && at.ch == h {
        src.clone()
    } else {
        resize_premultiplied(src, at.cw, at.ch, FilterType::CatmullRom)
    };
    progress("resize", 0.30);

    let radius = p.radius * at.scale;
    let mask = rounded_mask(at.cw, at.ch, radius, p.smooth);
    progress("mask", 0.42);

    /*
     * 阴影分**两层**（macOS 窗口的那种层次）：
     *   ① 环境光：大模糊、更远、更淡 —— 决定"离地多高"
     *   ② 接触阴影：紧贴边缘、清楚一点 —— 决定"边缘立得住"
     * 两层各自三个数都能单独改。
     */
    let soft = shadow_layer(
        &mask,
        &at,
        p.blur_ambient,
        p.offset_ambient_y,
        p.alpha_ambient,
    );
    progress("shadow", 0.60);
    let hard = shadow_layer(&mask, &at, p.blur, p.offset_y, p.alpha);
    progress("shadow", 0.76);

    /* 合成：先环境光、再接触阴影、最后内容 */
    let mut out = RgbaImage::new(canvas_w, canvas_h);
    let raw = out.as_mut();
    let n = (canvas_w * canvas_h) as usize;
    for i in 0..n {
        let a = soft[i] + hard[i] * (1.0 - soft[i]);
        if a > 0.0 {
            raw[i * 4 + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    progress("compose", 0.86);

    let content = scaled.as_raw();
    let (wi, cwi) = (canvas_w as usize, at.cw as usize);
    for y in 0..at.ch as usize {
        let oy = y as i64 + at.top;
        if oy < 0 || oy >= canvas_h as i64 {
            continue;
        }
        for x in 0..cwi {
            let m = mask[y * cwi + x];
            if m == 0 {
                continue;
            }
            let ox = x as i64 + at.left;
            if ox < 0 || ox >= canvas_w as i64 {
                continue;
            }
            let si = (y * cwi + x) * 4;
            let src_a = (content[si + 3] as f32 / 255.0) * (m as f32 / 255.0);
            if src_a <= 0.0 {
                continue;
            }
            let oi = (oy as usize * wi + ox as usize) * 4;
            let dst_a = raw[oi + 3] as f32 / 255.0;
            let out_a = src_a + dst_a * (1.0 - src_a);
            if out_a <= 0.0 {
                continue;
            }
            /* 阴影是纯黑：dst 的 RGB 恒为 0，src-over 里 `dst·(1-a)` 那一项只剩 alpha。
            少两次乘加，600 万像素的图上就是几百毫秒。 */
            for c in 0..3 {
                let v = content[si + c] as f32 * src_a / out_a;
                raw[oi + c] = v.round().clamp(0.0, 255.0) as u8;
            }
            raw[oi + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    progress("compose", 0.92);
    (out, at.public(w, h))
}

/// **预览**用的一版：最长边超过 `max_dim` 就先等比缩下来，像素类旋钮跟着缩。
///
/// 为什么能这么干：预览最终是显示在界面里的一张 `<img>`（CSS 宽高固定），
/// 把它缩到 `max_dim` 再按同一比例缩圆角/模糊/偏移，**屏幕上看不见差别**，
/// 但编码与模糊的像素数少一大截 —— 这是"渲染太慢"里最省的一刀。
///
/// `max_dim = 0` 表示不限（与 [`frame_image_with`] 相同）。
pub fn frame_image_preview(
    src: &RgbaImage,
    params: &FrameParams,
    max_dim: u32,
    progress: &mut dyn FnMut(&'static str, f32),
) -> (RgbaImage, FrameLayout) {
    let (w, h) = (src.width(), src.height());
    /* 几何**按原图**算：界面上报的是"原图里留了几个像素"，不是预览图的 */
    let full = layout(w, h, &params.clone().sanitized()).public(w, h);
    /* 压的是**画布**最长边：自由画布下画布比原图大，按原图压会超出上限 */
    let longest = full.width.max(full.height);
    if max_dim == 0 || longest <= max_dim {
        return (frame_image_with_progress(src, params, progress), full);
    }
    let k = max_dim as f64 / longest as f64;
    let nw = ((w as f64 * k).round() as u32).max(1);
    let nh = ((h as f64 * k).round() as u32).max(1);
    /* 预览是"看观感"，不是成品：Triangle 比 Lanczos3 快一个数量级，
    缩到 88% 这种比例肉眼看不出差别 */
    let small = resize_premultiplied(src, nw, nh, FilterType::Triangle);
    progress("resize", 0.12);
    let px = |v: i32| -> i32 {
        let scaled = (v as f64 * k).round() as i32;
        /* 缩完变 0 的话阴影/圆角会整条消失，至少留 1 —— 观感不能因为预览而变 */
        if v != 0 && scaled == 0 {
            if v > 0 {
                1
            } else {
                -1
            }
        } else {
            scaled
        }
    };
    let scaled_params = FrameParams {
        radius: params.radius * k,
        blur: px(params.blur),
        offset_y: px(params.offset_y),
        blur_ambient: px(params.blur_ambient),
        offset_ambient_y: px(params.offset_ambient_y),
        ..params.clone()
    };
    let framed = frame_image_with_progress(&small, &scaled_params, progress);
    /* 留白比例各边不同，缩放取整后画布最长边可能比上限多 1px；这里再兜一刀 */
    let (fw, fh) = framed.dimensions();
    let longest_out = fw.max(fh);
    let out = if max_dim > 0 && longest_out > max_dim {
        let s = max_dim as f64 / longest_out as f64;
        let cw = ((fw as f64 * s).round() as u32).max(1);
        let ch = ((fh as f64 * s).round() as u32).max(1);
        image::imageops::resize(&framed, cw, ch, FilterType::Triangle)
    } else {
        framed
    };
    (out, full)
}

/// 变体的落点：`guides/bambu-menu.rendered.webp` → `guides/bambu-menu.frame.webp`。
///
/// 已经带 `.frame` 的再加一次就往里塞 `.2`（`x.frame.2.webp`），**绝不覆盖**上一张 ——
/// 族里每一份都要留得住，不然"切回去"就没得切了。
pub fn frame_rel_path(rel: &str) -> String {
    let (dir, file) = match rel.rsplit_once('/') {
        Some((d, f)) => (d, f),
        None => ("", rel),
    };
    /*
     * 成品总是无损 WebP（见 `encode_webp`），后缀一律 `.webp`：
     * 源图可能是 png / jpg（尤其同族里的原图档案），不能把 WebP 字节塞回 `.png`。
     * 原图档案住在 `<干名>/source/` 下 —— 成品放回上一级目录，别写回 source/ 里
     * （那一层是保留源稿，不该再塞派生件）。
     */
    let dir = if dir == "source" {
        ""
    } else {
        dir.strip_suffix("/source").unwrap_or(dir)
    };
    let stem = match file.rsplit_once('.') {
        Some((s, _)) => s,
        None => file,
    };
    let name = if stem.ends_with(".frame") {
        format!("{stem}.2.webp")
    } else {
        format!("{stem}.frame.webp")
    };
    if dir.is_empty() {
        name
    } else {
        format!("{dir}/{name}")
    }
}

/// 编码成无损 WebP（与 `render.rs` 成品图同一档：`image-webp` 只有无损）。
pub fn encode_webp(img: &RgbaImage) -> Result<Vec<u8>, AppError> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    let enc = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
    enc.write_image(
        img.as_raw(),
        img.width(),
        img.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| AppError::io("加投影后的图编不出来").with_detail(e.to_string()))?;
    Ok(out)
}

/// 解 base64（`wb_frame_preview_bytes` 用：前端把本地文件读成 dataURL 再剥掉前缀）。
///
/// 只为这一个用途写：不接受 URL-safe 变体、不纠错，遇到非法字符就报错。
pub fn b64_decode(text: &str) -> Result<Vec<u8>, AppError> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for ch in text.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => {
                return Err(AppError::invalid_argument("图片字节不是合法的 base64"));
            }
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// 内容在画布上的位置与缩放比例（一张图算一次，阴影层与合成共用）。
#[derive(Debug, Clone, Copy)]
struct Layout {
    /// 画布（自由画布下大于原图）
    canvas_w: u32,
    canvas_h: u32,
    /// 内容
    cw: u32,
    ch: u32,
    left: i64,
    top: i64,
    /// 内容相对原图的缩放（圆角跟着它缩；自由画布恒为 1）
    scale: f64,
    /// 真正画到内容框上的圆角（已乘 `scale`）与平滑度
    radius: f64,
    smooth: f64,
}

impl Layout {
    /// 转成给界面看的那一份（像素都是非负的：`left`/`top` 永远在画布内）
    fn public(&self, src_w: u32, src_h: u32) -> FrameLayout {
        let left = self.left.max(0) as u32;
        let top = self.top.max(0) as u32;
        FrameLayout {
            width: self.canvas_w,
            height: self.canvas_h,
            src_width: src_w,
            src_height: src_h,
            content_width: self.cw,
            content_height: self.ch,
            left,
            right: self.canvas_w.saturating_sub(self.cw).saturating_sub(left),
            top,
            bottom: self.canvas_h.saturating_sub(self.ch).saturating_sub(top),
            scale: self.scale,
            radius: self.radius,
            smooth: self.smooth,
        }
    }
}

/// 算内容区与画布。两条路，由 [`FrameParams::free_canvas`] 选。
///
/// # 自由画布（默认）
///
/// 内容**一像素都不缩**，画布由留白反解：`画布 = 内容 / (1 - 左 - 右)`。
///
/// 为什么反解而不是"内容 + 固定像素"：留白在两条路里都定义成**占最终画布**的比例，
/// 于是「量出来 14.9%」在两种模式下说的是同一件事、都能直接套；四边也就各自独立了
/// —— 左边那格填多少就是多少，不再被右边和上下牵制。
///
/// 代价只有一个：输出尺寸/比例不再等于原图（留白是往外长的）。作者认这个代价，
/// 因为他要的是"四边贴合参考图"，而画布锁死时那是做不到的。
///
/// # 锁定画布（`free_canvas = false`）
///
/// 画布 = 原图，内容等比缩进去，**宽度说话**：左右留白定下内容宽度，等比缩放之后
/// 上下余量再按 `inset_top : inset_bottom` 的比值分。这一条里"上下两格"只有比值有意义
/// —— 绝对百分比在等比约束下做不到（那只能靠拉伸，而拉伸会把字变形）。
fn layout(w: u32, h: u32, p: &FrameParams) -> Layout {
    let wf = w as f64;
    let hf = h as f64;

    if p.free_canvas {
        /* 内容 1:1；留白按"占画布"反解成像素，取整误差落在画布的右/下 */
        let span_x = (1.0 - p.inset_x - p.inset_right).clamp(0.05, 1.0);
        let span_y = (1.0 - p.inset_top - p.inset_bottom).clamp(0.05, 1.0);
        let left = (wf * p.inset_x / span_x).round().max(0.0);
        let right = (wf * p.inset_right / span_x).round().max(0.0);
        let top = (hf * p.inset_top / span_y).round().max(0.0);
        let bottom = (hf * p.inset_bottom / span_y).round().max(0.0);
        return Layout {
            canvas_w: w.saturating_add((left + right) as u32),
            canvas_h: h.saturating_add((top + bottom) as u32),
            cw: w,
            ch: h,
            left: left as i64,
            top: top as i64,
            scale: 1.0,
            radius: p.radius,
            smooth: p.smooth,
        };
    }

    let lx = (wf * p.inset_x).round().clamp(0.0, wf);
    let rx = (wf * p.inset_right).round().clamp(0.0, wf - lx);
    let scale = ((wf - lx - rx) / wf).clamp(0.05, 1.0);
    let cw = ((wf * scale).round() as u32).clamp(1, w);
    let ch = ((hf * scale).round() as u32).clamp(1, h);
    let left = (lx as i64).clamp(0, (w - cw) as i64);
    let slack = h as i64 - ch as i64;
    let sum = p.inset_top + p.inset_bottom;
    let top = if sum > 0.0 {
        ((slack as f64 * (p.inset_top / sum)).round() as i64).clamp(0, slack)
    } else {
        slack / 2
    };
    Layout {
        canvas_w: w,
        canvas_h: h,
        cw,
        ch,
        left,
        top,
        scale,
        radius: p.radius * scale,
        smooth: p.smooth,
    }
}

/// 量留白时"是内容"的两条口径：透明边认**不透明**，同色底认**差得够远**。
///
/// 阈值不是拍脑袋：mac 窗口截图那圈阴影 alpha 只有 0.1~0.4，绝不透明；底色上的阴影
/// 与底色的差也远小于 96/255 —— 两种口径都把阴影排除在内容之外，它本来就该落在留白里。
const MEASURE_OPAQUE: u8 = 250;
const MEASURE_CONTRAST: i32 = 96;
/// 边上"同一个色"的容差：同色底要一整圈都落在它里面才敢按底色量。
const MEASURE_NEAR: i32 = 12;

/// 从一张已经带好留白的图反推四边边距（作者：「我给你提供各种尺寸的图，你去推出
/// 原本的他们的上下左右边距是多少」）。
///
/// 背景怎么定：四条边上**透明像素占多数** ⇒ 这张图本来就带透明边，认 `alpha ≥ 250`；
/// 否则拿左上角当底色，认"三通道任一差 ≥ 96"。两条口径都在返回值里报出来（`basis`），
/// 因为同一张图在两种口径下能量出不同的数，界面得说清是按哪条量的。
///
/// 一条线算"有内容"要它自己那行/列里够多的像素是内容（整幅的 1%）—— 一个噪点不算。
pub fn measure_insets(src: &RgbaImage) -> FrameMeasure {
    let (w, h) = (src.width(), src.height());
    /* 量不出来时一律报 0：宁可说"没有留白"，也不瞎报一个数 */
    let zeros = |basis: &'static str| FrameMeasure {
        width: w,
        height: h,
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
        inset_x: 0.0,
        inset_right: 0.0,
        inset_top: 0.0,
        inset_bottom: 0.0,
        radius_px: 0.0,
        radius_ratio: 0.0,
        smooth: 0.5,
        corner_dev: 0.0,
        shadow: FrameShadow::NONE,
        basis,
    };
    if w < 4 || h < 4 {
        return zeros("alpha");
    }
    let raw = src.as_raw();
    /* 取一个像素（4 字节，按值拷 —— 下面的扫描是热循环，借用切片反而别扭） */
    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]
    };

    let bg = at(0, 0);
    let mut clear = 0u32;
    let mut flat = 0u32;
    let mut ring = 0u32;
    let look = |x: u32, y: u32, ring: &mut u32, clear: &mut u32, flat: &mut u32| {
        *ring += 1;
        let p = at(x, y);
        if p[3] < 8 {
            *clear += 1;
        }
        if (0..3).all(|c| (p[c] as i32 - bg[c] as i32).abs() < MEASURE_NEAR) {
            *flat += 1;
        }
    };
    for x in 0..w {
        for y in [0, h - 1] {
            look(x, y, &mut ring, &mut clear, &mut flat);
        }
    }
    for y in 1..h - 1 {
        for x in [0, w - 1] {
            look(x, y, &mut ring, &mut clear, &mut flat);
        }
    }
    let by_alpha = clear * 2 >= ring;
    /*
     * 同色底只在"边上真的是一整圈同一个色"时才敢量：UI 截图（满幅深色、边框五颜六色）
     * 也会被"跟角落差得远"这条认出一堆假内容，量出来就是一串没意义的数。
     */
    if !by_alpha && flat * 100 < ring * 95 {
        return zeros("color");
    }
    let is_content = |x: u32, y: u32| -> bool {
        let p = at(x, y);
        if by_alpha {
            p[3] >= MEASURE_OPAQUE
        } else {
            p[3] >= 128 && (0..3).any(|c| (p[c] as i32 - bg[c] as i32).abs() >= MEASURE_CONTRAST)
        }
    };

    let mut cols = vec![0u32; w as usize];
    let mut rows = vec![0u32; h as usize];
    for y in 0..h {
        for x in 0..w {
            if is_content(x, y) {
                cols[x as usize] += 1;
                rows[y as usize] += 1;
            }
        }
    }
    let need_x = (h / 100).max(1);
    let need_y = (w / 100).max(1);
    let l = (0..w).find(|&x| cols[x as usize] >= need_x);
    let r = (0..w).rev().find(|&x| cols[x as usize] >= need_x);
    let t = (0..h).find(|&y| rows[y as usize] >= need_y);
    let b = (0..h).rev().find(|&y| rows[y as usize] >= need_y);
    /* 一片纯色：认不出内容，四边都记 0（界面会看到一排 0，不至于瞎报一个数） */
    let (left, right, top, bottom) = match (l, r, t, b) {
        (Some(l), Some(r), Some(t), Some(b)) if r >= l && b >= t => (l, w - 1 - r, t, h - 1 - b),
        _ => (0, 0, 0, 0),
    };

    let (wf, hf) = (w as f64, h as f64);
    let (mut il, mut ir) = (left as f64 / wf, right as f64 / wf);
    /* 与 `sanitized` 同一条上界：两个加起来不许把内容挤没，比例保持 */
    if il + ir > 0.9 {
        let s = 0.9 / (il + ir);
        il *= s;
        ir *= s;
    }
    let (mut it, mut ib) = (top as f64 / hf, bottom as f64 / hf);
    if it + ib > 0.9 {
        let s = 0.9 / (it + ib);
        it *= s;
        ib *= s;
    }

    /* 圆角与平滑：拿内容框的四个角各拟合一次，四角一致才敢报 */
    let cw = w - left - right;
    let ch = h - top - bottom;
    let mut fits: Vec<(f64, f64)> = Vec::new();
    if cw >= 16 && ch >= 16 {
        let (x0, x1) = (left as i64, (w - 1 - right) as i64);
        let (y0, y1) = (top as i64, (h - 1 - bottom) as i64);
        for (cx, cy, dx, dy) in [
            (x0, y0, 1, 1),
            (x1, y0, -1, 1),
            (x0, y1, 1, -1),
            (x1, y1, -1, -1),
        ] {
            if let Some(f) = fit_corner(&is_content, cx, cy, dx, dy, cw, ch) {
                fits.push(f);
            }
        }
    }
    let (radius_px, smooth, corner_dev) = if fits.is_empty() {
        (0.0, 0.5, 0.0)
    } else {
        let avg_r = fits.iter().map(|f| f.0).sum::<f64>() / fits.len() as f64;
        let avg_n = fits.iter().map(|f| f.1).sum::<f64>() / fits.len() as f64;
        let dev = fits
            .iter()
            .map(|f| (f.0 - avg_r).abs())
            .fold(0.0_f64, f64::max);
        /* 太小的角就是"没圆角"（1px 以内是羽化的痕迹）；四角分歧大的不敢报 */
        if avg_r < 1.5 || dev > 3.0 {
            (0.0, 0.5, dev)
        } else {
            (avg_r, ((avg_n - 2.0) / 4.0).clamp(0.0, 1.0), dev)
        }
    };
    let short = cw.min(ch) as f64;
    FrameMeasure {
        width: w,
        height: h,
        left,
        top,
        right,
        bottom,
        inset_x: il,
        inset_right: ir,
        inset_top: it,
        inset_bottom: ib,
        radius_px,
        radius_ratio: if short > 0.0 { radius_px / short } else { 0.0 },
        smooth,
        corner_dev,
        shadow: measure_shadow(src, by_alpha, (left, top, right, bottom)),
        basis: if by_alpha { "alpha" } else { "color" },
    }
}

/// 从一张成品图里反推出来的阴影：两层（接触 + 环境），每层模糊 / 偏移 / 浓度。
///
/// 这是"照着一张 **macOS 原生截图** 仿"的原料 —— 作者说：「我是要量 macOS 原生的
/// 截图生成的，我们去仿照它那个做」。
///
/// **只在我们这套两层模型内最像**：macOS 的窗口阴影是系统多层合成，本就不是两层，
/// 所以一定要看 `dev`（残差）—— 大了说明这张图不吃这套模型，别全信。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameShadow {
    pub blur: f64,
    pub offset_y: f64,
    pub alpha: f64,
    pub blur_ambient: f64,
    pub offset_ambient_y: f64,
    pub alpha_ambient: f64,
    /// 拟合残差（阴影不透明度尺度上的 RMSE）；`> 0.05` 就该标"不像"
    pub dev: f64,
}

impl FrameShadow {
    /// 量不到阴影时的答案：两层浓度全 0（界面据此跳过套用）
    const NONE: FrameShadow = FrameShadow {
        blur: 0.0,
        offset_y: 0.0,
        alpha: 0.0,
        blur_ambient: 0.0,
        offset_ambient_y: 0.0,
        alpha_ambient: 0.0,
        dev: 0.0,
    };
}

/// 四条边：上下受 `offset_y` 影响（阴影往下沉），左右不受
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// 一条边的观测：第 `i` 个样本 = 离内容边 `i + 1` 像素处的阴影不透明度
struct ShadowProfile {
    side: Side,
    vals: Vec<f64>,
}

/// 三次盒式模糊对"台阶"的响应表：`at(d)` = 距边 d 像素处仍属于内容的比例。
///
/// 这跟 [`shadow_layer`] 用的是**同一个算子**（蒙版 → 3 次 `box_blur(r)`），
/// 所以拟合出来的参数喂回去就是一条自洽的曲线，不用另找解析近似。
struct StepTable {
    data: Vec<f64>,
    zero: usize,
}

impl StepTable {
    fn new(r: i32) -> StepTable {
        let r = r.clamp(0, 200) as usize;
        let pad = 3 * r + 12;
        let n = pad + 3 * r + 24;
        let mut buf = vec![0.0_f64; n];
        for v in buf.iter_mut().take(pad) {
            *v = 1.0;
        }
        for _ in 0..3 {
            if r > 0 {
                box_blur_f64(&mut buf, r);
            }
        }
        StepTable {
            data: buf,
            zero: pad,
        }
    }

    /// 距边 `d`（正 = 外面，负 = 内容里面）
    fn at(&self, d: f64) -> f64 {
        let x = self.zero as f64 + d;
        if x <= 0.0 {
            return 1.0;
        }
        let last = self.data.len() - 1;
        if x >= last as f64 {
            return 0.0;
        }
        let i = x.floor() as usize;
        let t = x - i as f64;
        self.data[i] * (1.0 - t) + self.data[i + 1] * t
    }
}

/// 一维浮点盒式模糊（半径 r，窗口按实际样本数归一 —— 与 [`box_blur`] 同一条口径）
fn box_blur_f64(buf: &mut [f64], r: usize) {
    let n = buf.len();
    let mut tmp = vec![0.0_f64; n];
    for (i, out) in tmp.iter_mut().enumerate() {
        let lo = i.saturating_sub(r);
        let hi = (i + r + 1).min(n);
        let sum: f64 = buf[lo..hi].iter().sum();
        *out = sum / (hi - lo) as f64;
    }
    buf.copy_from_slice(&tmp);
}

/// 反推阴影：四条边各取一条剖面，用本仓的"两层 + 三次盒式"模型做最小二乘拟合。
///
/// `bbox` 是内容框在整图里的四边像素（`measure_insets` 已经量好）。
/// 留白太小（< 6px）那条边就跳过；四条边都量不到就回 [`FrameShadow::NONE`]。
fn measure_shadow(src: &RgbaImage, by_alpha: bool, bbox: (u32, u32, u32, u32)) -> FrameShadow {
    let (l, t, r, b) = bbox;
    let (w, h) = (src.width(), src.height());
    let mut profiles: Vec<ShadowProfile> = Vec::new();
    for (side, margin) in [
        (Side::Left, l),
        (Side::Right, r),
        (Side::Top, t),
        (Side::Bottom, b),
    ] {
        if margin < 6 {
            continue;
        }
        if let Some(p) = sample_side(src, by_alpha, (l, t, r, b, w, h), side, margin.min(200)) {
            profiles.push(p);
        }
    }
    if profiles.is_empty() {
        return FrameShadow::NONE;
    }
    /* 整片都没有比背景暗一丁点的地方 ⇒ 这张图没阴影 */
    let peak = profiles
        .iter()
        .flat_map(|p| p.vals.iter())
        .fold(0.0_f64, |a, b| a.max(*b));
    if peak < 0.02 {
        return FrameShadow::NONE;
    }
    fit_shadow(&profiles)
}

/// 取一条边的剖面：沿边取 5 条平行线（中间 40% 那段，避开圆角），逐层平均。
fn sample_side(
    src: &RgbaImage,
    by_alpha: bool,
    box_: (u32, u32, u32, u32, u32, u32),
    side: Side,
    max_d: u32,
) -> Option<ShadowProfile> {
    let (l, t, r, b, w, h) = box_;
    let (x0, x1) = (l as i64, (w - 1 - r) as i64);
    let (y0, y1) = (t as i64, (h - 1 - b) as i64);
    let span = if matches!(side, Side::Left | Side::Right) {
        y1 - y0
    } else {
        x1 - x0
    };
    if span < 8 {
        return None;
    }
    /*
     * 从离边第 4 个像素起采：内容自己的边缘有 1.5px 羽化 + 抗锯齿，
     * d = 1~3 读到的其实是**内容的边**，不是阴影。
     * 早先从这里起采，拟合会把"一条 1px 宽、接近全黑"的带子当成接触阴影，
     * 量出 `blur 2 / alpha 1`，渲出来就是一道硬边（作者截图里那条被截断的暗带）。
     */
    const SKIP: usize = 3;
    if max_d as usize <= SKIP {
        return None;
    }
    let n = max_d as usize - SKIP;
    let mut acc = vec![0.0_f64; n];
    let mut used = 0.0_f64;
    for k in 1..=5 {
        let f = 0.3 + 0.1 * k as f64;
        let mut raw: Vec<(f64, f64)> = Vec::with_capacity(n); // (亮度, alpha)
        for i in 0..n {
            let d = i as i64 + 1 + SKIP as i64;
            let (x, y) = match side {
                Side::Left => (x0 - d, y0 + (span as f64 * f) as i64),
                Side::Right => (x1 + d, y0 + (span as f64 * f) as i64),
                Side::Top => (x0 + (span as f64 * f) as i64, y0 - d),
                Side::Bottom => (x0 + (span as f64 * f) as i64, y1 + d),
            };
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                break;
            }
            let p = src.get_pixel(x as u32, y as u32);
            let lum = 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
            raw.push((lum, p[3] as f64 / 255.0));
        }
        if raw.len() < 4 {
            continue;
        }
        /* 同色底：拿这一段最外面 3 个像素当背景，阴影 = 比背景暗多少 */
        let bg = if by_alpha {
            0.0
        } else {
            let tail = &raw[raw.len().saturating_sub(3)..];
            tail.iter().map(|(l, _)| *l).sum::<f64>() / tail.len() as f64
        };
        if !by_alpha && bg < 12.0 {
            /* 背景太暗，分不出阴影 */
            continue;
        }
        for (i, (lum, a)) in raw.iter().enumerate() {
            let v = if by_alpha {
                *a
            } else {
                (1.0 - lum / bg).clamp(0.0, 1.0)
            };
            acc[i] += v;
        }
        used += 1.0;
    }
    if used == 0.0 {
        return None;
    }
    let vals: Vec<f64> = acc.iter().map(|v| v / used).collect();
    Some(ShadowProfile { side, vals })
}

/// 两层模型的预测：`1 - (1-a₁)(1-a₂)`，与 [`frame_image_measured`] 的合成同一式。
fn predict_at(sh: &FrameShadow, side: Side, d: f64, cache: &mut Vec<(i32, StepTable)>) -> f64 {
    let table = |r: f64, cache: &mut Vec<(i32, StepTable)>| -> usize {
        let key = r.round().clamp(0.0, 200.0) as i32;
        if let Some(i) = cache.iter().position(|(k, _)| *k == key) {
            return i;
        }
        cache.push((key, StepTable::new(key)));
        cache.len() - 1
    };
    let i1 = table(sh.blur, cache);
    let i2 = table(sh.blur_ambient, cache);
    /* 阴影整体往下沉：上边等效距离变远、下边变近；左右不受影响 */
    let (e1, e2) = match side {
        Side::Top => (d + sh.offset_y, d + sh.offset_ambient_y),
        Side::Bottom => (d - sh.offset_y, d - sh.offset_ambient_y),
        _ => (d, d),
    };
    let a1 = sh.alpha * cache[i1].1.at(e1);
    let a2 = sh.alpha_ambient * cache[i2].1.at(e2);
    1.0 - (1.0 - a1) * (1.0 - a2)
}

/// 拟合：6 个参数各走一遍坐标下降，步长从粗到细。
fn fit_shadow(profiles: &[ShadowProfile]) -> FrameShadow {
    let mut sh = FrameShadow {
        blur: 12.0,
        offset_y: 4.0,
        alpha: 0.25,
        blur_ambient: 40.0,
        offset_ambient_y: 18.0,
        alpha_ambient: 0.15,
        dev: 0.0,
    };
    /* 初值别拍脑袋：紧贴边那一格的不透明度就是两层加起来的下界 */
    let near = profiles
        .iter()
        .map(|p| p.vals.first().copied().unwrap_or(0.0))
        .fold(0.0_f64, f64::max);
    if near > 0.02 {
        sh.alpha = near * 0.6;
        sh.alpha_ambient = near * 0.4;
    }

    let cost = |s: &FrameShadow, cache: &mut Vec<(i32, StepTable)>| -> f64 {
        let mut sum = 0.0;
        let mut n = 0.0;
        for p in profiles {
            for (i, want) in p.vals.iter().enumerate() {
                let got = predict_at(s, p.side, i as f64 + 1.0, cache);
                let d = got - want;
                sum += d * d;
                n += 1.0;
            }
        }
        if n > 0.0 {
            sum / n
        } else {
            0.0
        }
    };

    let mut cache: Vec<(i32, StepTable)> = Vec::new();
    let mut best = cost(&sh, &mut cache);
    /* 每个参数一组 (取值上限, 步长) */
    for step in [8.0_f64, 4.0, 2.0, 1.0, 0.5] {
        for _ in 0..24 {
            let mut moved = false;
            for i in 0..6 {
                for dir in [1.0_f64, -1.0] {
                    let mut cand = sh;
                    match i {
                        0 => cand.blur = (cand.blur + dir * step * 4.0).clamp(0.0, 160.0),
                        1 => cand.offset_y = (cand.offset_y + dir * step).clamp(-40.0, 160.0),
                        2 => cand.alpha = (cand.alpha + dir * step * 0.02).clamp(0.0, 0.95),
                        3 => {
                            cand.blur_ambient =
                                (cand.blur_ambient + dir * step * 4.0).clamp(0.0, 200.0)
                        }
                        4 => {
                            cand.offset_ambient_y =
                                (cand.offset_ambient_y + dir * step).clamp(-40.0, 200.0)
                        }
                        _ => {
                            cand.alpha_ambient =
                                (cand.alpha_ambient + dir * step * 0.02).clamp(0.0, 0.95)
                        }
                    }
                    let c = cost(&cand, &mut cache);
                    if c + 1e-9 < best {
                        best = c;
                        sh = cand;
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
    }
    sh.dev = best.sqrt();
    /*
     * 两层在数学模型里是**可交换**的（谁叫接触层谁叫环境层不影响像素），
     * 拟合可能收成"小的那个叫环境层"。按模糊半径排一次序，
     * 小的算接触层 —— 面板上那两组的名字才对得上。
     */
    if sh.blur_ambient < sh.blur {
        core::mem::swap(&mut sh.blur, &mut sh.blur_ambient);
        core::mem::swap(&mut sh.offset_y, &mut sh.offset_ambient_y);
        core::mem::swap(&mut sh.alpha, &mut sh.alpha_ambient);
    }
    /* 太小或像得不够，就当没量到（宁可让用户自己调，也不给一个假参数） */
    if sh.alpha + sh.alpha_ambient < 0.02 {
        return FrameShadow::NONE;
    }
    sh
}

/// 从内容框的**一个角**拟合超椭圆，回 `(半径, 指数)`；拟合误差太大回 `None`。
///
/// `(cx, cy)` 是这个角在内容框上的起点，`(dx, dy)` 是往内容里扫的方向
/// （左上角 = `+1, +1`；右上角 = `-1, +1`……）。做法：逐行找第一个"是内容"的像素，
/// 得到轮廓；再用 `x_inset(y) = r - (rⁿ - (r-y)ⁿ)^(1/n)` 去套，网格搜索 `r` 与 `n`。
fn fit_corner(
    is_content: &dyn Fn(u32, u32) -> bool,
    cx: i64,
    cy: i64,
    dx: i64,
    dy: i64,
    cw: u32,
    ch: u32,
) -> Option<(f64, f64)> {
    let span = (cw.min(ch) / 2) as i64;
    if span < 6 {
        return None;
    }
    /* 轮廓：从角上第 0 行开始，每行第一个内容像素离边多远 */
    let mut profile: Vec<f64> = Vec::with_capacity(span as usize);
    for k in 0..span {
        let y = cy + dy * k;
        let mut hit = None;
        for d in 0..span {
            let x = cx + dx * d;
            if is_content(x as u32, y as u32) {
                hit = Some(d as f64);
                break;
            }
        }
        match hit {
            Some(v) => profile.push(v),
            None => break,
        }
    }
    if profile.len() < 6 {
        return None;
    }

    /* 从 3 起：直角在这一档的残差就已经超线了，2px 的"角"本来也是羽化痕迹 */
    let mut best = (f64::INFINITY, 0.0_f64, 4.0_f64);
    for r in 3..=profile.len() as i64 {
        let rf = r as f64;
        let rows = (r as usize).min(profile.len());
        for step in 0..=16 {
            let n = 2.0 + 0.25 * step as f64;
            let mut err = 0.0;
            for (k, want) in profile.iter().take(rows).enumerate() {
                let v = (rf - k as f64).max(0.0);
                let pred = rf - (rf.powf(n) - v.powf(n)).max(0.0).powf(1.0 / n);
                let d = pred - want;
                err += d * d;
            }
            if err < best.0 {
                best = (err, rf, n);
            }
        }
    }
    /* 均方根误差超过 1.5px 说明这个角不是圆角（或者被别的东西占了） */
    let rows = (best.1 as usize).min(profile.len()).max(1);
    let rms = (best.0 / rows as f64).sqrt();
    if rms > 1.5 {
        return None;
    }
    Some((best.1, best.2))
}

/// 圆角矩形的 alpha 蒙版（0 = 全透明，255 = 保留）。
///
/// 只有四个角要算距离，中间整片直接 255 —— 早先那版对全图逐像素开平方，
/// 在 4000×5000 的截图上白白多花几十毫秒。
///
/// # 角为什么是超椭圆，还带一个 `smooth`
///
/// 苹果的连续曲率圆角在 45° 方向**比圆弧更鼓**：圆弧在那里缩进 `r·(1−1/√2)≈0.29r`，
/// 超椭圆 n=4 只有 `≈0.16r`。观感差别是"圆角被削掉一块" vs "整个角顺着鼓过去"。
///
/// 指数由 `smooth` 定：`n = 2 + 4*smooth` —— 0 是纯圆弧（Figma 的普通圆角），
/// 0.5 是苹果那种（n=4，默认值，与这一版之前写死的完全一致），1 更鼓（n=6）。
/// n=4 走平方开方那条快路，其余才进 `powf`。
///
/// 羽化给到 **1.5px**：1px 在 Retina 上是一整条硬边，1.5px 的线性过渡在缩小后的图上
/// 眼睛分辨不出来，但台阶没了。
fn rounded_mask(w: u32, h: u32, radius: f64, smooth: f64) -> Vec<u8> {
    let r = radius.min(w as f64 / 2.0).min(h as f64 / 2.0).max(0.0);
    let mut mask = vec![255u8; (w * h) as usize];
    if r < 0.5 {
        return mask;
    }
    let band = (r.ceil() as u32 + 1).min(w).min(h);
    let n = 2.0 + 4.0 * smooth.clamp(0.0, 1.0);
    let mut paint = |cx: f64, cy: f64, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
        for y in ys {
            for x in xs.clone() {
                let px = x as f64 + 0.5;
                let py = y as f64 + 0.5;
                let u = (px - cx).abs() / r;
                let v = (py - cy).abs() / r;
                let d = if (n - 4.0).abs() < 1e-9 {
                    let (u2, v2) = (u * u, v * v);
                    (u2 * u2 + v2 * v2).sqrt().sqrt()
                } else {
                    (u.powf(n) + v.powf(n)).powf(1.0 / n)
                };
                /* 到边界的近似像素距离；外侧为负，clamp 时自然归零 */
                let dist = (1.0 - d) * r;
                let cov = ((dist + 0.75) / 1.5).clamp(0.0, 1.0);
                mask[(y * w + x) as usize] = (cov * 255.0).round() as u8;
            }
        }
    };
    let rr = r.round();
    let left = 0..band;
    let right = (w - band)..w;
    paint(rr, rr, left.clone(), 0..band);
    paint(w as f64 - rr, rr, right.clone(), 0..band);
    paint(rr, h as f64 - rr, left, (h - band)..h);
    paint(w as f64 - rr, h as f64 - rr, right, (h - band)..h);
    mask
}

/// 把内容蒙版铺到整张画布上（下移 `offset_y`）、模糊、乘浓度。
///
/// 返回**0~1 的 alpha**（不量化成 u8）：浓度是乘在模糊后的值上的，
/// 先存成 8bit 再乘 0.16 会掉到只剩个位数，边缘出现明显色阶。
fn shadow_layer(mask: &[u8], at: &Layout, blur: i32, offset_y: i32, alpha: f64) -> Vec<f32> {
    let (w, h) = (at.canvas_w, at.canvas_h);
    let mut buf = vec![0u8; (w * h) as usize];
    for y in 0..at.ch {
        for x in 0..at.cw {
            let m = mask[(y * at.cw + x) as usize];
            if m == 0 {
                continue;
            }
            let ox = x as i64 + at.left;
            let oy = y as i64 + at.top + offset_y as i64;
            if ox < 0 || oy < 0 || ox >= w as i64 || oy >= h as i64 {
                continue;
            }
            buf[(oy as u32 * w + ox as u32) as usize] = m;
        }
    }
    for _ in 0..3 {
        box_blur(&mut buf, w, h, blur);
    }
    buf.into_iter()
        .map(|v| (v as f64 / 255.0 * alpha) as f32)
        .collect()
}

/// 可分离盒式模糊（横一遍、纵一遍），每遍走**滑动窗口**。
///
/// 边界按实际样本数取平均（与"窗口内不存在的像素不算"同一条），所以边缘不会发暗。
/// 每像素摊到常数次加法：早先那版是 `2r+1` 次，`r = 46` 时慢 90 倍。
fn box_blur(buf: &mut [u8], w: u32, h: u32, r: i32) {
    if r <= 0 {
        return;
    }
    let (wi, hi) = (w as usize, h as usize);
    let r = r as usize;
    let mut tmp = vec![0u8; buf.len()];

    /* 横：每行一次前缀和，窗口和 = 两个前缀相减 */
    let mut prefix = vec![0u32; wi + 1];
    for y in 0..hi {
        let row = y * wi;
        prefix[0] = 0;
        for x in 0..wi {
            prefix[x + 1] = prefix[x] + buf[row + x] as u32;
        }
        for x in 0..wi {
            let lo = x.saturating_sub(r);
            let hi_x = (x + r + 1).min(wi);
            tmp[row + x] = ((prefix[hi_x] - prefix[lo]) / (hi_x - lo) as u32) as u8;
        }
    }

    /* 纵：逐列前缀和（跨行访问，但每列只走两遍，总量仍是 O(w·h)） */
    let mut prefix = vec![0u32; hi + 1];
    for x in 0..wi {
        prefix[0] = 0;
        for y in 0..hi {
            prefix[y + 1] = prefix[y] + tmp[y * wi + x] as u32;
        }
        for y in 0..hi {
            let lo = y.saturating_sub(r);
            let hi_y = (y + r + 1).min(hi);
            buf[y * wi + x] = ((prefix[hi_y] - prefix[lo]) / (hi_y - lo) as u32) as u8;
        }
    }
}

/// 等比缩放；原图带半透明时先预乘 alpha 再缩、缩完还原。
///
/// 不预乘的话，mac 截图四角 `RGB = 0` 的透明像素会被 Lanczos 混进可见区 ——
/// 圆角外沿挂一圈灰边，放大看就是"贴上去的"。
fn resize_premultiplied(src: &RgbaImage, nw: u32, nh: u32, filter: FilterType) -> RgbaImage {
    let has_alpha = src.pixels().any(|p| p[3] != 255);
    if !has_alpha {
        return image::imageops::resize(src, nw, nh, filter);
    }
    let mut pre = src.clone();
    for p in pre.pixels_mut() {
        let a = p[3] as u16;
        for c in 0..3 {
            p[c] = ((p[c] as u16 * a + 127) / 255) as u8;
        }
    }
    let mut out = image::imageops::resize(&pre, nw, nh, filter);
    for p in out.pixels_mut() {
        let a = p[3] as u32;
        if a == 0 {
            continue;
        }
        for c in 0..3 {
            p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一块纯色 200×300 的底板：中间亮、四角会被半径削掉。
    fn sample() -> RgbaImage {
        RgbaImage::from_pixel(200, 300, Rgba([80, 120, 200, 255]))
    }

    /// 锁定画布（画布 = 原图）的那套参数：断言"画布不变"的几条都走它。
    fn constrained() -> FrameParams {
        FrameParams {
            free_canvas: false,
            ..FrameParams::default()
        }
    }

    #[test]
    fn keeps_the_canvas_size_when_locked() {
        let out = frame_image_with(&sample(), &constrained());
        assert_eq!(
            (out.width(), out.height()),
            (200, 300),
            "锁定画布时尺寸必须不变"
        );
    }

    /// **自由画布：画布往外长，内容一像素不动**（默认就是这条）。
    #[test]
    fn free_canvas_grows_without_scaling_content() {
        let p = FrameParams::default().sanitized();
        let at = layout(200, 300, &p);
        assert_eq!((at.cw, at.ch), (200, 300), "内容必须 1:1");
        assert_eq!(at.scale, 1.0);
        /* 留白按"占画布"反解：left = w * ix / (1 - ix - ir) */
        let span = 1.0 - p.inset_x - p.inset_right;
        assert_eq!(at.left, (200.0 * p.inset_x / span).round() as i64);
        assert!(at.canvas_w > 200 && at.canvas_h > 300, "画布必须变大");
        let l = at.public(200, 300);
        assert_eq!((l.src_width, l.src_height), (200, 300));
        assert_eq!(l.left + l.content_width + l.right, l.width);
        assert_eq!(l.top + l.content_height + l.bottom, l.height);
    }

    /// **右边那格是真的独立**：左边填 0，右边填 20%，只有右边有留白。
    #[test]
    fn right_inset_moves_only_the_right_edge() {
        let p = FrameParams {
            inset_x: 0.0,
            inset_right: 0.2,
            ..FrameParams::default()
        }
        .sanitized();
        let l = layout(200, 300, &p).public(200, 300);
        assert_eq!(l.left, 0, "左边填 0 就该是 0");
        assert_eq!(l.right, 50, "右边 20% ⇒ 200*0.2/0.8 = 50");
        assert_eq!(l.content_width, 200, "内容还是原宽");
    }

    /// **锁定画布时右边那格也独立**（旧行为是左右对称，现在拆成两格）。
    #[test]
    fn locked_canvas_honours_both_side_insets() {
        let p = FrameParams {
            free_canvas: false,
            inset_x: 0.0,
            inset_right: 0.25,
            ..FrameParams::default()
        }
        .sanitized();
        let l = layout(1000, 500, &p).public(1000, 500);
        assert_eq!(l.left, 0);
        assert_eq!(l.right, 250);
        assert_eq!(l.width, 1000, "锁定画布时画布还是原图");
    }

    /// 平滑真的换曲线：同一半径下，圆弧削掉的面积最多，越鼓的指数削得越少。
    #[test]
    fn smooth_changes_the_corner_profile() {
        let area = |smooth: f64| -> u64 {
            rounded_mask(120, 120, 40.0, smooth)
                .iter()
                .map(|v| *v as u64)
                .sum()
        };
        let (circle, apple, round) = (area(0.0), area(0.5), area(1.0));
        assert!(
            circle < apple && apple < round,
            "平滑越大角越鼓（削掉的越少）：n2={circle} n4={apple} n6={round}"
        );
        /* 差得够开才算真的换了一条曲线，不能只是取整噪声 */
        assert!(
            apple - circle > 50 && round - apple > 50,
            "三档太接近：{circle}/{apple}/{round}"
        );
    }

    /// 四角不许出现**内容色**：要么全透明，要么是那层阴影（很淡、且是黑的）。
    /// 下沿两角会沾到模糊后的阴影，所以判据是"很淡 + 黑"，不是"alpha 必须为 0"。
    #[test]
    fn four_corners_carry_no_content() {
        /* 画布四角要离内容足够远，只有锁定画布时那个位置才是"角" */
        let out = frame_image_with(&sample(), &constrained());
        for (x, y) in [(0, 0), (199, 0), (0, 299), (199, 299)] {
            let p = out.get_pixel(x, y);
            assert!(
                p[3] < 40,
                "角上不该有不透明的东西：({x},{y}) alpha={}",
                p[3]
            );
            if p[3] > 0 {
                assert!(
                    p[0] < 24 && p[1] < 24 && p[2] < 24,
                    "角上那点余量只能是阴影，不能是内容色：({x},{y})"
                );
            }
        }
    }

    #[test]
    fn center_keeps_the_original_pixels() {
        let out = frame_image(&sample());
        let p = out.get_pixel(100, 150);
        assert_eq!(p[3], 255, "正中必须不透明");
        for (i, want) in [80u8, 120, 200].iter().enumerate() {
            let got = p[i] as i32;
            assert!(
                (got - *want as i32).abs() <= 6,
                "正中颜色被改掉了：ch{i} {got} vs {want}"
            );
        }
    }

    /// 内容下沿之外应当有阴影：有 alpha、且比内容暗。
    #[test]
    fn there_is_a_shadow_below_the_content() {
        let out = frame_image_with(&sample(), &constrained());
        let y = 300 - 4;
        let mut dark = 0;
        for x in 40..160 {
            let p = out.get_pixel(x, y);
            if p[3] > 0 && p[0] < 40 && p[1] < 40 && p[2] < 40 {
                dark += 1;
            }
        }
        assert!(dark > 10, "内容下方应当有一层阴影，实际只有 {dark} 个点");
    }

    /// 圆角边上要有**中间值**（羽化），不能只有 0 / 255 —— 后者就是锯齿。
    #[test]
    fn corner_edge_is_antialiased() {
        let out = frame_image(&sample());
        let mut mid = 0;
        for y in 0..300 {
            for x in 0..200 {
                let a = out.get_pixel(x, y)[3];
                if a > 8 && a < 247 {
                    mid += 1;
                }
            }
        }
        assert!(
            mid > 20,
            "圆角边缘应当有羽化出来的半透明像素，实际只有 {mid} 个"
        );
    }

    /// **等比**：内容宽高比必须与原图一致（早先宽高各缩各的，字会胖）。
    #[test]
    fn content_keeps_aspect_ratio() {
        let p = FrameParams {
            free_canvas: false,
            inset_x: 0.02,
            inset_right: 0.02,
            inset_top: 0.06,
            inset_bottom: 0.06,
            ..FrameParams::default()
        };
        let at = layout(754, 904, &p.sanitized());
        let src_ratio = 754.0 / 904.0;
        let out_ratio = at.cw as f64 / at.ch as f64;
        assert!(
            (src_ratio - out_ratio).abs() < 0.01,
            "内容被拉变形了：{src_ratio:.4} -> {out_ratio:.4}"
        );
    }

    /// **下留白多于上留白**（2026-12-03 作者点名的观感）。
    #[test]
    fn bottom_inset_is_larger_than_top() {
        let p = constrained().sanitized();
        let at = layout(754, 904, &p);
        let slack = 904 - at.ch as i64;
        let bottom = slack - at.top;
        assert!(
            bottom * 2 > at.top * 3,
            "下方留白应当明显多于上方：上 {} / 下 {}",
            at.top,
            bottom
        );
    }

    /// **左右填 0 就真的一像素不留**（2026-12-03 作者：「左右边距我调成了零，
    /// 都还有这么多」）。
    ///
    /// 早先取 `min(宽能放下的, 高能放下的)`，上下留白一占，宽度就被挤到 83%，
    /// 左右永远剩 8.5% —— 那一格填 0 也没用。现在宽度说话。
    #[test]
    fn zero_side_inset_means_no_side_padding() {
        let p = FrameParams {
            free_canvas: false,
            inset_x: 0.0,
            inset_right: 0.0,
            ..FrameParams::default()
        }
        .sanitized();
        let at = layout(920, 600, &p);
        assert_eq!(at.cw, 920, "左右留白 0 ⇒ 内容满宽");
        assert_eq!(at.left, 0, "左边不许再有留白");
        let l = at.public(920, 600);
        assert_eq!((l.left, l.right), (0, 0), "两边都该是 0");
        /* 等比约束：满宽必然满高 —— 上下那两格这时没有余量可分 */
        assert_eq!((l.top, l.bottom), (0, 0), "满宽就没有上下余量");
    }

    /// 布局报出来的像素必须与画布对得上（界面上那个"信息"区直接用这四个数）。
    #[test]
    fn layout_numbers_add_up() {
        let p = FrameParams::default().sanitized();
        let l = layout(920, 600, &p).public(920, 600);
        assert_eq!(l.left + l.content_width + l.right, l.width);
        assert_eq!(l.top + l.content_height + l.bottom, l.height);
        assert!(l.scale > 0.0 && l.scale <= 1.0);
    }

    /// 参数真的进算法：内边距拉大 ⇒ 内容更小 ⇒ 正中之外那一圈更早变透明。
    #[test]
    fn params_actually_change_the_result() {
        let wide = FrameParams {
            inset_x: 0.2,
            inset_top: 0.2,
            inset_bottom: 0.2,
            ..FrameParams::default()
        };
        let out = frame_image_with(&sample(), &wide);
        // 200 宽的图、左右各留 20% ⇒ 内容从 x=40 起；x=30 处只能是阴影或透明
        let p = out.get_pixel(30, 150);
        assert!(
            p[3] < 120,
            "留白拉大之后 x=30 不该还是实心内容，实际 alpha={}",
            p[3]
        );
    }

    /// 越界值一律夹住，不 panic、不把图画空。
    #[test]
    fn params_are_clamped() {
        let bad = FrameParams {
            inset_x: 9.0,
            inset_right: 9.0,
            inset_top: 9.0,
            inset_bottom: 9.0,
            radius: -3.0,
            smooth: 9.0,
            free_canvas: true,
            blur: -9,
            offset_y: -9999,
            alpha: 12.0,
            blur_ambient: -1,
            offset_ambient_y: -9999,
            alpha_ambient: 9.0,
        }
        .sanitized();
        assert_eq!(bad.inset_x, 0.45);
        assert_eq!(bad.inset_right, 0.45);
        assert!((bad.inset_top + bad.inset_bottom - 0.9).abs() < 1e-9);
        assert_eq!(bad.radius, 0.0);
        assert_eq!(bad.smooth, 1.0);
        assert_eq!(bad.blur, 0);
        assert_eq!(bad.offset_y, -300);
        assert_eq!(bad.alpha, 1.0);
        assert_eq!(bad.blur_ambient, 0);
        assert_eq!(bad.offset_ambient_y, -400);
        assert_eq!(bad.alpha_ambient, 1.0);
        /* 极端留白也只是把画布撑大，不至于画成一片空或缩没 */
        let out = frame_image_with(&sample(), &bad);
        assert!(out.width() >= 200 && out.height() >= 300);
    }

    /// 进度必须**单调递增**，且最后一个到 0.9（编码那 10% 在命令层报）。
    #[test]
    fn progress_is_monotonic() {
        let mut seen: Vec<f32> = Vec::new();
        let _ =
            frame_image_with_progress(&sample(), &FrameParams::default(), &mut |_, f| seen.push(f));
        assert!(seen.len() >= 5, "阶段太少：{seen:?}");
        assert!(
            seen.windows(2).all(|w| w[1] >= w[0]),
            "进度倒退了：{seen:?}"
        );
        assert_eq!(*seen.last().unwrap(), 0.92);
    }

    /// 预览限尺寸真的生效：压的是**画布**最长边，画布宽高比不变。
    #[test]
    fn preview_caps_the_longest_side() {
        let big = RgbaImage::from_pixel(800, 1200, Rgba([80, 120, 200, 255]));
        let (out, meta) = frame_image_preview(&big, &FrameParams::default(), 600, &mut |_, _| {});
        assert_eq!(out.height(), 600, "长边应当正好压到上限");
        assert_eq!(
            (meta.src_width, meta.src_height),
            (800, 1200),
            "原图尺寸照实报"
        );
        assert!(meta.height > 1200, "自由画布下画布比原图高");
        assert!(
            (out.width() as f64 / out.height() as f64 - meta.width as f64 / meta.height as f64)
                .abs()
                < 0.01,
            "预览不该改变画布宽高比：{}×{} vs {}×{}",
            out.width(),
            out.height(),
            meta.width,
            meta.height
        );
        let (same, small) =
            frame_image_preview(&sample(), &FrameParams::default(), 2000, &mut |_, _| {});
        assert_eq!(
            (same.width(), same.height()),
            (small.width, small.height),
            "没超上限就不缩"
        );
    }

    /// 半透明原图缩完不许把透明角的黑混成灰边。
    #[test]
    fn transparent_corners_stay_clean() {
        let mut img = RgbaImage::from_pixel(200, 300, Rgba([80, 120, 200, 255]));
        /* 四角戳成全透明黑（mac 截图就是这样） */
        for (x, y) in [(0, 0), (199, 0), (0, 299), (199, 299)] {
            img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
        }
        let out = frame_image(&img);
        let p = out.get_pixel(100, 150);
        assert!(p[3] == 255, "中间还是实心");
    }

    /// 性能探针（`cargo test --release -- --ignored perf_probe --nocapture`）。
    ///
    /// 不做断言：这条链的耗时跟机器相关，卡一个绝对毫秒数只会变成噪音。
    /// 留在仓库里是为了下次有人再改模糊时有个现成的尺子。
    #[test]
    #[ignore]
    fn perf_probe() {
        for (w, h) in [(754u32, 904u32), (2000, 2600)] {
            /* 渐变 + 条纹：比纯色接近截图，编码时间不至于失真 */
            let mut img = RgbaImage::new(w, h);
            for (x, y, p) in img.enumerate_pixels_mut() {
                let v = ((x * 7 + y * 13) % 255) as u8;
                *p = Rgba([v, 255 - v, ((x + y) % 255) as u8, 255]);
            }
            let t = std::time::Instant::now();
            let out = frame_image_with(&img, &FrameParams::default());
            let render = t.elapsed();
            let t = std::time::Instant::now();
            let bytes = encode_webp(&out).unwrap();
            let encode = t.elapsed();
            let t = std::time::Instant::now();
            let _ = frame_image_preview(
                &img,
                &FrameParams::default(),
                PREVIEW_MAX_DIM,
                &mut |_, _| {},
            );
            let preview = t.elapsed();
            println!(
                "{w}x{h}: 全尺寸渲染 {render:?} + 编码 {encode:?}（{} KB）｜预览限尺寸 {preview:?}",
                bytes.len() / 1024
            );
        }
    }

    #[test]
    fn variant_path_never_overwrites() {
        assert_eq!(
            frame_rel_path("guides/bambu-menu.rendered.webp"),
            "guides/bambu-menu.rendered.frame.webp"
        );
        assert_eq!(
            frame_rel_path("guides/bambu-menu.rendered.frame.webp"),
            "guides/bambu-menu.rendered.frame.2.webp"
        );
        assert_eq!(frame_rel_path("guides/x"), "guides/x.frame.webp");
    }

    /// 同族选源：原图档案（`source/` 下的 png/jpg）产出落到上一级目录、后缀总是 webp。
    #[test]
    fn variant_path_normalizes_source_originals_and_always_webp() {
        assert_eq!(
            frame_rel_path("guides/source/open-with-light.png"),
            "guides/open-with-light.frame.webp"
        );
        assert_eq!(
            frame_rel_path("printers/source/nested.jpg"),
            "printers/nested.frame.webp"
        );
        assert_eq!(frame_rel_path("guides/source/x.jpg"), "guides/x.frame.webp");
        assert_eq!(
            frame_rel_path("guides/x.compressed.png"),
            "guides/x.compressed.frame.webp"
        );
    }

    /// 一张带透明边的图：内容框里的不透明，外边全透明。
    fn padded_alpha(w: u32, h: u32, l: u32, t: u32, r: u32, b: u32) -> RgbaImage {
        let mut img = RgbaImage::new(w, h);
        for y in t..h - b {
            for x in l..w - r {
                img.put_pixel(x, y, Rgba([40, 44, 52, 255]));
            }
        }
        img
    }

    /// 造一张"带留白 + 指定圆角"的图：内容 600×400 摆在 800×560 的画布上。
    fn padded_with_radius(r: f64, smooth: f64) -> RgbaImage {
        let (cw, ch) = (600u32, 400u32);
        let mut img = RgbaImage::new(800, 560);
        let mask = rounded_mask(cw, ch, r, smooth);
        for y in 0..ch {
            for x in 0..cw {
                let a = mask[(y * cw + x) as usize];
                if a > 0 {
                    img.put_pixel(100 + x, 80 + y, Rgba([40, 44, 52, a]));
                }
            }
        }
        img
    }

    /// **圆角与平滑量得回来**：拟合出来的半径与指数要落在肉眼可信的区间里。
    #[test]
    fn measure_reads_the_corner_radius() {
        for (r, smooth) in [(24.0, 0.5), (12.0, 0.0), (40.0, 1.0)] {
            let m = measure_insets(&padded_with_radius(r, smooth));
            assert!(
                (m.radius_px - r).abs() <= 2.5,
                "圆角 {r} 量成了 {}",
                m.radius_px
            );
            assert!(
                (m.smooth - smooth).abs() <= 0.2,
                "平滑 {smooth} 量成了 {}",
                m.smooth
            );
            assert!(m.corner_dev <= 1.0, "四角应当一致，偏差 {}", m.corner_dev);
        }
    }

    /// **直角不许量出圆角**：宁可报 0。
    #[test]
    fn measure_of_sharp_corners_is_zero_radius() {
        let m = measure_insets(&padded_alpha(800, 560, 100, 80, 100, 80));
        assert_eq!(m.radius_px, 0.0);
        assert_eq!(m.smooth, 0.5);
        assert_eq!(m.radius_ratio, 0.0);
    }

    /// **透明边量得出来**：四边边距按像素对得上，比例是"占画布"的。
    #[test]
    fn measure_reads_transparent_margins() {
        let img = padded_alpha(100, 100, 20, 10, 20, 40);
        let m = measure_insets(&img);
        assert_eq!((m.left, m.top, m.right, m.bottom), (20, 10, 20, 40));
        assert_eq!(m.basis, "alpha");
        assert!(
            (m.inset_x - 0.2).abs() < 1e-9,
            "左右取两边平均：{}",
            m.inset_x
        );
        assert!((m.inset_top - 0.1).abs() < 1e-9);
        assert!((m.inset_bottom - 0.4).abs() < 1e-9);
    }

    /// **同色底也量得出来**：全不透明时按"跟左上角差得够远"认内容。
    #[test]
    fn measure_reads_flat_background() {
        let mut img = RgbaImage::from_pixel(100, 60, Rgba([255, 255, 255, 255]));
        for y in 6..54 {
            for x in 30..70 {
                img.put_pixel(x, y, Rgba([16, 18, 22, 255]));
            }
        }
        let m = measure_insets(&img);
        assert_eq!(m.basis, "color");
        assert_eq!((m.left, m.top, m.right, m.bottom), (30, 6, 30, 6));
    }

    /// **满幅 UI 截图不瞎报**：边上一整圈不是同一个色 ⇒ 这张图没有"底色留白"可量，
    /// 四边记 0（否则"跟角落差得远"会把图里的深色面板认成内容，量出一串假数）。
    #[test]
    fn measure_skips_dirty_border() {
        let mut img = RgbaImage::new(100, 60);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let v = ((x * 7 + y * 13) % 200) as u8;
            *p = Rgba([v, 40, 60, 255]);
        }
        let m = measure_insets(&img);
        assert_eq!((m.left, m.top, m.right, m.bottom), (0, 0, 0, 0));
        assert_eq!(m.basis, "color");
    }

    /// 一片纯色认不出内容 —— 报 0，不瞎报。
    #[test]
    fn measure_of_flat_image_is_zero() {
        let m = measure_insets(&RgbaImage::from_pixel(40, 40, Rgba([255, 255, 255, 255])));
        assert_eq!((m.left, m.top, m.right, m.bottom), (0, 0, 0, 0));
        assert_eq!(m.inset_x, 0.0);
    }

    /// 拿本仓渲出来的一张（带已知阴影）去量：阴影参数要能**原样收回来**。
    ///
    /// 这条是自洽性：量留白 → 套参数 → 渲 → 再量，剩下的误差只该是取整和
    /// 采样噪声。它过了，说明前向模型（三次盒式 + 两层合成）和拟合是一条线。
    #[test]
    fn measure_reads_our_own_shadow() {
        let p = FrameParams {
            inset_x: 0.14,
            inset_right: 0.14,
            inset_top: 0.1,
            inset_bottom: 0.16,
            radius: 16.0,
            blur: 12,
            offset_y: 4,
            alpha: 0.34,
            blur_ambient: 34,
            offset_ambient_y: 14,
            alpha_ambient: 0.18,
            ..FrameParams::default()
        }
        .sanitized();
        let img = frame_image_with(
            &RgbaImage::from_pixel(400, 300, Rgba([40, 44, 52, 255])),
            &p,
        );
        let m = measure_insets(&img);
        assert!(
            m.shadow.alpha > 0.1,
            "量到的接触层浓度太小：{}",
            m.shadow.alpha
        );
        assert!(
            (m.shadow.blur - 12.0).abs() <= 5.0,
            "接触层模糊 {} ≠ 12",
            m.shadow.blur
        );
        assert!(
            (m.shadow.blur_ambient - 34.0).abs() <= 12.0,
            "环境层模糊 {} ≠ 34",
            m.shadow.blur_ambient
        );
        /*
         * 两层浓度**拆不开**：像素只看得见合成结果
         * `1-(1-a)(1-a')`，0.24+0.28 与 0.34+0.18 是一样的。
         * 所以断言合成值，不咬死单层。
         */
        let peak = 1.0 - (1.0 - m.shadow.alpha) * (1.0 - m.shadow.alpha_ambient);
        let want = 1.0 - (1.0 - 0.34) * (1.0 - 0.18);
        assert!(
            (peak - want).abs() <= 0.08,
            "合成浓度 {peak:.3} ≠ {want:.3}"
        );
        assert!(m.shadow.dev <= 0.06, "自洽拟合的残差太大：{}", m.shadow.dev);
    }

    /// 一张"仿 macOS"的图：白底上三**层高斯**阴影（不是本仓的两次盒式），
    /// 专门用来验证"目标不在模型里"时还能不能拟合得像。
    fn mac_like_shadow() -> (RgbaImage, (u32, u32, u32, u32)) {
        let (w, h) = (400u32, 300u32);
        let (rx, ry, rw, rh) = (60u32, 50u32, 200u32, 150u32);
        let mut acc = vec![0.0_f64; (w * h) as usize];
        /* 三层：贴边一层、主体一层、远处一层（总浓度别太高，否则阴影会被当成内容） */
        for (sigma, dy, alpha) in [(3.0_f64, 2i64, 0.16_f64), (10.0, 7, 0.10), (28.0, 16, 0.06)] {
            let mut m = vec![0.0_f64; (w * h) as usize];
            for y in 0..rh {
                for x in 0..rw {
                    let px = rx + x;
                    let py = ry + y;
                    if px < w && py < h {
                        m[(py * w + px) as usize] = 1.0;
                    }
                }
            }
            let mut m2 = vec![0.0_f64; (w * h) as usize];
            for y in 0..h as i64 {
                for x in 0..w {
                    let sy = y - dy;
                    if sy >= 0 && sy < h as i64 {
                        m2[(y as u32 * w + x) as usize] = m[(sy as u32 * w + x) as usize];
                    }
                }
            }
            gauss_f64(&mut m2, w, h, sigma);
            for i in 0..acc.len() {
                acc[i] = acc[i] + m2[i] * alpha * (1.0 - acc[i]);
            }
        }
        let mut img = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
        for y in 0..h {
            for x in 0..w {
                let a = acc[(y * w + x) as usize].clamp(0.0, 1.0);
                let v = (255.0 * (1.0 - a)).round() as u8;
                img.put_pixel(x, y, Rgba([v, v, v, 255]));
            }
        }
        /* 内容本身是深色窗口 */
        for y in 0..rh {
            for x in 0..rw {
                img.put_pixel(rx + x, ry + y, Rgba([30, 32, 36, 255]));
            }
        }
        (img, (rx, ry, w - rx - rw, h - ry - rh))
    }

    /// 测试用的可分离高斯（半径 3σ，与本仓的盒式不是同一条曲线）
    fn gauss_f64(buf: &mut [f64], w: u32, h: u32, sigma: f64) {
        if sigma <= 0.3 {
            return;
        }
        let r = (sigma * 3.0).ceil() as i64;
        let kernel: Vec<f64> = (-r..=r)
            .map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp())
            .collect();
        let sum: f64 = kernel.iter().sum();
        let k: Vec<f64> = kernel.iter().map(|v| v / sum).collect();
        let (wi, hi) = (w as i64, h as i64);
        let mut tmp = buf.to_vec();
        for y in 0..hi {
            for x in 0..wi {
                let mut s = 0.0;
                for (j, kv) in k.iter().enumerate() {
                    let sx = x + j as i64 - r;
                    if sx >= 0 && sx < wi {
                        s += buf[(y * wi + sx) as usize] * kv;
                    }
                }
                tmp[(y * wi + x) as usize] = s;
            }
        }
        for y in 0..hi {
            for x in 0..wi {
                let mut s = 0.0;
                for (j, kv) in k.iter().enumerate() {
                    let sy = y + j as i64 - r;
                    if sy >= 0 && sy < hi {
                        s += tmp[(sy * wi + x) as usize] * kv;
                    }
                }
                buf[(y * wi + x) as usize] = s;
            }
        }
    }

    /// **目标不在我们的模型里也能量**：三层高斯（仿 macOS）拟合出来的残差要小，
    /// 合成浓度也要落在真实的量级上。
    #[test]
    fn measure_shadow_fits_a_foreign_model() {
        let (img, bbox) = mac_like_shadow();
        let sh = measure_shadow(&img, false, bbox);
        assert!(sh.alpha > 0.01, "没量到阴影");
        assert!(
            sh.dev <= 0.05,
            "残差太大，说明这套两层模型接不住三层高斯：{}",
            sh.dev
        );
        let peak = 1.0 - (1.0 - sh.alpha) * (1.0 - sh.alpha_ambient);
        assert!(
            (0.1..0.55).contains(&peak),
            "合成浓度 {peak:.3} 不在合理范围"
        );
    }

    /// **没阴影就别报**：两层浓度都 0 的图，量出来应当还是 0。
    #[test]
    fn measure_shadow_of_flat_image_is_none() {
        let p = FrameParams {
            inset_x: 0.14,
            inset_right: 0.14,
            inset_top: 0.1,
            inset_bottom: 0.16,
            alpha: 0.0,
            alpha_ambient: 0.0,
            ..FrameParams::default()
        }
        .sanitized();
        let img = frame_image_with(
            &RgbaImage::from_pixel(400, 300, Rgba([40, 44, 52, 255])),
            &p,
        );
        let m = measure_insets(&img);
        assert_eq!(m.shadow.alpha, 0.0);
        assert_eq!(m.shadow.alpha_ambient, 0.0);
        assert_eq!(m.shadow.dev, 0.0);
    }

    /// **内容顶满画布**（留白 0）：没有地方可采，回 0 且不许 panic。
    #[test]
    fn measure_shadow_without_margins_is_none() {
        let img = RgbaImage::from_pixel(120, 90, Rgba([200, 40, 40, 255]));
        let m = measure_insets(&img);
        assert_eq!(m.shadow.alpha, 0.0);
        assert_eq!(m.shadow.dev, 0.0);
    }

    /// **量出来的比例是"占画布"，所以换一张图边距按比例跟着走**。
    ///
    /// 这是"反推别人那套边距，套到我们自己的图上"的唯一正确口径：量的是比例，
    /// 不是像素（像素只在同一尺寸上成立）。
    #[test]
    fn measure_ratios_scale_with_canvas() {
        let m = measure_insets(&padded_alpha(1000, 500, 70, 35, 70, 35));
        assert_eq!((m.left, m.top, m.right, m.bottom), (70, 35, 70, 35));
        let p = FrameParams {
            free_canvas: false,
            inset_x: m.inset_x,
            inset_right: m.inset_right,
            inset_top: m.inset_top,
            inset_bottom: m.inset_bottom,
            ..FrameParams::default()
        }
        .sanitized();
        /* 同一套比例放到大一倍、但内容干净（没有自带留白）的图上 */
        let at = layout(2000, 1000, &p).public(2000, 1000);
        assert_eq!((at.left, at.right), (140, 140), "左右按比例翻倍");
        assert!((at.top as i64 - 70).abs() <= 1, "上留白 {} ≠ 70", at.top);
        assert!(
            (at.bottom as i64 - 70).abs() <= 1,
            "下留白 {} ≠ 70",
            at.bottom
        );
    }
}
