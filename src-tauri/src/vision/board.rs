//! Locate the asymmetric locator cutouts and fit a homography. Two corner
//! marks plus two side circles form the base quadruple; the remaining side
//! circles must corroborate the fit before it is accepted.
use super::{Issue, Point};
use image::GrayImage;
use serde::Deserialize;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct Design {
    outer: Vec<Point>,
    center_hole: Vec<Point>,
    corner_marks: Vec<(String, Vec<Point>)>,
    edge_marks: Vec<(String, Vec<Point>)>,
}

pub(super) struct Board {
    pub map: Map,
    pub hole: Point,
    pub hole_verified: bool,
    pub marks: Vec<Point>,
}

struct Template {
    polygon: Vec<Point>,
    center: Point,
    area: f64,
    probes: Vec<(Point, bool)>,
    /// Same probe grid, but membership tested against the horizontal mirror of
    /// the polygon. Comparing the two scores rejects mirrored photographs.
    mirror_probes: Vec<(Point, bool)>,
}

pub(super) struct Model {
    pub half: f64,
    pub radius: f64,
    corners: Vec<Template>,
    sides: Vec<Template>,
}

fn contains(poly: &[Point], [x, y]: Point) -> bool {
    let mut hit = false;
    for (&[a, b], &[c, d]) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (b > y) != (d > y) && x < (c - a) * (y - b) / (d - b) + a {
            hit = !hit;
        }
    }
    hit
}

fn mass(p: &[Point]) -> (Point, f64) {
    let (mut x, mut y, mut area) = (0., 0., 0.);
    for (&[a, b], &[c, d]) in p.iter().zip(p.iter().cycle().skip(1)) {
        let cross = a * d - b * c;
        area += cross;
        x += (a + c) * cross;
        y += (b + d) * cross;
    }
    ([x / (3. * area), y / (3. * area)], area.abs() / 2.)
}

impl Template {
    fn new((_, polygon): (String, Vec<Point>)) -> Self {
        // CAD positions are bounding-box centers. Match the area centroid
        // instead, accounting for the asymmetric notch and the triangle.
        let (center, area) = mass(&polygon);
        let mirror: Vec<Point> = polygon
            .iter()
            .map(|&[x, y]| [2. * center[0] - x, y])
            .collect();
        let mut probes = Vec::new();
        let mut mirror_probes = Vec::new();
        for i in -18..=18 {
            for j in -18..=18 {
                let [x, y] = [center[0] + i as f64 * 0.8, center[1] + j as f64 * 0.8];
                probes.push(([x, y], contains(&polygon, [x, y])));
                mirror_probes.push(([x, y], contains(&mirror, [x, y])));
            }
        }
        Self {
            polygon,
            center,
            area,
            probes,
            mirror_probes,
        }
    }
}

pub(super) fn model() -> &'static Model {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        let design: Design =
            serde_json::from_str(include_str!("../../../calibration-vision/v6_geometry.json"))
                .expect("embedded V6 plate geometry");
        let mut corners: Vec<_> = design.corner_marks.into_iter().map(Template::new).collect();
        // Clockwise in image coordinates. Mirrored matches are never tried.
        corners.sort_by(|a, b| angle(a.center).total_cmp(&angle(b.center)));
        Model {
            half: design.outer.iter().map(|p| p[0]).fold(0., f64::max),
            radius: design.center_hole.iter().map(|p| p[0]).fold(0., f64::max),
            corners,
            sides: design.edge_marks.into_iter().map(Template::new).collect(),
        }
    })
}

fn angle([x, y]: Point) -> f64 {
    (-y).atan2(x)
}

fn sorted_group(mut quad: [&Template; 4]) -> [&Template; 4] {
    quad.sort_by(|x, y| angle(x.center).total_cmp(&angle(y.center)));
    quad
}

/// CAD (mm, +Y up) to photo pixels. h33 = 1 at the board origin.
#[derive(Clone, Copy)]
pub(super) struct Map(pub [f64; 8]);

impl Map {
    pub fn at(self, [x, y]: Point) -> Point {
        let [a, b, c, d, e, f, g, h] = self.0;
        let z = 1. + g * x + h * y;
        [(a * x + b * y + c) / z, (d * x + e * y + f) / z]
    }

    fn scale(self, [x, y]: Point) -> f64 {
        let [a, b, c, d, e, f, g, h] = self.0;
        (a * (e - f * h) - b * (d - f * g) + c * (d * h - e * g)).abs()
            / (1. + g * x + h * y).powi(3)
    }

    fn fit(pairs: &[(Point, Point)]) -> Option<Self> {
        let mut m = [[0.; 9]; 8];
        for (i, &([x, y], [u, v])) in pairs.iter().enumerate() {
            m[i * 2] = [x, y, 1., 0., 0., 0., -u * x, -u * y, u];
            m[i * 2 + 1] = [0., 0., 0., x, y, 1., -v * x, -v * y, v];
        }
        for k in 0..8 {
            let pivot = (k..8).max_by(|&i, &j| m[i][k].abs().total_cmp(&m[j][k].abs()))?;
            if m[pivot][k].abs() < 1e-8 {
                return None;
            }
            m.swap(k, pivot);
            let scale = m[k][k];
            for value in &mut m[k] {
                *value /= scale;
            }
            let row = m[k];
            for (i, other) in m.iter_mut().enumerate() {
                if i != k {
                    let factor = other[k];
                    for (a, b) in other.iter_mut().zip(row) {
                        *a -= factor * b;
                    }
                }
            }
        }
        let map = Self(m.map(|r| r[8]));
        let [a, b, c, d, e, f, g, h] = map.0;
        let det = (a - c * g) * (e - f * h) - (b - c * h) * (d - f * g);
        let stretch =
            (a - c * g).powi(2) + (b - c * h).powi(2) + (d - f * g).powi(2) + (e - f * h).powi(2);
        // Require enough pixels/mm on both axes and no horizon on the plate.
        (det < -6. && stretch < -3.15 * det && (g.abs() + h.abs()) * model().half < 0.49)
            .then_some(map)
    }
}

#[derive(Clone, Copy)]
struct Blob {
    id: u32,
    center: Point,
    area: f64,
}

struct Mask {
    width: usize,
    height: usize,
    ids: Vec<u32>,
    blobs: Vec<Blob>,
}

/// Parameters controlling mask separation and template matching. Exposed so
/// a difficult photo can be tuned manually; automatic recognition walks a
/// conservative-to-relaxed ladder of these.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tune {
    pub contrast: i32,    // local threshold for dark/bright holes
    pub recall: f64,      // minimum fraction of template interior covered
    pub spill: f64,       // maximum fraction of template exterior covered
    pub mirror: f64,      // mirror rejection margin
    pub area_lo: f64,     // blob/template area ratio lower bound
    pub area_hi: f64,     // blob/template area ratio upper bound
    pub min_marks: usize, // corroborating locator marks required
    pub min_score: f64,   // minimum template match score
}

impl Default for Tune {
    fn default() -> Self {
        Self {
            contrast: 22,
            recall: 0.58,
            spill: 0.20,
            mirror: 0.03,
            area_lo: 0.45,
            area_hi: 1.90,
            min_marks: 5,
            min_score: 0.72,
        }
    }
}

impl Tune {
    /// Conservative-to-relaxed ladder for automatic recognition. Later steps
    /// tolerate stronger shadows, blur and partial occlusion; every step keeps
    /// the mirror and ambiguity guards active.
    pub(super) const LADDER: [Tune; 3] = [
        Tune {
            contrast: 22,
            recall: 0.58,
            spill: 0.20,
            mirror: 0.03,
            area_lo: 0.45,
            area_hi: 1.90,
            min_marks: 5,
            min_score: 0.72,
        },
        Tune {
            contrast: 15,
            recall: 0.48,
            spill: 0.28,
            mirror: 0.03,
            area_lo: 0.35,
            area_hi: 2.30,
            min_marks: 7,
            min_score: 0.66,
        },
        Tune {
            contrast: 11,
            recall: 0.40,
            spill: 0.34,
            mirror: 0.04,
            area_lo: 0.28,
            area_hi: 2.70,
            min_marks: 7,
            min_score: 0.60,
        },
    ];
}

impl Mask {
    fn extract(gray: &GrayImage, dark: bool, local: bool, r_div: f64, contrast: i32) -> Self {
        let (w, h) = (gray.width() as usize, gray.height() as usize);
        let s = w + 1;
        let mut sum = vec![0u32; s * (h + 1)];
        for (y, row) in gray.as_raw().chunks(w).enumerate() {
            let mut total = 0;
            for (x, &v) in row.iter().enumerate() {
                total += u32::from(v);
                sum[(y + 1) * s + x + 1] = sum[y * s + x + 1] + total;
            }
        }
        let r = if local {
            (w.min(h) as f64 / r_div).max(8.) as usize
        } else {
            w.max(h)
        };
        let mut ids = vec![0; w * h];
        for (i, &v) in gray.as_raw().iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let (l, t, b, right) = (
                x.saturating_sub(r),
                y.saturating_sub(r),
                (y + r).min(h),
                (x + r).min(w),
            );
            let area = sum[b * s + right] + sum[t * s + l] - sum[t * s + right] - sum[b * s + l];
            let diff = v as i32 - (area / ((b - t) * (right - l)) as u32) as i32;
            if if dark {
                diff < -contrast
            } else {
                diff > contrast
            } {
                ids[i] = u32::MAX;
            }
        }
        let mut blobs = Vec::new();
        let mut queue = Vec::new();
        let mut id = 0;
        for seed in 0..ids.len() {
            if ids[seed] != u32::MAX {
                continue;
            }
            id += 1;
            ids[seed] = id;
            queue.push(seed);
            let (mut sx, mut sy, mut n) = (0u64, 0u64, 0usize);
            let (mut xx, mut xy, mut yy) = (0., 0., 0.);
            let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
            while let Some(i) = queue.pop() {
                let (x, y) = (i % w, i / w);
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                sx += x as u64;
                sy += y as u64;
                n += 1;
                xx += (x * x) as f64;
                xy += (x * y) as f64;
                yy += (y * y) as f64;
                for j in [i.wrapping_sub(w), i + w, i.wrapping_sub(1), i + 1] {
                    if ids.get(j) == Some(&u32::MAX) {
                        ids[j] = id;
                        queue.push(j);
                    }
                }
            }
            // Long ruler slots can have square image bounds when rotated.
            let u = xx - (sx as f64).powi(2) / n as f64;
            let v = yy - (sy as f64).powi(2) / n as f64;
            let uv = xy - sx as f64 * sy as f64 / n as f64;
            if u * v - uv * uv < 0.077 * (u + v).powi(2) {
                continue;
            }
            let (a, b) = (x1 - x0 + 1, y1 - y0 + 1);
            if x0 > 0
                && y0 > 0
                && x1 + 1 < w
                && y1 + 1 < h
                && n >= 140
                && n < w * h / 12
                && a.min(b) >= 12
                && a.max(b) < 3 * a.min(b)
                && n * 4 > a * b
            {
                blobs.push(Blob {
                    id,
                    center: [sx as f64 / n as f64, sy as f64 / n as f64],
                    area: n as f64,
                });
            }
        }
        Self {
            width: w,
            height: h,
            ids,
            blobs,
        }
    }

    /// Coverage of the template interior plus spurious spill outside it.
    /// Partial occlusion lowers recall but does not inflate the outside area,
    /// whereas a wrong or merged blob spills outside and is rejected.
    fn score(&self, map: Map, probes: &[(Point, bool)], blob: Blob) -> (f64, f64) {
        let mut inside = 0;
        let mut hit_inside = 0;
        let mut outside = 0;
        let mut hit_outside = 0;
        for &(p, is_inside) in probes {
            let [x, y] = map.at(p).map(f64::round);
            let hit = x >= 0.
                && y >= 0.
                && x < self.width as f64
                && y < self.height as f64
                && self.ids[y as usize * self.width + x as usize] == blob.id;
            if is_inside {
                inside += 1;
                hit_inside += usize::from(hit);
            } else {
                outside += 1;
                hit_outside += usize::from(hit);
            }
        }
        (
            hit_inside as f64 / inside as f64,
            hit_outside as f64 / outside as f64,
        )
    }
}

#[derive(Clone)]
struct Fit {
    map: Map,
    marks: Vec<Point>,
    score: f64,
}

fn verify(
    mask: &Mask,
    templates: [&Template; 4],
    blobs: [Blob; 4],
    replace: bool,
    tune: Tune,
) -> Option<Fit> {
    let mut pairs = std::array::from_fn::<_, 4, _>(|i| (templates[i].center, blobs[i].center));
    let mut map = Map::fit(&pairs)?;
    for (t, b) in templates.iter().zip(blobs) {
        if !(tune.area_lo..tune.area_hi).contains(&(b.area / (t.area * map.scale(t.center)))) {
            return None;
        }
    }
    // Projection and centroid do not commute. Remove projected centroid bias.
    for ((t, b), pair) in templates.iter().zip(blobs).zip(&mut pairs) {
        let polygon: Vec<_> = t.polygon.iter().map(|&p| map.at(p)).collect();
        let centroid = mass(&polygon).0;
        let exact = map.at(t.center);
        pair.1 = [
            b.center[0] + exact[0] - centroid[0],
            b.center[1] + exact[1] - centroid[1],
        ];
    }
    map = Map::fit(&pairs)?;
    let mut marks = Vec::new();
    let mut score = 1.;
    for (t, b) in templates.iter().zip(blobs) {
        let (recall, spill) = mask.score(map, &t.probes, b);
        if recall < tune.recall || spill > tune.spill {
            return None;
        }
        let real = recall - 0.45 * spill;
        let (mr, ms) = mask.score(map, &t.mirror_probes, b);
        let mirror = mr - 0.45 * ms;
        // Only reject clearly mirrored plates: the mirrored outline fits better
        // than the real one. Real oblique shots keep real >= mirror.
        if mirror > real + tune.mirror {
            return None;
        }
        score = f64::min(score, real);
        marks.push(t.center);
    }
    let extra_recall = (tune.recall - 0.06).max(0.38);
    let extra_spill = tune.spill + 0.02;
    for t in model().corners.iter().chain(model().sides.iter()) {
        if marks.contains(&t.center) {
            continue;
        }
        let [x, y] = map.at(t.center);
        if mask.blobs.iter().any(|&b| {
            let delta = (b.center[0] - x).hypot(b.center[1] - y);
            let (recall, spill) = mask.score(map, &t.probes, b);
            delta < map.scale(t.center).sqrt() * 1.15
                && recall > extra_recall
                && spill < extra_spill
        }) {
            marks.push(t.center);
        }
    }
    if marks.len() < tune.min_marks
        || (marks.len() == tune.min_marks && score < tune.min_score)
        || (replace && score < tune.min_score + 0.06)
    {
        return None;
    }
    Some(Fit { map, marks, score })
}

fn search(
    mask: &Mask,
    best: &mut Option<Fit>,
    tune: Tune,
    deadline: Option<Instant>,
) -> Result<(), Issue> {
    let all = &mask.blobs;
    // A hand-held photo often contains many contours from the toolhead and
    // background. Keep the largest plausible locator blobs for the expensive
    // four-point search instead of rejecting the whole photo as clutter. The
    // full mask remains available to `verify` for side-mark checks.
    let mut ranked = all.clone();
    if ranked.len() > 22 {
        ranked.sort_by(|a, b| b.area.total_cmp(&a.area));
        ranked.truncate(22);
    }
    let candidates = if ranked.len() < all.len() {
        &ranked
    } else {
        all
    };
    let m = model();
    // The four asymmetric corners anchor orientation. Try that base quadruple
    // first and stop early on a strong, complete match; only fall back to
    // corner-replacement groups when no such match exists.
    let base: [&Template; 4] = [&m.corners[0], &m.corners[1], &m.corners[2], &m.corners[3]];
    let mut replacements: Vec<[&Template; 4]> = Vec::new();
    for (i, corner) in m.corners.iter().enumerate() {
        for side in &m.sides {
            let [x, y] = side.center;
            let [u, v] = corner.center;
            if x * u + y * v > 0. {
                let mut quad = base;
                quad[i] = side;
                replacements.push(sorted_group(quad));
            }
        }
    }
    let base = sorted_group(base);
    let consider = |best: &mut Option<Fit>, fit: Fit| -> Result<bool, Issue> {
        let strong = fit.score >= 0.84 && fit.marks.len() >= 8;
        if let Some(prior) = best {
            if (prior.score - fit.score).abs() < 0.08 {
                if prior.marks.len() >= fit.marks.len() {
                    return Ok(false);
                }
            } else if prior.score >= fit.score {
                return Ok(false);
            }
            // Only two equally credible placements are a real ambiguity; a
            // weak accidental fit is not.
            if prior.score > 0.75
                && fit.score > 0.75
                && (prior.score - fit.score).abs() < 0.08
                && prior.marks.len() == fit.marks.len()
                && m.corners.iter().any(|t| {
                    let [u, v] = prior.map.at(t.center);
                    let [x, y] = fit.map.at(t.center);
                    (x - u).hypot(y - v) > 2. * fit.map.scale(t.center).sqrt()
                })
            {
                return Err(Issue::Ambiguous);
            }
        }
        *best = Some(fit);
        Ok(strong)
    };
    'quads: for (i, &a) in candidates.iter().enumerate() {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            break 'quads;
        }
        for (j, &b) in candidates.iter().enumerate().skip(i + 1) {
            for (k, &c) in candidates.iter().enumerate().skip(j + 1) {
                for &d in &candidates[k + 1..] {
                    let mut blobs = [a, b, c, d];
                    let mid = blobs.iter().fold([0., 0.], |[x, y], b| {
                        [x + b.center[0] * 0.25, y + b.center[1] * 0.25]
                    });
                    blobs.sort_by(|a, b| {
                        let dir = |v: &Blob| (v.center[1] - mid[1]).atan2(v.center[0] - mid[0]);
                        dir(a).total_cmp(&dir(b))
                    });
                    let p = blobs.map(|b| b.center);
                    let area = mass(&p).1;
                    if area < 1800.
                        || blobs
                            .iter()
                            .any(|b| !(0.0008..0.45).contains(&(b.area / area)))
                    {
                        continue;
                    }
                    for _ in 0..4 {
                        blobs.rotate_left(1);
                        if let Some(fit) = verify(mask, base, blobs, false, tune) {
                            if consider(best, fit)? {
                                break 'quads;
                            }
                        }
                    }
                    if candidates.len() < 5 {
                        continue;
                    }
                    for group in &replacements {
                        for _ in 0..4 {
                            blobs.rotate_left(1);
                            if let Some(fit) = verify(mask, *group, blobs, true, tune) {
                                if consider(best, fit)? {
                                    break 'quads;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn sample(gray: &GrayImage, [x, y]: Point) -> f64 {
    let (w, h) = gray.dimensions();
    if !(0.0..w as f64 - 1.).contains(&x) || !(0.0..h as f64 - 1.).contains(&y) {
        return 0.;
    }
    let (i, j) = (x as u32, y as u32);
    let (dx, dy) = (x.fract(), y.fract());
    let row = |k| f64::from(gray[(i, k)][0]) * (1. - dx) + f64::from(gray[(i + 1, k)][0]) * dx;
    row(j) * (1. - dy) + row(j + 1) * dy
}

fn hole(gray: &GrayImage, map: Map) -> Option<Point> {
    // Opposite sectors must support the same circle with one contrast polarity.
    let radius = model().radius;
    let mut result = None;
    for polarity in [-1., 1.] {
        let mut edges = Vec::new();
        for i in 0..80 {
            let a = i as f64 * std::f64::consts::TAU / 80.;
            let (s, c) = a.sin_cos();
            let value = |r| sample(gray, map.at([r * c, r * s]));
            let mut peak = (0., 0.);
            for j in -12..=12 {
                let r = radius + j as f64 * 0.08;
                let diff = polarity * (value(r + 0.26) - value(r - 0.26));
                if diff > peak.0 {
                    peak = (diff, r);
                }
            }
            if peak.0 >= 32. {
                edges.push((i, c, s, peak.1));
            }
        }
        if edges.len() < 52 {
            continue;
        }
        let mut center = [0., 0.];
        for tol in [1.0, 0.42, 0.28] {
            let mut sum = [0.; 5];
            let mut bins = [0; 8];
            for &(i, x, y, r) in &edges {
                let (u, v) = (r * x - center[0], r * y - center[1]);
                let length = u.hypot(v);
                let err = length - radius;
                if err.abs() > tol {
                    continue;
                }
                let (a, b) = (u / length, v / length);
                sum[0] += a * a;
                sum[1] += a * b;
                sum[2] += b * b;
                sum[3] += a * err;
                sum[4] += b * err;
                bins[i / 10] += 1;
            }
            if bins.iter().sum::<i32>() < 52 || bins.iter().filter(|&&n| n >= 5).count() < 6 {
                break;
            }
            let [a, b, c, d, e] = sum;
            let det = a * c - b * b;
            if det < 1. {
                break;
            }
            center[0] += (c * d - b * e) / det;
            center[1] += (a * e - b * d) / det;
            if tol == 0.28 && center[0].hypot(center[1]) < 0.7 {
                if result.is_some() {
                    return None;
                }
                result = Some(center);
            }
        }
    }
    result
}

fn best_fit(
    gray: &GrayImage,
    tune: Tune,
    quick: bool,
    deadline: Option<Instant>,
) -> Result<(Option<Fit>, bool), Issue> {
    let mut fits = Vec::new();
    let mut clutter = false;
    // Real photos vary wildly in plate size and lighting. Several local window
    // scales keep a hole from merging with a shadow or splitting into fragments.
    // The mirror guard only needs a couple of scales to spot an equally strong
    // flipped placement, so skip the rest there.
    let configs: &[(bool, bool, f64)] = if quick {
        &[(true, true, 20.), (false, true, 20.)]
    } else {
        &[
            (true, true, 10.),
            (true, true, 20.),
            (true, true, 30.),
            (true, false, 10.),
            (false, true, 10.),
            (false, true, 20.),
            (false, true, 30.),
            (false, false, 10.),
        ]
    };
    for &(dark, local, r_div) in configs {
        let mask = Mask::extract(gray, dark, local, r_div, tune.contrast);
        let mut best = None;
        match search(&mask, &mut best, tune, deadline) {
            Err(Issue::Clutter) => clutter = true,
            Err(reason) => return Err(reason),
            Ok(()) => {}
        }
        if let Some(fit) = best {
            fits.push(fit);
        }
    }
    let fit = fits
        .iter()
        .max_by(|a, b| {
            a.score
                .total_cmp(&b.score)
                .then_with(|| a.marks.len().cmp(&b.marks.len()))
        })
        .cloned();
    if let Some(fit) = &fit {
        // Independent window scales must agree on where the plate is. Count
        // how many configs corroborate the winning placement; a single lucky
        // match from one threshold is not enough to accept a real photo.
        let m = model();
        let agrees = |other: &Fit| {
            !m.corners.iter().any(|t| {
                let [u, v] = fit.map.at(t.center);
                let [x, y] = other.map.at(t.center);
                (x - u).hypot(y - v) > 4. * fit.map.scale(t.center).sqrt()
            })
        };
        let mut corroborated = 0;
        for other in &fits {
            if other.score + 0.08 < fit.score || other.marks.len() + 1 < fit.marks.len() {
                continue;
            }
            if !agrees(other) {
                if !quick {
                    return Ok((None, clutter));
                }
            } else {
                corroborated += 1;
            }
        }
        if !quick && corroborated < 2 {
            return Ok((None, clutter));
        }
    }
    Ok((fit, clutter))
}

/// Mild contrast stretch / local equalization for shadows and uneven light.
/// Always available as a fallback variant, independent of overall brightness.
fn enhance(gray: &GrayImage, clip: f64) -> GrayImage {
    let (w, h) = (gray.width() as usize, gray.height() as usize);
    let raw = gray.as_raw();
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
            let x1 = ((gx + 1) * tw).min(w);
            let mut hist = [0u32; 256];
            for y in y0..y1 {
                for &v in &raw[y * w + x0..y * w + x1] {
                    hist[v as usize] += 1;
                }
            }
            let area = ((y1 - y0) * (x1 - x0)) as f64;
            let limit = clip * area / 256.;
            let mut excess = 0.;
            for c in &mut hist {
                if *c as f64 > limit {
                    excess += *c as f64 - limit;
                    *c = limit as u32;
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

/// Try one (image, tuning) combination: accept only if the mirror guard passes.
fn try_variant(
    gray: &GrayImage,
    tune: Tune,
    deadline: Option<Instant>,
) -> Result<Option<(Fit, GrayImage)>, Issue> {
    let (fit, _clutter) = best_fit(gray, tune, false, deadline)?;
    let Some(fit) = fit else {
        return Ok(None);
    };
    let flipped = image::imageops::flip_horizontal(gray);
    let (mirror, _) = best_fit(&flipped, tune, true, deadline)?;
    if let Some(m) = mirror {
        if m.score + 0.035 >= fit.score && m.marks.len() + 1 >= fit.marks.len() {
            return Err(Issue::Ambiguous);
        }
    }
    Ok(Some((fit, gray.clone())))
}

/// CAD polygons (mm) of the outer frame, corner cutouts and side circles, in
/// that order. Used to project alignment outlines back onto the photo.
pub(super) fn contours() -> Vec<Vec<Point>> {
    let design: Design =
        serde_json::from_str(include_str!("../../../calibration-vision/v6_geometry.json"))
            .expect("embedded V6 plate geometry");
    let mut out = vec![design.outer];
    out.extend(design.corner_marks.into_iter().map(|(_, p)| p));
    out.extend(design.edge_marks.into_iter().map(|(_, p)| p));
    out
}

pub(super) fn total_marks() -> usize {
    let m = model();
    m.corners.len() + m.sides.len()
}

/// Locate the board, optionally steering the parameter ladder. `None` walks
/// the automatic conservative-to-relaxed ladder; `Some(level)` starts at that
/// rung (0 = strict, 2 = most permissive) and includes the enhanced variants.
/// Hard cap per photo in automatic mode. A bad / off-target photo must not
/// monopolize a worker thread, especially when a whole batch is dropped in.
const TIME_BUDGET: Duration = Duration::from_secs(12);

pub(super) fn locate_tuned(gray: &GrayImage, level: Option<usize>) -> Result<Board, Issue> {
    let start = level.unwrap_or(0).min(Tune::LADDER.len() - 1);
    let deadline = level.is_none().then(|| Instant::now() + TIME_BUDGET);
    let mut last = Issue::Board;
    let mut clutter = false;
    // Each rung is tried on the original and on a contrast-enhanced copy; the
    // enhanced copy rescues shadowed / low-contrast photos without loosening
    // the geometric and mirror guards.
    for i in start..Tune::LADDER.len() {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            break;
        }
        let tune = Tune::LADDER[i];
        let mut variants = vec![(gray.clone(), tune)];
        if i >= 1 {
            variants.push((enhance(gray, 2.), tune));
        }
        if i >= 2 {
            variants.push((enhance(gray, 4.), tune));
        }
        for (img, tune) in variants {
            if deadline.is_some_and(|d| Instant::now() >= d) {
                break;
            }
            match try_variant(&img, tune, deadline) {
                Ok(Some((fit, _))) => {
                    let (hole, hole_verified) = match hole(gray, fit.map) {
                        Some(h) => (h, true),
                        None => ([0., 0.], false),
                    };
                    return Ok(Board {
                        map: fit.map,
                        hole,
                        hole_verified,
                        marks: fit.marks,
                    });
                }
                Ok(None) => {}
                Err(Issue::Clutter) => clutter = true,
                Err(Issue::Ambiguous) => last = Issue::Ambiguous,
                Err(e) => return Err(e),
            }
        }
    }
    Err(if clutter { Issue::Clutter } else { last })
}
