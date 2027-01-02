//! The two sides of a satin, point by point. In the format both sides are walked evenly between the lines across. Bold Bobbin always,
//! and Ink/Stitch when there are no lines across, sew from the first point of one side to the first of the other, second to
//! second, and so on.

use embroidery_intent::Point;
use crate::geometry::{along, at, length, Path, Seg};

pub type Lines = Vec<[Point; 2]>;

/// Closer than this, two points are the same place.
const SAME: f64 = 0.05;

fn mix(a: Point, b: Point, t: f64) -> Point {
    [0, 1].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// A side as its pieces between two points, and how far along each one starts.
struct Side {
    pieces: Vec<Path>,
    starts: Vec<f64>,
}

impl Side {
    fn new(p: &Path) -> Side {
        let mut starts = vec![0.0];
        let pieces = p.pieces();
        for q in &pieces {
            starts.push(starts[starts.len() - 1] + length(&q.points()));
        }
        Side { pieces, starts }
    }

    fn full(&self) -> f64 {
        self.starts[self.starts.len() - 1]
    }

    /// How far along a piece in its own measure, 0 to 1.
    fn inside(&self, k: usize, far: f64) -> f64 {
        let points = self.pieces[k].points();
        let (mut left, n) = (far - self.starts[k], (points.len() - 1) as f64);
        for (i, w) in points.windows(2).enumerate() {
            let l = length(w);
            if left <= l && l > 0.0 {
                return (i as f64 + (left / l).max(0.0)) / n;
            }
            left -= l;
        }
        1.0
    }

    /// From one place to another. At most one of its own points may lie in between, and then right at an end.
    fn part(&self, from: f64, to: f64) -> (Point, Seg) {
        let middle = (from + to) / 2.0;
        let k = (0..self.pieces.len()).rfind(|&k| self.starts[k] <= middle).unwrap_or(0);
        let (t, u) = (self.inside(k, from), self.inside(k, to));
        let p = &self.pieces[k];
        let (start, end) = (p.at(t), p.at(u));
        match p.segs[0] {
            Seg::Curve(b, c, d) if u - t > 1e-9 => {
                // The handles of a piece of a curve (de Casteljau).
                let blossom = |x: f64, y: f64, z: f64| {
                    let (l, m, r) = (mix(p.start, b, x), mix(b, c, x), mix(c, d, x));
                    mix(mix(l, m, y), mix(m, r, y), z)
                };
                (start, Seg::Curve(blossom(t, t, u), blossom(t, u, u), end))
            }
            _ => (start, Seg::Line(end)),
        }
    }

    /// With a point at each of these places.
    fn cut(&self, places: &[f64], closed: bool) -> Path {
        let parts: Vec<(Point, Seg)> = places.windows(2).map(|w| self.part(w[0], w[1])).collect();
        Path { start: parts[0].0, segs: parts.into_iter().map(|p| p.1).collect(), closed }
    }

    /// A ring that starts somewhere else.
    fn turned(&self, far: f64) -> Side {
        let mut places: Vec<f64> = self.starts.iter().copied().filter(|s| (s - far).abs() > 1e-6).chain([far]).collect();
        places.sort_by(f64::total_cmp);
        let mut parts: Vec<Path> = places.windows(2).map(|w| self.part(w[0], w[1])).map(|(start, s)| Path { start, segs: vec![s], closed: false }).collect();
        let first = places.iter().position(|p| *p == far).unwrap_or(0) % parts.len().max(1);
        parts.rotate_left(first);
        let mut starts = vec![0.0];
        for p in &parts {
            starts.push(starts[starts.len() - 1] + length(&p.points()));
        }
        Side { pieces: parts, starts }
    }
}

/// Lines across from the points of both sides, without the ends. None if they don't have the same number of points: then these programs
/// walk evenly too.
pub fn lines(a: &Path, b: &Path, closed: bool) -> Option<Lines> {
    let (p, q) = (a.nodes(), b.nodes());
    if p.len() != q.len() {
        return None;
    }
    let mut all: Lines = p.into_iter().zip(q).map(|(p, q)| [p, q]).collect();
    all.pop(); // the end, or the start again
    if !closed && !all.is_empty() {
        all.remove(0);
    }
    Some(all)
}

/// The few of them that are needed, because walking evenly would give another direction.
pub fn needed(a: &Path, b: &Path, closed: bool) -> Lines {
    if lines(a, b, closed).is_none() {
        return vec![];
    }
    // As lines between their points: where a curve bends doesn't matter here, only how long it is up to a point.
    let sides = [a, b].map(|p| {
        let mut far = 0.0;
        let pieces = p.pieces();
        let ends = pieces.iter().map(|q| {
            far += length(&q.points());
            [far, 0.0]
        });
        std::iter::once([0.0; 2]).chain(ends).collect::<Vec<Point>>()
    });
    let last = sides[0].len().min(sides[1].len()) - 1;
    let mut keep = vec![0];
    thin(&sides, 0, last, &mut keep);
    let (p, q) = (a.nodes(), b.nodes());
    keep.pop();
    let from = usize::from(!closed || keep.len() < 2);
    keep.into_iter().skip(from).map(|k| [p[k], q[k]]).collect()
}

/// Both sides with points that belong together, by the lines across.
pub fn paired(a: &Path, b: &Path, rungs: &[[Point; 2]], closed: bool) -> (Path, Path) {
    let (mut one, mut two) = (Side::new(a), Side::new(b));
    let (p, q) = (a.points(), b.points());
    let mut marks: Vec<[f64; 2]> = rungs.iter().map(|r| [along(r[0], &p), along(r[1], &q)]).collect();
    marks.sort_by(|x, y| x[0].total_cmp(&y[0]).then(x[1].total_cmp(&y[1])));
    if let Some(first) = marks.first().copied().filter(|_| closed) {
        // Both start at the first line, unless that is where they start already.
        let full = [one.full(), two.full()];
        let start = [0, 1].map(|i| if first[i] < SAME || full[i] - first[i] < SAME { 0.0 } else { first[i] });
        (one, two) = (if start[0] > 0.0 { one.turned(start[0]) } else { one }, if start[1] > 0.0 { two.turned(start[1]) } else { two });
        for m in &mut marks {
            *m = [0, 1].map(|i| (m[i] - start[i]).rem_euclid(full[i]));
        }
        marks.remove(0);
    }
    let end = [one.full(), two.full()];
    let mut ends = vec![[0.0; 2]];
    for m in marks {
        let last = ends[ends.len() - 1];
        // Lines that cross each other can't both be right; what is almost an end is the end.
        let inside = (0..2).all(|i| m[i] >= last[i] - 1e-6 && m[i] <= end[i]);
        let new = (0..2).any(|i| m[i] - last[i] > SAME) && (0..2).any(|i| end[i] - m[i] > SAME);
        if inside && new {
            ends.push([0, 1].map(|i| m[i].max(last[i])));
        }
    }
    ends.push(end);
    let mut places = [vec![0.0], vec![0.0]];
    for w in ends.windows(2) {
        let long = [0, 1].map(|i| w[1][i] - w[0][i]);
        // The points of each side between these two lines, as shares of the way.
        let own = [&one, &two].map(|s| s.starts.clone());
        let share = |i: usize| -> Vec<f64> {
            let near = |s: &&f64| **s > w[0][i] + SAME && **s < w[1][i] - SAME;
            own[i].iter().filter(near).map(|s| (s - w[0][i]) / long[i]).collect()
        };
        let (mut l, mut r) = (share(0), share(1));
        l.reverse();
        r.reverse();
        loop {
            let (x, y) = (l.last().copied(), r.last().copied());
            let pair = match (x, y) {
                (None, None) => break,
                (Some(x), Some(y)) if (x - y).abs() * long[0].min(long[1]) < SAME => [x, y],
                (Some(x), y) if y.is_none_or(|y| x < y) => [x, x],
                (_, Some(y)) => [y, y],
                (Some(x), None) => [x, x],
            };
            l.pop_if(|v| *v == pair[0]);
            r.pop_if(|v| *v == pair[1]);
            for i in 0..2 {
                places[i].push(w[0][i] + pair[i] * long[i]);
            }
        }
        for i in 0..2 {
            // One of its own points may be a hair away from the line; that one stays where it is.
            let exact = own[i].iter().copied().filter(|s| (s - w[1][i]).abs() <= SAME).min_by(|p, q| (p - w[1][i]).abs().total_cmp(&(q - w[1][i]).abs()));
            let last = places[i][places[i].len() - 1];
            places[i].push(exact.unwrap_or(w[1][i]).max(last));
        }
    }
    let (one, two) = (one.cut(&places[0], closed), two.cut(&places[1], closed));
    // A line across at every point: somebody chose them all.
    let chosen = rungs.len() + usize::from(!closed) + 1 >= one.nodes().len();
    if chosen { (one, two) } else { fewer(&one, &two) }
}

/// For every piece between two pairs of points: how long its longer side is, how far it goes at a right angle to the stitches, and how wide it is.
/// Programs that count stitches along the longer side sew that much more where a satin is slanted or has teeth.
pub fn steps(a: &Path, b: &Path) -> Vec<[f64; 3]> {
    let piece = |(p, q): (&Path, Path)| {
        let (p, q) = (p.points(), q.points());
        let (l, m) = (length(&p), length(&q));
        let n = (l.max(m) / 0.1).ceil().clamp(1.0, 5000.0);
        let all: Lines = (0..=n as usize).map(|i| i as f64 / n).map(|t| [at(l * t, &p), at(m * t, &q)]).collect();
        let straight = all.windows(2).map(|w| {
            let (r, s) = (w[0], w[1]);
            let over = [0, 1].map(|k| r[1][k] + s[1][k] - r[0][k] - s[0][k]);
            let wide = over[0].hypot(over[1]);
            let step = |e: usize| {
                let d = [0, 1].map(|k| s[e][k] - r[e][k]);
                if wide < 1e-3 { d[0].hypot(d[1]) } else { ((d[0] * over[1] - d[1] * over[0]) / wide).abs() }
            };
            step(0).max(step(1))
        });
        let wide = all.iter().map(|r| length(r)).sum::<f64>() / all.len() as f64;
        [l.max(m), straight.sum(), wide]
    };
    a.pieces().iter().zip(b.pieces()).map(piece).collect()
}

/// How many times longer the longer side is than the way at a right angle, for a whole satin. Where it is wide counts more: there is more thread.
/// A piece that is next to nothing beside a stitch doesn't count, or its bundle of stitches would be spread over the whole satin.
pub fn slanted(steps: &[[f64; 3]]) -> f64 {
    let real = || steps.iter().filter(|s| s[0] < 1.0 || s[1] * s[2] > 0.15 * s[0]);
    let [long, straight] = [0, 1].map(|k| real().map(|s| s[k] * s[2]).sum::<f64>());
    if straight > 0.05 { (long / straight).clamp(0.5, 6.0) } else { 1.0 }
}

/// Without the points that change nothing. Sides that come from stitches have one every 0.3 mm, and the program sews crooked between those.
fn fewer(a: &Path, b: &Path) -> (Path, Path) {
    let sides = [a, b].map(|p| std::iter::once(p.start).chain(p.segs.iter().map(Seg::end)).collect::<Vec<_>>());
    let bent = |i: usize| [a, b].iter().any(|p| matches!(p.segs[i], Seg::Curve(..)));
    let n = a.segs.len();
    let mut keep = vec![0];
    let mut from = 0;
    while from < n {
        // As far as both sides are straight lines, else one piece.
        let mut to = from + 1;
        while !bent(from) && to < n && !bent(to) {
            to += 1;
        }
        thin(&sides, from, to, &mut keep);
        from = to;
    }
    let new = |p: &Path, points: &[Point]| {
        let one = |w: &[usize]| if w[1] == w[0] + 1 { p.segs[w[0]] } else { Seg::Line(points[w[1]]) };
        Path { start: p.start, segs: keep.windows(2).map(one).collect(), closed: p.closed }
    };
    (new(a, &sides[0]), new(b, &sides[1]))
}

/// Keeps the point that is furthest off, on both sides of it again, until nothing is off any more (Douglas-Peucker).
fn thin(sides: &[Vec<Point>; 2], from: usize, to: usize, keep: &mut Vec<usize>) {
    const OFF: f64 = 0.03;
    const SLANT: f64 = 0.1;
    let off = |k: usize| -> f64 {
        let way = [0, 1].map(|i| {
            let s = &sides[i];
            let (line, part) = (length(&s[from..=to]), length(&s[from..=k]));
            let there = if line > 0.0 { part / line } else { 0.0 };
            let chord = [s[from], s[to]];
            (length(&[s[k], at(along(s[k], &chord), &chord)]), there, line)
        });
        let slant = (way[0].1 - way[1].1).abs() * way[0].2.min(way[1].2);
        (way[0].0.max(way[1].0) / OFF).max(slant / SLANT)
    };
    match (from + 1..to).map(|k| (k, off(k))).max_by(|x, y| x.1.total_cmp(&y.1)) {
        Some((k, far)) if far > 1.0 => {
            thin(sides, from, k, keep);
            thin(sides, k, to, keep);
        }
        _ => keep.push(to),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{parse, Matrix};

    fn path(d: &str) -> Path {
        parse(d, Matrix::scale(1.0, 1.0)).unwrap().remove(0)
    }

    #[test]
    fn a_line_across_makes_a_point_on_both_sides() {
        let (a, b) = paired(&path("M 0,0 L 0,20"), &path("M 5,0 L 5,15 L 5,20"), &[[[0.0, 5.0], [5.0, 15.0]]], false);
        assert_eq!((a.text(), b.text()), ("M 0,0 L 0,5 L 0,20".into(), "M 5,0 L 5,15 L 5,20".into()));
        assert_eq!(lines(&a, &b, false).unwrap(), [[[0.0, 5.0], [5.0, 15.0]]]);
    }

    #[test]
    fn a_point_on_one_side_gets_a_partner() {
        let (a, b) = paired(&path("M 0,0 L 2,5 L 0,20"), &path("M 5,0 L 5,40"), &[], false);
        assert_eq!(a.text(), "M 0,0 L 2,5 L 0,20");
        let y = 40.0 * length(&[[0.0, 0.0], [2.0, 5.0]]) / length(&a.points());
        assert_eq!(b.text(), format!("M 5,0 L 5,{} L 5,40", crate::geometry::round(y)));
    }

    #[test]
    fn only_lines_that_turn_the_stitches_are_needed() {
        // Points that sit opposite each other, but twice as close at the start on one side.
        let (a, b) = (path("M 0,0 L 0,1 L 0,2 L 0,3 L 0,8"), path("M 5,0 L 5,2 L 5,4 L 5,6 L 5,8"));
        assert_eq!(needed(&a, &b, false), [[[0.0, 3.0], [5.0, 6.0]]]);
        let even = path("M 5,0 L 5,2 L 5,4 L 5,6 L 5,16");
        assert!(needed(&a, &even, false).is_empty());
        assert!(needed(&a, &path("M 5,0 L 5,8"), false).is_empty());
    }

    #[test]
    fn what_fits_stays_as_it_is() {
        let (a, b) = (path("M 0,0 C 1,5 1,10 0,20 L -3,30"), path("M 5,0 C 7,5 7,9 5,20 L 9,30"));
        let (c, d) = paired(&a, &b, &lines(&a, &b, false).unwrap(), false);
        assert_eq!((c.text(), d.text()), (a.text(), b.text()));
    }

    #[test]
    fn points_that_change_nothing_go() {
        let dense = |x: f64, step: f64| {
            let line: Vec<String> = (0..=60).map(|i| format!("{x},{}", f64::from(i) * step)).collect();
            path(&format!("M {} L {x},{} L {},25", line.join(" L "), 60.0 * step, x + 5.0))
        };
        let (a, b) = paired(&dense(0.0, 0.3), &dense(5.0, 0.31), &[], false);
        assert_eq!((a.nodes().len(), b.nodes().len()), (4, 4), "{} {}", a.text(), b.text());
    }

    #[test]
    fn a_curve_that_is_cut_keeps_its_shape() {
        let a = path("M 0,0 C 0,10 10,20 20,20");
        let (c, d) = paired(&a, &path("M 5,0 L 5,4 L 9,9 L 20,15"), &[], false);
        assert_eq!(c.segs.len(), d.segs.len());
        let line = a.points();
        for p in c.points() {
            let on = at(along(p, &line), &line);
            assert!(length(&[p, on]) < 0.06, "{p:?} is off the curve");
        }
    }

    #[test]
    fn a_fan_keeps_both_lines() {
        let (a, b) = paired(&path("M 0,0 L 0,1"), &path("M 5,0 L 5,20"), &[[[0.0, 0.5], [5.0, 5.0]], [[0.0, 0.5], [5.0, 15.0]]], false);
        assert_eq!((a.nodes().len(), b.nodes().len()), (4, 4));
    }

    #[test]
    fn a_ring_starts_at_its_first_line() {
        let square = |r: f64| path(&format!("M {r},{r} L -{r},{r} L -{r},-{r} L {r},-{r} Z"));
        let (a, b) = paired(&square(10.0), &square(5.0), &[[[-10.0, 0.0], [-5.0, 0.0]], [[10.0, 0.0], [5.0, 0.0]]], true);
        assert_eq!(a.start, [-10.0, 0.0]);
        assert_eq!(b.start, [-5.0, 0.0]);
        assert_eq!(a.nodes().len(), b.nodes().len());
    }
}
