//! Fonts for ZigZag: ordinary font files, with letters made for this project.
use embroidery_intent::*;
use restitcher_core::plugin::Plugin;
use serde_json::{json, Value};
use std::path::Path;

fn plugin() -> Plugin {
    Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-zigzag"))).unwrap()
}
fn codes(w: &[Warning]) -> Vec<&str> {
    w.iter().map(|w| w.code.as_str()).collect()
}
fn font(objects: &[Value]) -> Document {
    let mut doc = Document { kind: Kind::Font, objects: None, ..Document::design("test") };
    doc.palette = serde_json::from_value(json!([{"id": "t1", "hex": "#000000"}])).unwrap();
    let glyph = json!({"char": "I", "advance_mm": 6, "objects": objects});
    doc.font = Some(serde_json::from_value(json!({"name": "Blocks", "height_mm": 14, "license": "CC0-1.0", "glyphs": [glyph]})).unwrap());
    doc
}
fn run() -> Value {
    json!({"id": "a", "type": "run", "thread": "t1", "stitch": {"length_mm": 2}, "path": "M 1,-14 L 1,0 L 4,0"})
}
fn satin() -> Value {
    json!({"id": "b", "type": "satin", "thread": "t1", "stitch": {"spacing_mm": 0.4}, "rails": ["M 1,-14 L 1,0", "M 3,-14 L 3,0"],
        "rungs": [[[1, -14], [3, -14]], [[1, 0], [3, 0]]]})
}

#[test]
fn says_that_the_stitches_stay_behind() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.ttf");
    let written = |objects: &[Value]| plugin().write(&font(objects), &file).unwrap();
    let w = written(&[satin()]);
    assert_eq!(codes(&w), ["stitches-left-out", "font-renamed"]);
    assert!(w.iter().all(|w| w.severity == Severity::Changed) && w[0].message.contains("makes the satins and fills itself"));
    assert!(written(&[run()])[0].message.contains("stitch length"));
    assert_eq!(codes(&written(&[satin(), run()])), ["stitches-left-out", "lines-widened", "font-renamed"]);
    assert_eq!(std::fs::read(&file).unwrap()[..4], [0, 1, 0, 0]);
}

#[test]
fn a_font_file_has_no_stitches_to_read() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.ttf");
    plugin().write(&font(&[satin()]), &file).unwrap();
    assert!(plugin().read(&file).unwrap_err().to_string().contains("only outlines, no stitches"));
}

#[test]
fn fonts_and_designs_have_their_own_ending() {
    let d = tempfile::tempdir().unwrap();
    assert!(plugin().write(&font(&[satin()]), &d.path().join("a.svg")).is_err());
    assert!(plugin().write(&Document::design("test"), &d.path().join("a.ttf")).is_err());
}
