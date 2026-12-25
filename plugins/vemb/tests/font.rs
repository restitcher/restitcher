//! Bold Bobbin fonts, with a small font made for this project: capitals 14 mm high in a letter size of 20 mm.
use embroidery_intent::*;
use restitcher_core::{kit, plugin::Plugin};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[path = "../src/zip.rs"]
mod zip;

fn plugin() -> Plugin {
    Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-vemb"))).unwrap()
}
fn codes(w: &[Warning]) -> Vec<&str> {
    w.iter().map(|w| w.code.as_str()).collect()
}

fn font() -> Document {
    let column = |x: f64, top: f64| json!({"id": format!("c{x}"), "type": "satin", "thread": "t1", "stitch": {"spacing_mm": 0.4},
        "rails": [format!("M {x},{top} L {x},0"), format!("M {},{top} L {},0", x + 2.0, x + 2.0)], "rungs": [[[x, top], [x + 2.0, top]], [[x, 0], [x + 2.0, 0]]]});
    let bar = json!({"id": "bar", "type": "fill", "thread": "t1", "stitch": {"spacing_mm": 0.4, "angle_deg": 30},
        "areas": [{"outline": "M 1,-14 L 5,-14 L 5,0 L 1,0 Z"}]});
    let hook = json!({"id": "hook", "type": "run", "thread": "t1", "stitch": {"length_mm": 2}, "path": "M 1,-9 L 4,-9 L 4,0"});
    let mut doc = Document { kind: Kind::Font, objects: None, ..Document::design("test") };
    doc.palette = serde_json::from_value(json!([{"id": "t1", "hex": "#000000"}])).unwrap();
    let font = json!({"name": "Blocks", "height_mm": 14, "min_height_mm": 7, "max_height_mm": 70, "line_mm": 24, "space_mm": 5, "license": "CC0-1.0",
        "kerning": [{"left": "H", "right": "I", "mm": -1.5}, {"left": "I", "right": " ", "mm": 0.5}],
        "glyphs": [
            {"char": "H", "advance_mm": 14, "objects": [column(1.0, -14.0), column(10.0, -14.0)]},
            {"char": "I", "advance_mm": 6, "objects": [column(1.0, -14.0)]},
            {"char": "I", "advance_mm": 6, "from_height_mm": 35, "objects": [bar]},
            {"char": "f", "advance_mm": 5, "objects": [column(1.0, -12.0)]},
            {"char": "i", "advance_mm": 5, "objects": [hook]},
            {"char": "fi", "advance_mm": 9, "objects": [column(1.0, -12.0), column(5.0, -9.0)]}]});
    doc.font = Some(serde_json::from_value(font).unwrap());
    doc
}
fn saved(doc: &Document, folder: &Path) -> (PathBuf, Vec<Warning>) {
    let file = folder.join("blocks.bbf");
    let warnings = plugin().write(doc, &file).unwrap();
    (file, warnings)
}
/// The same file with something changed in one of its parts.
fn changed(file: &Path, part: &str, change: impl Fn(&mut Value)) -> PathBuf {
    let bytes = std::fs::read(file).unwrap();
    let all: Vec<(String, Vec<u8>)> = zip::names(&bytes).unwrap().into_iter().map(|n| {
        let mut data = zip::entry(&bytes, &n).unwrap();
        if n == part {
            let mut v = serde_json::from_slice(&data).unwrap();
            change(&mut v);
            data = v.to_string().into_bytes();
        }
        (n, data)
    }).collect();
    let new = file.with_file_name("changed.bbf");
    std::fs::write(&new, zip::pack_all(&all)).unwrap();
    new
}

#[test]
fn letters_widths_sizes_and_pairs_come_back() {
    let d = tempfile::tempdir().unwrap();
    let (file, _) = saved(&font(), d.path());
    let doc = plugin().read(&file).unwrap();
    assert_eq!(codes(&doc.warnings), Vec::<&str>::new());
    let f = doc.font.as_ref().unwrap();
    let near = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 0.02, "{a:?} is not {b}");
    assert_eq!((f.name.as_str(), f.license.as_deref(), f.direction), ("Blocks", Some("CC0-1.0"), None));
    for (a, b) in [(Some(f.height_mm), 14.0), (f.min_height_mm, 7.0), (f.max_height_mm, 70.0), (f.line_mm, 24.0), (f.space_mm, 5.0)] {
        near(a, b);
    }
    let letters: Vec<(&str, usize)> = f.glyphs.iter().map(|g| (g.char.as_str(), g.objects.len())).collect();
    assert_eq!(letters, [("H", 2), ("I", 1), ("I", 1), ("f", 1), ("fi", 2), ("i", 1)]);
    near(f.glyphs[2].from_height_mm, 35.0);
    assert_eq!((f.glyphs[2].objects[0].kind, f.glyphs[5].objects[0].kind), (ObjectKind::Fill, ObjectKind::Run));
    for (g, advance) in f.glyphs.iter().zip([14.0, 6.0, 6.0, 5.0, 9.0, 5.0]) {
        near(Some(g.advance_mm), advance);
    }
    let pairs: Vec<(&str, &str)> = f.kerning.iter().map(|k| (k.left.as_str(), k.right.as_str())).collect();
    assert_eq!(pairs, [("H", "I"), ("I", " ")]);
    near(Some(f.kerning[0].mm), -1.5);
    near(Some(f.kerning[1].mm), 0.5);
}

#[test]
fn nothing_changes_on_the_way_back() {
    let d = tempfile::tempdir().unwrap();
    let (file, _) = saved(&font(), d.path());
    let again = d.path().join("again");
    std::fs::create_dir(&again).unwrap();
    assert_eq!(kit::round_trip(&plugin(), &file, &again).unwrap().failed, Vec::<String>::new());
}

#[test]
fn large_words_take_the_shapes_for_large_sizes() {
    let d = tempfile::tempdir().unwrap();
    let doc = plugin().read(&saved(&font(), d.path()).0).unwrap();
    let kind = |height| set_text(&doc, "I", Some(height)).unwrap().walk()[1].kind;
    assert_eq!((kind(14.0), kind(50.0)), (ObjectKind::Satin, ObjectKind::Fill));
}

#[test]
fn the_license_stays_with_the_font() {
    let d = tempfile::tempdir().unwrap();
    let (file, _) = saved(&font(), d.path());
    let license = json!({"id": "OFL-1.1", "sourceAttribution": "Copyright A. Drawer", "digitizer": "B. Stitcher", "redistributable": true});
    let file = changed(&file, "font.json", |v| v["license"] = license.clone());
    let doc = plugin().read(&file).unwrap();
    assert_eq!(codes(&doc.warnings), Vec::<&str>::new());
    assert_eq!(doc.font.as_ref().unwrap().license.as_deref(), Some("OFL-1.1; Copyright A. Drawer; digitized by B. Stitcher"));
    let again = std::fs::read(saved(&doc, d.path()).0).unwrap();
    let info: Value = serde_json::from_slice(&zip::entry(&again, "font.json").unwrap()).unwrap();
    assert_eq!(info["license"], license);
}

#[test]
fn an_unknown_license_is_not_a_no_from_its_maker() {
    for (license, free) in [("SIL Open Font License v1.1", true), ("OFL-1.1", true), ("Personal use only", false), ("Not under the OFL", false)] {
        let mut doc = font();
        doc.font.as_mut().unwrap().license = Some(license.into());
        let d = tempfile::tempdir().unwrap();
        let (file, _) = saved(&doc, d.path());
        let info: Value = serde_json::from_slice(&zip::entry(&std::fs::read(&file).unwrap(), "font.json").unwrap()).unwrap();
        assert_eq!(info["license"]["redistributable"], free, "{license}");
        let said: Vec<String> = plugin().read(&file).unwrap().warnings.iter().map(|w| w.message.clone()).collect();
        assert_eq!(said.is_empty(), free, "{license}: {said:?}");
        assert!(said.iter().all(|t| t.contains("ask its maker")), "{said:?}");
        let file = changed(&file, "font.json", |v| v["provenance"]["tool"] = "Another program".into());
        let said = plugin().read(&file).unwrap().warnings;
        assert!(free || said[0].message.contains("doesn't allow"), "{said:?}");
    }
}

#[test]
fn hebrew_runs_to_the_left() {
    let mut doc = font();
    let f = doc.font.as_mut().unwrap();
    f.glyphs.retain(|g| g.from_height_mm.is_none() && g.char.len() == 1);
    f.kerning.clear();
    for (g, c) in f.glyphs.iter_mut().zip(["א", "ב", "ג", "ד"]) {
        g.char = c.into();
    }
    let d = tempfile::tempdir().unwrap();
    assert_eq!(plugin().read(&saved(&doc, d.path()).0).unwrap().font.unwrap().direction, Some(Direction::Rtl));
}

#[test]
fn a_file_that_is_not_right_says_what_is_wrong() {
    let d = tempfile::tempdir().unwrap();
    let (file, _) = saved(&font(), d.path());
    let says = |file: &Path, what: &str| {
        let e = plugin().read(file).unwrap_err().to_string();
        assert!(e.contains(what), "{e}");
    };
    says(&changed(&file, "font.json", |v| v["formatVersion"] = "2.0.0".into()), "version \"2.0.0\"");
    says(&changed(&file, "font.json", |v| v["source"] = "other.ttf".into()), "other.ttf");
    says(&changed(&file, "font.json", |v| v["instances"] = json!([])), "no letters");
    let bytes = std::fs::read(&file).unwrap();
    let cut = d.path().join("cut.bbf");
    for n in (0..bytes.len()).step_by(bytes.len() / 40) {
        std::fs::write(&cut, &bytes[..n]).unwrap();
        let e = plugin().read(&cut).unwrap_err().to_string();
        assert!(!e.contains("panicked"), "{n}: {e}");
    }
}

#[test]
fn fonts_and_designs_have_their_own_ending() {
    let d = tempfile::tempdir().unwrap();
    assert!(plugin().write(&font(), &d.path().join("a.vemb")).is_err());
    assert!(plugin().write(&Document::design("test"), &d.path().join("a.bbf")).is_err());
}
