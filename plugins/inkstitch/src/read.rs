use plugin_common::geometry::{areas, at, frame, length, on_rails, parse, rails, round, round2, Matrix, Path};
use plugin_common::pairs::needed;
use plugin_common::svg::{open, page, path_data, transform, Style, INKSCAPE, XLINK};
use embroidery_intent::*;
use roxmltree::Node;
use serde_json::Map;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

pub const INK: &str = "http://inkstitch.org/namespace";

/// Settings the intent format has a place for. All others stay under `ext.inkstitch`.
fn known(kind: ObjectKind, key: &str) -> bool {
    let list = match kind {
        ObjectKind::Satin => {
            "satin_column zigzag_spacing_mm pull_compensation_mm pull_compensation_percent push_compensation_mm \
             max_stitch_length_mm short_stitch_inset contour_underlay contour_underlay_inset_mm \
             contour_underlay_stitch_length_mm center_walk_underlay center_walk_underlay_stitch_length_mm \
             center_walk_underlay_repeats zigzag_underlay zigzag_underlay_spacing_mm zigzag_underlay_inset_mm"
        }
        ObjectKind::Fill => {
            "angle row_spacing_mm max_stitch_length_mm staggers pull_compensation_mm pull_compensation_percent \
             fill_underlay fill_underlay_angle fill_underlay_row_spacing_mm fill_underlay_max_stitch_length_mm \
             fill_underlay_inset_mm auto_fill"
        }
        // The first two mean nothing there; several passes and longest stitch stay its own.
        ObjectKind::Manual => "stroke_method running_stitch_length_mm",
        _ => "running_stitch_length_mm bean_stitch_repeats repeats satin_column",
    };
    list.split_whitespace().chain(["trim_after", "stop_after", "lock_start", "lock_end"]).any(|k| k == key)
}

/// Settings of a running stitch that can hold several numbers, used in turn along the line.
/// A satin that goes straight across, a step along the side, and straight back.
pub const PARALLEL: &str = "parallel";
/// The second side counts as the first: which one gets which compensation. Read as sides in that order.
const SWAP: &str = "swap_satin_rails";
/// Which sides run the other way than they are drawn. Read as sides that run that way.
pub const REVERSE: &str = "reverse_rails";
/// Each stitch gets wider and narrower by chance, up to this much on each side.
pub const RANDOM: [&str; 2] = ["random_width_increase_percent", "random_width_decrease_percent"];
pub const PATTERNS: [&str; 3] = ["running_stitch_length_mm", "bean_stitch_repeats", "repeats"];

pub struct Reader<'a> {
    pub doc: Document,
    pub objects: Vec<Object>,
    pub ids: HashSet<String>,
    /// From the drawing's units to millimetres, before any transform in the file.
    pub page: Matrix,
    /// Files from before version 3 start and end satins at the ends of the shape, not at the point nearest to the neighbor.
    old: bool,
    /// The drawing is a font that says in which order the parts of a word can be sewn.
    pub layers: bool,
    /// What was said once and needn't be said for every object.
    told: HashSet<String>,
    /// The fill that is read has a line its rows follow.
    guided: bool,
    /// A line with a width below this, in mm, is sewn as a running stitch even if it says satin.
    thinnest: f64,
    /// Object id -> the Ink/Stitch commands connected to it: (command, place).
    commands: HashMap<&'a str, Vec<(String, Point)>>,
}

pub const THINNEST: &str = "min_satin_stroke_width_mm";
pub const ORIGIN: &str = "inkstitch_origin";

/// The line that the rows of this fill follow: Ink/Stitch takes the first one in the same group.
fn guide_of<'a>(fill: Node<'a, 'a>) -> Option<Node<'a, 'a>> {
    let group = fill.parent_element().filter(|g| fill.attribute((INK, "fill_method")) == Some("guided_fill") && g.tag_name().name() == "g")?;
    group.children().find(|c| c.attribute("style").is_some_and(|s| s.contains("inkstitch-guide-line")) && path_data(*c).is_some())
}

/// The symbol a `use` shows.
fn link<'a>(n: Node<'a, 'a>) -> &'a str {
    n.attribute((XLINK, "href")).or(n.attribute("href")).unwrap_or_default().trim_start_matches('#')
}

pub fn read(svg: &str) -> Result<Document, String> {
    let xml = open(svg)?;
    let root = xml.root_element();
    let mut doc = Document::design("inkstitch-svg");
    doc.source.app = Some("Ink/Stitch".into());
    let mut r = Reader::new(doc, page(root), root);
    let (style, unread) = Style::new(root);
    if unread {
        r.warn("style-sheet", Severity::Changed, None, "part of the style sheet is not read; some colors may be wrong");
    }
    let page = r.page;
    r.walk(root, page, &style)?;
    let hoop = r.origin(root);
    r.doc.objects = Some(r.objects);
    if let Some(hoop) = hoop {
        plugin_common::place::put(&mut r.doc, hoop)?;
    }
    Ok(r.doc)
}

impl<'a> Reader<'a> {
    pub fn new(doc: Document, page: Matrix, root: Node<'a, 'a>) -> Self {
        let version = root.descendants().find(|n| n.tag_name().name() == "inkstitch_svg_version").and_then(|n| n.text()?.trim().parse::<u32>().ok());
        let old = version.is_some_and(|v| v < 3);
        let thinnest = root.descendants().find(|n| n.tag_name().name() == THINNEST).and_then(|n| n.text()?.trim().parse().ok()).unwrap_or(1.0);
        let mut r = Reader { thinnest, doc, objects: vec![], ids: HashSet::new(), page, old, layers: false, told: HashSet::new(), guided: false, commands: HashMap::new() };
        r.find_commands(root);
        r
    }

    /// What is inside a layer, also if the layer itself is hidden. `outer`: everything around the layer.
    pub fn layer(&mut self, layer: Node<'a, 'a>, outer: Matrix) -> Result<Vec<Object>, String> {
        let m = outer.then(transform(layer));
        let mut style = Style::new(layer.document().root_element()).0.inherit(layer);
        style.set.remove("display");
        layer.children().filter(Node::is_element).try_for_each(|c| self.walk(c, m, &style))?;
        Ok(std::mem::take(&mut self.objects))
    }

    pub fn warn(&mut self, code: &str, severity: Severity, object: Option<&str>, message: impl Into<String>) {
        self.doc.warnings.push(Warning::new(code, severity, object, message));
    }

    /// The symbol that says where the middle of the hoop is. Without it Ink/Stitch puts the design in the middle, and it takes only one.
    fn origin(&mut self, root: Node<'a, 'a>) -> Option<Point> {
        let mut all = root.descendants().filter(|n| n.tag_name().name() == "use" && link(*n) == ORIGIN);
        let first = all.next()?;
        if all.next().is_some() {
            self.warn("place-unclear", Severity::Changed, None, "there is more than one origin, so the design goes to the middle of the hoop");
            return None;
        }
        Some(self.spot(first))
    }

    /// Where a symbol is.
    fn spot(&self, symbol: Node<'a, 'a>) -> Point {
        let num = |k| symbol.attribute(k).and_then(|v: &str| v.parse().ok()).unwrap_or(0.0);
        let outer: Vec<Node> = symbol.ancestors().filter(|n| n.is_element()).collect();
        let m = outer.iter().rev().fold(self.page, |m, n| m.then(transform(*n)));
        round2(m.apply(num("x"), num("y")))
    }

    fn find_commands(&mut self, root: Node<'a, 'a>) {
        let uses: HashMap<&str, Node> =
            root.descendants().filter(|n| n.has_tag_name("use") || n.tag_name().name() == "use").filter_map(|n| Some((n.attribute("id")?, n))).collect();
        for line in root.descendants() {
            let end = |k| line.attribute((INKSCAPE, k)).map(|v: &str| v.trim_start_matches('#'));
            let (Some(a), Some(b)) = (end("connection-start"), end("connection-end")) else { continue };
            let (symbol, target) = if uses.contains_key(a) { (a, b) } else { (b, a) };
            let Some(u) = uses.get(symbol) else { continue };
            let spot = self.spot(*u);
            self.commands.entry(target).or_default().push((link(*u).to_string(), spot));
        }
    }

    fn walk(&mut self, node: Node<'a, 'a>, m: Matrix, style: &Style) -> Result<(), String> {
        if matches!(node.tag_name().name(), "defs" | "metadata" | "symbol" | "clipPath" | "mask" | "pattern" | "marker") {
            return Ok(());
        }
        let style = style.inherit(node);
        if style.hidden() {
            return Ok(());
        }
        let outer = m;
        let m = m.then(transform(node));
        // Lines that steer other objects and are never sewn themselves.
        if let Some(helper) = style.get("marker-start").filter(|v| v.contains("inkstitch-")) {
            let what = if helper.contains("guide-line") {
                if node.parent_element().is_some_and(|g| g.children().any(|c| guide_of(c) == Some(node))) {
                    return Ok(()); // it comes with its fill
                }
                "guide lines, which bend a ripple or belong to no fill,"
            } else if helper.contains("pattern") {
                "pattern lines, which add needle points to other objects,"
            } else {
                "anchor lines"
            };
            self.once("helper-left-out", Severity::Lost, format!("{what} are not kept yet"));
            return Ok(());
        }
        if let (Some(d), None) = (path_data(node), node.attribute((INKSCAPE, "connection-start"))) {
            let guide = guide_of(node).and_then(|g| parse(&path_data(g)?, outer.then(transform(g))).ok()?.into_iter().next());
            self.guided = guide.is_some();
            let before = self.objects.len();
            self.object(node, parse(&d, m)?, m, &style);
            for o in self.objects[before..].iter_mut().filter(|o| o.kind == ObjectKind::Fill && guide.is_some()) {
                o.guide = guide.as_ref().map(Path::text);
                o.ext.get_mut("inkstitch").and_then(|e| e.remove("fill_method"));
                o.ext.retain(|_, e| !e.is_empty());
            }
        } else if node.tag_name().name() == "text" {
            self.warn("text-left-out", Severity::Lost, node.attribute("id"), "plain SVG text is not embroidery");
        } else if node.tag_name().name() == "use" && !self.is_command(node) {
            self.warn("clone-left-out", Severity::Lost, node.attribute("id"), "clones are not read yet");
        }
        node.children().filter(Node::is_element).try_for_each(|c| self.walk(c, m, &style))
    }

    fn is_command(&self, n: Node) -> bool {
        n.attribute((XLINK, "href")).or(n.attribute("href")).is_some_and(|h| h.starts_with("#inkstitch_"))
    }

    fn thread(&mut self, hex: String) -> String {
        if let Some(t) = self.doc.palette.iter().find(|t| t.hex == hex) {
            return t.id.clone();
        }
        let id = format!("t{}", self.doc.palette.len() + 1);
        self.doc.palette.push(Thread { id: id.clone(), hex, ..Default::default() });
        id
    }

    fn once(&mut self, code: &str, severity: Severity, text: String) {
        if self.told.insert(text.clone()) {
            self.warn(code, severity, None, text);
        }
    }

    /// Stitch types this format has no name for yet stay as settings, so only Ink/Stitch gets them back.
    fn special(&mut self, set: &Settings, kind: ObjectKind, lines: usize) {
        let (key, plain) = match kind {
            ObjectKind::Satin if set.is("stroke_method", "zigzag_stitch") => return,
            ObjectKind::Manual => {
                if ["bean_stitch_repeats", "max_stitch_length_mm"].iter().any(|k| set.num(k, 0.0) > 0.0) {
                    self.once("special-stitch", Severity::Changed, "stitches placed by hand are sewn several times or split; that is kept for Ink/Stitch only".into());
                }
                return;
            }
            ObjectKind::Satin => ("satin_method", "satin"),
            ObjectKind::Fill => ("fill_method", "fill"),
            _ => ("stroke_method", "running stitch"),
        };
        let method = set.text(key).unwrap_or_default();
        const OTHERS: &str = "cross_stitch guided_fill linear_gradient_fill meander_fill tartan_fill \
                              ripple_stitch e_stitch zigzag";
        if OTHERS.split_whitespace().any(|o| o == method) && !(self.guided && method == "guided_fill") {
            self.once("special-stitch", Severity::Changed, format!("{method} is kept for Ink/Stitch only; other programs get a plain {plain}"));
        }
        if method == "ripple_stitch" && lines > 1 {
            self.once("ripple-taken-apart", Severity::Lost, "ripples between two or more lines became separate lines".into());
        }
        if kind == ObjectKind::Satin && RANDOM.iter().any(|k| set.pair(k).is_some_and(|v| v != [0.0; 2])) {
            self.once("random-width", Severity::Changed, "an edge that is ragged by chance is kept for Ink/Stitch only; other programs get an even one, as wide as it is on average".into());
        }
        for key in PATTERNS {
            if set.0.get(key).is_some_and(|v| v.split_whitespace().count() > 1) {
                self.once("pattern-simplified", Severity::Changed, format!("{key} changes along the line; that is kept for Ink/Stitch only"));
            }
        }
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

    fn object(&mut self, node: Node<'a, 'a>, paths: Vec<Path>, m: Matrix, style: &Style) {
        if paths.is_empty() {
            return;
        }
        let id = node.attribute("id").map_or_else(|| format!("o{}", self.objects.len() + 1), str::to_string);
        let set = Settings(node.attributes().filter(|a| a.namespace() == Some(INK)).map(|a| (a.name(), a.value())).collect());
        let blend = style.get("fill").and_then(|f| gradient(node, f, m, &paths));
        let first = blend.as_ref().and_then(|b| b["stops"].as_array()?.iter().find_map(|s| s[1].as_str().filter(|c| *c != "none")));
        let (fill, stroke) = (first.map(str::to_string).or(style.color("fill", "black")), style.color("stroke", "none"));
        let mut made = vec![];
        // A shape with a fill and a stroke is sewn as both, a satin too.
        if let (Some(color), true) = (fill, set.yes("auto_fill", true)) {
            // With a blend of colors the rows run across it and the underlay along it, whatever the angle says.
            let along = blend.as_ref().filter(|_| set.is("fill_method", "linear_gradient_fill")).and_then(|b| direction(b, frame(&paths).1));
            let fill = set.fill(&paths, along);
            // A line has no inside.
            if !fill.areas.is_empty() {
                made.push((color, fill));
            }
        }
        if let Some(color) = stroke {
            let at = if set.yes("stroke_first", false) { 0 } else { made.len() };
            let line = |p: &Path| match set.text("stroke_method").as_deref() {
                Some("zigzag_stitch") => set.zigzag(p, m, style),
                Some("manual_stitch") => Object { kind: ObjectKind::Manual, points: p.nodes(), ..Default::default() },
                _ => set.run(p),
            };
            let thin = paths.len() == 1 && style.width() * m.size() <= self.thinnest;
            let lines = if set.yes("satin_column", false) && !thin { vec![set.satin(&paths, m, style)] } else { paths.iter().map(line).collect() };
            made.splice(at..at, lines.into_iter().map(|o| (color.clone(), o)));
        }
        if made.is_empty() {
            self.warn("no-thread", Severity::Info, Some(&id), "no fill or stroke color, so it isn't sewn");
        }
        let commands = self.commands.remove(id.as_str()).unwrap_or_default();
        let last = made.len().saturating_sub(1);
        if let Some((_, o)) = made.first() {
            self.special(&set, o.kind, paths.len());
        }
        for (i, (color, mut o)) in made.into_iter().enumerate() {
            o.id = self.unique(&id);
            o.thread = Some(self.thread(color));
            let s = o.stitch.get_or_insert_default();
            s.lock_start = set.text("lock_start");
            s.lock_end = set.text("lock_end");
            let mut rest: Map<String, serde_json::Value> =
                set.0.iter().filter(|(k, v)| !known(o.kind, k) || (PATTERNS.contains(k) && v.split_whitespace().count() > 1)).map(|(k, v)| (k.to_string(), (*v).into())).collect();
            let s = o.stitch.get_or_insert_default();
            if s.rows.is_some() {
                rest.remove("fill_method");
            }
            if s.pattern.is_some() {
                rest.remove("satin_method");
            }
            if o.rails.is_some() {
                rest.remove(SWAP);
                rest.remove(REVERSE);
            }
            if s.spacing_end_mm.is_some() {
                rest.remove("end_row_spacing_mm");
            }
            // A font says whether the numbers for the color order are meant to be used.
            if let Some(n) = set.text("color_sort_index").and_then(|v| v.parse().ok()).filter(|_| self.layers) {
                o.layer = Some(n);
                rest.remove("color_sort_index");
            }
            if let (Some(b), ObjectKind::Fill) = (&blend, o.kind) {
                rest.insert("gradient".into(), b.clone());
                self.once("blend-left-out", Severity::Changed, "a blend of colors is kept for Ink/Stitch only; other programs get its first color".into());
            }
            if self.old && o.kind == ObjectKind::Satin {
                for k in ["start_at_nearest_point", "end_at_nearest_point"] {
                    rest.entry(k).or_insert("False".into());
                }
            }
            if !rest.is_empty() {
                o.ext.insert("inkstitch".into(), rest);
            }
            for (command, place) in &commands {
                match command.as_str() {
                    "inkstitch_starting_point" => o.entry = Some(*place),
                    "inkstitch_ending_point" => o.exit = Some(*place),
                    _ if i == 0 => self.warn("command-left-out", Severity::Lost, Some(&o.id), format!("command {command}")),
                    _ => {}
                }
            }
            if i == last {
                o.after = [("trim_after", After::Trim), ("stop_after", After::Stop)].into_iter().rfind(|(k, _)| set.yes(k, false)).map(|x| x.1);
            }
            self.objects.push(o);
        }
        for (key, value) in &set.0 {
            let number = key.ends_with("_mm") || matches!(*key, "angle" | "staggers" | "repeats");
            if number && !value.trim().is_empty() && value.split_whitespace().any(|v| v.parse::<f64>().is_err()) {
                self.warn("bad-number", Severity::Changed, Some(&id), format!("{key}=\"{value}\" is not a number, the default was used"));
            }
        }
    }
}

/// A fill with a blend of colors: where it begins and ends, as a share of the shape's width and height (so it can be moved and scaled
/// with the shape), and its colors.
fn gradient(node: Node, fill: &str, m: Matrix, paths: &[Path]) -> Option<serde_json::Value> {
    let name = |v: &str| Some(v.trim().strip_prefix("url(")?.split(')').next()?.trim_matches(['"', '\'', ' ']).strip_prefix('#')?.to_string());
    let find = |id: &str| node.document().descendants().find(|n| n.attribute("id") == Some(id));
    // One gradient can take its colors or its place from another.
    let mut chain = vec![find(&name(fill)?)?];
    while let Some(next) = chain[chain.len() - 1].attribute((XLINK, "href")).or(chain[chain.len() - 1].attribute("href")) {
        match find(next.trim_start_matches('#')) {
            Some(n) if chain.len() < 9 => chain.push(n),
            _ => break,
        }
    }
    let value = |k: &str| chain.iter().find_map(|n| n.attribute(k));
    let stops = chain.iter().map(|n| n.children().filter(|c| c.tag_name().name() == "stop").collect::<Vec<_>>()).find(|s| !s.is_empty())?;
    let stops: Vec<_> = stops
        .into_iter()
        .map(|s| {
            let mut css = Style::default().inherit(s);
            for k in ["stop-color", "stop-opacity"] {
                if let (Some(v), false) = (s.attribute(k), css.set.contains_key(k)) {
                    css.set.insert(k.into(), v.into());
                }
            }
            let clear = css.get("stop-opacity").and_then(|v| v.parse::<f64>().ok()) == Some(0.0);
            let color = if clear { None } else { css.color("stop-color", "black") };
            serde_json::json!([share(s.attribute("offset"), 0.0), color.unwrap_or("none".into())])
        })
        .collect();
    let ends = [("x1", 0.0), ("y1", 0.0), ("x2", 1.0), ("y2", 0.0)].map(|(k, d)| share(value(k), d));
    let turn = value("gradientTransform").and_then(|t| svgtypes::Transform::from_str(t).ok());
    let turn = turn.map_or(Matrix::scale(1.0, 1.0), |t| Matrix([t.a, t.b, t.c, t.d, t.e, t.f]));
    let (low, size) = frame(paths);
    let own = frame(&parse(&path_data(node)?, Matrix::scale(1.0, 1.0)).ok()?); // before the shape is moved or turned
    let place = |x: f64, y: f64| {
        let p = if value("gradientUnits") == Some("userSpaceOnUse") {
            m.then(turn).apply(x, y)
        } else {
            m.then(Matrix([own.1[0], 0.0, 0.0, own.1[1], own.0[0], own.0[1]])).then(turn).apply(x, y)
        };
        [0, 1].map(|i| round((p[i] - low[i]) / size[i]))
    };
    Some(serde_json::json!({ "from": place(ends[0], ends[1]), "to": place(ends[2], ends[3]), "stops": stops }))
}

/// The angle a gradient runs at.
fn direction(blend: &serde_json::Value, size: Point) -> Option<f64> {
    let part = |i: usize| Some((blend["to"][i].as_f64()? - blend["from"][i].as_f64()?) * size[i]);
    Some((-part(1)?).atan2(part(0)?).to_degrees() + 0.0)
}

/// "0.5" or "50%".
fn share(v: Option<&str>, default: f64) -> f64 {
    let Some(v) = v.map(str::trim) else { return default };
    let n = |t: &str| t.parse::<f64>().ok();
    v.strip_suffix('%').map_or_else(|| n(v), |t| n(t).map(|p| p / 100.0)).unwrap_or(default)
}

/// Would Ink/Stitch turn the second side around by itself? It does where that brings the two closer together.
pub fn crossed(a: &[Point], b: &[Point]) -> bool {
    let (l, m) = (length(a), length(b));
    let far = |back: bool| -> f64 {
        let step = |i: u32| {
            let t = f64::from(i) / 10.0;
            let (p, q) = (at(l * t, a), at(m * if back { 1.0 - t } else { t }, b));
            (p[0] - q[0]).hypot(p[1] - q[1])
        };
        (0..10).map(step).sum()
    };
    far(false) > far(true)
}

/// The `inkstitch:` attributes of one element. Defaults are the ones Ink/Stitch documents.
struct Settings<'a>(HashMap<&'a str, &'a str>);

/// One value for both sides, or two.
fn pair(text: &str) -> Option<[f64; 2]> {
    let v: Vec<f64> = text.split_whitespace().map(|v| v.parse().ok().filter(|v: &f64| v.is_finite())).collect::<Option<_>>()?;
    Some([*v.first()?, *v.get(1).or(v.first())?])
}

/// How much wider a satin is on average, in percent, when every stitch is as wide as chance has it.
pub fn by_chance<'a>(setting: impl Fn(&str) -> Option<&'a str>) -> [f64; 2] {
    let [more, less] = RANDOM.map(|k| setting(k).and_then(pair).unwrap_or_default());
    [0, 1].map(|i| (more[i] - less[i]) / 2.0)
}

impl Settings<'_> {
    fn text(&self, k: &str) -> Option<String> {
        self.0.get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
    fn is(&self, k: &str, value: &str) -> bool {
        self.0.get(k).is_some_and(|v| v.trim() == value)
    }
    fn yes(&self, k: &str, default: bool) -> bool {
        self.0.get(k).map_or(default, |v| matches!(v.trim().to_lowercase().as_str(), "true" | "yes" | "1"))
    }
    fn maybe(&self, k: &str) -> Option<f64> {
        self.0.get(k)?.split_whitespace().next()?.parse().ok().filter(|v: &f64| v.is_finite())
    }
    fn num(&self, k: &str, default: f64) -> f64 {
        self.maybe(k).unwrap_or(default)
    }
    fn pair(&self, k: &str) -> Option<[f64; 2]> {
        pair(self.0.get(k)?)
    }
    fn pull(&self, s: &mut Stitch) {
        s.pull_mm = Some(self.pair("pull_compensation_mm").unwrap_or_default());
        s.pull_percent = Some(self.pair("pull_compensation_percent").unwrap_or_default());
    }

    /// A line whose stroke is as wide as the stitches.
    fn along(&self, line: &Path, m: Matrix, style: &Style) -> Object {
        let width_mm = Some(round(style.width() * m.size()).max(0.0001));
        Object { kind: ObjectKind::Satin, center: Some(line.text()), width_mm, ..Default::default() }
    }

    /// A zigzag line is a satin with nothing under it.
    fn zigzag(&self, line: &Path, m: Matrix, style: &Style) -> Object {
        let mut s = Stitch { spacing_mm: Some(Size::Fixed(self.num("zigzag_spacing_mm", 0.4))), ..Default::default() };
        s.pull_mm = self.pair("pull_compensation_mm");
        Object { stitch: Some(s), underlay: Some(Underlays::List(vec![])), ..self.along(line, m, style) }
    }

    fn satin(&self, paths: &[Path], m: Matrix, style: &Style) -> Object {
        let mut o = Object { kind: ObjectKind::Satin, ..Default::default() };
        if let [line] = paths {
            o = self.along(line, m, style);
        } else {
            let points: Vec<Vec<Point>> = paths.iter().map(Path::points).collect();
            let (mut a, mut b) = rails(&points);
            if self.yes(SWAP, false) {
                (a, b) = (b, a);
            }
            // Both run the same way in this format. Which way a side is drawn only counts where the file says so.
            let turn = match self.text(REVERSE).as_deref() {
                Some("none") => [false, false],
                Some("first") => [true, false],
                Some("second") => [false, true],
                Some("both") => [true, true],
                _ => [false, crossed(&points[a], &points[b])],
            };
            let side = |i: usize, turn: bool| if turn { paths[i].reversed() } else { paths[i].clone() };
            let (one, two) = (side(a, turn[0]), side(b, turn[1]));
            o.rails = Some([one.text(), two.text()]);
            let rungs = points.iter().enumerate().filter(|(i, p)| *i != a && *i != b && length(p) > 0.01); // files have stray dots
            o.rungs = rungs.map(|(_, p)| on_rails(p, &points[a], &points[b]).map(round2)).collect();
            if o.rungs.is_empty() {
                // It sews from point to point then, if both rails have the same number.
                o.rungs = needed(&one, &two, one.closed && two.closed);
            }
        }
        let mut s = Stitch {
            spacing_mm: Some(Size::Fixed(self.num("zigzag_spacing_mm", 0.4))),
            push_mm: self.maybe("push_compensation_mm"),
            split_mm: self.maybe("max_stitch_length_mm").map(Size::Fixed),
            short_stitch_inset: Some(round(self.num("short_stitch_inset", 15.0) / 100.0)),
            pattern: self.is("satin_method", "s_stitch").then(|| PARALLEL.into()),
            ..Default::default()
        };
        self.pull(&mut s);
        let more = by_chance(|k| self.0.get(k).copied());
        s.pull_percent = s.pull_percent.map(|p| [0, 1].map(|i| round(p[i] + more[i])));
        o.stitch = Some(s);
        let edge = self.num("contour_underlay_inset_mm", 0.4);
        let mut under = vec![];
        if self.yes("center_walk_underlay", false) {
            under.push(Underlay {
                kind: UnderlayKind::Center,
                length_mm: Some(self.num("center_walk_underlay_stitch_length_mm", 3.0)),
                repeats: Some(self.num("center_walk_underlay_repeats", 2.0).max(1.0) as u32),
                ..Default::default()
            });
        }
        if self.yes("contour_underlay", false) {
            under.push(Underlay {
                kind: UnderlayKind::Edge,
                inset_mm: Some(edge),
                length_mm: Some(self.num("contour_underlay_stitch_length_mm", 3.0)),
                ..Default::default()
            });
        }
        if self.yes("zigzag_underlay", false) {
            under.push(Underlay {
                kind: UnderlayKind::Zigzag,
                inset_mm: Some(self.num("zigzag_underlay_inset_mm", edge / 2.0)),
                spacing_mm: Some(Size::Fixed(self.num("zigzag_underlay_spacing_mm", 3.0))),
                ..Default::default()
            });
        }
        o.underlay = Some(Underlays::List(under));
        o
    }

    fn fill(&self, paths: &[Path], blend: Option<f64>) -> Object {
        let closed: Vec<Path> = paths.iter().map(|p| Path { closed: true, ..p.clone() }).collect();
        let (angle, row) = (blend.map_or(self.num("angle", 0.0), |a| round(a + 90.0)), self.num("row_spacing_mm", 0.25));
        let long = self.num("max_stitch_length_mm", 3.0);
        let mut s = Stitch {
            angle_deg: Some(angle),
            spacing_mm: Some(Size::Fixed(row)),
            length_mm: Some(Size::Fixed(long)),
            rows: match self.text("fill_method").as_deref() {
                Some("contour_fill") => Some(Rows::Rings),
                Some("circular_fill") => Some(Rows::Round),
                Some("auto_fill") | None => Some(Rows::Straight),
                _ => None,
            },
            stagger: Some(self.num("staggers", 4.0).max(1.0) as u32),
            ..Default::default()
        };
        if let Some(Rows::Straight | Rows::Round) = s.rows {
            s.spacing_end_mm = self.maybe("end_row_spacing_mm").filter(|v| *v > 0.0);
        }
        self.pull(&mut s);
        let angles: Vec<f64> =
            self.0.get("fill_underlay_angle").map(|v| v.split_whitespace().filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
        let angles = if angles.is_empty() { vec![blend.unwrap_or(angle + 90.0)] } else { angles };
        let under = angles.into_iter().filter(|_| self.yes("fill_underlay", true)).map(|a| Underlay {
            kind: UnderlayKind::Rows,
            angle_deg: Some(round(a)),
            spacing_mm: Some(Size::Fixed(self.num("fill_underlay_row_spacing_mm", round(row * 3.0)))),
            length_mm: Some(self.num("fill_underlay_max_stitch_length_mm", long)),
            inset_mm: Some(self.num("fill_underlay_inset_mm", 0.0)),
            ..Default::default()
        });
        let underlay = Some(Underlays::List(under.collect()));
        Object { kind: ObjectKind::Fill, areas: areas(&closed), stitch: Some(s), underlay, ..Default::default() }
    }

    fn run(&self, path: &Path) -> Object {
        let s = Stitch {
            length_mm: Some(Size::Fixed(self.num("running_stitch_length_mm", 2.5))),
            bean: self.maybe("bean_stitch_repeats").map(|v| v as u32).filter(|v| *v > 0),
            repeats: self.maybe("repeats").map(|v| v as u32).filter(|v| *v > 1),
            ..Default::default()
        };
        Object { kind: ObjectKind::Run, path: Some(path.text()), stitch: Some(s), ..Default::default() }
    }
}
