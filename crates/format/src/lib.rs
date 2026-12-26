//! The embroidery intent format, version 1: what the digitizer meant, not the stitches.
//!
//! Millimetres, x right, y down, angles counterclockwise as seen. `docs/FORMAT.md` defines every number.

mod layout;
pub use layout::set_text;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

pub const SCHEMA: &str = include_str!("../schema/embroidery-intent-v1.schema.json");
pub const FORMAT: &str = "embroidery-intent";
pub const VERSION: &str = "1.2.0";
/// The code of the warning that a design with a place of its own on the hoop goes to the middle.
pub const PLACE_LOST: &str = "place-lost";

pub type Point = [f64; 2];
/// Settings only one program knows, under that program's name.
pub type Ext = BTreeMap<String, Map<String, Value>>;

macro_rules! model {
    ($($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? })*) => {$(
        $(#[$m])*
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }
    )*};
}

model! {
    Document {
        format: String,
        version: String,
        kind: Kind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        source: Source,
        palette: Vec<Thread>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fabric: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hoop_mm: Option<Point>,
        /// Where the middle of the hoop is. Missing: in the middle of the design.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hoop_center: Option<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        objects: Option<Vec<Object>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font: Option<Font>,
        warnings: Vec<Warning>,
        #[serde(default, skip_serializing_if = "Ext::is_empty")]
        ext: Ext,
    }
    Source {
        format: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format_version: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reader: Option<String>,
    }
    Thread {
        id: String,
        hex: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brand: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    }
    /// One thing to sew. Which shape fields are filled depends on `kind`; the schema checks that.
    Object {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<u32>,
        #[serde(rename = "type")]
        kind: ObjectKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rails: Option<[String; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outline: Option<Area>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rungs: Vec<[Point; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        closed: Option<bool>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        areas: Vec<Area>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guide: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        points: Vec<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<Text>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        motif: Option<Motif>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        objects: Option<Vec<Object>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stitch: Option<Stitch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        underlay: Option<Underlays>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entry: Option<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<After>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        guessed: Vec<String>,
        #[serde(default, skip_serializing_if = "Ext::is_empty")]
        ext: Ext,
    }
    Area {
        outline: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holes: Vec<String>,
    }
    Text {
        value: String,
        font: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        letter_spacing_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line_spacing_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<Align>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        baseline: Option<String>,
    }
    /// A small drawing repeated along the object's `path` or over its `areas`.
    Motif {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        path: String,
        step_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shift_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle_deg: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cut: Option<bool>,
    }
    Stitch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing_mm: Option<Size>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing_end_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<Rows>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length_mm: Option<Size>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_length_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle_deg: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stagger: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pull_mm: Option<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pull_percent: Option<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        push_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        split_mm: Option<Size>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        short_stitch_inset: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repeats: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bean: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lock_start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lock_end: Option<String>,
    }
    Underlay {
        #[serde(rename = "type")]
        kind: UnderlayKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inset_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing_mm: Option<Size>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle_deg: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repeats: Option<u32>,
    }
    Font {
        name: String,
        height_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_height_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_height_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        letter_spacing_mm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<Direction>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        license: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        based_on: Option<String>,
        glyphs: Vec<Glyph>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kerning: Vec<Kern>,
    }
    Glyph {
        char: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_height_mm: Option<f64>,
        advance_mm: f64,
        objects: Vec<Object>,
        #[serde(default, skip_serializing_if = "Ext::is_empty")]
        ext: Ext,
    }
    Kern { left: String, right: String, mm: f64 }
    Warning {
        code: String,
        severity: Severity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        object: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<u32>,
    }
}

macro_rules! names {
    ($($name:ident { $first:ident $(, $rest:ident)* })*) => {$(
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name { #[default] $first $(, $rest)* }
    )*};
}
names! {
    Kind { Design, Font }
    ObjectKind { Satin, Fill, Run, Manual, Lettering, Motif }
    Rows { Straight, Rings, Round, Bent }
    After { Auto, Sew, Jump, Trim, Stop }
    Align { Left, Center, Right }
    Direction { Ltr, Rtl }
    UnderlayKind { Center, Edge, Zigzag, Rows }
    Severity { Info, Changed, Lost }
}

/// A number, or "automatic" with what the source program came to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Size {
    Fixed(f64),
    Auto {
        auto: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<f64>,
    },
}

impl Size {
    pub fn value(&self) -> Option<f64> {
        match self {
            Size::Fixed(v) => Some(*v),
            Size::Auto { value, .. } => *value,
        }
    }
    pub fn is_auto(&self) -> bool {
        matches!(self, Size::Auto { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Underlays {
    /// Always the word "auto".
    Auto(String),
    List(Vec<Underlay>),
}

impl Warning {
    pub fn new(code: &str, severity: Severity, object: Option<&str>, message: impl Into<String>) -> Self {
        Warning { code: code.into(), severity, object: object.map(Into::into), message: message.into(), ..Default::default() }
    }
}

impl Document {
    pub fn design(source_format: &str) -> Self {
        Document {
            format: FORMAT.into(),
            version: VERSION.into(),
            source: Source { format: source_format.into(), ..Default::default() },
            objects: Some(vec![]),
            ..Default::default()
        }
    }

    /// The whole design to another place. For writers whose program expects it somewhere, such as in the middle of its hoop.
    pub fn shift(&mut self, by: Point) -> Result<(), String> {
        self.hoop_center = self.hoop_center.map(|p| [p[0] + by[0], p[1] + by[1]]);
        self.objects.iter_mut().flatten().try_for_each(|o| layout::move_object(o, 1.0, by))
    }

    /// Every object, also the ones inside lettering, motifs and glyphs.
    pub fn walk(&self) -> Vec<&Object> {
        fn add<'a>(list: &'a [Object], out: &mut Vec<&'a Object>) {
            for o in list {
                out.push(o);
                add(o.objects.as_deref().unwrap_or_default(), out);
            }
        }
        let mut out = vec![];
        add(self.objects.as_deref().unwrap_or_default(), &mut out);
        for g in self.font.iter().flat_map(|f| &f.glyphs) {
            add(&g.objects, &mut out);
        }
        out
    }
}

/// Reads JSON and checks it: schema first, then everything a schema can't say.
pub fn parse(json: &str) -> Result<Document, Vec<String>> {
    let mut value: Value = serde_json::from_str(json).map_err(|e| vec![format!("not JSON: {e}")])?;
    let unknown = if is_newer(&value) { drop_unknown(&mut value) } else { vec![] };
    let errors: Vec<String> = validator()
        .iter_errors(&value)
        .take(20)
        .map(|e| {
            let text = e.to_string();
            let short: String = text.chars().take(200).collect();
            format!("{}: {short}", e.instance_path())
        })
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut doc: Document = serde_json::from_value(value).map_err(|e| vec![e.to_string()])?;
    doc.warnings.extend(unknown);
    let errors = check(&doc);
    if errors.is_empty() { Ok(doc) } else { Err(errors) }
}

/// From a later version of the same format (1.3 when this is 1.0).
fn is_newer(value: &Value) -> bool {
    let minor = |v: &str| v.strip_prefix("1.").and_then(|r| r.split('.').next()?.parse::<u32>().ok());
    value["version"].as_str().and_then(minor) > minor(VERSION)
}

/// Later versions only add fields. Taking out the ones we don't know keeps their files readable; what is missing is said.
fn drop_unknown(value: &mut Value) -> Vec<Warning> {
    let mut found: Vec<(String, String)> = vec![];
    for e in validator().iter_errors(value) {
        if let jsonschema::error::ValidationErrorKind::AdditionalProperties { unexpected } = e.kind() {
            found.extend(unexpected.iter().map(|name| (e.instance_path().to_string(), name.clone())));
        }
    }
    let mut names: BTreeMap<String, u32> = BTreeMap::new();
    for (place, name) in found {
        if value.pointer_mut(&place).and_then(Value::as_object_mut).and_then(|o| o.remove(&name)).is_some() {
            *names.entry(name).or_default() += 1;
        }
    }
    let warn = |(name, n): (String, u32)| Warning {
        field: Some(name.clone()),
        count: Some(n),
        ..Warning::new("newer-field", Severity::Lost, None, format!("\"{name}\" comes from a newer version of the format and was left out"))
    };
    names.into_iter().map(warn).collect()
}

fn validator() -> &'static jsonschema::Validator {
    static V: OnceLock<jsonschema::Validator> = OnceLock::new();
    V.get_or_init(|| {
        let schema: Value = serde_json::from_str(SCHEMA).expect("the built-in schema is JSON");
        jsonschema::validator_for(&schema).expect("the built-in schema is valid")
    })
}

/// What a JSON Schema can't express: references, double names, sizes that make no sense.
pub fn check(doc: &Document) -> Vec<String> {
    let mut errors = vec![];
    let mut threads = HashSet::new();
    for t in &doc.palette {
        if !threads.insert(t.id.as_str()) {
            errors.push(format!("thread {} is listed twice", t.id));
        }
    }
    let lists = doc.objects.iter().map(|o| ("design".to_string(), o)).chain(
        doc.font.iter().flat_map(|f| f.glyphs.iter().map(|g| (format!("glyph {}", g.char), &g.objects))),
    );
    for (place, list) in lists {
        let mut ids = HashSet::new();
        check_objects(list, &place, &threads, &mut ids, &mut errors);
    }
    if let Some(font) = &doc.font {
        let mut seen = HashSet::new();
        for g in &font.glyphs {
            if !seen.insert((&g.char, &g.variant, g.from_height_mm.map(f64::to_bits))) {
                errors.push(format!("glyph {} is listed twice", g.char));
            }
        }
    }
    errors
}

fn check_objects<'a>(
    list: &'a [Object],
    place: &str,
    threads: &HashSet<&str>,
    ids: &mut HashSet<&'a str>,
    errors: &mut Vec<String>,
) {
    for o in list {
        if !ids.insert(&o.id) {
            errors.push(format!("{place}: object {} is listed twice", o.id));
        }
        if let Some(t) = &o.thread {
            if !threads.contains(t.as_str()) {
                errors.push(format!("{place}: object {} uses thread {t}, which is not in the palette", o.id));
            }
        }
        if let Some(v) = o.stitch.as_ref().and_then(|s| s.spacing_mm.as_ref()).and_then(Size::value) {
            if v <= 0.0 {
                errors.push(format!("{place}: object {} has a spacing of {v}", o.id));
            }
        }
        check_objects(o.objects.as_deref().unwrap_or_default(), place, threads, ids, errors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../tests/synthetic/shapes.intent.json");

    #[test]
    fn the_sample_survives_the_types_unchanged() {
        let doc = parse(SAMPLE).unwrap();
        let before: Value = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(serde_json::to_value(&doc).unwrap(), before);
    }

    #[test]
    fn files_from_a_later_version_can_be_read() {
        let mut v: Value = serde_json::from_str(SAMPLE).unwrap();
        v["objects"][0]["stitch"]["new"] = 1.into();
        v["objects"][1]["stitch"]["new"] = 2.into();
        v["shiny"] = true.into();
        assert!(parse(&v.to_string()).is_err(), "in our own version it is a mistake");
        v["version"] = "1.4.0".into();
        let doc = parse(&v.to_string()).unwrap();
        let said: Vec<_> = doc.warnings.iter().filter(|w| w.code == "newer-field").map(|w| (w.field.as_deref().unwrap(), w.count)).collect();
        assert_eq!(said, [("new", Some(2)), ("shiny", Some(1))]);
        v["objects"][0]["type"] = "hologram".into();
        assert!(parse(&v.to_string()).is_err(), "an object of a kind we don't know can't be left out quietly");
    }

    #[test]
    fn a_motif_carries_its_finished_lines() {
        let with = |o: Value| {
            let mut v: Value = serde_json::from_str(SAMPLE).unwrap();
            v["objects"].as_array_mut().unwrap().push(o);
            parse(&v.to_string())
        };
        let motif = serde_json::json!({"id": "m", "type": "motif", "motif": {"name": "Kite", "path": "M -2,0 L 0,-2 L 2,0 L 0,2 L -2,0", "step_mm": 4.1},
            "path": "M 0,0 L 60,0", "objects": []});
        assert!(with(motif.clone()).is_ok());
        for missing in ["motif", "path", "objects"] {
            let mut m = motif.clone();
            m.as_object_mut().unwrap().remove(missing);
            assert!(with(m).is_err(), "{missing}");
        }
    }

    #[test]
    fn an_older_program_can_leave_a_guide_out() {
        // What a version without the field does with it: the fill stays, with straight rows.
        let mut v: Value = serde_json::from_str(SAMPLE).unwrap();
        v["objects"][0]["guide"] = "M 0,0 L 9,9".into();
        assert!(parse(&v.to_string()).is_ok());
        assert_eq!(VERSION, "1.2.0", "a new field needs a new version, or older programs refuse the file");
    }

    #[test]
    fn wrong_files_are_refused() {
        let edit = |f: &dyn Fn(&mut Value)| {
            let mut v: Value = serde_json::from_str(SAMPLE).unwrap();
            f(&mut v);
            parse(&v.to_string()).unwrap_err().join("; ")
        };
        assert!(edit(&|v| v["objects"][0]["thread"] = "nope".into()).contains("not in the palette"));
        assert!(edit(&|v| v["objects"][1]["id"] = v["objects"][0]["id"].clone()).contains("twice"));
        assert!(edit(&|v| v["objects"][0]["stitch"]["spacing_mm"] = 0.into()).contains("spacing"));
        assert!(!edit(&|v| v["objects"][0]["typo"] = 1.into()).is_empty());
        assert!(!edit(&|v| v["version"] = "2.0.0".into()).is_empty());
        assert!(!edit(&|v| { v.as_object_mut().unwrap().remove("palette"); }).is_empty());
    }
}
