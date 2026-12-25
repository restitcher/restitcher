//! Rows, back and forth.
//!
//! The rows are cut into sections that can be sewn without a break. Sections that touch each other make a net. The order is chosen so
//! that every way from one section to another runs where rows will still be sewn over it.

use crate::line::{far, resample};
use crate::{rings, sound, value, Thread, LONGEST, LOOSE, MOST};
use crate::settle::{INSET, LINE};
use embroidery_intent::{Area, Point, Stitch, Underlay, UnderlayKind};
use plugin_common::overlap::{grown, Shapes};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub const SPACING: f64 = 0.25;
pub const LENGTH: f64 = 4.0;
/// Between the rows of an underlay, if nothing is said.
pub const UNDER_SPACING: f64 = 2.0;
/// Rows until the needle points line up again.
pub const STAGGER: u32 = 4;
/// No needle point closer to the end of a row than this.
const NEAR_END: f64 = 0.6;
const MOST_ROWS: f64 = 50_000.0;

/// A piece of a row, in a frame where rows run along x.
#[derive(Debug, Clone, Copy)]
struct Span {
    row: usize,
    from: f64,
    to: f64,
}

impl Span {
    /// A little inside, so the way there doesn't look out.
    fn inner(&self) -> (f64, f64) {
        let by = (0.25 * (self.to - self.from)).min(0.4);
        (self.from + by, self.to - by)
    }
}

/// Rows of a shape, in sections.
struct Rows {
    angle: (f64, f64),
    /// Where every row lies.
    heights: Vec<f64>,
    /// One span in each of the rows one after the other.
    sections: Vec<Vec<Span>>,
    /// The sections that touch the first and the last row of each one.
    next: Vec<[Vec<usize>; 2]>,
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    section: usize,
    /// Which of its rows.
    index: usize,
    x: f64,
}

fn turned(p: Point, (sin, cos): (f64, f64)) -> Point {
    [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos]
}

impl Rows {
    fn new(shape: &Shapes, degrees: f64, spacing: f64, spacing_end: Option<f64>, cut: &[Point]) -> Option<Rows> {
        let angle = (degrees % 360.0).to_radians().sin_cos();
        let edges: Vec<[Point; 2]> = shape
            .iter()
            .flatten()
            .flat_map(|r| (0..r.len()).map(|i| [turned(r[i], angle), turned(r[(i + 1) % r.len()], angle)]))
            .collect();
        let (low, high) = edges.iter().fold((f64::MAX, f64::MIN), |(l, h), e| (l.min(e[0][1]), h.max(e[0][1])));
        let tall = high - low;
        if tall.is_nan() || tall <= 0.0 || tall / spacing.min(spacing_end.unwrap_or(spacing)) > MOST_ROWS {
            return None;
        }
        let mut heights = vec![];
        if let Some(end) = spacing_end.filter(|e| (e - spacing).abs() > 1e-3) {
            let mut y = low + spacing / 2.0;
            while y < high {
                heights.push(y);
                y += (spacing + (end - spacing) * (y - low) / tall).max(0.05);
            }
        } else {
            // As far from the edge at the top as at the bottom.
            let n = (tall / spacing).round().max(1.0);
            heights.extend((0..n as usize).map(|k| low + tall / 2.0 + (k as f64 - (n - 1.0) / 2.0) * spacing));
        }
        let mut crossings: Vec<Vec<f64>> = vec![vec![]; heights.len()];
        for [a, b] in &edges {
            let (a, b) = if a[1] <= b[1] { (a, b) } else { (b, a) };
            let first = heights.partition_point(|y| *y < a[1]);
            let end = heights.partition_point(|y| *y < b[1]);
            for k in first..end {
                crossings[k].push(a[0] + (b[0] - a[0]) * (heights[k] - a[1]) / (b[1] - a[1]));
            }
        }
        let mut lines: Vec<Vec<Span>> = vec![];
        for (row, mut xs) in crossings.into_iter().enumerate() {
            xs.sort_by(f64::total_cmp);
            let all = xs.as_chunks::<2>().0.iter().map(|x| Span { row, from: x[0], to: x[1] });
            lines.push(all.filter(|s| s.to - s.from > 0.02).collect());
        }
        // A section also ends where the last stitch is wanted.
        let cuts: Vec<Point> = cut.iter().map(|p| turned(*p, angle)).collect();
        let parts = |row: usize, s: &Span| {
            cuts.iter().any(|p| p[1] >= heights[row - 1] && p[1] < heights[row] && p[0] > s.from - LOOSE && p[0] < s.to + LOOSE)
        };
        let mut sections: Vec<Vec<Span>> = vec![];
        let mut above: Vec<usize> = vec![]; // the sections of the spans in the row before
        let mut touch: Vec<(usize, usize)> = vec![];
        for (row, spans) in lines.iter().enumerate() {
            let before: &[Span] = if row > 0 { &lines[row - 1] } else { &[] };
            let meets = |a: &Span, b: &Span| a.to.min(b.to) - a.from.max(b.from) > 0.02;
            let mut now = vec![];
            for s in spans {
                let up: Vec<usize> = (0..before.len()).filter(|&i| meets(&before[i], s)).collect();
                let alone = matches!(up[..], [i] if spans.iter().filter(|t| meets(&before[i], t)).count() == 1) && !parts(row, s);
                if alone {
                    sections[above[up[0]]].push(*s);
                    now.push(above[up[0]]);
                } else {
                    sections.push(vec![*s]);
                    now.push(sections.len() - 1);
                    touch.extend(up.iter().map(|&i| (above[i], sections.len() - 1)));
                }
            }
            above = now;
        }
        let mut next = vec![[vec![], vec![]]; sections.len()];
        for (a, b) in touch {
            next[a][1].push(b);
            next[b][0].push(a);
        }
        (!sections.is_empty()).then_some(Rows { angle, heights, sections, next })
    }

    fn point(&self, x: f64, row: usize) -> Point {
        turned([x, self.heights[row]], (-self.angle.0, self.angle.1))
    }
    fn span(&self, p: Place) -> Span {
        self.sections[p.section][p.index]
    }

    /// The place inside that is closest to a point.
    fn place(&self, p: Point) -> Place {
        let [x, y] = turned(p, self.angle);
        let mut best = (f64::MAX, Place { section: 0, index: 0, x: 0.0 });
        for (section, spans) in self.sections.iter().enumerate() {
            let (top, end) = (self.heights[spans[0].row], self.heights[spans[spans.len() - 1].row]);
            if (top - y).max(y - end) > best.0 {
                continue;
            }
            for (index, s) in spans.iter().enumerate() {
                let near = x.clamp(s.from, s.to);
                let off = (near - x).hypot(self.heights[s.row] - y);
                if off < best.0 {
                    best = (off, Place { section, index, x: near });
                }
            }
        }
        best.1
    }

    /// Where to leave a section for the next one: in its end row, as close to `x` as both allow.
    fn gate(&self, from: usize, side: usize, to: usize, x: f64) -> Place {
        let index = if side == 0 { 0 } else { self.sections[from].len() - 1 };
        let a = self.sections[from][index];
        let b = if side == 0 { self.sections[to][self.sections[to].len() - 1] } else { self.sections[to][0] };
        let both = Span { row: 0, from: a.from.max(b.from), to: a.to.min(b.to) }.inner();
        Place { section: from, index, x: x.clamp(both.0, both.1.max(both.0)) }
    }

    /// The gates on the shortest way from one place to another, each with the section behind it. None if there is no way that
    /// keeps out of the sections that are `closed`.
    fn route(&self, from: Place, to: Place, closed: &[bool]) -> Option<Vec<(Place, usize, usize)>> {
        type Before = Option<(Place, usize)>;
        let n = self.sections.len();
        let mut best = vec![f64::MAX; n];
        let mut came: Vec<Before> = vec![None; n];
        let mut open = BinaryHeap::from([(Reverse(0u64), from.section)]);
        best[from.section] = 0.0;
        while let Some((Reverse(cost), here)) = open.pop() {
            if here == to.section {
                break;
            }
            if cost as f64 > best[here] * 1000.0 + 1.0 {
                continue;
            }
            let at = came[here].map_or(from, |(gate, side)| self.behind(gate, side, here));
            let p = self.point(at.x, self.span(at).row);
            for side in 0..2 {
                for &there in self.next[here][side].iter().filter(|t| !closed[**t] || **t == to.section) {
                    let gate = self.gate(here, side, there, at.x);
                    let sum = best[here] + far(p, self.point(gate.x, self.span(gate).row)) + 0.01;
                    if sum < best[there] {
                        (best[there], came[there]) = (sum, Some((gate, side)));
                        open.push((Reverse((sum * 1000.0) as u64), there));
                    }
                }
            }
        }
        let mut out = vec![];
        let mut here = to.section;
        while here != from.section {
            let (gate, side) = came[here]?;
            out.push((gate, side, here));
            here = gate.section;
        }
        out.reverse();
        Some(out)
    }

    /// The place next to a gate, in the section behind it.
    fn behind(&self, gate: Place, side: usize, section: usize) -> Place {
        Place { section, index: if side == 0 { self.sections[section].len() - 1 } else { 0 }, x: gate.x }
    }

    /// Stitches that stay inside, without the start.
    fn way(&self, from: Place, to: Place, closed: &[bool]) -> Option<Vec<Point>> {
        let mut out = vec![[from.x, self.heights[self.span(from).row]]];
        let mut here = from;
        for (gate, side, section) in self.route(from, to, closed)? {
            self.within(here, gate, &mut out);
            here = self.behind(gate, side, section);
            out.push([here.x, self.heights[self.span(here).row]]);
        }
        self.within(here, to, &mut out);
        out.dedup_by(|a, b| far(*a, *b) < 1e-6);
        let points = out.windows(2).flat_map(|w| resample(w, LINE).split_off(1));
        Some(points.map(|p| turned(p, (-self.angle.0, self.angle.1))).collect())
    }

    /// From row to row within one section, as straight as its sides allow.
    fn within(&self, from: Place, to: Place, out: &mut Vec<Point>) {
        let spans = &self.sections[from.section];
        let step: isize = if to.index >= from.index { 1 } else { -1 };
        let height = |i: usize| self.heights[spans[i].row];
        let mut start = (from.x, height(from.index));
        let mut slopes = (f64::MIN, f64::MAX);
        let mut i = from.index;
        while i != to.index {
            i = i.wrapping_add_signed(step);
            let (low, high) = if i == to.index { (to.x, to.x) } else { spans[i].inner() };
            let down = (height(i) - start.1).abs().max(1e-9);
            let new = ((low - start.0) / down, (high - start.0) / down);
            if new.0 > slopes.1 + 1e-9 || new.1 < slopes.0 - 1e-9 {
                // Bend one row earlier, as far to that side as it goes.
                let slope = if new.0 > slopes.1 { slopes.1 } else { slopes.0 };
                let y = height(i.wrapping_add_signed(-step));
                start = (start.0 + slope * (y - start.1).abs(), y);
                out.push([start.0, start.1]);
                let down = (height(i) - y).abs().max(1e-9);
                slopes = ((low - start.0) / down, (high - start.0) / down);
            } else {
                slopes = (slopes.0.max(new.0), slopes.1.min(new.1));
            }
        }
        out.push([to.x, height(to.index)]);
    }

    /// Sections and the end each is sewn up to. One comes after all that can only be reached through it, so the way there is
    /// always covered later. The last one ends at `exit`, or else as far from the start as possible.
    fn order(&self, start: Option<Place>, exit: Option<Place>) -> Vec<(usize, usize)> {
        let n = self.sections.len();
        let mut known = vec![false; n];
        let mut groups: Vec<Vec<usize>> = vec![];
        for first in 0..n {
            if !known[first] {
                known[first] = true;
                let mut group = vec![first];
                let mut i = 0;
                while i < group.len() {
                    for &t in self.next[group[i]].iter().flatten() {
                        if !std::mem::replace(&mut known[t], true) {
                            group.push(t);
                        }
                    }
                    i += 1;
                }
                groups.push(group);
            }
        }
        // Most often there is only one group.
        let has = |g: &Vec<usize>, p: Option<Place>| p.is_some_and(|p| g.contains(&p.section));
        groups.sort_by_key(|g| if has(g, exit) { 2 } else { i32::from(!has(g, start)) });
        let mut seen = vec![false; n];
        let mut out = vec![];
        for group in groups {
            let end = |i: usize, side: usize| self.heights[if side == 0 { self.sections[i][0].row } else { self.sections[i][self.sections[i].len() - 1].row }];
            let root = if let Some(p) = exit.filter(|p| group.contains(&p.section)) {
                (p.section, usize::from(2 * p.index >= self.sections[p.section].len()))
            } else {
                let top = group.iter().copied().min_by(|a, b| end(*a, 0).total_cmp(&end(*b, 0))).unwrap_or(0);
                let bottom = group.iter().copied().max_by(|a, b| end(*a, 1).total_cmp(&end(*b, 1))).unwrap_or(0);
                let y = start.filter(|p| group.contains(&p.section)).map_or(end(top, 0), |p| self.heights[self.span(p).row]);
                if y - end(top, 0) <= end(bottom, 1) - y { (bottom, 1) } else { (top, 0) }
            };
            seen[root.0] = true;
            let mut open = vec![(root, 0)];
            while let Some(((section, side), done)) = open.last_mut() {
                let (section, side) = (*section, *side);
                let around = &self.next[section];
                // Those at the end where it stops first: the way back there is open.
                let child = around[side].iter().map(|t| (*t, 1 - side)).chain(around[1 - side].iter().map(|t| (*t, side))).nth(*done);
                *done += 1;
                match child {
                    Some(child) if !std::mem::replace(&mut seen[child.0], true) => open.push((child, 0)),
                    Some(_) => {}
                    None => {
                        out.push((section, side));
                        open.pop();
                    }
                }
            }
        }
        out
    }
}

/// How the rows of a layer are stitched.
struct Look {
    length: f64,
    stagger: usize,
    pull: [f64; 2],
    percent: [f64; 2],
}

impl Look {
    /// The needle points of a row from left to right. Those of the rows next to it are somewhere else.
    fn row(&self, s: &Span) -> Vec<f64> {
        let wide = s.to - s.from;
        let [mut a, mut b] = [0, 1].map(|k| self.pull[k] + self.percent[k] / 100.0 * wide);
        if a + b < 0.1 - wide {
            (a, b) = (0.0, 0.0);
        }
        let (from, to) = (s.from - a, s.to + b);
        if to - from < 0.2 {
            return vec![(from + to) / 2.0];
        }
        let shift = self.length * (s.row % self.stagger) as f64 / self.stagger as f64;
        let near = NEAR_END.min(self.length * 0.3);
        let first = ((from + near - shift) / self.length).ceil();
        let count = (((to - near - shift) / self.length).floor() - first + 1.0).clamp(0.0, 1e5) as usize;
        let inner = (0..count).map(|k| shift + (first + k as f64) * self.length);
        let mut all: Vec<f64> = std::iter::once(from).chain(inner).chain([to]).collect();
        // The first or the last stitch can be too long now.
        for k in [all.len() - 1, 1] {
            if all[k] - all[k - 1] > self.length + 1e-6 {
                all.insert(k, (all[k] + all[k - 1]) / 2.0);
            }
        }
        all
    }
}

/// Sews all rows. `around`: the whole shape, for ways that these rows alone don't offer.
fn layer(rows: &Rows, look: &Look, around: Option<&Rows>, start: Option<Point>, exit: Option<Point>, thread: &mut Thread) {
    let mut here = start.map(|p| rows.place(p));
    let end = exit.map(|p| rows.place(p));
    let order = rows.order(here, end);
    let mut sewn = vec![false; rows.sections.len()];
    let last = order.len() - 1;
    for (i, (section, side)) in order.into_iter().enumerate() {
        if thread.needles.len() > MOST {
            return;
        }
        let spans = &rows.sections[section];
        let count = spans.len();
        let index = if side == 1 { 0 } else { count - 1 };
        let (from, to) = (spans[index].from, spans[index].to);
        let left = match (end, here) {
            // So that it ends on the right side.
            (Some(e), _) if i == last => {
                let s = rows.span(e);
                (e.x - s.from < s.to - e.x) == count.is_multiple_of(2)
            }
            (_, Some(h)) => (h.x - from).abs() <= (h.x - to).abs(),
            _ => true,
        };
        let first = Place { section, index, x: if left { from } else { to } };
        reach(rows, around, here, first, &sewn, thread);
        let mut forward = left;
        for k in 0..count {
            let s = &spans[if side == 1 { k } else { count - 1 - k }];
            let mut xs = look.row(s);
            if !forward {
                xs.reverse();
            }
            forward = !forward;
            let points: Vec<Point> = xs.into_iter().map(|x| rows.point(x, s.row)).collect();
            if let Some(p) = thread.at().filter(|p| k > 0 && far(*p, points[0]) > look.length) {
                let between = resample(&[p, points[0]], look.length);
                thread.sew(&between[1..between.len() - 1]);
            }
            thread.sew(&points);
        }
        sewn[section] = true;
        let s = spans[if side == 1 { count - 1 } else { 0 }];
        here = Some(Place { section, index: if side == 1 { count - 1 } else { 0 }, x: if forward { s.from } else { s.to } });
    }
    if let (Some(p), Some(e), Some(at)) = (exit, end, thread.at()) {
        let edge = rows.point(e.x, rows.span(e).row);
        let p = if far(edge, p) > LOOSE { edge } else { p };
        thread.sew(&resample(&[at, p], look.length.min(LONGEST))[1..]);
    }
}

/// To the start of a section, unseen if that is possible.
fn reach(rows: &Rows, around: Option<&Rows>, here: Option<Place>, to: Place, sewn: &[bool], thread: &mut Thread) {
    let p = rows.point(to.x, rows.span(to).row);
    let Some(at) = thread.at() else { return };
    if far(at, p) < 0.05 {
        return;
    }
    if let Some(way) = here.filter(|h| far(at, rows.point(h.x, rows.span(*h).row)) <= LOOSE).and_then(|h| rows.way(h, to, sewn)) {
        thread.sew(&way);
        return;
    }
    let other = around.and_then(|r| r.way(r.place(at), r.place(p), &vec![false; r.sections.len()]));
    let open = || here.and_then(|h| rows.way(h, to, &vec![false; sewn.len()]));
    match other.or_else(open) {
        Some(way) => thread.sew(&way),
        None => thread.go(p),
    }
}

pub fn fill(areas: &[Area], s: &Stitch, under: &[Underlay], [entry, exit]: [Option<Point>; 2], from: Option<Point>, thread: &mut Thread) -> bool {
    let mut left: Shapes = areas.iter().flat_map(rings).filter(|s| s.first().is_some_and(|r| r.len() > 2) && s.iter().all(|r| sound(r))).collect();
    let off = |shape: &[Vec<Point>], p: Point| {
        let ring = |r: &Vec<Point>| (0..r.len()).map(|i| off_line(p, r[i], r[(i + 1) % r.len()])).fold(f64::MAX, f64::min);
        shape.iter().map(ring).fold(f64::MAX, f64::min)
    };
    // The one with the end comes last.
    let last = exit.and_then(|p| (0..left.len()).min_by(|a, b| off(&left[*a], p).total_cmp(&off(&left[*b], p)))).filter(|_| left.len() > 1).map(|i| left.remove(i));
    let angle = s.angle_deg.filter(|a| a.is_finite()).unwrap_or(0.0);
    let look = Look {
        length: value(&s.length_mm, LENGTH, 0.5).min(LONGEST),
        stagger: s.stagger.unwrap_or(STAGGER).clamp(1, 100) as usize,
        pull: s.pull_mm.unwrap_or_default(),
        percent: s.pull_percent.unwrap_or_default(),
    };
    let mut begin = entry;
    while !left.is_empty() || last.is_some() {
        let from = begin.take().or(thread.at()).or(from);
        let shape = if left.is_empty() {
            break;
        } else {
            let next = from.and_then(|p| (0..left.len()).min_by(|a, b| off(&left[*a], p).total_cmp(&off(&left[*b], p)))).unwrap_or(0);
            left.remove(next)
        };
        let exit = exit.filter(|_| left.is_empty() && last.is_none());
        one(&vec![shape], angle, s, &look, under, from, exit, thread);
    }
    if let Some(shape) = last {
        let from = begin.or(thread.at()).or(from);
        one(&vec![shape], angle, s, &look, under, from, exit, thread);
    }
    !thread.needles.is_empty()
}

#[allow(clippy::too_many_arguments)]
fn one(shape: &Shapes, angle: f64, s: &Stitch, look: &Look, under: &[Underlay], from: Option<Point>, exit: Option<Point>, thread: &mut Thread) {
    let is_first = thread.needles.is_empty();
    let Some(rows) = Rows::new(shape, angle, value(&s.spacing_mm, SPACING, 0.05), s.spacing_end_mm.map(|v| v.max(0.05)), exit.as_slice()) else { return };
    let start = from.map(|p| rows.place(p)).map(|p| rows.point(p.x, rows.span(p).row));
    if let Some(p) = start {
        thread.go(p);
    }
    for u in under.iter().filter(|u| u.kind == UnderlayKind::Edge) {
        let inner = grown(shape, -u.inset_mm.unwrap_or(INSET).max(0.01));
        for ring in inner.iter().flatten().filter(|r| r.len() > 2) {
            let near = thread.at().unwrap_or(ring[0]);
            let k = (0..ring.len()).min_by(|a, b| far(ring[*a], near).total_cmp(&far(ring[*b], near))).unwrap_or(0);
            let line: Vec<Point> = ring[k..].iter().chain(&ring[..=k]).copied().collect();
            around(&rows, line[0], thread);
            thread.sew(&crate::line::follow(&line, u.length_mm.unwrap_or(LINE).max(0.3)));
        }
    }
    for u in under.iter().filter(|u| u.kind == UnderlayKind::Rows) {
        let inset = u.inset_mm.unwrap_or(0.0).max(0.0);
        let inner = if inset > 0.0 { grown(shape, -inset) } else { shape.clone() };
        let below = Rows::new(&inner, u.angle_deg.filter(|a| a.is_finite()).unwrap_or(angle + 90.0), value(&u.spacing_mm, UNDER_SPACING, 0.2), None, &[]);
        let Some(below) = below else { continue };
        let look = Look { length: u.length_mm.unwrap_or(LENGTH).clamp(0.5, LONGEST), stagger: 4, pull: [0.0; 2], percent: [0.0; 2] };
        for _ in 0..u.repeats.unwrap_or(1).clamp(1, 10) {
            layer(&below, &look, Some(&rows), thread.at(), None, thread);
        }
    }
    if is_first {
        thread.is_under();
    }
    layer(&rows, look, None, thread.at(), exit, thread);
}

fn around(rows: &Rows, to: Point, thread: &mut Thread) {
    let Some(at) = thread.at() else { return };
    match rows.way(rows.place(at), rows.place(to), &vec![false; rows.sections.len()]) {
        Some(way) => thread.sew(&way),
        None => thread.go(to),
    }
}

fn off_line(p: Point, a: Point, b: Point) -> f64 {
    let (d, l) = ([b[0] - a[0], b[1] - a[1]], far(a, b).powi(2));
    let t = if l > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
    far(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}
