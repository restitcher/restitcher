use crate::read::{width, GUIDES, PLACE, SETTINGS, WHOLE};
use crate::tokens::{setting, Fabric, Set};
use embroidery_intent::*;
use plugin_common::column::moved;
use plugin_common::geometry::{along, apart, at, distance, length, longer, on_rails, parse, round, touches, Matrix, Path};
use plugin_common::pairs::paired;
use plugin_common::svg::escape;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

const MARGIN: f64 = 5.0;
/// ZigZag makes a satin wider on each side by this share of its width at most, whatever its pull compensation says.
pub const MOST_PULL: f64 = 0.1;
/// Less than this on each side, as a share of the width, can't be seen. Then the sides stay the curves they are.
const SHORT: f64 = 0.03;

struct Element<'a> {
    object: &'a Object,
    /// Is the next thread another one that looks the same?
    change: bool,
    fabric: Fabric,
    kind: &'static str,
    d: String,
    set: Set,
    warnings: Vec<Warning>,
    /// Lines across and divisions, as ZigZag wrote them.
    guides: Option<String>,
    /// ZigZag cuts away what is covered.
    cuts: bool,
    /// The design comes from ZigZag.
    own: bool,
}

fn paths(d: &str) -> Result<Vec<Path>, String> {
    parse(d, Matrix::scale(1.0, 1.0))
}

/// A word that would be a setting is written so that it isn't one.
fn name(text: &str) -> String {
    let words = text.split([' ', '_', ',', ';']).map(|w| w.trim_start_matches('#')).filter(|w| !w.is_empty());
    let safe = |w: &str| if setting(w.trim_start_matches("stroke.")).is_some() { format!("{}-", w.replace('=', "-")) } else { w.to_string() };
    words.map(safe).collect::<Vec<_>>().join("_")
}

pub fn write(doc: &Document) -> Result<(String, Vec<Warning>), String> {
    let kept = doc.ext.get("zigzag").and_then(|e| e.get("settings")).and_then(|s| s.as_str());
    let fabric = doc.fabric.as_deref().and_then(Fabric::find).unwrap_or(Fabric::find("standard").expect("it is there"));
    let colors: HashMap<&str, &str> = doc.palette.iter().map(|t| (t.id.as_str(), t.hex.as_str())).collect();
    let (mut body, mut warnings, mut names) = (String::new(), vec![], HashSet::new());
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    let mut unique = |id: String| {
        let mut n = 1;
        let mut out = id.clone();
        while !names.insert(out.clone()) {
            n += 1;
            out = format!("{id}_#{n}");
        }
        escape(&out)
    };
    let cuts = kept.is_some_and(|s| !s.split_whitespace().any(|w| w == "overlaps=0"));
    let mut group: Option<&str> = None;
    let objects: Vec<&Object> = doc.objects.iter().flatten().collect();
    for (n, &o) in objects.iter().enumerate() {
        if o.group.as_deref() != group {
            body += if group.is_some() { "</g>\n" } else { "" };
            group = o.group.as_deref();
            if let Some(g) = group {
                writeln!(body, "<g id=\"{}\">", unique(name(g))).unwrap();
            }
        }
        // Two threads that look the same: ZigZag would sew on without letting anyone change them.
        let hex = |o: &Object| o.thread.as_deref().and_then(|t| colors.get(t));
        let own = doc.source.format.starts_with("zigzag");
        let change = objects.get(n + 1).is_some_and(|x| x.thread != o.thread && hex(x) == hex(o));
        let mut e = Element { object: o, change, fabric, kind: "", d: String::new(), set: Set::new(), warnings: vec![], guides: None, cuts, own };
        let (filled, stroke) = e.build()?;
        for p in paths(&e.d)?.iter().flat_map(Path::points) {
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        let color = o.thread.as_deref().and_then(|t| colors.get(t)).copied().unwrap_or("#000000");
        let look = if filled {
            format!("fill=\"{color}\" fill-rule=\"evenodd\"")
        } else {
            format!("fill=\"none\" stroke=\"{color}\" stroke-width=\"{stroke}\"")
        };
        write!(body, "<path id=\"{}\" {look}", unique(e.id())).unwrap();
        if let Some(said) = e.guides {
            write!(body, " {GUIDES}=\"{}\"", escape(&said)).unwrap();
        } else if o.outline.is_some() && !o.rungs.is_empty() {
            let lines: Vec<_> = o.rungs.iter().enumerate().map(|(i, [a, b])| serde_json::json!([i + 1, a, b])).collect();
            let guides = serde_json::json!({"version": 2, "invalid": false, "reverse": false, "angles": lines, "slices": []});
            write!(body, " {GUIDES}=\"{}\"", escape(&guides.to_string())).unwrap();
        }
        writeln!(body, " d=\"{}\"/>", e.d).unwrap();
        warnings.append(&mut e.warnings);
    }
    if group.is_some() {
        body += "</g>\n";
    }
    if low[0] > high[0] {
        (low, high) = ([0.0; 2], [10.0; 2]);
    }
    let [x, y] = low.map(|v| if v < 0.0 { round(v - MARGIN) } else { 0.0 });
    let (w, h) = (round(high[0] + MARGIN - x), round(high[1] + MARGIN - y));
    let settings = kept.map_or_else(
        || {
            // The order is the digitizer's, and nothing is cut away under other shapes: other programs don't do that by themselves.
            let hoop = doc.hoop_mm.unwrap_or([0, 1].map(|i| (high[i] - low[i] + 2.0 * MARGIN).ceil().max(100.0)));
            format!("fabric={} overlaps=0 hat=0 group=0 hoop={}x{}", fabric.id, round(hoop[0]), round(hoop[1]))
        },
        str::to_string,
    );
    let place = doc.hoop_center.map(|p| format!(" {PLACE}=\"{} {}\"", round(p[0] * 10.0), round(p[1] * 10.0))).unwrap_or_default();
    let svg = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" \
         viewBox=\"{x} {y} {w} {h}\" {}=\"{}\"{place}>\n{body}</svg>\n",
        SETTINGS[0],
        escape(&settings)
    );
    Ok((svg, warnings))
}

impl Element<'_> {
    fn warn(&mut self, code: &str, severity: Severity, message: impl Into<String>) {
        self.warnings.push(Warning::new(code, severity, Some(&self.object.id), message));
    }

    /// Name and settings.
    fn id(&self) -> String {
        let set = self.set.iter().map(|(k, v)| if v == "1" && matches!(k.as_str(), "trim" | "stop") { k.clone() } else { format!("{k}={v}") });
        [name(&self.object.id)].into_iter().chain([self.kind.to_string()]).chain(set).collect::<Vec<_>>().join("_")
    }

    fn put(&mut self, k: &str, v: f64) {
        self.set.insert(k.into(), ((v * 1e3).round() / 1e3 + 0.0).to_string());
    }

    /// A number, unless it is what ZigZag does anyway. ZigZag only takes numbers between these two.
    fn size(&mut self, k: &str, what: &str, v: Option<f64>, usual: f64, [least, most]: [f64; 2]) {
        let Some(v) = v else { return };
        let near = v.clamp(least, most);
        if (near - v).abs() > 1e-6 {
            self.warn("value-changed", Severity::Changed, format!("{what} is {near} now; ZigZag takes {least} to {most}"));
        }
        if (near - usual).abs() > 5e-4 {
            self.put(k, near);
        }
    }

    /// Shape, kind and settings. Returns whether it is a filled shape, and how wide its line is.
    fn build(&mut self) -> Result<(bool, f64), String> {
        let o = self.object;
        for (k, v) in o.ext.get("zigzag").into_iter().flatten() {
            self.set.insert(k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_string));
        }
        let own = self.set.remove("kind");
        self.guides = self.set.remove(GUIDES);
        let whole = self.set.remove(WHOLE).filter(|_| self.cuts);
        for other in o.ext.keys().filter(|k| *k != "zigzag") {
            self.warn("settings-left-out", Severity::Lost, plugin_common::only(other));
        }
        let s = o.stitch.clone().unwrap_or_default();
        let look = match o.kind {
            ObjectKind::Fill => {
                self.kind = "fill";
                self.fill(&s);
                self.d = whole.unwrap_or(std::mem::take(&mut self.d));
                (true, 0.0)
            }
            ObjectKind::Satin => {
                self.kind = "satin";
                self.satin(&s)?
            }
            ObjectKind::Run => {
                self.kind = "run";
                self.d = o.path.clone().unwrap_or_default();
                self.size("l", "stitch length", s.length_mm.as_ref().and_then(Size::value), self.fabric.run, [0.3, 12.0]);
                let passes = f64::from(s.repeats.unwrap_or(1)) * (2.0 * f64::from(s.bean.unwrap_or(0)) + 1.0);
                if s.bean.is_some() {
                    self.warn("bean-became-passes", Severity::Changed, format!("a bean stitch became {passes} passes along the line"));
                }
                self.size("r", "passes", Some(passes), 1.0, [1.0, 9.0]);
                (false, 0.3)
            }
            ObjectKind::Manual => {
                self.kind = "manual";
                let text = |(i, p): (usize, &Point)| format!("{} {},{}", if i == 0 { "M" } else { " L" }, round(p[0]), round(p[1]));
                self.d = o.points.iter().enumerate().map(text).collect();
                (false, 0.3)
            }
            k => return Err(format!("{}: {k:?} can't be written", o.id)),
        };
        if let Some(k) = own.as_deref().and_then(crate::tokens::kind) {
            self.kind = k;
        }
        match o.after {
            _ if self.change => self.put("stop", 1.0),
            Some(After::Trim) => self.put("trim", 1.0),
            Some(After::Stop) => self.put("stop", 1.0),
            Some(After::Sew | After::Jump) => self.warn("connection-left-out", Severity::Lost, "ZigZag decides itself between sewing on and jumping"),
            _ => {}
        }
        self.ends()?;
        let locks = [&s.lock_start, &s.lock_end].into_iter().any(Option::is_some);
        if s.min_length_mm.is_some() || s.push_mm.is_some_and(|v| v != 0.0) || s.spacing_end_mm.is_some() && self.kind != "fill" || locks {
            self.warn("setting-left-out", Severity::Lost, "shortest stitch, longer ends, rows that spread out, or the kind of knot");
        }
        Ok(look)
    }

    /// Start and end as a share of the way around the shape.
    fn ends(&mut self) -> Result<(), String> {
        let o = self.object;
        for (k, place) in [("st", o.entry), ("en", o.exit)] {
            let Some(p) = place else { continue };
            let all = paths(&self.d)?;
            let line = all.first().map(Path::points).unwrap_or_default();
            if line.len() < 2 {
                self.warn("ends-left-out", Severity::Lost, "where the satin starts and ends");
                return Ok(());
            }
            // ZigZag measures along the first line. In a satin that is one side, or its center: the stitch nearest to the place counts there.
            if o.kind == ObjectKind::Satin && o.outline.is_none() {
                let on = o.rails.as_ref().map(|r| across(r, &o.rungs)).transpose()?.and_then(|all| {
                    let off = |r: &[Point; 2]| distance(p, r);
                    all.into_iter().min_by(|r, s| off(r).total_cmp(&off(s))).map(|r| r[0])
                });
                self.set.insert(k.into(), format!("{:.6}", along(on.unwrap_or(p), &line) / length(&line)));
                continue;
            }
            let far = along(p, &line);
            let off = length(&[at(far, &line), p]);
            if off > 0.5 {
                self.warn("ends-moved", Severity::Changed, format!("start or end moved {off:.1} mm to the edge of the shape"));
            }
            self.set.insert(k.into(), format!("{:.6}", far / length(&line)));
        }
        Ok(())
    }

    fn pull(&mut self, s: &Stitch, width: Option<f64>, usual: f64) {
        let mm = s.pull_mm.unwrap_or_default();
        let percent = s.pull_percent.unwrap_or_default();
        // What its own setting came to, so that stays as it was.
        if self.own && width.is_some() && mm == [0.0; 2] && percent == [MOST_PULL * 100.0; 2] {
            return;
        }
        if s.pull_mm.is_none() && percent == [0.0; 2] {
            return;
        }
        let sides = [0, 1].map(|i| mm[i] + width.unwrap_or(0.0) * percent[i] / 100.0);
        if width.is_none() && percent != [0.0; 2] {
            self.warn("pull-left-out", Severity::Lost, "pull compensation in percent");
        }
        if sides[0] != sides[1] || sides[0] < 0.0 {
            self.warn("pull-changed", Severity::Changed, "pull compensation is the same on both sides now, and not less than 0");
        }
        self.size("pc", "pull compensation", Some(round((sides[0] + sides[1]) / 2.0).max(0.0)), usual, [0.0, 10.0]);
    }

    /// Two sides with a different compensation each, or less than none: then the sides move, and nothing is added to them.
    fn sides(&mut self, rails: &[String; 2], s: &mut Stitch) -> Option<([String; 2], Vec<[Point; 2]>)> {
        let (mm, percent) = (s.pull_mm.unwrap_or_default(), s.pull_percent.unwrap_or_default());
        if mm[0] == mm[1] && percent[0] == percent[1] && mm[0] >= 0.0 && percent[0] >= 0.0 {
            return None;
        }
        let new = moved(rails, &self.object.rungs, |w| [0, 1].map(|i| mm[i] + w * percent[i] / 100.0))?;
        (s.pull_mm, s.pull_percent) = (Some([0.0; 2]), None);
        self.warn("sides-moved", Severity::Changed, "the pull compensation differs from side to side or makes the satin narrower; the sides were moved instead");
        Some(new)
    }

    /// How much a satin has to be wider on each side, where it is this wide, so that it is sewn as wide as it should be: ZigZag leaves out
    /// the part of the compensation that is more than a share of the width.
    fn short(s: &Stitch, width: f64) -> f64 {
        let (mm, percent) = (s.pull_mm.unwrap_or_default()[0], s.pull_percent.unwrap_or_default()[0]);
        ((mm + width * percent / 100.0 - MOST_PULL * width) / (1.0 + 2.0 * MOST_PULL)).max(0.0)
    }

    fn widened(&mut self) {
        self.warn("sides-moved", Severity::Changed, "ZigZag compensates a narrow satin by no more than a tenth of its width on each side; the satin is wider instead");
    }

    /// ZigZag has one inset, one length and one spacing for everything underneath.
    fn under(&mut self, list: &[Underlay], words: &[(UnderlayKind, &str)], usual: &str, key: &str, sizes: [f64; 2]) {
        let fitting: Vec<&Underlay> = list.iter().filter(|u| words.iter().any(|w| w.0 == u.kind)).collect();
        if fitting.len() < list.len() {
            self.warn("underlay-left-out", Severity::Lost, "a layer of underlay ZigZag doesn't have here");
        }
        let count = |k: UnderlayKind| fitting.iter().filter(|u| u.kind == k).count();
        // Of these there can be as many as it takes: closer together instead.
        let across = |u: &&&Underlay| matches!(u.kind, UnderlayKind::Zigzag | UnderlayKind::Rows);
        if words.iter().any(|w| count(w.0) > 1) || fitting.iter().any(|u| u.repeats.is_some_and(|r| r > 1) && !across(&u)) {
            self.warn("underlay-changed", Severity::Changed, "every layer of underlay is sewn once");
        }
        let names: Vec<&str> = words.iter().filter(|w| count(w.0) > 0).map(|w| w.1).collect();
        if names.is_empty() {
            self.put("u", 0.0);
            return;
        }
        let names = names.join("+");
        // What is usual under a satin depends on its width, and ZigZag measures that in its own way.
        if names != usual || key == "ul" && !self.own {
            self.set.insert(key.into(), names);
        }
        let mut one = |f: fn(&Underlay) -> Option<f64>| {
            let mut all = fitting.iter().filter_map(|u| f(u));
            let first = all.next();
            if all.any(|v| Some(v) != first) && !self.warnings.iter().any(|w| w.code == "underlay-changed") {
                self.warn("underlay-changed", Severity::Changed, "all layers of underlay use the numbers of the first");
            }
            first
        };
        let inset = one(|u| u.inset_mm);
        // Lines across per millimeter, in all layers together. In a zigzag ZigZag counts from one side to the other, not from peak to peak,
        // and it sews it once. Others go there and back.
        let lines = |u: &&Underlay| {
            let mm = u.spacing_mm.as_ref().and_then(Size::value).filter(|v| *v > 0.0)?;
            Some(if u.kind == UnderlayKind::Zigzag { 2.0 * f64::from(u.repeats.unwrap_or(2)) } else { f64::from(u.repeats.unwrap_or(1)) } / mm)
        };
        let lines: f64 = fitting.iter().filter(across).filter_map(lines).sum();
        let spacing = (lines > 0.0).then(|| round(1.0 / lines));
        // The usual lengths differ from layer to layer, so only another one is written.
        let default = |k: UnderlayKind| match k { UnderlayKind::Rows => 3.0, UnderlayKind::Edge if key == "fu" => 2.0, _ => sizes[1] };
        let usual_length = fitting.iter().all(|u| u.length_mm.is_none_or(|l| (l - default(u.kind)).abs() < 5e-4));
        let long = if usual_length { None } else { one(|u| u.length_mm) };
        self.size("ui", "underlay inset", inset, 0.4, [0.0, 3.0]);
        self.size("us", "underlay spacing", spacing, sizes[0], [0.5, 5.0]);
        self.size("ulen", "underlay stitch length", long, 0.0, [1.0, 7.0]);
    }

    fn fill(&mut self, s: &Stitch) {
        let o = self.object;
        self.d = o.areas.iter().flat_map(|a| std::iter::once(&a.outline).chain(&a.holes)).cloned().collect::<Vec<_>>().join(" ");
        let f = self.fabric;
        let mut spacing = f.fill;
        match s.rows {
            Some(Rows::Rings) => (self.kind, spacing) = ("contour", 0.45),
            Some(Rows::Round) => {
                (self.kind, spacing) = ("contour", 0.45);
                self.set.insert("follow".into(), "circle".into());
            }
            Some(Rows::Bent) => self.warn("rows-became-straight", Severity::Changed, "rows that bend with both edges became straight rows"),
            Some(Rows::Straight) | None => {}
        }
        // Theirs turns clockwise, ours the other way.
        let angle = 0.0 - s.angle_deg.unwrap_or(0.0);
        self.size("a", "angle", Some(angle), 0.0, [-360.0, 360.0]);
        let mut first = s.spacing_mm.as_ref().and_then(Size::value);
        if let Some(end) = s.spacing_end_mm.filter(|e| *e > 0.0 && self.kind == "fill") {
            let start = first.unwrap_or(spacing);
            // All the way would be bare cloth at the end, which no last spacing means.
            let part = fade(end.max(start) / end.min(start)).min(if self.own { 1.0 } else { 0.9 });
            first = Some(end.min(start));
            if part > 0.001 {
                self.set.insert("fade".into(), (if end < start { -100.0 } else { 100.0 } * part).round().to_string());
                if !self.own {
                    self.warn("spacing-changed", Severity::Changed, "the rows still spread out across the shape, with the same amount of thread, but ZigZag does most of it in the middle");
                }
            }
        }
        self.size("s", "spacing", first, spacing, [0.05, 20.0]);
        self.size("l", "stitch length", s.length_mm.as_ref().and_then(Size::value), f.length, [0.3, 12.0]);
        self.size("stagger", "stagger", s.stagger.map(f64::from), 4.0, [1.0, 12.0]);
        self.pull(s, None, f.fill_pull);
        if let Some(Underlays::List(list)) = &o.underlay {
            // It sews none by itself under rows that spread out.
            let usual = if self.set.contains_key("fade") { "none" } else { f.fill_underlay() };
            self.under(list, &[(UnderlayKind::Edge, "walk"), (UnderlayKind::Rows, "rows")], usual, "fu", [f.under, 3.0]);
            if let Some(a) = list.iter().find(|u| u.kind == UnderlayKind::Rows).and_then(|u| u.angle_deg) {
                // Rows run both ways, so 100 degrees across is the same as -80.
                let across = 90.0 - (90.0 - (-a - angle)).rem_euclid(180.0);
                self.size("ua", "underlay angle", Some(round(across)), 90.0, [-90.0, 90.0]);
            }
        }
    }

    fn satin(&mut self, s: &Stitch) -> Result<(bool, f64), String> {
        let o = self.object;
        let f = self.fabric;
        let mut s = s.clone();
        let (look, wide) = if let Some(a) = &o.outline {
            self.d = std::iter::once(&a.outline).chain(&a.holes).cloned().collect::<Vec<_>>().join(" ");
            let holes: Vec<Path> = a.holes.iter().map(|h| paths(h)).collect::<Result<Vec<_>, _>>()?.concat();
            ((true, 0.0), width(&paths(&a.outline)?, &holes))
        } else if let Some(line) = &o.center {
            self.d = line.clone();
            let w = o.width_mm.unwrap_or(1.0);
            let more = if self.own { 0.0 } else { Self::short(&s, w) };
            if more > SHORT * w {
                self.widened();
                ((false, round(w + 2.0 * more)), w)
            } else {
                ((false, w), w)
            }
        } else {
            let drawn = o.rails.as_ref().ok_or(format!("{}: a satin without sides", o.id))?;
            let mut new = self.sides(drawn, &mut s);
            if new.is_none() && !self.own {
                let wide = mean_width(drawn)?;
                if Self::short(&s, wide) > SHORT * wide {
                    new = moved(drawn, &o.rungs, |w| [Self::short(&s, w); 2]);
                    if new.is_some() {
                        self.widened();
                    }
                }
            }
            let (rails, rungs) = new.as_ref().map_or((drawn, &o.rungs), |n| (&n.0, &n.1));
            let sides: Vec<Vec<Point>> = rails.iter().filter_map(|r| Some(paths(r).ok()?.first()?.points())).collect();
            // ZigZag counts a rung only where it crosses both rails, each farther along than the one before. One that ends on a rail is left out.
            let [a, b] = sides.as_slice() else { return Err(format!("{}: a satin without sides", o.id)) };
            let on_side = |p: Point, side: &[Point]| if touches(p, side) { p } else { at(along(p, side), side) };
            let rungs = apart(rungs.iter().map(|r| on_rails(r, a, b)).map(|[p, q]| [on_side(p, a), on_side(q, b)]).collect(), &sides);
            let rungs = if crossed(a, b) { between(rungs, a, b) } else { rungs };
            let drawn_across = rungs.iter().map(|r| {
                let far = longer(r, 0.1);
                format!("M {},{} L {},{}", round(far[0][0]), round(far[0][1]), round(far[1][0]), round(far[1][1]))
            });
            self.d = rails.iter().cloned().chain(drawn_across).collect::<Vec<_>>().join(" ");
            self.set.insert("rails".into(), "1+2".into());
            let wide = mean_width(drawn)?;
            let more = longer_way(rails, &rungs)?;
            // Automatic stays automatic, unless that would be far too much thread, or not what the other program came to by itself.
            let usual = f.satin_spacing(wide);
            let came_to = match &s.spacing_mm {
                Some(Size::Auto { value: Some(v), .. }) => *v,
                Some(Size::Auto { scale: Some(k), .. }) => usual * k,
                _ => usual,
            };
            let other = s.spacing_mm.as_ref().is_some_and(Size::is_auto) && !self.own && more <= 1.3 && (came_to / usual - 1.0).abs() > 0.05;
            if other {
                s.spacing_mm = Some(Size::Fixed(came_to));
                self.warn("auto-became-fixed", Severity::Changed, "an automatic spacing became the number it came to; ZigZag's own would be another one");
            }
            let fixed = matches!(s.spacing_mm, Some(Size::Fixed(_)));
            if fixed || !self.own && more > 1.3 {
                s.spacing_mm = Some(Size::Fixed(s.spacing_mm.as_ref().and_then(Size::value).unwrap_or(came_to) * more));
            }
            if !fixed && matches!(s.spacing_mm, Some(Size::Fixed(_))) {
                self.warn("spacing-changed", Severity::Changed, "an automatic spacing became a number: ZigZag would follow the longer side, which is jagged or at a slant, with far too much thread");
            }
            ((false, 0.3), wide)
        };
        let open = if self.set.get("style").is_some_and(|s| s.starts_with('z')) { 3.0 } else { 1.0 };
        if s.pattern.as_deref() == Some("parallel") {
            self.set.insert("style".into(), "s".into());
        } else if s.pattern.is_some() {
            self.warn("setting-left-out", Severity::Lost, "stitch pattern");
        }
        // Automatic stays automatic.
        if let Some(Size::Fixed(v)) = s.spacing_mm {
            self.size("s", "spacing", Some(v / open), 0.0, [0.05, 20.0]);
        }
        if let Some(split) = &s.split_mm {
            self.size("split", "the longest stitch", split.value(), 7.0, [3.0, 100.0]);
        }
        // Without this it stops every second stitch short where they are crowded, by up to half the width.
        if s.short_stitch_inset == Some(0.0) {
            self.put("ss", 0.0);
        }
        self.pull(&s, Some(wide), f.satin_pull);
        if let Some(Underlays::List(list)) = &o.underlay {
            let words = [(UnderlayKind::Center, "center"), (UnderlayKind::Edge, "contour"), (UnderlayKind::Zigzag, "zigzag")];
            self.under(list, &words, f.satin_underlay(wide), "ul", [3.0, 2.5]);
        } else if o.underlay.is_some() && !self.own && (1.0..f.under_from).contains(&wide) {
            // Its own choice here would be none at all.
            self.set.insert("ul".into(), "center".into());
            self.warn("auto-became-fixed", Severity::Changed, "automatic underlay became a center line; ZigZag's own choice would be none under a satin this narrow");
        }
        Ok(look)
    }
}

/// How far a fill fades (1: to bare cloth) so that it has as many rows as one that spreads out evenly to so many times its first spacing.
fn fade(times: f64) -> f64 {
    if times < 1.001 { 0.0 } else { (2.0 - 2.0 * times.ln() / (times - 1.0)).min(1.0) }
}

/// The other way around: how many times its first spacing the last one is.
pub fn times(part: f64) -> f64 {
    let (mut low, mut high) = (1.0, 4.0);
    for _ in 0..40 {
        let middle = (low + high) / 2.0;
        *(if fade(middle) < part { &mut low } else { &mut high }) = middle;
    }
    low
}

/// Would ZigZag turn the second side around? It does where that brings the ends closer together, unless several lines across say otherwise.
fn crossed(a: &[Point], b: &[Point]) -> bool {
    let far = |p: Point, q: Point| length(&[p, q]);
    let (a0, a1, b0, b1) = (a[0], a[a.len() - 1], b[0], b[b.len() - 1]);
    far(a0, a1).max(far(b0, b1)) > 0.05 && far(a0, b1) + far(a1, b0) < far(a0, b0) + far(a1, b1)
}

/// The lines across, and one more between every two.
fn between(rungs: Vec<[Point; 2]>, a: &[Point], b: &[Point]) -> Vec<[Point; 2]> {
    let mut marks: Vec<[f64; 2]> = rungs.iter().map(|r| [along(r[0], a), along(r[1], b)]).chain([[0.0; 2], [length(a), length(b)]]).collect();
    marks.sort_by(|x, y| x[0].total_cmp(&y[0]).then(x[1].total_cmp(&y[1])));
    while marks.len() < 5 {
        let more: Vec<[f64; 2]> = marks.windows(2).map(|w| [0, 1].map(|i| (w[0][i] + w[1][i]) / 2.0)).collect();
        marks.extend(more);
        marks.sort_by(|x, y| x[0].total_cmp(&y[0]).then(x[1].total_cmp(&y[1])));
    }
    marks[1..marks.len() - 1].iter().map(|m| [at(m[0], a), at(m[1], b)]).collect()
}

fn mean_width(rails: &[String; 2]) -> Result<f64, String> {
    let sides = [paths(&rails[0])?, paths(&rails[1])?].concat();
    let [a, b] = [0, 1].map(|i| sides.get(i).map(Path::points).unwrap_or_default());
    if a.is_empty() || b.is_empty() {
        return Ok(0.0);
    }
    let far = |t: f64| length(&[at(length(&a) * t, &a), at(length(&b) * t, &b)]);
    Ok((0..=20).map(|i| far(f64::from(i) / 20.0)).sum::<f64>() / 21.0)
}

/// How much longer a satin is for ZigZag, which follows the longer side from rung to rung, than at a right angle to the stitches.
/// Its spacing is that many times the distance the format means.
pub fn longer_way(rails: &[String; 2], rungs: &[[Point; 2]]) -> Result<f64, String> {
    let sides = [paths(&rails[0])?, paths(&rails[1])?].concat();
    let [a, b] = sides.as_slice() else { return Ok(1.0) };
    let (p, q) = (a.points(), b.points());
    let full = [length(&p), length(&q)];
    let closed = a.closed && b.closed;
    let mut marks: Vec<[f64; 2]> = rungs.iter().map(|r| [along(r[0], &p), along(r[1], &q)]).collect();
    marks.sort_by(|x, y| x[0].total_cmp(&y[0]));
    match marks.first().copied() {
        Some(first) if closed => marks.push([0, 1].map(|k| first[k] + full[k])),
        _ => {
            marks.insert(0, [0.0; 2]);
            marks.push(full);
        }
    }
    let theirs: f64 = marks.windows(2).map(|w| (w[1][0] - w[0][0]).max(if closed { (w[1][1] - w[0][1]).rem_euclid(full[1] + 1e-6) } else { w[1][1] - w[0][1] })).sum();
    let ours: f64 = across(rails, rungs)?.windows(2).map(|w| {
        let (r, s) = (w[0], w[1]);
        let over = [0, 1].map(|k| r[1][k] + s[1][k] - r[0][k] - s[0][k]);
        let wide = over[0].hypot(over[1]);
        let step = |e: usize| {
            let d = [0, 1].map(|k| s[e][k] - r[e][k]);
            if wide < 1e-3 { d[0].hypot(d[1]) } else { ((d[0] * over[1] - d[1] * over[0]) / wide).abs() }
        };
        step(0).max(step(1))
    }).sum();
    Ok(if ours > 0.05 { (theirs / ours).clamp(0.5, 6.0) } else { 1.0 })
}

/// Many lines from one side of a satin to the other, the way its stitches run.
fn across(rails: &[String; 2], rungs: &[[Point; 2]]) -> Result<Vec<[Point; 2]>, String> {
    let sides = [paths(&rails[0])?, paths(&rails[1])?].concat();
    let [a, b] = sides.as_slice() else { return Ok(vec![]) };
    let (a, b) = paired(a, b, rungs, a.closed && b.closed);
    let mut out = vec![];
    for (p, q) in a.pieces().iter().zip(b.pieces()) {
        let (p, q) = (p.points(), q.points());
        let (l, m) = (length(&p), length(&q));
        let n = (l.max(m) / 0.1).ceil().clamp(1.0, 5000.0);
        out.extend((usize::from(!out.is_empty())..=n as usize).map(|i| [at(l * i as f64 / n, &p), at(m * i as f64 / n, &q)]));
    }
    Ok(out)
}
