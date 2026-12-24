//! Ink/Stitch fonts, with a small font made for this project: capitals 20 mm high, drawn in half millimeters.
use restitcher_core::{kit, plugin::Plugin};
use embroidery_intent::*;
use std::path::{Path, PathBuf};

fn plugin() -> Plugin {
    Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-inkstitch"))).unwrap()
}
fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/synthetic/font/font.json")
}
fn left_edge(o: &Object) -> f64 {
    let d = &o.rails.as_ref().unwrap()[0];
    d[2..].split(',').next().unwrap().parse().unwrap()
}

#[test]
fn reads_letters_widths_and_kerning() {
    let doc = plugin().read(&sample()).unwrap();
    assert_eq!(doc.warnings, []);
    let f = doc.font.unwrap();
    assert_eq!((f.height_mm, f.min_height_mm, f.max_height_mm, f.space_mm, f.line_mm), (20.0, Some(10.0), Some(40.0), Some(8.0), Some(30.0)));
    let letters: Vec<(&str, Option<&str>, f64)> = f.glyphs.iter().map(|g| (g.char.as_str(), g.variant.as_deref(), g.advance_mm)).collect();
    // No width in the file means the width of the letter itself, here a 3 mm dot.
    assert_eq!(letters, [("H", None, 17.0), ("I", None, 7.0), (".", None, 3.0), ("ب", Some("fina"), 16.0)]);

    // The page is in half millimeters, the origin is on the baseline (of two guides, the one at the feet), and x starts at the page edge.
    let h = &f.glyphs[0].objects[0];
    assert_eq!(h.rails.as_ref().unwrap()[0], "M 2,-20 L 2,0");
    assert_eq!(h.rungs, [[[2.0, -15.0], [5.0, -15.0]], [[2.0, -5.0], [5.0, -5.0]]]);
    assert_eq!(left_edge(&f.glyphs[1].objects[0]), 2.0);
    // Satins in files from before version 3 don't move their ends to the neighbor.
    assert_eq!(h.ext["inkstitch"]["start_at_nearest_point"], "False");

    let kerning: Vec<(&str, &str, f64)> = f.kerning.iter().map(|k| (k.left.as_str(), k.right.as_str(), k.mm)).collect();
    assert_eq!(kerning, [(" ", "H", 0.5), ("H", "I", -1.5), ("I", " ", -0.5)]);
}

#[test]
fn nothing_changes_on_the_way_back() {
    let d = tempfile::tempdir().unwrap();
    let out = kit::round_trip(&plugin(), &sample(), d.path()).unwrap();
    assert_eq!(out.failed, Vec::<String>::new());
}

#[test]
fn words_land_where_the_numbers_say() {
    let font = plugin().read(&sample()).unwrap();
    let words = set_text(&font, "HI H", Some(10.0)).unwrap();
    let o = words.objects.unwrap().remove(0).objects.unwrap();
    // Half size: H at 0, I after 17 - 1.5, H after another 7, a space of 8 and the pairs with the space (-0.5 and +0.5).
    let first: Vec<f64> = [0, 3, 4].iter().map(|i| left_edge(&o[*i])).collect();
    assert_eq!(first, [1.0, 7.75 + 1.0, 7.75 + 3.5 + 4.0 + 1.0]);
}

#[test]
fn rails_that_are_only_told_apart_by_their_rungs() {
    // Rungs that end exactly on a rail, a stray dot, and a satin that comes to a point.
    let d = tempfile::tempdir().unwrap();
    let head = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkstitch=\"http://inkstitch.org/namespace\" width=\"50mm\" height=\"50mm\" viewBox=\"0 0 50 50\">";
    let path = |id: &str, p: &str| format!("<path id=\"{id}\" style=\"fill:none;stroke:#000\" inkstitch:satin_column=\"True\" d=\"{p}\"/>");
    let ladder = path("ladder", "M 0,5 L 3,5 M 0,0 L 0,20 M 3,0 L 3,20 M 0,15 L 3,15 M 1,1 L 1,1");
    let point = path("point", "M 10,0 L 20,0 M 10,0 L 20,6 M 18,-1 L 17,7 M 14,-1 L 13,5");
    let file = d.path().join("a.svg");
    std::fs::write(&file, format!("{head}{ladder}{point}</svg>")).unwrap();
    let o = plugin().read(&file).unwrap().objects.unwrap();
    assert_eq!((o[0].rails.as_ref().unwrap()[0].as_str(), o[0].rungs.len()), ("M 0,0 L 0,20", 2));
    assert_eq!((o[1].rails.as_ref().unwrap()[1].as_str(), o[1].rungs.len()), ("M 10,0 L 20,6", 2));
}

#[test]
fn a_folder_without_drawings_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("font.json");
    std::fs::write(&file, "{\"name\":\"x\",\"size\":20}").unwrap();
    assert!(plugin().read(&file).unwrap_err().to_string().contains("no drawings"));
}

#[test]
fn the_later_drawing_of_a_letter_counts() {
    let d = tempfile::tempdir().unwrap();
    let from = sample().parent().unwrap().to_path_buf();
    std::fs::create_dir(d.path().join("ltr")).unwrap();
    std::fs::copy(from.join("font.json"), d.path().join("font.json")).unwrap();
    let drawing = std::fs::read_to_string(from.join("ltr.svg")).unwrap();
    std::fs::write(d.path().join("ltr/a.svg"), &drawing).unwrap();
    let only_h = drawing.replace("GlyphLayer-I", "Other-I").replace("GlyphLayer-.", "Other-.").replace("GlyphLayer-\u{628}", "Other-b");
    std::fs::write(d.path().join("ltr/b.svg"), only_h.replace("#205090", "#902050")).unwrap();
    let doc = plugin().read(&d.path().join("font.json")).unwrap();
    assert_eq!(doc.warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["letter-twice"]);
    let f = doc.font.unwrap();
    assert_eq!(f.glyphs.len(), 4);
    assert_ne!(f.glyphs[0].objects[0].thread, f.glyphs[1].objects[0].thread, "H comes from the second drawing");
}

#[test]
fn a_font_says_in_which_order_its_colors_can_be_sewn() {
    let letter = |c: &str| format!("<g inkscape:groupmode=\"layer\" inkscape:label=\"GlyphLayer-{c}\"><path style=\"fill:#ff0000\" inkstitch:color_sort_index=\"1\" d=\"M 0,0 H 5 V 10 H 0 Z\"/>\
                                      <path style=\"fill:none;stroke:#0000ff\" inkstitch:color_sort_index=\"2\" d=\"M 0,0 L 5,10\"/></g>");
    let drawing = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkstitch=\"http://inkstitch.org/namespace\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" \
         width=\"50mm\" height=\"50mm\" viewBox=\"0 0 50 50\">{}{}</svg>", letter("H"), letter("I"));
    for (sortable, colors) in [(true, ["t1", "t1", "t2", "t2"]), (false, ["t1", "t2", "t1", "t2"])] {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("ltr.svg"), &drawing).unwrap();
        let file = d.path().join("font.json");
        std::fs::write(&file, format!("{{\"name\": \"Two\", \"size\": 10, \"min_scale\": 1, \"max_scale\": 2, \"leading\": 50, \"horiz_adv_x_space\": 20, \"sortable\": {sortable}}}")).unwrap();
        let font = plugin().read(&file).unwrap();
        let word = set_text(&font, "HI", None).unwrap().objects.unwrap().remove(0).objects.unwrap();
        assert_eq!(word.iter().map(|o| o.thread.as_deref().unwrap()).collect::<Vec<_>>(), colors);
        assert_eq!(kit::round_trip(&plugin(), &file, d.path()).unwrap().failed, Vec::<String>::new());
        let mut bare = font.clone(); // from another program: no Ink/Stitch settings to fall back on
        bare.ext.clear();
        let out = d.path().join("out");
        std::fs::create_dir(&out).unwrap();
        plugin().write(&bare, &out.join("font.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(out.join("font.json")).unwrap()).unwrap();
        assert_eq!(json["sortable"], sortable);
    }
}
