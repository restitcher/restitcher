use crate::parts::{contour, usual, way, xy, NEWER};
use embroidery_intent::*;
use plugin_common::column::moved;
use plugin_common::overlap::{falls_apart, gap, ground, islands};
use plugin_common::pairs::{paired, slanted, steps};
use plugin_common::place::hoop;
use plugin_common::geometry::{self, at, length, parse, round, Matrix, Path};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

const FABRICS: &[&str] = &["cotton", "polyester", "denim", "knit", "organza", "felt", "vinyl"];

fn paths(d: &str) -> Result<Vec<Path>, String> {
    parse(d, Matrix::scale(1.0, 1.0))
}

/// Long numbers like the program's own, but the same ones every time.
#[derive(Default)]
struct Ids(u64);
impl Ids {
    fn next(&mut self) -> String {
        self.0 += 1;
        let mix = |salt: u64| {
            let mut x = (self.0 ^ salt).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            x = (x ^ (x >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x ^ (x >> 29)
        };
        let (a, b) = (mix(0x5265_7374), mix(0x6974_6368));
        format!("{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}", a >> 32, (a >> 16) & 0xFFFF, a & 0xFFF, b >> 52, b & 0xFFFF_FFFF_FFFF)
    }
}

struct Writer<'a> {
    ids: Ids,
    log: Vec<Value>,
    warnings: Vec<Warning>,
    object: &'a Object,
    /// Where the next object in the same color can start.
    next: Vec<Point>,
    /// Does the thread come from another object, without a cut?
    follows: bool,
    /// What belongs to the whole file and only this program knows.
    kept: Option<&'a Map<String, Value>>,
    /// Is this from Bold Bobbin itself? Then what it does by default is what is meant.
    own: bool,
}

pub fn write(doc: &Document) -> Result<(Value, Vec<Warning>), String> {
    // The middle of the hoop is at 0,0 here. Others count from a corner of the page, and then the design would be beside the hoop.
    let mut moved = doc.clone();
    moved.shift(hoop(doc)?.map(|v| -v))?;
    let own = doc.source.format.starts_with("vemb");
    let mut apart = vec![];
    if !own {
        // It doesn't cut within an object.
        for o in moved.objects.iter_mut() {
            let parts: Vec<Object> = std::mem::take(o).iter().flat_map(|o| if o.kind == ObjectKind::Fill { islands(o) } else { vec![o.clone()] }).collect();
            for p in parts.iter().filter(|p| p.id.contains("-part2")) {
                apart.push(Warning::new("parts-separated", Severity::Changed, Some(&p.id), "separate parts of a fill are objects of their own now, so the thread between them can be cut"));
            }
            *o = parts;
        }
    }
    let doc = &moved;
    let objects: Vec<&Object> = doc.objects.iter().flatten().collect();
    let none = Object::default();
    let mut w = Writer { ids: Ids::default(), log: vec![], warnings: apart, object: &none, next: vec![], follows: false, kept: doc.ext.get("vemb"), own };
    // The program knows threads by their color only: two that look the same would become one.
    let mut colors: HashMap<&str, String> = HashMap::new();
    let mut used = HashSet::new();
    let mut palette = vec![];
    for t in &doc.palette {
        let hex = other(&t.hex.to_lowercase(), &used);
        used.insert(hex.clone());
        let mut color = json!({"id": w.ids.next(), "hex": hex});
        color["name"] = t.name.clone().unwrap_or_else(|| hex.to_uppercase()).into();
        if hex != t.hex.to_lowercase() {
            for o in objects.iter().filter(|o| o.thread.as_ref() == Some(&t.id)) {
                let text = format!("its color is {hex} now, so that it stays apart from another thread that looks the same");
                w.warnings.push(Warning::new("color-changed", Severity::Changed, Some(&o.id), text));
            }
        }
        colors.insert(&t.id, hex);
        palette.push(color);
    }
    let fabric = doc.fabric.as_deref().filter(|f| FABRICS.contains(f));
    if doc.fabric.is_some() && fabric.is_none() {
        w.warnings.push(Warning::new("fabric-left-out", Severity::Lost, None, "Bold Bobbin doesn't have this fabric"));
    }
    let title = doc.title.clone().unwrap_or("Untitled Design".into());
    let mut group: Option<(&str, Vec<String>)> = None;
    let mut groups = vec![];
    let mut placed: Vec<String> = vec![];
    let mut patches = 0; // objects that were part of an applique
    let mut twins: HashMap<&str, String> = HashMap::new();
    let mut twin = false;
    for (n, &o) in objects.iter().enumerate() {
        w.object = o;
        let cut = |o: &Object| matches!(o.after, Some(After::Trim | After::Stop));
        w.follows = n.checked_sub(1).map(|i| objects[i]).is_some_and(|b| b.thread == o.thread && !cut(b));
        w.next = match objects.get(n + 1).filter(|x| x.thread == o.thread && !cut(o)) {
            Some(x) => way(o, x).map_or_else(|| ground(x).concat().concat(), |w| vec![w[1]]),
            None => vec![],
        };
        if patches > 0 {
            patches -= 1;
            placed.push(placed.last().cloned().unwrap_or_default());
            continue;
        }
        let id = w.ids.next();
        // Reading makes a long number short and keeps every other name, so the object is called the same again.
        let id = if o.id.len() == 8 && o.id.chars().all(|c| c.is_ascii_hexdigit()) { format!("{}{}", o.id, &id[8..]) } else { o.id.clone() };
        let mut color = o.thread.as_deref().and_then(|t| colors.get(t)).cloned().unwrap_or("#000000".into());
        // It only stops for another color, so after a stop comes one that looks the same.
        let before = n.checked_sub(1).map(|i| objects[i]).filter(|b| b.thread == o.thread);
        twin = before.is_some_and(|b| twin != (b.after == Some(After::Stop)));
        if let (true, Some(t)) = (twin, o.thread.as_deref()) {
            let first = color.clone();
            color = twins.entry(t).or_insert_with(|| {
                let hex = other(&first, &used);
                used.insert(hex.clone());
                palette.push(json!({"id": w.ids.next(), "hex": hex, "name": hex.to_uppercase()}));
                hex
            }).clone();
            w.warn("color-changed", Severity::Changed, format!("its color is {color} now, which looks the same: Bold Bobbin only stops for another color"));
        }
        let name = doc.palette.iter().find(|t| Some(&t.id) == o.thread.as_ref()).and_then(|t| t.name.clone()).unwrap_or_else(|| color.to_uppercase());
        let mut new = json!({"id": id, "color": color, "color_name": name, "transform": [1, 0, 0, 1, 0, 0], "visible": true, "locked": false});
        if let Some(name) = &o.name {
            new["customName"] = name.clone().into();
        }
        // Bold Bobbin asks for its paid plan to export some objects; that stays as it was.
        if let Some(why) = w.kept.and_then(|k| k.get("requiresEntitlement")?.get(&o.id)) {
            new["requiresEntitlement"] = why.clone();
        }
        let patch = applique(&objects[n..]);
        let kind = if let Some((count, lines, set)) = patch {
            patches = count - 1;
            w.settings(&mut new, set, &lines);
            "vector.add"
        } else {
            w.build(&mut new)?
        };
        w.edit(kind, new);
        if group.as_ref().map(|g| g.0) != o.group.as_deref() {
            groups.extend(group.take());
            group = o.group.as_deref().map(|g| (g, vec![]));
        }
        if let Some(g) = &mut group {
            g.1.push(id.clone());
        }
        placed.push(id);
        let o = objects[n + patches];
        match (o.after, objects.get(n + patches + 1)) {
            (Some(a @ (After::Sew | After::Jump)), Some(x)) if x.thread != o.thread => {
                w.warn("connection-changed", Severity::Changed, format!("a new color comes next, so the thread is cut instead of \"{a:?}\""));
            }
            _ => {}
        }
    }
    groups.extend(group);
    for (name, ids) in groups {
        let id = format!("scene-{}", w.ids.next());
        w.edit("scene.create", json!({"id": id, "name": name, "parentId": null, "insertIndex": 0}));
        w.edit("scene.reparent", json!({"ids": ids, "newParentId": id, "newIndex": 0}));
    }
    for (i, pair) in objects.windows(2).enumerate().filter(|(i, p)| p[0].thread == p[1].thread && placed[*i] != placed[i + 1]) {
        let kind = match pair[0].after {
            // The ends aren't where the other program had them.
            Some(After::Sew | After::Jump) if !w.own && loose(pair[0], pair[1]) => "trim",
            Some(After::Sew) => "connected",
            Some(After::Jump) => "jump",
            Some(After::Trim | After::Stop) => "trim",
            // By itself it only cuts beyond 10 mm. Its own designs are meant that way.
            _ if !w.own && loose(pair[0], pair[1]) => "trim",
            _ => continue,
        };
        w.edit("connection.set_override", json!({"key": format!("{}|{}", placed[i], placed[i + 1]), "type": kind}));
    }
    let active = palette.first().map_or(Value::Null, |c| c["id"].clone());
    let (hex, name) = palette.first().map_or(("#000000".into(), "Black".into()), |c| (c["hex"].clone(), c["name"].clone()));
    let start = json!({
        "designUuid": w.ids.next(), "title": title, "blocks": [], "vectorObjects": [], "referenceImages": [],
        "sceneTree": {"folders": {}, "children": [["", []]]}, "stitchOrder": [], "palette": palette, "activePaletteColorId": active,
        "connectionOverrides": [], "currentColor": hex, "currentColorName": name, "guides": [], "catalogMappings": [],
        "activeHoopName": null, "fabricPresetId": fabric.unwrap_or("cotton"),
    });
    let count = w.log.len();
    let root = json!({"formatVersion": "2.2.0", "appVersion": "1.5.0", "savedAt": "1970-01-01T00:00:00.000Z", "genesis": start, "log": w.log, "cursor": count});
    Ok((root, w.warnings))
}

/// One part of a letter: its shape and settings.
pub fn part(o: &Object, own: bool, warnings: &mut Vec<Warning>) -> Result<Value, String> {
    let mut w = Writer { ids: Ids::default(), log: vec![], warnings: vec![], object: o, next: vec![], follows: false, kept: None, own };
    if o.kind == ObjectKind::Manual {
        return Err(format!("{}: a letter can't be made of single stitches here", o.id));
    }
    let mut new = json!({});
    w.build(&mut new)?;
    if o.center.is_some() {
        w.warn("width-stays", Severity::Changed, "a satin along a line keeps its width at every letter size");
    }
    // Where it is follows from the shape, and "nodeType" is only for editing.
    new.as_object_mut().expect("it is one").remove("bounding_box");
    let contours = new["shape"]["contours"].as_array_mut();
    contours.into_iter().flatten().flat_map(|c| c["points"].as_array_mut().into_iter().flatten()).filter_map(Value::as_object_mut).for_each(|p| {
        p.remove("nodeType");
    });
    warnings.append(&mut w.warnings);
    Ok(new)
}

/// An automatic spacing stays as it is until the satin is this many times longer for Bold Bobbin.
const AUTO: f64 = 1.3;

/// Without a last piece that is next to nothing beside its last stitch: Bold Bobbin sews a whole bundle there.
fn without_slivers(one: Path, two: Path) -> (Path, Path) {
    // How thick each piece is: its area along its longer side.
    let thin = |(p, q): (&Path, Path)| {
        let ring: Vec<Point> = p.points().into_iter().chain(q.points().into_iter().rev()).collect();
        let twice: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
        let long = length(&p.points()).max(length(&q.points()));
        long > 1.0 && twice.abs() / 2.0 < 0.15 * long
    };
    let steps: Vec<bool> = one.pieces().iter().zip(two.pieces()).map(thin).collect();
    let (from, off) = (steps.iter().take_while(|t| **t).count(), steps.iter().rev().take_while(|t| **t).count());
    if from + off == 0 || from + off >= steps.len() {
        return (one, two);
    }
    let cut = |p: Path| Path { start: p.nodes()[from], segs: p.segs[from..p.segs.len() - off].to_vec(), closed: false };
    (cut(one), cut(two))
}

/// Would the program leave a thread that shows between these two?
fn loose(a: &Object, b: &Object) -> bool {
    let (one, two) = (ground(a), ground(b));
    let Some([mut p, q]) = way(a, b) else { return gap(&one, &two) > 2.0 };
    if let (None, Some(sides)) = (a.exit, &a.rails) {
        // It ends on the side that is nearer to the next one.
        let ends = sides.iter().filter_map(|d| paths(d).ok()?.first()?.nodes().last().copied());
        p = ends.min_by(|x, y| length(&[*x, q]).total_cmp(&length(&[*y, q]))).unwrap_or(p);
    }
    let far = length(&[p, q]);
    // Only what is sewn afterwards hides it.
    let inside = |x: Point| two.iter().any(|s| s.iter().filter(|ring| geometry::inside(ring, x)).count() % 2 == 1);
    let bare = (1..20).map(|i| f64::from(i) / 20.0).filter(|t| !inside([0, 1].map(|i| p[i] + (q[i] - p[i]) * t))).count();
    far > 2.0 && far * bare as f64 / 19.0 > 1.0
}

/// The nearest color that isn't taken: nobody sees the difference.
fn other(hex: &str, used: &HashSet<String>) -> String {
    let number = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    let step = if number & 0xFF > 0x7F { -1 } else { 1 };
    (0i64..256).map(|i| format!("#{:06x}", (i64::from(number) + i * step).clamp(0, 0xFF_FFFF))).find(|h| !used.contains(h)).unwrap_or(hex.into())
}

impl Writer<'_> {
    fn warn(&mut self, code: &str, severity: Severity, message: impl Into<String>) {
        self.warnings.push(Warning::new(code, severity, Some(&self.object.id), message));
    }

    fn edit(&mut self, kind: &str, payload: Value) {
        let id = self.ids.next();
        let time = self.log.len();
        self.log.push(json!({"id": id, "type": kind, "schemaVersion": 1, "timestamp": time, "payload": payload, "author": {"kind": "user"}}));
    }

    /// Shape and settings. Returns the edit that adds it.
    fn build(&mut self, new: &mut Value) -> Result<&'static str, String> {
        let o = self.object;
        for other in o.ext.keys().filter(|k| *k != "vemb") {
            self.warn("settings-left-out", Severity::Lost, plugin_common::only(other));
        }
        if o.kind == ObjectKind::Manual {
            let flat: Vec<f64> = o.points.iter().flat_map(|p| [round(p[0]), round(-p[1]), 1.0]).collect();
            new["vertices"] = json!(flat);
            new["stitch_count"] = o.points.len().into();
            new["patternIndex"] = 0.into();
            new["bounding_box"] = frame(&o.points);
            return Ok("block.add");
        }
        let s = o.stitch.clone().unwrap_or_default();
        let mut set = Map::new();
        let lines = match o.kind {
            ObjectKind::Fill => self.fill(&s, &mut set)?,
            ObjectKind::Run => self.run(&s, &mut set)?,
            ObjectKind::Satin => {
                let (lines, special) = self.satin(&s, &mut set)?;
                if let Some((rungs, closed)) = special {
                    let ids = [self.ids.next(), self.ids.next()];
                    let sides: Vec<Value> = lines.iter().zip(&ids).map(|(p, id)| contour(p, id)).collect();
                    let rungs: Vec<Value> = rungs.iter().map(|r| json!([xy(r[0]), xy(r[1])])).collect();
                    new["shape"] = json!({"contours": sides, "parametric":
                        {"kind": "satin_column", "leftRailContourId": ids[0], "rightRailContourId": ids[1], "rungs": rungs, "closed": closed}});
                }
                lines
            }
            k => return Err(format!("{}: {k:?} can't be written", o.id)),
        };
        let (mut entry, mut exit) = (o.entry, o.exit);
        if !self.own && o.kind == ObjectKind::Fill {
            // It jumps to where it is told to end, over what is sewn already. After a cut the place doesn't matter.
            (entry, exit) = (entry.filter(|_| self.follows), exit.filter(|_| !self.next.is_empty()));
        }
        // The program chooses the ends of a satin itself, whichever way its sides run, and then it is a jump to the next object.
        if let (Some([a, b]), false) = (&o.rails, self.own || o.closed == Some(true)) {
            let end = |d: &str, last: bool| paths(d).ok()?.first().map(Path::nodes).and_then(|n| if last { n.last() } else { n.first() }.copied());
            let first = || Some([end(a, false)?, end(b, false)?]).map(|[p, q]| [0, 1].map(|i| round((p[i] + q[i]) / 2.0)));
            // Both ends of the last stitch are the end: the one on the way to the next object.
            let far = |p: Point| self.next.iter().map(|q| length(&[p, *q])).fold(f64::MAX, f64::min);
            let last = || Some([end(b, true)?, end(a, true)?]).map(|[p, q]| if far(q) + 0.3 < far(p) { q } else { p });
            // Every place it is told costs a few stitches, so only where the thread isn't cut.
            (entry, exit) = (entry.or_else(|| first().filter(|_| self.follows)), exit.or_else(|| last().filter(|_| !self.next.is_empty() || o.entry.is_some())));
        }
        for (key, place) in [("entryPoint", entry), ("exitPoint", exit)] {
            if let Some(p) = place {
                set.insert(key.into(), xy(p));
            }
        }
        if s.push_mm.is_some_and(|v| v != 0.0) || s.lock_start.is_some() || s.lock_end.is_some() || s.pattern.is_some() {
            self.warn("setting-left-out", Severity::Lost, "longer ends, the stitch pattern or the kind of knot");
        }
        let word = ["tatami", "satin", "run"][match o.kind { ObjectKind::Fill => 0, ObjectKind::Satin => 1, _ => 2 }];
        let old = self.kept.and_then(|k| k.get("without")?.get(&o.id)).and_then(Value::as_array);
        for key in NEWER.iter().chain(&["runTolerance"]).filter(|k| k.starts_with(word)) {
            if !old.is_some_and(|list| list.iter().any(|k| k == key)) && (*key != "satinCornerMethod" || o.rails.is_none()) {
                set.insert(key.to_string(), usual(key).unwrap_or_default());
            }
        }
        self.settings(new, set, &lines);
        Ok("vector.add")
    }

    fn settings(&mut self, new: &mut Value, mut set: Map<String, Value>, lines: &[Path]) {
        if new.get("shape").is_none() {
            let list: Vec<Value> = lines.iter().map(|p| contour(p, &self.ids.next())).collect();
            new["shape"] = json!({"contours": list});
        }
        // What only Bold Bobbin knows was already in its own words.
        set.extend(self.object.ext.get("vemb").into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
        new["fillParams"] = set.into();
        new["bounding_box"] = frame(&lines.iter().flat_map(Path::points).collect::<Vec<_>>());
    }

    /// A number, kept within what the program takes.
    fn size(&mut self, set: &mut Map<String, Value>, key: &str, what: &str, v: Option<f64>, least: f64) {
        let Some(v) = v else { return };
        if v < least {
            self.warn("value-changed", Severity::Changed, format!("{what} is {least} now; Bold Bobbin doesn't take less"));
        }
        set.insert(key.into(), json!(round(v.max(least))));
    }

    /// One number for both sides. A percentage is a share of the width: 10 for a fill, 0.1 for a satin.
    fn pull(&mut self, set: &mut Map<String, Value>, s: &Stitch, percent: &str, whole: f64) {
        for (key, what, two, whole) in [("pullCompensation", "pull compensation", s.pull_mm, 1.0), (percent, "pull compensation in percent", s.pull_percent, whole)] {
            let Some([a, b]) = two else { continue };
            if a != b {
                self.warn("pull-changed", Severity::Changed, format!("{what} is the same on both sides now"));
            }
            if (a + b) / 2.0 != 0.0 || whole == 1.0 && key == "pullCompensation" {
                self.size(set, key, what, Some((a + b) / 2.0 / whole), 0.0);
            }
        }
    }

    fn fill(&mut self, s: &Stitch, set: &mut Map<String, Value>) -> Result<Vec<Path>, String> {
        let o = self.object;
        set.insert("fillType".into(), "tatami".into());
        let spacing = s.spacing_mm.as_ref().and_then(Size::value);
        match s.rows {
            Some(Rows::Rings | Rows::Round) => {
                set.insert("fillStitch".into(), if s.rows == Some(Rows::Rings) { "offset" } else { "spiral" }.into());
                self.size(set, "curvedSpacing", "spacing", spacing, 0.3);
            }
            rows => {
                if rows == Some(Rows::Bent) {
                    self.warn("rows-became-straight", Severity::Changed, "rows that bend with both edges became straight rows");
                }
                self.size(set, "rowSpacing", "spacing", spacing, 0.05);
            }
        }
        // Rows that spread out start at the other side here.
        let curved = set.contains_key("fillStitch");
        let end = s.spacing_end_mm.filter(|_| !curved);
        self.size(set, "tatamiEndRowSpacing", "the last spacing", end, 0.05);
        set.insert("angle".into(), json!(s.angle_deg.unwrap_or(0.0) + if end.is_some() { 180.0 } else { 0.0 }));
        if curved && s.spacing_end_mm.is_some() {
            self.warn("spacing-changed", Severity::Changed, "curved lines don't spread out here");
        }
        self.size(set, "stitchLength", "stitch length", s.length_mm.as_ref().and_then(Size::value), 0.5);
        self.size(set, "tatamiMinStitchLength", "the shortest stitch", s.min_length_mm, 0.0);
        if let Some(n) = s.stagger {
            set.insert("staggers".into(), n.max(1).into());
        }
        self.pull(set, s, "tatamiPullCompensationPct", 1.0);
        match &o.underlay {
            Some(Underlays::List(list)) => self.under_fill(list, set, curved),
            Some(Underlays::Auto(_)) if !curved => {
                set.extend([("fillUnderlay".into(), true.into()), ("fillUnderlayStyle".into(), "single".into()), ("fillUnderlayEdgeRun".into(), true.into())]);
                if !self.own && falls_apart(&o.areas, 0.6) {
                    set.insert("fillUnderlayInset".into(), 0.into());
                }
                self.warn("underlay-changed", Severity::Changed, "automatic underlay became a run along the edge and one layer of rows");
            }
            _ => {}
        }
        let all = o.areas.iter().flat_map(|a| std::iter::once(&a.outline).chain(&a.holes));
        Ok(all.map(|d| paths(d)).collect::<Result<Vec<_>, _>>()?.concat())
    }

    fn under_fill(&mut self, list: &[Underlay], set: &mut Map<String, Value>, curved: bool) {
        let of = |k: UnderlayKind| list.iter().filter(|u| u.kind == k).collect::<Vec<_>>();
        let (rows, edge) = (of(UnderlayKind::Rows), of(UnderlayKind::Edge));
        if rows.len() + edge.len() < list.len() || curved && !list.is_empty() {
            self.warn("underlay-left-out", Severity::Lost, "a layer of underlay Bold Bobbin doesn't have here");
        }
        if curved {
            return;
        }
        // Its run along the edge only comes with rows.
        if rows.is_empty() && !edge.is_empty() {
            self.warn("underlay-changed", Severity::Changed, "underlay along the edge now also has rows");
        }
        set.insert("fillUnderlay".into(), (!rows.is_empty() || !edge.is_empty()).into());
        set.insert("fillUnderlayEdgeRun".into(), (!edge.is_empty()).into());
        set.insert("fillUnderlayStyle".into(), if rows.len() > 1 { "double" } else { "single" }.into());
        let angle = self.object.stitch.as_ref().and_then(|s| s.angle_deg).unwrap_or(0.0);
        // One layer lies across the rows here, two at 45 degrees to them.
        let own: &[f64] = if rows.len() > 1 { &[45.0, 135.0] } else { &[90.0] };
        let fits = |a: f64| own.iter().any(|o| ((a - angle - o + 90.0).rem_euclid(180.0) - 90.0).abs() < 1.0);
        let turned = rows.iter().filter_map(|u| u.angle_deg).any(|a| !fits(a));
        let what = [
            (turned, "its angle"),
            (rows.len() > 2 || edge.len() > 1, "the number of layers"),
            (edge.iter().any(|u| u.inset_mm.is_some()), "how far its run along the edge is from the edge"),
        ];
        let what: Vec<&str> = what.into_iter().filter(|w| w.0).map(|w| w.1).collect();
        if !what.is_empty() {
            self.warn("underlay-changed", Severity::Changed, format!("only the underlay: {}. The stitches on top stay as they were", what.join(", ")));
        }
        if let Some(u) = rows.first() {
            self.size(set, "fillUnderlayRowSpacing", "underlay spacing", u.spacing_mm.as_ref().and_then(Size::value), 0.05);
            self.size(set, "fillUnderlayMaxStitchLength", "underlay stitch length", u.length_mm, 0.5);
            self.size(set, "fillUnderlayInset", "underlay inset", u.inset_mm, 0.0);
        }
        // In a narrow shape the rows underneath would be in many parts, and it walks from one to the next, there and back, with far more thread.
        if !self.own && (!rows.is_empty() || !edge.is_empty()) && falls_apart(&self.object.areas, rows.first().and_then(|u| u.inset_mm).unwrap_or(0.6)) {
            set.insert("fillUnderlayInset".into(), 0.into());
            self.warn("underlay-changed", Severity::Changed, "the underlay goes up to the edge, because the shape is narrow in places");
        }
        self.size(set, "fillUnderlayEdgeRunStitchLength", "underlay stitch length", edge.first().and_then(|u| u.length_mm), 0.5);
    }

    fn run(&mut self, s: &Stitch, set: &mut Map<String, Value>) -> Result<Vec<Path>, String> {
        set.insert("fillType".into(), "running".into());
        self.size(set, "runStitchLength", "stitch length", s.length_mm.as_ref().and_then(Size::value), 0.1);
        self.size(set, "runMinStitchLength", "the shortest stitch", s.min_length_mm, 0.0);
        set.insert("beanRepeats".into(), (2 * s.bean.unwrap_or(0)).into());
        if let Some(n) = s.repeats.filter(|n| *n > 1) {
            set.insert("runPasses".into(), n.into());
        }
        paths(self.object.path.as_deref().unwrap_or_default())
    }

    /// Bold Bobbin counts along the longer side from point to point, the format at a right angle to the stitches.
    fn spread(&mut self, s: &mut Stitch, more: f64) {
        match &mut s.spacing_mm {
            Some(Size::Fixed(v)) => *v *= more,
            _ if self.own || more <= AUTO => return,
            Some(Size::Auto { scale, .. }) => *scale = Some(scale.unwrap_or(1.0) * more),
            none => *none = Some(Size::Auto { auto: true, value: None, scale: Some(more) }),
        }
        if !self.own && more > AUTO {
            self.warn("spacing-changed", Severity::Changed, "the satin is slanted or jagged, and Bold Bobbin measures along its longer side; the spacing is wider, for the same amount of thread");
        }
    }

    #[allow(clippy::type_complexity)]
    fn satin(&mut self, s: &Stitch, set: &mut Map<String, Value>) -> Result<(Vec<Path>, Option<(Vec<[Point; 2]>, bool)>), String> {
        let o = self.object;
        let mut s = s.clone();
        set.insert("fillType".into(), "satin".into());
        let (lines, special) = if let Some(a) = &o.outline {
            if !o.rungs.is_empty() {
                self.warn("direction-left-out", Severity::Lost, "which way the stitches cross the shape; Bold Bobbin decides that itself");
            }
            set.insert("satinFill".into(), "inner".into());
            (std::iter::once(&a.outline).chain(&a.holes).map(|d| paths(d)).collect::<Result<Vec<_>, _>>()?.concat(), None)
        } else if let Some(line) = &o.center {
            set.insert("satinWidth".into(), json!(o.width_mm.unwrap_or(crate::parts::BORDER)));
            (paths(line)?, None)
        } else {
            let drawn = o.rails.as_ref().ok_or(format!("{}: a satin without sides", o.id))?;
            let (mm, percent) = (s.pull_mm.unwrap_or_default(), s.pull_percent.unwrap_or_default());
            let same = mm[0] == mm[1] && percent[0] == percent[1] && mm[0] >= 0.0 && percent[0] >= 0.0;
            let new = if same { None } else { moved(drawn, &o.rungs, |w| [0, 1].map(|i| mm[i] + w * percent[i] / 100.0)) };
            if new.is_some() {
                (s.pull_mm, s.pull_percent) = (Some([0.0; 2]), None);
                self.warn("sides-moved", Severity::Changed, "the pull compensation differs from side to side or makes the satin narrower; the sides were moved instead");
            }
            let (rails, mut rungs) = new.unwrap_or_else(|| (drawn.clone(), o.rungs.clone()));
            let sides: Vec<Path> = rails.iter().map(|r| paths(r)).collect::<Result<Vec<_>, _>>()?.concat();
            let [a, b] = [0, 1].map(|i| sides.get(i).map(Path::points).unwrap_or_default());
            if sides.len() != 2 || a.len() < 2 || b.len() < 2 {
                return Err(format!("{}: a satin without sides", o.id));
            }
            let across = |t: f64| [at(length(&a) * t, &a), at(length(&b) * t, &b)];
            let closed = o.closed == Some(true) || sides.iter().all(|p| p.closed);
            if closed && rungs.is_empty() {
                rungs.push(across(0.0));
            }
            let (one, two) = paired(&Path { closed, ..sides[0].clone() }, &Path { closed, ..sides[1].clone() }, &rungs, closed);
            let (one, two) = if closed || self.own { (one, two) } else { without_slivers(one, two) };
            self.spread(&mut s, slanted(&steps(&one, &two)));
            let mut rungs: Vec<[Point; 2]> = one.nodes().into_iter().zip(two.nodes()).map(|(p, q)| [p, q]).collect();
            if closed {
                rungs.pop();
            }
            let sides = vec![one, two];
            (sides, Some((rungs, closed)))
        };
        // It counts every slanted stitch of a zigzag, the format every second one.
        let zigzag = o.ext.get("vemb").and_then(|e| e.get("satinBorder")).is_some_and(|b| b == "zigzag");
        let step = if zigzag { 2.0 } else { 1.0 };
        match &s.spacing_mm {
            Some(Size::Fixed(v)) => {
                set.insert("satinSpacingMode".into(), "fixed".into());
                self.size(set, "satinSpacing", "spacing", Some(v / step), 0.1);
            }
            auto => {
                set.insert("satinSpacingMode".into(), "auto".into());
                if !set.contains_key("satinSpacing") {
                    self.size(set, "satinSpacing", "spacing", auto.as_ref().and_then(Size::value).map(|v| v / step), 0.1);
                }
                if let Some(Size::Auto { scale: Some(k), .. }) = auto {
                    let k = k / step;
                    let near = k.clamp(0.5, 2.0);
                    if near != k {
                        self.warn("value-changed", Severity::Changed, format!("automatic spacing is {near} times the usual now, not {k}"));
                    }
                    set.insert("satinAutoSpacingPct".into(), json!(round(near * 100.0)));
                }
            }
        }
        self.size(set, "satinMaxStitchLength", "the longest stitch", s.split_mm.as_ref().and_then(Size::value), 0.5);
        self.size(set, "shortStitchInset", "short stitches", s.short_stitch_inset, 0.0);
        self.pull(set, &s, "satinPullCompensationPct", 100.0);
        set.insert("satinUnderlayMode".into(), if matches!(o.underlay, Some(Underlays::List(_))) { "manual" } else { "auto" }.into());
        if let Some(Underlays::List(list)) = &o.underlay {
            let words = [(UnderlayKind::Center, "center"), (UnderlayKind::Edge, "contour"), (UnderlayKind::Zigzag, "zigzag")];
            for (kind, word) in words {
                let mut layers = list.iter().filter(|u| u.kind == kind);
                let first = layers.next();
                set.insert(format!("{word}Underlay"), first.is_some().into());
                let Some(u) = first else { continue };
                let step = if kind == UnderlayKind::Zigzag { u.spacing_mm.as_ref().and_then(Size::value) } else { u.length_mm };
                self.size(set, &format!("{word}UnderlaySpacing"), "underlay spacing", step, 0.1);
                let center = kind == UnderlayKind::Center;
                if !center {
                    self.size(set, &format!("{word}UnderlayInset"), "underlay inset", u.inset_mm, 0.0);
                } else if let Some(n) = u.repeats {
                    set.insert("centerUnderlayRepeats".into(), n.max(1).into());
                }
                if layers.next().is_some() || !center && u.repeats.is_some_and(|r| r > 1) || center && u.inset_mm.is_some() {
                    self.warn("underlay-changed", Severity::Changed, "every kind of underlay is sewn once, and the middle one has no distance from the edge");
                }
            }
            if list.iter().any(|u| u.kind == UnderlayKind::Rows) {
                self.warn("underlay-left-out", Severity::Lost, "rows under a satin");
            }
        }
        Ok((lines, special))
    }
}

/// A line, a stop, what holds the fabric (or not), and a border over the same line: this program has one object for it.
fn applique(all: &[&Object]) -> Option<(usize, Vec<Path>, Map<String, Value>)> {
    let first = all.iter().position(|o| o.after == Some(After::Stop))? + 1;
    let ring = |o: &Object| {
        let path = paths(o.path.as_deref().or(o.center.as_deref())?).ok()?;
        path.into_iter().next().filter(|p| p.closed || o.closed == Some(true)).map(|p| Path { closed: true, ..p })
    };
    // Every step goes around the same shapes.
    let step = |i: usize| -> Option<(&[&Object], Vec<Path>)> {
        let part = all.get(i * first..(i + 1) * first)?;
        let same = part.iter().all(|o| o.kind == part[0].kind && o.thread == all[0].thread && (o.kind == ObjectKind::Run || o.center.is_some()));
        let lines: Vec<Path> = part.iter().map(|o| ring(o)).collect::<Option<_>>()?;
        same.then_some((part, lines))
    };
    let size = |p: &[Path]| geometry::frame(p);
    let near = |a: &[Path], b: &[Path]| {
        let ((p, s), (q, t)) = (size(a), size(b));
        (0..2).all(|i| (p[i] + s[i] / 2.0 - q[i] - t[i] / 2.0).abs() < 0.5 && (s[i] - t[i]).abs() < 10.0)
    };
    let (guide, line) = step(0).filter(|s| s.0[0].kind == ObjectKind::Run)?;
    let border = |s: &Option<(&[&Object], Vec<Path>)>| s.as_ref().is_some_and(|s| s.0[0].kind == ObjectKind::Satin && near(&s.1, &line));
    let (two, three) = (step(1), step(2));
    // With a step in between, that one holds the fabric.
    let (tack, cover) = if border(&three) && two.as_ref().is_some_and(|s| near(&s.1, &line)) { (two, three?) } else if border(&two) { (None, two?) } else { return None };
    let mut set = Map::from_iter([("fillType".to_string(), "tatami".into()), ("fillStitch".into(), "applique".into())]);
    let mut put = |k: &str, v: Value| set.insert(format!("applique{k}"), v);
    let step = |o: &Object| o.stitch.as_ref().and_then(|s| s.spacing_mm.as_ref()?.value());
    let shape = tack.as_ref().map_or(&cover.1, |t| &t.1).clone();
    for (key, other) in [("GuideOffsetMm", &line), ("CoverOffsetMm", &cover.1)] {
        let away = (size(other).1[0] - size(&shape).1[0]) / 2.0;
        if away.abs() > 0.05 {
            put(key, json!((away.clamp(-5.0, 5.0) * 100.0).round() / 100.0));
        }
    }
    match &tack {
        None => put("Tack", "none".into()),
        Some((o, _)) if o[0].kind == ObjectKind::Run => {
            put("TackSpacingMm", json!(o[0].stitch.as_ref().and_then(|s| s.length_mm.as_ref()?.value()).unwrap_or(2.0).clamp(0.3, 10.0)));
            put("Tack", "run".into())
        }
        Some((o, _)) => {
            put("TackSpacingMm", json!(round(step(o[0]).unwrap_or(4.0) / 2.0).clamp(0.3, 10.0)));
            put("TackWidthMm", json!(o[0].width_mm.unwrap_or(2.0).clamp(0.3, 10.0)));
            put("Tack", "zigzag".into())
        }
    };
    if tack.as_ref().is_some_and(|t| t.0[first - 1].after != Some(After::Stop)) {
        put("Cutting", "preCut".into());
    }
    let border = cover.0[0];
    let zigzag = guide[0].ext.get("vemb").and_then(|e| e.get("appliqueCover")).is_some_and(|c| c == "zigzag");
    put("CoverWidthMm", json!(border.width_mm.unwrap_or(3.0).clamp(0.5, 10.0)));
    put("CoverSpacingMm", json!(round(step(border).unwrap_or(0.4) / if zigzag { 2.0 } else { 1.0 }).clamp(0.1, 5.0)));
    let count = if tack.is_some() { 3 } else { 2 } * first;
    Some((count, shape, set))
}

/// Left, bottom, right, top.
fn frame(points: &[Point]) -> Value {
    let all = |i: usize| points.iter().map(move |p| p[i]);
    let low = |i| all(i).fold(f64::MAX, f64::min);
    let high = |i| all(i).fold(f64::MIN, f64::max);
    json!([round(low(0)), round(-high(1)), round(high(0)), round(-low(1))])
}
