//! The Ink/Stitch plugin, run as a plugin.
use restitcher_core::{kit, plugin::Plugin};
use embroidery_intent::*;
use std::path::{Path, PathBuf};

fn plugin() -> Plugin {
    Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-inkstitch"))).unwrap()
}
fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/synthetic/shapes.svg")
}
fn svg(folder: &Path, body: &str) -> PathBuf {
    let file = folder.join("a.svg");
    let head = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkstitch=\"http://inkstitch.org/namespace\" width=\"50mm\" height=\"50mm\" viewBox=\"0 0 50 50\">";
    std::fs::write(&file, format!("{head}{body}</svg>")).unwrap();
    file
}

#[test]
fn reads_shapes_and_settings() {
    let doc = plugin().read(&sample()).unwrap();
    assert_eq!(doc.warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["random-width"]); // the arch
    let o = doc.objects.unwrap();
    let ids: Vec<&str> = o.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["ring", "wave", "arch", "stroke-satin", "box", "box-2"]);
    let [ring, wave, arch, line, boxed, _] = o.as_slice() else { panic!() };

    assert_eq!(ring.areas.len(), 1);
    assert_eq!(ring.areas[0].holes, ["M 13,17 L 31,17 L 31,28 L 13,28 Z"]);
    assert_eq!(ring.stitch.as_ref().unwrap().angle_deg, Some(30.0));
    assert_eq!(ring.entry, Some([4.0, 22.0]));
    let Some(Underlays::List(u)) = &ring.underlay else { panic!() };
    assert_eq!(u.iter().map(|u| u.angle_deg.unwrap()).collect::<Vec<_>>(), [75.0, 120.0]);

    assert_eq!(wave.after, Some(After::Trim));
    // The rungs are drawn first and in between, and are still told apart from the rails.
    assert!(arch.rails.as_ref().unwrap()[0].starts_with("M 48,42 C"));
    assert_eq!((arch.rungs.len(), arch.rungs[0]), (3, [[51.8091, 32.3195], [57.7103, 35.6916]]));
    assert_eq!(arch.stitch.as_ref().unwrap().pull_mm, Some([0.2, 0.1]));
    assert_eq!(arch.ext["inkstitch"]["random_width_increase_percent"], "5");
    assert_eq!(line.width_mm, Some(3.0));
    assert_eq!(boxed.underlay, Some(Underlays::List(vec![])));
}

#[test]
fn nothing_changes_on_the_way_back() {
    let d = tempfile::tempdir().unwrap();
    let out = kit::round_trip(&plugin(), &sample(), d.path()).unwrap();
    assert_eq!(out.failed, Vec::<String>::new());
}

#[test]
fn automatic_values_become_numbers_with_a_warning() {
    let d = tempfile::tempdir().unwrap();
    let mut doc = plugin().read(&sample()).unwrap();
    let auto = Size::Auto { auto: true, value: Some(0.41), scale: Some(0.9) };
    doc.objects.as_mut().unwrap()[2].stitch.as_mut().unwrap().spacing_mm = Some(auto);
    let file = d.path().join("b.svg");
    let w = plugin().write(&doc, &file).unwrap();
    assert_eq!((w.len(), w[0].code.as_str(), w[0].severity), (1, "auto-became-fixed", Severity::Changed));
    assert!(std::fs::read_to_string(file).unwrap().contains("zigzag_spacing_mm=\"0.41\""));
}

#[test]
fn says_what_it_leaves_out() {
    let d = tempfile::tempdir().unwrap();
    let body = "<text id=\"t\">Hi</text><path d=\"M 1,1 L 9,9\" fill=\"none\"/>\
                <path id=\"r\" fill=\"none\" stroke=\"red\" d=\"M 1,1 L 9,9\" inkstitch:running_stitch_length_mm=\"two\"/>";
    let doc = plugin().read(&svg(d.path(), body)).unwrap();
    let codes: Vec<&str> = doc.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["text-left-out", "no-thread", "bad-number"]);
    assert_eq!(doc.objects.unwrap()[0].stitch.as_ref().unwrap().length_mm, Some(Size::Fixed(2.5)));
}

#[test]
fn names_with_special_characters_and_broken_files() {
    let d = tempfile::tempdir().unwrap();
    let mut doc = plugin().read(&sample()).unwrap();
    doc.objects.as_mut().unwrap()[0].id = "a \"b\" <c> & d".into();
    let file = d.path().join("b.svg");
    plugin().write(&doc, &file).unwrap();
    assert_eq!(plugin().read(&file).unwrap().objects.unwrap()[0].id, "a \"b\" <c> & d");
    for bad in ["<svg", "<html/>", ""] {
        let file = d.path().join("bad.svg");
        std::fs::write(&file, bad).unwrap();
        assert!(plugin().read(&file).is_err());
    }
}

#[test]
fn two_threads_that_look_the_same_are_still_changed() {
    let d = tempfile::tempdir().unwrap();
    let run = |id: &str, t: &str| serde_json::json!({"id": id, "type": "run", "thread": t, "path": "M 1,1 L 9,1", "after": "auto"});
    let doc = serde_json::json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
        "palette": [{"id": "a", "hex": "#c0b085"}, {"id": "b", "hex": "#c0b085"}, {"id": "c", "hex": "#112233"}],
        "objects": [run("o1", "a"), run("o2", "b"), run("o3", "c")]});
    let text = doc.to_string();
    let file = d.path().join("a.svg");
    plugin().write(&parse(&text).unwrap(), &file).unwrap();
    let doc = plugin().read(&file).unwrap();
    assert_eq!(doc.objects.unwrap().iter().map(|o| o.after == Some(After::Stop)).collect::<Vec<_>>(), [true, false, false]);
}

/// Every number here was checked by sewing the same file with and without the setting in Ink/Stitch 3.
#[test]
fn finds_the_rails_when_rungs_stop_short() {
    let d = tempfile::tempdir().unwrap();
    // Three rungs end before the right rail. Only the last two cross both.
    let body = "<path id=\"s\" fill=\"none\" stroke=\"red\" inkstitch:satin_column=\"True\" d=\"M 1,1 L 1,9 M 3,1 L 3,9 \
                M 0.5,2 L 2.8,2 M 0.5,3 L 2.8,3 M 0.5,4 L 2.8,4 M 0.5,7 L 3.5,7 M 0.5,8 L 3.5,8\"/>";
    let doc = plugin().read(&svg(d.path(), body)).unwrap();
    let o = &doc.objects.unwrap()[0];
    assert_eq!(o.rails, Some(["M 1,1 L 1,9".to_string(), "M 3,1 L 3,9".to_string()]));
    assert_eq!(o.rungs.len(), 5);
}

#[test]
fn rungs_end_on_the_rails_and_cross_them_in_the_file() {
    let d = tempfile::tempdir().unwrap();
    // One rung drawn backwards and too long, on curved rails.
    let body = "<path id=\"s\" fill=\"none\" stroke=\"red\" inkstitch:satin_column=\"True\" \
                d=\"M 1,1 C 4,0 8,0 11,1 M 1,5 C 4,4 8,4 11,5 M 6,6 L 6,-1\"/>";
    let first = svg(d.path(), body);
    let doc = plugin().read(&first).unwrap();
    let rung = doc.objects.as_ref().unwrap()[0].rungs[0];
    assert!((rung[0][1] - 0.25).abs() < 0.01 && (rung[1][1] - 4.25).abs() < 0.01, "{rung:?}");
    let file = d.path().join("b.svg");
    plugin().write(&doc, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let last: Vec<f64> = text.split(" M ").last().unwrap().split('"').next().unwrap().split([' ', ',', 'L']).filter_map(|v| v.parse().ok()).collect();
    assert!(last[1] < 0.2 && last[3] > 4.3, "{last:?}");
    assert_eq!(kit::round_trip(&plugin(), &first, d.path()).unwrap().failed, Vec::<String>::new());
}

/// "auto": the program sees to it that no thread shows between two shapes. Ink/Stitch only cuts where it is told to.
#[test]
fn automatic_cuts_are_made_where_a_thread_would_show() {
    let d = tempfile::tempdir().unwrap();
    let square = |id: &str, x: f64, thread: &str, after: &str| {
        let x2 = x + 5.0;
        serde_json::json!({"id": id, "type": "fill", "thread": thread, "after": after, "areas": [{"outline": format!("M {x},0 L {x2},0 L {x2},5 L {x},5 Z")}]})
    };
    // far, touching, another color, the last one
    let objects = [square("a", 0.0, "t1", "auto"), square("b", 8.0, "t1", "auto"), square("c", 13.0, "t1", "auto"), square("d", 30.0, "t2", "auto")];
    let doc = serde_json::json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
        "palette": [{"id": "t1", "hex": "#112233"}, {"id": "t2", "hex": "#445566"}], "objects": objects});
    let doc = embroidery_intent::parse(&doc.to_string()).unwrap();
    let file = d.path().join("a.svg");
    plugin().write(&doc, &file).unwrap();
    let cut: Vec<_> = plugin().read(&file).unwrap().objects.unwrap().iter().filter(|o| o.after == Some(After::Trim)).map(|o| o.id.clone()).collect();
    assert_eq!(cut, ["a"]);

    // Two islands in one object, 10 mm apart, and a third one close to the first: the nearest comes next.
    let mut doc = doc;
    let o = doc.objects.as_mut().unwrap();
    o.truncate(1);
    let more = ["M 15,0 L 20,0 L 20,5 L 15,5 Z", "M 0,5.5 L 5,5.5 L 5,9 L 0,9 Z"].map(|d| Area { outline: d.into(), holes: vec![] });
    o[0].areas.extend(more);
    let said = plugin().write(&doc, &file).unwrap();
    assert!(said.iter().any(|w| w.code == "parts-separated"));
    let parts: Vec<_> = plugin().read(&file).unwrap().objects.unwrap().iter().map(|o| (o.id.clone(), o.areas.len(), o.after)).collect();
    assert_eq!(parts, [("a".into(), 1, Some(After::Trim)), ("a-part2".into(), 1, Some(After::Trim)), ("a-part3".into(), 1, None)]);
}

#[test]
fn swapped_rails_change_places() {
    let d = tempfile::tempdir().unwrap();
    let of = |swap: &str| {
        let body = format!(
            "<path id=\"s\" fill=\"none\" stroke=\"red\" inkstitch:satin_column=\"True\" inkstitch:pull_compensation_percent=\"-67 0\" \
             inkstitch:swap_satin_rails=\"{swap}\" d=\"M 0,0 L 20,0 M 0,5 L 20,5 M 10,0 L 10,5\"/>"
        );
        let file = svg(d.path(), &body);
        assert_eq!(kit::round_trip(&plugin(), &file, d.path()).unwrap().failed, Vec::<String>::new());
        let o = plugin().read(&file).unwrap().objects.unwrap().remove(0);
        assert!(!format!("{:?}", o.ext).contains("swap"));
        assert_eq!(o.stitch.unwrap().pull_percent, Some([-67.0, 0.0]));
        (o.rails.unwrap()[0].clone(), o.rungs[0][0])
    };
    assert_eq!(of("False"), ("M 0,0 L 20,0".into(), [10.0, 0.0]));
    assert_eq!(of("True"), ("M 0,5 L 20,5".into(), [10.0, 5.0]));
}

#[test]
fn rungs_of_a_fan_move_apart() {
    let d = tempfile::tempdir().unwrap();
    // The lower rail ends at 20,20, where the last three rungs meet. The last one runs from end to end.
    let body = "<path id=\"s\" fill=\"none\" stroke=\"red\" inkstitch:satin_column=\"True\" d=\"M 5,10 L 20,10 L 28,10 L 30,24 L 22,30 M 5,20 L 20,20 \
                M 10,10 L 10,20 M 28,10 L 20,20 M 30,24 L 20,20 M 22,30 L 20,20\"/>";
    let doc = plugin().read(&svg(d.path(), body)).unwrap();
    assert_eq!(doc.objects.as_ref().unwrap()[0].rungs.len(), 4);
    let file = d.path().join("b.svg");
    plugin().write(&doc, &file).unwrap();
    let again = plugin().read(&file).unwrap().objects.unwrap()[0].rungs.clone();
    let ends: Vec<f64> = again.iter().map(|r| r[1][0]).collect();
    assert!(again.len() == 3 && ends[0] == 10.0 && ends[2] < 19.9 && (0.1..0.3).contains(&(ends[2] - ends[1])), "{again:?}");
    assert!((again[2][0][0] - 30.0).abs() < 0.01, "{again:?}");
}

/// A satin whose stitches are as wide as chance has it: as wide as they are on average, and unchanged back in Ink/Stitch.
#[test]
fn a_ragged_edge_counts_as_wide_as_on_average() {
    let d = tempfile::tempdir().unwrap();
    let set = "inkstitch:satin_column=\"True\" inkstitch:pull_compensation_percent=\"-67 0\" inkstitch:random_width_increase_percent=\"34 0\" inkstitch:random_width_decrease_percent=\"0 -20\"";
    let doc = plugin().read(&svg(d.path(), &format!("<path fill=\"none\" stroke=\"red\" {set} d=\"M 0,0 L 30,0 M 0,5 L 30,5\"/>"))).unwrap();
    assert_eq!(doc.warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["random-width"]);
    let pull = |doc: &Document| doc.objects.as_ref().unwrap()[0].stitch.as_ref().unwrap().pull_percent;
    assert_eq!(pull(&doc), Some([-50.0, 10.0]));
    let file = d.path().join("b.svg");
    plugin().write(&doc, &file).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("inkstitch:pull_compensation_percent=\"-67 0\""));
    assert_eq!(pull(&plugin().read(&file).unwrap()), Some([-50.0, 10.0]));
}

/// Ink/Stitch 3.3 pairs the points of two rails without rungs one by one, also when one of them has more.
#[test]
fn rails_with_different_numbers_of_points_get_a_rung() {
    let d = tempfile::tempdir().unwrap();
    let rungs = |rails: [&str; 2]| {
        let doc = plugin().read(&svg(d.path(), "<path fill=\"none\" stroke=\"red\" inkstitch:satin_column=\"True\" d=\"M 0,0 L 30,0 M 0,5 L 30,5\"/>")).unwrap();
        let mut doc = Document { ..doc };
        doc.objects.as_mut().unwrap()[0].rails = Some(rails.map(String::from));
        let file = d.path().join("b.svg");
        plugin().write(&doc, &file).unwrap();
        plugin().read(&file).unwrap().objects.unwrap()[0].rungs.clone()
    };
    assert_eq!(rungs(["M 0,0 L 2,0 L 4,0 L 30,0", "M 0,5 L 15,5 L 30,5"]), [[[15.0, 0.0], [15.0, 5.0]]]);
    assert!(rungs(["M 0,0 L 15,0 L 30,0", "M 0,5 L 15,5 L 30,5"]).is_empty());
    // where the first side folds back in the middle, the rung goes beside the fold
    assert_eq!(rungs(["M 0,0 L 16,0 L 16,1 L 14,1 L 14,2 L 30,2", "M 0,5 L 30,5"]), [[[15.6, 2.0], [18.0, 5.0]]]);
}

/// Ink/Stitch 3.3 sews across the whole shape when a rung is right at the end of a rail; 0.1 mm away from it, all is well.
#[test]
fn a_rung_at_the_end_of_a_rail_moves_away_from_it() {
    let d = tempfile::tempdir().unwrap();
    let written = |rung: &str| {
        let body = format!("<path fill=\"none\" stroke=\"red\" inkstitch:satin_column=\"True\" d=\"M 0,0 L 30,0 M 0,5 L 30,5 M 15,0 L 15,5 {rung}\"/>");
        let (doc, file) = (plugin().read(&svg(d.path(), &body)).unwrap(), d.path().join("b.svg"));
        plugin().write(&doc, &file).unwrap();
        let rungs = plugin().read(&file).unwrap().objects.unwrap()[0].rungs.clone();
        rungs.into_iter().map(|r| r.map(|p| p[0])).collect::<Vec<_>>()
    };
    let near = |got: &[[f64; 2]], want: &[[f64; 2]]| got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (0..2).all(|i| (g[i] - w[i]).abs() < 0.03));
    let got = written("M 0,0 L 2,5");
    assert!(near(&got, &[[0.12, 2.0], [15.0, 15.0]]), "{got:?}");
    let got = written("M 30,0 L 27,5");
    assert!(near(&got, &[[15.0, 15.0], [29.88, 27.0]]), "{got:?}");
}

#[test]
fn two_rungs_longer_than_a_rail_get_a_third() {
    let d = tempfile::tempdir().unwrap();
    let count = |right: f64| {
        let doc: Document = serde_json::from_value(serde_json::json!({
            "format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
            "palette": [{"id": "t1", "hex": "#aa0000"}],
            "objects": [{"id": "s", "type": "satin", "thread": "t1", "rails": [format!("M 5,5 L {right},5"), format!("M 5,15 L {right},15")],
                         "rungs": [[[6.0, 5.0], [6.0, 15.0]], [[8.0, 5.0], [8.0, 15.0]]]}]})).unwrap();
        let file = d.path().join("a.svg");
        plugin().write(&doc, &file).unwrap();
        plugin().read(&file).unwrap().objects.unwrap()[0].rungs.clone()
    };
    assert_eq!(count(30.0).len(), 2);
    assert_eq!(count(10.0)[1], [[7.0, 5.0], [7.0, 15.0]]);
}

#[test]
fn a_zigzag_line_is_a_satin_and_stays_a_zigzag_line() {
    let d = tempfile::tempdir().unwrap();
    let body = "<path id=\"z\" style=\"fill:none;stroke:#000;stroke-width:3\" d=\"M 5,5 L 40,5\" inkstitch:stroke_method=\"zigzag_stitch\" inkstitch:zigzag_spacing_mm=\"0.6\"/>";
    let first = svg(d.path(), body);
    let doc = plugin().read(&first).unwrap();
    let o = &doc.objects.as_ref().unwrap()[0];
    assert_eq!((o.kind, o.width_mm, o.stitch.as_ref().unwrap().spacing_mm.clone()), (ObjectKind::Satin, Some(3.0), Some(Size::Fixed(0.6))));
    assert_eq!((&o.underlay, doc.warnings.len()), (&Some(Underlays::List(vec![])), 0));
    let file = d.path().join("b.svg");
    plugin().write(&doc, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("stroke-width:3") && text.contains("zigzag_stitch") && !text.contains("satin_column"), "{text}");
    assert_eq!(kit::round_trip(&plugin(), &first, d.path()).unwrap().failed, Vec::<String>::new());
}

#[test]
fn a_blend_of_colors_is_sewn_and_kept() {
    let d = tempfile::tempdir().unwrap();
    // The colors come from another gradient, as Inkscape writes it.
    let body = "<defs><linearGradient id=\"c\"><stop offset=\"0\" style=\"stop-color:#c02040\"/><stop offset=\"100%\" stop-color=\"#2040c0\"/></linearGradient>\
                <linearGradient id=\"g\" xlink:href=\"#c\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"0\" x2=\"40\" y2=\"0\"/></defs>\
                <path id=\"f\" transform=\"translate(5 5)\" style=\"fill:url(#g)\" d=\"M 0,0 H 40 V 20 H 0 Z\" inkstitch:fill_method=\"linear_gradient_fill\"/>";
    let first = svg(d.path(), body);
    let doc = plugin().read(&first).unwrap();
    let o = &doc.objects.as_ref().unwrap()[0];
    assert_eq!((doc.palette[0].hex.as_str(), o.stitch.as_ref().unwrap().angle_deg), ("#c02040", Some(90.0)));
    let blend = &o.ext["inkstitch"]["gradient"];
    assert_eq!(blend, &serde_json::json!({"from": [0.0, 0.0], "to": [1.0, 0.0], "stops": [[0.0, "#c02040"], [1.0, "#2040c0"]]}));
    let file = d.path().join("b.svg");
    plugin().write(&doc, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("x1=\"5\" y1=\"5\" x2=\"45\" y2=\"5\"") && !text.contains("inkstitch:gradient"), "{text}");
    assert_eq!(kit::round_trip(&plugin(), &first, d.path()).unwrap().failed, Vec::<String>::new());
}

#[test]
fn stitches_placed_by_hand_stay_where_they_are() {
    let d = tempfile::tempdir().unwrap();
    let line = "fill=\"none\" stroke=\"red\" inkstitch:stroke_method=\"manual_stitch\"";
    let body = format!(
        "<path id=\"open\" {line} inkstitch:trim_after=\"True\" d=\"M 1,1 L 9,1 C 12,1 12,9 9,9\"/>\
         <path id=\"closed\" {line} inkstitch:bean_stitch_repeats=\"1\" d=\"M 20,20 L 25,20 L 25,25 Z\"/>"
    );
    let first = svg(d.path(), &body);
    let doc = plugin().read(&first).unwrap();
    let list = doc.objects.as_ref().unwrap();
    assert_eq!((list[0].kind, list[0].after), (ObjectKind::Manual, Some(After::Trim)));
    assert_eq!(list[0].points, [[1.0, 1.0], [9.0, 1.0], [9.0, 9.0]]); // Ink/Stitch sews from node to node, also where the line bends
    assert_eq!(list[1].points, [[20.0, 20.0], [25.0, 20.0], [25.0, 25.0], [20.0, 20.0]]);
    assert_eq!(doc.warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["special-stitch"]); // sewn twice
    let file = d.path().join("b.svg");
    assert_eq!(plugin().write(&doc, &file).unwrap(), []);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("stroke_method=\"manual_stitch\"") && text.contains("bean_stitch_repeats=\"1\"") && text.contains("d=\"M 1,1 L 9,1 L 9,9\""), "{text}");
    assert_eq!(kit::round_trip(&plugin(), &first, d.path()).unwrap().failed, Vec::<String>::new());
}

#[test]
fn rows_that_spread_out_follow_the_edge_or_go_round() {
    let d = tempfile::tempdir().unwrap();
    let body = "<rect id=\"spread\" width=\"30\" height=\"20\" inkstitch:row_spacing_mm=\"0.3\" inkstitch:end_row_spacing_mm=\"1.5\"/>\
                <rect id=\"rings\" width=\"30\" height=\"20\" inkstitch:fill_method=\"contour_fill\" inkstitch:contour_strategy=\"1\" inkstitch:end_row_spacing_mm=\"9\"/>\
                <rect id=\"round\" width=\"30\" height=\"20\" inkstitch:fill_method=\"circular_fill\" inkstitch:end_row_spacing_mm=\"2\"/>\
                <rect id=\"other\" width=\"30\" height=\"20\" inkstitch:fill_method=\"meander_fill\"/>";
    let first = svg(d.path(), body);
    let doc = plugin().read(&first).unwrap();
    let list = doc.objects.as_ref().unwrap();
    let got: Vec<_> = list.iter().map(|o| o.stitch.as_ref().unwrap()).map(|s| (s.rows, s.spacing_end_mm)).collect();
    assert_eq!(got, [(Some(Rows::Straight), Some(1.5)), (Some(Rows::Rings), None), (Some(Rows::Round), Some(2.0)), (None, None)]);
    // What Ink/Stitch itself doesn't use, or nobody else has, stays its own.
    assert_eq!(list[1].ext["inkstitch"], serde_json::json!({"contour_strategy": "1", "end_row_spacing_mm": "9"}).as_object().unwrap().clone());
    assert_eq!(doc.warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["special-stitch"]);
    let file = d.path().join("b.svg");
    let mut bent = doc.clone();
    bent.objects.as_mut().unwrap()[0].stitch.as_mut().unwrap().rows = Some(Rows::Bent);
    let said = plugin().write(&bent, &file).unwrap();
    assert_eq!(said.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["rows-became-straight"]);
    let text = std::fs::read_to_string(&file).unwrap();
    for part in ["fill_method=\"contour_fill\"", "fill_method=\"circular_fill\"", "end_row_spacing_mm=\"1.5\"", "contour_strategy=\"1\""] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(kit::round_trip(&plugin(), &first, d.path()).unwrap().failed, Vec::<String>::new());
}

#[test]
fn defaults_are_the_ones_ink_stitch_uses() {
    let d = tempfile::tempdir().unwrap();
    let body = "<path style=\"fill:none;stroke:#000;stroke-width:4\" inkstitch:satin_column=\"True\" d=\"M 5,5 L 40,5\" \
                inkstitch:center_walk_underlay=\"True\" inkstitch:contour_underlay=\"True\" inkstitch:zigzag_underlay=\"True\"/>\
                <path style=\"fill:#000\" d=\"M 5,15 H 40 V 40 H 5 Z\"/>";
    let file = svg(d.path(), body);
    let doc = plugin().read(&file).unwrap();
    let o = doc.objects.as_ref().unwrap();
    let Some(Underlays::List(u)) = &o[0].underlay else { panic!() };
    assert_eq!((u[0].length_mm, u[0].repeats), (Some(3.0), Some(2)));
    assert_eq!((u[1].length_mm, u[1].inset_mm), (Some(3.0), Some(0.4)));
    assert_eq!((u[2].spacing_mm.clone(), u[2].inset_mm), (Some(Size::Fixed(3.0)), Some(0.2)));
    let Some(Underlays::List(u)) = &o[1].underlay else { panic!() };
    assert_eq!((u[0].angle_deg, u[0].spacing_mm.clone()), (Some(90.0), Some(Size::Fixed(0.75))));
    // The page corner stays where it is: fill rows line up with it.
    let out = d.path().join("b.svg");
    plugin().write(&doc, &out).unwrap();
    assert!(std::fs::read_to_string(out).unwrap().contains("viewBox=\"0 0 "));
}

#[test]
fn special_stitches_are_kept_and_said_and_helper_lines_are_not_sewn() {
    let d = tempfile::tempdir().unwrap();
    let run = "fill=\"none\" stroke=\"red\"";
    let body = format!(
        "<path id=\"a\" {run} d=\"M 1,1 L 9,9\" inkstitch:running_stitch_length_mm=\"1.5 3.5\" inkstitch:repeats=\"0 2\" inkstitch:bean_stitch_repeats=\"0 3\"/>\
         <path id=\"b\" d=\"M 1,1 L 9,1 L 9,9 Z\" inkstitch:fill_method=\"guided_fill\"/>\
         <path id=\"guide\" {run} style=\"marker-start:url(#inkstitch-guide-line-marker)\" d=\"M 0,0 L 9,9\"/>\
         <path id=\"c\" {run} d=\"M 1,1 L 9,1 M 1,5 L 9,5\" inkstitch:stroke_method=\"ripple_stitch\"/>"
    );
    let file = svg(d.path(), &body);
    let doc = plugin().read(&file).unwrap();
    let codes: Vec<&str> = doc.warnings.iter().map(|w| w.code.as_str()).collect();
    let pattern = "pattern-simplified";
    assert_eq!(codes, [pattern, pattern, pattern, "special-stitch", "helper-left-out", "special-stitch", "ripple-taken-apart"]);
    let ids: Vec<&str> = doc.objects.as_ref().unwrap().iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "c-2"]);

    let out = d.path().join("b.svg");
    plugin().write(&doc, &out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    for kept in ["running_stitch_length_mm=\"1.5 3.5\"", "repeats=\"0 2\"", "bean_stitch_repeats=\"0 3\"", "fill_method=\"guided_fill\""] {
        assert!(text.contains(kept), "{kept}");
    }
    // A new length from somewhere else wins over the old pattern.
    let mut doc = doc;
    doc.objects.as_mut().unwrap()[0].stitch.as_mut().unwrap().length_mm = Some(Size::Fixed(2.0));
    plugin().write(&doc, &out).unwrap();
    assert!(std::fs::read_to_string(&out).unwrap().contains("running_stitch_length_mm=\"2\""));
}

#[test]
fn automatic_underlay_never_becomes_none() {
    let d = tempfile::tempdir().unwrap();
    let text = r##"{"format":"embroidery-intent","version":"1.0.0","kind":"design","source":{"format":"test"},"palette":[{"id":"t1","hex":"#ff0000"}],"objects":[
        {"id":"s","type":"satin","thread":"t1","rails":["M 0,0 L 9,0","M 0,3 L 9,3"],"underlay":"auto"},
        {"id":"f","type":"fill","thread":"t1","areas":[{"outline":"M 0,5 L 9,5 L 9,9 Z"}],"underlay":"auto"},
        {"id":"r","type":"run","thread":"t1","path":"M 0,0 L 9,9","underlay":"auto"}],"warnings":[]}"##;
    let doc: Document = serde_json::from_str(text).unwrap();
    let out = d.path().join("auto.svg");
    let warnings = plugin().write(&doc, &out).unwrap();
    assert_eq!(warnings.iter().filter(|w| w.code == "auto-became-fixed").count(), 2);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("center_walk_underlay=\"true\"") && text.contains("fill_underlay=\"true\""));
}

#[test]
fn satins_with_parallel_lines_and_satins_without_rails() {
    let d = tempfile::tempdir().unwrap();
    let satin = |id: &str, shape: &str, pattern: &str| {
        format!(r##"{{"id":"{id}","type":"satin","thread":"t1",{shape},"stitch":{{"spacing_mm":0.4{pattern}}}}}"##)
    };
    let rails = r#""rails":["M 0,0 L 9,0","M 0,3 L 9,3"]"#;
    let outline = r#""outline":{"outline":"M 0,5 L 9,5 L 9,9 Z"}"#;
    let parallel = r#","pattern":"parallel""#;
    let objects = [satin("a", rails, parallel), satin("b", rails, ""), satin("c", outline, parallel), satin("d", outline, "")].join(",");
    let text = format!(
        r##"{{"format":"embroidery-intent","version":"1.0.0","kind":"design","source":{{"format":"test"}},"palette":[{{"id":"t1","hex":"#ff0000"}}],"objects":[{objects}],"warnings":[]}}"##
    );
    let out = d.path().join("parallel.svg");
    let warnings = plugin().write(&serde_json::from_str(&text).unwrap(), &out).unwrap();
    assert_eq!(warnings.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), ["satin-became-fill"; 2]);
    let back = plugin().read(&out).unwrap().objects.unwrap();
    let got: Vec<_> = back.iter().map(|o| o.stitch.as_ref().unwrap()).map(|s| (s.pattern.as_deref(), s.spacing_mm.as_ref().unwrap().value())).collect();
    // as a fill, the lines stay as far apart as they were
    assert_eq!(got, [(Some("parallel"), Some(0.4)), (None, Some(0.4)), (None, Some(0.4)), (None, Some(0.2))]);
}

#[test]
fn rungs_on_the_seam_of_a_ring_are_left_out() {
    let d = tempfile::tempdir().unwrap();
    let ring = |rungs: &str| {
        let shape = "M 10,10 L 30,10 L 30,30 L 10,30 L 10,10 M 14,14 L 26,14 L 26,26 L 14,26 L 14,14";
        svg(d.path(), &format!("<path d=\"{shape} {rungs}\" style=\"fill:none;stroke:#000\" inkstitch:satin_column=\"true\"/>"))
    };
    let count = |rungs: &str| {
        let doc = plugin().read(&ring(rungs)).unwrap();
        let read = doc.objects.as_ref().unwrap()[0].rungs.len();
        let out = d.path().join("out.svg");
        plugin().write(&doc, &out).unwrap();
        (read, plugin().read(&out).unwrap().objects.unwrap()[0].rungs.len())
    };
    let seam = "M 10,10 L 14,14";
    assert_eq!(count(&format!("{seam} M 30,10 L 26,14 M 30,30 L 26,26 {seam}")), (4, 2));
    assert_eq!(count(seam), (1, 1));
}

/// At the end of one rail and at the start of the other: Ink/Stitch would count every section one further on that rail. And one across a kink.
#[test]
fn rungs_out_of_step_are_left_out() {
    let d = tempfile::tempdir().unwrap();
    let written = |rails: [&str; 2], rungs: &[[[f64; 2]; 2]]| {
        let mut doc = plugin().read(&svg(d.path(), &format!("<path d=\"{} {}\" style=\"fill:none;stroke:#000\" inkstitch:satin_column=\"true\"/>", rails[0], rails[1]))).unwrap();
        let o = &mut doc.objects.as_mut().unwrap()[0];
        (o.rails, o.rungs) = (Some(rails.map(String::from)), rungs.to_vec());
        let out = d.path().join("out.svg");
        plugin().write(&doc, &out).unwrap();
        plugin().read(&out).unwrap().objects.unwrap()[0].rungs.len()
    };
    let ring = ["M 10,10 L 30,10 L 30,30 L 10,30 L 10,10.5", "M 14,14 L 26,14 L 26,26 L 14,26 L 14,14"];
    let corners = [[[30.0, 10.0], [26.0, 14.0]], [[30.0, 30.0], [26.0, 26.0]]];
    assert_eq!(written(ring, &[corners[0], corners[1], [[10.0, 11.0], [14.0, 14.0]]]), 2);
    // the first rail goes back a little at its start
    let kink = ["M 12,0 L 12,2 L 10,2 L 10,0.5 L 9,0.5 L 9,3 L 40,3", "M 11,10 L 40,10"];
    assert_eq!(written(kink, &[[[10.0, 1.0], [11.5, 10.0]], [[20.0, 3.0], [20.0, 10.0]], [[30.0, 3.0], [30.0, 10.0]]]), 2);
    // it starts nearly along the rung
    let along = ["M 14.3,-47.41 L 13.66,-48.97 L 20,-52 L 22,-59.5", "M 14.36,-45.69 L 14.87,-45.83 L 23,-51 L 25.6,-61"];
    assert_eq!(written(along, &[[[13.66, -48.97], [14.87, -45.83]], [[20.0, -52.0], [23.0, -51.0]]]), 1);
    // teeth in the first rail, and its points belong to those of the second: the next place without any
    let teeth = ["M 0,0 L 10,0 L 10.3,3 L 10.2,0 L 10.6,3 L 10.5,0 L 20,0 L 30,0", "M 0,9 L 10,9 L 11,9 L 12,9 L 13,9 L 14,9 L 20,9 L 30,9"];
    assert_eq!(written(teeth, &[[[10.6, 3.0], [13.0, 9.0]]]), 1);
    // it ends short of the first rail; then one in the middle, if the sides need any
    assert_eq!(written(["M 0,0 L 30,0", "M 0,5 L 30,5"], &[[[8.0, 0.6], [8.0, 5.0]], [[20.0, 0.0], [20.0, 5.0]]]), 1);
    // it goes through the tip of a fold
    let fold = ["M 0,0 L 10,0 L 10,3 L 10.5,0 L 30,0", "M 0,9 L 30,9"];
    assert_eq!(written(fold, &[[[10.0, 3.0], [10.0, 9.0]], [[20.0, 0.0], [20.0, 9.0]]]), 1);
    // and rails against each other keep theirs
    assert_eq!(written(["M 0,0 L 30,0", "M 30,5 L 0,5"], &[[[5.0, 0.0], [5.0, 5.0]], [[15.0, 0.0], [15.0, 5.0]], [[25.0, 0.0], [25.0, 5.0]]]), 3);
}

/// Slivers of real designs. With a rung through the tip of the fold, or without any, Ink/Stitch 3.3 stops with an error and sews nothing of the design.
#[test]
fn slivers_get_a_rung_that_crosses_both_sides() {
    let d = tempfile::tempdir().unwrap();
    let rung = |rails: [&str; 2], rung: &[[[f64; 2]; 2]]| {
        let mut doc = plugin().read(&svg(d.path(), &format!("<path d=\"{} {}\" style=\"fill:none;stroke:#000\" inkstitch:satin_column=\"true\"/>", rails[0], rails[1]))).unwrap();
        let o = &mut doc.objects.as_mut().unwrap()[0];
        (o.rails, o.rungs) = (Some(rails.map(String::from)), rung.to_vec());
        let out = d.path().join("out.svg");
        plugin().write(&doc, &out).unwrap();
        // reading makes up the rungs that a file doesn't have, so count what is written
        let text = std::fs::read_to_string(&out).unwrap();
        assert_eq!(text.split(" d=\"").nth(1).unwrap().split('"').next().unwrap().matches('M').count(), 3, "{text}");
        let [r] = plugin().read(&out).unwrap().objects.unwrap()[0].rungs[..] else { panic!("not one rung") };
        r
    };
    let fold = ["M 6.8,6.45 L 6.62,6.27 L 6.47,5.95 L 6.32,5.51 L 6.37,5.72 L 6.5,6.35 L 6.35,5.88 L 6.29,5.71 L 6.29,6.07", "M 7.68,8.43 L 7.34,8.73 L 7.04,8.9 L 6.75,8.99 L 6.61,9.04"];
    let [p, _] = rung(fold, &[[[6.5, 6.35], [7.06, 9.0]]]);
    assert!((p[0] - 6.5).hypot(p[1] - 6.35) > 0.04, "{p:?}");
    // the second side starts on the first one
    let touching = ["M 36.7016,1.3311 L 36.7016,1.3311 L 35.8617,2.3039 L 35.8017,2.4012", "M 35.8617,2.3039 L 35.3218,3.5684 L 35.3218,3.5684 L 35.3218,3.5684"];
    rung(touching, &[[[36.7016, 1.3311], [35.3218, 3.5684]]]);
    rung(touching, &[]);
}

/// Ink/Stitch puts a design in the middle of the hoop, unless its "origin" symbol says where the middle is.
#[test]
fn the_origin_says_where_the_design_is_on_the_hoop() {
    let d = tempfile::tempdir().unwrap();
    let body = r##"<path id="a" style="fill:#c00" d="M 10,10 H 20 V 20 H 10 Z"/>"##;
    let mark = |x: f64| format!(r##"<g transform="translate(5,0)"><use xmlns:xlink="http://www.w3.org/1999/xlink" xlink:href="#inkstitch_origin" x="{x}" y="30"/></g>"##);
    let read = |marks: &str| plugin().read(&svg(d.path(), &format!("{body}{marks}"))).unwrap();
    assert_eq!(read("").hoop_center, None);
    let doc = read(&mark(25.0));
    assert_eq!((doc.hoop_center, doc.objects.as_ref().unwrap().len()), (Some([30.0, 30.0]), 1));
    // Two of them are an error in Ink/Stitch.
    let two = read(&(mark(25.0) + &mark(5.0)));
    assert_eq!((two.hoop_center, two.warnings[0].code.as_str()), (None, "place-unclear"));

    let out = d.path().join("out.svg");
    plugin().write(&doc, &out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains(r#"<symbol id="inkstitch_origin">"#) && text.contains(r#"width="35mm" height="35mm""#), "{text}");
    assert_eq!(plugin().read(&out).unwrap().hoop_center, Some([30.0, 30.0]));
}

#[test]
fn rows_follow_their_guide_line_there_and_back() {
    let d = tempfile::tempdir().unwrap();
    let body = "<g><path id=\"b\" d=\"M 1,1 L 9,1 L 9,9 Z\" inkstitch:fill_method=\"guided_fill\" inkstitch:row_spacing_mm=\"1.5\"/>\
         <path id=\"guide\" transform=\"translate(1,0)\" style=\"fill:none;marker-start:url(#inkstitch-guide-line-marker)\" d=\"M 0,0 C 1,3 2,6 9,9\"/></g>";
    let doc = plugin().read(&svg(d.path(), body)).unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    let o = &doc.objects.as_ref().unwrap()[0];
    assert!(o.guide.as_ref().unwrap().starts_with("M 1,0 C 2,3 "), "{:?}", o.guide);

    let out = d.path().join("b.svg");
    plugin().write(&doc, &out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("<marker id=\"inkstitch-guide-line-marker\"") && text.contains("fill_method=\"guided_fill\""));
    // rows this far apart show the way to the next one, so that goes around the edge
    assert!(text.contains("underpath=\"false\""), "{text}");
    let mut again = plugin().read(&out).unwrap().objects.unwrap();
    again[0].ext = o.ext.clone();
    assert_eq!(Some(again), doc.objects);
}

#[test]
fn an_underlay_that_is_sewn_once_is_not_doubled() {
    let folder = tempfile::tempdir().unwrap();
    let written = |wide: f64, times: Option<u32>| {
        let layer = |kind, inset_mm, spacing: Option<f64>| Underlay { kind, inset_mm, spacing_mm: spacing.map(Size::Fixed), repeats: times, ..Default::default() };
        let mut doc = Document::design("other");
        doc.palette = vec![Thread { id: "t".into(), hex: "#ff0000".into(), ..Default::default() }];
        doc.objects = Some(vec![Object {
            id: "o".into(),
            kind: ObjectKind::Satin,
            thread: Some("t".into()),
            rails: Some(["M 5,5 L 45,5".into(), format!("M 5,{0} L 45,{0}", 5.0 + wide)]),
            underlay: Some(Underlays::List(vec![layer(UnderlayKind::Center, None, None), layer(UnderlayKind::Zigzag, Some(0.6), Some(2.5))])),
            ..Default::default()
        }]);
        let file = folder.path().join(format!("{wide}{times:?}.svg"));
        plugin().write(&doc, &file).unwrap();
        let text = std::fs::read_to_string(file).unwrap();
        let value = |k: &str| text.split_once(&format!("inkstitch:{k}=\"")).map(|t| t.1.split('"').next().unwrap().to_string());
        ["center_walk_underlay", "center_walk_underlay_repeats", "zigzag_underlay", "zigzag_underlay_spacing_mm"].map(value)
    };
    let is = |a: [Option<String>; 4], b: [&str; 4]| assert_eq!(a.map(|v| v.filter(|v| v != "false").unwrap_or_default()), b);
    // Ink/Stitch sews both there and back: one zigzag, with half the stitches each way
    is(written(4.0, Some(1)), ["", "", "true", "5"]);
    is(written(1.5, Some(1)), ["true", "2", "", ""]);
    is(written(4.0, Some(2)), ["true", "2", "true", "2.5"]);
}

#[test]
fn a_line_is_cut_where_it_ends_not_where_it_is_closest() {
    let d = tempfile::tempdir().unwrap();
    // Two lines side by side: from the end of the first it is 20 mm back to the start of the second.
    let cuts = |times: &str, second: &str| {
        let text = r##"{"format":"embroidery-intent","version":"1.0.0","kind":"design","source":{"format":"test"},"palette":[{"id":"t1","hex":"#ff0000"}],"objects":[
            {"id":"a","type":"run","thread":"t1","path":"M 0,0 L 20,0","stitch":{"repeats":TIMES},"after":"auto"},
            {"id":"b","type":"run","thread":"t1","path":"SECOND","after":"auto"}],"warnings":[]}"##;
        let doc: Document = serde_json::from_str(&text.replace("SECOND", second).replace("TIMES", times)).unwrap();
        let out = d.path().join("lines.svg");
        plugin().write(&doc, &out).unwrap();
        std::fs::read_to_string(&out).unwrap().matches("trim_after").count()
    };
    assert_eq!((cuts("1", "M 0,0.5 L 20,0.5"), cuts("1", "M 20,0.5 L 0,0.5")), (1, 0));
    // sewn there and back
    assert_eq!((cuts("2", "M 0,0.5 L 20,0.5"), cuts("2", "M 20,0.5 L 0,0.5")), (0, 1));
}

fn objects(body: &str) -> Vec<Object> {
    let d = tempfile::tempdir().unwrap();
    plugin().read(&svg(d.path(), body)).unwrap().objects.unwrap()
}

/// A shape with a color inside is sewn inside as well, also where its line is a satin.
#[test]
fn a_satin_with_a_fill_is_both() {
    let both = |more: &str| {
        let body = format!("<path inkstitch:satin_column=\"True\" {more} style=\"fill:#00ff00;stroke:#ff0000;stroke-width:0.3\" d=\"M 0,0 C 0,9 9,9 20,0 M 0,-4 C 0,15 9,15 20,-4\"/>");
        objects(&body).iter().map(|o| o.kind).collect::<Vec<_>>()
    };
    assert_eq!(both(""), [ObjectKind::Fill, ObjectKind::Satin]);
    assert_eq!(both("inkstitch:stroke_first=\"True\""), [ObjectKind::Satin, ObjectKind::Fill]);
    assert_eq!(both("inkstitch:auto_fill=\"False\""), [ObjectKind::Satin]);
}

/// Which way a side is drawn only counts where the file says so.
#[test]
fn sides_of_a_satin_run_the_same_way() {
    let second = |more: &str, second: &str| {
        let body = format!("<path inkstitch:satin_column=\"True\" {more} style=\"fill:none;stroke:#ff0000\" d=\"M 0,0 L 20,0 {second}\"/>");
        objects(&body)[0].rails.as_ref().unwrap()[1].clone()
    };
    assert_eq!(second("", "M 20,4 L 0,4"), "M 0,4 L 20,4");
    assert_eq!(second("", "M 0,4 L 20,4"), "M 0,4 L 20,4");
    assert_eq!(second("inkstitch:reverse_rails=\"none\"", "M 20,4 L 0,4"), "M 20,4 L 0,4");
    assert_eq!(second("inkstitch:reverse_rails=\"second\"", "M 0,4 L 20,4"), "M 20,4 L 0,4");
}

/// A satin along a line as thin as this is a running stitch there, unless the file says something else.
#[test]
fn a_thin_line_is_no_satin() {
    let kind = |head: &str, wide: f64| {
        let body = format!("{head}<path inkstitch:satin_column=\"True\" style=\"fill:none;stroke:#ff0000;stroke-width:{wide}\" d=\"M 0,0 L 20,0\"/>");
        objects(&body)[0].kind
    };
    assert_eq!([0.8, 1.5].map(|w| kind("", w)), [ObjectKind::Run, ObjectKind::Satin]);
    let less = "<metadata><inkstitch:min_satin_stroke_width_mm>0.5</inkstitch:min_satin_stroke_width_mm></metadata>";
    assert_eq!(kind(less, 0.8), ObjectKind::Satin);
    // So a thin one from another program says it.
    let text = r##"{"format":"embroidery-intent","version":"1.0.0","kind":"design","source":{"format":"test"},"palette":[{"id":"t1","hex":"#ff0000"}],"warnings":[],
        "objects":[{"id":"a","type":"satin","thread":"t1","center":"M 0,0 L 9,0","width_mm":0.8,"stitch":{"spacing_mm":0.4}}]}"##;
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("thin.svg");
    plugin().write(&serde_json::from_str(text).unwrap(), &out).unwrap();
    let back = plugin().read(&out).unwrap().objects.unwrap();
    assert_eq!((back[0].kind, back[0].width_mm), (ObjectKind::Satin, Some(0.8)));
}
