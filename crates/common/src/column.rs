//! The two sides of a shape that is sewn as satin, for programs that can't find them themselves.
//!
//! Only for plain shapes: a ring, or a band with two ends (a bar, a leaf, a crescent, the letter C). Anything with branches is refused.

use crate::geometry::{along, at, inside, length, on_rails, parse, round2, Matrix, Path, Seg};
use embroidery_intent::{Area, Point};

/// Points on the way around, for looking for the ends.
const AROUND: usize = 64;
/// Points on each side, for finding the way across.
const STEPS: usize = 72;
/// Wider ones are sewn in rows, not from side to side.
const WIDEST: f64 = 12.0;
/// Distance between the lines across, as a share of the width.
const EVERY: f64 = 1.5;

type Lines = Vec<[Point; 2]>;

fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Twice the area, with a sign for the direction.
fn turning(p: &[Point]) -> f64 {
    p.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum()
}

fn line(points: &[Point]) -> Path {
    Path { start: points[0], segs: points[1..].iter().map(|p| Seg::Line(*p)).collect(), closed: false }
}

/// The part of a closed line between two places on it, with its corners.
fn part(ring: &[Point], from: f64, to: f64) -> Vec<Point> {
    let full = length(ring);
    let to = if to <= from { to + full } else { to };
    let mut out = vec![at(from, ring)];
    let mut gone = 0.0;
    for w in ring.windows(2).chain(ring.windows(2)) {
        gone += far(w[0], w[1]);
        if gone > from + 1e-6 && gone < to - 1e-6 {
            out.push(w[1]);
        }
    }
    out.push(at(if to > full { to - full } else { to }, ring));
    out.dedup_by(|a, b| far(*a, *b) < 1e-6);
    out
}

/// The way along both sides at once that keeps the two places closest together: its cost, and for every pair the one before it.
/// The first point of both belongs together, and the last.
fn walk(p: &[Point], q: &[Point]) -> (f64, Vec<usize>) {
    let (n, m) = (p.len(), q.len());
    let mut cost = vec![0.0; n * m];
    let mut from = vec![0; n * m];
    for i in 0..n {
        for j in 0..m {
            if i + j == 0 {
                continue;
            }
            let here = far(p[i], q[j]).powi(2);
            let (u, v) = (if i > 0 { far(p[i - 1], p[i]) } else { 0.0 }, if j > 0 { far(q[j - 1], q[j]) } else { 0.0 });
            let mut best = (f64::MAX, 0);
            for (a, b, way) in [(1, 1, u + v), (1, 0, u), (0, 1, v)] {
                if i >= a && j >= b {
                    let k = (i - a) * m + j - b;
                    let c = cost[k] + here * way;
                    if c < best.0 {
                        best = (c, k);
                    }
                }
            }
            (cost[i * m + j], from[i * m + j]) = best;
        }
    }
    (cost[n * m - 1], from)
}

/// The two ends of a band: from there both ways around stay closest together.
fn split(ring: &[Point]) -> (f64, f64) {
    let full = length(ring);
    let place = |i: usize| full * i as f64 / AROUND as f64;
    let p: Vec<Point> = (0..AROUND).map(|i| at(place(i), ring)).collect();
    let mut best = (f64::MAX, (0, 0));
    for i in 0..AROUND {
        for j in i + AROUND / 4..(i + AROUND * 3 / 4 + 1).min(AROUND) {
            let one: Vec<Point> = (i..=j).map(|k| p[k]).collect();
            let other: Vec<Point> = (j..=i + AROUND).rev().map(|k| p[k % AROUND]).collect();
            let cost = walk(&one, &other).0;
            if cost < best.0 {
                best = (cost, (i, j));
            }
        }
    }
    (place(best.1.0), place(best.1.1))
}

/// A square end: the sides begin at its two corners, not somewhere between them.
fn corners(ring: &[Point], end: f64, width: f64) -> (f64, f64) {
    let (full, n) = (length(ring), ring.len() - 1);
    let mut gone = 0.0;
    let mut found = vec![];
    for i in 0..n {
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[i + 1]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        if (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs().to_degrees() > 45.0 {
            found.push(gone);
        }
        gone += far(b, c);
    }
    let near = full / AROUND as f64; // as exactly as the end is known
    let pairs = found.iter().zip(found.iter().cycle().skip(1)).filter_map(|(&p, &q)| {
        let wide = (q - p).rem_euclid(full);
        let on = (end - p + near).rem_euclid(full);
        // Straight from corner to corner, or it is not an end.
        let straight = far(at(p, ring), at(q, ring)) > 0.95 * wide;
        (wide > 0.3 && wide < 1.6 * width && on < wide + 2.0 * near && straight).then_some(((on - near - wide / 2.0).abs(), (p, q)))
    });
    pairs.min_by(|x, y| x.0.total_cmp(&y.0)).map_or((end, end), |x| x.1)
}

/// Which places on the two sides belong together.
fn across(a: &[Point], b: &[Point]) -> Lines {
    let points = |side: &[Point]| -> Vec<Point> { (0..=STEPS).map(|i| at(length(side) * i as f64 / STEPS as f64, side)).collect() };
    let (p, q) = (points(a), points(b));
    let (n, from) = (STEPS + 1, walk(&p, &q).1);
    let mut k = n * n - 1;
    let mut out = vec![[p[STEPS], q[STEPS]]];
    while k > 0 {
        k = from[k];
        out.push([p[k / n], q[k % n]]);
    }
    out.reverse();
    out
}

/// A few lines out of many, about as far apart as the shape is wide.
fn few(all: &[[Point; 2]], width: f64) -> Lines {
    let middle = |r: &[Point; 2]| [0, 1].map(|i| (r[0][i] + r[1][i]) / 2.0);
    let way: f64 = all.windows(2).map(|w| far(middle(&w[0]), middle(&w[1]))).sum();
    let count = (way / (EVERY * width).max(1.5)).ceil().clamp(2.0, 60.0) as usize;
    let mut out: Lines = vec![];
    let mut gone = 0.0;
    for w in all.windows(2) {
        gone += far(middle(&w[0]), middle(&w[1]));
        let next = way * (out.len() + 1) as f64 / count as f64;
        let moves = out.last().is_none_or(|l| far(l[0], w[1][0]) > 0.15 && far(l[1], w[1][1]) > 0.15);
        if out.len() + 1 < count && gone >= next && moves {
            out.push(w[1]);
        }
    }
    out
}

/// Two sides and lines across, or None for a shape that isn't one plain column. `given`: lines across that are already known.
pub fn column(area: &Area, given: &[[Point; 2]]) -> Option<([String; 2], Lines)> {
    let ring = |d: &String| parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next().map(|p| Path { closed: true, ..p });
    let edge = ring(&area.outline)?;
    let outer = edge.points();
    let known = |a: &[Point], b: &[Point]| -> Lines {
        let lines = given.iter().map(|r| on_rails(r, a, b).map(round2));
        lines.filter(|r| far(r[0], r[1]) > 0.1).collect()
    };
    if let [hole] = area.holes.as_slice() {
        let hole = ring(hole)?;
        let hole = if turning(&hole.points()) * turning(&outer) < 0.0 { hole.reversed() } else { hole };
        let inner = hole.points();
        let (big, small) = (length(&outer), length(&inner));
        let count = (big / 6.0).round().clamp(4.0, 24.0) as usize;
        let lines: Lines = (0..count)
            .map(|i| at(small * (i as f64 + 0.5) / count as f64, &inner))
            .map(|p| [at(along(p, &outer), &outer), p])
            .collect();
        // The hole has to follow the edge all the way: no leg sticks out, no corner is much thicker.
        let mut wide: Vec<f64> = (0..AROUND).map(|i| at(big * i as f64 / AROUND as f64, &outer)).map(|p| far(p, at(along(p, &inner), &inner))).collect();
        wide.sort_by(f64::total_cmp);
        let (usual, most) = (wide[AROUND / 2], wide[AROUND - 1]);
        let forward = lines.windows(2).all(|w| (along(w[1][0], &outer) - along(w[0][0], &outer)).rem_euclid(big) < big / 2.0);
        if most > 2.2 * usual || usual > WIDEST || !forward || small < 0.25 * big {
            return None;
        }
        let known = known(&outer, &inner);
        return Some(([edge.text(), hole.text()], if known.is_empty() { lines.iter().map(|r| r.map(round2)).collect() } else { known }));
    }
    if !area.holes.is_empty() || length(&outer) < 1.0 {
        return None;
    }
    let (start, end) = split(&outer);
    let full = turning(&outer).abs() / 2.0;
    let width = 2.0 * full / length(&outer);
    let (s, e) = (corners(&outer, start, width), corners(&outer, end, width));
    let a = part(&outer, s.1, e.0);
    let mut b = part(&outer, e.1, s.0);
    b.reverse();
    if length(&a).min(length(&b)) < 0.35 * length(&a).max(length(&b)) {
        return None;
    }
    let all = across(&a, &b);
    let wide: Vec<f64> = all.iter().map(|r| far(r[0], r[1])).collect();
    let mut sorted = wide.clone();
    sorted.sort_by(f64::total_cmp);
    let (usual, most) = (sorted[sorted.len() / 2], sorted[sorted.len() - 1]);
    // A column is longer than wide, has no branches, and its lines stay inside.
    let covered: f64 = all.windows(2).map(|w| turning(&[w[0][0], w[0][1], w[1][1], w[1][0], w[0][0]]).abs() / 2.0).sum();
    let stays = |r: &[Point; 2]| far(r[0], r[1]) < 0.3 || (1..8).all(|k| inside(&outer, [0, 1].map(|i| r[0][i] + (r[1][i] - r[0][i]) * f64::from(k) / 8.0)));
    let inner = all.iter().filter(|r| stays(r)).count();
    if (length(&a) + length(&b)) / 2.0 < 1.5 * usual || usual > WIDEST || most > 2.2 * usual || !(0.95..1.05).contains(&(covered / full)) || inner * 20 < all.len() * 19 {
        return None;
    }
    let known = known(&a, &b);
    let lines = if known.is_empty() { few(&all, usual).iter().map(|r| r.map(round2)).collect() } else { known };
    Some(([line(&a).text(), line(&b).text()], lines))
}

/// Two points this close are one, in mm.
const CLOSED: f64 = 0.01;

/// A satin whose stitches end somewhere else than on its sides: `beyond` gives, for the width at a place, how far past the first and the
/// second side (less than 0: before it). For programs that can't say that, the sides themselves move.
pub fn moved(rails: &[String; 2], rungs: &[[Point; 2]], beyond: impl Fn(f64) -> [f64; 2]) -> Option<([String; 2], Lines)> {
    let side = |d: &String| Some(parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()?.points());
    let (a, b) = (side(&rails[0])?, side(&rails[1])?);
    let (la, lb) = (length(&a), length(&b));
    let push = |p: Point, q: Point| {
        let wide = far(p, q);
        let [mut u, mut v] = beyond(wide);
        if wide < 1e-6 {
            return [p, q];
        }
        // Never past each other.
        if u + v < 0.1 - wide {
            let share = (0.1 - wide) / (u + v);
            (u, v) = if wide > 0.1 { (u * share, v * share) } else { (0.0, 0.0) };
        }
        let d = [0, 1].map(|i| (q[i] - p[i]) / wide);
        [[0, 1].map(|i| p[i] - d[i] * u), [0, 1].map(|i| q[i] + d[i] * v)]
    };
    // Between two lines across, both sides are walked evenly.
    let mut at_rungs: Vec<[f64; 2]> = rungs.iter().map(|r| on_rails(r, &a, &b)).map(|r| [along(r[0], &a), along(r[1], &b)]).collect();
    // On a ring the end is the start. A line there would else be at the start of one side and at the end of the other.
    let ring = [&a, &b].iter().all(|s| s.len() > 2 && far(s[0], s[s.len() - 1]) < CLOSED);
    if ring {
        at_rungs.iter_mut().for_each(|r| *r = [if la - r[0] < CLOSED { 0.0 } else { r[0] }, if lb - r[1] < CLOSED { 0.0 } else { r[1] }]);
    }
    at_rungs.sort_by(|x, y| (x[0] / la + x[1] / lb).total_cmp(&(y[0] / la + y[1] / lb)));
    // Lines that cross can't all be right, and the sides would go back over themselves.
    let mut last = [0.0; 2];
    at_rungs.retain(|r| {
        let on = r[0] >= last[0] - 1e-6 && r[1] >= last[1] - 1e-6;
        last = if on { *r } else { last };
        on
    });
    let stops: Vec<[f64; 2]> = std::iter::once([0.0; 2]).chain(at_rungs.iter().copied()).chain([[la, lb]]).collect();
    let mut out: Lines = vec![];
    for w in stops.windows(2) {
        let n = ((w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs()) / 0.3).ceil().clamp(1.0, 400.0) as usize;
        let from = usize::from(!out.is_empty());
        out.extend((from..=n).map(|k| k as f64 / n as f64).map(|t| push(at(w[0][0] + (w[1][0] - w[0][0]) * t, &a), at(w[0][1] + (w[1][1] - w[0][1]) * t, &b))));
    }
    let sides = [0, 1].map(|i| line(&out.iter().map(|r| r[i]).collect::<Vec<_>>()));
    let lines = at_rungs.iter().map(|r| push(at(r[0], &a), at(r[1], &b)).map(round2)).collect();
    Some((sides.map(|s| s.text()), lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sides(outline: &str, holes: &[&str]) -> Option<([Vec<Point>; 2], Lines)> {
        let area = Area { outline: outline.into(), holes: holes.iter().map(|h| h.to_string()).collect() };
        let (r, l) = column(&area, &[])?;
        Some((r.map(|d| parse(&d, Matrix::scale(1.0, 1.0)).unwrap()[0].points()), l))
    }

    #[test]
    fn a_bar_has_its_long_edges_as_sides() {
        let ([a, b], lines) = sides("M 0,0 L 20,0 L 20,4 L 0,4 Z", &[]).unwrap();
        let ends = |s: &[Point]| (s[0], s[s.len() - 1]);
        let mut both = [ends(&a), ends(&b)];
        both.sort_by(|p, q| p.0[1].total_cmp(&q.0[1]));
        assert!(both == [([0.0, 0.0], [20.0, 0.0]), ([0.0, 4.0], [20.0, 4.0])] || both == [([20.0, 0.0], [0.0, 0.0]), ([20.0, 4.0], [0.0, 4.0])], "{both:?}");
        assert!(!lines.is_empty() && lines.iter().all(|r| (r[0][0] - r[1][0]).abs() < 0.3), "{lines:?}");
    }

    #[test]
    fn a_leaf_runs_from_tip_to_tip() {
        let ([a, b], _) = sides("M 0,0 C 8,-6 22,-6 30,0 C 22,6 8,6 0,0 Z", &[]).unwrap();
        for p in [a[0], b[0], a[a.len() - 1], b[b.len() - 1]] {
            assert!(p[0].min(30.0 - p[0]) < 0.8 && p[1].abs() < 0.8, "{p:?}");
        }
    }

    #[test]
    fn a_bent_band_and_a_ring() {
        // the corner of a frame, 4 mm wide
        let ([a, b], lines) = sides("M 0,0 L 12,0 L 12,4 L 4,4 L 4,12 L 0,12 Z", &[]).unwrap();
        assert!((length(&a) - length(&b)).abs() > 7.0 && lines.iter().all(|r| far(r[0], r[1]) < 6.0));
        let circle = |r: f64| format!("M {r},0 C {r},{k} {k},{r} 0,{r} C -{k},{r} -{r},{k} -{r},0 C -{r},-{k} -{k},-{r} 0,-{r} C {k},-{r} {r},-{k} {r},0 Z", k = r * 0.5523);
        let (_, lines) = sides(&circle(10.0), &[&circle(6.0)]).unwrap();
        assert!(lines.len() > 3 && lines.iter().all(|r| (far(r[0], r[1]) - 4.0).abs() < 0.05), "{lines:?}");
    }

    #[test]
    fn sides_move_instead_of_pull_compensation() {
        let rails = ["M 0,0 L 20,0".to_string(), "M 0,4 L 20,4".to_string()];
        let of = |beyond: [f64; 2]| {
            let (r, l) = moved(&rails, &[[[5.0, 0.0], [5.0, 4.0]]], |_| beyond).unwrap();
            let y = |d: &String| parse(d, Matrix::scale(1.0, 1.0)).unwrap()[0].points().iter().map(|p| p[1]).fold(f64::NAN, f64::max);
            (y(&r[0]), y(&r[1]), l[0])
        };
        assert_eq!(of([0.5, -2.0]), (-0.5, 2.0, [[5.0, -0.5], [5.0, 2.0]]));
        let (top, bottom, _) = of([-4.0, -4.0]);
        assert!((bottom - top - 0.1).abs() < 1e-3);
    }

    #[test]
    fn shapes_with_branches_are_refused() {
        assert!(sides("M 0,0 L 3,0 L 3,8 L 9,8 L 9,0 L 12,0 L 12,18 L 9,18 L 9,11 L 3,11 L 3,18 L 0,18 Z", &[]).is_none()); // H
        assert!(sides("M 0,0 L 15,0 L 15,3 L 9,3 L 9,18 L 6,18 L 6,3 L 0,3 Z", &[]).is_none()); // T
        assert!(sides("M 0,0 L 60,0 L 60,15 L 0,15 Z", &[]).is_none()); // too wide
        assert!(sides("M 0,0 L 10,0 L 10,10 L 0,10 Z", &[]).is_none());
        assert!(sides("M 0,0 L 30,0 L 30,20 L 0,20 Z", &["M 2,2 L 6,2 L 6,6 L 2,6 Z"]).is_none());
        assert!(sides("M 0,0 L 9,0 L 9,8 L 12,18 L 9,18 L 6,8 L 3,8 L 3,18 L 0,18 Z", &["M 3,2 L 6,2 L 6,6 L 3,6 Z"]).is_none()); // R
    }

    #[test]
    fn a_wider_ring_goes_around_once() {
        // The inner side starts a hair after the line across, so on that side the line lies at the end.
        let circle = |r: f64, from: f64| -> String {
            let p: Vec<Point> = (0..=36).map(|k| (f64::from(k % 36) * 10.0 + from).to_radians()).map(|t| [r * t.cos(), r * t.sin()]).collect();
            line(&p).text()
        };
        let (outer, inner) = (circle(10.0, 0.0), circle(7.0, 0.03));
        let rungs = [[[10.0, 0.0], [7.0, 0.0]], [[0.0, 10.0], [0.0, 7.0]], [[-10.0, 0.0], [-7.0, 0.0]]];
        let (sides, lines) = moved(&[outer, inner], &rungs, |_| [0.1, 0.1]).unwrap();
        let long = sides.map(|d| length(&parse(&d, Matrix::scale(1.0, 1.0)).unwrap()[0].points()));
        assert!((long[0] - 63.4).abs() < 0.5 && (long[1] - 43.3).abs() < 0.5, "{long:?}");
        assert_eq!(lines.len(), 3);
    }
}
