use crate::write::MOST_PULL;
use crate::tokens::{merged, Fabric, Set, Words};
use embroidery_intent::*;
use plugin_common::geometry::{areas, at, frame, length, longer, on_rails, parse, rails, round, round2, Matrix, Path, Seg};
use plugin_common::overlap::{area, ground, left, meet, Shapes};
use plugin_common::svg::{open, page, path_data, transform, Style};
use roxmltree::Node;
use serde_json::Value;
use std::collections::HashSet;

/// On the drawing: fabric, hoop and so on. The second one is from when the program had another name.
pub const SETTINGS: [&str; 2] = ["data-zigzag", "data-threadline"];
pub const GUIDES: &str = "data-zigzag-satin";
/// The shape before what others cover was cut away.
pub const WHOLE: &str = "whole";
/// Where the middle of the hoop is on the drawing, in tenths of a millimetre. ZigZag puts a design without it in the middle.
pub const PLACE: &str = "data-zigzag-hoop-origin";
/// Two ends this close together make a ring, for ZigZag.
const RING: f64 = 0.5;
const INK: &str = "http://inkstitch.org/namespace";

/// Is this drawing meant for ZigZag? It says so itself once it was saved there. Before that only the names of the shapes do.
pub fn recognizes(svg: &str) -> bool {
    let Ok(xml) = open(svg) else { return false };
    let root = xml.root_element();
    if SETTINGS.iter().any(|a| root.has_attribute(*a)) {
        return true;
    }
    let ids = || root.descendants().filter_map(|n| n.attribute("id"));
    !root.descendants().any(|n| n.namespaces().any(|s| s.uri() == INK)) && ids().map(Words::new).any(|w| !w.shape.is_empty() || !w.stroke.is_empty())
}

/// What the groups around an element say.
#[derive(Clone, Default)]
struct Given {
    shape: Set,
    stroke: Set,
    group: Option<String>,
}

/// An object, and what it does to others when ZigZag sews.
struct Item {
    number: Option<u32>,
    object: Object,
    /// What it hides.
    cover: Option<Shapes>,
    /// Is it cut where others hide it?
    cut: bool,
    /// It stays where it is in the order.
    keep: bool,
}

struct Reader {
    doc: Document,
    fabric: Fabric,
    items: Vec<Item>,
    ids: HashSet<String>,
    told: HashSet<String>,
    /// Shapes that are switched off.
    unsewn: u32,
}

pub fn read(svg: &str) -> Result<Document, String> {
    let xml = open(svg)?;
    let root = xml.root_element();
    let mut doc = Document::design("zigzag-svg");
    doc.source.app = Some("ZigZag".into());
    let said = SETTINGS.iter().find_map(|a| root.attribute(*a)).unwrap_or_default();
    let set = |k: &str| said.split_whitespace().filter_map(|w| w.split_once('=')).find(|w| w.0 == k).map(|w| w.1);
    let fabric = set("fabric").and_then(Fabric::find).unwrap_or(Fabric::find("standard").expect("it is there"));
    doc.fabric = Some(fabric.id.into());
    doc.hoop_mm = set("hoop").and_then(|h| h.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]));
    // Without settings ZigZag sorts by color and cuts away what is covered. Saved again, it should still do that.
    let settings = if said.is_empty() { format!("fabric={}", fabric.id) } else { said.to_string() };
    doc.ext.entry("zigzag".into()).or_default().insert("settings".into(), settings.into());
    let mut r = Reader { doc, fabric, items: vec![], ids: HashSet::new(), told: HashSet::new(), unsewn: 0 };
    let (style, unread) = Style::new(root);
    if unread {
        r.warn("style-sheet", Severity::Changed, None, "part of the style sheet is not read; some colors may be wrong");
    }
    r.walk(root, page(root), &style, &Given::default())?;
    if r.unsewn > 0 {
        let n = r.unsewn;
        r.warn("not-sewn", Severity::Info, None, format!("{n} shapes are switched off in ZigZag and were left out"));
    }
    // Some designs number their objects; the rest comes after those, in the order of the drawing.
    r.items.sort_by_key(|i| i.number.unwrap_or(u32::MAX));
    let mut items = std::mem::take(&mut r.items);
    if set("hat") == Some("1") {
        r.warn("cap-order", Severity::Changed, None, "ZigZag sews this design from the middle out, for a cap; other programs get the order of the drawing");
    } else if set("group") != Some("0") {
        items = by_color(items);
    }
    if set("overlaps") != Some("0") {
        r.uncover(&mut items);
    }
    r.doc.objects = Some(items.into_iter().map(|i| i.object).collect());
    if let Some(hoop) = root.attribute(PLACE).and_then(place) {
        plugin_common::place::put(&mut r.doc, hoop)?;
    }
    Ok(r.doc)
}

fn place(said: &str) -> Option<Point> {
    let mut all = said.split_whitespace().map(|v| v.parse::<f64>().ok().filter(|v| v.is_finite()));
    match said {
        "true" => Some([0.0; 2]), // for a short time it only said that there is a place, on ZigZag's own page around 0,0
        _ => Some([all.next()?? / 10.0, all.next()?? / 10.0]),
    }
}

/// ZigZag sews what it can in the thread that is on the machine: a shape comes earlier unless it lies on something not sewn yet.
fn by_color(mut open: Vec<Item>) -> Vec<Item> {
    let ground: Vec<Shapes> = open.iter().map(|i| ground(&i.object)).collect();
    let mut left: Vec<usize> = (0..open.len()).collect();
    let mut order: Vec<usize> = vec![];
    while !left.is_empty() {
        let fixed = |i: usize| open[i].object.after == Some(After::Stop) || open[i].keep;
        let free = |&k: &usize| {
            let (j, before) = (left[k], &left[..k]);
            before.iter().all(|&i| !fixed(i) && !meet(&ground[i], &ground[j])) && (k == 0 || !fixed(j))
        };
        let thread = order.last().map(|&i| &open[i].object.thread);
        let same = |&k: &usize| Some(&open[left[k]].object.thread) == thread;
        let next = (0..left.len()).filter(same).find(free).unwrap_or(0);
        order.push(left.remove(next));
    }
    let mut items: Vec<Option<Item>> = open.drain(..).map(Some).collect();
    order.into_iter().filter_map(|i| items[i].take()).collect()
}

impl Reader {
    /// ZigZag doesn't sew what other shapes cover, apart from half a millimetre under their edges. So that is not in the shapes either; the
    /// whole ones are kept for ZigZag.
    fn uncover(&mut self, items: &mut Vec<Item>) {
        let mut above: Vec<Shapes> = vec![];
        let mut gone = vec![];
        for (n, item) in items.iter_mut().enumerate().rev() {
            let o = &mut item.object;
            if item.cut {
                let over: Vec<&Shapes> = above.iter().collect();
                if let Some(rest) = left(&o.areas.iter().flat_map(area).collect(), &over, 0.5, 1.5) {
                    if rest.is_empty() {
                        self.warn("covered", Severity::Changed, Some(&o.id), "other shapes cover it completely; ZigZag doesn't sew it, so it was left out");
                        gone.push(n);
                        continue;
                    }
                    let whole: Vec<&str> = o.areas.iter().flat_map(|a| std::iter::once(&a.outline).chain(&a.holes)).map(String::as_str).collect();
                    o.ext.entry("zigzag".into()).or_default().insert(WHOLE.into(), whole.join(" ").into());
                    o.areas = rest;
                    self.once("overlaps-cut", Severity::Info, "what other shapes cover is cut away, as ZigZag does when it sews".into());
                }
            }
            above.extend(item.cover.take());
        }
        for n in gone {
            items.remove(n);
        }
    }

    fn warn(&mut self, code: &str, severity: Severity, object: Option<&str>, message: impl Into<String>) {
        self.doc.warnings.push(Warning::new(code, severity, object, message));
    }

    fn once(&mut self, code: &str, severity: Severity, text: String) {
        if self.told.insert(text.clone()) {
            self.warn(code, severity, None, text);
        }
    }

    fn walk(&mut self, node: Node, m: Matrix, style: &Style, given: &Given) -> Result<(), String> {
        let tag = node.tag_name().name();
        if matches!(tag, "defs" | "metadata" | "symbol" | "clipPath" | "mask" | "pattern" | "marker" | "style" | "title" | "desc") {
            return Ok(());
        }
        let style = style.inherit(node);
        if style.hidden() || style.get("visibility") == Some("hidden") {
            return Ok(());
        }
        let m = m.then(transform(node));
        let words = Words::new(node.attribute("id").unwrap_or_default());
        if let Some(d) = path_data(node) {
            if node.attributes().any(|a| a.namespace() == Some(INK)) {
                self.once("other-settings", Severity::Changed, "the drawing also has settings for Ink/Stitch; only the ones for ZigZag were read".into());
            }
            self.element(node, parse(&d, m)?, m, &style, given, words);
            return Ok(());
        }
        let left_out = match tag {
            "text" => {
                let text: String = node.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
                format!("the text \"{}\": ZigZag draws its letters with a font of your computer; turn it into outlines there first", text.trim())
            }
            "use" => "a copy of another shape (clone)".into(),
            "image" => "a picture".into(),
            _ => String::new(),
        };
        if !left_out.is_empty() {
            self.warn("left-out", Severity::Lost, node.attribute("id"), left_out);
            return Ok(());
        }
        let mut inner = given.clone();
        if node.parent_element().is_some() {
            inner.shape = merged(&given.shape, &words.shape);
            inner.stroke = merged(&given.stroke, &words.stroke);
            inner.group = Some(words.name).filter(|n| !n.is_empty()).or(inner.group);
        }
        node.children().filter(Node::is_element).try_for_each(|c| self.walk(c, m, &style, &inner))
    }

    /// A shape can have a fill and an outline: two objects, each with its own settings.
    fn element(&mut self, node: Node, paths: Vec<Path>, m: Matrix, style: &Style, given: &Given, words: Words) {
        let seen = |k: &str| [k, "opacity"].iter().all(|k| style.get(k).and_then(|v| v.parse::<f64>().ok()) != Some(0.0));
        let color = |k: &str, default: &str| {
            let blend = style.get(k).is_some_and(|v| v.starts_with("url("));
            (if blend { first_color(node, style.get(k)?) } else { style.color(k, default) }).map(|c| (c, blend))
        };
        let own = |set: &Set| set.get("inherit").is_some_and(|v| v == "0");
        let fill = color("fill", "black").filter(|_| seen("fill-opacity") && paths.iter().any(|p| p.points().len() > 2));
        let stroke = color("stroke", "none").filter(|_| seen("stroke-opacity"));
        let filled = fill.is_some();
        if let Some((hex, blend)) = fill {
            let set = if own(&words.shape) { words.shape.clone() } else { merged(&given.shape, &words.shape) };
            if blend {
                self.once("blend-left-out", Severity::Changed, "a blend of colors became its first color".into());
            }
            let kind = set.get("kind").map_or("fill", String::as_str).to_string();
            let made = self.filled(node, &kind, &paths, &set, m);
            self.push(made, &words.name, hex, &set, given);
        }
        if let Some((hex, _)) = stroke {
            let mut set = if filled {
                let from = if own(&words.stroke) { Given::default() } else { given.clone() };
                let mut base = from.shape;
                ["kind", "keep", "via"].iter().for_each(|k| {
                    base.remove(*k);
                });
                merged(&base, &merged(&from.stroke, &words.stroke))
            } else {
                let from = if own(&words.shape) { Given::default() } else { given.clone() };
                merged(&merged(&from.shape, &words.shape), &merged(&from.stroke, &words.stroke))
            };
            let width = number(&set, "w").unwrap_or(style.width() * m.size());
            let kind = match set.get("kind").map(String::as_str) {
                Some("fill") | None => if width >= 1.0 { "satin" } else { "run" },
                Some("contour" | "applique") => "run",
                Some(k) => k,
            }
            .to_string();
            set.insert("kind".into(), kind.clone());
            let made = self.line(&kind, &paths, &set, width);
            self.push(made, &words.name, hex, &set, given);
        }
    }

    fn thread(&mut self, hex: String) -> String {
        if let Some(t) = self.doc.palette.iter().find(|t| t.hex == hex) {
            return t.id.clone();
        }
        let id = format!("t{}", self.doc.palette.len() + 1);
        self.doc.palette.push(Thread { id: id.clone(), hex, ..Default::default() });
        id
    }

    fn unique(&mut self, wish: &str) -> String {
        let mut id = wish.to_string();
        let mut n = 1;
        while !self.ids.insert(id.clone()) {
            n += 1;
            id = format!("{wish}-{n}");
        }
        id
    }

    /// What all kinds have in common.
    fn push(&mut self, made: Vec<Object>, name: &str, hex: String, set: &Set, given: &Given) {
        let yes = |k: &str| set.get(k).is_some_and(|v| v == "1");
        if set.get("kind").is_some_and(|k| k == "skip") || yes("hide") {
            self.unsewn += 1;
            return;
        }
        if let (true, Some(before)) = (yes("trimbefore"), self.items.last_mut().map(|i| &mut i.object)) {
            before.after = before.after.filter(|a| *a != After::Auto).or(Some(After::Trim));
        }
        let hex = set.get("t").filter(|t| t.trim_start_matches('#').len() == 6).map_or(hex, |t| format!("#{}", t.trim_start_matches('#')));
        let thread = self.thread(hex);
        let last = made.len().saturating_sub(1);
        // The fabric that is sewn on covers everything inside its edge.
        let patch = set.get("kind").filter(|k| *k == "applique").map(|_| {
            let edges: Vec<Path> = made.iter().filter(|o| o.path.is_some() || o.center.is_some()).filter_map(|o| parse(o.path.as_ref().or(o.center.as_ref())?, Matrix::scale(1.0, 1.0)).ok()).flatten().collect();
            areas(&edges).iter().flat_map(area).collect::<Shapes>()
        });
        for (i, mut o) in made.into_iter().enumerate() {
            let wish = if name.is_empty() { format!("o{}", self.items.len() + 1) } else { name.to_string() };
            o.id = self.unique(&wish);
            o.group = given.group.clone();
            o.thread = Some(thread.clone());
            if i == last {
                let after = [("trim", After::Trim), ("stop", After::Stop)];
                o.after = o.after.or(after.into_iter().rfind(|(k, _)| yes(k)).map(|x| x.1));
            }
            // It cuts the thread wherever it would show.
            o.after = o.after.or(Some(After::Auto));
            let rest: serde_json::Map<String, Value> =
                set.iter().filter(|(k, v)| !known(&o, k, v)).map(|(k, v)| (k.clone(), v.as_str().into())).collect();
            if !rest.is_empty() {
                o.ext.entry("zigzag".into()).or_default().extend(rest);
            }
            // Only these are cut, and what is open enough to see through covers nothing.
            let plain = o.kind == ObjectKind::Fill && !o.ext.get("zigzag").is_some_and(|e| e.contains_key("kind"));
            let wide = o.stitch.as_ref().filter(|s| s.rows != Some(Rows::Straight)).and_then(|s| s.spacing_mm.as_ref()?.value()).is_some_and(|v| v > 1.5);
            let cover = match (&patch, o.kind) {
                (Some(p), _) => (i == last).then(|| p.clone()),
                (_, ObjectKind::Satin) => Some(ground(&o)),
                (_, ObjectKind::Fill) if plain && !wide && !set.contains_key("fade") && !set.contains_key("stops") => Some(ground(&o)),
                _ => None,
            };
            let number = number(set, "o").map(|v| v as u32);
            self.items.push(Item { number, object: o, cover, cut: plain && !wide, keep: yes("keep") });
        }
    }

    /// Stitch types this format has no name for: other programs get something plain.
    fn special(&mut self, kind: &str, plain: &str) {
        self.once("special-stitch", Severity::Changed, format!("{kind} is kept for ZigZag only; other programs get {plain}"));
    }

    fn filled(&mut self, node: Node, kind: &str, paths: &[Path], set: &Set, m: Matrix) -> Vec<Object> {
        let closed: Vec<Path> = paths.iter().filter(|p| p.points().len() > 2).map(|p| Path { closed: true, ..p.clone() }).collect();
        match kind {
            "skip" => vec![Object::default()],
            "satin" => self.outlines(node, &closed, set, m),
            "run" => closed.iter().map(|p| self.run(p, set)).collect(),
            "manual" => closed.iter().map(|p| self.manual(p)).collect(),
            "blanket" | "couching" => {
                self.special(kind, "a plain line");
                closed.iter().map(|p| self.run(p, set)).collect()
            }
            "applique" => self.applique(&closed, set),
            _ => {
                if !matches!(kind, "fill" | "contour") {
                    self.special(kind, "a plain fill");
                }
                vec![self.fill(&closed, kind, set)]
            }
        }
    }

    fn fill(&self, paths: &[Path], kind: &str, set: &Set) -> Object {
        let f = self.fabric;
        let rings = kind == "contour";
        // Theirs turns clockwise, ours the other way.
        let angle = 0.0 - number(set, "a").unwrap_or(0.0);
        let first = number(set, "s").unwrap_or(if rings { 0.45 } else { f.fill });
        // Its rows open up across the shape, or for a number below zero the other way around.
        let part = number(set, "fade").filter(|p| kind == "fill" && !set.contains_key("stops") && p.abs() >= 1.0).map(|p| p.clamp(-100.0, 100.0) / 100.0);
        let last = part.map(|p| (first * crate::write::times(p.abs()) * 1e4).round() / 1e4);
        let (start, end) = if part.is_some_and(|p| p < 0.0) { (last.unwrap_or(first), Some(first)) } else { (first, last) };
        let s = Stitch {
            angle_deg: Some(angle),
            spacing_mm: Some(Size::Fixed(start)),
            spacing_end_mm: end,
            length_mm: Some(Size::Fixed(number(set, "l").unwrap_or(f.length))),
            rows: match (rings, set.get("follow").map(String::as_str)) {
                (true, Some("circle")) => Some(Rows::Round),
                (true, _) => Some(Rows::Rings),
                _ => Some(Rows::Straight),
            },
            stagger: Some(number(set, "stagger").map_or(4, |v| v.max(1.0) as u32)),
            pull_mm: Some([number(set, "pc").unwrap_or(f.fill_pull); 2]),
            ..Default::default()
        };
        let inset = Some(number(set, "ui").unwrap_or(0.4));
        let passes = if set.get("u").is_some_and(|u| u == "0") { "none" } else { set.get("fu").map_or(if part.is_some() { "none" } else { f.fill_underlay() }, String::as_str) };
        let under = passes.split(['+', '|', '/']).filter_map(|p| match p {
            "walk" | "w" => Some(Underlay {
                kind: UnderlayKind::Edge,
                inset_mm: inset,
                length_mm: Some(number(set, "ulen").unwrap_or(2.0)),
                ..Default::default()
            }),
            "rows" | "r" => Some(Underlay {
                kind: UnderlayKind::Rows,
                inset_mm: inset,
                angle_deg: Some(angle - number(set, "ua").unwrap_or(90.0)),
                spacing_mm: Some(Size::Fixed(number(set, "us").unwrap_or(f.under))),
                length_mm: Some(number(set, "ulen").unwrap_or(3.0)),
                ..Default::default()
            }),
            _ => None,
        });
        let underlay = Some(Underlays::List(under.collect()));
        let o = Object { kind: ObjectKind::Fill, areas: areas(paths), stitch: Some(s), underlay, ..Default::default() };
        ends(o, &paths[0], set)
    }

    /// Settings of a satin that is about this wide.
    fn satin(&self, set: &Set, width: f64) -> Object {
        let f = self.fabric;
        // A zigzag there has three times the distance it says.
        let open = if set.get("style").is_some_and(|s| s.starts_with('z')) { 3.0 } else { 1.0 };
        // It never makes a satin wider by more than a share of its width.
        let pull = number(set, "pc").unwrap_or(f.satin_pull);
        let most = pull > MOST_PULL * width;
        let s = Stitch {
            spacing_mm: Some(match number(set, "s") {
                Some(v) => Size::Fixed(round(v * open)),
                None => Size::Auto { auto: true, value: Some(round(f.satin_spacing(width) * open)), scale: None },
            }),
            pull_mm: Some([if most { 0.0 } else { pull }; 2]),
            pull_percent: most.then_some([MOST_PULL * 100.0; 2]),
            split_mm: Some(number(set, "split").unwrap_or(7.0)).filter(|v| *v > 0.0).map(|v| Size::Fixed(v.max(3.0))),
            short_stitch_inset: set.get("ss").filter(|v| *v == "0").map(|_| 0.0),
            pattern: set.get("style").is_some_and(|s| s.starts_with('s') && s != "satin").then(|| "parallel".into()),
            ..Default::default()
        };
        let passes = if set.get("u").is_some_and(|u| u == "0") { "none" } else { set.get("ul").map_or(f.satin_underlay(width), String::as_str) };
        let inset = Some(number(set, "ui").unwrap_or(0.4));
        let length_mm = Some(number(set, "ulen").unwrap_or(2.5));
        let under = passes.split(['+', '|', '/']).filter_map(|p| match p {
            "center" | "c" => Some(Underlay { kind: UnderlayKind::Center, length_mm, repeats: Some(1), ..Default::default() }),
            "contour" | "edge" | "e" => Some(Underlay { kind: UnderlayKind::Edge, inset_mm: inset, length_mm, ..Default::default() }),
            "zigzag" | "z" => Some(Underlay {
                kind: UnderlayKind::Zigzag,
                inset_mm: inset,
                // From one side to the other. Sewn once.
                spacing_mm: Some(Size::Fixed(number(set, "us").unwrap_or(3.0) * 2.0)),
                repeats: Some(1),
                ..Default::default()
            }),
            _ => None,
        });
        Object { kind: ObjectKind::Satin, stitch: Some(s), underlay: Some(Underlays::List(under.collect())), ..Default::default() }
    }

    /// Filled shapes sewn as satin. ZigZag finds the sides itself, and lines drawn across them set the direction.
    fn outlines(&mut self, node: Node, paths: &[Path], set: &Set, m: Matrix) -> Vec<Object> {
        let said = node.attribute(GUIDES).unwrap_or_default();
        let lines = guides(said, paths, m);
        // They name pieces of the edge, so they only fit as long as the shape is the same.
        let kept = (lines.1 && paths.len() == 1 && lines.2).then_some(said);
        if lines.1 {
            self.once("divisions-left-out", Severity::Changed, "lines that divide a satin into parts are for ZigZag only".into());
        }
        let mut out = vec![];
        for area in areas(paths) {
            let edge = parse(&area.outline, Matrix::scale(1.0, 1.0)).unwrap_or_default();
            let holes: Vec<Path> = area.holes.iter().flat_map(|h| parse(h, Matrix::scale(1.0, 1.0)).unwrap_or_default()).collect();
            let mut o = self.satin(set, width(&edge, &holes));
            let (low, size) = frame(&edge);
            let here = |r: &&[Point; 2]| (0..2).all(|i| ((r[0][i] + r[1][i]) / 2.0 - low[i] - size[i] / 2.0).abs() <= size[i] / 2.0);
            o.rungs = lines.0.iter().filter(here).copied().collect();
            o.outline = Some(area);
            if let Some(k) = kept {
                o.ext.entry("zigzag".into()).or_default().insert(GUIDES.into(), k.into());
            }
            out.push(ends(o, &edge[0], set));
        }
        out
    }

    fn line(&mut self, kind: &str, paths: &[Path], set: &Set, width: f64) -> Vec<Object> {
        match kind {
            "skip" => vec![Object::default()],
            "satin" => self.column(paths, set).map_or_else(
                || {
                    let one = |p: &Path| ends(Object { center: Some(p.text()), width_mm: Some(round(width)), ..self.satin(set, width) }, p, set);
                    paths.iter().map(one).collect()
                },
                |o| vec![o],
            ),
            "manual" => paths.iter().map(|p| self.manual(p)).collect(),
            _ => {
                if kind != "run" {
                    self.special(kind, "a plain line");
                }
                paths.iter().map(|p| self.run(p, set)).collect()
            }
        }
    }

    /// Two sides and the lines across them in one path, as Ink/Stitch has them too.
    fn column(&self, paths: &[Path], set: &Set) -> Option<Object> {
        let points: Vec<Vec<Point>> = paths.iter().map(Path::points).collect();
        if points.len() < 2 {
            return None;
        }
        let said = set.get("rails").and_then(|r| r.split_once('+')).and_then(|(a, b)| Some((a.parse::<usize>().ok()? - 1, b.parse::<usize>().ok()? - 1)));
        let said = said.filter(|(a, b)| a != b && *a.max(b) < points.len());
        let (a, b) = said.unwrap_or_else(|| rails(&points));
        let (la, lb) = (length(&points[a]), length(&points[b]));
        let apart = |t: f64| length(&[at(la * t, &points[a]), at(lb * t, &points[b])]);
        // Two lines far from each other, or of very different length, are just two lines.
        if said.is_none() && (la.min(lb) < la.max(lb) * 0.4 || apart(0.5) > 15.0) {
            return None;
        }
        let drawn: Vec<&[Point]> = points.iter().enumerate().filter(|(i, p)| *i != a && *i != b && length(p) > 0.01).map(|(_, p)| p.as_slice()).collect();
        let (turned, mut rungs) = pair(&points[a], &points[b], paths[a].closed && paths[b].closed, &drawn);
        rungs = rungs.into_iter().map(|r| r.map(round2)).collect();
        let second = if turned { paths[b].reversed() } else { paths[b].clone() };
        let other = second.points();
        let wide = (0..=20).map(|i| i as f64 / 20.0).map(|t| length(&[at(la * t, &points[a]), at(lb * t, &other)])).sum::<f64>() / 21.0;
        let rails = [paths[a].text(), second.text()];
        let mut o = self.satin(set, wide);
        let more = crate::write::longer_way(&rails, &rungs).unwrap_or(1.0);
        if let Some(Size::Fixed(v) | Size::Auto { value: Some(v), .. }) = o.stitch.as_mut().and_then(|s| s.spacing_mm.as_mut()) {
            *v = (*v / more * 1e4).round() / 1e4;
        }
        (o.rungs, o.rails) = (rungs, Some(rails));
        Some(ends(o, &paths[0], set))
    }

    fn run(&self, path: &Path, set: &Set) -> Object {
        let s = Stitch {
            length_mm: Some(Size::Fixed(number(set, "l").unwrap_or(self.fabric.run))),
            repeats: number(set, "r").map(|r| r.clamp(1.0, 9.0) as u32).filter(|r| *r > 1),
            ..Default::default()
        };
        ends(Object { kind: ObjectKind::Run, path: Some(path.text()), stitch: Some(s), ..Default::default() }, path, set)
    }

    fn manual(&self, path: &Path) -> Object {
        let straight = path.segs.iter().all(|s| matches!(s, Seg::Line(_)));
        let points = if straight { path.nodes() } else { path.points().into_iter().map(round2).collect() };
        Object { kind: ObjectKind::Manual, points, ..Default::default() }
    }

    /// Where the fabric goes, what holds it down, and the edge over it: ordinary objects, with a stop before each.
    fn applique(&mut self, paths: &[Path], set: &Set) -> Vec<Object> {
        let word = |k: &str, default: &'static str| set.get(k).map_or(default, String::as_str).to_string();
        let (tack, cover, step) = (word("tack", "zigzag"), word("cover", "satin"), word("step", ""));
        let wanted = |s: &str| step.is_empty() || step == s;
        let line = |repeats: u32| {
            let s = Stitch { length_mm: Some(Size::Fixed(2.5)), repeats: Some(repeats).filter(|r| *r > 1), ..Default::default() };
            move |p: &Path| Object { kind: ObjectKind::Run, path: Some(p.text()), stitch: Some(s.clone()), ..Default::default() }
        };
        let band = |p: &Path, width: f64| Object { kind: ObjectKind::Satin, center: Some(p.text()), width_mm: Some(width), ..Default::default() };
        let mut steps: Vec<Vec<Object>> = vec![];
        if wanted("placement") {
            steps.push(paths.iter().map(line(if set.get("place2").is_some_and(|v| v == "1") { 2 } else { 1 })).collect());
        }
        if cover == "satin" && !matches!(tack.as_str(), "off" | "none" | "0") && wanted("tackdown") {
            if tack == "run" || tack == "running" {
                steps.push(paths.iter().map(line(1)).collect());
            } else {
                let s = Stitch { spacing_mm: Some(Size::Fixed(2.5)), ..Default::default() };
                let one = |p: &Path| Object { stitch: Some(s.clone()), underlay: Some(Underlays::List(vec![])), ..band(p, 1.2) };
                steps.push(paths.iter().map(one).collect());
                if !tack.starts_with('z') {
                    self.special("a tack-down of single prongs", "a zigzag");
                }
            }
        }
        if wanted("cover") {
            let width = number(set, "w").unwrap_or(3.0);
            let center = Underlay { kind: UnderlayKind::Center, length_mm: Some(2.5), repeats: Some(1), ..Default::default() };
            let under = if set.get("u").is_some_and(|u| u == "0") { vec![] } else { vec![center] };
            let one = |p: &Path| Object { underlay: Some(Underlays::List(under.clone())), stitch: self.satin(set, width).stitch, ..band(p, width) };
            steps.push(paths.iter().map(one).collect());
            if cover != "satin" {
                self.special("an edge of single prongs around applique", "a satin");
            }
        }
        if set.get("material").is_some_and(|v| v == "1") {
            self.once("cutting-line", Severity::Lost, "the outline that is sewn on the applique fabric to cut it out".into());
        }
        let n = steps.len();
        for s in steps.iter_mut().take(n.saturating_sub(1)) {
            if let Some(o) = s.last_mut() {
                o.after = Some(After::Stop);
            }
        }
        steps.concat()
    }
}

/// Does the second side run the other way, and where do the lines across begin and end? As ZigZag has it: of all the places where
/// they cross the sides, those that go forward along both together, and the shortest of them where a column bends back beside itself.
fn pair(a: &[Point], b: &[Point], closed: bool, drawn: &[&[Point]]) -> (bool, Vec<[Point; 2]>) {
    let back: Vec<Point> = b.iter().rev().copied().collect();
    let near = |p: Point, q: Point| length(&[p, q]);
    let (a0, a1, b0, b1) = (a[0], a[a.len() - 1], b[0], b[b.len() - 1]);
    let around = |l: &[Point]| l.iter().zip(l.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - p[1] * q[0]).sum::<f64>() > 0.0;
    if closed || a.len() > 3 && b.len() > 3 && near(a0, a1) < RING && near(b0, b1) < RING {
        // A ring has no ends to go by. One that is closed is turned where the sides are paired.
        let turned = !closed && around(a) != around(b);
        let b = if turned { &back } else { b };
        return (turned, drawn.iter().map(|r| on_rails(r, a, b)).collect());
    }
    let turned = near(a0, b1) + near(a1, b0) < near(a0, b0) + near(a1, b1);
    let (first, second) = if turned { (back.as_slice(), b) } else { (b, back.as_slice()) };
    let steps = in_step(a, first, drawn);
    if steps.iter().filter(|s| s.is_some()).count() < drawn.len() {
        let other = in_step(a, second, drawn);
        if other.iter().flatten().count() > steps.iter().flatten().count() {
            return (!turned, other.into_iter().flatten().collect());
        }
    }
    (turned, steps.into_iter().flatten().collect())
}

/// For every line across: where it lies on the two sides, if it goes forward along both with the others.
fn in_step(a: &[Point], b: &[Point], drawn: &[&[Point]]) -> Vec<Option<[Point; 2]>> {
    struct Mark {
        line: usize,
        on: [Point; 2],
        far: [f64; 2],
        best: (usize, f64, Option<usize>),
    }
    let mut marks: Vec<Mark> = vec![];
    for (line, d) in drawn.iter().enumerate() {
        let d = longer(d, 0.02);
        let (on_a, on_b) = (crossings(&d, a), crossings(&d, b));
        for (p, x) in &on_a {
            marks.extend(on_b.iter().map(|(q, y)| Mark { line, on: [*p, *q], far: [*x, *y], best: (1, length(&[*p, *q]), None) }));
        }
    }
    marks.sort_by(|m, n| m.far[0].total_cmp(&n.far[0]).then(n.far[1].total_cmp(&m.far[1])));
    let better = |m: (usize, f64), n: (usize, f64)| m.0 > n.0 || m.0 == n.0 && m.1 < n.1 - 1e-9;
    for i in 0..marks.len() {
        let wide = marks[i].best.1;
        for j in 0..i {
            let (m, n) = (&marks[i], &marks[j]);
            let more = (n.best.0 + 1, n.best.1 + wide);
            if n.far[0] < m.far[0] && n.far[1] < m.far[1] && n.line != m.line && better(more, (m.best.0, m.best.1)) {
                marks[i].best = (more.0, more.1, Some(j));
            }
        }
    }
    let mut out = vec![None; drawn.len()];
    let mut last = (0..marks.len()).reduce(|i, j| if better((marks[j].best.0, marks[j].best.1), (marks[i].best.0, marks[i].best.1)) { j } else { i });
    while let Some(i) = last {
        out[marks[i].line] = Some(marks[i].on);
        last = marks[i].best.2;
    }
    out
}

/// Where a line crosses a side, and how far along the side that is.
fn crossings(line: &[Point], side: &[Point]) -> Vec<(Point, f64)> {
    let (mut out, mut far) = (vec![], 0.0);
    for s in side.windows(2) {
        let e = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
        for l in line.windows(2) {
            let (d, f) = ([l[1][0] - l[0][0], l[1][1] - l[0][1]], [s[0][0] - l[0][0], s[0][1] - l[0][1]]);
            let den = d[0] * e[1] - d[1] * e[0];
            let (t, u) = ((f[0] * e[1] - f[1] * e[0]) / den, (f[0] * d[1] - f[1] * d[0]) / den);
            if den != 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                out.push(([s[0][0] + u * e[0], s[0][1] + u * e[1]], far + u * e[0].hypot(e[1])));
            }
        }
        far += e[0].hypot(e[1]);
    }
    out
}

/// A setting that has its place in the format, or that became something else on the way. The rest stays under `ext.zigzag`.
fn known(o: &Object, key: &str, value: &str) -> bool {
    if key == "pc" && o.stitch.as_ref().is_some_and(|s| s.pull_percent.is_some()) {
        return false;
    }
    let everywhere = "o t trim stop trimbefore hide inherit";
    let list = match (key, o.kind) {
        ("kind", _) => return matches!(value, "fill" | "satin" | "run" | "manual" | "contour" | "applique"),
        ("style", ObjectKind::Satin) => return !value.starts_with('z'),
        ("st", _) => return o.entry.is_some(),
        ("en", _) => return o.exit.is_some(),
        ("ss", ObjectKind::Satin) => return value == "0",
        ("fade", ObjectKind::Fill) => return o.stitch.as_ref().is_some_and(|s| s.spacing_end_mm.is_some()),
        ("follow", ObjectKind::Fill) => return matches!(value, "shape" | "circle"),
        (_, ObjectKind::Satin) => "s u ul pc us ui ulen split rails w tack cover step material place2",
        (_, ObjectKind::Fill) => "a s l u fu pc us ui ulen ua stagger",
        (_, ObjectKind::Run) => "l r w tack cover step material place2 s u pc split",
        _ => "w",
    };
    everywhere.split(' ').chain(list.split(' ')).any(|k| k == key)
}

pub fn number(set: &Set, key: &str) -> Option<f64> {
    set.get(key)?.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Start and end are kept as a share of the way around the shape.
fn ends(mut o: Object, path: &Path, set: &Set) -> Object {
    let line = path.points();
    let place = |k: &str| number(set, k).map(|v| round2(at((if v == 1.0 { v } else { v.rem_euclid(1.0) }) * length(&line), &line)));
    (o.entry, o.exit) = (place("st"), place("en"));
    o
}

/// About how wide a shape is: that of the rectangle with the same area and the same edge.
pub fn width(edge: &[Path], holes: &[Path]) -> f64 {
    let size = |p: &Path| p.points().windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs() / 2.0;
    let sum = |f: &dyn Fn(&Path) -> f64| (edge.iter().map(f).sum::<f64>(), holes.iter().map(f).sum::<f64>());
    let ((a, h), (around, inner)) = (sum(&size), sum(&|p| length(&p.points())));
    let (area, half) = (a - h, (around + inner) / 2.0);
    if holes.is_empty() {
        (half - (half * half - 4.0 * area).max(0.0).sqrt()) / 2.0
    } else {
        area / half
    }
}

/// Lines across a satin: `[id, segment, place, segment, place]` on the edge, or free ones as `[id, [x, y], [x, y]]`.
/// The second value: is the shape divided too? The third: is everything on the edge?
fn guides(json: &str, paths: &[Path], m: Matrix) -> (Vec<[Point; 2]>, bool, bool) {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return Default::default() };
    if v["invalid"] == true {
        return Default::default();
    }
    let edge: Vec<Path> = paths.iter().flat_map(Path::pieces).collect();
    let on_edge = |i: &Value, t: &Value| {
        let line = edge.get(i.as_u64()? as usize)?;
        Some(line.at(t.as_f64()?))
    };
    let free = |p: &Value| Some(m.apply(p[0].as_f64()?, p[1].as_f64()?));
    let one = |row: &Value| {
        let r = row.as_array()?;
        let ends = match r.len() {
            3 => [free(&r[1])?, free(&r[2])?],
            7 if !(r[5].is_null() && r[6].is_null()) => return None,
            _ => [on_edge(&r[1], &r[2])?, on_edge(&r[3], &r[4])?],
        };
        Some(ends.map(round2))
    };
    let lines = v["angles"].as_array().map(|a| a.iter().filter_map(one).collect()).unwrap_or_default();
    (lines, v["slices"].as_array().is_some_and(|s| !s.is_empty()), v["version"] == 1)
}

/// The first color of a blend.
fn first_color(node: Node, url: &str) -> Option<String> {
    let mut id = url.strip_prefix("url(")?.split(')').next()?.trim_matches(['"', '\'', ' ']).strip_prefix('#')?;
    for _ in 0..9 {
        let blend = node.document().descendants().find(|n| n.attribute("id") == Some(id))?;
        if let Some(stop) = blend.children().find(|c| c.tag_name().name() == "stop") {
            let mut css = Style::default().inherit(stop);
            if let (Some(v), None) = (stop.attribute("stop-color"), css.get("stop-color")) {
                css.set.insert("stop-color".into(), v.into());
            }
            return css.color("stop-color", "black");
        }
        id = blend.attributes().find(|a| a.name() == "href")?.value().strip_prefix('#')?;
    }
    None
}
