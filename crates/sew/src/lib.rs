//! From what the digitizer meant to needle points, for programs that want finished stitches in their files.
//!
//! No embroidery program is known here. Every number means what `docs/FORMAT.md` says. The result is plain and sound sewing; it doesn't try
//! to be the same, stitch by stitch, as what another program would make of the same shapes.
//!
//! ```
//! let doc = embroidery_intent::Document::design("test");
//! let sewn = embroidery_sew::sew(&doc);
//! assert!(sewn.parts.is_empty());
//! ```

mod fill;
mod line;
mod satin;

use embroidery_intent::{After, Area, Document, Object, ObjectKind, Point, Rows, Severity, Size, Stitch, Underlay, UnderlayKind, Underlays, Warning};
use line::{far, first_line, follow, resample};
use plugin_common::column::column;
use plugin_common::geometry::inside;
use plugin_common::overlap::{ground, Shapes};

/// A thread longer than this between two shapes shows, so it is cut.
const LOOSE: f64 = 1.0;
/// The longest stitch machines and machine files can do.
const LONGEST: f64 = 12.0;
/// 10 m; a number beyond it is a mistake in the file.
const FARTHEST: f64 = 1e4;
/// More needle points than this in one object are a mistake too.
const MOST: usize = 1_000_000;

/// How the needle gets to a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// With a stitch.
    Sew,
    /// Without one; the thread stays whole.
    Jump,
    /// Without one, and the thread is cut before.
    Cut,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Needle {
    pub at: Point,
    pub how: How,
}

/// One object, sewn.
#[derive(Debug, Clone)]
pub struct Part<'a> {
    /// Never lettering or a motif: those are sewn as the objects in them.
    pub object: &'a Object,
    pub needles: Vec<Needle>,
    /// This many of them, from the first one on, are underlay and the way to its start.
    pub underlay: usize,
    /// The machine stops after it, although the thread stays the same.
    pub stop: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Sewn<'a> {
    /// In sewing order. A part without needle points isn't in here.
    pub parts: Vec<Part<'a>>,
    /// What is sewn in another way than the document says.
    pub warnings: Vec<Warning>,
}

/// Sews a design. A font has nothing to sew: set a text with it first.
pub fn sew(doc: &Document) -> Sewn<'_> {
    let mut all = Sewn::default();
    let mut list: Vec<(&Object, Option<After>)> = vec![];
    flat(doc.objects.as_deref().unwrap_or_default(), None, &mut list);
    let mut after: Option<(After, &Object)> = None;
    for (i, &(o, then)) in list.iter().enumerate() {
        let next = list.get(i + 1).filter(|n| n.0.thread == o.thread && !matches!(then, Some(After::Trim | After::Stop))).and_then(|n| start_of(n.0));
        let last = all.parts.last().and_then(|p| p.needles.last()).map(|n| n.at);
        let mut thread = Thread::default();
        let worked = object(o, [last, next], &mut thread, &mut all.warnings);
        if !worked || thread.needles.is_empty() {
            all.warnings.push(Warning::new("not-sewn", Severity::Lost, Some(&o.id), "its shape is empty or broken, so there are no stitches for it"));
            continue;
        }
        let (mut needles, mut underlay) = tidy(thread, if o.kind == ObjectKind::Manual { 0.0 } else { line::SHORTEST });
        let start = needles[0].at;
        let how = match (after, last) {
            (Some((_, before)), _) if before.thread != o.thread => How::Cut,
            (Some((After::Trim | After::Stop, _)), _) => How::Cut,
            (Some((After::Jump, _)), _) => How::Jump,
            (Some((After::Sew, _)), Some(_)) => How::Sew,
            (Some((After::Auto, before)), Some(p)) if far(p, start) <= LOOSE || is_hidden([p, start], [before, o]) => How::Sew,
            _ => How::Cut,
        };
        needles[0].how = how;
        if let (How::Sew, Some(p)) = (how, last) {
            // One long stitch to the next object would be too long for a machine.
            let way = resample(&[p, start], LONGEST);
            let more: Vec<Needle> = way[1..way.len() - 1].iter().map(|at| Needle { at: *at, how }).collect();
            underlay += more.len();
            needles.splice(0..0, more);
        }
        let stop = then == Some(After::Stop);
        all.parts.push(Part { object: o, needles, underlay, stop });
        after = Some((then.unwrap_or(After::Auto), o));
    }
    lock(&mut all.parts);
    all
}

/// Lettering and motifs become the objects in them. The last of those takes over what comes after.
fn flat<'a>(objects: &'a [Object], after: Option<Option<After>>, out: &mut Vec<(&'a Object, Option<After>)>) {
    for (i, o) in objects.iter().enumerate() {
        let then = after.filter(|_| i + 1 == objects.len()).unwrap_or(o.after);
        match &o.objects {
            Some(inner) if matches!(o.kind, ObjectKind::Lettering | ObjectKind::Motif) => flat(inner, Some(then), out),
            _ => out.push((o, then)),
        }
    }
}

/// Where it wants to start, if it doesn't matter where it comes from.
fn start_of(o: &Object) -> Option<Point> {
    let start = |d: &String| first_line(d).map(|l| l.0[0]);
    let rails = || o.rails.as_ref().and_then(|r| Some(line::mix(start(&r[0])?, start(&r[1])?, 0.5)));
    o.entry.or_else(rails).or_else(|| o.path.as_ref().or(o.center.as_ref()).and_then(start)).or(o.points.first().copied())
}

/// Whether a thread between two objects lies on what they sew; a little may look out.
fn is_hidden(way: [Point; 2], objects: [&Object; 2]) -> bool {
    const MOST_HIDDEN: f64 = 25.0;
    let long = far(way[0], way[1]);
    if long > MOST_HIDDEN {
        return false;
    }
    let shapes: Shapes = objects.iter().flat_map(|o| ground(o)).collect();
    let on = |p: Point| shapes.iter().any(|s| s.iter().filter(|r| !r.is_empty()).filter(|r| inside(&[r.as_slice(), &r[..1]].concat(), p)).count() % 2 == 1);
    let n = (long / 0.2).ceil() as usize;
    let open = (0..=n).filter(|i| !on(line::mix(way[0], way[1], *i as f64 / n as f64))).count();
    open as f64 * 0.2 <= LOOSE
}

/// Needle points while they are being made.
#[derive(Debug, Default)]
struct Thread {
    needles: Vec<Needle>,
    underlay: usize,
}

impl Thread {
    fn at(&self) -> Option<Point> {
        self.needles.last().map(|n| n.at)
    }
    fn sew(&mut self, points: &[Point]) {
        self.needles.extend(points.iter().map(|at| Needle { at: *at, how: How::Sew }));
    }
    /// To a place that can't be reached unseen.
    fn go(&mut self, to: Point) {
        let how = if self.at().is_none_or(|p| far(p, to) <= LOOSE) { How::Sew } else { How::Cut };
        self.needles.push(Needle { at: to, how });
    }
    /// All so far is under what comes now.
    fn is_under(&mut self) {
        self.underlay = self.needles.len();
    }
}

/// Without points on top of each other, and without stitches no machine can do.
fn tidy(thread: Thread, shortest: f64) -> (Vec<Needle>, usize) {
    let mut out: Vec<Needle> = vec![];
    let mut underlay = 0;
    for (i, n) in thread.needles.into_iter().enumerate() {
        if i == thread.underlay {
            underlay = out.len();
        }
        let from = out.last().map(|l| l.at);
        if n.how != How::Sew || from.is_none_or(|p| far(p, n.at) > shortest) {
            if let Some(p) = from.filter(|p| n.how == How::Sew && far(*p, n.at) > LONGEST) {
                let way = resample(&[p, n.at], LONGEST);
                out.extend(way[1..way.len() - 1].iter().map(|at| Needle { at: *at, how: How::Sew }));
            }
            out.push(n);
        }
    }
    if thread.underlay > 0 && underlay == 0 {
        underlay = out.len();
    }
    (out, underlay)
}

/// Small stitches where a thread starts and where it is cut, so it can't come loose. Stitches that were given one by one stay as they are.
fn lock(parts: &mut [Part]) {
    const LOCK: f64 = 0.7;
    let ends: Vec<bool> = (0..parts.len()).map(|i| parts.get(i + 1).is_none_or(|p| p.needles[0].how == How::Cut)).collect();
    for (part, last) in parts.iter_mut().zip(ends) {
        let set = part.object.stitch.as_ref();
        let wanted = |v: Option<&String>| v.is_none_or(|v| v != "none") && part.object.kind != ObjectKind::Manual;
        let (start, end) = (wanted(set.and_then(|s| s.lock_start.as_ref())), wanted(set.and_then(|s| s.lock_end.as_ref())));
        let old = std::mem::take(&mut part.needles);
        let near = |from: Point, to: Point| {
            let l = far(from, to);
            [0, 1].map(|i| from[i] + (to[i] - from[i]) * (LOCK / l).min(1.0))
        };
        let mut underlay = part.underlay;
        let mut out: Vec<Needle> = Vec::with_capacity(old.len() + 8);
        for (i, n) in old.iter().enumerate() {
            let cut_next = old.get(i + 1).map_or(last, |m| m.how == How::Cut);
            out.push(*n);
            let mut more = vec![];
            if let (true, How::Cut, Some(next)) = (start, n.how, old.get(i + 1).filter(|m| m.how == How::Sew)) {
                more.extend([near(n.at, next.at), n.at]);
            }
            if let (true, true, How::Sew, Some(before)) = (end, cut_next, n.how, i.checked_sub(1).map(|k| old[k])) {
                more.extend([near(n.at, before.at), n.at]);
            }
            if i < part.underlay {
                underlay += more.len();
            }
            out.extend(more.into_iter().map(|at| Needle { at, how: How::Sew }));
        }
        (part.needles, part.underlay) = (out, underlay);
    }
}

fn value(size: &Option<Size>, default: f64, least: f64) -> f64 {
    size.as_ref().and_then(Size::value).filter(|v| v.is_finite()).unwrap_or(default).max(least)
}

fn sound(points: &[Point]) -> bool {
    points.iter().flatten().all(|v| v.is_finite() && v.abs() < FARTHEST)
}

/// false: there is nothing that can be sewn.
fn object(o: &Object, [from, next]: [Option<Point>; 2], thread: &mut Thread, warnings: &mut Vec<Warning>) -> bool {
    let plain = Stitch::default();
    let s = o.stitch.as_ref().unwrap_or(&plain);
    let mut warn = |code: &str, severity, text: &str| warnings.push(Warning::new(code, severity, Some(&o.id), text));
    match o.kind {
        ObjectKind::Manual => {
            thread.sew(&o.points);
            sound(&o.points)
        }
        ObjectKind::Run => {
            let Some((line, _)) = o.path.as_deref().and_then(first_line).filter(|l| sound(&l.0)) else { return false };
            run(&line, s, thread);
            true
        }
        ObjectKind::Satin => {
            let mut sides = None;
            if let Some(area) = &o.outline {
                sides = column(area, &o.rungs).map(|(rails, rungs)| Object { rails: Some(rails), rungs, outline: None, ..o.clone() });
                if sides.is_none() {
                    warn("satin-became-fill", Severity::Changed, "a satin without rails became a fill");
                    let across = o.rungs.first().map_or(0.0, |[a, b]| -(b[1] - a[1]).atan2(b[0] - a[0]).to_degrees());
                    // A zigzag crosses twice before it is back on the same side, a fill counts every row.
                    let spacing_mm = Some(Size::Fixed(value(&s.spacing_mm, satin::SPACING, 0.1) / 2.0));
                    let s = Stitch { spacing_mm, angle_deg: s.angle_deg.or(Some(across)), ..s.clone() };
                    let under = underlay(o, UnderlayKind::Rows, &mut warn);
                    return fill::fill(std::slice::from_ref(area), &s, &under, [o.entry, o.exit], from, thread);
                }
                warn("sides-worked-out", Severity::Changed, "the file only has the outline of this satin; its two sides were worked out from that");
            }
            let o = sides.as_ref().unwrap_or(o);
            let Some(column) = satin::Column::of(o) else { return false };
            let under = underlay(o, UnderlayKind::Center, &mut warn);
            if under.iter().any(|u| u.kind == UnderlayKind::Rows) {
                warn("underlay-left-out", Severity::Lost, "a satin has no underlay in rows");
            }
            satin::satin(column, s, &under, [o.entry, o.exit], [from.or(o.entry), o.exit.or(next)], thread);
            true
        }
        ObjectKind::Fill => {
            if s.rows.is_some_and(|r| r != Rows::Straight) {
                warn("rows-became-straight", Severity::Changed, "rows that aren't straight became straight ones in the stitches");
            }
            let under = underlay(o, UnderlayKind::Rows, &mut warn);
            if under.iter().any(|u| matches!(u.kind, UnderlayKind::Center | UnderlayKind::Zigzag)) {
                warn("underlay-left-out", Severity::Lost, "a fill only has underlay in rows or along its edge");
            }
            fill::fill(&o.areas, s, &under, [o.entry, o.exit], from, thread)
        }
        ObjectKind::Lettering | ObjectKind::Motif => false, // without the shapes that belong to it
    }
}

fn underlay(o: &Object, plain: UnderlayKind, warn: &mut impl FnMut(&str, Severity, &str)) -> Vec<Underlay> {
    match &o.underlay {
        Some(Underlays::List(l)) => l.clone(),
        Some(Underlays::Auto(_)) => {
            let what = if plain == UnderlayKind::Center { "a center line" } else { "one layer of rows" };
            warn("auto-became-fixed", Severity::Changed, &format!("automatic underlay became {what}"));
            vec![Underlay { kind: plain, ..Default::default() }]
        }
        None => vec![],
    }
}

fn run(line: &[Point], s: &Stitch, thread: &mut Thread) {
    let mut points = follow(line, value(&s.length_mm, 2.5, 0.1));
    let bean = s.bean.unwrap_or(0).min(20) as usize;
    if bean > 0 {
        // Every stitch there, back and there again.
        let ways = points.windows(2).flat_map(|w| std::iter::repeat_n([w[0], w[1]], bean).flatten().chain([w[0]]));
        points = ways.chain(points.last().copied()).collect();
    }
    for i in 0..s.repeats.unwrap_or(1).clamp(1, 50) {
        if thread.needles.len() > MOST {
            return;
        }
        thread.sew(&points[usize::from(i > 0)..]);
        points.reverse();
    }
}

/// The first subpath, as areas are stored.
fn rings(area: &Area) -> plugin_common::overlap::Shapes {
    plugin_common::overlap::area(area)
}

#[cfg(test)]
mod tests;
