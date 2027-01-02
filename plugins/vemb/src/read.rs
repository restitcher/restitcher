use crate::parts::{matrix, path, way, Settings, BORDER, CONNECTED, JUMP, NEWER};
use crate::replay::Design;
use embroidery_intent::*;
use plugin_common::geometry::{areas, at, length, parse, round, round2, Matrix, Path, Seg};
use plugin_common::overlap::{gap, ground};
use plugin_common::pairs::{lines, slanted, steps};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

type Item = Map<String, Value>;

struct Reader {
    design: Design,
    doc: Document,
    ids: HashSet<String>,
    /// Object of the design: which one of the file it comes from.
    from: HashMap<String, String>,
    /// How the thread gets from this object to the next, if the program was told.
    told: HashMap<String, After>,
    /// Object: settings it doesn't have because it is from an older version.
    older: Item,
}

pub fn read(root: &Value) -> Result<Document, String> {
    let version = root["formatVersion"].as_str().unwrap_or_default().to_string();
    let mut doc = Document::design("vemb");
    if !version.starts_with("2.") {
        let text = format!("this file has version \"{version}\"; the plugin knows version 2");
        if version.split('.').next().and_then(|v| v.parse::<u32>().ok()).is_none_or(|v| v > 2) {
            return Err(text);
        }
        doc.warnings.push(Warning::new("unknown-version", Severity::Changed, None, text));
    }
    let design = Design::new(root)?;
    doc.source.app = root["appVersion"].as_str().map(|v| format!("Bold Bobbin {v}"));
    doc.source.format_version = Some(version);
    doc.title = design.title.clone().filter(|t| !t.is_empty());
    doc.fabric = design.fabric.clone();
    for (kind, n) in &design.unknown {
        let text = format!("an edit this plugin doesn't know ({kind}); the design can look different");
        doc.warnings.push(Warning { count: Some(*n), ..Warning::new("edit-left-out", Severity::Lost, None, text) });
    }
    let mut r = Reader { design, doc, ids: HashSet::new(), from: HashMap::new(), told: HashMap::new(), older: Map::new() };
    let (mut objects, mut hidden, mut pro) = (vec![], 0, Map::new());
    for o in std::mem::take(&mut r.design.items) {
        if o.get("visible") == Some(&Value::Bool(false)) {
            hidden += 1;
            continue;
        }
        let first = objects.len();
        r.item(&o, &mut objects)?;
        if let Some(why) = o.get("requiresEntitlement").filter(|v| v.is_string()) {
            // Text can become its shapes on the way, so the mark is on those.
            let mut parts = vec![];
            flat(&mut objects[first..], &mut parts);
            pro.extend(parts.into_iter().map(|p| (p.id.clone(), why.clone())));
        }
    }
    if hidden > 0 {
        r.doc.warnings.push(Warning { count: Some(hidden), ..Warning::new("hidden-left-out", Severity::Lost, None, "hidden objects, which Bold Bobbin doesn't sew either") });
    }
    let kept = [("requiresEntitlement", pro), ("without", std::mem::take(&mut r.older))].into_iter().filter(|(_, m)| !m.is_empty());
    let kept: Item = kept.map(|(k, m)| (k.to_string(), m.into())).collect();
    if !kept.is_empty() {
        r.doc.ext.insert("vemb".into(), kept);
    }
    r.connect(&mut objects);
    r.doc.objects = Some(objects);
    plugin_common::place::put(&mut r.doc, [0.0; 2])?;
    Ok(r.doc)
}

/// The spacing Bold Bobbin comes to by itself: the wider the satin, the closer. Measured in its own stitches (1.5.0),
/// where pull compensation makes no difference to it.
fn automatic(width: f64) -> f64 {
    let found = [[0.5, 0.51], [1.0, 0.49], [1.5, 0.47], [2.2, 0.45], [3.0, 0.42], [4.0, 0.4], [5.0, 0.37], [6.0, 0.36], [7.0, 0.34]];
    let i = found.partition_point(|p| p[0] < width);
    match (i.checked_sub(1).map(|i| found[i]), found.get(i)) {
        (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (width - a[0]) / (b[0] - a[0]),
        (Some(a), None) => a[1],
        _ => found[0][1],
    }
}

/// How wide a satin is on average.
fn wide(o: &Object) -> Option<f64> {
    let Some([a, b]) = &o.rails else { return o.width_mm };
    let sides = [a, b].map(|r| parse(r, Matrix::scale(1.0, 1.0)).ok().and_then(|p| p.first().map(Path::points)).unwrap_or_default());
    let [a, b] = sides;
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    let across = |t: f64| length(&[at(length(&a) * t, &a), at(length(&b) * t, &b)]);
    Some((0..=20).map(|i| across(f64::from(i) / 20.0)).sum::<f64>() / 21.0)
}

/// The settings of a new text. A letter only has the ones that are different.
fn usual_text() -> Item {
    let all = serde_json::json!({
        "satinSpacing": 0.4, "satinSpacingMode": "auto", "satinAutoSpacingPct": 100, "satinMaxStitchLength": 7, "shortStitchInset": 0.15,
        "satinUnderlayMode": "auto", "satinUnderlayBands": "standard", "pullCompensation": 0.2, "angle": 15, "rowSpacing": 0.25, "stitchLength": 4,
        "staggers": 4, "fillUnderlay": true, "fillUnderlayStyle": "single", "fillUnderlayEdgeRun": true, "tatamiBackstitch": "standard",
        "runStitchLength": 2.5, "runMinStitchLength": 0.8, "beanRepeats": 0, "runTolerance": 0.07,
    });
    all.as_object().cloned().unwrap_or_default()
}

/// Reads the letters of a font, one after the other.
pub struct Letters(Reader);

impl Letters {
    pub fn new(doc: Document) -> Letters {
        Letters(Reader { design: Design::default(), doc, ids: HashSet::new(), from: HashMap::new(), told: HashMap::new(), older: Map::new() })
    }

    /// `k`: millimetres in one unit of the font.
    pub fn objects(&mut self, name: &str, parts: &[Value], k: f64) -> Result<Vec<Object>, String> {
        let m = Matrix::scale(k, -k);
        // The color is chosen with the text; the program starts with black.
        let thread = Some(self.0.thread("#000000", Some("Black".into())));
        let base = Object { id: name.into(), thread, ..Default::default() };
        let mut all = vec![];
        for p in parts {
            let mut o = p.as_object().cloned().unwrap_or_default();
            o.entry("shape").or_insert(Value::Null);
            let mut set = usual_text();
            set.extend(p["fillParams"].as_object().cloned().unwrap_or_default());
            set.retain(|_, v| !v.is_null());
            o.insert("fillParams".into(), set.into());
            all.extend(self.0.shape(&o, m, &base)?);
        }
        for o in &mut all {
            o.after = o.after.or(self.0.told.get(&o.id).copied());
        }
        Ok(all)
    }

    pub fn done(self) -> Document {
        self.0.doc
    }
}

fn text(o: &Item, key: &str) -> Option<String> {
    o.get(key)?.as_str().filter(|s| !s.is_empty()).map(Into::into)
}
/// One or more objects as one list, also those inside text.
fn flat<'a>(list: &'a mut [Object], out: &mut Vec<&'a mut Object>) {
    for o in list {
        if o.kind == ObjectKind::Lettering {
            flat(o.objects.as_deref_mut().unwrap_or_default(), out);
        } else {
            out.push(o);
        }
    }
}

/// An angle between -180 and 180.
fn half(a: f64) -> f64 {
    180.0 - (180.0 - a).rem_euclid(360.0)
}

/// The same closed line, this far outside it, or inside for less than 0.
fn beside(p: &Path, far: f64) -> Path {
    if far == 0.0 {
        return p.clone();
    }
    let band = Object { center: Some(p.text()), width_mm: Some(2.0 * far.abs()), closed: Some(true), ..Default::default() };
    let edges = ground(&band).into_iter().next().unwrap_or_default();
    match edges.get(usize::from(far < 0.0)).and_then(|e| e.split_first()) {
        Some((start, rest)) => Path { start: *start, segs: rest.iter().map(|q| Seg::Line(*q)).collect(), closed: true },
        None => p.clone(),
    }
}

impl Reader {
    fn warn(&mut self, code: &str, severity: Severity, id: &str, message: impl Into<String>) {
        self.doc.warnings.push(Warning::new(code, severity, Some(id), message));
    }

    fn id(&mut self, wish: &str) -> String {
        let mut id = wish.to_string();
        let mut n = 1;
        while !self.ids.insert(id.clone()) {
            n += 1;
            id = format!("{wish}-{n}");
        }
        id
    }

    fn thread(&mut self, hex: &str, name: Option<String>) -> String {
        let hex = hex.to_lowercase();
        if let Some(t) = self.doc.palette.iter().find(|t| t.hex == hex) {
            return t.id.clone();
        }
        let entry = self.design.palette.iter().find(|c| c.get("hex").and_then(Value::as_str).is_some_and(|h| h.to_lowercase() == hex));
        let real = entry.and_then(|c| self.design.threads.get(c.get("id")?.as_str()?));
        let part = |k: &str| real.and_then(|t| t[k].as_str()).map(String::from);
        // Without a name of its own a color is called like its number.
        let name = part("name").or(entry.and_then(|c| text(c, "name"))).or(name).filter(|n| !n.starts_with('#'));
        let brand = part("brand").map(|b| part("chart").map_or(b.clone(), |c| format!("{b} {c}")));
        let id = format!("t{}", self.doc.palette.len() + 1);
        self.doc.palette.push(Thread { id: id.clone(), hex, name, brand, code: part("code") });
        id
    }

    fn item(&mut self, o: &Item, out: &mut Vec<Object>) -> Result<(), String> {
        let own = text(o, "id").ok_or("an object without an id")?;
        let thread = self.thread(&text(o, "color").unwrap_or("#000000".into()), text(o, "color_name"));
        // Their ids are long random numbers; the first part is enough to tell them apart.
        let long = own.trim_start_matches("vec-");
        let short = if long.len() == 36 && long.split('-').count() == 5 { &long[..8] } else { &own };
        let base = Object { id: short.into(), name: text(o, "customName"), group: self.design.group(&own), thread: Some(thread), ..Default::default() };
        let m = matrix(o.get("transform"));
        let made = if let Some(v) = o.get("vertices") { self.block(v, m, &base) } else { self.shape(o, m, &base)? };
        if made.is_empty() {
            self.warn("object-left-out", Severity::Lost, short, "an object without a shape");
        }
        for o in made.iter().flat_map(|o| std::iter::once(o).chain(o.objects.iter().flatten())) {
            self.from.insert(o.id.clone(), own.clone());
        }
        out.extend(made);
        Ok(())
    }

    /// Stitches from a machine file or a photo: x, y and what to do (0 jump, 1 stitch, 2 cut).
    fn block(&mut self, v: &Value, m: Matrix, base: &Object) -> Vec<Object> {
        let numbers: Vec<f64> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let (mut out, mut points): (Vec<Object>, Vec<Point>) = (vec![], vec![]);
        for t in numbers.as_chunks::<3>().0.iter().map(Some).chain([None]) {
            let p = t.map(|t| m.apply(t[0], t[1]).map(round));
            let what = t.map_or(2.0, |t| t[2]);
            if what == 1.0 {
                points.extend(p);
                continue;
            }
            if points.len() > 1 {
                let after = if what == 2.0 { After::Trim } else { After::Jump };
                let last = t.is_none();
                let id = self.id(&base.id);
                out.push(Object { id, kind: ObjectKind::Manual, after: (!last).then_some(after), points: std::mem::take(&mut points), ..base.clone() });
            }
            points.clear();
            if what == 0.0 {
                points.extend(p); // the needle comes down where a jump ends
            }
        }
        out
    }

    fn shape(&mut self, o: &Item, m: Matrix, base: &Object) -> Result<Vec<Object>, String> {
        let shape = &o["shape"];
        let special = &shape["parametric"];
        let all: Vec<&Value> = shape["contours"].as_array().into_iter().flatten().collect();
        let sets: Item = o.get("fillParams").and_then(Value::as_object).cloned().unwrap_or_default();
        let kind = sets.get("fillType").and_then(Value::as_str).unwrap_or("tatami").to_string();
        let pick = |i: &Value| -> Vec<Path> { i.as_array().into_iter().flatten().filter_map(|i| path(all.get(i.as_u64()? as usize)?, m)).collect() };
        let lines: Vec<Path> = all.iter().filter_map(|c| path(c, m)).collect();
        match special["kind"].as_str() {
            Some("satin_column") => {
                let side = |k: &str| all.iter().find(|c| c["id"] == special[k]).and_then(|c| path(c, m));
                let (Some(a), Some(b)) = (side("leftRailContourId"), side("rightRailContourId")) else { return Ok(vec![]) };
                Ok(vec![self.rails(a, b, special, m, sets, base)])
            }
            Some("text") => {
                let mut made = vec![];
                for part in special["parts"].as_array().into_iter().flatten() {
                    let kind = part["fillType"].as_str().unwrap_or(&kind).to_string();
                    let mut set = sets.clone();
                    set.extend(part["params"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
                    let mut sub = pick(&part["contourIndices"]);
                    let plain = Object { name: None, group: None, ..base.clone() };
                    if kind == "satin" && sub.len() == 2 {
                        let b = sub.pop().expect("there are two");
                        made.push(self.rails(sub.remove(0), b, part, m, set, &plain));
                    } else {
                        made.extend(self.plain(&kind, sub, set, m, &plain));
                    }
                }
                let size = |k: &str| special[k].as_f64();
                let align = match special["align"].as_str() {
                    Some("center") => Align::Center,
                    Some("right") => Align::Right,
                    _ => Align::Left,
                };
                let words = Text {
                    value: special["text"].as_str().unwrap_or_default().into(),
                    font: special["fontFamily"].as_str().unwrap_or_default().into(),
                    height_mm: size("fontSize"),
                    letter_spacing_mm: size("letterSpacing"),
                    line_spacing_mm: size("lineSpacing"),
                    align: Some(align),
                    baseline: None,
                };
                let mut o = Object { id: self.id(&base.id), kind: ObjectKind::Lettering, text: Some(words), objects: Some(made), thread: None, ..base.clone() };
                if special["arc"].is_object() {
                    o.ext.insert("vemb".into(), Map::from_iter([("arc".to_string(), special["arc"].clone())]));
                }
                Ok(vec![o])
            }
            Some("line_art") => {
                // The program looks for a way that sews every line twice; here each line simply goes there and back.
                let twice = special["passes"] == "double";
                let wide = |c: &Value| special["satin"].as_array()?.iter().find(|s| s["contourId"] == c["id"])?["widthMm"].as_f64();
                let mut made = vec![];
                for (c, line) in all.iter().filter_map(|c| Some((c, path(c, m)?))) {
                    let mut set = sets.clone();
                    if let Some(w) = wide(c) {
                        set.insert("satinWidth".into(), w.into());
                        made.extend(self.plain("satin", vec![line], set, m, base));
                    } else {
                        set.insert("runPasses".into(), if twice { 2 } else { 1 }.into());
                        made.extend(self.plain("running", vec![line], set, m, base));
                    }
                }
                if let Some(first) = made.first() {
                    let id = first.id.clone();
                    self.warn("drawing-became-lines", Severity::Changed, &id, "a line drawing became separate lines, sewn one after the other");
                }
                Ok(made)
            }
            Some("pixel_grid") => {
                let mut made = vec![];
                for region in special["regions"].as_array().into_iter().flatten() {
                    let color = &special["slots"][region["slot"].as_u64().unwrap_or(0) as usize]["paletteColorId"];
                    let hex = self.design.palette.iter().find(|c| c.get("id") == Some(color)).and_then(|c| text(c, "hex"));
                    let mut base = base.clone();
                    if let Some(hex) = hex {
                        base.thread = Some(self.thread(&hex, None));
                    }
                    made.extend(self.plain("tatami", pick(&region["contourIndices"]), sets.clone(), m, &base));
                }
                let how = special["method"].as_str().unwrap_or("unknown").to_string();
                if how != "tatami" {
                    for id in made.iter().map(|o| o.id.clone()).collect::<Vec<_>>() {
                        self.warn("pixels-became-fill", Severity::Changed, &id, format!("a picture in pixels ({how}) became a plain fill"));
                    }
                }
                Ok(made)
            }
            _ => Ok(self.plain(&kind, lines, sets, m, base)),
        }
    }

    fn rails(&mut self, a: Path, b: Path, extra: &Value, m: Matrix, set: Item, base: &Object) -> Object {
        let closed = extra["closed"] == true || a.closed && b.closed;
        let rungs = lines(&Path { closed, ..a.clone() }, &Path { closed, ..b.clone() }, closed).unwrap_or_default();
        let sides = [&a, &b].map(|p| Path { closed, ..p.clone() }.text());
        let mut o = Object { id: self.id(&base.id), rails: Some(sides), rungs, closed: closed.then_some(true), ..base.clone() };
        self.satin(&mut o, Settings::new("satin", set), m);
        // Counted along the longer side here, and at a right angle to the stitches in the format.
        let more = slanted(&steps(&a, &b));
        if let Some(Size::Fixed(v) | Size::Auto { value: Some(v), .. }) = o.stitch.as_mut().and_then(|s| s.spacing_mm.as_mut()) {
            *v = round(*v / more);
        }
        o
    }

    fn plain(&mut self, kind: &str, lines: Vec<Path>, set: Item, m: Matrix, base: &Object) -> Vec<Object> {
        let mut made: Vec<Object> = vec![];
        let new = Settings::new(kind, set.clone());
        match kind {
            "running" => made.extend(lines.iter().map(|p| Object { kind: ObjectKind::Run, path: Some(p.text()), ..base.clone() })),
            // From side to side across the shape, or a border along its edge.
            "satin" if new.is("satinFill", "inner") => {
                let closed: Vec<Path> = lines.into_iter().map(|p| Path { closed: true, ..p }).collect();
                made.extend(areas(&closed).into_iter().map(|a| Object { outline: Some(a), ..base.clone() }));
            }
            "satin" => {
                let width = set.get("satinWidth").and_then(Value::as_f64).unwrap_or(BORDER);
                made.extend(lines.iter().map(|p| Object { center: Some(p.text()), width_mm: Some(width), closed: p.closed.then_some(true), ..base.clone() }));
            }
            _ => {
                let closed: Vec<Path> = lines.into_iter().map(|p| Path { closed: true, ..p }).collect();
                if new.is("fillStitch", "applique") {
                    return self.applique(&closed, new, base);
                }
                let areas = areas(&closed);
                if !areas.is_empty() {
                    made.push(Object { kind: ObjectKind::Fill, areas, ..base.clone() });
                }
            }
        }
        let last = made.len().saturating_sub(1);
        for (i, o) in made.iter_mut().enumerate() {
            o.id = self.id(&base.id);
            let set = Settings::new(kind, set.clone());
            match o.kind {
                ObjectKind::Run => self.run(o, set, m),
                ObjectKind::Fill => self.fill(o, set, m),
                _ => self.satin(o, set, m),
            }
            // They belong to all parts together.
            o.entry = o.entry.filter(|_| i == 0);
            o.exit = o.exit.filter(|_| i == last);
        }
        made
    }

    /// Where the fabric goes, what holds it down, and the edge over it: ordinary objects with a stop in between.
    fn applique(&mut self, lines: &[Path], mut set: Settings, base: &Object) -> Vec<Object> {
        let none = || Some(Underlays::List(vec![]));
        let run = |p: &Path, length: f64| {
            let stitch = Some(Stitch { length_mm: Some(Size::Fixed(length)), ..Default::default() });
            Object { kind: ObjectKind::Run, path: Some(p.text()), stitch, ..base.clone() }
        };
        let band = |p: &Path, width: f64, spacing: f64, underlay| {
            let stitch = Some(Stitch { spacing_mm: Some(Size::Fixed(round(spacing))), ..Default::default() });
            Object { center: Some(p.text()), width_mm: Some(width), closed: Some(true), stitch, underlay, ..base.clone() }
        };
        let guide = set.number("appliqueGuideOffsetMm").unwrap_or(0.0);
        let mut steps: Vec<Vec<Object>> = vec![lines.iter().map(|p| run(&beside(p, guide), 2.5)).collect()];
        let (width, step) = (set.number("appliqueTackWidthMm").unwrap_or(2.0), set.number("appliqueTackSpacingMm").unwrap_or(2.0));
        if !set.is("appliqueTack", "none") {
            let tack = |p: &Path| if set.is("appliqueTack", "run") { run(p, step) } else { band(p, width, 2.0 * step, none()) };
            steps.push(lines.iter().map(tack).collect());
        }
        let (width, step) = (set.number("appliqueCoverWidthMm").unwrap_or(3.0), set.number("appliqueCoverSpacingMm").unwrap_or(0.4));
        let place = set.number("appliqueCoverOffsetMm").unwrap_or(0.0);
        if !set.is("appliqueCover", "none") {
            let step = if set.is("appliqueCover", "zigzag") { 2.0 * step } else { step };
            steps.push(lines.iter().map(|p| band(&beside(p, place), width, step, Some(Underlays::Auto("auto".into())))).collect());
        }
        let last = steps.len() - 1;
        // Fabric that is cut before needs no stop to cut it.
        let cut = set.is("appliqueCutting", "preCut");
        for (i, s) in steps.iter_mut().enumerate().take(last) {
            if let Some(o) = s.last_mut().filter(|_| i == 0 || !cut) {
                o.after = Some(After::Stop);
            }
        }
        let mut made = steps.concat();
        for o in &mut made {
            o.id = self.id(&base.id);
        }
        let mut rest = set.rest();
        rest.retain(|k, v| k.starts_with("applique") && !matches!(v.as_str(), Some("run" | "none" | "satin" | "preCut")) && !(k == "appliqueTack" && v == "zigzag"));
        if let Some(o) = made.first_mut().filter(|_| !rest.is_empty()) {
            o.ext.insert("vemb".into(), rest);
        }
        made
    }

    fn finish(&mut self, o: &mut Object, mut set: Settings, m: Matrix) {
        let part = match o.kind {
            ObjectKind::Fill => &NEWER[..1],
            ObjectKind::Satin if o.rails.is_none() => &NEWER[1..],
            ObjectKind::Satin => &NEWER[1..2],
            _ => &[],
        };
        let without: Vec<&str> = part.iter().copied().filter(|k| !set.has(k)).collect();
        if !without.is_empty() {
            self.older.insert(o.id.clone(), without.into());
        }
        o.entry = set.point("entryPoint", m).map(round2);
        o.exit = set.point("exitPoint", m).map(round2);
        match set.word("textConnection").or(set.word("pathConnection")).as_deref() {
            Some("connected") => self.told.insert(o.id.clone(), After::Sew),
            Some("jump") => self.told.insert(o.id.clone(), After::Jump),
            Some("trim") => self.told.insert(o.id.clone(), After::Trim),
            _ => None,
        };
        let rest = set.rest();
        if !rest.is_empty() {
            o.ext.insert("vemb".into(), rest);
        }
    }

    fn run(&mut self, o: &mut Object, mut set: Settings, m: Matrix) {
        // 2 more passes over every stitch = there, back and there again: once around in the format.
        let extra = set.count("beanRepeats").unwrap_or(0);
        if extra % 2 == 1 {
            o.ext.entry("vemb".into()).or_default().insert("beanRepeats".into(), extra.into());
        }
        o.stitch = Some(Stitch {
            length_mm: set.number("runStitchLength").map(Size::Fixed),
            min_length_mm: set.number("runMinStitchLength"),
            repeats: set.count("runPasses").filter(|n| *n > 1),
            bean: Some(extra / 2).filter(|n| *n > 0),
            ..Default::default()
        });
        let kept = std::mem::take(&mut o.ext);
        self.finish(o, set, m);
        for (k, v) in kept {
            o.ext.entry(k).or_default().extend(v);
        }
    }

    fn fill(&mut self, o: &mut Object, mut set: Settings, m: Matrix) {
        let mut spacing = set.number("rowSpacing");
        let rows = [("offset", Rows::Rings), ("spiral", Rows::Round)].into_iter().find(|(k, _)| set.is("fillStitch", k)).map(|x| x.1);
        if rows.is_some() {
            set.word("fillStitch");
            spacing = set.number("curvedSpacing").or(spacing);
        }
        // Bold Bobbin starts at the bottom for an angle of 0, the format at the top.
        let end = set.number("tatamiEndRowSpacing").filter(|_| rows.is_none());
        let turn = if end.is_some() { 180.0 } else { 0.0 };
        o.stitch = Some(Stitch {
            rows: rows.or(Some(Rows::Straight)),
            angle_deg: set.number("angle").map(|a| round(half(a + turn))),
            spacing_end_mm: end,
            spacing_mm: spacing.filter(|v| *v > 0.0).map(Size::Fixed),
            length_mm: set.number("stitchLength").map(Size::Fixed),
            min_length_mm: set.number("tatamiMinStitchLength"),
            stagger: set.count("staggers"),
            pull_mm: set.number("pullCompensation").map(|v| [v; 2]),
            pull_percent: set.number("tatamiPullCompensationPct").map(|v| [v; 2]),
            ..Default::default()
        });
        let mut under = vec![];
        if set.yes("fillUnderlayEdgeRun") {
            under.push(Underlay { kind: UnderlayKind::Edge, length_mm: set.number("fillUnderlayEdgeRunStitchLength"), ..Default::default() });
        }
        if set.yes("fillUnderlay") {
            // One layer lies across the rows, two cross each other under them.
            let double = set.is("fillUnderlayStyle", "double");
            let angle = o.stitch.as_ref().and_then(|s| s.angle_deg).unwrap_or(0.0);
            let one = Underlay {
                kind: UnderlayKind::Rows,
                inset_mm: set.number("fillUnderlayInset"),
                spacing_mm: Some(Size::Fixed(set.number("fillUnderlayRowSpacing").unwrap_or(2.5))),
                length_mm: Some(set.number("fillUnderlayMaxStitchLength").unwrap_or(4.0)),
                ..Default::default()
            };
            let turned = |by: &f64| Underlay { angle_deg: Some(round(half(angle + by))), ..one.clone() };
            under.extend(if double { &[45.0, -45.0][..] } else { &[90.0] }.iter().map(turned));
        } else {
            under.clear(); // no rows, then no run along the edge either
        }
        set.word("fillUnderlayStyle");
        // Curved lines have none.
        o.underlay = Some(Underlays::List(if rows.is_some() { vec![] } else { under }));
        self.finish(o, set, m);
    }

    fn satin(&mut self, o: &mut Object, mut set: Settings, m: Matrix) {
        o.kind = ObjectKind::Satin;
        let auto = !set.is("satinSpacingMode", "fixed");
        set.word("satinSpacingMode");
        // The slanted stitches of a zigzag are twice as far apart. Its name stays with the object.
        let step = if set.is("satinBorder", "zigzag") { 2.0 } else { 1.0 };
        let scale = set.number("satinAutoSpacingPct").map(|v| v * step / 100.0);
        let told = set.number("satinSpacing");
        let value = if auto { wide(o).map(|w| round(automatic(w) * scale.unwrap_or(step))) } else { told.map(|v| round(v * step)) };
        set.word("satinFill");
        set.number("satinWidth");
        o.stitch = Some(Stitch {
            spacing_mm: if auto { Some(Size::Auto { auto: true, value, scale }) } else { value.map(Size::Fixed) },
            split_mm: set.number("satinMaxStitchLength").map(Size::Fixed),
            pull_mm: set.number("pullCompensation").map(|v| [v; 2]),
            // Here 0.1 means 10 percent of the width, and never more than 45; for fills 10 means 10.
            pull_percent: set.number("satinPullCompensationPct").map(|v| [round(v.min(0.45) * 100.0); 2]),
            short_stitch_inset: set.number("shortStitchInset"),
            ..Default::default()
        });
        let manual = set.is("satinUnderlayMode", "manual");
        set.word("satinUnderlayMode");
        let mut list = vec![];
        for (kind, word) in [(UnderlayKind::Center, "center"), (UnderlayKind::Edge, "contour"), (UnderlayKind::Zigzag, "zigzag")] {
            let on = set.yes(&format!("{word}Underlay"));
            let mut size = |what: &str| set.number(&format!("{word}Underlay{what}"));
            let (step, inset, times) = (size("Spacing"), size("Inset"), size("Repeats"));
            let (length_mm, spacing_mm) = if kind == UnderlayKind::Zigzag { (None, step.map(Size::Fixed)) } else { (step, None) };
            if on {
                list.push(Underlay { kind, inset_mm: inset, spacing_mm, length_mm, repeats: times.map(|n| n as u32), ..Default::default() });
            }
        }
        o.underlay = Some(if manual { Underlays::List(list) } else { Underlays::Auto("auto".into()) });
        self.finish(o, set, m);
        // It isn't used while the spacing is automatic, but it comes back when that is turned off.
        if let Some(v) = told.filter(|_| auto) {
            o.ext.entry("vemb".into()).or_default().insert("satinSpacing".into(), v.into());
        }
    }

    /// How the thread gets to the next object: as told, else as far as it is.
    fn connect(&self, objects: &mut [Object]) {
        let mut all = vec![];
        flat(objects, &mut all);
        let plan: Vec<Option<After>> = all.windows(2).map(|w| self.link(w[0], w[1])).collect();
        for (o, after) in all.iter_mut().zip(plan) {
            o.after = after;
        }
    }

    fn link(&self, a: &Object, b: &Object) -> Option<After> {
        if a.after == Some(After::Stop) {
            return a.after;
        }
        if a.thread != b.thread {
            return Some(After::Auto); // it is always cut there
        }
        let own = |o: &Object| self.from.get(&o.id).map(String::as_str);
        // The parts of a text or a block are not in the list of connections.
        if let (Some(x), Some(y)) = (own(a), own(b)) {
            match self.design.links.get(&format!("{x}|{y}")).map(String::as_str).filter(|_| x != y) {
                Some("connected") => return Some(After::Sew),
                Some("jump") => return Some(After::Jump),
                Some("trim") => return Some(After::Trim),
                _ => {}
            }
        }
        if let Some(after) = a.after.or_else(|| self.told.get(&a.id).copied()) {
            return Some(after);
        }
        // Between separate shapes of an unknown route it can only be more; inside text the program looks for the shortest way.
        let sure = own(a) == own(b);
        Some(match way(a, b).map(|w| length(&w)) {
            Some(far) if far > CONNECTED && far <= JUMP => After::Jump,
            Some(_) => After::Auto,
            None => match gap(&ground(a), &ground(b)) {
                far if far <= CONNECTED || far > JUMP => After::Auto,
                _ if sure => After::Jump,
                _ => After::Trim,
            },
        })
    }
}
