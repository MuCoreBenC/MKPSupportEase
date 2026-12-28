//! Offline, read-only XY measurement. No photo or preset is written to disk.
mod axis;
mod board;
mod contact;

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

fn pixel([x, y]: Point) -> Point {
    let half = board::model().half;
    [(1. + x / half) * 0.5, (1. - y / half) * 0.5]
}

pub fn analyze(data: &str) -> Result<Frame, Issue> {
    if data.len() > MAX_BYTES * 4 / 3 {
        return Err(Issue::Size);
    }
    let bytes = STANDARD.decode(data).map_err(|_| Issue::Image)?;
    let gray = decode(&bytes)?;
    let small = thumbnail(&gray);
    let board = board::locate(&small)?;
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
    Ok(Frame {
        preview: STANDARD.encode(jpg),
        marks: board.marks.into_iter().map(pixel).collect(),
        origin: pixel(board.hole),
        radius: board::model().radius / (half * 2.),
        origin_verified: board.hole_verified,
        axis: axis::detect(&view, board.map, board.hole),
        contact: contact::detect(
            &gray,
            board.map.scaled(gray.width() as f64 / small.width() as f64),
            board.hole,
        ),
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
    if delta[0].hypot(delta[1]) > 15. {
        return Err(Issue::Outside);
    }
    // process_gcode_offset adds each offset to the raw coordinate.
    Ok(Measurement {
        delta,
        compensation: delta.map(|v| -v),
    })
}

#[cfg(test)]
mod tests;
