use super::*;
use image::Luma;

fn encode(gray: &GrayImage) -> String {
    let mut data = vec![];
    JpegEncoder::new_with_quality(&mut data, 91)
        .encode_image(gray)
        .unwrap();
    STANDARD.encode(data)
}

fn contains(polygon: &[Point], [x, y]: Point) -> bool {
    let mut hit = false;
    for (&[a, b], &[c, d]) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        if (b > y) != (d > y) && (x - a) < (y - b) * (c - a) / (d - b) {
            hit = !hit;
        }
    }
    hit
}

// Ray-cast a board with an independent camera. The true XY is never sent to
// the detector.
fn render(angle: f64, hidden: &[&str], cover_hole: bool) -> GrayImage {
    let design: serde_json::Value =
        serde_json::from_str(include_str!("../../../calibration-vision/v6_geometry.json")).unwrap();
    let mut polys = vec![];
    for key in ["corner_marks", "edge_marks"] {
        for entry in design[key].as_array().unwrap() {
            let shape = if hidden.contains(&entry[0].as_str().unwrap()) {
                continue;
            } else {
                &entry[1]
            };
            let poly: Vec<Point> = serde_json::from_value(shape.clone()).unwrap();
            let mut bounds = [100., 100., -100., -100.];
            for &[x, y] in &poly {
                bounds[0] = x.min(bounds[0]);
                bounds[1] = y.min(bounds[1]);
                bounds[2] = x.max(bounds[2]);
                bounds[3] = y.max(bounds[3]);
            }
            polys.push((poly, bounds));
        }
    }
    let hole_r = design["center_hole"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let [x, y]: Point = serde_json::from_value(p.clone()).unwrap();
            x.hypot(y)
        })
        .fold(0., f64::max);
    let (s, c) = angle.sin_cos();
    let scale = board::model().half / 60.;
    let (z, foot, f) = (148f64 * scale, 100f64 * scale, 980f64);
    let range = z.hypot(foot);
    let half = board::model().half;
    GrayImage::from_fn(1100, 1100, |x, y| {
        let (u, v) = (x as f64 - 550., y as f64 - 550.);
        let along = -v * range * range / (f * z + v * foot);
        let right = u * (range + along * foot / range) / f;
        let p = [along * c + right * s, along * s - right * c];
        let cut = polys.iter().any(|(poly, rect)| {
            p[0] >= rect[0]
                && p[0] <= rect[2]
                && p[1] >= rect[1]
                && p[1] <= rect[3]
                && contains(poly, p)
        });
        let value = if p[0].abs() > half || p[1].abs() > half {
            85
        } else if cut || (!cover_hole && p[0].hypot(p[1]) < hole_r) {
            30
        } else {
            205 + (x / 34) as u8
        };
        Luma([value])
    })
}

#[test]
fn obscured_corner_needs_redundant_side_matches() {
    let view = render(1.05, &["bottom_left"], false);
    let frame = analyze(&encode(&view)).unwrap();
    assert!(frame.marks.len() >= 5, "marks={}", frame.marks.len());
    // Known 5 mm offset (3, -4) scaled by the plate width.
    let half = board::model().half;
    let got = measure(Observations::Contact {
        point: [
            frame.origin[0] + 3. / (2. * half),
            frame.origin[1] + 4. / (2. * half),
        ],
        origin: frame.origin,
    })
    .unwrap();
    assert!((got.delta[0] - 3.).abs() < 0.15 && (got.delta[1] + 4.).abs() < 0.15);
    assert!((got.delta[0].hypot(got.delta[1]) - 5.).abs() < 0.15);
}

#[test]
fn large_manual_offset_is_valid() {
    // The calibration board covers a much larger area than the old 15 mm
    // guard. A pressed tip can legitimately be 23–37 mm from the origin.
    let span = 2. * board::model().half;
    let got = measure(Observations::Contact {
        point: [0.5 + 37. / span, 0.5 - 23. / span],
        origin: [0.5, 0.5],
    })
    .unwrap();
    assert!((got.delta[0] - 37.).abs() < 1e-9);
    assert!((got.delta[1] - 23.).abs() < 1e-9);
}

#[test]
fn reject_unverifiable_images() {
    // Hiding both asymmetric corners and all side circles leaves no valid fit.
    let missing = render(
        0.1,
        &[
            "top_left",
            "top_right",
            "bottom_left",
            "bottom_right",
        ],
        false,
    );
    assert!(analyze(&encode(&missing)).is_err());
    // A covered center bore must not reject the photo: the locator holes
    // still fix the origin, flagged as inferred rather than verified.
    let hidden = render(0.1, &[], true);
    let frame = analyze(&encode(&hidden)).unwrap();
    assert!(!frame.origin_verified);
    assert!(frame.contact.is_none());
    let mirrored = image::imageops::flip_horizontal(&render(0.1, &[], false));
    assert!(analyze(&encode(&mirrored)).is_err());
    assert!(analyze(&encode(&GrayImage::new(512, 512))).is_err());
    assert!(analyze("bad").is_err());
    assert!(measure(Observations::Contact {
        point: [f64::NAN, 0.],
        origin: [0.5, 0.5]
    })
    .is_err());
}

#[test]
fn v6_plate_resolves_corners_and_bore() {
    let design: serde_json::Value =
        serde_json::from_str(include_str!("../../../calibration-vision/v6_geometry.json")).unwrap();
    let hole_r = design["center_hole"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let [x, y]: Point = serde_json::from_value(p.clone()).unwrap();
            x.hypot(y)
        })
        .fold(0., f64::max);
    assert!(hole_r > 4., "V6 enlarged center bore");
    assert_eq!(design["corner_marks"].as_array().unwrap().len(), 4);
    assert_eq!(design["edge_marks"].as_array().unwrap().len(), 6);
    assert_eq!(design["ruler_cuts"].as_array().unwrap().len(), 66);
    assert_eq!(design["window_cuts"].as_array().unwrap().len(), 0);
    // A clean plate still resolves its locator marks and bore.
    let view = render(0.35, &[], false);
    let frame = analyze(&encode(&view)).unwrap();
    assert!(frame.marks.len() >= 6, "marks={}", frame.marks.len());
    assert_eq!(frame.outline.len(), 1 + 4 + 6);
    assert!(frame.confidence > 0.5, "confidence={}", frame.confidence);
}
