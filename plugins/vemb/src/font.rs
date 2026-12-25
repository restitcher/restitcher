//! Bold Bobbin fonts (.bbf): a zip file with `font.json`, an ordinary font for widths, kerning and joined letters, and a file with
//! satins, fills or lines for every letter. A font can have several versions of its letters, each for its own sizes.
//!
//! Shapes are in the units of the ordinary font, y up. Sizes are the letter size as people type it, not the height of the capitals.

use crate::read::Letters;
use crate::write::part;
use crate::zip::{entry, names, pack_all};
use embroidery_intent::*;
use plugin_common::geometry::round;
use plugin_common::ttf;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
use ttf_parser::gsub::SubstitutionSubtable;
use ttf_parser::opentype_layout::LayoutTable;
use ttf_parser::{Face, GlyphId, Permissions, Tag};

const INFO: &str = "font.json";
/// The letter size the program offers first. Shapes in the document are this large.
const SIZE: f64 = 20.0;
/// Who may do what with the font; and what it was called. All of it stays with the font.
/// Who made the file, in one of ours.
const TOOL: &str = "Restitcher";
/// How licenses begin that let everyone pass a font on.
const FREE: [&str; 7] = ["ofl", "sil open font license", "sil ofl", "open font license", "cc0", "public domain", "apache"];
const KEPT: [&str; 4] = ["license", "provenance", "style", "version"];

fn parsed(bytes: &[u8], name: &str) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("{name}: {e}"))
}

pub fn read(bytes: &[u8]) -> Result<Document, String> {
    let info = parsed(&entry(bytes, INFO)?, INFO)?;
    let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let mut doc = Document { kind: Kind::Font, objects: None, ..Document::design("vemb-font") };
    let version = text(&info["formatVersion"]).unwrap_or_default();
    if !version.starts_with("1.") {
        return Err(format!("this font has version \"{version}\"; the plugin knows version 1"));
    }
    doc.source.app = Some("Bold Bobbin".into());
    doc.source.format_version = Some(version);
    let source = text(&info["source"]).ok_or("the font doesn't say where its outlines are")?;
    let data = entry(bytes, &source)?;
    let face = Face::parse(&data, info["faceIndex"].as_u64().unwrap_or(0) as u32).map_err(|e| format!("{source}: {e}"))?;
    let k = SIZE / f64::from(face.units_per_em());
    let mm = |units: f64| round(units * k);
    // What the font says itself, unless that is far from its H.
    let h = face.glyph_index('H').and_then(|h| face.glyph_bounding_box(h)).map(|b| b.y_max).filter(|h| *h > 0);
    let near = |c: &i16| *c > 0 && h.is_none_or(|h| (f64::from(*c) / f64::from(h) - 1.0).abs() < 0.5);
    let capitals = face.capital_height().filter(near).or(h);
    let height = mm(capitals.map_or(f64::from(face.units_per_em()) * ttf::CAPITALS, f64::from));
    let share = height / SIZE;

    let mut versions: Vec<&Value> = info["instances"].as_array().into_iter().flatten().collect();
    let least = |v: &Value| v["minSizeMm"].as_f64().filter(|s| *s > 0.0);
    versions.sort_by(|a, b| least(a).unwrap_or(0.0).total_cmp(&least(b).unwrap_or(0.0)));
    let files = names(bytes)?;
    let mut all = Letters::new(doc);
    let mut glyphs: Vec<Glyph> = vec![];
    let mut typed: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    let mut hidden: HashSet<u16> = HashSet::new();
    let advance = |gid: u16| mm(face.glyph_hor_advance(GlyphId(gid)).unwrap_or(0).into());
    // Which characters a letter is typed with is in its own file; joined letters are only in the ordinary font.
    let mut drawn = vec![];
    for (n, v) in versions.iter().enumerate() {
        let folder = format!("instances/{}/", v["id"].as_str().unwrap_or_default());
        for name in files.iter().filter(|f| f.starts_with(&folder) && f.ends_with(".json")) {
            let g = parsed(&entry(bytes, name)?, name)?;
            let gid = g["gid"].as_u64().and_then(|n| u16::try_from(n).ok()).ok_or_else(|| format!("{name}: a letter without a number"))?;
            let chars = g["chars"].as_str().unwrap_or_default().chars().map(String::from).collect::<Vec<_>>();
            if !chars.is_empty() {
                typed.insert(gid, chars);
            }
            drawn.push((n, gid, g));
        }
    }
    let first: HashMap<u16, String> = typed.iter().map(|(g, c)| (*g, c[0].clone())).collect();
    for (gid, word) in ligatures(&face, &first) {
        typed.entry(gid).or_default().push(word);
    }
    drawn.sort_by_key(|d| (d.1, d.0));
    for (n, gid, g) in &drawn {
        let Some(chars) = typed.get(gid) else {
            hidden.insert(*gid);
            continue;
        };
        for c in chars {
            let objects = all.objects(c, g["objects"].as_array().map_or(&[], Vec::as_slice), k)?;
            // Every version has all letters; those that stay the same are one here.
            let same = |g: &Glyph| g.objects.len() == objects.len() && g.objects.iter().zip(&objects).all(|(a, b)| Object { id: b.id.clone(), ..a.clone() } == *b);
            if glyphs.iter().rfind(|g| g.char == *c).is_some_and(same) {
                continue;
            }
            let from_height_mm = least(versions[*n]).filter(|_| *n > 0).map(|s| round(s * share));
            glyphs.push(Glyph { char: c.clone(), from_height_mm, advance_mm: advance(*gid), objects, ..Default::default() });
        }
    }
    glyphs.sort_by(|a, b| a.char.cmp(&b.char).then(a.from_height_mm.unwrap_or(0.0).total_cmp(&b.from_height_mm.unwrap_or(0.0))));
    let mut doc = all.done();
    if glyphs.is_empty() {
        return Err("there are no letters in this font".into());
    }
    if !hidden.is_empty() {
        let text = "shapes no key is for: other forms of a letter that the program puts in by itself";
        doc.warnings.push(Warning { count: Some(hidden.len() as u32), ..Warning::new("letter-left-out", Severity::Lost, None, text) });
    }
    let license = &info["license"];
    let maker = text(&license["digitizer"]).map(|d| format!("digitized by {d}"));
    let license_text: Vec<String> = [text(&license["id"]), text(&license["sourceAttribution"]), maker].into_iter().flatten().collect();
    let embedding = match face.permissions() {
        Some(Permissions::Restricted) => 2,
        Some(Permissions::PreviewAndPrint) => 4,
        Some(Permissions::Editable) => 8,
        _ => 0,
    };
    if license["redistributable"] == false || embedding == 2 {
        // What we wrote ourselves for a license we don't know isn't something its maker said.
        let text = if embedding != 2 && info["provenance"]["tool"] == TOOL {
            "nothing in the file says that this font may be passed on; ask its maker first"
        } else {
            "its maker doesn't allow passing this font on; that goes for every copy of it, also in another format"
        };
        doc.warnings.push(Warning::new("font-license", Severity::Info, None, text));
    }
    let mut kept: Map<String, Value> = KEPT.iter().filter_map(|k| Some((k.to_string(), info.get(*k)?.clone()))).collect();
    kept.insert("sizeMm".into(), json!(SIZE));
    kept.insert("unitsPerEm".into(), face.units_per_em().into());
    if embedding > 0 {
        kept.insert("embedding".into(), embedding.into());
    }
    doc.ext.insert("vemb".into(), kept);
    // Nothing in the file says which way it runs, so the program looks at the letters, and so do we.
    let letters = || glyphs.iter().filter_map(|g| g.char.chars().next()).filter(|c| c.is_alphabetic());
    let leftward = letters().filter(|c| matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')).count();
    let direction = (leftward * 2 > letters().count()).then_some(Direction::Rtl);
    let limit = |v: Option<&&Value>, key: &str| v.and_then(|v| v[key].as_f64()).filter(|s| *s > 0.0).map(|s| round(s * share));
    doc.font = Some(Font {
        name: text(&info["family"]).unwrap_or_else(|| "Font".into()),
        height_mm: height,
        min_height_mm: limit(versions.first(), "minSizeMm"),
        max_height_mm: limit(versions.last(), "maxSizeMm"),
        line_mm: Some(mm((f64::from(face.ascender()) - f64::from(face.descender())) + f64::from(face.line_gap()))),
        space_mm: face.glyph_index(' ').map(|g| advance(g.0)),
        license: Some(license_text.join("; ")).filter(|t| !t.is_empty()),
        kerning: kerning(&face, &typed, mm),
        direction,
        glyphs,
        ..Default::default()
    });
    Ok(doc)
}

/// The numbers of the lookups behind a feature: those for Latin letters, or for all.
fn lookups(table: &LayoutTable, wanted: &[&[u8; 4]]) -> Vec<u16> {
    let scripts = [b"latn", b"DFLT"].map(|s| table.scripts.find(Tag::from_bytes(s)));
    let script = scripts.into_iter().flatten().next().or(table.scripts.get(0));
    let Some(language) = script.and_then(|s| s.default_language.or(s.languages.get(0))) else { return vec![] };
    let features = language.feature_indices.into_iter().filter_map(|i| table.features.get(i));
    let mut all: Vec<u16> = features.filter(|f| wanted.iter().any(|w| f.tag == Tag::from_bytes(w))).flat_map(|f| f.lookup_indices).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Letters that take the place of several typed ones, such as "fi".
fn ligatures(face: &Face, first: &HashMap<u16, String>) -> Vec<(u16, String)> {
    let Some(table) = face.tables().gsub else { return vec![] };
    let mut out = vec![];
    let mut seen = HashSet::new();
    for i in lookups(&table, &[b"liga", b"rlig", b"clig"]) {
        for sub in table.lookups.get(i).into_iter().flat_map(|l| l.subtables.into_iter::<SubstitutionSubtable>()) {
            let SubstitutionSubtable::Ligature(l) = sub else { continue };
            for (gid, start) in first {
                let set = l.coverage.get(GlyphId(*gid)).and_then(|i| l.ligature_sets.get(i));
                for one in set.into_iter().flatten() {
                    let rest: Option<Vec<&str>> = one.components.into_iter().map(|c| first.get(&c.0).map(String::as_str)).collect();
                    let Some(word) = rest.map(|r| format!("{start}{}", r.concat())) else { continue };
                    if word.chars().count() > 1 && seen.insert(word.clone()) {
                        out.push((one.glyph.0, word));
                    }
                }
            }
        }
    }
    out.sort();
    out
}

fn kerning(face: &Face, typed: &BTreeMap<u16, Vec<String>>, mm: impl Fn(f64) -> f64) -> Vec<Kern> {
    let space = face.glyph_index(' ').map(|g| (g.0, vec![" ".to_string()]));
    let typed: BTreeMap<u16, Vec<String>> = typed.clone().into_iter().chain(space).collect();
    let table = face.tables().gpos;
    let used = table.as_ref().map(|t| lookups(t, &[b"kern"])).unwrap_or_default();
    let subs: Vec<Vec<PairAdjustment>> = used
        .iter()
        .filter_map(|i| table.as_ref()?.lookups.get(*i))
        .map(|l| l.subtables.into_iter::<PositioningSubtable>().filter_map(|s| if let PositioningSubtable::Pair(p) = s { Some(p) } else { None }).collect())
        .collect();
    let old: Vec<_> = if used.is_empty() {
        let all = face.tables().kern.into_iter().flat_map(|k| k.subtables);
        all.filter(|t| t.horizontal && !t.variable && !t.has_cross_stream && !t.has_state_machine).collect()
    } else {
        vec![]
    };
    let mut out = vec![];
    for (l, left) in &typed {
        // In each list the first table that has the letter, and says something about the pair, counts.
        let near: Vec<Vec<&PairAdjustment>> = subs.iter().map(|s| s.iter().filter(|p| p.coverage().contains(GlyphId(*l))).collect()).collect();
        for (r, right) in &typed {
            let (a, b) = (GlyphId(*l), GlyphId(*r));
            let new: i32 = near.iter().filter_map(|s| s.iter().find_map(|p| pair(p, a, b))).sum();
            let before: i32 = old.iter().filter_map(|t| t.glyphs_kerning(a, b)).map(i32::from).sum();
            let v = mm(f64::from(new + before));
            if v != 0.0 {
                out.extend(left.iter().flat_map(|x| right.iter().map(move |y| Kern { left: x.clone(), right: y.clone(), mm: v })));
            }
        }
    }
    out.sort_by(|a, b| (&a.left, &a.right).cmp(&(&b.left, &b.right)));
    out
}

fn pair(p: &PairAdjustment, a: GlyphId, b: GlyphId) -> Option<i32> {
    let value = match p {
        PairAdjustment::Format1 { coverage, sets } => sets.get(coverage.get(a)?)?.get(b)?.0,
        PairAdjustment::Format2 { classes, matrix, .. } => matrix.get((classes.0.get(a), classes.1.get(b)))?.0,
    };
    Some(value.x_advance.into())
}

pub fn write(doc: &Document) -> Result<(Vec<u8>, Vec<Warning>), String> {
    let font = doc.font.as_ref().ok_or("this is not a font")?;
    let none = Map::new();
    let kept = doc.ext.get("vemb").unwrap_or(&none);
    // How large is a letter size of 20 mm? The program says so for its own fonts; elsewhere only the height of the capitals is known.
    let size = kept.get("sizeMm").and_then(Value::as_f64).filter(|s| *s > 0.0).unwrap_or(font.height_mm / ttf::CAPITALS);
    let share = font.height_mm / size;
    let embedding = kept.get("embedding").and_then(Value::as_u64).unwrap_or(0) as u16;
    let units = kept.get("unitsPerEm").and_then(Value::as_u64).and_then(|u| u16::try_from(u).ok()).filter(|u| (16..=16384).contains(u)).unwrap_or(ttf::UNITS);
    let made = ttf::write(font, &ttf::Style { name: &font.name, units, size_mm: size, lines: false, embedding })?;
    let mut warnings = made.warnings;
    let k = f64::from(units) / size;

    let mut steps: Vec<f64> = font.glyphs.iter().filter_map(|g| g.from_height_mm).filter(|h| *h > 0.0).collect();
    steps.sort_by(f64::total_cmp);
    steps.dedup();
    steps.insert(0, 0.0);
    let typed = |height: f64| round(height / share);
    let mut versions = vec![];
    let mut files = vec![];
    let mut taken = HashSet::new();
    let mut told: HashSet<usize> = HashSet::new();
    let (mut colors, mut layers) = (HashSet::new(), false);
    for (n, from) in steps.iter().enumerate() {
        // The version of every letter for these sizes.
        let mut now: BTreeMap<u16, (usize, &Glyph)> = BTreeMap::new();
        let mut order: Vec<(usize, &Glyph)> = font.glyphs.iter().enumerate().filter(|g| g.1.from_height_mm.unwrap_or(0.0) <= *from).collect();
        order.sort_by(|a, b| a.1.from_height_mm.unwrap_or(0.0).total_cmp(&b.1.from_height_mm.unwrap_or(0.0)));
        for (i, g) in order {
            if let Some(number) = made.numbers[i] {
                now.insert(number, (i, g));
            }
        }
        let count = |kind| now.values().flat_map(|g| &g.1.objects).filter(|o| o.kind == kind).count();
        let kinds = [(count(ObjectKind::Satin), "satin", "Satin"), (count(ObjectKind::Fill), "tatami", "Tatami"), (count(ObjectKind::Run), "running", "Running")];
        let (_, word, label) = kinds.into_iter().rev().max_by_key(|k| k.0).expect("there are three");
        let id = (1..).map(|i| if i == 1 { word.to_string() } else { format!("{word}-{i}") }).find(|id| !taken.contains(id)).expect("numbers don't end");
        taken.insert(id.clone());
        let mut version = json!({"id": id, "label": label});
        let least = if n == 0 { font.min_height_mm } else { Some(*from) };
        let most = steps.get(n + 1).copied().or(font.max_height_mm);
        for (key, v) in [("minSizeMm", least), ("maxSizeMm", most)] {
            if let Some(v) = v {
                version[key] = json!(typed(v));
            }
        }
        versions.push(version);
        for (number, (i, g)) in now.into_iter().filter(|g| !g.1 .1.objects.is_empty()) {
            let mut said = vec![];
            let mut objects = vec![];
            for (at, o) in g.objects.iter().enumerate() {
                colors.extend(o.thread.as_deref());
                layers |= o.layer.is_some_and(|l| l > 0);
                let mut new = part(o, doc.source.format.starts_with("vemb"), &mut said)?;
                scale(&mut new, k);
                // After the last one the program looks where the next letter is.
                let link = match o.after.filter(|_| at + 1 < g.objects.len()) {
                    Some(After::Sew) => Some("connected"),
                    Some(After::Jump) => Some("jump"),
                    Some(After::Trim | After::Stop) => Some("trim"),
                    _ => None,
                };
                if let Some(link) = link {
                    new["fillParams"]["textConnection"] = link.into();
                }
                objects.push(new);
            }
            // The same letter can serve several sizes: say it once.
            if told.insert(i) {
                warnings.append(&mut said);
            }
            let chars = if g.char.chars().count() == 1 { &g.char } else { "" };
            let letter = json!({"gid": number, "chars": chars, "origin": "authored", "objects": objects});
            files.push((format!("instances/{id}/{number:05}.json"), letter.to_string().into_bytes()));
        }
    }
    if colors.len() > 1 || layers {
        let text = "letters in several colors; Bold Bobbin sews a text in one, letter by letter";
        warnings.push(Warning::new("colors-left-out", Severity::Lost, None, text));
    }
    let unknown = json!({"id": font.license.as_deref().unwrap_or("unknown"), "sourceAttribution": font.based_on.as_deref().unwrap_or_default(),
        "digitizer": "", "redistributable": font.license.as_deref().is_some_and(may_be_passed_on)});
    let plain: String = font.name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let info = json!({
        "kind": "bbf", "formatVersion": "1.0.0", "version": kept.get("version").cloned().unwrap_or("1.0.0".into()), "family": font.name,
        "style": kept.get("style").cloned().unwrap_or(json!({"weight": 400, "width": 100.0, "italic": false})),
        "postscriptName": format!("{}-Regular", if plain.is_empty() { "Font" } else { &plain }),
        "unitsPerEm": units, "faceIndex": 0, "source": "source.ttf", "instances": versions,
        "license": kept.get("license").cloned().unwrap_or(unknown),
        "provenance": kept.get("provenance").cloned().unwrap_or(json!({"tool": TOOL, "notes": "converted from another program's font"})),
    });
    let mut all = vec![(INFO.to_string(), info.to_string().into_bytes()), ("source.ttf".into(), made.data)];
    all.append(&mut files);
    Ok((pack_all(&all), warnings))
}

/// Every point of a letter, from millimetres to the units of the font. Settings stay in millimetres.
fn scale(new: &mut Value, k: f64) {
    fn go(v: &mut Value, k: f64) {
        match v {
            Value::Object(m) if m.get("x").is_some_and(Value::is_number) => {
                for (key, v) in m.iter_mut() {
                    match (key.as_str(), v.as_f64()) {
                        ("x" | "y", Some(n)) => *v = json!(round(n * k)),
                        _ => go(v, k),
                    }
                }
            }
            Value::Object(m) => m.values_mut().for_each(|v| go(v, k)),
            Value::Array(a) => a.iter_mut().for_each(|v| go(v, k)),
            _ => {}
        }
    }
    go(&mut new["shape"], k);
    for key in ["entryPoint", "exitPoint"] {
        if let Some(p) = new["fillParams"].get_mut(key) {
            go(p, k);
        }
    }
}

/// Only what is certainly free; for anything else the file says no.
fn may_be_passed_on(license: &str) -> bool {
    let license = license.trim().to_lowercase();
    FREE.iter().any(|free| license.starts_with(free))
}
