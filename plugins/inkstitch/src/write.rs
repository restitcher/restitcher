use plugin_common::column::column;
use plugin_common::overlap::{gap, ground};
use plugin_common::pairs::{lines, needed};
use plugin_common::geometry::{along, at, frame, apart, length, longer, parse, round2, round, settled, touches, Matrix, Path};
use crate::pinch::inset;
use crate::read::{by_chance, crossed, INK, REVERSE, THINNEST, ORIGIN, PARALLEL, PATTERNS};
use plugin_common::svg::{escape, INKSCAPE, SODIPODI, XLINK};
use embroidery_intent::*;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

const MARGIN: f64 = 5.0;
/// A thread longer than this between two shapes shows, so it is cut.
const LOOSE: f64 = 1.0;
/// A zigzag that goes less than this from side to side, in mm, is nearly a line. With few stitches it would cut across tight curves.
const SHALLOW: f64 = 1.0;
/// Rows farther apart than this don't cover what is below them.
const OPEN: f64 = 0.8;
/// What Ink/Stitch calls the mark that makes a line a guide.
const GUIDE: &str = "inkstitch-guide-line-marker";

struct Element<'a> {
    object: &'a Object,
    d: String,
    set: BTreeMap<String, String>,
    warnings: Vec<Warning>,
    /// Would the thread to the next object show?
    loose: bool,
    /// Is the next thread another one that looks the same?
    change: bool,
}

/// SVG elements for a list of objects, and what they need around them.
#[derive(Default)]
pub struct Drawing {
    pub body: String,
    pub warnings: Vec<Warning>,
    pub low: Point,
    pub high: Point,
    symbols: Vec<&'static str>,
    /// The narrowest satin that is a line with a width, in mm.
    thinnest: Option<f64>,
}

/// Ink/Stitch never cuts within an object. So where cutting is automatic, separate parts of a fill become objects of their own.
fn islands(o: &Object) -> Vec<Object> {
    if o.after == Some(After::Auto) { plugin_common::overlap::islands(o) } else { vec![o.clone()] }
}

pub fn draw(objects: &[Object], palette: &[Thread]) -> Result<Drawing, String> {
    let parts: Vec<Vec<Object>> = objects.iter().map(islands).collect();
    let split = parts.iter().filter(|p| p.len() > 1).map(|p| {
        let text = format!("its {} separate parts are objects of their own now, so the thread between them can be cut", p.len());
        Warning::new("parts-separated", Severity::Changed, Some(&p[0].id), text)
    });
    let split: Vec<Warning> = split.collect();
    let objects = &parts.concat();
    let colors: HashMap<&str, &str> = palette.iter().map(|t| (t.id.as_str(), t.hex.as_str())).collect();
    let (mut body, mut warnings) = (String::new(), split);
    let mut low = [f64::MAX; 2];
    let mut high = [f64::MIN; 2];
    let mut symbols: Vec<&'static str> = vec![];
    let lines = objects.iter().filter(|o| o.kind == ObjectKind::Satin && o.center.is_some()).filter_map(|o| o.width_mm);
    let thinnest = lines.min_by(f64::total_cmp);
    for (n, o) in objects.iter().enumerate() {
        let next = objects.get(n + 1).filter(|x| x.thread == o.thread && o.after == Some(After::Auto));
        // A line starts and ends at its own ends, wherever the next shape is; the others where they are close to each other.
        let line_end = |o: &Object, last: bool| {
            let lines = o.path.as_deref().filter(|_| o.kind == ObjectKind::Run).and_then(|d| parse(d, Matrix::scale(1.0, 1.0)).ok())?;
            // sewn there and back it ends where it starts
            let back = o.stitch.as_ref().and_then(|s| s.repeats).is_some_and(|n| n % 2 == 0);
            if last && !back { lines.last()?.points().last().copied() } else { lines.first()?.points().first().copied() }
        };
        let place = |p: Option<Point>, o: &Object, last: bool| p.or_else(|| line_end(o, last)).map_or_else(|| ground(o), |p| vec![vec![vec![p]]]);
        let anywhere = |o: &Object, end: Option<Point>| o.kind == ObjectKind::Fill && end.is_none();
        let loose = next.is_some_and(|x| {
            let far = gap(&place(o.exit, o, true), &place(x.entry, x, false));
            far > if anywhere(o, o.exit) || anywhere(x, x.entry) { 0.0 } else { LOOSE }
        });
        // Two threads that look the same: Ink/Stitch would sew on without letting anyone change them.
        let look = |o: &Object| o.thread.as_deref().and_then(|t| colors.get(t));
        let change = objects.get(n + 1).is_some_and(|x| x.thread != o.thread && look(x) == look(o));
        let mut e = Element { object: o, d: String::new(), set: BTreeMap::new(), warnings: vec![], loose, change };
        let style = e.build()?;
        for p in parse(&e.d, Matrix::scale(1.0, 1.0))?.iter().flat_map(|p| p.points()) {
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        let id = escape(&o.id);
        // Ink/Stitch looks for the line that rows follow in the group of the fill.
        let guide = o.guide.as_ref().filter(|_| o.kind == ObjectKind::Fill);
        if guide.is_some() {
            writeln!(body, "<g id=\"{id}_guided\">").unwrap();
        }
        let color = o.thread.as_deref().and_then(|t| colors.get(t)).copied().unwrap_or("#000000");
        let blend = if o.kind == ObjectKind::Fill { gradient(o, &e.d, &id) } else { None };
        let color = if let Some(defs) = blend {
            body += &defs;
            format!("url(#{id}-colors)")
        } else {
            color.to_string()
        };
        write!(body, "<path id=\"{id}\" style=\"{}\"", style.replace("COLOR", &color)).unwrap();
        for (k, v) in &e.set {
            write!(body, " inkstitch:{k}=\"{}\"", escape(v)).unwrap();
        }
        writeln!(body, " d=\"{}\"/>", e.d).unwrap();
        if let Some(d) = guide {
            if !symbols.contains(&GUIDE) {
                symbols.push(GUIDE);
            }
            let style = format!("fill:none;stroke:#000000;stroke-width:0.2;marker-start:url(#{GUIDE})");
            writeln!(body, "<path id=\"{id}_guide\" style=\"{style}\" d=\"{d}\"/>\n</g>").unwrap();
        }
        for (symbol, place) in [("inkstitch_starting_point", o.entry), ("inkstitch_ending_point", o.exit)] {
            let Some([x, y]) = place else { continue };
            if !symbols.contains(&symbol) {
                symbols.push(symbol);
            }
            let start = e.d.split(' ').nth(1).unwrap_or("0,0");
            writeln!(
                body,
                "<path id=\"{id}_{symbol}_line\" style=\"fill:none;stroke:#000000;stroke-width:0.1\" d=\"M {x},{y} L {start}\" \
                 inkscape:connector-type=\"polyline\" inkscape:connection-start=\"#{id}_{symbol}\" inkscape:connection-end=\"#{id}\"/>\n\
                 <use id=\"{id}_{symbol}\" xlink:href=\"#{symbol}\" x=\"{x}\" y=\"{y}\" width=\"100%\" height=\"100%\"/>"
            )
            .unwrap();
        }
        warnings.append(&mut e.warnings);
    }
    if low[0] > high[0] {
        (low, high) = ([0.0; 2], [10.0; 2]);
    }
    Ok(Drawing { body, warnings, low, high, symbols, thinnest })
}

/// The blend of colors a reader found, for the shape as it is now.
fn gradient(o: &Object, d: &str, id: &str) -> Option<String> {
    let blend = o.ext.get("inkstitch")?.get("gradient")?;
    let (low, size) = frame(&parse(d, Matrix::scale(1.0, 1.0)).ok()?);
    let place = |k: &str| {
        let p = blend[k].as_array()?;
        Some([round(low[0] + p.first()?.as_f64()? * size[0]), round(low[1] + p.get(1)?.as_f64()? * size[1])])
    };
    let ([x1, y1], [x2, y2]) = (place("from")?, place("to")?);
    let stop = |s: &serde_json::Value| {
        let (color, seen) = s[1].as_str().filter(|c| *c != "none").map_or(("#000000", 0), |c| (c, 1));
        Some(format!("<stop offset=\"{}\" style=\"stop-color:{};stop-opacity:{seen}\"/>", s[0].as_f64()?, escape(color)))
    };
    let stops = blend["stops"].as_array()?.iter().map(stop).collect::<Option<String>>()?;
    Some(format!(
        "<defs><linearGradient id=\"{id}-colors\" gradientUnits=\"userSpaceOnUse\" x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\">{stops}</linearGradient></defs>\n"
    ))
}

/// The page around drawings; `view` is x, y, width and height in millimetres.
pub fn page<'a>(drawings: impl Iterator<Item = &'a Drawing>, view: [f64; 4], extra: &str, body: &str) -> String {
    let drawings: Vec<&Drawing> = drawings.collect();
    let mut symbols: Vec<&str> = drawings.iter().flat_map(|d| d.symbols.iter().copied()).collect();
    // A satin no wider than this would be sewn as a running stitch. Usually that is 1 mm.
    let thinnest = drawings.iter().filter_map(|d| d.thinnest).min_by(f64::total_cmp).filter(|w| *w <= 1.0);
    let thinnest = thinnest.map_or(String::new(), |w| format!("<inkstitch:{THINNEST}>{}</inkstitch:{THINNEST}>", round(w * 0.9)));
    symbols.sort();
    symbols.dedup();
    let defs: String = symbols
        .iter()
        .map(|s| if *s == GUIDE { format!("<marker id=\"{s}\" refX=\"5\" refY=\"5\" orient=\"auto\"><circle cx=\"5\" cy=\"5\" r=\"4\" style=\"fill:none;stroke:#000000\"/></marker>") } else { format!("<symbol id=\"{s}\"><circle r=\"1\" style=\"fill:none;stroke:#000000;stroke-width:0.2\"/></symbol>") })
        .collect();
    let [x, y, w, h] = view;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"{XLINK}\" \
         xmlns:inkscape=\"{INKSCAPE}\" xmlns:sodipodi=\"{SODIPODI}\" xmlns:inkstitch=\"{INK}\" \
         width=\"{w}mm\" height=\"{h}mm\" viewBox=\"{x} {y} {w} {h}\">\n\
         <metadata><inkstitch:inkstitch_svg_version>3</inkstitch:inkstitch_svg_version>{thinnest}</metadata>\n{extra}<defs>{defs}</defs>\n{body}</svg>\n"
    )
}

pub fn write(doc: &Document) -> Result<(String, Vec<Warning>), String> {
    let mut drawing = draw(doc.objects.as_deref().unwrap_or_default(), &doc.palette)?;
    let Drawing { mut low, mut high, .. } = drawing;
    if let Some(hoop) = doc.hoop_center {
        drawing.symbols.push(ORIGIN);
        drawing.body += &format!("<use id=\"{ORIGIN}_1\" xlink:href=\"#{ORIGIN}\" x=\"{}\" y=\"{}\"/>\n", hoop[0], hoop[1]);
        // The symbol is on the page too.
        (low, high) = ([0, 1].map(|i| low[i].min(hoop[i])), [0, 1].map(|i| high[i].max(hoop[i])));
    }
    // Ink/Stitch lines fill rows up with the corner of the page, so the corner only moves if it has to.
    let [x, y] = low.map(|v| if v < 0.0 { round(v - MARGIN) } else { 0.0 });
    let (w, h) = (round(high[0] + MARGIN - x), round(high[1] + MARGIN - y));
    Ok((page(std::iter::once(&drawing), [x, y, w, h], "", &drawing.body), drawing.warnings))
}

/// The rungs without those on the seam of a ring. Both rails start there anyway, and Ink/Stitch loses count of the sections when a
/// rung sits on it: the stitches fan out across the hole. If there are no others, they stay.
fn without_seam(o: &Object) -> Vec<&[Point; 2]> {
    let near = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.02;
    let seam = |d: &String| {
        let p = parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()?;
        (p.closed || near(p.start, *p.points().last()?)).then_some(p.start)
    };
    let all: Vec<_> = o.rungs.iter().collect();
    let Some([Some(a), Some(b)]) = o.rails.as_ref().map(|r| [seam(&r[0]), seam(&r[1])]) else { return all };
    let kept: Vec<_> = all.iter().copied().filter(|r| !(near(r[0], a) && near(r[1], b))).collect();
    if kept.is_empty() { all } else { kept }
}

/// Ink/Stitch cuts each rail at the places nearest to the rungs, and puts those in order on each rail for itself. A rung that is at the start of one rail and at
/// the end of the other, as beside the seam of a ring, moves all sections by one, and every stitch slants. So only rungs that come in the same order on both
/// rails, and as many of them as possible. One that crosses a rail twice counts for nothing there, and one that runs along a rail meets it nowhere in particular.
fn in_step(mut rungs: Vec<[Point; 2]>, rails: &[Vec<Point>]) -> Vec<[Point; 2]> {
    const SAME: f64 = 0.02;
    /// As many points further on, a rung still says the same.
    const NEXT: usize = 12;
    let [a, b] = rails else { return rungs };
    let once = |r: &[Point; 2]| once(r, [a, b]);
    // In a bend with short stitches a rung can cross the teeth of a rail. Where the points of both rails belong together, there is another one close by.
    if a.len() == b.len() {
        for i in 0..rungs.len() {
            let r = rungs[i];
            if once(&r) {
                continue;
            }
            let Some(k) = (0..a.len()).find(|&k| length(&[a[k], r[0]]) < SAME && length(&[b[k], r[1]]) < SAME) else { continue };
            let close = (1..=NEXT).flat_map(|d| [k.checked_add(d), k.checked_sub(d)]).flatten().filter(|&j| j > 0 && j + 1 < a.len());
            if let Some(j) = close.into_iter().find(|&j| once(&[a[j], b[j]]) && !rungs.iter().any(|o| length(&[o[0], a[j]]).max(length(&[o[1], b[j]])) < SAME)) {
                rungs[i] = [a[j], b[j]];
            }
        }
    }
    // Sides that run against each other are in order too.
    let full = length(b);
    let chain = |turned: bool| {
        let place = |r: &[Point; 2]| [along(r[0], a), if turned { full - along(r[1], b) } else { along(r[1], b) }];
        let mut all: Vec<([f64; 2], [Point; 2])> = rungs.iter().filter(|r| once(r)).map(|r| (place(r), *r)).collect();
        all.sort_by(|p, q| p.0[0].total_cmp(&q.0[0]).then(p.0[1].total_cmp(&q.0[1])));
        // for each one how many can come before it, and which
        let mut best: Vec<(usize, Option<usize>)> = vec![];
        for (i, r) in all.iter().enumerate() {
            let before = (0..i).filter(|&k| all[k].0[1] <= r.0[1] + SAME).max_by_key(|&k| best[k].0);
            best.push((before.map_or(1, |k| best[k].0 + 1), before));
        }
        let mut at = (0..all.len()).max_by_key(|&i| best[i].0);
        let mut kept = vec![];
        while let Some(i) = at {
            kept.push(all[i].1);
            at = best[i].1;
        }
        kept.reverse();
        kept
    };
    let (kept, turned) = (chain(false), chain(true));
    let kept = if turned.len() > kept.len() { turned } else { kept };
    if kept.len() == rungs.len() { rungs } else { kept }
}

/// How often a rung crosses a rail: as it is, and a little further to either side. Files have rounded numbers, so what only just crosses may not.
fn meets(r: &[Point; 2], rail: &[Point]) -> [usize; 3] {
    const HAIR: f64 = 0.02;
    let long = length(r).max(1e-9);
    let aside = [(r[0][1] - r[1][1]) / long, (r[1][0] - r[0][0]) / long];
    [0.0, -HAIR, HAIR].map(|by| crossings(&longer(&r.map(|p| [0, 1].map(|i| p[i] + by * aside[i])), 0.1), rail))
}

/// Does a rung cross each rail, and at one place only?
fn once(r: &[Point; 2], rails: [&Vec<Point>; 2]) -> bool {
    // Right at the end of a rail, touching it is enough: it is moved a little from there.
    let at_end = |k: usize| rails[k].first().into_iter().chain(rails[k].last()).any(|&e| length(&[r[k], e]) < 0.05);
    [0, 1].iter().all(|&k| meets(r, rails[k]).iter().all(|&n| n == 1 || n == 0 && at_end(k)) && beside(&longer(r, 0.1), rails[k]) < 0.3)
}

/// The rung in the middle of two rails, or the next one to it that does well in Ink/Stitch 3.3. There a single rung that misses a rail is taken for a rail itself,
/// and a sliver without any rung can have no section left: either way it stops with an error, and nothing of the design is sewn.
fn middle(a: &Vec<Point>, b: &Vec<Point>) -> [Point; 2] {
    let (l, m) = (length(a), length(b));
    let all: Vec<[Point; 2]> = (0..8).flat_map(|k| [0.5 + 0.05 * f64::from(k), 0.5 - 0.05 * f64::from(k)]).map(|t| [at(l * t, a), at(m * t, b)]).collect();
    // Where the sides run nearly along the rung, a hair to the side is already past them: then the first one that crosses as it is, or else the one in the middle.
    let crosses = |fits: fn([usize; 3]) -> bool| all.iter().find(|r| [a, b].iter().all(|rail| fits(meets(r, rail))));
    all.iter().find(|r| once(r, [a, b])).or_else(|| crosses(|n| n == [1; 3])).or_else(|| crosses(|n| !n.contains(&0))).or_else(|| crosses(|n| n[0] == 1)).copied().unwrap_or(all[0])
}

/// How much of a rail lies right beside a rung.
fn beside(line: &[Point], rail: &[Point]) -> f64 {
    const NEAR: f64 = 0.05;
    let near = |p: Point| length(&[p, at(along(p, line), line)]) < NEAR;
    let part = |w: &[Point]| {
        let n = (length(w) / 0.05).ceil().clamp(1.0, 1000.0) as usize;
        let on = (0..n).map(|k| (k as f64 + 0.5) / n as f64).filter(|t| near([0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t))).count();
        on as f64 / n as f64 * length(w)
    };
    rail.windows(2).map(part).sum()
}

/// How often a straight line crosses another one. Through a corner is once.
fn crossings(line: &[Point], rail: &[Point]) -> usize {
    let [p, q] = [line[0], line[line.len() - 1]];
    let side = |r: Point| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let between = |r: Point, s: Point| {
        let (u, v) = (side(r), side(s));
        let t = u / (u - v);
        let on = [0, 1].map(|i| r[i] + t * (s[i] - r[i]));
        let far = ((on[0] - p[0]) * (q[0] - p[0]) + (on[1] - p[1]) * (q[1] - p[1])) / length(&[p, q]).powi(2);
        (0.0..=1.0).contains(&far)
    };
    rail.windows(2).filter(|w| (side(w[0]) >= 0.0) != (side(w[1]) >= 0.0) && between(w[0], w[1])).count()
}

impl Element<'_> {
    fn warn(&mut self, code: &str, severity: Severity, message: impl Into<String>) {
        self.warnings.push(Warning::new(code, severity, Some(&self.object.id), message));
    }
    fn put(&mut self, k: &str, v: Option<f64>) {
        // A kept "1.5 3.5" stays, as long as its first number is still the one in the document.
        if PATTERNS.contains(&k) {
            let first = self.set.get(k).filter(|s| s.contains(' ')).and_then(|s| s.split_whitespace().next()?.parse().ok());
            if first.is_some_and(|f: f64| (f - v.unwrap_or(0.0)).abs() < 1e-6) {
                return;
            }
        }
        if let Some(v) = v {
            self.set.insert(k.into(), round(v).to_string());
        }
    }
    fn flag(&mut self, k: &str, v: bool) {
        self.set.insert(k.into(), v.to_string());
    }
    /// Ink/Stitch has no automatic values, so "automatic" becomes the number the source program came to.
    fn size(&mut self, k: &str, name: &str, v: &Option<Size>, default: Option<f64>) {
        let Some(size) = v else { return };
        let value = size.value().or(default);
        if size.is_auto() {
            let now = value.map_or("Ink/Stitch's own default".to_string(), |v| v.to_string());
            self.warn("auto-became-fixed", Severity::Changed, format!("{name} was automatic, now {now}"));
        }
        self.put(k, value);
    }

    /// Fills in shape and settings, returns the style.
    fn build(&mut self) -> Result<&'static str, String> {
        let o = self.object;
        let s = o.stitch.clone().unwrap_or_default();
        let sides = o.outline.as_ref().and_then(|area| column(area, &o.rungs));
        let rows = o.kind == ObjectKind::Fill || (o.outline.is_some() && sides.is_none());
        let under = match &o.underlay {
            Some(Underlays::List(l)) => l.clone(),
            // No underlay at all would sew badly, so "automatic" becomes a plain, safe one.
            Some(Underlays::Auto(_)) if rows => {
                self.warn("auto-became-fixed", Severity::Changed, "automatic underlay became one layer of rows");
                vec![Underlay { kind: UnderlayKind::Rows, ..Default::default() }]
            }
            Some(Underlays::Auto(_)) if o.kind == ObjectKind::Satin => {
                self.warn("auto-became-fixed", Severity::Changed, "automatic underlay became a center line");
                vec![Underlay { kind: UnderlayKind::Center, ..Default::default() }]
            }
            Some(Underlays::Auto(_)) => vec![],
            None => vec![],
        };
        // Settings that were kept from an earlier Ink/Stitch file; the ones below win.
        for (k, v) in o.ext.get("inkstitch").into_iter().flatten().filter(|(k, _)| *k != "gradient") {
            self.set.insert(k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_string));
        }
        for other in o.ext.keys().filter(|k| *k != "inkstitch") {
            self.warn("settings-left-out", Severity::Lost, plugin_common::only(other));
        }
        let mut style = "fill:none;stroke:COLOR;stroke-width:0.3";
        match (o.kind, &o.outline) {
            (ObjectKind::Satin, None) => {
                self.satin(o, &s, &under);
                if o.center.is_some() {
                    style = "fill:none;stroke:COLOR;stroke-width:WIDTH";
                }
            }
            (ObjectKind::Satin, Some(_)) if let Some((rails, rungs)) = sides => {
                self.warn("sides-worked-out", Severity::Changed, "the file only has the outline of this satin; its two sides were worked out from that");
                self.satin(&Object { rails: Some(rails), rungs, ..o.clone() }, &s, &under);
            }
            (ObjectKind::Satin, Some(area)) => {
                self.warn("satin-became-fill", Severity::Changed, "a satin without rails became a fill");
                // a zigzag crosses twice before it is back on the same side, a fill counts every row
                let rows = if s.pattern.as_deref() == Some(PARALLEL) { 1.0 } else { 2.0 };
                let spacing_mm = s.spacing_mm.as_ref().and_then(Size::value).map(|v| Size::Fixed(v / rows));
                // The rows run the way the stitches would, as far as that is known.
                let across = o.rungs.first().map(|[a, b]| round(-(b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()));
                self.fill(std::slice::from_ref(area), &Stitch { spacing_mm, angle_deg: s.angle_deg.or(across), ..s.clone() }, &under);
                style = "fill:COLOR;fill-rule:evenodd;stroke:none";
            }
            (ObjectKind::Fill, _) => {
                self.fill(&o.areas, &s, &under);
                style = "fill:COLOR;fill-rule:evenodd;stroke:none";
            }
            (ObjectKind::Run, _) => {
                self.d = o.path.clone().unwrap_or_default();
                self.size("running_stitch_length_mm", "stitch length", &s.length_mm, None);
                self.put("bean_stitch_repeats", s.bean.map(f64::from));
                self.put("repeats", s.repeats.map(f64::from));
            }
            (ObjectKind::Manual, _) => {
                self.d = o.points.iter().enumerate().map(|(i, p)| format!("{} {},{}", if i == 0 { "M" } else { " L" }, round(p[0]), round(p[1]))).collect();
                self.set.insert("stroke_method".into(), "manual_stitch".into());
            }
            _ => return Err(format!("{}: {:?} can't be written", o.id, o.kind)),
        }
        for (k, v) in [("lock_start", &s.lock_start), ("lock_end", &s.lock_end)] {
            if let Some(v) = v {
                self.set.insert(k.into(), v.clone());
            }
        }
        if let Some(n) = o.layer {
            self.put("color_sort_index", Some(f64::from(n)));
        }
        match o.after {
            _ if self.change => self.flag("stop_after", true),
            Some(After::Trim) => self.flag("trim_after", true),
            Some(After::Stop) => self.flag("stop_after", true),
            Some(After::Sew | After::Jump) => self.warn("connection-left-out", Severity::Lost, "Ink/Stitch decides itself between sewing on and jumping"),
            Some(After::Auto) if self.loose => {
                self.flag("trim_after", true);
                self.warn("auto-became-fixed", Severity::Changed, "the thread to the next shape would show, so it is cut");
            }
            Some(After::Auto) => self.warn("auto-became-fixed", Severity::Changed, "where to cut the thread was automatic; no cut after this one"),
            None => {}
        }
        let known = o.kind == ObjectKind::Satin && s.pattern.as_deref() == Some(PARALLEL);
        if s.min_length_mm.is_some() || (s.pattern.is_some() && !known) {
            self.warn("setting-left-out", Severity::Lost, "shortest stitch or stitch pattern");
        }
        if let (Some(w), true) = (o.width_mm, style.contains("WIDTH")) {
            return Ok(Box::leak(style.replace("WIDTH", &round(w).to_string()).into_boxed_str()));
        }
        Ok(style)
    }

    fn pull(&mut self, s: &Stitch) {
        for (k, v) in [("pull_compensation_mm", s.pull_mm), ("pull_compensation_percent", s.pull_percent)] {
            if let Some([a, b]) = v.filter(|v| *v != [0.0; 2]) {
                self.set.insert(k.into(), if a == b { round(a).to_string() } else { format!("{} {}", round(a), round(b)) });
            }
        }
    }

    fn satin(&mut self, o: &Object, s: &Stitch, under: &[Underlay]) {
        let shape = o.rails.iter().flatten().chain(&o.center).cloned();
        // A rung has to cross the rails: with one that only touches them, Ink/Stitch can take a rail for the rung.
        let rails: Vec<_> = o.rails.iter().flatten().filter_map(|d| Some(parse(d, Matrix::scale(1.0, 1.0)).ok()?.first()?.points())).collect();
        let mut given: Vec<_> = in_step(without_seam(o).into_iter().copied().collect(), &rails);
        if let ([a, b], true) = (o.rails.iter().flatten().filter_map(|d| parse(d, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()).collect::<Vec<_>>().as_slice(), given.is_empty()) {
            // Without rungs it sews from point to point, and with more points on one rail it leaves out the last of them: then the whole shape is askew.
            // One rung makes it walk evenly.
            let closed = a.closed && b.closed;
            // Where a side has the same point twice, the pairs can leave a sliver without any section, and then Ink/Stitch sews nothing at all.
            let twice = |p: &Path| p.nodes().windows(2).any(|w| length(w) < 0.01);
            if !o.rungs.is_empty() || twice(a) || twice(b) || lines(a, b, closed).is_none() || !needed(a, b, closed).is_empty() {
                given.push(middle(&a.points(), &b.points()));
                self.warn("rung-added", Severity::Changed, "a rung in the middle, so that Ink/Stitch spreads the stitches evenly");
            }
        }
        let rungs = settled(apart(given, &rails, true), &rails).into_iter().map(|r| {
            let far = longer(&r, 0.1);
            let end = |k: usize| round2(if rails.iter().any(|l| touches(r[k], l)) { far[k] } else { r[k] });
            let (a, b) = (end(0), end(1));
            format!("M {},{} L {},{}", a[0], a[1], b[0], b[1])
        });
        self.d = shape.chain(rungs).collect::<Vec<_>>().join(" ");
        // The sides run as they are meant to, also where Ink/Stitch would turn one around.
        if matches!(rails.as_slice(), [a, b] if crossed(a, b)) {
            self.set.insert(REVERSE.into(), "none".into());
        }
        // Ink/Stitch knows two kinds of lines with a width.
        if o.center.is_none() || self.set.get("stroke_method").is_none_or(|m| m != "zigzag_stitch") {
            self.flag("satin_column", true);
        }
        if s.pattern.as_deref() == Some(PARALLEL) {
            self.set.insert("satin_method".into(), "s_stitch".into());
        }
        self.size("zigzag_spacing_mm", "spacing", &s.spacing_mm, None);
        self.size("max_stitch_length_mm", "the longest stitch", &s.split_mm, None);
        self.put("push_compensation_mm", s.push_mm);
        self.put("short_stitch_inset", s.short_stitch_inset.map(|v| v * 100.0));
        // The width on average has the ragged edge in it, which it gets again here.
        let more = by_chance(|k| self.set.get(k).map(String::as_str));
        let pull_percent = if more == [0.0; 2] { s.pull_percent } else { Some([0, 1].map(|i| s.pull_percent.unwrap_or_default()[i] - more[i])) };
        self.pull(&Stitch { pull_percent, ..s.clone() });
        // Ink/Stitch sews a zigzag there and back, so a center line there and a zigzag back would become twice as much underlay.
        let there_and_back = match under {
            [c, z] if (c.kind, z.kind, c.repeats, z.repeats) == (UnderlayKind::Center, UnderlayKind::Zigzag, Some(1), Some(1)) => {
                let wide = rails_apart(&rails).or(o.width_mm).unwrap_or(0.0);
                Some(if wide - 2.0 * z.inset_mm.unwrap_or(0.0) < SHALLOW {
                    self.warn("underlay-changed", Severity::Changed, "in narrow satins, a center line there and a zigzag back became a center line there and back");
                    vec![Underlay { repeats: Some(2), ..c.clone() }]
                } else {
                    self.warn("underlay-changed", Severity::Changed, "a center line there and a zigzag back became a zigzag there and back");
                    vec![z.clone()]
                })
            }
            _ => None,
        };
        for u in there_and_back.as_deref().unwrap_or(under) {
            match u.kind {
                UnderlayKind::Center => {
                    self.flag("center_walk_underlay", true);
                    self.put("center_walk_underlay_stitch_length_mm", u.length_mm);
                    self.put("center_walk_underlay_repeats", u.repeats.map(f64::from));
                }
                UnderlayKind::Edge => {
                    self.flag("contour_underlay", true);
                    self.put("contour_underlay_inset_mm", u.inset_mm);
                    self.put("contour_underlay_stitch_length_mm", u.length_mm);
                }
                UnderlayKind::Zigzag => {
                    self.flag("zigzag_underlay", true);
                    self.put("zigzag_underlay_inset_mm", u.inset_mm);
                    // Sewn only once, it gets half the stitches each way.
                    let mut spacing = u.spacing_mm.clone();
                    if let (Some(Size::Fixed(v)), Some(1)) = (&mut spacing, u.repeats) {
                        *v *= 2.0;
                    }
                    self.size("zigzag_underlay_spacing_mm", "underlay spacing", &spacing, None);
                }
                UnderlayKind::Rows => self.warn("underlay-left-out", Severity::Lost, "a satin has no underlay in rows"),
            }
        }
    }

    fn fill(&mut self, areas: &[Area], s: &Stitch, under: &[Underlay]) {
        self.d = areas.iter().flat_map(|a| std::iter::once(&a.outline).chain(&a.holes)).cloned().collect::<Vec<_>>().join(" ");
        self.put("angle", s.angle_deg);
        self.size("row_spacing_mm", "spacing", &s.spacing_mm, None);
        self.put("end_row_spacing_mm", s.spacing_end_mm);
        match s.rows {
            Some(Rows::Rings) => self.set.insert("fill_method".into(), "contour_fill".into()),
            Some(Rows::Round) => self.set.insert("fill_method".into(), "circular_fill".into()),
            Some(Rows::Bent) => {
                self.warn("rows-became-straight", Severity::Changed, "rows that bend with both edges became straight rows");
                None
            }
            Some(Rows::Straight) | None => None,
        };
        if self.object.guide.is_some() {
            self.set.insert("fill_method".into(), "guided_fill".into());
            // Through rows this far apart one would see the way to the next one, so it goes around the edge.
            if s.spacing_mm.as_ref().and_then(Size::value).is_some_and(|v| v > OPEN) {
                self.flag("underpath", false);
            }
        }
        self.size("max_stitch_length_mm", "stitch length", &s.length_mm, None);
        self.put("staggers", s.stagger.map(f64::from));
        // With pull compensation, Ink/Stitch can need many minutes for the rows of one letter. A source that knows its shapes
        // are like that gives `expand_mm` for Ink/Stitch: the same amount, but on all sides.
        if !self.object.ext.get("inkstitch").is_some_and(|e| e.contains_key("expand_mm")) {
            self.pull(s);
        } else if s.pull_mm.is_some_and(|p| p != [0.0; 2]) {
            self.warn("pull-changed", Severity::Changed, "pull compensation became a wider shape: the same amount, but on all sides");
        }
        let rows: Vec<&Underlay> = under.iter().filter(|u| u.kind == UnderlayKind::Rows).collect();
        if rows.len() < under.len() {
            self.warn("underlay-left-out", Severity::Lost, "a fill only has underlay in rows");
        }
        self.flag("fill_underlay", !rows.is_empty());
        let Some(first) = rows.first() else { return };
        let same = |u: &&&Underlay| u.spacing_mm == first.spacing_mm && u.length_mm == first.length_mm && u.inset_mm == first.inset_mm;
        if !rows.iter().all(|u| same(&u)) {
            self.warn("underlay-changed", Severity::Changed, "all underlay layers use the settings of the first");
        }
        let angles: Vec<String> = rows.iter().filter_map(|u| u.angle_deg).map(|a| round(a).to_string()).collect();
        if !angles.is_empty() {
            self.set.insert("fill_underlay_angle".into(), angles.join(" "));
        }
        self.size("fill_underlay_row_spacing_mm", "underlay spacing", &first.spacing_mm, None);
        self.put("fill_underlay_max_stitch_length_mm", first.length_mm);
        let near = first.inset_mm.map(|by| inset(areas, by));
        if near != first.inset_mm {
            self.warn("underlay-changed", Severity::Changed, "in narrow shapes the underlay goes closer to the edge, so that it stays in one piece");
        }
        self.put("fill_underlay_inset_mm", near);
    }
}

/// How wide a satin is on average.
fn rails_apart(rails: &[Vec<Point>]) -> Option<f64> {
    const PLACES: u32 = 20;
    let [a, b] = rails else { return None };
    let across = |i: u32| {
        let [p, q] = [a, b].map(|r| at(length(r) * f64::from(i) / f64::from(PLACES), r));
        (p[0] - q[0]).hypot(p[1] - q[1])
    };
    Some((0..=PLACES).map(across).sum::<f64>() / f64::from(PLACES + 1))
}
