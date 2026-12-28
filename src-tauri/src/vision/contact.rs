//! A small, isolated, round end face or witness mark is only a candidate.
//! A photo cannot establish coplanarity, so the operator must also confirm it.
use super::{board, Point, SIDE};
use image::GrayImage;

pub(super) fn detect(view: &GrayImage, origin: Point) -> Option<Point> {
    let ppm = SIDE as f64 / (2. * board::model().half);
    let half = (18. * ppm) as usize;
    let size = 2 * half;
    let start = SIDE as usize / 2 - half;
    let mut samples = Vec::with_capacity(size * size);
    for y in start..start + size {
        for x in start..start + size {
            samples.push(view[(x as u32, y as u32)][0]);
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
            let (mut x, mut y) = (0., 0.);
            while let Some(i) = stack.pop() {
                let (a, b) = (i % size, i / size);
                x += a as f64;
                y += b as f64;
                group.push([a as f64, b as f64]);
                for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(size), i + size] {
                    if mask.get(j) == Some(&true) {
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
            let center = [x / n, y / n];
            let point = center.map(|v| (v + start as f64 + 0.5) / SIDE as f64);
            if (point[0] - origin[0]).hypot(point[1] - origin[1]) * SIDE as f64 > 15. * ppm {
                continue;
            }
            // A filled disk minimizes the normalized second moment. Reject
            // thin ruler slots, rings, shafts, shadows merging into the rim.
            let moment = group
                .iter()
                .map(|[a, b]| (a - center[0]).powi(2) + (b - center[1]).powi(2))
                .sum::<f64>();
            if 2. * moment / (n * radius * radius) > 1.10 {
                continue;
            }
            let mut strong = 0;
            let read = |r: f64, c: f64, s: f64| {
                board::sample(
                    view,
                    [
                        center[0] + start as f64 + r * c,
                        center[1] + start as f64 + r * s,
                    ],
                )
            };
            for k in 0..24 {
                let (s, c) = (std::f64::consts::TAU * k as f64 / 24.).sin_cos();
                let diff = read(radius + 1.4, c, s) - read(radius * 0.45, c, s);
                if (if dark { diff } else { -diff }) > 38. {
                    strong += 1;
                }
            }
            if strong < 20 {
                continue;
            }
            if let Some(other) = result {
                if (other[0] - point[0]).hypot(other[1] - point[1]) * SIDE as f64 > 1.5 {
                    return None;
                }
            }
            result = Some(point);
        }
    }
    result
}
