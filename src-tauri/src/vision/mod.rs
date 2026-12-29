//! Offline, read-only XY measurement. No photo or preset is written to disk.
mod axis;
mod board;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::jpeg::JpegEncoder, GrayImage, ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

type Point = [f64; 2];
const SIDE: u32 = 1200;
const MAX_BYTES: usize = 24 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Issue {
    Image,
    Size,
    Clutter,
    Board,
    Ambiguous,
    Hole,
    Axis,
    Views,
    Inconsistent,
    Outside,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    preview: String,
    marks: Vec<Point>,
    origin: Point,
    radius: f64,
    origin_verified: bool,
    axis: Option<Axis>,
    contact: Option<Point>,
    /// CAD millimetres -> normalized original-photo coordinates [0,1].
    /// Lets the UI overlay locator marks and pick the tip on the original,
    /// un-cropped photo instead of the square rectified preview.
    map_norm: [f64; 8],
    half: f64,
    /// Projected CAD contours (outer frame, corner marks, side circles) in
    /// normalized photo coordinates, so the UI can draw alignment outlines
    /// and the operator can spot a wrong fit at a glance.
    outline: Vec<Vec<Point>>,
    /// Fraction of locator marks corroborated, in [0,1]. Low values indicate
    /// a weak / possibly wrong placement that should not be used.
    confidence: f64,
}

fn decode(bytes: &[u8]) -> Result<GrayImage, Issue> {
    if bytes.len() > MAX_BYTES {
        return Err(Issue::Size);
    }
    let format = image::guess_format(bytes).map_err(|_| Issue::Image)?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err(Issue::Image);
    }
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let (w, h) = reader().into_dimensions().map_err(|_| Issue::Image)?;
    if w.min(h) < 300 || u64::from(w) * u64::from(h) > 32_000_000 {
        return Err(Issue::Size);
    }
    let gray = reader().decode().map_err(|_| Issue::Image)?.into_luma8();
    if w.max(h) <= 2400 {
        return Ok(gray);
    }
    let size = |n| n * 2400 / w.max(h);
    Ok(image::imageops::resize(
        &gray,
        size(w),
        size(h),
        image::imageops::FilterType::Triangle,
    ))
}

/// Downscale for the relatively coarse locator-hole search; the fine tip
/// detector works on the full-resolution image instead.
fn thumbnail(gray: &GrayImage) -> GrayImage {
    let (w, h) = gray.dimensions();
    if w.max(h) <= 1440 {
        return gray.clone();
    }
    let size = |n| n * 1440 / w.max(h);
    image::imageops::resize(
        gray,
        size(w),
        size(h),
        image::imageops::FilterType::Triangle,
    )
}

/// Contrast-limited adaptive histogram equalization for dark, unevenly lit
/// photos. Only applied when the frame is genuinely dim, so normal exposures
/// and synthetic tests are untouched.
fn enhance(gray: &GrayImage) -> GrayImage {
    let (w, h) = (gray.width() as usize, gray.height() as usize);
    let raw = gray.as_raw();
    let mean = raw.iter().map(|&v| u32::from(v)).sum::<u32>() as f64 / raw.len() as f64;
    if mean >= 65. {
        return gray.clone();
    }
    const GX: usize = 8;
    const GY: usize = 8;
    let tw = w.div_ceil(GX);
    let th = h.div_ceil(GY);
    let mut cdf = vec![[0u16; 256]; GX * GY];
    for (gy, row) in cdf.chunks_mut(GX).enumerate() {
        let y0 = gy * th;
        let y1 = (y0 + th).min(h);
        for (gx, table) in row.iter_mut().enumerate() {
            let x0 = gx * tw;
            let x1 = (x0 + tw).min(w);
            let mut hist = [0u32; 256];
            for y in y0..y1 {
                for &v in &raw[y * w + x0..y * w + x1] {
                    hist[v as usize] += 1;
                }
            }
            let area = ((y1 - y0) * (x1 - x0)) as f64;
            let clip = 2. * area / 256.;
            let mut excess = 0.;
            for c in &mut hist {
                if *c as f64 > clip {
                    excess += *c as f64 - clip;
                    *c = clip as u32;
                }
            }
            let lift = excess / 256.;
            let mut total = 0.;
            for (i, c) in hist.iter_mut().enumerate() {
                total += *c as f64 + lift;
                table[i] = (255. * total / area).round().min(255.) as u16;
            }
        }
    }
    let mut out = vec![0u8; raw.len()];
    for y in 0..h {
        let sy = y as f64 / th as f64 - 0.5;
        let j0 = sy.floor().clamp(0., (GY - 2) as f64) as usize;
        let fy = (sy - j0 as f64).clamp(0., 1.);
        for x in 0..w {
            let sx = x as f64 / tw as f64 - 0.5;
            let i0 = sx.floor().clamp(0., (GX - 2) as f64) as usize;
            let fx = (sx - i0 as f64).clamp(0., 1.);
            let v = raw[y * w + x] as usize;
            let c00 = cdf[j0 * GX + i0][v] as f64;
            let c10 = cdf[j0 * GX + i0 + 1][v] as f64;
            let c01 = cdf[(j0 + 1) * GX + i0][v] as f64;
            let c11 = cdf[(j0 + 1) * GX + i0 + 1][v] as f64;
            let val = (1. - fx) * (1. - fy) * c00
                + fx * (1. - fy) * c10
                + (1. - fx) * fy * c01
                + fx * fy * c11;
            out[y * w + x] = val.round().min(255.) as u8;
        }
    }
    GrayImage::from_raw(w as u32, h as u32, out).unwrap()
}

fn pixel([x, y]: Point) -> Point {
    let half = board::model().half;
    [(1. + x / half) * 0.5, (1. - y / half) * 0.5]
}

pub fn analyze(data: &str) -> Result<Frame, Issue> {
    analyze_tuned(data, None)
}

/// `level` steers the recognition parameter ladder (0 = strict, 2 = most
/// permissive, `None` = automatic). Lets a difficult photo be retried with a
/// looser setting from the UI without changing the plate or calibration data.
pub fn analyze_tuned(data: &str, level: Option<usize>) -> Result<Frame, Issue> {
    if data.len() > MAX_BYTES * 4 / 3 {
        return Err(Issue::Size);
    }
    let bytes = STANDARD.decode(data).map_err(|_| Issue::Image)?;
    let gray = decode(&bytes)?;
    let small = enhance(&thumbnail(&gray));
    let board = board::locate_tuned(&small, level)?;
    let half = board::model().half;
    let mm = half * 2. / SIDE as f64;
    let view = GrayImage::from_fn(SIDE, SIDE, |u, v| {
        let point = [(u as f64 + 0.5) * mm - half, half - (v as f64 + 0.5) * mm];
        image::Luma([board::sample(&small, board.map.at(point)).round() as u8])
    });
    let mut jpg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg, 88)
        .encode_image(&view)
        .map_err(|_| Issue::Image)?;
    // CAD mm -> normalized original-photo coordinates. `board.map` is fitted on
    // the thumbnail, which shares the original aspect ratio, so dividing its
    // affine terms by the thumbnail dimensions normalizes to the full photo.
    let [a, b, c, d, e, f, g, h] = board.map.0;
    let sw = small.width() as f64;
    let sh = small.height() as f64;
    let map_norm = [a / sw, b / sw, c / sw, d / sh, e / sh, f / sh, g, h];
    let project = |[x, y]: Point| -> Point {
        let z = 1. + g * x + h * y;
        [(a * x + b * y + c) / z / sw, (d * x + e * y + f) / z / sh]
    };
    let outline = board::contours()
        .into_iter()
        .map(|poly| poly.into_iter().map(&project).collect())
        .collect();
    let confidence = board.marks.len() as f64 / board::total_marks() as f64;
    Ok(Frame {
        preview: STANDARD.encode(jpg),
        marks: board.marks.into_iter().map(pixel).collect(),
        origin: pixel(board.hole),
        radius: board::model().radius / (half * 2.),
        origin_verified: board.hole_verified,
        // The tip/shaft is picked by the user; no automatic shaft detection.
        axis: None,
        // Contact height is a user instruction, not an image-classification
        // result. Keep the optional field for wire compatibility, but never
        // infer it from a photo.
        contact: None,
        map_norm,
        half,
        outline,
        confidence,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Axis {
    sides: [[Point; 2]; 2],
    origin: Point,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Observations {
    Contact { point: Point, origin: Point },
    Shaft { axes: Vec<Axis> },
}

#[derive(Debug, Serialize)]
pub struct Measurement {
    delta: Point,
    compensation: Point,
}

pub fn measure(observations: Observations) -> Result<Measurement, Issue> {
    let delta = match observations {
        Observations::Contact { point, origin } => axis::relative(point, origin)?,
        Observations::Shaft { axes } => axis::combine(&axes)?,
    };
    // process_gcode_offset adds each offset to the raw coordinate.
    Ok(Measurement {
        delta,
        compensation: delta.map(|v| -v),
    })
}

#[cfg(test)]
mod tests;
