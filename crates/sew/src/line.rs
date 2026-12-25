//! Lines of points.

use embroidery_intent::Point;
use plugin_common::geometry::{parse, Matrix};

/// Points closer together than this are one needle point (mm).
pub const SHORTEST: f64 = 0.1;
/// A bend sharper than this gets a needle point, whatever the stitch length (degrees).
const CORNER: f64 = 40.0;

pub fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn mix(a: Point, b: Point, t: f64) -> Point {
    [0, 1].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// The first subpath as points, and whether it ends where it starts.
pub fn first_line(d: &str) -> Option<(Vec<Point>, bool)> {
    let path = parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()?;
    let mut points = path.points();
    points.dedup_by(|a, b| far(*a, *b) < 1e-9);
    (points.len() > 1).then(|| {
        let closed = path.closed || far(points[0], points[points.len() - 1]) < 0.02;
        (points, closed)
    })
}

/// How far along the line each of its points is.
pub fn lengths(line: &[Point]) -> Vec<f64> {
    let mut sum = 0.0;
    std::iter::once(0.0).chain(line.windows(2).map(|w| { sum += far(w[0], w[1]); sum })).collect()
}

/// The place this far along, with `lengths` of that line.
pub fn place(line: &[Point], along: &[f64], at: f64) -> Point {
    let k = along.partition_point(|l| *l < at).clamp(1, line.len() - 1);
    let long = along[k] - along[k - 1];
    if long <= 0.0 { line[k] } else { mix(line[k - 1], line[k], ((at - along[k - 1]) / long).clamp(0.0, 1.0)) }
}

/// Even steps from the first to the last point, none longer than `step`.
pub fn resample(line: &[Point], step: f64) -> Vec<Point> {
    let along = lengths(line);
    let full = along[along.len() - 1];
    let n = (full / step - 1e-6).ceil().clamp(1.0, 1e5) as usize;
    let mut out: Vec<Point> = (0..=n).map(|i| place(line, &along, full * i as f64 / n as f64)).collect();
    (out[0], out[n]) = (line[0], line[line.len() - 1]);
    out
}

/// Even steps from corner to corner.
pub fn follow(line: &[Point], step: f64) -> Vec<Point> {
    let mut out = vec![line[0]];
    let mut from = 0;
    for i in 1..line.len() {
        let corner = line.get(i + 1).is_none_or(|next| {
            let (u, v) = ([0, 1].map(|k| line[i][k] - line[i - 1][k]), [0, 1].map(|k| next[k] - line[i][k]));
            (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs() > CORNER.to_radians()
        });
        if corner {
            out.extend(&resample(&line[from..=i], step)[1..]);
            from = i;
        }
    }
    out
}
