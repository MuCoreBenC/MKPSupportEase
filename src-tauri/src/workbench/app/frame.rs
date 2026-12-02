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
//! 换图前后版式不会跳。做法是把内容按 [`INSET`] 缩进中间，四周留给阴影；四角天然透明，
//! 所以不需要抠图，也不存在"底色跟主题不一致"的问题。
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
//! （先横后纵），754×904 的图在毫秒级。为这点事引一个 C 依赖不值得 —— `render.rs`
//! 的头注里已经为「三平台都能编」定过同样的调子。

use image::{Rgba, RgbaImage};

use crate::error::AppError;

/// 这一道工序的五个旋钮。**默认值就是"观感"本身**，觉得偏松偏紧改 [`Default`]。
///
/// 值从界面传进来（`wb_frame_preview` / `wb_frame_apply` 的 `params`），
/// 但落进算法之前一律过 [`FrameParams::sanitized`]：前端给 `inset = 3` 或 `blur = -9`
/// 也不至于把图画成一片空。
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameParams {
    /// 左右留白的比例（相对画布宽）。0.06 ⇒ 内容占 88%
    pub inset_x: f64,
    /// 上下留白的比例（相对画布高）。截图多半是横向的，两个方向要能分开调
    pub inset_y: f64,
    /// 内容圆角（像素）。按内容宽度等比缩过，所以大小图看起来一致
    pub radius: f64,
    /// 阴影模糊半径（像素，盒式三遍近似 σ≈这个数）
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
            /* 圆角 12px、阴影 8px/α28%：对着 macOS 窗口截图的常见近似值
            （Big Sur 窗口圆角 10~12px；阴影约 0 8px 30px rgba(0,0,0,.3)。
            第二层"环境光"由这里按倍数推出来，见 `frame_image_with`） */
            inset_x: 0.06,
            inset_y: 0.06,
            radius: 12.0,
            blur: 10,
            offset_y: 8,
            alpha: 0.28,
            /* 环境光默认是接触阴影的 ×3 / ×2.5 / ×0.45 —— 两层叠起来接近
            macOS 窗口截图那圈「0 8px 30px rgba(0,0,0,.3)」的层次。
            三个数都能单独改（`frame_image_with` 直接用它们）。 */
            blur_ambient: 30,
            offset_ambient_y: 20,
            alpha_ambient: 0.126,
        }
    }
}

impl FrameParams {
    /// 夹到能算的范围。**上界不是审美，是安全**：留白超过 45% 内容就没地方了。
    pub fn sanitized(self) -> Self {
        Self {
            inset_x: if self.inset_x.is_finite() {
                self.inset_x.clamp(0.0, 0.45)
            } else {
                Self::default().inset_x
            },
            inset_y: if self.inset_y.is_finite() {
                self.inset_y.clamp(0.0, 0.45)
            } else {
                Self::default().inset_y
            },
            radius: if self.radius.is_finite() {
                self.radius.clamp(0.0, 200.0)
            } else {
                Self::default().radius
            },
            blur: self.blur.clamp(0, 80),
            offset_y: self.offset_y.clamp(-200, 200),
            alpha: if self.alpha.is_finite() {
                self.alpha.clamp(0.0, 1.0)
            } else {
                Self::default().alpha
            },
            blur_ambient: self.blur_ambient.clamp(0, 160),
            offset_ambient_y: self.offset_ambient_y.clamp(-300, 300),
            alpha_ambient: if self.alpha_ambient.is_finite() {
                self.alpha_ambient.clamp(0.0, 1.0)
            } else {
                Self::default().alpha_ambient
            },
        }
    }
}

/// 给一张图加圆角 + 留白 + 投影（用默认那套观感）。**输出宽高与输入相同**。
pub fn frame_image(src: &RgbaImage) -> RgbaImage {
    frame_image_with(src, &FrameParams::default())
}

/// 同上，但五个旋钮由调用方给（会先过一遍 [`FrameParams::sanitized`]）。
pub fn frame_image_with(src: &RgbaImage, params: &FrameParams) -> RgbaImage {
    let p = params.sanitized();
    let (w, h) = (src.width(), src.height());
    let mut out = RgbaImage::new(w, h);
    if w < 4 || h < 4 {
        // 小到没有"内容区"可言，原样捧回去 —— 别为了几像素的图把半径算成负数。
        return src.clone();
    }

    let ix = (w as f64 * p.inset_x).round() as i64;
    let iy = (h as f64 * p.inset_y).round() as i64;
    let cw = (w as i64 - 2 * ix).max(1) as u32;
    let ch = (h as i64 - 2 * iy).max(1) as u32;

    /* 内容：缩放到内容区，再按圆角蒙版削掉四角 */
    let scaled = image::imageops::resize(src, cw, ch, image::imageops::FilterType::Lanczos3);
    let radius = p.radius * (cw as f64 / w as f64).max(0.2);
    let mask = rounded_mask(cw, ch, radius);

    /* 阴影：同一块蒙版铺到画布上（下移 OFFSET_Y）、模糊、乘浓度 */
    /*
     * 阴影分**两层**（macOS 窗口的那种层次）：
     *   ① 环境光：大模糊、更远、更淡 —— 决定"离地多高"
     *   ② 接触阴影：紧贴边缘、清楚一点 —— 决定"边缘立得住"
     * 只给用户一层旋钮，第二层由它按比例推出来（见下面的 ambient）。
     */
    /* 环境光那一层用**自己那三个数**（可单独调），不与接触阴影共享 */
    let ambient = FrameParams {
        blur: p.blur_ambient,
        offset_y: p.offset_ambient_y,
        alpha: p.alpha_ambient,
        ..p
    };
    let at = Placement {
        w,
        h,
        cw,
        ch,
        ix,
        iy,
    };
    let hard = shadow_layer(&mask, &at, &p);
    let soft = shadow_layer(&mask, &at, &ambient);

    /* 合成：先环境光、再接触阴影、最后内容，逐像素 src-over */
    for y in 0..h {
        for x in 0..w {
            let a = (soft[(y * w + x) as usize] as f64) / 255.0;
            let b = (hard[(y * w + x) as usize] as f64) / 255.0;
            let out_a = a + b * (1.0 - a);
            if out_a > 0.0 {
                out.put_pixel(x, y, Rgba([0, 0, 0, (out_a * 255.0).round() as u8]));
            }
        }
    }
    for y in 0..ch {
        for x in 0..cw {
            let m = mask[(y * cw + x) as usize];
            if m == 0 {
                continue;
            }
            let p = scaled.get_pixel(x, y);
            let (ox, oy) = (x as i64 + ix, y as i64 + iy);
            if ox < 0 || oy < 0 || ox >= w as i64 || oy >= h as i64 {
                continue;
            }
            let src_a = (p[3] as f64 / 255.0) * (m as f64 / 255.0);
            let dst = out.get_pixel(ox as u32, oy as u32);
            let dst_a = dst[3] as f64 / 255.0;
            let out_a = src_a + dst_a * (1.0 - src_a);
            if out_a <= 0.0 {
                continue;
            }
            let blend = |s: u8, d: u8| -> u8 {
                let v = (s as f64 * src_a + d as f64 * dst_a * (1.0 - src_a)) / out_a;
                v.round().clamp(0.0, 255.0) as u8
            };
            out.put_pixel(
                ox as u32,
                oy as u32,
                Rgba([
                    blend(p[0], dst[0]),
                    blend(p[1], dst[1]),
                    blend(p[2], dst[2]),
                    (out_a * 255.0).round() as u8,
                ]),
            );
        }
    }
    out
}

/// 变体的落点：`guides/bambu-menu.rendered.webp` → `guides/bambu-menu.frame.webp`。
///
/// 已经带 `.frame` 的再加一次就往里塞 `.2`（`x.frame.2.webp`），**绝不覆盖**上一张 ——
/// 族里每一份都要留得住，不然"切回去"就没得切了。
pub fn frame_rel_path(rel: &str) -> String {
    let (stem, ext) = match rel.rsplit_once('.') {
        Some((s, e)) => (s, e),
        None => (rel, "webp"),
    };
    if stem.ends_with(".frame") {
        return format!("{stem}.2.{ext}");
    }
    format!("{stem}.frame.{ext}")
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

/// 圆角矩形的 alpha 蒙版（0 = 全透明，255 = 保留）。
fn rounded_mask(w: u32, h: u32, radius: f64) -> Vec<u8> {
    let r = radius.min(w as f64 / 2.0).min(h as f64 / 2.0).max(0.0);
    let mut mask = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let px = x as f64 + 0.5;
            let py = y as f64 + 0.5;
            /* 只对四个角的方块算圆，中间一律满 */
            let cx = if px < r {
                Some(r)
            } else if px > w as f64 - r {
                Some(w as f64 - r)
            } else {
                None
            };
            let cy = if py < r {
                Some(r)
            } else if py > h as f64 - r {
                Some(h as f64 - r)
            } else {
                None
            };
            /*
             * 圆角边上做 **1px 羽化**：硬二值（`d <= r`）在斜角上留一串台阶，
             * 缩到 88% 之后更明显 —— 作者截图里看到的就是那个锯齿。
             * 亚像素覆盖率用不着超采样：这条边只有 1px 宽，线性过渡已经看不出台阶。
             */
            let cov = match (cx, cy) {
                (None, _) | (_, None) => 1.0,
                (Some(cx), Some(cy)) => {
                    let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                    (r - d + 0.5).clamp(0.0, 1.0)
                }
            };
            mask[(y * w + x) as usize] = (cov * 255.0).round() as u8;
        }
    }
    mask
}

/// 把内容蒙版铺到整张画布上（下移 [`OFFSET_Y`]），模糊后乘上浓度。
/// 内容在画布上的位置与尺寸（`shadow_layer` 需要的那几个数）
struct Placement {
    w: u32,
    h: u32,
    cw: u32,
    ch: u32,
    ix: i64,
    iy: i64,
}

fn shadow_layer(mask: &[u8], at: &Placement, p: &FrameParams) -> Vec<u8> {
    let (w, h, cw, ch, ix, iy) = (at.w, at.h, at.cw, at.ch, at.ix, at.iy);
    let mut buf = vec![0u8; (w * h) as usize];
    for y in 0..ch {
        for x in 0..cw {
            let m = mask[(y * cw + x) as usize];
            if m == 0 {
                continue;
            }
            let ox = x as i64 + ix;
            let oy = y as i64 + iy + p.offset_y as i64;
            if ox < 0 || oy < 0 || ox >= w as i64 || oy >= h as i64 {
                continue;
            }
            buf[(oy as u32 * w + ox as u32) as usize] = m;
        }
    }
    for _ in 0..3 {
        box_blur(&mut buf, w, h, p.blur);
    }
    for v in buf.iter_mut() {
        *v = ((*v as f64) * p.alpha).round() as u8;
    }
    buf
}

/// 可分离盒式模糊（横一遍、纵一遍）。
fn box_blur(buf: &mut [u8], w: u32, h: u32, r: i32) {
    if r <= 0 {
        return;
    }
    let (wi, hi) = (w as i32, h as i32);
    let mut tmp = vec![0u8; buf.len()];
    /* 横 */
    for y in 0..hi {
        let row = (y * wi) as usize;
        for x in 0..wi {
            let mut sum = 0u32;
            let mut n = 0u32;
            for dx in -r..=r {
                let sx = x + dx;
                if sx < 0 || sx >= wi {
                    continue;
                }
                sum += buf[row + sx as usize] as u32;
                n += 1;
            }
            tmp[row + x as usize] = sum.checked_div(n).unwrap_or(0) as u8;
        }
    }
    /* 纵 */
    for x in 0..wi {
        for y in 0..hi {
            let mut sum = 0u32;
            let mut n = 0u32;
            for dy in -r..=r {
                let sy = y + dy;
                if sy < 0 || sy >= hi {
                    continue;
                }
                sum += tmp[(sy * wi + x) as usize] as u32;
                n += 1;
            }
            buf[(y * wi + x) as usize] = sum.checked_div(n).unwrap_or(0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一块纯色 200×300 的底板：中间亮、四角会被半径削掉。
    fn sample() -> RgbaImage {
        RgbaImage::from_pixel(200, 300, Rgba([80, 120, 200, 255]))
    }

    #[test]
    fn keeps_the_canvas_size() {
        let out = frame_image(&sample());
        assert_eq!((out.width(), out.height()), (200, 300), "画布尺寸必须不变");
    }

    /// 四角不许出现**内容色**：要么全透明，要么是那层阴影（很淡、且是黑的）。
    /// 下沿两角会沾到模糊后的阴影，所以判据是"很淡 + 黑"，不是"alpha 必须为 0"。
    #[test]
    fn four_corners_carry_no_content() {
        let out = frame_image(&sample());
        for (x, y) in [(0, 0), (199, 0), (0, 299), (199, 299)] {
            let p = out.get_pixel(x, y);
            /* 环境光会糊到角上，所以判据是"很淡"而不是"必须为 0" */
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
        let out = frame_image(&sample());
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

    /// 参数真的进算法：内边距拉大 ⇒ 内容更小 ⇒ 正中之外那一圈更早变透明。
    #[test]
    fn params_actually_change_the_result() {
        let wide = FrameParams {
            inset_x: 0.2,
            inset_y: 0.2,
            ..FrameParams::default()
        };
        let out = frame_image_with(&sample(), &wide);
        // 200 宽的图、留白 20% ⇒ 内容从 x=40 起；x=30 处只能是阴影或透明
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
            inset_y: 9.0,
            radius: -3.0,
            blur: -9,
            offset_y: -9999,
            alpha: 12.0,
            blur_ambient: -1,
            offset_ambient_y: -9999,
            alpha_ambient: 9.0,
        }
        .sanitized();
        assert_eq!(bad.inset_x, 0.45);
        assert_eq!(bad.inset_y, 0.45);
        assert_eq!(bad.radius, 0.0);
        assert_eq!(bad.blur, 0);
        assert_eq!(bad.offset_y, -200);
        assert_eq!(bad.alpha, 1.0);
        assert_eq!(bad.blur_ambient, 0);
        assert_eq!(bad.offset_ambient_y, -300);
        assert_eq!(bad.alpha_ambient, 1.0);
        let out = frame_image_with(&sample(), &bad);
        assert_eq!((out.width(), out.height()), (200, 300));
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
}
