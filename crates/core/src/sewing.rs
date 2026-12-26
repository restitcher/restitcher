//! Compares two sewn files (DST, which every embroidery program can export): the original, sewn by its own program, and the converted
//! design, sewn by the other one. Finds what reading back our own output can't: wrong units, defaults and angles, a layer too many,
//! threads that show.

use crate::Error;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::path::Path;

type Point = [f64; 2];
type Cell = (i32, i32);

/// A thread longer than this between two shapes shows, unless it is cut.
const LOOSE: f64 = 1.0;
/// Layers and directions are compared in squares of this size.
const CELL: f64 = 2.0;
/// As large as this, a place with another number of layers is no accident (mm2).
const PATCH: f64 = 12.0;
/// More thread than this in the wrong place, or half a percent, isn't only an edge or a way between two shapes (mm).
const MISPLACED: f64 = 20.0;

/// What a file sews.
#[derive(Debug, Default)]
pub struct Sewn {
    /// One list for each color, with the threads that were sewn without a jump. In mm, y down.
    pub colors: Vec<Vec<Vec<Point>>>,
    pub trims: usize,
    pub loose: Vec<[Point; 2]>,
}

/// `failed` and `look_at` are sentences; one that starts with a space says where the one before it is.
#[derive(Debug, Serialize)]
pub struct Comparison {
    /// The original first, then the converted design.
    pub stitches: [usize; 2],
    pub thread_m: [f64; 2],
    pub size_mm: [Point; 2],
    pub colors: [usize; 2],
    pub trims: [usize; 2],
    pub loose_threads: [usize; 2],
    /// Threads of the converted design on their own, where the original leaves the cloth bare.
    pub stray_threads: usize,
    /// Thread where the other one leaves the cloth bare: what is missing, and what is too much.
    pub only_here_mm: [f64; 2],
    /// How much of the sewn surface is the same, 0 to 1.
    pub same_area: f64,
    /// Half of the surface is closer to the original direction than this, in degrees.
    pub direction_off: f64,
    /// Any of these has to be fixed, or explained by a warning of the plugin.
    pub failed: Vec<String>,
    /// These may be right: two programs never sew exactly the same.
    pub look_at: Vec<String>,
    #[serde(skip)]
    patches: Vec<Vec<Cell>>,
    #[serde(skip)]
    strays: Vec<[Point; 2]>,
    #[serde(skip)]
    missing: Vec<[Point; 2]>,
    #[serde(skip)]
    shift: Point,
}

fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Sewn {
    pub fn open(file: &Path) -> Result<Sewn, Error> {
        let raw = std::fs::read(file).map_err(|e| Error::File(format!("{}: {e}", file.display())))?;
        let sewn = Sewn::dst(&raw).ok_or_else(|| Error::File(format!("{} is not a DST file", file.display())))?;
        if sewn.segments().next().is_none() {
            return Err(Error::File(format!("{} has no stitches", file.display())));
        }
        Ok(sewn)
    }

    /// None if it isn't a DST file.
    pub fn dst(raw: &[u8]) -> Option<Sewn> {
        if !raw.starts_with(b"LA:") || raw.len() < 512 {
            return None;
        }
        // Where the needle first goes down a thread starts. Some programs do the last part of a move, or a whole one, with a stitch.
        let mut s = Sewn { colors: vec![vec![vec![]]], ..Default::default() };
        let (mut at, mut last, mut jumps) = ([0i32; 2], None, 0);
        let mut uncut = vec![]; // with the color and the piece of thread that come after it
        for t in raw[512..].as_chunks::<3>().0 {
            if t[2] == 0xf3 {
                break;
            }
            let bit = |byte: usize, n: u8| i32::from(t[byte] >> n & 1);
            let sum = |plus: [(usize, u8); 5], minus: [(usize, u8); 5]| {
                let part = |l: [(usize, u8); 5]| l.iter().zip([1, 3, 9, 27, 81]).map(|(&(b, n), v)| bit(b, n) * v).sum::<i32>();
                part(plus) - part(minus)
            };
            at[0] += sum([(0, 0), (1, 0), (0, 2), (1, 2), (2, 2)], [(0, 1), (1, 1), (0, 3), (1, 3), (2, 3)]);
            at[1] -= sum([(0, 7), (1, 7), (0, 5), (1, 5), (2, 5)], [(0, 6), (1, 6), (0, 4), (1, 4), (2, 4)]);
            let p = at.map(|v| f64::from(v) / 10.0);
            if t[2] & 0xc0 == 0xc0 {
                s.colors.push(vec![vec![]]);
                (last, jumps) = (None, 0); // a color change cuts the thread
            } else if t[2] & 0x80 != 0 {
                s.colors.last_mut()?.push(vec![]);
                jumps += 1;
            } else {
                if let (Some(q), true) = (last, jumps > 0) {
                    // DST has no trim of its own. Three or more jumps, more than the distance needs, mean one.
                    let needed = (far(q, p) / 12.1).ceil().max(1.0) as usize;
                    if jumps >= 3 && jumps > needed {
                        s.trims += 1;
                    } else if far(q, p) > LOOSE {
                        uncut.push(([q, p], s.colors.len() - 1, s.colors.last()?.len() - 1));
                    }
                }
                s.colors.last_mut()?.last_mut()?.push(p);
                (last, jumps) = (Some(p), 0);
            }
        }
        if !uncut.is_empty() {
            // What is sewn later, from that piece on, hides a thread. Up to `LOOSE` of it may look out.
            let pieces = s.colors.iter().enumerate().flat_map(|(c, l)| l.iter().enumerate().map(move |(k, l)| (l, (c, k))));
            let all = Nearby::new(0.4, pieces.flat_map(|(l, which)| l.windows(2).map(move |w| ([w[0], w[1]], which))));
            s.loose = uncut.into_iter().filter(|(way, color, piece)| all.in_the_open(*way, |which| which >= (*color, *piece)) > LOOSE).map(|x| x.0).collect();
        }
        s.colors.iter_mut().for_each(|c| c.retain(|l| l.len() > 1));
        s.colors.retain(|c| !c.is_empty());
        Some(s)
    }

    fn segments(&self) -> impl Iterator<Item = [Point; 2]> + '_ {
        self.colors.iter().flatten().flat_map(|l| l.windows(2).map(|w| [w[0], w[1]])).filter(|[a, b]| a != b)
    }

    fn frame(&self) -> [Point; 2] {
        let start = [[f64::MAX; 2], [f64::MIN; 2]];
        self.segments().flatten().fold(start, |[l, h], p| [[l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]])
    }

    fn along(&self, step: f64) -> impl Iterator<Item = (Point, f64, [Point; 2])> + '_ {
        steps(self.segments(), step)
    }
}

/// Points of threads in squares, so that only the ones around a place have to be looked at. `T` says which thread it is.
struct Nearby<T> {
    near: f64,
    squares: HashMap<[i64; 2], Vec<(Point, T)>>,
}

impl<T: Copy> Nearby<T> {
    fn new(near: f64, threads: impl Iterator<Item = ([Point; 2], T)>) -> Nearby<T> {
        let mut all = Nearby { near, squares: HashMap::new() };
        for (thread, what) in threads {
            for (p, ..) in steps(std::iter::once(thread), 0.2) {
                all.squares.entry(all.square(p)).or_default().push((p, what));
            }
        }
        all
    }

    fn square(&self, p: Point) -> [i64; 2] {
        p.map(|v| (v / self.near).floor() as i64)
    }

    /// How many mm of a thread have none of the wanted ones next to them.
    fn in_the_open(&self, way: [Point; 2], wanted: impl Fn(T) -> bool) -> f64 {
        let hides = |p: Point| around(self.square(p)).filter_map(|s| self.squares.get(&s)).flatten().any(|(q, what)| far(p, *q) <= self.near && wanted(*what));
        steps(std::iter::once(way), 0.1).filter(|(p, ..)| !hides(*p)).map(|x| x.1).sum()
    }
}

fn around([x, y]: [i64; 2]) -> impl Iterator<Item = [i64; 2]> {
    (-1..=1).flat_map(move |i| (-1..=1).map(move |j| [x + i, y + j]))
}

fn cell(p: Point, shift: Point, size: f64) -> Cell {
    (((p[0] + shift[0]) / size).floor() as i32, ((p[1] + shift[1]) / size).floor() as i32)
}

/// The thread is about 0.4 mm wide.
fn covered(points: &[Point], shift: Point) -> Cells {
    let four = |(x, y): Cell| [(x, y), (x - 1, y), (x, y - 1), (x - 1, y - 1)];
    let at = |p: &Point| cell([p[0] + 0.1, p[1] + 0.1], shift, 0.2);
    let (low, high) = points.iter().map(at).fold(((i32::MAX, i32::MAX), (i32::MIN, i32::MIN)), |(l, h), (x, y)| ((l.0.min(x), l.1.min(y)), (h.0.max(x), h.1.max(y))));
    if points.is_empty() {
        return Cells::default();
    }
    let from = (low.0 - 1, low.1 - 1);
    let size = ((high.0 - from.0 + 1) as usize, (high.1 - from.1 + 1) as usize);
    let mut all = Cells { from, size, set: vec![false; size.0 * size.1], len: 0 };
    for c in points.iter().flat_map(|p| four(at(p))) {
        if let Some(i) = all.index(c) {
            all.len += usize::from(!all.set[i]);
            all.set[i] = true;
        }
    }
    all
}

/// A set of squares, as fast as a picture: comparing looks at the same ones many hundred times.
#[derive(Default)]
struct Cells {
    from: Cell,
    size: (usize, usize),
    set: Vec<bool>,
    len: usize,
}

impl Cells {
    fn index(&self, (x, y): Cell) -> Option<usize> {
        let (x, y) = (usize::try_from(x - self.from.0).ok()?, usize::try_from(y - self.from.1).ok()?);
        (x < self.size.0 && y < self.size.1).then(|| y * self.size.0 + x)
    }

    fn contains(&self, c: &Cell) -> bool {
        self.index(*c).is_some_and(|i| self.set[i])
    }

    /// How many are in both.
    fn shared(&self, other: &Cells) -> usize {
        let row = self.size.0.max(1);
        self.set.iter().enumerate().filter(|(i, on)| **on && other.contains(&((i % row) as i32 + self.from.0, (i / row) as i32 + self.from.1))).count()
    }
}

/// Thread that runs for a while where the other design has none within half a millimetre.
#[derive(Default)]
struct Bare {
    /// All of it, in mm.
    length: f64,
    /// The runs, from and to, with nothing else next to them. Where others lie next to it, it is the edge of a shape.
    alone: Vec<[Point; 2]>,
}

/// Some programs turn a short jump into a stitch, so a thread between two shapes isn't always a jump.
fn bare(other: &Cells, s: &Sewn, shift: Point) -> Bare {
    const REACH: i32 = 3;
    const LONG: f64 = 0.8;
    let own = covered(&s.along(0.1).map(|x| x.0).collect::<Vec<_>>(), shift);
    let near = |(x, y): Cell| (-REACH..=REACH).any(|i| (-REACH..=REACH).any(|j| i * i + j * j <= REACH * REACH && other.contains(&(x + i, y + j))));
    let alone = |p: Point, [a, b]: [Point; 2]| {
        let l = far(a, b);
        let side = [(b[1] - a[1]) / l * 0.7, (a[0] - b[0]) / l * 0.7];
        [1.0, -1.0].iter().all(|s| !own.contains(&cell([p[0] + side[0] * s, p[1] + side[1] * s], shift, 0.2)))
    };
    let mut known: HashMap<Cell, bool> = HashMap::new();
    let mut all = Bare::default();
    for line in s.colors.iter().flatten() {
        // From where on the thread is over bare cloth, and how much of that lies on its own.
        let mut run: Option<(Point, f64, f64)> = None;
        let mut last = line[0];
        let mut end = |run: &mut Option<(Point, f64, f64)>, to: Point| {
            let Some((from, length, on_its_own)) = run.take().filter(|r| r.1 >= LONG) else { return };
            all.length += length;
            if on_its_own >= LONG {
                all.alone.push([from, to]);
            }
        };
        for (p, l, stitch) in steps(line.windows(2).map(|w| [w[0], w[1]]).filter(|[a, b]| a != b), 0.1) {
            let c = cell(p, shift, 0.2);
            if *known.entry(c).or_insert_with(|| near(c)) {
                end(&mut run, last);
            } else {
                let r = run.get_or_insert((p, 0.0, 0.0));
                r.1 += l;
                r.2 += if alone(p, stitch) { l } else { 0.0 };
            }
            last = p;
        }
        end(&mut run, last);
    }
    all
}

/// Points every `step` mm along the stitches, with the length each one stands for and its stitch.
fn steps(stitches: impl Iterator<Item = [Point; 2]>, step: f64) -> impl Iterator<Item = (Point, f64, [Point; 2])> {
    stitches.flat_map(move |[a, b]| {
        let l = far(a, b);
        let n = (l / step).ceil().max(1.0);
        (0..n as usize).map(move |k| {
            let u = (k as f64 + 0.5) / n;
            ([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u], l / n, [a, b])
        })
    })
}

/// Thread in every square, in mm per mm2.
fn density(s: &Sewn, shift: Point) -> HashMap<Cell, f64> {
    let mut f = HashMap::new();
    s.along(0.4).for_each(|(p, l, _)| *f.entry(cell(p, shift, CELL)).or_default() += l / (CELL * CELL));
    f
}

/// The direction most of the thread in a square has, in degrees; nothing where it has none.
fn direction(s: &Sewn, shift: Point) -> HashMap<Cell, f64> {
    let mut f: HashMap<Cell, [f64; 3]> = HashMap::new();
    for (p, l, [a, b]) in s.along(1.0).filter(|(_, _, [a, b])| far(*a, *b) >= 0.8) {
        let turn = 2.0 * (b[1] - a[1]).atan2(b[0] - a[0]); // back and forth are the same
        let v = f.entry(cell(p, shift, CELL)).or_default();
        *v = [v[0] + turn.cos() * l, v[1] + turn.sin() * l, v[2] + l];
    }
    let clear = f.into_iter().filter(|(_, v)| v[2] > 4.0 && v[0].hypot(v[1]) > 0.5 * v[2]);
    clear.map(|(c, v)| (c, (v[1].atan2(v[0]) / 2.0).to_degrees())).collect()
}

fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// Neighboring squares that belong together, the largest first.
fn patches(mut open: HashSet<Cell>) -> Vec<Vec<Cell>> {
    let mut all = vec![];
    while let Some(&first) = open.iter().min() {
        open.remove(&first);
        let mut patch = vec![first];
        let mut i = 0;
        while i < patch.len() {
            let (x, y) = patch[i];
            patch.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)].into_iter().filter(|c| open.remove(c)));
            i += 1;
        }
        all.push(patch);
    }
    all.sort_by_key(|p| std::cmp::Reverse(p.len()));
    all
}

pub fn compare(original: &Sewn, converted: &Sewn) -> Comparison {
    let (a, b) = (original.frame(), converted.frame());
    let size = |f: [Point; 2]| [f[1][0] - f[0][0], f[1][1] - f[0][1]];
    // Programs put the start of a file in different places, so the best fit counts.
    let points = |s: &Sewn| s.along(0.1).map(|x| x.0).collect::<Vec<_>>();
    let (here, there) = (covered(&points(original), [0.0; 2]), points(converted));
    let center = [0, 1].map(|i| (a[0][i] + a[1][i] - b[0][i] - b[1][i]) / 2.0);
    let around = |[x, y]: Point, n: i32, step: f64| -> Vec<Point> {
        (-n..=n).flat_map(|i| (-n..=n).map(move |j| [x + f64::from(i) * step, y + f64::from(j) * step])).collect()
    };
    let best = |list: Vec<Point>, rate: &dyn Fn(Point) -> f64| {
        list.into_iter().map(|p| (rate(p), p)).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((0.0, center))
    };
    // If the sizes are the same, so are the places; looking further would only find where the lines of a net happen to fit each other.
    let reach = [0, 1].map(|i| (size(a)[i] - size(b)[i]).abs() / 2.0).into_iter().fold(0.0, f64::max).min(3.0);
    // First how much of the thread falls on the original, in steps narrower than a thread.
    let some: Vec<Point> = there.iter().step_by(7).copied().collect();
    let hits = |by: Point| some.iter().filter(|p| here.contains(&cell(**p, by, 0.2))).count() as f64 / some.len() as f64 - 0.01 * far(by, center);
    let (_, near) = best(around(center, (reach / 0.25).ceil() as i32, 0.25), &hits);
    let same = |by: Point| {
        let other = covered(&there, by);
        let both = here.shared(&other) as f64;
        both / (here.len as f64 + other.len as f64 - both)
    };
    let (_, near) = best(around(near, 1, 0.2), &same);
    let (same_area, shift) = best(around(near, 1, 0.1), &same);
    let (f, g) = (direction(original, [0.0; 2]), direction(converted, shift));
    let turned = f.iter().filter_map(|(c, v)| Some(((v - g.get(c)? + 90.0).rem_euclid(180.0) - 90.0).abs()));
    let direction_off = middle(turned.collect());

    let mut c = Comparison {
        stitches: [original, converted].map(|s| s.segments().count()),
        thread_m: [original, converted].map(|s| s.segments().map(|[a, b]| far(a, b)).sum::<f64>() / 1000.0),
        size_mm: [size(a), size(b)],
        colors: [original.colors.len(), converted.colors.len()],
        trims: [original.trims, converted.trims],
        loose_threads: [original.loose.len(), converted.loose.len()],
        stray_threads: 0,
        only_here_mm: [0.0; 2],
        same_area,
        direction_off,
        failed: vec![],
        look_at: vec![],
        patches: vec![],
        strays: vec![],
        missing: vec![],
        shift,
    };
    let (lost, added) = (bare(&covered(&there, shift), original, [0.0; 2]), bare(&here, converted, shift));
    (c.missing, c.strays) = (lost.alone, added.alone);
    c.stray_threads = c.strays.len();
    c.only_here_mm = [lost.length, added.length];
    let (f, g) = (density(original, [0.0; 2]), density(converted, shift));
    let layer = 0.6 * middle(f.values().copied().collect());
    let at = |f: &HashMap<Cell, f64>, c: Cell| f.get(&c).copied().unwrap_or(0.0);
    // Next to an edge a square has less thread only because of where the grid is, so its neighbors count too.
    let most = |f: &HashMap<Cell, f64>, (x, y): Cell| [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].iter().map(|d| at(f, (x + d.0, y + d.1))).fold(0.0, f64::max);
    let cells: HashSet<Cell> = f.keys().chain(g.keys()).copied().collect();
    let place = |p: Point| format!("{:.0} mm from the left, {:.0} mm from the top", p[0] - a[0][0], p[1] - a[0][1]);
    let listed = |threads: &[[Point; 2]]| -> Vec<String> {
        let one = |[p, q]: &[Point; 2]| format!("  {:.1} mm, from {}", far(*p, *q), place([p[0] + shift[0], p[1] + shift[1]]));
        threads.iter().take(5).map(one).collect()
    };
    for (what, few, many) in [("much more", &f, &g), ("much less", &g, &f)] {
        let mut found: Vec<Vec<Cell>> = patches(cells.iter().filter(|c| at(many, **c) - most(few, **c) > layer).copied().collect());
        let mm2 = |p: &Vec<Cell>| p.len() as f64 * CELL * CELL;
        found.retain(|p| mm2(p) >= PATCH);
        if found.is_empty() {
            continue;
        }
        let all: f64 = found.iter().map(mm2).sum();
        c.failed.push(format!("{what} thread than the original on {all:.0} mm2: a layer, a fill or a setting?"));
        c.failed.extend(found.iter().take(5).map(|p| {
            let sum = p.iter().fold([0.0; 2], |s, c| [s[0] + f64::from(c.0), s[1] + f64::from(c.1)]);
            format!("  {:.0} mm2 around {}", mm2(p), place(sum.map(|v| (v / p.len() as f64 + 0.5) * CELL)))
        }));
        c.patches.extend(found);
    }
    let [w, h] = [0, 1].map(|i| c.size_mm[1][i] - c.size_mm[0][i]);
    if w.abs().max(h.abs()) > 1.5 {
        c.failed.push(format!("the size is off by {w:+.1} x {h:+.1} mm"));
    }
    if c.colors[0] != c.colors[1] {
        c.failed.push(format!("{} colors in a row became {}", c.colors[0], c.colors[1]));
    }
    // Unless a thread lies there the same way in the original, sewn or not: within 14 degrees.
    let turned = |[a, b]: [Point; 2]| [0, 1].map(|i| (b[i] - a[i]) / far(a, b));
    let long = original.segments().chain(original.loose.iter().copied()).filter(|[a, b]| !converted.loose.is_empty() && far(*a, *b) > LOOSE);
    let there = Nearby::new(0.5, long.map(|t| (t, turned(t))));
    let is_new = |w: &&[Point; 2]| {
        let way = w.map(|p| [p[0] + shift[0], p[1] + shift[1]]);
        let [x, y] = turned(way);
        there.in_the_open(way, |[u, v]| (x * u + y * v).abs() > 0.97) > LOOSE
    };
    let new: Vec<[Point; 2]> = converted.loose.iter().filter(is_new).copied().collect();
    if !new.is_empty() && converted.loose.len() > original.loose.len() {
        c.failed.push(format!("threads between shapes that aren't cut: {}, in the original {}", converted.loose.len(), original.loose.len()));
        c.failed.extend(listed(&new));
    }
    if !c.strays.is_empty() {
        c.failed.push(format!("threads on their own over cloth that is bare in the original: {}", c.strays.len()));
        c.failed.extend(listed(&c.strays));
    }
    for (what, mm, all) in [("is missing", c.only_here_mm[0], c.thread_m[0]), ("lies where the original has none", c.only_here_mm[1], c.thread_m[0])] {
        let text = format!("{mm:.0} mm of thread {what}");
        if mm > MISPLACED.max(all * 1000.0 * 0.005) {
            c.failed.push(text);
        } else if mm > MISPLACED / 4.0 {
            c.look_at.push(text);
        }
    }
    if direction_off > 10.0 {
        c.failed.push(format!("the stitches run {direction_off:.0} degrees off in the middle of the range"));
    }
    let off = |v: [f64; 2]| (v[1] / v[0] - 1.0) * 100.0;
    let thread = off(c.thread_m);
    if thread.abs() > 25.0 {
        c.failed.push(format!("{thread:+.0}% thread"));
    } else if thread.abs() > 10.0 {
        c.look_at.push(format!("{thread:+.0}% thread"));
    }
    let count = off(c.stitches.map(|n| n as f64));
    if count.abs() > 25.0 {
        c.look_at.push(format!("{count:+.0}% stitches: another stitch length or spacing?"));
    }
    if same_area < 0.85 {
        c.look_at.push(format!("only {:.0}% of the covered area is the same; thin lines and open fills always give less", same_area * 100.0));
    }
    if c.trims[1] > c.trims[0] + 2 {
        c.look_at.push(format!("{} cuts became {}", c.trims[0], c.trims[1]));
    }
    c
}

/// Both next to each other as an SVG; what is missing is marked in the first one, the rest in the second.
pub fn picture(original: &Sewn, converted: &Sewn, c: &Comparison) -> String {
    const COLORS: [&str; 8] = ["#1d3557", "#e07a2f", "#2a9d5c", "#b5352b", "#7a4fa3", "#b08a00", "#0a8a9a", "#555555"];
    let [low, high] = original.frame();
    let (w, h) = (high[0] - low[0] + 8.0, high[1] - low[1] + 12.0);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1600\" viewBox=\"0 0 {:.1} {h:.1}\">\n<rect width=\"100%\" height=\"100%\" fill=\"#eef1f4\"/>\n",
        w * 2.0
    );
    let title = (h / 20.0).clamp(1.5, 4.0);
    for (n, (sewn, name, by)) in [(original, "original", [0.0; 2]), (converted, "converted", c.shift)].into_iter().enumerate() {
        let put = |p: Point| format!("{:.2},{:.2}", p[0] + by[0] - low[0] + 4.0 + w * n as f64, p[1] + by[1] - low[1] + 8.0);
        writeln!(s, "<text x=\"{:.1}\" y=\"5\" font-family=\"sans-serif\" font-size=\"{title:.1}\">{name}</text>", w * n as f64 + 4.0).unwrap();
        for (i, color) in sewn.colors.iter().enumerate() {
            let lines: Vec<String> = color.iter().map(|l| format!("M {}", l.iter().map(|p| put(*p)).collect::<Vec<_>>().join(" "))).collect();
            let hex = COLORS[i % COLORS.len()];
            writeln!(s, "<path fill=\"none\" stroke=\"{hex}\" stroke-width=\"0.2\" d=\"{}\"/>", lines.join(" ")).unwrap();
        }
        for [p, q] in c.missing.iter().filter(|_| n == 0) {
            writeln!(s, "<path fill=\"none\" stroke=\"#ff0000\" stroke-width=\"0.7\" d=\"M {} {}\"/>", put(*p), put(*q)).unwrap();
        }
        if n == 1 {
            for [p, q] in sewn.loose.iter().filter(|_| c.loose_threads[1] > c.loose_threads[0]).chain(&c.strays) {
                writeln!(s, "<path fill=\"none\" stroke=\"#ff0000\" stroke-width=\"0.7\" d=\"M {} {}\"/>", put(*p), put(*q)).unwrap();
            }
            for (x, y) in c.patches.iter().flatten() {
                let (x, y) = (f64::from(*x) * CELL - low[0] + 4.0 + w, f64::from(*y) * CELL - low[1] + 8.0);
                writeln!(s, "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{CELL}\" height=\"{CELL}\" fill=\"#ff0000\" fill-opacity=\"0.35\"/>").unwrap();
            }
        }
    }
    s + "</svg>\n"
}

/// What to print.
pub fn text(c: &Comparison) -> String {
    let mut rows: BTreeMap<usize, [String; 3]> = BTreeMap::new();
    let mut row = |name: &str, v: [String; 2]| rows.insert(rows.len(), [name.into(), v[0].clone(), v[1].clone()]);
    row("", ["original".into(), "converted".into()]);
    row("size, mm", c.size_mm.map(|s| format!("{:.1} x {:.1}", s[0], s[1])));
    row("stitches", c.stitches.map(|n| n.to_string()));
    row("thread, m", c.thread_m.map(|n| format!("{n:.2}")));
    row("colors in a row", c.colors.map(|n| n.to_string()));
    row("cuts", c.trims.map(|n| n.to_string()));
    row("loose threads", c.loose_threads.map(|n| n.to_string()));
    row("only here, mm", c.only_here_mm.map(|n| format!("{n:.0}")));
    let mut s: String = rows.values().map(|r| format!("  {:<18}{:>14}{:>14}\n", r[0], r[1], r[2])).collect();
    writeln!(s, "  same area {:.0}%, direction {:.0} degrees off", c.same_area * 100.0, c.direction_off).unwrap();
    c.failed.iter().for_each(|f| writeln!(s, "  {} {f}", if f.starts_with(' ') { "       " } else { "FAILED:" }).unwrap());
    c.look_at.iter().for_each(|f| writeln!(s, "  look at: {f}").unwrap());
    s + if c.failed.is_empty() { "passed\n" } else { "not passed\n" }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DST file from lists of points in tenths of a millimetre, y up; `cut` before a list means three jumps instead of one.
    fn dst(lists: &[(&[[i32; 2]], bool)]) -> Sewn {
        fn step(out: &mut Vec<u8>, at: &mut [i32; 2], to: [i32; 2], jump: bool) {
            while *at != to {
                let d = [0, 1].map(|i| (to[i] - at[i]).clamp(-121, 121));
                let mut t = [0u8, 0, 3];
                let mut set = |mut v: i32, plus: [(usize, u8); 5], minus: [(usize, u8); 5]| {
                    for k in 0..5 {
                        let digit = (v + 1).rem_euclid(3) - 1;
                        v = (v - digit) / 3;
                        let (b, n) = if digit > 0 { plus[k] } else { minus[k] };
                        t[b] |= u8::from(digit != 0) << n;
                    }
                };
                set(d[0], [(0, 0), (1, 0), (0, 2), (1, 2), (2, 2)], [(0, 1), (1, 1), (0, 3), (1, 3), (2, 3)]);
                set(d[1], [(0, 7), (1, 7), (0, 5), (1, 5), (2, 5)], [(0, 6), (1, 6), (0, 4), (1, 4), (2, 4)]);
                t[2] |= if jump { 0x80 } else { 0 };
                out.extend(t);
                *at = [at[0] + d[0], at[1] + d[1]];
            }
        }
        let mut raw = b"LA:test".to_vec();
        raw.resize(512, b' ');
        let mut at = [0; 2];
        for (list, cut) in lists {
            if *cut {
                raw.extend([0, 0, 0x83, 0, 0, 0x83, 0, 0, 0x83]);
            }
            step(&mut raw, &mut at, list[0], true);
            raw.extend([0, 0, 3]);
            list.iter().for_each(|p| step(&mut raw, &mut at, *p, false));
        }
        raw.extend([0, 0, 0xf3]);
        Sewn::dst(&raw).unwrap()
    }

    /// As one program writes it: a cut, or another color, and then the way to the next shape as a single stitch.
    #[test]
    fn a_move_that_ends_with_a_stitch_is_no_thread() {
        let head = || {
            let mut raw = b"LA:test".to_vec();
            raw.resize(512, b' ');
            raw.extend([[0, 0, 3], [1, 0, 3], [1, 0, 3]].concat());
            raw
        };
        let far = [[0, 0, 0x07], [1, 0, 3], [1, 0, 3], [0, 0, 0xf3]].concat(); // 8.1 mm to the right
        let cut = Sewn::dst(&[head(), [[0, 0, 0x83]; 3].concat(), far.clone()].concat()).unwrap();
        assert_eq!((cut.trims, cut.loose.len(), cut.segments().count()), (1, 0, 4));
        let color = Sewn::dst(&[head(), vec![0, 0, 0xc3], far].concat()).unwrap();
        assert_eq!((color.colors.len(), color.segments().count()), (2, 4));
        assert!(color.segments().all(|[a, b]| far_apart(a, b) < 1.0));
    }

    fn far_apart(a: Point, b: Point) -> f64 {
        super::far(a, b)
    }

    /// Satin from x to x + w, h high, all in tenths of a millimetre.
    fn block(x: i32, y: i32, w: i32, h: i32) -> Vec<[i32; 2]> {
        (0..=h / 2).map(|i| [if i % 2 == 0 { x } else { x + w }, y + i * 2]).collect()
    }

    #[test]
    fn the_same_design_passes() {
        let (a, b) = (block(0, 0, 60, 200), block(100, 0, 60, 200));
        let one = dst(&[(&a, false), (&b, true)]);
        assert_eq!((one.trims, one.loose.len(), one.colors.len()), (1, 0, 1));
        let c = compare(&one, &one);
        assert_eq!((c.failed, c.look_at), (vec![], vec![]));
        assert!(c.same_area > 0.99);
        assert!(Sewn::dst(b"not a design").is_none());
    }

    #[test]
    fn a_thread_between_shapes_is_found_as_a_jump_and_as_a_stitch() {
        let (a, b) = (block(0, 0, 60, 200), block(90, 0, 60, 200));
        let good = dst(&[(&a, false), (&b, true)]);
        let c = compare(&good, &dst(&[(&a, false), (&b, false)]));
        assert_eq!((c.loose_threads, c.failed.len()), ([0, 1], 2), "{:?}", c.failed);
        // Sewn on without a jump: 3 mm over bare cloth.
        let c = compare(&good, &dst(&[(&[a, b].concat(), false)]));
        assert_eq!((c.loose_threads, c.stray_threads), ([0, 0], 1), "{:?}", c.failed);
        assert!(!c.failed.is_empty());
    }

    #[test]
    fn a_missing_line_is_found_even_if_it_is_thin() {
        let ground = block(0, 0, 200, 200);
        let stem: Vec<[i32; 2]> = (0..20).map(|i| [300 + i % 2 * 5, i * 15]).collect(); // half a millimetre wide
        let (good, bad) = (dst(&[(&ground, false), (&stem, true)]), dst(&[(&ground, false), (&block(300, 0, 5, 4), true)]));
        let c = compare(&good, &bad);
        assert!(c.only_here_mm[0] > 20.0 && c.failed.iter().any(|f| f.ends_with("thread is missing")), "{:?}", c.failed);
        assert!(compare(&bad, &good).failed.iter().any(|f| f.ends_with("where the original has none")));
    }

    #[test]
    fn a_thread_under_a_later_shape_is_hidden() {
        let (left, right, bridge) = (block(0, 0, 60, 30), block(120, 0, 60, 30), block(50, 0, 80, 30));
        let loose = |shapes: &[(&[[i32; 2]], bool)]| dst(shapes).loose.len();
        assert_eq!(loose(&[(&left, false), (&right, true), (&bridge, true)]), 0);
        assert_eq!(loose(&[(&bridge, true), (&left, false), (&right, true)]), 1); // on top of it
    }

    #[test]
    fn a_thread_that_the_original_has_too_is_no_fault() {
        let (left, right) = (block(0, 0, 30, 30), block(80, 0, 30, 30));
        let last = left[left.len() - 1];
        let sewn: Vec<[i32; 2]> = [left.clone(), vec![[(last[0] + 80) / 2, 15]], right.clone()].concat(); // with stitches
        let jumped = dst(&[(&left, false), (&right, false)]);
        assert_eq!(jumped.loose.len(), 1);
        assert_eq!(compare(&dst(&[(&sewn, false)]), &jumped).failed, Vec::<String>::new());
        assert!(!compare(&dst(&[(&left, false), (&right, true)]), &jumped).failed.is_empty());
    }

    #[test]
    fn a_layer_too_many_is_found_and_marked() {
        let (ground, top) = (block(0, 0, 200, 200), block(50, 50, 100, 100));
        let good = dst(&[(&ground, false)]);
        let bad = dst(&[(&ground, false), (&top, true)]);
        let c = compare(&good, &bad);
        assert!(c.same_area > 0.99 && c.failed[0].starts_with("much more thread"), "{:?}", c.failed);
        assert!(picture(&good, &bad, &c).contains("fill-opacity"));
        assert!(compare(&bad, &good).failed[0].starts_with("much less thread"));
    }

    #[test]
    fn another_size_or_direction_fails() {
        let good = dst(&[(&block(0, 0, 200, 200), false)]);
        let c = compare(&good, &dst(&[(&block(0, 0, 230, 230), false)]));
        assert!(c.failed.iter().any(|f| f.starts_with("the size is off by +3.0 x +3.0")), "{:?}", c.failed);
        let turned: Vec<[i32; 2]> = block(0, 0, 200, 200).iter().map(|p| [p[1], p[0]]).collect();
        assert!(compare(&good, &dst(&[(&turned, false)])).direction_off > 85.0);
    }
}
