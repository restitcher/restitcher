//! Paths and matrices, no embroidery.

use embroidery_intent::{Area, Point};
use svgtypes::{SimplePathSegment as S, SimplifyingPathParser};

#[derive(Clone, Copy)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub fn scale(x: f64, y: f64) -> Self {
        Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    /// `self` after `inner`.
    pub fn then(self, inner: Matrix) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, inner.0);
        Matrix([a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f])
    }
    pub fn apply(self, x: f64, y: f64) -> Point {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }
    /// How much lengths grow, on average over all directions.
    pub fn size(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Line(Point),
    Curve(Point, Point, Point),
}

impl Seg {
    pub fn end(&self) -> Point {
        match *self {
            Seg::Line(p) | Seg::Curve(_, _, p) => p,
        }
    }
}

/// One subpath.
#[derive(Clone, Debug)]
pub struct Path {
    pub start: Point,
    pub segs: Vec<Seg>,
    pub closed: bool,
}

pub fn parse(d: &str, m: Matrix) -> Result<Vec<Path>, String> {
    let mut out: Vec<Path> = vec![];
    let at = |x, y| m.apply(x, y);
    let mut last = [0.0, 0.0]; // in the file's own units
    let mut start = last;
    let mut fresh = true; // the next segment opens a new subpath
    for seg in SimplifyingPathParser::from(d) {
        let seg = seg.map_err(|e| format!("path data: {e}"))?;
        if fresh && !matches!(seg, S::MoveTo { .. } | S::ClosePath) {
            out.push(Path { start: at(last[0], last[1]), segs: vec![], closed: false });
            fresh = false;
        }
        let open = out.last_mut();
        match (seg, open) {
            (S::MoveTo { x, y }, _) => {
                start = [x, y];
                last = start;
                fresh = true;
            }
            (S::LineTo { x, y }, Some(p)) => {
                p.segs.push(Seg::Line(at(x, y)));
                last = [x, y];
            }
            (S::CurveTo { x1, y1, x2, y2, x, y }, Some(p)) => {
                p.segs.push(Seg::Curve(at(x1, y1), at(x2, y2), at(x, y)));
                last = [x, y];
            }
            (S::Quadratic { x1, y1, x, y }, Some(p)) => {
                let up = |a: f64, b: f64| a + (b - a) * 2.0 / 3.0;
                let (a, b) = (at(up(last[0], x1), up(last[1], y1)), at(up(x, x1), up(y, y1)));
                p.segs.push(Seg::Curve(a, b, at(x, y)));
                last = [x, y];
            }
            (S::ClosePath, Some(p)) => {
                p.closed = true;
                last = start;
                fresh = true;
            }
            _ => {}
        }
    }
    Ok(out)
}

pub fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4 + 0.0
}
pub fn round2(p: Point) -> Point {
    p.map(round)
}

impl Path {
    pub fn text(&self) -> String {
        let p = |p: &Point| format!("{},{}", round(p[0]), round(p[1]));
        let mut s = format!("M {}", p(&self.start));
        for seg in &self.segs {
            s += &match seg {
                Seg::Line(a) => format!(" L {}", p(a)),
                Seg::Curve(a, b, c) => format!(" C {} {} {}", p(a), p(b), p(c)),
            };
        }
        if self.closed { s + " Z" } else { s }
    }

    /// The points it is drawn with, without what lies between them.
    pub fn nodes(&self) -> Vec<Point> {
        let ends = self.segs.iter().map(Seg::end);
        std::iter::once(self.start).chain(ends).chain(self.closed.then_some(self.start)).map(round2).collect()
    }

    /// Drawn from the other end.
    pub fn reversed(&self) -> Path {
        let ends: Vec<Point> = std::iter::once(self.start).chain(self.segs.iter().map(Seg::end)).collect();
        let back = |(i, s): (usize, &Seg)| match *s {
            Seg::Line(_) => Seg::Line(ends[i]),
            Seg::Curve(a, b, _) => Seg::Curve(b, a, ends[i]),
        };
        Path { start: ends[ends.len() - 1], segs: self.segs.iter().enumerate().rev().map(back).collect(), closed: self.closed }
    }

    /// Every segment as a path of its own, also the one that closes it.
    pub fn pieces(&self) -> Vec<Path> {
        let mut from = self.start;
        let last = (self.closed && self.segs.last().is_some_and(|s| s.end() != self.start)).then_some(Seg::Line(self.start));
        let one = |s: Seg| Path { start: std::mem::replace(&mut from, s.end()), segs: vec![s], closed: false };
        self.segs.iter().copied().chain(last).map(one).collect()
    }

    /// The point at `t` of a path with one segment, from 0 to 1.
    pub fn at(&self, t: f64) -> Point {
        let (a, u) = (self.start, 1.0 - t);
        match self.segs.first() {
            Some(Seg::Line(b)) => [0, 1].map(|i| a[i] * u + b[i] * t),
            Some(Seg::Curve(b, c, d)) => {
                [0, 1].map(|i| u * u * u * a[i] + 3.0 * u * u * t * b[i] + 3.0 * u * t * t * c[i] + t * t * t * d[i])
            }
            None => a,
        }
    }

    pub fn points(&self) -> Vec<Point> {
        let mut out = vec![self.start];
        for seg in &self.segs {
            match *seg {
                Seg::Line(p) => out.push(p),
                Seg::Curve(b, c, d) => {
                    let a = *out.last().expect("starts with one");
                    for k in 1..=12 {
                        let (t, u) = (k as f64 / 12.0, 1.0 - k as f64 / 12.0);
                        out.push([0, 1].map(|i| {
                            u * u * u * a[i] + 3.0 * u * u * t * b[i] + 3.0 * u * t * t * c[i] + t * t * t * d[i]
                        }));
                    }
                }
            }
        }
        if self.closed {
            out.push(self.start);
        }
        out
    }
}

pub fn length(p: &[Point]) -> f64 {
    p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

/// Distance from a point to a line of points.
pub fn distance(a: Point, line: &[Point]) -> f64 {
    let to = |w: &[Point]| {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let v = [a[0] - w[0][0], a[1] - w[0][1]];
        let l = d[0] * d[0] + d[1] * d[1];
        let t = if l > 0.0 { ((v[0] * d[0] + v[1] * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
        (v[0] - t * d[0]).hypot(v[1] - t * d[1])
    };
    line.windows(2).map(to).fold(f64::MAX, f64::min)
}

/// Do two lines cross or touch? Files are full of rungs that end exactly on a rail, so a hair's width is close enough.
fn crosses(p: &[Point], q: &[Point]) -> bool {
    const TOUCH: f64 = 0.02;
    let ends = |a: &[Point], b: &[Point]| [a[0], a[a.len() - 1]].into_iter().any(|e| distance(e, b) < TOUCH);
    if ends(p, q) || ends(q, p) {
        return true;
    }
    let side = |a: Point, b: Point, c: Point| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    // A product of 0 is a line through a node of the other one, which counts; two pieces of the same line don't.
    p.windows(2).filter(|a| a[0] != a[1]).any(|a| {
        q.windows(2).filter(|b| b[0] != b[1]).any(|b| {
            let (s, t) = (side(a[0], a[1], b[0]), side(a[0], a[1], b[1]));
            let (u, v) = (side(b[0], b[1], a[0]), side(b[0], b[1], a[1]));
            s * t <= 0.0 && u * v <= 0.0 && (s != 0.0 || t != 0.0)
        })
    })
}

/// Which two subpaths are the rails? The pair that the others cross most often; if that is a draw, the longest pair.
/// Crossing one rail counts too: rungs may stop short of the other. Rails may touch each other: a satin can end in a point.
pub fn rails(points: &[Vec<Point>]) -> (usize, usize) {
    let n = points.len();
    let cross: Vec<Vec<bool>> = (0..n).map(|i| (0..n).map(|j| i != j && crosses(&points[i], &points[j])).collect()).collect();
    let mut best = ((0, 1), (0, -1.0));
    for i in 0..n {
        for j in i + 1..n {
            let others = (0..n).filter(|&k| k != i && k != j);
            let hits: usize = others.map(|k| cross[i][k] as usize + cross[j][k] as usize).sum();
            let score = (hits, length(&points[i]) + length(&points[j]));
            if score > best.1 {
                best = ((i, j), score);
            }
        }
    }
    best.0
}

/// The same line, a little longer at both ends.
pub fn longer(line: &[Point], by: f64) -> Vec<Point> {
    let n = line.len();
    let push = |end: Point, from: Point| {
        let l = (end[0] - from[0]).hypot(end[1] - from[1]).max(1e-9);
        [0, 1].map(|k| end[k] + (end[k] - from[k]) / l * by)
    };
    let mut out = line.to_vec();
    (out[0], out[n - 1]) = (push(line[0], line[1]), push(line[n - 1], line[n - 2]));
    out
}

pub fn touches(p: Point, line: &[Point]) -> bool {
    distance(p, line) < 0.02
}

/// How far along a line the place nearest to a point is.
pub fn along(p: Point, line: &[Point]) -> f64 {
    let (mut best, mut before) = ((f64::MAX, 0.0), 0.0);
    for w in line.windows(2) {
        let (d, l) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], length(w));
        let t = if l > 0.0 { (((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1]) / (l * l)).clamp(0.0, 1.0) } else { 0.0 };
        let off = (w[0][0] + t * d[0] - p[0]).hypot(w[0][1] + t * d[1] - p[1]);
        if off < best.0 - 1e-9 {
            best = (off, before + t * l);
        }
        before += l;
    }
    best.1
}

/// The point this far along a line.
pub fn at(mut far: f64, line: &[Point]) -> Point {
    for w in line.windows(2) {
        let l = length(w);
        if l > 0.0 && far <= l {
            return [0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * far / l);
        }
        far -= l;
    }
    line[line.len() - 1]
}

/// In a fan several rungs meet one rail at the same place. Ink/Stitch can't count the sections then and sews across the shape, so
/// they move a little apart along that rail. 0.05 mm is not enough for it, 0.1 mm is. Rungs that don't meet stay as they are. One right at the
/// end of a rail does the same there, so with `ends` it moves away from the end too.
pub fn apart(rungs: Vec<[Point; 2]>, rails: &[Vec<Point>], ends: bool) -> Vec<[Point; 2]> {
    const GAP: f64 = 0.12;
    let [a, b] = rails else { return rungs };
    let (rails, full) = ([a, b], [length(a), length(b)]);
    if full[0].min(full[1]) < GAP || !rungs.iter().all(|r| touches(r[0], a) && touches(r[1], b)) {
        return rungs;
    }
    let mut far: Vec<[f64; 2]> = rungs.iter().map(|r| [along(r[0], a), along(r[1], b)]).collect();
    far.sort_by(|p, q| (p[0] / full[0] + p[1] / full[1]).total_cmp(&(q[0] / full[0] + q[1] / full[1])));
    let at_end = |k: usize| ends && far.iter().any(|f| f[k] < 0.1 || f[k] > full[k] - 0.1);
    let crowded = [0, 1].map(|k| at_end(k) || far.windows(2).any(|w| (w[1][k] - w[0][k]).abs() < 0.1));
    if crowded == [false; 2] {
        return rungs;
    }
    // The first and last stitch run from end to end anyway.
    far.retain(|f| !(f[0] < GAP && f[1] < GAP || f[0] > full[0] - GAP && f[1] > full[1] - GAP));
    if far.is_empty() {
        if !ends {
            return rungs;
        }
        // Without any, some satins are sewn from point to point.
        far.push(full.map(|f| f / 2.0));
    }
    let n = far.len();
    for k in [0, 1].into_iter().filter(|&k| crowded[k]) {
        let gap = GAP.min(full[k] / (n + 1) as f64);
        for i in 0..n {
            far[i][k] = far[i][k].max(if i > 0 { far[i - 1][k] } else { 0.0 } + gap);
        }
        for i in (0..n).rev() {
            far[i][k] = far[i][k].min(if i + 1 < n { far[i + 1][k] } else { full[k] } - gap);
        }
    }
    far.into_iter().map(|f| [at(f[0], rails[0]), at(f[1], rails[1])]).collect()
}

/// With two rails and two rungs each line crosses two others, and Ink/Stitch takes the longest ones for the rails. If a rung is
/// longer than a rail, a third rung halfway between the two settles it. The stitches don't change: they are spread evenly there.
pub fn settled(mut rungs: Vec<[Point; 2]>, rails: &[Vec<Point>]) -> Vec<[Point; 2]> {
    let ([r, s], [a, b]) = (rungs.as_slice(), rails) else { return rungs };
    if length(r).max(length(s)) + 0.5 < length(a).min(length(b)) || ![r, s].iter().all(|r| touches(r[0], a) && touches(r[1], b)) {
        return rungs;
    }
    let half = |k: usize, rail: &[Point]| at((along(r[k], rail) + along(s[k], rail)) / 2.0, rail);
    let middle = [half(0, a), half(1, b)];
    rungs.insert(1, middle);
    rungs
}

/// A rung as the points where it meets the first and the second rail. Files draw rungs in either direction, and past the rails.
pub fn on_rails(rung: &[Point], a: &[Point], b: &[Point]) -> [Point; 2] {
    let line = longer(rung, 0.02);
    let meets = |rail: &[Point]| -> Vec<Point> {
        let mut out = vec![];
        for (p, q) in line.windows(2).map(|w| (w[0], w[1])) {
            for (r, s) in rail.windows(2).map(|w| (w[0], w[1])) {
                let (d, e, f) = ([q[0] - p[0], q[1] - p[1]], [s[0] - r[0], s[1] - r[1]], [r[0] - p[0], r[1] - p[1]]);
                let den = d[0] * e[1] - d[1] * e[0];
                let (t, u) = ((f[0] * e[1] - f[1] * e[0]) / den, (f[0] * d[1] - f[1] * d[0]) / den);
                if den != 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    out.push([p[0] + t * d[0], p[1] + t * d[1]]);
                }
            }
        }
        out
    };
    let (on_a, on_b) = (meets(a), meets(b));
    let pairs = on_a.iter().flat_map(|p| on_b.iter().map(|q| [*p, *q])).filter(|r| length(r) > 0.01);
    let (first, last) = (rung[0], rung[rung.len() - 1]);
    let swapped = distance(first, b) + distance(last, a) < distance(first, a) + distance(last, b);
    let as_drawn = if swapped { [last, first] } else { [first, last] };
    pairs.min_by(|r, s| length(r).total_cmp(&length(s))).unwrap_or(as_drawn) // stops short of a rail: as it is
}

pub fn inside(poly: &[Point], q: Point) -> bool {
    poly.windows(2).fold(false, |h, w| {
        let (a, b) = (w[0], w[1]);
        h ^ ((a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0])
    })
}

/// A point that is really inside, not on the edge: shapes in one path often share corners and edges.
fn inner_point(poly: &[Point]) -> Point {
    let mut ys: Vec<f64> = poly.iter().map(|p| p[1]).collect();
    ys.sort_by(f64::total_cmp);
    let gap = ys.windows(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
    let y = gap.map_or(poly[0][1], |g| (g[0] + g[1]) / 2.0);
    let mut xs: Vec<f64> = poly
        .windows(2)
        .filter(|w| (w[0][1] > y) != (w[1][1] > y))
        .map(|w| (w[1][0] - w[0][0]) * (y - w[0][1]) / (w[1][1] - w[0][1]) + w[0][0])
        .collect();
    xs.sort_by(f64::total_cmp);
    let widest = xs.as_chunks::<2>().0.iter().max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
    widest.map_or(poly[0], |x| [(x[0] + x[1]) / 2.0, y])
}

/// Sorts closed paths into areas with their own holes, by how deep they are nested.
pub fn areas(paths: &[Path]) -> Vec<Area> {
    let pts: Vec<Vec<Point>> = paths.iter().map(Path::points).collect();
    let middle: Vec<Point> = pts.iter().map(|p| inner_point(p)).collect();
    let size = |p: &[Point]| p.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs();
    let around: Vec<Vec<usize>> = (0..pts.len())
        .map(|i| (0..pts.len()).filter(|&j| j != i && size(&pts[j]) > size(&pts[i]) && inside(&pts[j], middle[i])).collect())
        .collect();
    let mut out: Vec<(usize, Area)> = vec![];
    for i in (0..pts.len()).filter(|&i| around[i].len().is_multiple_of(2)) {
        out.push((i, Area { outline: paths[i].text(), holes: vec![] }));
    }
    for i in (0..pts.len()).filter(|&i| around[i].len() % 2 == 1) {
        let host = out.iter_mut().filter(|(k, _)| around[i].contains(k)).max_by_key(|(k, _)| around[*k].len());
        if let Some((_, a)) = host {
            a.holes.push(paths[i].text());
        }
    }
    out.into_iter().map(|(_, a)| a).collect()
}

/// The lowest corner and the size of what these paths cover.
pub fn frame(paths: &[Path]) -> (Point, Point) {
    let all = || paths.iter().flat_map(Path::points);
    let low = [0, 1].map(|i| all().map(|p| p[i]).fold(f64::MAX, f64::min));
    (low, [0, 1].map(|i| (all().map(|p| p[i]).fold(f64::MIN, f64::max) - low[i]).max(1e-6)))
}
