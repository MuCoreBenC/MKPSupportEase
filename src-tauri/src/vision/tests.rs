use super::*;
use image::Luma;
use std::f64::consts::TAU;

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

// Ray-cast a board and a vertical cylinder, using an independent camera.
// The cylinder has no point at z=0 and its lower rim is at a different
// height in each view. The true XY is never sent to the detector.
fn render(angle: f64, height: Option<f64>, hidden: &[&str], cover_hole: bool) -> GrayImage {
    let design: serde_json::Value =
        serde_json::from_str(include_str!("../../../calibration-vision/v6_geometry.json")).unwrap();
    let mut polys = vec![];
    // The large back window and ruler slots are omitted here: the
    // shaft-intersection test isolates the algorithm on a clean plate, while
    // real photos handle known cutouts through the adaptive mask in
    // axis::detect (only dark voids are masked).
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
    let (z, foot, f) = (148f64, 100f64, 980f64);
    let range = z.hypot(foot);
    let camera = [-c * foot, -s * foot];
    let offset = [1.25, -0.75];
    let image = GrayImage::from_fn(1100, 1100, |x, y| {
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
        let mut value = if p[0].abs() > 60. || p[1].abs() > 60. {
            85
        } else if cut || (!cover_hole && p[0].hypot(p[1]) < hole_r) {
            30
        } else {
            205 + (x / 34) as u8
        };
        if let Some(bottom) = height {
            let (a, b) = (camera[0] - p[0], camera[1] - p[1]);
            let (dx, dy) = (p[0] - offset[0], p[1] - offset[1]);
            let t = (-(dx * a + dy * b) / (a * a + b * b)).clamp(bottom / z, (bottom + 33.) / z);
            if (dx + t * a).hypot(dy + t * b) < 2.5 {
                value = 45;
            }
        }
        Luma([value])
    });
    image::imageops::blur(&image, 0.8)
}

#[test]
fn suspended_shaft_different_heights_and_views() {
    let mut axes = vec![];
    for (i, z) in [11., 15., 19.].into_iter().enumerate() {
        let image = render(TAU * i as f64 / 3. + 0.23, Some(z), &[], false);
        let frame = analyze(&encode(&image)).unwrap();
        assert!(frame.marks.len() >= 6);
        axes.push(frame.axis.unwrap_or_else(|| panic!("missing axis {i}")));
    }
    let got = measure(Observations::Shaft { axes: axes.clone() }).unwrap();
    assert!(
        (got.delta[0] - 1.25).abs() < 0.35 && (got.delta[1] + 0.75).abs() < 0.35,
        "{got:?}"
    );
    assert_eq!(got.compensation, got.delta.map(|v| -v));
    assert_eq!(
        measure(Observations::Shaft {
            axes: axes[..2].to_vec()
        })
        .unwrap_err(),
        Issue::Views
    );
    assert_eq!(
        measure(Observations::Shaft {
            axes: vec![axes[0].clone(); 3]
        })
        .unwrap_err(),
        Issue::Views
    );
    for side in &mut axes[0].sides {
        for p in side {
            p[1] += 0.04;
        }
    }
    assert_eq!(
        measure(Observations::Shaft { axes }).unwrap_err(),
        Issue::Inconsistent
    );
}

#[test]
fn obscured_corner_needs_redundant_side_matches() {
    let view = render(1.05, None, &["top_left"], false);
    let frame = analyze(&encode(&view)).unwrap();
    assert!(frame.marks.len() >= 6);
    assert!(frame.axis.is_none());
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
    // V5 corner/edge names; hiding all four corners leaves no valid fit.
    let missing = render(
        0.1,
        None,
        &["top_left", "top_right", "bottom_left", "bottom_right"],
        false,
    );
    assert!(analyze(&encode(&missing)).is_err());
    // A covered center bore must not reject the photo: the locator holes
    // still fix the origin, flagged as inferred rather than verified.
    let hidden = render(0.1, None, &[], true);
    let frame = analyze(&encode(&hidden)).unwrap();
    assert!(!frame.origin_verified);
    assert!(frame.contact.is_none());
    let mirrored = image::imageops::flip_horizontal(&render(0.1, None, &[], false));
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
    assert_eq!(design["edge_marks"].as_array().unwrap().len(), 4);
    assert_eq!(design["ruler_cuts"].as_array().unwrap().len(), 48);
    assert_eq!(design["window_cuts"].as_array().unwrap().len(), 1);
    // A clean V6 plate still resolves its corners and bore.
    let view = render(0.35, None, &[], false);
    let frame = analyze(&encode(&view)).unwrap();
    assert!(frame.marks.len() >= 6);
}
