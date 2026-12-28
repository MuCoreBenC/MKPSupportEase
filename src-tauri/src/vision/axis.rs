//! A vertical circular shaft has two silhouettes. After inverse projection onto
//! the board they are tangents from the camera foot to the XY cross section.
//! Their internal bisector contains the shaft XY, regardless of the tip height.
use super::{board, pixel, Axis, Issue, Point};
use image::GrayImage;

#[derive(Clone, Copy)]
struct Edge {
    x: f64,
    slope: f64,
    strength: f64,
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn length([x, y]: Point) -> f64 {
    x.hypot(y)
}

// Search the rectified strip along the increasing camera depth direction,
// given by the denominator of the homography. Flat views carry no height cue.
pub(super) fn detect(view: &GrayImage, map: board::Map, origin: Point) -> Option<Axis> {
    let [.., g, h] = map.0;
    let tilt = g.hypot(h);
    if tilt < 0.0007 {
        return None;
    }
    let along = [g / tilt, h / tilt];
    let across = [-along[1], along[0]];
    let point = |x: f64, y: f64| {
        [
            origin[0] + along[0] * y + across[0] * x,
            origin[1] + along[1] * y + across[1] * x,
        ]
    };
    let value = |x, y| {
        board::sample(
            view,
            pixel(point(x, y)).map(|v| v * view.width() as f64 - 0.5),
        )
    };
    // Ignore engraved slots and windows only where the photo really shows a
    // dark void; a bright plate surface there is still valid shaft evidence.
    let solid = |x: f64, y: f64| !board::in_cut(point(x, y)) || value(x, y) > 90.;
    // One row per 0.5 mm, columns at 0.125 mm. None marks a known engraved
    // cutout so its regular gaps do not break an otherwise continuous shaft edge.
    let gradients: Vec<Vec<Option<f64>>> = (0..66)
        .map(|i| {
            let y = 4. + i as f64 * 0.5;
            (-176..=176)
                .map(|j| {
                    let x = j as f64 / 8.;
                    if solid(x + 0.30, y) && solid(x - 0.30, y) {
                        Some(value(x + 0.30, y) - value(x - 0.30, y))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .collect();
    let mut candidates = Vec::new();
    for start in (0..=36).step_by(6) {
        let y0 = 4. + start as f64 * 0.5;
        let mut edges = Vec::new();
        for slope in -14..=14 {
            let slope = slope as f64 * 0.01;
            for col in -80..=80 {
                let x = col as f64 * 0.25;
                let mut sum = 0.;
                let mut count = 0;
                let mut valid = 0;
                for (i, row) in gradients[start..start + 30].iter().enumerate() {
                    let k = 176. + 8. * (x + slope * (i as f64 * 0.5 - 7.25));
                    let Some(v) = row[k.round() as usize] else {
                        continue;
                    };
                    valid += 1;
                    if v.abs() > 28. {
                        count += 1;
                    }
                    sum += v.clamp(-115., 115.);
                }
                if valid >= 20
                    && count as f64 >= 0.85 * valid as f64
                    && sum.abs() > valid as f64 * 38.
                {
                    edges.push(Edge {
                        x,
                        slope,
                        strength: sum / valid as f64,
                    });
                }
            }
        }
        edges.sort_by(|a, b| b.strength.abs().total_cmp(&a.strength.abs()));
        let mut selected: Vec<Edge> = Vec::new();
        for e in &edges {
            if selected.iter().all(|a| (a.x - e.x).abs() > 0.9) {
                selected.push(*e);
            }
        }
        let endpoints = |e: Edge| {
            [
                point(e.x - 7.25 * e.slope, y0),
                point(e.x + 7.25 * e.slope, y0 + 14.5),
            ]
        };
        for a in &selected {
            for b in &selected {
                if !(2.5..=24.).contains(&(b.x - a.x))
                    || a.strength * b.strength >= 0.
                    || !(-0.02..=0.24).contains(&(b.slope - a.slope))
                    || (a.slope + b.slope).abs() > 0.20
                {
                    continue;
                }
                let axis = Axis {
                    sides: [endpoints(*a).map(pixel), endpoints(*b).map(pixel)],
                    origin: pixel(origin),
                };
                let line = axis.line().ok()?;
                if line.d.abs() > 12. {
                    continue;
                }
                candidates.push((a.strength.abs().min(b.strength.abs()), axis, line));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (score, axis, best) = candidates.first()?;
    // Different offsets from equally plausible pairs indicate a tube, clamp
    // or several overlapping objects. Never select the one nearest zero.
    for (s, _, line) in &candidates {
        if *s >= score * 0.85 && ((line.d - best.d).abs() > 0.75 || dot(line.n, best.n) < 0.998) {
            return None;
        }
    }
    Some(axis.clone())
}

#[derive(Clone, Copy)]
struct Line {
    n: Point,
    d: f64,
    radius: f64,
}

pub(super) fn relative(point: Point, origin: Point) -> Result<Point, Issue> {
    if !point.into_iter().all(|v| (0.0..=1.).contains(&v))
        || !origin.into_iter().all(|v| (0.49..=0.51).contains(&v))
    {
        return Err(Issue::Outside);
    }
    let scale = 2. * board::model().half;
    Ok([
        (point[0] - origin[0]) * scale,
        (origin[1] - point[1]) * scale,
    ])
}

impl Axis {
    fn line(&self) -> Result<Line, Issue> {
        let side = |[a, b]: [Point; 2]| {
            let a = relative(a, self.origin)?;
            let b = relative(b, self.origin)?;
            let n = [a[1] - b[1], b[0] - a[0]];
            let len = length(n);
            if len < 14. {
                return Err(Issue::Axis);
            }
            let n = n.map(|v| v / len);
            Ok((n, dot(n, a)))
        };
        let (a, u) = side(self.sides[0])?;
        let (b, v) = side(self.sides[1])?;
        if dot(a, b) < 0.96 || !(1.5..=26.).contains(&(v - u)) {
            return Err(Issue::Axis);
        }
        let bisector = [a[0] + b[0], a[1] + b[1]];
        let k = length(bisector);
        Ok(Line {
            n: bisector.map(|t| t / k),
            d: (u + v) / k,
            radius: (v - u) / 2.,
        })
    }
}

fn intersect(lines: &[Line], skip: Option<usize>) -> Result<Point, Issue> {
    let (mut a, mut b, mut c, mut u, mut v) = (0., 0., 0., 0., 0.);
    for (i, line) in lines.iter().enumerate() {
        if skip == Some(i) {
            continue;
        }
        let [x, y] = line.n;
        a += x * x;
        b += x * y;
        c += y * y;
        u += x * line.d;
        v += y * line.d;
    }
    let det = a * c - b * b;
    // Condition number test, independent of the number of photos.
    if det < 0.055 * (a + c).powi(2) {
        return Err(Issue::Views);
    }
    Ok([(c * u - b * v) / det, (a * v - b * u) / det])
}

pub(super) fn combine(axes: &[Axis]) -> Result<Point, Issue> {
    if !(3..=16).contains(&axes.len()) {
        return Err(Issue::Views);
    }
    let lines = axes.iter().map(Axis::line).collect::<Result<Vec<_>, _>>()?;
    let fit = intersect(&lines, None)?;
    let radius = lines.iter().map(|l| l.radius).sum::<f64>() / lines.len() as f64;
    for (i, line) in lines.iter().enumerate() {
        if (line.radius - radius).abs() > 0.5 + 0.10 * radius
            || (dot(line.n, fit) - line.d).abs() > 0.45
        {
            return Err(Issue::Inconsistent);
        }
        let other = intersect(&lines, Some(i))?;
        if (other[0] - fit[0]).hypot(other[1] - fit[1]) > 0.65 {
            return Err(Issue::Inconsistent);
        }
    }
    Ok(fit)
}
