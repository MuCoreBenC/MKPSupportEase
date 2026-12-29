//! Convert user-picked points on the board into XY offsets. No automatic
//! shaft or tip detection: the operator selects the tip, the code computes.
use super::{board, Axis, Issue, Point};

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn length([x, y]: Point) -> f64 {
    x.hypot(y)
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
