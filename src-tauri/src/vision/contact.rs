//! An isolated small round witness mark is only a candidate contact point.
//! The operator normally picks the visible tip directly on the rectified
//! preview; this detector merely offers an optional automatic hint.
use super::{board, Point};
use image::GrayImage;

/// Full-resolution round-mark hint. `map` maps CAD mm to `gray` pixels.
pub(super) fn detect(gray: &GrayImage, map: board::Map, origin: Point) -> Option<Point> {
    let ppm = map.0[0].hypot(map.0[1]); // px per mm at the origin
    let tip = dot(gray, map, origin, ppm)?;
    // Convert the CAD point back to normalized preview coordinates.
    Some([
        (1. + tip[0] / board::model().half) * 0.5,
        (1. - tip[1] / board::model().half) * 0.5,
    ])
}

/// Isolated round witness mark (e.g. a printed dot at the contact point).
fn dot(gray: &GrayImage, map: board::Map, origin: Point, ppm: f64) -> Option<Point> {
    let center = map.at(origin);
    let half = (18. * ppm) as i32;
    let (w, h) = gray.dimensions();
    let x0 = (center[0].round() as i32 - half).max(0);
    let y0 = (center[1].round() as i32 - half).max(0);
    let x1 = (center[0].round() as i32 + half).min(w as i32 - 1);
    let y1 = (center[1].round() as i32 + half).min(h as i32 - 1);
    let size = (x1 - x0 + 1) as usize;
    let mut samples = Vec::with_capacity(size * (y1 - y0 + 1) as usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            samples.push(gray[(x as u32, y as u32)][0]);
        }
    }
    let lo = *samples.iter().min()? as f64;
    let hi = *samples.iter().max()? as f64;
    if hi - lo < 65. {
        return None;
    }
    let mut result: Option<Point> = None;
    for dark in [true, false] {
        let mut mask: Vec<_> = samples
            .iter()
            .map(|&v| (f64::from(v) < (lo + hi) * 0.5) == dark)
            .collect();
        let mut stack = vec![];
        let mut group = vec![];
        for seed in 0..mask.len() {
            if !mask[seed] {
                continue;
            }
            stack.push(seed);
            mask[seed] = false;
            group.clear();
            let (mut sx, mut sy) = (0., 0.);
            while let Some(i) = stack.pop() {
                let (a, b) = (i % size, i / size);
                sx += a as f64;
                sy += b as f64;
                group.push([a as f64, b as f64]);
                for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(size), i + size] {
                    if j < mask.len() && mask[j] {
                        mask[j] = false;
                        stack.push(j);
                    }
                }
            }
            let n = group.len() as f64;
            let radius = (n / std::f64::consts::PI).sqrt();
            if !(1.7..=1.65 * ppm).contains(&radius) {
                continue;
            }
            let c = [sx / n + x0 as f64, sy / n + y0 as f64];
            let cad = map_inverse(map, c, origin);
            if cad[0].hypot(cad[1]) > 15. {
                continue;
            }
            let moment = group
                .iter()
                .map(|[a, b]| (a - sx / n).powi(2) + (b - sy / n).powi(2))
                .sum::<f64>();
            if 2. * moment / (n * radius * radius) > 1.10 {
                continue;
            }
            let mut strong = 0;
            for k in 0..24 {
                let (sn, cs) = (std::f64::consts::TAU * k as f64 / 24.).sin_cos();
                let outer =
                    board::sample(gray, [c[0] + (radius + 2.) * cs, c[1] + (radius + 2.) * sn]);
                let inner =
                    board::sample(gray, [c[0] + radius * 0.45 * cs, c[1] + radius * 0.45 * sn]);
                if (if dark { outer - inner } else { inner - outer }) > 38. {
                    strong += 1;
                }
            }
            if strong < 20 {
                continue;
            }
            if let Some(other) = result {
                if (other[0] - cad[0]).hypot(other[1] - cad[1]) > 1.5 / ppm {
                    return None;
                }
            }
            result = Some(cad);
        }
    }
    result
}

fn map_inverse(map: board::Map, [x, y]: Point, origin: Point) -> Point {
    // Solving the projective map numerically around the origin is enough for
    // the small +/-15 mm window; two Newton steps on the homography.
    let [a, b, c, d, e, f, g, h] = map.0;
    let mut p = [0., 0.];
    for _ in 0..12 {
        let z = 1. + g * p[0] + h * p[1];
        let u = (a * p[0] + b * p[1] + c) / z;
        let v = (d * p[0] + e * p[1] + f) / z;
        let du = (a - u * g) / z;
        let dv = (e - v * h) / z;
        let db = (b - u * h) / z;
        let da = (d - v * g) / z;
        let det = du * dv - db * da;
        if det.abs() < 1e-9 {
            return origin;
        }
        p[0] += (dv * (x - u) - db * (y - v)) / det;
        p[1] += (-da * (x - u) + du * (y - v)) / det;
    }
    p
}
