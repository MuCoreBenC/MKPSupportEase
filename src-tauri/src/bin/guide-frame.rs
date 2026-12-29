//! **教程配图离线成品器**：给原图加圆角与两层柔和投影（与工作台「加投影」同一实现），
//! 产出登记在 `presets/assets.toml` 的 `.rendered.frame.webp`（无损）与
//! `.compressed.webp`（有损，客户端实际下载的那一份）。
//!
//! ```text
//! guide-frame <src> <out-frame.webp> <out-compressed.webp> [--max-side 1200] [--quality 82]
//! ```
//!
//! 只跑 workbench feature（`required-features` 挡在默认构建之外，不进用户安装包）。

use std::path::Path;

use image::imageops::FilterType;
use mkp_support_ease_lib::fsx::atomic::atomic_write;
use mkp_support_ease_lib::workbench::app::frame::{encode_webp, frame_image_with, FrameParams};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("用法：guide-frame <src> <out-frame.webp> <out-compressed.webp> [--max-side 1200] [--quality 82]");
        std::process::exit(2);
    }
    let mut max_side = 1200u32;
    let mut quality = 82u8;
    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--max-side" => {
                i += 1;
                max_side = args.get(i).and_then(|v| v.parse().ok()).unwrap_or(max_side);
            }
            "--quality" => {
                i += 1;
                quality = args.get(i).and_then(|v| v.parse().ok()).unwrap_or(quality);
            }
            other => {
                eprintln!("未知参数：{other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let src = Path::new(&args[0]);
    let out_frame = Path::new(&args[1]);
    let out_compressed = Path::new(&args[2]);

    let img = match image::open(src) {
        Ok(im) => im.to_rgba8(),
        Err(e) => {
            eprintln!("✗ 原图解不出来 {}: {e}", src.display());
            std::process::exit(1);
        }
    };
    let (w, h) = img.dimensions();
    let long = w.max(h);
    let img = if long > max_side && long > 0 {
        let k = max_side as f64 / long as f64;
        let tw = ((w as f64 * k).round() as u32).max(16);
        let th = ((h as f64 * k).round() as u32).max(16);
        image::imageops::resize(&img, tw, th, FilterType::Lanczos3)
    } else {
        img
    };

    let framed = frame_image_with(&img, &FrameParams::default());
    let lossless = match encode_webp(&framed) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("✗ 无损 WebP 编码失败：{}", e.message);
            std::process::exit(1);
        }
    };
    let enc = webp::Encoder::from_rgba(framed.as_raw(), framed.width(), framed.height());
    let lossy = enc.encode(quality as f32).to_vec();

    for (dst, bytes) in [(out_frame, &lossless), (out_compressed, &lossy)] {
        if let Some(dir) = dst.parent() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                eprintln!("✗ 新建目录失败 {}: {e}", dir.display());
                std::process::exit(1);
            }
        }
        if let Err(e) = atomic_write(dst, bytes) {
            eprintln!("✗ 写入失败 {}: {e}", dst.display());
            std::process::exit(1);
        }
        println!(
            "{}: {}x{} {} bytes",
            dst.display(),
            framed.width(),
            framed.height(),
            bytes.len()
        );
    }
}
