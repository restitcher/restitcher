//! The ZigZag plugin, run as a plugin.
use embroidery_intent::*;
use restitcher_core::{choose, convert, kit, plugin::Plugin, Allow};
use std::path::{Path, PathBuf};

fn plugin() -> Plugin {
    Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-zigzag"))).unwrap()
}
fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/synthetic/shapes.zigzag.svg")
}
fn intent() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/synthetic/shapes.intent.json")
}
/// Reads a drawing of 50 by 50 mm.
fn read(body: &str) -> Document {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.svg");
    std::fs::write(&file, format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"50mm\" height=\"50mm\" viewBox=\"0 0 50 50\">{body}</svg>")).unwrap();
    plugin().read(&file).unwrap()
}
fn list(o: &Object) -> &[Underlay] {
    let Some(Underlays::List(l)) = &o.underlay else { panic!("{:?}", o.underlay) };
    l
}
fn spacing(o: &Object) -> Option<f64> {
    o.stitch.as_ref()?.spacing_mm.as_ref()?.value()
}

#[test]
fn reads_shapes_and_settings() {
    let doc = plugin().read(&sample()).unwrap();
    assert_eq!(doc.warnings, []);
    assert_eq!((doc.fabric.as_deref(), doc.hoop_mm), (Some("knit"), Some([130.0, 180.0])));
    let o = doc.objects.unwrap();
    let ids: Vec<&str> = o.iter().map(|o| o.id.as_str()).collect();
    // Not the order of the drawing: ZigZag stays with a color as long as it can (its own list of colors for this file agrees).
    assert_eq!(ids, ["plate", "patch", "leaf", "stem", "ring", "bow", "vein", "dots", "rings"]);
    let [plate, patch, leaf, stem, ring, bow, vein, dots, rings] = o.as_slice() else { panic!() };

    // The group gives the angle (clockwise there), the shape the rest, the fabric what nobody says.
    let s = plate.stitch.as_ref().unwrap();
    assert_eq!((s.angle_deg, spacing(plate), s.pull_mm), (Some(-30.0), Some(0.4), Some([0.3; 2])));
    assert_eq!((plate.group.as_deref(), plate.areas[0].holes.len()), (Some("Ground"), 1));
    assert!(plate.areas[0].outline.starts_with("M 2,2 L 38,2"));
    let kinds: Vec<_> = list(plate).iter().map(|u| (u.kind, u.angle_deg)).collect();
    assert_eq!(kinds, [(UnderlayKind::Edge, None), (UnderlayKind::Rows, Some(-90.0))]);
    assert_eq!((list(patch).len(), doc.palette[1].hex.as_str()), (0, "#2e8b57"));

    assert_eq!((ring.after, ring.outline.as_ref().unwrap().holes.len()), (Some(After::Trim), 1));
    assert_eq!(leaf.rungs, [[[52.5, 22.5], [55.0, 37.5]], [[65.0, 22.5], [63.0, 37.5]]]);
    assert!(leaf.stitch.as_ref().unwrap().spacing_mm.as_ref().unwrap().is_auto());

    // The second side is drawn the other way round and is turned; the line across is told apart from both.
    assert!(bow.rails.as_ref().unwrap().iter().all(|r| r.starts_with("M 2,45 C") || r.starts_with("M 4,40 C")), "{:?}", bow.rails);
    assert_eq!(bow.rungs.len(), 1);
    // A line as wide as the stitches; 2.5 mm is no longer narrow.
    assert_eq!((stem.width_mm, spacing(stem)), (Some(2.5), Some(0.38)));
    assert_eq!((vein.stitch.as_ref().unwrap().repeats, dots.points.len(), dots.after), (Some(3), 4, Some(After::Stop)));
    assert_eq!(rings.stitch.as_ref().unwrap().rows, Some(Rows::Rings));
}

#[test]
fn nothing_changes_on_the_way_back() {
    let d = tempfile::tempdir().unwrap();
    let out = kit::round_trip(&plugin(), &sample(), d.path()).unwrap();
    assert_eq!(out.failed, Vec::<String>::new());
}

#[test]
fn what_other_programs_say_is_kept_or_announced() {
    let d = tempfile::tempdir().unwrap();
    let doc = parse(&std::fs::read_to_string(intent()).unwrap()).unwrap();
    let file = d.path().join("a.zigzag.svg");
    let warnings = plugin().write(&doc, &file).unwrap();
    let back = plugin().read(&file).unwrap();
    let mut found = vec![];
    let value = |d: &Document| serde_json::to_value(&d.objects).unwrap();
    kit::compare(&value(&doc), &value(&back), "/objects", &mut found);
    let known: Vec<&str> = warnings.iter().filter_map(|w| w.object.as_deref()).collect();
    let before = doc.objects.unwrap();
    let silent: Vec<&String> = found
        .iter()
        .filter(|f| {
            let i: usize = f.split('/').nth(2).unwrap().parse().unwrap();
            // "Not said" becomes what ZigZag does then, and "nothing" is not said. Lines across end on the sides now. Short stitches in
            // tight curves are ZigZag's own. The word "run" can't be a name there. Rows at 120 degrees are the same as at -60.
            let fine = [": null became", "pull_percent: [0.0,0.0]", "/rungs/", "short_stitch_inset", "/id: \"run\"", "120.0 became -60.0"];
            !known.contains(&before[i].id.as_str()) && !fine.iter().any(|t| f.contains(t))
        })
        .collect();
    assert!(silent.is_empty(), "{silent:#?}\n{warnings:#?}");
}

/// Ink/Stitch and ZigZag both save drawings as .svg.
#[test]
fn tells_its_own_drawings_from_others() {
    let d = tempfile::tempdir().unwrap();
    let ours = plugin();
    let other = {
        let mut p = ours.clone();
        p.info.id = "other".into();
        p.info.recognizes = false;
        p.info.extensions = vec![".svg".into()];
        p
    };
    let all = [other, ours];
    let pick = |name: &str, text: &str, reading| {
        let file = d.path().join(name);
        std::fs::write(&file, text).unwrap();
        choose(&all, &file, None, reading).unwrap().info.id.clone()
    };
    let svg = |inside: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:x=\"http://example.org/\" {inside}</svg>");
    assert_eq!(pick("a.svg", &svg("data-zigzag=\"fabric=knit\"><path d=\"M0 0\"/>"), true), "zigzag");
    assert_eq!(pick("b.svg", &svg("><path id=\"leaf_satin_s=0.4\" d=\"M0 0\"/>"), true), "zigzag");
    assert_eq!(pick("c.svg", &svg("><path id=\"leaf\" d=\"M0 0\"/>"), true), "other");
    // Ids can say anything; a drawing with Ink/Stitch's own settings is Ink/Stitch's.
    let ink = svg("xmlns:inkstitch=\"http://inkstitch.org/namespace\"><path id=\"leaf_satin\" inkstitch:satin_column=\"true\" d=\"M0 0\"/>");
    assert_eq!(pick("d.svg", &ink, true), "other");
    assert_eq!(pick("e.svg", "", false), "other");
    assert_eq!(pick("e.zigzag.svg", "", false), "zigzag");
}

#[test]
fn outlines_have_settings_of_their_own() {
    let o = read("<path id=\"sun_fill_s=0.3_stroke.run_stroke.r=2\" fill=\"#ff0000\" stroke=\"#0000ff\" stroke-width=\"3\" d=\"M1 1H9V9H1Z\"/>").objects.unwrap();
    assert_eq!(o.iter().map(|o| (o.kind, o.id.as_str())).collect::<Vec<_>>(), [(ObjectKind::Fill, "sun"), (ObjectKind::Run, "sun-2")]);
    assert_eq!(o[1].stitch.as_ref().unwrap().repeats, Some(2));
    // Without a word for it: a satin as wide as the line, or a running stitch if it is thinner than 1 mm.
    let o = read("<path fill=\"none\" stroke=\"#00f\" stroke-width=\"3\" d=\"M1 1H9\"/><path fill=\"none\" stroke=\"#00f\" stroke-width=\".9\" d=\"M1 1H9\"/>").objects.unwrap();
    assert_eq!(o.iter().map(|o| o.kind).collect::<Vec<_>>(), [ObjectKind::Satin, ObjectKind::Run]);
}

#[test]
fn numbers_set_the_order() {
    let doc = read("<g fill=\"red\"><path id=\"a_o=2\" d=\"M1 1H9V9Z\"/><path id=\"b\" d=\"M1 1H9V9Z\"/><path id=\"c_o=1_skip\" d=\"M1 1H9V9Z\"/><path id=\"d_o=1\" d=\"M1 1H9V9Z\"/></g>");
    assert_eq!(doc.objects.unwrap().iter().map(|o| o.id.clone()).collect::<Vec<_>>(), ["d", "a", "b"]);
    assert_eq!(doc.warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["not-sewn", "overlaps-cut"]);
}

/// What another shape covers isn't sewn, but the drawing keeps the whole shape for ZigZag.
#[test]
fn two_threads_that_look_the_same_are_still_changed() {
    let run = |id: &str, t: &str| serde_json::json!({"id": id, "type": "run", "thread": t, "path": "M 1,1 L 9,1", "after": "auto"});
    let doc = serde_json::json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
        "palette": [{"id": "a", "hex": "#c0b085"}, {"id": "b", "hex": "#c0b085"}, {"id": "c", "hex": "#112233"}],
        "objects": [run("o1", "a"), run("o2", "b"), run("o3", "c")]});
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.svg");
    plugin().write(&parse(&doc.to_string()).unwrap(), &file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap().matches("stop").count(), 1);
}

#[test]
fn covered_parts_are_cut_away_as_in_zigzag() {
    let body = "<path id=\"plate\" fill=\"#112233\" d=\"M1 1H31V31H1Z\"/><path id=\"dot\" fill=\"#e07a2f\" d=\"M11 11H21V21H11Z\"/>";
    let doc = read(body);
    let plate = &doc.objects.as_ref().unwrap()[0];
    assert_eq!((plate.areas.len(), plate.areas[0].holes.len()), (1, 1));
    assert!(plate.areas[0].holes[0].contains("11.5,11.5")); // half a millimetre stays underneath
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.zigzag.svg");
    plugin().write(&doc, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("11.5") && !text.contains("whole"), "{text}");
    assert_eq!(plugin().read(&file).unwrap().objects, doc.objects);
    // Switched off there: nothing is cut.
    let all = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40mm\" height=\"40mm\" viewBox=\"0 0 40 40\" data-zigzag=\"fabric=standard overlaps=0\">";
    std::fs::write(&file, format!("{all}{body}</svg>")).unwrap();
    assert!(plugin().read(&file).unwrap().objects.unwrap()[0].areas[0].holes.is_empty());
}

#[test]
fn a_color_is_sewn_in_one_go_where_nothing_is_in_between() {
    let square = |id: &str, color: &str, x: u32| format!("<path id=\"{id}\" fill=\"{color}\" d=\"M{x} 1h8v8h-8Z\"/>");
    let order = |s: [String; 3]| read(&s.concat()).objects.unwrap().iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    assert_eq!(order([square("a", "red", 1), square("b", "blue", 11), square("c", "red", 21)]), ["a", "c", "b"]);
    // c lies on b, so it has to wait
    assert_eq!(order([square("a", "red", 1), square("b", "blue", 11), square("c", "red", 15)]), ["a", "b", "c"]);
    assert_eq!(order([square("a", "red", 1), square("b_stop", "blue", 11), square("c", "red", 21)]), ["a", "b", "c"]);
}

#[test]
fn applique_becomes_ordinary_objects_with_stops() {
    let o = read("<path id=\"star_applique_w=4\" fill=\"red\" d=\"M1 1H19V19H1Z\"/>").objects.unwrap();
    let all: Vec<_> = o.iter().map(|o| (o.kind, o.width_mm, o.after)).collect();
    use ObjectKind::*;
    assert_eq!(all, [(Run, None, Some(After::Stop)), (Satin, Some(1.2), Some(After::Stop)), (Satin, Some(4.0), Some(After::Auto))]);
}

#[test]
fn what_cant_be_read_is_said() {
    let doc = read("<text id=\"t\">Hello</text><image id=\"i\"/><path id=\"p_cross_cell=2\" fill=\"red\" d=\"M1 1H9V9Z\"/>");
    assert_eq!(doc.warnings.iter().map(|w| w.severity).collect::<Vec<_>>(), [Severity::Lost, Severity::Lost, Severity::Changed]);
    let o = &doc.objects.unwrap()[0];
    assert_eq!((o.kind, &o.ext["zigzag"]["kind"], &o.ext["zigzag"]["cell"]), (ObjectKind::Fill, &"cross".into(), &"2".into()));
}

#[test]
fn lines_across_on_the_edge() {
    let guides = "{&quot;version&quot;:1,&quot;invalid&quot;:false,&quot;reverse&quot;:false,&quot;angles&quot;:[[1,0,0.25,2,0.5]],&quot;slices&quot;:[]}";
    let o = read(&format!("<path id=\"bar_satin\" transform=\"translate(1 0)\" fill=\"red\" data-zigzag-satin=\"{guides}\" d=\"M0 0H20V4H0Z\"/>")).objects.unwrap();
    assert_eq!(o[0].rungs, [[[6.0, 0.0], [11.0, 4.0]]]);
}

#[test]
fn a_bean_stitch_becomes_passes() {
    let d = tempfile::tempdir().unwrap();
    let mut doc = read("<path id=\"photo-leaf\" fill=\"none\" stroke=\"#00f\" stroke-width=\".3\" d=\"M1 1H9\"/>");
    let o = &mut doc.objects.as_mut().unwrap()[0];
    o.id = "photo".into();
    o.stitch.as_mut().unwrap().bean = Some(1);
    let file = d.path().join("a.zigzag.svg");
    assert_eq!(plugin().write(&doc, &file).unwrap()[0].code, "bean-became-passes");
    let back = plugin().read(&file).unwrap().objects.unwrap();
    // "photo" would be a stitch type.
    assert_eq!((back[0].kind, back[0].id.as_str(), back[0].stitch.as_ref().unwrap().repeats), (ObjectKind::Run, "photo-", Some(3)));
}

#[test]
fn converts_through_the_core() {
    let d = tempfile::tempdir().unwrap();
    let p = plugin();
    let r = convert(&p, &sample(), &p, &d.path().join("b.zigzag.svg"), Allow::default()).unwrap();
    assert_eq!(r.objects.values().sum::<usize>(), 9);
}

/// ZigZag puts a design in the middle of the hoop, unless the drawing says where the middle is, in tenths of a millimetre.
#[test]
fn a_moved_design_stays_where_it_was_on_the_hoop() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.svg");
    let read = |said: &str| {
        let shape = r##"<path id="a_fill" fill="#cc0000" d="M10 10H20V20H10Z"/>"##;
        std::fs::write(&file, format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"50mm\" height=\"50mm\" viewBox=\"0 0 50 50\" data-zigzag=\"fabric=knit\" {said}>{shape}</svg>")).unwrap();
        plugin().read(&file).unwrap()
    };
    assert_eq!(read("").hoop_center, None);
    assert_eq!(read("data-zigzag-hoop-origin=\"150 150\"").hoop_center, None, "that is the middle of the design");
    assert_eq!(read("data-zigzag-hoop-origin=\"nonsense\"").hoop_center, None);
    assert_eq!(read("data-zigzag-hoop-origin=\"true\"").hoop_center, Some([0.0, 0.0]));
    let doc = read("data-zigzag-hoop-origin=\"-50 200\"");
    assert_eq!(doc.hoop_center, Some([-5.0, 20.0]));
    let out = d.path().join("out.svg");
    plugin().write(&doc, &out).unwrap();
    assert!(std::fs::read_to_string(&out).unwrap().contains("data-zigzag-hoop-origin=\"-50 200\""));
    assert_eq!(plugin().read(&out).unwrap().hoop_center, doc.hoop_center);
}

/// Writes a satin with these sides and returns the words in its `id`, its path, and what was said about it.
fn satin(rails: [&str; 2], rungs: &[[Point; 2]], more: serde_json::Value) -> (String, String, Vec<String>) {
    let mut o = serde_json::json!({"id": "x", "type": "satin", "rails": rails, "rungs": rungs, "stitch": {"spacing_mm": 0.4}});
    o.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let mut doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(intent()).unwrap()).unwrap();
    o["thread"] = doc["objects"][0]["thread"].clone();
    doc["objects"] = serde_json::json!([o]);
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.zigzag.svg");
    let said = plugin().write(&parse(&doc.to_string()).unwrap(), &file).unwrap();
    let text = std::fs::read_to_string(file).unwrap();
    let after = |k: &str| text.split(k).nth(1).unwrap().split('"').next().unwrap().to_string();
    (after(" id=\"") + "_", after(" d=\""), said.into_iter().map(|w| w.code).collect())
}
fn word(words: &str, key: &str) -> Option<f64> {
    words.split('_').find_map(|w| w.strip_prefix(key)?.strip_prefix('=')?.parse().ok())
}

/// ZigZag leaves out a rung that ends on a side.
#[test]
fn rungs_go_past_the_sides() {
    let (_, d, _) = satin(["M 0,0 L 20,0", "M 0,4 L 20,4"], &[[[5.0, 0.0], [8.0, 4.0]], [[15.0, 0.0], [12.0, 4.0]]], serde_json::json!({}));
    assert!(d.ends_with("M 4.94,-0.08 L 8.06,4.08 M 15.06,-0.08 L 11.94,4.08"), "{d}");
}

/// It measures the spacing along the longer side. We count at a right angle to the stitches.
#[test]
fn the_spacing_is_measured_the_way_zigzag_does() {
    let spacing = |rails: [&str; 2]| {
        let (words, d, said) = satin(rails, &[], serde_json::json!({}));
        assert_eq!(said, Vec::<String>::new());
        let back = read(&format!("<path id=\"x{}\" fill=\"none\" stroke=\"red\" d=\"{d}\"/>", words.trim_start_matches('x').trim_end_matches('_'))).objects.unwrap();
        assert!((self::spacing(&back[0]).unwrap() - 0.4).abs() < 1e-3, "{:?}", back[0].stitch);
        word(&words, "s").unwrap()
    };
    assert_eq!(spacing(["M 0,0 L 20,0", "M 0,4 L 20,4"]), 0.4);
    // All stitches at 45 degrees.
    let slanted = spacing(["M 0,0 L 20,0", "M 4,4 L 24,4"]);
    assert!((0.55..0.58).contains(&slanted), "{slanted}");
    let teeth: Vec<String> = (0..=80).map(|i| format!("{},{}", f64::from(i) * 0.25, i % 2)).collect();
    let jagged = spacing([&format!("M {}", teeth.join(" L ")), "M 0,5 L 20,5"]);
    assert!((1.2..1.8).contains(&jagged), "{jagged}"); // 82 mm of teeth on 20 mm
    // Nothing chosen: then only if it matters.
    let auto = serde_json::json!({"stitch": {}});
    let (words, _, said) = satin(["M 0,0 L 20,0", "M 4,4 L 24,4"], &[], serde_json::json!({"stitch": {"spacing_mm": {"auto": true}}}));
    assert!(word(&words, "s").is_some());
    assert_eq!(said, ["spacing-changed"]);
    let (words, _, said) = satin(["M 0,0 L 20,0", "M 0,4 L 20,4"], &[], auto);
    assert_eq!((word(&words, "s"), said.len()), (None, 0));
}

/// There the zigzag under a satin is sewn once, and the distance is from one side to the other.
#[test]
fn as_much_underlay_as_before() {
    let under = |list: serde_json::Value| satin(["M 0,0 L 20,0", "M 0,6 L 20,6"], &[], serde_json::json!({"underlay": list}));
    let (words, _, said) = under(serde_json::json!([{"type": "zigzag", "spacing_mm": 5.0, "repeats": 2}]));
    assert_eq!((word(&words, "us"), words.contains("_ul=zigzag_"), said.len()), (Some(1.25), true, 0), "{words} {said:?}");
    // What is usual under a satin this wide. But ZigZag measures the width in another way.
    assert!(under(serde_json::json!([{"type": "edge"}, {"type": "zigzag"}])).0.contains("_ul=contour+zigzag_"));
    let o = read("<path id=\"x_satin_rails=1+2_ul=zigzag_us=1.25_ss=0_st=0.25\" fill=\"none\" stroke=\"red\" d=\"M0 0H20M0 6H20\"/>").objects.unwrap();
    let u = &list(&o[0])[0];
    assert_eq!((u.spacing_mm.as_ref().and_then(Size::value), u.repeats), (Some(2.5), Some(1)));
    assert_eq!((o[0].stitch.as_ref().unwrap().short_stitch_inset, o[0].entry), (Some(0.0), Some([5.0, 0.0])));
}

#[test]
fn a_satin_starts_and_ends_where_it_should() {
    let (words, _, said) = satin(["M 0,0 L 20,0", "M 0,4 L 20,4"], &[], serde_json::json!({"entry": [5.0, 4.0], "exit": [15.0, 2.0], "stitch": {"spacing_mm": 0.4, "short_stitch_inset": 0.0}}));
    assert_eq!((word(&words, "st"), word(&words, "en"), word(&words, "ss"), said.len()), (Some(0.25), Some(0.75), Some(0.0), 0), "{words} {said:?}");
}

/// It takes no more pull compensation than a tenth of the width, so the sides move for the rest.
#[test]
fn more_pull_than_zigzag_takes() {
    let pull = |mm: f64| satin(["M 0,0 L 20,0", "M 0,2 L 20,2"], &[], serde_json::json!({"stitch": {"spacing_mm": 0.4, "pull_mm": [mm, mm]}}));
    let (_, d, said) = pull(0.15);
    assert!(d.contains("M 0,2") && said.is_empty(), "{d} {said:?}");
    let (_, d, said) = pull(0.5);
    let sides: Vec<f64> = d.split(['M', 'L']).filter_map(|p| p.split(',').nth(1)?.trim().parse().ok()).collect();
    assert_eq!((sides.iter().copied().fold(9.0, f64::min), sides.iter().copied().fold(-9.0, f64::max)), (-0.25, 2.25), "{d}");
    assert_eq!(said, ["sides-moved"]);
}

/// What another program comes to by itself is not what ZigZag would.
#[test]
fn automatic_settings_of_another_program() {
    let auto = |wide: f64, size: serde_json::Value| {
        satin(["M 0,0 L 20,0", &format!("M 0,{wide} L 20,{wide}")], &[], serde_json::json!({"stitch": {"spacing_mm": size}, "underlay": "auto"}))
    };
    let (words, _, said) = auto(3.0, serde_json::json!({"auto": true, "value": 0.8, "scale": 2.0}));
    assert_eq!((word(&words, "s"), said.as_slice()), (Some(0.8), &["auto-became-fixed".to_string()][..]), "{words}");
    let (words, _, said) = auto(3.0, serde_json::json!({"auto": true, "value": 0.41}));
    assert_eq!((word(&words, "s"), words.contains("_ul="), said.len()), (None, false, 0), "{words}");
    // Under a narrow one ZigZag sews nothing by itself.
    let (words, _, said) = auto(1.2, serde_json::json!({"auto": true}));
    assert!(words.contains("_ul=center_") && said == ["auto-became-fixed"], "{words} {said:?}");
}

/// Rows that spread out: as many as before, and the same again on the way back.
#[test]
fn a_fill_that_opens_up() {
    let fill = |from: f64, to: f64| {
        let mut doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(intent()).unwrap()).unwrap();
        doc["objects"] = serde_json::json!([{"id": "x", "type": "fill", "thread": doc["objects"][0]["thread"], "areas": [{"outline": "M 0,0 L 20,0 L 20,20 L 0,20 Z"}],
            "stitch": {"spacing_mm": from, "spacing_end_mm": to, "angle_deg": 0.0}, "underlay": [{"type": "edge"}]}]);
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("a.zigzag.svg");
        let said: Vec<String> = plugin().write(&parse(&doc.to_string()).unwrap(), &file).unwrap().into_iter().map(|w| w.code).collect();
        let text = std::fs::read_to_string(&file).unwrap();
        let words = text.split(" id=\"").nth(1).unwrap().split('"').next().unwrap().to_string() + "_";
        let s = plugin().read(&file).unwrap().objects.unwrap()[0].stitch.clone().unwrap();
        (words, said, s.spacing_mm.as_ref().and_then(Size::value).unwrap(), s.spacing_end_mm.unwrap())
    };
    let (words, said, from, to) = fill(0.3, 0.6);
    assert_eq!((word(&words, "s"), word(&words, "fade"), said.as_slice()), (Some(0.3), Some(61.0), &["spacing-changed".to_string()][..]), "{words}");
    assert!(words.contains("_fu=walk_") && from == 0.3 && (to - 0.6).abs() < 0.01, "{words} {from} {to}");
    let (words, _, from, to) = fill(0.6, 0.3);
    assert!(word(&words, "fade") == Some(-61.0) && (from - 0.6).abs() < 0.01 && to == 0.3, "{words} {from} {to}");
    // Never to bare cloth.
    assert_eq!(word(&fill(0.25, 5.0).0, "fade"), Some(90.0));
}

/// Two sides and the lines across, as ZigZag draws them.
fn sides_of(d: &str) -> Object {
    read(&format!("<path id=\"a_satin_rails=1+2_s=0.4\" d=\"{d}\" fill=\"none\" stroke=\"#aa2233\"/>")).objects.unwrap().remove(0)
}

/// The end of a ring that is open by a hair is as near to the start of the other side as to its end.
#[test]
fn the_sides_of_a_ring_run_the_same_way() {
    let o = sides_of("M 20,10 L 20,20 L 5,20 L 5,5 L 20,5 L 20,9.9 M 18,9.95 L 18,18 L 7,18 L 7,7 L 18,7 L 18,10.2 M 20.1,15 L 17.9,15 M 4.9,12 L 7.1,12");
    assert_eq!(paths_start(&o), [[20.0, 10.0], [18.0, 9.95]]);
    assert!(spacing(&o).unwrap() > 0.3, "{:?}", spacing(&o));
}
fn paths_start(o: &Object) -> Vec<[f64; 2]> {
    let first = |r: &String| { let n: Vec<f64> = r.split([' ', ',']).filter_map(|w| w.parse().ok()).collect(); [n[0], n[1]] };
    o.rails.as_ref().unwrap().iter().map(first).collect()
}

/// A line that goes on past its side also crosses the next turn of a spiral, which is closer.
#[test]
fn a_line_across_belongs_to_its_own_turn() {
    let o = sides_of("M 0,0 L 0,22 L 12,22 L 12,-7 L 2.05,-7 L 2.05,15 M 2,0 L 2,20 L 10,20 L 10,-5 L 4.05,-5 L 4.05,15 M -0.1,10 L 2.1,10 M 6,22.1 L 6,19.9 M 7,-7.1 L 7,-4.9");
    assert_eq!(o.rungs, [[[0.0, 10.0], [2.0, 10.0]], [[6.0, 22.0], [6.0, 20.0]], [[7.0, -7.0], [7.0, -5.0]]]);
}
