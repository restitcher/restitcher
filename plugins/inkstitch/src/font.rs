//! Ink/Stitch fonts: a folder with `font.json` and drawings in which every letter is a layer.
//!
//! Learned from the documentation, from font files, and by comparing words Ink/Stitch sets with our own:
//! advances and kerning are 1/96 inch, whatever unit the drawing uses; `size` is the capital height in mm;
//! positive kerning moves letters closer; x = 0 is the left edge of the page.

use plugin_common::geometry::{parse, round, Matrix};
use crate::read::Reader;
use plugin_common::svg::{escape, open, page as units, transform, INKSCAPE, MM_PER_PX};
use crate::write::{draw, page, Drawing};
use embroidery_intent::*;
use roxmltree::Node;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

const LAYER: &str = "GlyphLayer-";
/// The drawing for each sewing direction.
const DIRECTIONS: [&str; 4] = ["ltr", "rtl", "ttb", "btt"];

/// Reads a file, or its `.xz` version.
fn load(file: &Path) -> Result<String, String> {
    let packed = file.with_file_name(format!("{}.xz", file.file_name().unwrap_or_default().to_string_lossy()));
    let is_packed = file.extension().is_some_and(|e| e == "xz");
    let file = if !is_packed && !file.exists() && packed.exists() { &packed } else { file };
    let fail = |e: String| format!("{}: {e}", file.display());
    let bytes = std::fs::read(file).map_err(|e| fail(e.to_string()))?;
    let bytes = if file.extension().is_some_and(|e| e == "xz") {
        let mut out = vec![];
        lzma_rs::xz_decompress(&mut bytes.as_slice(), &mut out).map_err(|e| fail(format!("{e:?}")))?;
        out
    } else {
        bytes
    };
    String::from_utf8(bytes).map_err(|e| fail(e.to_string()))
}

/// The drawings of one direction: `ltr.svg`, or every SVG in a folder `ltr`.
fn drawings(folder: &Path, direction: &str) -> Vec<PathBuf> {
    let one = folder.join(format!("{direction}.svg"));
    if one.exists() || folder.join(format!("{direction}.svg.xz")).exists() {
        return vec![one];
    }
    let list = std::fs::read_dir(folder.join(direction)).into_iter().flatten().flatten().map(|f| f.path());
    let mut list: Vec<PathBuf> = list.filter(|p| p.to_string_lossy().trim_end_matches(".xz").ends_with(".svg")).collect();
    list.sort();
    list
}

/// "ا.fina" is the letter and the form it takes at the end of a word.
fn split_name(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((c, form)) if !c.is_empty() && matches!(form, "isol" | "init" | "medi" | "fina") => (c, Some(form)),
        _ => (name, None),
    }
}

/// "A V", "AV", "b L.ss02", and with the space itself as a letter "  V", "A  ", " V" or "A ".
fn split_pair(pair: &str) -> Option<(&str, &str)> {
    let at: Vec<usize> = pair.char_indices().map(|c| c.0).collect();
    if at.len() == 2 {
        return Some(pair.split_at(at[1]));
    }
    if let Some(right) = pair.strip_prefix("  ") {
        return (!right.is_empty()).then_some((" ", right));
    }
    pair.split_once(' ').filter(|(a, b)| !a.is_empty() && !b.is_empty())
}

pub fn read(file: &Path) -> Result<Document, String> {
    let info: Map<String, Value> = serde_json::from_str(&load(file)?).map_err(|e| format!("{}: {e}", file.display()))?;
    let folder = file.parent().unwrap_or(Path::new("."));
    let num = |k: &str| info.get(k).and_then(Value::as_f64);
    let text = |k: &str| info.get(k).and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(str::to_string);
    let mm = |v: f64| round(v * MM_PER_PX);

    let mut doc = Document { kind: Kind::Font, objects: None, ..Document::design("inkstitch-font") };
    doc.source.app = Some("Ink/Stitch".into());
    let main = text("default_variant").filter(|v| DIRECTIONS.contains(&v.as_str()) && !drawings(folder, v).is_empty());
    let main = main.or_else(|| DIRECTIONS.iter().find(|d| !drawings(folder, d).is_empty()).map(|d| d.to_string()));
    let main = main.ok_or("the font has no drawings (ltr.svg or rtl.svg)")?;

    let layered = info.get("sortable").and_then(Value::as_bool) == Some(true);
    let mut glyphs: Vec<Glyph> = vec![];
    let mut ids = HashSet::new(); // unique in the whole font, so it can be written as one drawing
    let mut order: Vec<&str> = DIRECTIONS.to_vec();
    order.sort_by_key(|d| *d != main);
    for direction in order {
        for drawing in drawings(folder, direction) {
            let svg = load(&drawing)?;
            let form = (direction != main).then_some(direction);
            doc = letters(&svg, layered, doc, form, &mut glyphs, &mut ids).map_err(|e| format!("{}: {e}", drawing.display()))?;
        }
    }
    let advances = info.get("horiz_adv_x").and_then(Value::as_object);
    let default = num("horiz_adv_x_default"); // 0 is meant: monograms put every letter in the same frame
    let mut widths: HashMap<String, f64> = HashMap::new();
    for g in &mut glyphs {
        let name = match g.variant.as_deref().and_then(|v| v.split('/').next()).filter(|v| !DIRECTIONS.contains(v)) {
            Some(form) => format!("{}.{form}", g.char),
            None => g.char.clone(),
        };
        let own = advances.and_then(|a| a.get(&name)).and_then(Value::as_f64).or(default);
        // Without a number, Ink/Stitch uses the width of the letter itself.
        // The drawing for the main direction comes first and counts for the others too.
        g.advance_mm = *widths.entry(name).or_insert_with(|| own.map_or_else(|| right_edge(&g.objects), mm));
    }

    let mut kerning: Vec<Kern> = vec![];
    let mut seen = HashSet::new(); // the same pair can be in the file as "A V" and as "AV"
    for (pair, value) in info.get("kerning_pairs").and_then(Value::as_object).into_iter().flatten() {
        match (split_pair(pair), value.as_f64()) {
            (Some((l, r)), Some(v)) if v != 0.0 && seen.insert((l, r)) => kerning.push(Kern { left: l.into(), right: r.into(), mm: mm(-v) }),
            (Some(_), Some(_)) => {}
            _ => doc.warnings.push(Warning::new("kerning-left-out", Severity::Lost, None, format!("kerning pair \"{pair}\" is not understood"))),
        }
    }

    let used: HashSet<&str> = glyphs.iter().flat_map(|g| &g.objects).filter_map(|o| o.thread.as_deref()).collect();
    doc.palette.retain(|t| used.contains(t.id.as_str()));
    kerning.sort_by(|a, b| (&a.left, &a.right).cmp(&(&b.left, &b.right)));
    let size = num("size").filter(|s| *s > 0.0);
    let height = size.or_else(|| capital_height(&glyphs)).ok_or("the font has no letters")?;
    let limit = |k: &str| num(k).filter(|v| *v > 0.0).map(|v| round(v * height));
    doc.font = Some(Font {
        name: text("name").unwrap_or_else(|| "Font".into()),
        height_mm: height,
        min_height_mm: limit("min_scale"),
        max_height_mm: limit("max_scale"),
        line_mm: num("leading").map(mm),
        space_mm: num("horiz_adv_x_space").map(mm),
        direction: Some(if text("text_direction").as_deref() == Some("rtl") { Direction::Rtl } else { Direction::Ltr }),
        license: text("font_license"),
        based_on: text("original_font"),
        glyphs,
        kerning,
        ..Default::default()
    });
    let taken = "name size min_scale max_scale leading horiz_adv_x horiz_adv_x_space kerning_pairs text_direction font_license original_font \
                 glyphs default_variant horiz_adv_x_default";
    let mut rest = info.clone();
    let empty = [json!(null), json!(false), json!(""), json!([])];
    rest.retain(|k, v| !taken.split_whitespace().any(|t| t == k) && !empty.contains(v));
    rest.insert("default_variant".into(), main.into());
    doc.ext.insert("inkstitch".into(), rest);
    if info.get("auto_satin").and_then(Value::as_bool) == Some(true) {
        let text = "Ink/Stitch works out the order and connections of this font's satins itself when it sets a word";
        doc.warnings.push(Warning::new("auto-route", Severity::Info, None, text));
    }
    Ok(doc)
}

/// Adds every letter in one drawing.
fn letters(svg: &str, layered: bool, doc: Document, form: Option<&str>, glyphs: &mut Vec<Glyph>, ids: &mut HashSet<String>) -> Result<Document, String> {
    let xml = open(svg)?;
    let root = xml.root_element();
    let label = |n: &Node| n.attribute((INKSCAPE, "label")).unwrap_or_default().to_string();
    let layers: Vec<Node> = root.descendants().filter(|n| n.tag_name().name() == "g" && label(n).starts_with(LAYER)).collect();
    let page = units(root);
    let outer = |n: &Node, base: Matrix| {
        let around: Vec<Node> = n.ancestors().skip(1).filter(Node::is_element).collect();
        around.iter().rev().fold(base, |m, a| m.then(transform(*a)))
    };

    // Once on the page as drawn, to find the baseline; then again with the baseline at 0.
    let mut found: Vec<(String, f64)> = vec![];
    let mut first = Reader::new(Document::default(), page, root);
    for l in &layers {
        let name = label(l)[LAYER.len()..].to_string();
        if name.chars().count() == 1 && FLAT.contains(name.as_str()) {
            let objects = first.layer(*l, outer(l, page))?;
            if let Some((_, high)) = bounds(&objects) {
                found.push((name, high[1]));
            }
        }
    }
    let (baseline, guessed) = baseline(root, page, found);
    let base = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, -baseline]).then(page);
    let mut reader = Reader::new(doc, base, root);
    reader.ids = std::mem::take(ids);
    reader.layers = layered;
    if guessed {
        reader.warn("baseline-guessed", Severity::Info, None, "no usable baseline guide, so the feet of the letters were used");
    }
    for l in layers {
        let name = &label(&l)[LAYER.len()..];
        if name.is_empty() || name == ".notdef" {
            continue;
        }
        let (letter, shape) = split_name(name);
        let variant: Vec<&str> = shape.into_iter().chain(form).collect();
        let variant = (!variant.is_empty()).then(|| variant.join("/"));
        let objects = reader.layer(l, outer(&l, base))?;
        // A font can have several drawings, say one with special capitals: the later one counts, as in Ink/Stitch.
        if let Some(g) = glyphs.iter_mut().find(|g| g.char == letter && g.variant == variant) {
            reader.warn("letter-twice", Severity::Info, None, format!("\"{name}\" is drawn twice, the later one is used, as in Ink/Stitch"));
            g.objects = objects;
            continue;
        }
        glyphs.push(Glyph { char: letter.into(), variant, objects, ..Default::default() });
    }
    *ids = reader.ids;
    Ok(reader.doc)
}

/// Letters that stand flat on the baseline.
const FLAT: &str = "HEFILTMNKAhiklmnrx1";

/// The guide called "baseline" that is closest to the feet of the letters. Files can have several, or one in the wrong place.
fn baseline(root: Node, page: Matrix, feet: Vec<(String, f64)>) -> (f64, bool) {
    let mut feet: Vec<f64> = feet.into_iter().map(|f| f.1).collect();
    feet.sort_by(f64::total_cmp);
    let foot = feet.get(feet.len() / 2).copied();
    let view = root.attribute("viewBox").map(|v| v.split([' ', ',']).filter_map(|x| x.parse().ok()).collect::<Vec<f64>>());
    let bottom = view.filter(|v| v.len() == 4).map(|v| v[1] + v[3]).or_else(|| {
        let digits: String = root.attribute("height")?.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        digits.parse().ok()
    });
    let guides = root.descendants().filter(|n| n.tag_name().name() == "guide" && n.attribute((INKSCAPE, "label")) == Some("baseline"));
    let guides = guides.filter_map(|g| {
        let y: f64 = g.attribute("position")?.split(',').nth(1)?.trim().parse().ok()?;
        Some(page.apply(0.0, bottom? - y)[1]) // guides count from the bottom of the page
    });
    let near = |y: f64| foot.map_or(0.0, |f| (y - f).abs());
    match (guides.min_by(|a, b| near(*a).total_cmp(&near(*b))), foot) {
        (Some(g), _) if near(g) <= 5.0 => (g, false),
        (_, Some(f)) => (round(f), true),
        (Some(g), None) => (g, false),
        (None, None) => (0.0, true),
    }
}

fn paths(o: &Object) -> impl Iterator<Item = &String> {
    let areas = o.areas.iter().chain(&o.outline).flat_map(|a| std::iter::once(&a.outline).chain(&a.holes));
    o.rails.iter().flatten().chain(&o.center).chain(&o.path).chain(areas)
}

fn bounds(objects: &[Object]) -> Option<(Point, Point)> {
    let all = objects.iter().flat_map(paths).filter_map(|d| parse(d, Matrix::scale(1.0, 1.0)).ok()).flatten().flat_map(|p| p.points());
    all.fold(None, |b, p| {
        let (l, h) = b.unwrap_or((p, p));
        Some(([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]))
    })
}

fn right_edge(objects: &[Object]) -> f64 {
    bounds(objects).map_or(0.0, |(l, h)| round(h[0] - l[0]))
}

fn capital_height(glyphs: &[Glyph]) -> Option<f64> {
    let g = ["H", "E", "I", "M"].iter().find_map(|c| glyphs.iter().find(|g| g.char == *c)).or(glyphs.first())?;
    bounds(&g.objects).map(|(l, h)| round(h[1] - l[1])).filter(|h| *h > 0.0)
}

pub fn write(doc: &Document, file: &Path) -> Result<Vec<Warning>, String> {
    let font = doc.font.as_ref().ok_or("this is not a font")?;
    let px = |v: f64| round(v / MM_PER_PX);
    let mut info = doc.ext.get("inkstitch").cloned().unwrap_or_default();
    let main = info.get("default_variant").and_then(Value::as_str).unwrap_or("ltr").to_string();
    let mut warnings = vec![];
    let mut files: BTreeMap<&str, Vec<(String, Drawing)>> = BTreeMap::new();
    let mut advances = Map::new();
    let mut larger = 0;
    for g in &font.glyphs {
        let parts: Vec<&str> = g.variant.as_deref().unwrap_or_default().split('/').filter(|p| !p.is_empty()).collect();
        let direction = DIRECTIONS.into_iter().find(|d| parts.contains(d));
        let form = parts.iter().find(|p| !DIRECTIONS.contains(p));
        if g.from_height_mm.is_some() {
            larger += 1;
            continue;
        }
        if let Some(form) = form.filter(|f| !["isol", "init", "medi", "fina"].contains(f)) {
            let text = format!("\"{}\" ({form}): Ink/Stitch has one shape per letter", g.char);
            warnings.push(Warning::new("letter-left-out", Severity::Lost, None, text));
            continue;
        }
        let name = form.map_or_else(|| g.char.clone(), |f| format!("{}.{f}", g.char));
        let file = direction.or(DIRECTIONS.into_iter().find(|d| *d == main)).unwrap_or("ltr");
        let mut d = draw(&g.objects, &doc.palette)?;
        warnings.append(&mut d.warnings);
        // Letter spacing has no place in the file, so it becomes part of every advance.
        advances.entry(name.clone()).or_insert(json!(px(g.advance_mm + font.letter_spacing_mm.unwrap_or(0.0))));
        files.entry(file).or_default().push((name, d));
    }
    if larger > 0 {
        let text = "shapes for larger sizes: Ink/Stitch has one shape per letter";
        warnings.push(Warning { count: Some(larger), ..Warning::new("letter-left-out", Severity::Lost, None, text) });
    }
    if font.letter_spacing_mm.is_some_and(|s| s != 0.0) {
        warnings.push(Warning::new("letter-spacing-merged", Severity::Changed, None, "the fixed gap between letters is now part of each letter's width"));
    }
    let height = font.height_mm;
    let mut kerning = Map::new();
    for k in &font.kerning {
        kerning.insert(format!("{} {}", k.left, k.right), json!(px(-k.mm)));
    }
    let mut put = |k: &str, v: Value| info.insert(k.into(), v);
    put("name", json!(font.name));
    put("size", json!(height));
    put("min_scale", json!(font.min_height_mm.map_or(0.8, |v| round(v / height))));
    put("max_scale", json!(font.max_height_mm.map_or(1.5, |v| round(v / height))));
    put("leading", json!(px(font.line_mm.unwrap_or(height * 1.5))));
    put("horiz_adv_x", Value::Object(advances));
    put("horiz_adv_x_space", json!(px(font.space_mm.unwrap_or(height / 2.0) + font.letter_spacing_mm.unwrap_or(0.0))));
    put("kerning_pairs", Value::Object(kerning));
    put("text_direction", json!(if font.direction == Some(Direction::Rtl) { "rtl" } else { "ltr" }));
    put("font_license", json!(font.license.clone().unwrap_or_default()));
    put("original_font", json!(font.based_on.clone().unwrap_or_default()));
    put("glyphs", json!(font.glyphs.iter().filter(|g| g.variant.is_none()).map(|g| &g.char).collect::<Vec<_>>()));
    put("default_variant", json!(main));
    for (k, v) in [
        ("horiz_adv_x_default", Value::Null), // every letter has its own width
        ("auto_satin", json!(false)),
        ("reversible", json!(files.len() > 1)),
        ("letter_case", json!("")),
        ("default_glyph", json!("")),
        ("description", json!("")),
        ("keywords", json!([])),
        ("original_font_url", json!("")),
        ("sortable", json!(font.glyphs.iter().flat_map(|g| &g.objects).any(|o| o.layer.is_some()))),
        ("combine_at_sort_indices", json!([])),
    ] {
        info.entry(k).or_insert(v);
    }
    let save = |p: &Path, s: String| std::fs::write(p, s).map_err(|e| format!("{}: {e}", p.display()));
    for (name, layers) in &files {
        save(&file.with_file_name(format!("{name}.svg")), sheet(layers, height))?;
    }
    save(file, serde_json::to_string_pretty(&info).expect("always JSON"))?;
    Ok(warnings)
}

/// One page with every letter on top of each other, the baseline on a guide.
fn sheet(letters: &[(String, Drawing)], height: f64) -> String {
    let down = letters.iter().map(|l| l.1.high[1]).fold(height * 0.4, f64::max).ceil();
    let up = letters.iter().map(|l| -l.1.low[1]).fold(height * 1.2, f64::max).ceil();
    let wide = letters.iter().map(|l| l.1.high[0]).fold(height, f64::max).ceil();
    let guide = |label: &str, y: f64| {
        format!("<sodipodi:guide position=\"0,{}\" orientation=\"0,1\" inkscape:label=\"{label}\" id=\"guide_{label}\"/>", round(down + y))
    };
    let extra = format!("<sodipodi:namedview id=\"view\">{}{}</sodipodi:namedview>\n", guide("baseline", 0.0), guide("caps", height));
    let mut body = String::new();
    for (i, (name, d)) in letters.iter().enumerate() {
        let hidden = if i == 0 { "inline" } else { "none" };
        body += &format!(
            "<g inkscape:groupmode=\"layer\" inkscape:label=\"{LAYER}{}\" id=\"glyph{i}\" style=\"display:{hidden}\">\n{}</g>\n",
            escape(name),
            d.body
        );
    }
    page(letters.iter().map(|l| &l.1), [0.0, -up, wide, up + down], &extra, &body)
}
