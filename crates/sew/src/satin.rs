//! From side to side.

use crate::line::{far, first_line, follow, mix, resample};
use crate::{sound, value, Thread, LONGEST, MOST};
use embroidery_intent::{Object, Point, Stitch, Underlay, UnderlayKind};
use crate::settle::{INSET, LINE};
use plugin_common::geometry::{parse, Matrix};
use plugin_common::pairs::paired;

pub const SPACING: f64 = 0.4;
/// Between the zigzags of an underlay, if nothing is said.
pub const UNDER_SPACING: f64 = 3.0;
/// How far stitches stop short of a crowded side, as a share of the width.
pub const SHORT: f64 = 0.15;
/// Lines across this far apart describe the shape.
const FINE: f64 = 0.1;
const MOST_LINES: usize = 40_000;
/// Where the points on one side are closer together than this, every second stitch stops short of it.
const CROWDED: f64 = 0.25;
/// This close to an end is the end, as a share of the way.
const END: f64 = 0.02;
/// Straight across, a step along the side, and straight back.
const PARALLEL: &str = "parallel";

/// Many lines across, from the first to the second side.
#[derive(Clone)]
pub struct Column {
    across: Vec<[Point; 2]>,
    /// How far it is to each of them, at a right angle to the stitches and where it is the longest.
    way: Vec<f64>,
    ring: bool,
}

impl Column {
    pub fn of(o: &Object) -> Option<Column> {
        let (across, ring) = if let Some(rails) = &o.rails {
            let side = |d: &String| parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next().filter(|p| !p.segs.is_empty());
            let (a, b) = (side(&rails[0])?, side(&rails[1])?);
            if !sound(&a.points()) || !sound(&b.points()) || !sound(o.rungs.as_flattened()) {
                return None;
            }
            let ring = first_line(&rails[0]).is_some_and(|l| l.1) && first_line(&rails[1]).is_some_and(|l| l.1);
            let (a, b) = paired(&a, &b, &o.rungs, ring);
            let mut out: Vec<[Point; 2]> = vec![];
            for (p, q) in a.pieces().iter().zip(b.pieces()) {
                let (p, q) = (p.points(), q.points());
                let long = |l: &[Point]| l.windows(2).map(|w| far(w[0], w[1])).sum::<f64>();
                let step = long(&p).max(long(&q)) / (long(&p).max(long(&q)) / FINE).ceil().clamp(1.0, 5000.0);
                let n = if step > 0.0 { (long(&p).max(long(&q)) / step).round().max(1.0) } else { 1.0 };
                let (p, q) = (even(&p, n as usize), even(&q, n as usize));
                out.extend(p.into_iter().zip(q).map(|(p, q)| [p, q]).skip(usize::from(!out.is_empty())));
            }
            (out, ring)
        } else {
            let (line, ring) = first_line(o.center.as_ref()?).filter(|l| sound(&l.0))?;
            (band(&line, o.width_mm.filter(|w| w.is_finite()).unwrap_or(1.0).clamp(0.05, 500.0) / 2.0, ring), ring)
        };
        (across.len() > 1 && across.len() < MOST_LINES).then(|| Column::new(across, ring)).filter(|c| c.full() > 0.05)
    }

    fn new(across: Vec<[Point; 2]>, ring: bool) -> Column {
        let mut way = vec![0.0];
        for w in across.windows(2) {
            let over = [0, 1].map(|i| w[0][1][i] + w[1][1][i] - w[0][0][i] - w[1][0][i]);
            let wide = over[0].hypot(over[1]);
            let step = |k: usize| {
                let d = [0, 1].map(|i| w[1][k][i] - w[0][k][i]);
                if wide < 1e-3 { d[0].hypot(d[1]) } else { ((d[0] * over[1] - d[1] * over[0]) / wide).abs() }
            };
            way.push(way[way.len() - 1] + step(0).max(step(1)));
        }
        Column { across, way, ring }
    }

    fn full(&self) -> f64 {
        self.way[self.way.len() - 1]
    }

    fn reverse(&mut self) {
        self.across.reverse();
        *self = Column::new(std::mem::take(&mut self.across), self.ring);
    }

    /// A ring that starts somewhere else.
    fn turn(&mut self, at: f64) {
        let k = self.way.partition_point(|w| *w < at).min(self.across.len() - 1);
        if k > 0 && k + 1 < self.across.len() {
            self.across.pop(); // the first one again
            self.across.rotate_left(k);
            self.across.push(self.across[0]);
            *self = Column::new(std::mem::take(&mut self.across), true);
        }
    }

    /// The line across at a place on the way.
    fn at(&self, way: f64) -> [Point; 2] {
        let k = self.way.partition_point(|w| *w < way).clamp(1, self.way.len() - 1);
        let (from, to) = (self.way[k - 1], self.way[k]);
        let t = if to > from { ((way - from) / (to - from)).clamp(0.0, 1.0) } else { 1.0 };
        [0, 1].map(|i| mix(self.across[k - 1][i], self.across[k][i], t))
    }

    /// Where on the way a point is, as a share of it.
    fn nearest(&self, p: Point) -> f64 {
        let off = |r: &[Point; 2]| {
            let (d, l) = ([0, 1].map(|i| r[1][i] - r[0][i]), far(r[0], r[1]).powi(2));
            let t = if l > 0.0 { (((p[0] - r[0][0]) * d[0] + (p[1] - r[0][1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
            far(p, mix(r[0], r[1], t))
        };
        let best = (0..self.across.len()).map(|i| (off(&self.across[i]), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        best.map_or(0.0, |(_, i)| self.way[i] / self.full())
    }

    /// A line of stitches along the middle, between two places given as shares of the way.
    fn middle(&self, from: f64, to: f64, step: f64) -> Vec<Point> {
        let (a, b) = (from * self.full(), to * self.full());
        let n = ((b - a).abs() / 0.2).ceil().clamp(1.0, 1e5);
        let line: Vec<Point> = (0..=n as usize).map(|i| self.at(a + (b - a) * i as f64 / n)).map(|r| mix(r[0], r[1], 0.5)).collect();
        resample(&line, step)
    }

    /// The column with its sides this much closer together, but never past the middle.
    fn narrower(&self, by: f64) -> Column {
        let line = |r: &[Point; 2]| {
            let t = (by / far(r[0], r[1]).max(1e-9)).min(0.45);
            [mix(r[0], r[1], t), mix(r[1], r[0], t)]
        };
        Column::new(self.across.iter().map(line).collect(), self.ring)
    }
}

fn even(line: &[Point], n: usize) -> Vec<Point> {
    let along = crate::line::lengths(line);
    (0..=n).map(|i| crate::line::place(line, &along, along[along.len() - 1] * i as f64 / n as f64)).collect()
}

/// Both sides of a line. In a corner the lines across turn from one direction to the next.
fn band(line: &[Point], half: f64, ring: bool) -> Vec<[Point; 2]> {
    const TURN: f64 = 0.1; // about 6 degrees
    let turns: Vec<f64> = line.windows(2).map(|w| (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0])).collect();
    let line_at = |p: Point, turn: f64| [[p[0] + turn.sin() * half, p[1] - turn.cos() * half], [p[0] - turn.sin() * half, p[1] + turn.cos() * half]];
    let between = |a: f64, b: f64| (b - a + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI;
    // On a curve the direction in a point is halfway between its two pieces; in a corner it is both.
    let n = turns.len();
    let before = |i: usize| if i > 0 { Some(turns[i - 1]) } else { ring.then(|| turns[n - 1]) };
    let after = |i: usize| if i < n { Some(turns[i]) } else { ring.then(|| turns[0]) };
    let soft = |i: usize| match (before(i), after(i)) {
        (Some(a), Some(b)) if between(a, b).abs() < 0.35 => Some(a + between(a, b) / 2.0),
        _ => None,
    };
    let mut out: Vec<[Point; 2]> = vec![];
    for i in 0..n {
        let (p, q) = (line[i], line[i + 1]);
        let (from, to) = (soft(i).unwrap_or(turns[i]), soft(i + 1).unwrap_or(turns[i]));
        if let (None, Some(a), true) = (soft(i), before(i), !out.is_empty()) {
            let bend = between(a, turns[i]);
            let steps = (bend.abs() / TURN).ceil() as usize;
            out.extend((1..steps).map(|k| line_at(p, a + bend * k as f64 / steps as f64)));
        }
        let steps = (far(p, q) / FINE).ceil().clamp(1.0, 5000.0) as usize;
        let first = usize::from(i > 0 && soft(i).is_some());
        out.extend((first..=steps).map(|k| k as f64 / steps as f64).map(|t| line_at(mix(p, q, t), from + between(from, to) * t)));
        if out.len() > MOST_LINES {
            break;
        }
    }
    if let (true, None, Some(a)) = (ring, soft(0), before(0)) {
        let bend = between(a, turns[0]);
        let steps = (bend.abs() / TURN).ceil().max(1.0) as usize;
        out.extend((1..=steps).map(|k| line_at(line[0], a + bend * k as f64 / steps as f64)));
    }
    out
}

/// What is sewn on top, between two places on the way.
struct Top<'a> {
    set: &'a Stitch,
    spacing: f64,
    split: f64,
    inset: f64,
}

impl Top<'_> {
    /// Beyond the sides, for the pull of the thread; never past each other.
    fn pulled(&self, [a, b]: [Point; 2]) -> [Point; 2] {
        let wide = far(a, b);
        if wide < 1e-6 {
            return [a, b];
        }
        let share = |k: usize| self.set.pull_mm.map_or(0.0, |p| p[k]) + self.set.pull_percent.map_or(0.0, |p| p[k]) / 100.0 * wide;
        let (mut u, mut v) = (share(0), share(1));
        if u + v < 0.1 - wide {
            (u, v) = (((0.1 - wide) / 2.0).min(0.0), ((0.1 - wide) / 2.0).min(0.0));
        }
        [mix(a, b, -u / wide), mix(b, a, -v / wide)]
    }

    /// `ends`: where it comes from and where it goes on to. It starts and stops on the sides next to them.
    fn sew(&self, c: &Column, [from, to]: [f64; 2], ends: [Option<Point>; 2], thread: &mut Thread) {
        let long = to - from;
        let n = (long / self.spacing).round().clamp(1.0, MOST as f64) as usize;
        let nearer = |p: Point, r: [Point; 2]| usize::from(far(p, r[1]) < far(p, r[0]));
        let first = ends[0].map_or(0, |p| nearer(p, c.at(from)));
        let last = ends[1].map_or(first, |p| nearer(p, c.at(to)));
        let parallel = self.set.pattern.as_deref() == Some(PARALLEL);
        // Where the needle goes down: which side, and how far on the way.
        let points: Vec<(usize, f64)> = if parallel {
            (0..=n).flat_map(|k| [(k % 2, k), (1 - k % 2, k)]).map(|(side, k)| ((side + first) % 2, from + long * k as f64 / n as f64)).collect()
        } else {
            // Straight across at both ends, so they are covered from corner to corner.
            let n = 2 * n + usize::from(first != last);
            (0..=n + 2).map(|k| ((k + first) % 2, from + long * k.saturating_sub(1).min(n) as f64 / n as f64)).collect()
        };
        let mut last: [Option<(Point, bool)>; 2] = [None; 2];
        let mut before: Option<(Point, usize)> = None;
        let count = points.len();
        for (i, (side, way)) in points.into_iter().enumerate() {
            let line = self.pulled(c.at(way));
            let mut p = line[side];
            // At the ends two of them are close together in any case.
            let short = self.inset > 0.0 && i > 2 && i + 3 < count && last[side].is_some_and(|(q, short)| !short && far(p, q) < CROWDED);
            last[side] = Some((p, short));
            if short {
                p = mix(p, line[1 - side], self.inset);
            }
            if let Some((q, _)) = before.filter(|b| b.1 != side) {
                thread.sew(&self.parts(q, p, i));
            }
            thread.sew(&[p]);
            before = Some((p, side));
        }
    }

    /// Needle points within a stitch that is too long. Those of neighbors aren't next to each other, or they would show as a line.
    fn parts(&self, a: Point, b: Point, number: usize) -> Vec<Point> {
        let long = far(a, b);
        if long <= self.split {
            return vec![];
        }
        let n = (long / self.split).ceil().min(1e4) as usize;
        if number.is_multiple_of(2) || long / (n as f64) < 1.0 {
            (1..n).map(|i| mix(a, b, i as f64 / n as f64)).collect()
        } else {
            (0..n).map(|i| mix(a, b, (i as f64 + 0.5) / n as f64)).collect()
        }
    }
}

pub fn satin(mut c: Column, s: &Stitch, under: &[Underlay], [entry, exit]: [Option<Point>; 2], ends: [Option<Point>; 2], thread: &mut Thread) {
    let top = Top {
        set: s,
        spacing: value(&s.spacing_mm, SPACING, 0.05),
        split: value(&s.split_mm, LONGEST, 0.3).min(LONGEST),
        inset: s.short_stitch_inset.unwrap_or(SHORT).clamp(0.0, 0.45),
    };
    let (start, mut end) = (entry.map_or(0.0, |p| c.nearest(p)), exit.map_or(1.0, |p| c.nearest(p)));
    if c.ring {
        // Around to where it ends, and from there once around.
        let end = exit.map_or(start, |_| end);
        if (start - end).abs() > END {
            thread.sew(&c.middle(start, end, LINE));
        }
        c.turn(end * c.full());
    } else {
        // From the other end, if it stops there, or if that saves a long way under it.
        if end < END || end < 1.0 - END && start > 0.5 {
            c.reverse();
            end = 1.0 - end;
        }
        let start = entry.map_or(0.0, |p| c.nearest(p));
        if start > END {
            thread.sew(&c.middle(start, 0.0, LINE));
        }
    }
    for u in under.iter().filter(|u| u.kind == UnderlayKind::Center) {
        let mut line = c.middle(0.0, 1.0, u.length_mm.unwrap_or(LINE).max(0.3));
        let times = u.repeats.unwrap_or(2).clamp(1, 20);
        for _ in 0..times {
            thread.sew(&line);
            if !c.ring {
                line.reverse();
            }
        }
        if times % 2 == 1 && !c.ring {
            c.reverse();
            end = 1.0 - end;
        }
    }
    for u in under.iter().filter(|u| u.kind == UnderlayKind::Edge) {
        let inner = c.narrower(u.inset_mm.unwrap_or(INSET).max(0.0));
        let step = u.length_mm.unwrap_or(LINE).max(0.3);
        let side = |k: usize| follow(&inner.across.iter().map(|r| r[k]).collect::<Vec<_>>(), step);
        let mut back = side(1);
        if !c.ring {
            back.reverse();
        }
        thread.sew(&side(0));
        thread.sew(&back);
    }
    for u in under.iter().filter(|u| u.kind == UnderlayKind::Zigzag) {
        let mut inner = c.narrower(u.inset_mm.unwrap_or(INSET).max(0.0));
        let plain = Stitch::default();
        let zigzag = Top { set: &plain, spacing: value(&u.spacing_mm, UNDER_SPACING, 0.3), split: u.length_mm.unwrap_or(LONGEST).clamp(1.0, LONGEST), inset: 0.0 };
        // Most often there and back, so that it ends where it began.
        let times = u.repeats.unwrap_or(2).clamp(1, 20);
        for _ in 0..times {
            zigzag.sew(&inner, [0.0, inner.full()], [thread.at(), None], thread);
            inner.reverse();
        }
        if times % 2 == 1 && !c.ring {
            c.reverse();
            end = 1.0 - end;
        }
    }
    if !c.ring && end < END {
        thread.sew(&c.middle(0.0, 1.0, LINE));
        c.reverse();
        end = 1.0;
    }
    thread.is_under();
    let full = c.full();
    // Pushed out at its ends by its own stitches, so it stops before them.
    let push = s.push_mm.unwrap_or(0.0).clamp(0.0, full * 0.4);
    let (first, last) = if c.ring { (0.0, full) } else { (push, full - push) };
    if c.ring || end > 1.0 - END {
        top.sew(&c, [first, last], [thread.at().or(ends[0]), ends[1]], thread);
        return;
    }
    // It ends on the way: up to there, under the rest to the other end, and back.
    top.sew(&c, [first, (end * full).max(first + 0.1)], [thread.at().or(ends[0]), None], thread);
    thread.sew(&c.middle(end, 1.0, LINE));
    c.reverse();
    top.sew(&c, [first, ((1.0 - end) * full).max(first + 0.1)], [thread.at(), ends[1]], thread);
}
