//! The Bold Bobbin plugin, run as a plugin.
use embroidery_intent::*;
use plugin_common::zip;
use restitcher_core::{kit, plugin::Plugin};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn plugin() -> Plugin {
    Plugin::load(Path::new(env!("CARGO_BIN_EXE_restitcher-plugin-vemb"))).unwrap()
}
/// The sample is kept as text, so that anybody can read what is in it.
fn sample(folder: &Path) -> PathBuf {
    let text = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/synthetic/shapes.vemb.json")).unwrap();
    let file = folder.join("shapes.vemb");
    std::fs::write(&file, zip::pack("document.json", &text)).unwrap();
    file
}

/// A file with these edits, all of them done.
fn file(log: &[(&str, Value)]) -> Value {
    let log: Vec<Value> = log.iter().map(|(kind, p)| json!({"type": kind, "payload": p})).collect();
    json!({"formatVersion": "2.2.0", "appVersion": "1.5.0", "cursor": log.len(), "log": log, "genesis":
        {"title": "test", "blocks": [], "vectorObjects": [], "stitchOrder": [], "palette": [{"id": "p1", "hex": "#CC2233", "name": "Red"}]}})
}
fn try_read(root: &Value) -> Result<Document, String> {
    let d = tempfile::tempdir().unwrap();
    let at = d.path().join("a.vemb");
    std::fs::write(&at, zip::pack("document.json", root.to_string().as_bytes())).unwrap();
    plugin().read(&at).map_err(|e| e.to_string())
}
fn read(log: &[(&str, Value)]) -> Document {
    try_read(&file(log)).unwrap()
}
fn write(doc: &Document) -> (Value, Vec<Warning>) {
    let d = tempfile::tempdir().unwrap();
    let at = d.path().join("a.vemb");
    let warnings = plugin().write(doc, &at).unwrap();
    (serde_json::from_slice(&zip::entry(&std::fs::read(&at).unwrap(), "document.json").unwrap()).unwrap(), warnings)
}
fn codes(w: &[Warning]) -> Vec<&str> {
    w.iter().map(|w| w.code.as_str()).collect()
}

fn line(points: &[[f64; 2]], closed: bool) -> Value {
    let points: Vec<Value> = points.iter().map(|p| json!({"x": p[0], "y": p[1], "nodeType": "corner"})).collect();
    json!({"id": format!("c{}", points.len()), "closed": closed, "points": points})
}
fn shape(id: &str, color: &str, contours: Vec<Value>, set: Value) -> (&'static str, Value) {
    ("vector.add", json!({"id": id, "shape": {"contours": contours}, "color": color, "color_name": color, "transform": [1, 0, 0, 1, 0, 0], "fillParams": set}))
}
fn square(id: &str, x: f64) -> (&'static str, Value) {
    let c = line(&[[x, 0.0], [x + 8.0, 0.0], [x + 8.0, 8.0], [x, 8.0]], true);
    shape(id, "#cc2233", vec![c], json!({"fillType": "tatami", "angle": 30, "rowSpacing": 0.4}))
}
fn ids(doc: &Document) -> Vec<&str> {
    doc.objects.iter().flatten().map(|o| o.id.as_str()).collect()
}

#[test]
fn edits_are_played_back() {
    let all = [
        square("a", 0.0),
        square("b", 20.0),
        square("c", 40.0),
        ("vector.update_transform", json!({"id": "a", "transform": [1, 0, 0, 1, 100, 10]})),
        ("vector.update_fill_params", json!({"id": "a", "params": {"rowSpacing": 0.6}})),
        ("stitch.reorder_many", json!({"ids": ["c"], "beforeId": "a"})),
        ("scene.create", json!({"id": "f", "name": "Leaves", "parentId": null})),
        ("scene.reparent", json!({"ids": ["a"], "newParentId": "f"})),
        ("object.rename", json!({"id": "a", "customName": "Leaf"})),
        ("palette.update_color", json!({"colorId": "p1", "oldHex": "#cc2233", "newHex": "#118844"})),
        ("object.set_color", json!({"id": "c", "color": "#000000", "colorName": "Black"})),
        ("vector.delete", json!({"ids": ["b"]})),
    ];
    let mut root = file(&all);
    let doc = try_read(&root).unwrap();
    assert_eq!((ids(&doc), codes(&doc.warnings)), (vec!["c", "a"], vec![]));
    let a = &doc.objects.as_ref().unwrap()[1];
    assert_eq!((a.group.as_deref(), a.name.as_deref()), (Some("Leaves"), Some("Leaf")));
    // Up is up in the file, down in the format.
    assert!(a.areas[0].outline.starts_with("M 100,-10"), "{}", a.areas[0].outline);
    let s = a.stitch.as_ref().unwrap();
    assert_eq!((s.spacing_mm.as_ref().unwrap().value(), s.angle_deg), (Some(0.6), Some(30.0)));
    assert_eq!(doc.palette.iter().map(|t| t.hex.as_str()).collect::<Vec<_>>(), ["#000000", "#118844"]);

    // The last edit was undone.
    root["cursor"] = (all.len() - 1).into();
    assert_eq!(ids(&try_read(&root).unwrap()), ["c", "a", "b"]);
}

#[test]
fn what_cant_be_read_is_said() {
    let doc = read(&[square("a", 0.0), square("b", 9.0), ("object.set_visibility", json!({"id": "b", "visible": false})), ("vector.explode", json!({}))]);
    assert_eq!((ids(&doc), codes(&doc.warnings)), (vec!["a"], vec!["edit-left-out", "hidden-left-out"]));
    let mut newer = file(&[square("a", 0.0)]);
    newer["formatVersion"] = "3.0.0".into();
    assert!(try_read(&newer).unwrap_err().contains("3.0.0"));
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.vemb"), "not a zip").unwrap();
    assert!(plugin().read(&d.path().join("a.vemb")).is_err());
}

fn column(left: &[[f64; 2]], right: &[[f64; 2]], set: Value) -> (&'static str, Value) {
    let (mut a, mut b) = (line(left, false), line(right, false));
    (a["id"], b["id"]) = ("l".into(), "r".into());
    let mut o = shape("s", "#cc2233", vec![a, b], set);
    o.1["shape"]["parametric"] = json!({"kind": "satin_column", "leftRailContourId": "l", "rightRailContourId": "r", "rungs": [], "closed": false});
    o
}

/// It sews from point to point, whatever lines across the file has.
#[test]
fn points_of_a_satin_become_lines_across() {
    let (left, right) = ([[0.0, 0.0], [0.0, 5.0], [0.0, 20.0]], [[5.0, 0.0], [5.0, 15.0], [5.0, 20.0]]);
    let doc = read(&[column(&left, &right, json!({"fillType": "satin"}))]);
    let o = &doc.objects.as_ref().unwrap()[0];
    assert_eq!((o.kind, &o.rungs), (ObjectKind::Satin, &vec![[[0.0, -5.0], [5.0, -15.0]]]));
}

/// A satin from another program: with lines across, and with a different number of points on both sides.
#[test]
fn both_sides_get_the_same_points() {
    let doc = json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
        "palette": [{"id": "a", "hex": "#c0b085"}], "objects": [{"id": "s", "type": "satin", "thread": "a",
        "rails": ["M 0,0 L 0,20", "M 5,0 L 7,10 L 5,20"], "rungs": [[[0, 4], [6, 5]]], "stitch": {"spacing_mm": 0.4}}]});
    let (root, _) = write(&parse(&doc.to_string()).unwrap());
    let sides = root["log"][0]["payload"]["shape"]["contours"].as_array().unwrap();
    let points: Vec<Vec<[f64; 2]>> = sides.iter().map(|c| c["points"].as_array().unwrap().iter().map(|p| ["x", "y"].map(|k| p[k].as_f64().unwrap())).collect()).collect();
    assert_eq!(points[0].len(), points[1].len());
    // The line from 0,4 to 6,5, with y up and the middle of the satin (3.5,10) at 0,0.
    let at = points[1].iter().position(|p| *p == [2.5, 5.0]).expect("the line across");
    assert_eq!(points[0][at], [-3.5, 6.0]);
}

/// It measures the spacing along every tooth of a jagged side. That is so in its own files too; reading them takes it off again.
#[test]
fn a_jagged_side_gets_a_wider_spacing() {
    let teeth: Vec<String> = (0..=80).map(|i| format!("{},{}", if i % 2 == 0 { 5.0 } else { 6.0 }, f64::from(i) * 0.25)).collect();
    let doc = |right: &str, from: &str| {
        let doc = json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": from}, "warnings": [],
            "palette": [{"id": "a", "hex": "#c0b085"}],
            "objects": [{"id": "s", "type": "satin", "thread": "a", "rails": ["M 0,0 L 0,20", right], "stitch": {"spacing_mm": 0.4}}]});
        let (root, warnings) = write(&parse(&doc.to_string()).unwrap());
        (root["log"][0]["payload"]["fillParams"]["satinSpacing"].as_f64().unwrap(), codes(&warnings).join(" "))
    };
    let jagged = format!("M {}", teeth.join(" L "));
    let (wide, said) = doc(&jagged, "test");
    assert!((1.4..1.7).contains(&wide) && said == "spacing-changed", "{wide} {said}"); // 82 mm of teeth on 20 mm
    assert_eq!(doc("M 5,0 L 5,20", "test"), (0.4, String::new()));
    assert_eq!(doc(&jagged, "vemb"), (wide, String::new()));
}

/// A slanted satin is counted along its sides there, and at a right angle to the stitches in the format.
#[test]
fn a_slanted_satin_keeps_its_thread() {
    let slanted = read(&[column(&[[0.0, 0.0], [0.0, 20.0]], &[[5.0, 5.0], [5.0, 25.0]], json!({"fillType": "satin", "satinSpacingMode": "fixed", "satinSpacing": 0.4}))]);
    let spacing = slanted.objects.as_ref().unwrap()[0].stitch.as_ref().unwrap().spacing_mm.as_ref().and_then(Size::value).unwrap();
    assert!((spacing - 0.4 / 2f64.sqrt()).abs() < 0.002, "{spacing}"); // 45 degrees
    let again = write(&slanted).0["log"][0]["payload"]["fillParams"]["satinSpacing"].as_f64().unwrap();
    assert!((again - 0.4).abs() < 0.001, "{again}");
}

fn from_elsewhere(objects: Value) -> (Vec<Value>, Vec<String>, Vec<String>) {
    let doc = json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
        "palette": [{"id": "a", "hex": "#c0b085"}], "objects": objects});
    let (root, warnings) = write(&parse(&doc.to_string()).unwrap());
    let all = root["log"].as_array().unwrap();
    let of = |kind: &'static str| all.iter().filter(move |e| e["type"] == kind).map(|e| e["payload"].clone());
    let cuts = of("connection.set_override").filter(|c| c["type"] == "trim").map(|c| c["key"].as_str().unwrap().to_string()).collect();
    (of("vector.add").collect(), cuts, codes(&warnings).iter().map(ToString::to_string).collect())
}

/// The last piece of this satin is a line next to its last stitch, where it would sew 12 stitches on one spot.
#[test]
fn nothing_is_sewn_beside_the_last_stitch() {
    let (objects, ..) = from_elsewhere(json!([{"id": "s", "type": "satin", "thread": "a", "rails": ["M 0,0 L 0,20 L 4.9,20", "M 5,0 L 5,20 L 5,20.1"],
        "rungs": [[[0, 20], [5, 20]]], "stitch": {"spacing_mm": 0.4}}]));
    let points = objects[0]["shape"]["contours"][0]["points"].as_array().unwrap();
    assert_eq!(points.len(), 2);
    assert!((objects[0]["fillParams"]["satinSpacing"].as_f64().unwrap() - 0.4).abs() < 0.001);
}

/// Rows underneath that fall into parts are walked between, there and back. Up to the edge they stay in one piece.
#[test]
fn underlay_of_a_narrow_shape_goes_to_the_edge() {
    let inset = |outline: &str| {
        let (objects, ..) = from_elsewhere(json!([{"id": "f", "type": "fill", "thread": "a", "areas": [{"outline": outline}], "stitch": {"spacing_mm": 0.25},
            "underlay": [{"type": "rows", "inset_mm": 0.6, "spacing_mm": 2.5}]}]));
        objects[0]["fillParams"]["fillUnderlayInset"].as_f64().unwrap()
    };
    assert_eq!(inset("M 0,0 L 10,0 L 10,10 L 0,10 Z"), 0.6);
    assert_eq!(inset("M 0,0 L 10,0 L 10,4.5 L 20,4.5 L 20,0 L 30,0 L 30,10 L 20,10 L 20,5.5 L 10,5.5 L 10,10 L 0,10 Z"), 0.0); // a neck of 1 mm
}

/// Separate parts of a fill are cut apart, and so is a thread that would show, whatever the other program did there.
#[test]
fn parts_and_ends_that_moved_are_cut() {
    let (objects, cuts, said) = from_elsewhere(json!([{"id": "f", "type": "fill", "thread": "a", "stitch": {"spacing_mm": 0.25},
        "areas": [{"outline": "M 0,0 L 5,0 L 5,5 L 0,5 Z"}, {"outline": "M 15,0 L 20,0 L 20,5 L 15,5 Z"}]}]));
    assert_eq!((objects.len(), cuts.len()), (2, 1));
    assert!(said.contains(&"parts-separated".to_string()));
    let satin = |id: &str, x: f64| json!({"id": id, "type": "satin", "thread": "a", "after": "jump", "stitch": {"spacing_mm": 0.4},
        "rails": [format!("M {x},0 L {x},20"), format!("M {},0 L {},20", x + 3.0, x + 3.0)]});
    assert_eq!(from_elsewhere(json!([satin("a", 0.0), satin("b", 8.0)])).1, ["a|b"]); // from the bottom back to the top
    assert!(from_elsewhere(json!([satin("a", 0.0), satin("b", 3.0)])).1.is_empty(), "the second one hides it");
}

/// The satin percentage is a part of 1 in the file, the one for fills a real percentage.
#[test]
fn pull_compensation_in_percent() {
    let doc = read(&[column(&[[0.0, 0.0], [0.0, 20.0]], &[[5.0, 0.0], [5.0, 20.0]], json!({"fillType": "satin", "satinPullCompensationPct": 0.1}))]);
    assert_eq!(doc.objects.as_ref().unwrap()[0].stitch.as_ref().unwrap().pull_percent, Some([10.0; 2]));
    assert_eq!(write(&doc).0["log"][0]["payload"]["fillParams"]["satinPullCompensationPct"], json!(0.1));
}

/// One layer of underlay lies across the rows, two cross under them.
#[test]
fn underlay_of_a_fill() {
    let angles = |style: &str| {
        let mut o = square("a", 0.0);
        o.1["fillParams"] = json!({"fillType": "tatami", "angle": 30, "fillUnderlay": true, "fillUnderlayStyle": style, "fillUnderlayEdgeRun": false});
        let doc = read(&[o]);
        let Some(Underlays::List(l)) = &doc.objects.as_ref().unwrap()[0].underlay else { panic!() };
        let back = write(&doc);
        assert!(!codes(&back.1).iter().any(|c| c.contains("underlay")), "{:?}", back.1);
        l.iter().map(|u| (u.kind, u.angle_deg.unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(angles("single"), [(UnderlayKind::Rows, 120.0)]);
    assert_eq!(angles("double"), [(UnderlayKind::Rows, 75.0), (UnderlayKind::Rows, -15.0)]);
}

#[test]
fn applique_becomes_ordinary_objects_with_stops_and_back() {
    let c = line(&[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [0.0, 30.0]], true);
    let doc = read(&[shape("p", "#cc2233", vec![c], json!({"fillType": "tatami", "fillStitch": "applique", "appliqueCoverWidthMm": 4}))]);
    let o = doc.objects.as_ref().unwrap();
    assert_eq!(o.iter().map(|o| o.after).collect::<Vec<_>>()[..2], [Some(After::Stop); 2]);
    assert_eq!((o.len(), o[0].kind, o[2].width_mm), (3, ObjectKind::Run, Some(4.0)));
    let (root, warnings) = write(&doc);
    assert_eq!((root["log"].as_array().unwrap().len(), codes(&warnings)), (1, vec![]));
    assert_eq!(root["log"][0]["payload"]["fillParams"]["appliqueCoverWidthMm"], json!(4.0));
}

/// Older files lack settings that change the stitches. They still lack them after a visit here.
#[test]
fn missing_settings_and_marks_stay() {
    let mut a = square("a", 0.0);
    a.1["requiresEntitlement"] = "import".into();
    let doc = read(&[a]);
    let (root, _) = write(&doc);
    let new = &root["log"][0]["payload"];
    assert_eq!(new["requiresEntitlement"], "import");
    assert!(new["fillParams"].get("tatamiBackstitch").is_none());
    let fresh = write(&Document { ext: Default::default(), ..doc }).0;
    assert!(fresh["log"][0]["payload"]["fillParams"].get("tatamiBackstitch").is_some());
}

/// Its own designs keep what the program decides itself; from elsewhere a thread that would show is cut.
#[test]
fn threads_that_would_show_are_cut() {
    let mut doc = read(&[square("a", 0.0), square("b", 14.0)]);
    let cuts = |doc: &Document| write(doc).0["log"].as_array().unwrap().iter().filter(|e| e["type"] == "connection.set_override").count();
    for o in doc.objects.iter_mut().flatten() {
        o.after = Some(After::Auto);
    }
    assert_eq!(cuts(&doc), 0);
    doc.source.format = "test".into();
    assert_eq!(cuts(&doc), 1);
}

#[test]
fn nothing_changes_on_the_way_back() {
    let d = tempfile::tempdir().unwrap();
    let out = kit::round_trip(&plugin(), &sample(d.path()), d.path()).unwrap();
    assert_eq!(out.failed, Vec::<String>::new());
    let doc = plugin().read(&sample(d.path())).unwrap();
    assert_eq!((ids(&doc), codes(&doc.warnings)), (vec!["plate", "stem", "leaf"], vec![]));
}

/// Only a design that was put somewhere on purpose isn't in the middle of the hoop.
#[test]
fn a_design_is_in_the_middle_of_the_hoop_or_where_it_was_put() {
    let middle = |root: &Value| {
        let all: Vec<Vec<f64>> = root["log"].as_array().unwrap().iter().filter_map(|e| serde_json::from_value(e["payload"]["bounding_box"].clone()).ok()).collect();
        let edge = |i: usize, f: fn(f64, f64) -> f64| all.iter().map(|b| b[i]).reduce(f).unwrap();
        [(edge(0, f64::min) + edge(2, f64::max)) / 2.0, (edge(1, f64::min) + edge(3, f64::max)) / 2.0]
    };
    let near = |a: [f64; 2], b: [f64; 2]| (0..2).all(|i| (a[i] - b[i]).abs() <= 0.051);
    let mut doc = read(&[square("a", 40.0), square("b", 61.04)]);
    let own = write(&doc).0;
    assert_eq!(doc.hoop_center, Some([0.0, 0.0]));
    assert!(near(middle(&own), [54.52, 4.0]), "{:?}", middle(&own));
    // The same design from a program that has the middle of the hoop elsewhere: 14.52 mm to the left of the design, 6 mm below it. y points up here.
    doc.hoop_center = Some([40.0, 2.0]);
    assert!(near(middle(&write(&doc).0), [14.52, 6.0]));
    doc.hoop_center = None;
    let moved = write(&doc).0;
    assert!(near(middle(&moved), [0.0, 0.0]), "{:?}", middle(&moved));
    // Moved as a whole, and not turned: the same distance, size and angle.
    let of = |root: &Value, i: usize, k: usize| root["log"][i]["payload"]["bounding_box"][k].as_f64().unwrap();
    for k in 0..4 {
        assert!(((of(&own, 1, k) - of(&own, 0, k)) - (of(&moved, 1, k) - of(&moved, 0, k))).abs() < 1e-3);
    }
    assert_eq!(moved["log"][0]["payload"]["fillParams"]["angle"], own["log"][0]["payload"]["fillParams"]["angle"]);
    assert_eq!(read(&[square("a", -4.0)]).hoop_center, Some([0.0, 0.0]), "4 mm up");
}

/// A document from another program with these objects, all in one color.
fn other(objects: Value) -> Document {
    parse(&json!({"format": "embroidery-intent", "version": "1.0.0", "kind": "design", "source": {"format": "test"}, "warnings": [],
        "palette": [{"id": "a", "hex": "#c0b085"}], "objects": objects}).to_string()).unwrap()
}
fn bar(id: &str, x: f64, more: Value) -> Value {
    let side = |x: f64| format!("M {x},0 L {x},20");
    let mut o = json!({"id": id, "type": "satin", "thread": "a", "rails": [side(x), side(x + 3.0)], "stitch": {"spacing_mm": 0.4}});
    o.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    o
}

/// The wider, the closer: what Bold Bobbin comes to by itself is told to the others, and stays automatic here.
#[test]
fn automatic_spacing_says_what_it_comes_to() {
    let spacing = |wide: f64, set: Value| {
        let doc = read(&[column(&[[0.0, 0.0], [0.0, 20.0]], &[[wide, 0.0], [wide, 20.0]], set)]);
        let back = write(&doc).0["log"][0]["payload"]["fillParams"].clone();
        (doc.objects.unwrap()[0].stitch.as_ref().unwrap().spacing_mm.as_ref().unwrap().value().unwrap(), back)
    };
    let (narrow, back) = spacing(1.0, json!({"fillType": "satin", "satinSpacing": 0.7}));
    assert_eq!((narrow, &back["satinSpacingMode"], &back["satinSpacing"]), (0.49, &json!("auto"), &json!(0.7)));
    assert_eq!(spacing(5.0, json!({"fillType": "satin"})).0, 0.37);
    assert_eq!(spacing(5.0, json!({"fillType": "satin", "satinAutoSpacingPct": 200})).0, 0.74);
    assert_eq!(spacing(5.0, json!({"fillType": "satin", "satinSpacingMode": "fixed", "satinSpacing": 0.5})).0, 0.5);
}

/// Left alone it starts and ends where it likes, and then jumps to the next object.
#[test]
fn a_satin_ends_on_the_way_to_the_next() {
    let (root, _) = write(&other(json!([bar("a", 0.0, json!({})), bar("b", 5.0, json!({"entry": [6.5, 20.0]})), bar("c", -5.0, json!({}))])));
    let at = |i: usize, k: &str| { let p = &root["log"][i]["payload"]["fillParams"][k]; [p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()] };
    // The design is in the middle of the hoop now, so only the way from one to the next is compared.
    let way = |p: [f64; 2], q: [f64; 2]| [q[0] - p[0], q[1] - p[1]];
    assert_eq!(way(at(0, "exitPoint"), at(1, "entryPoint")), [3.5, 0.0]);
    assert_eq!(way(at(1, "entryPoint"), at(1, "exitPoint")), [-1.5, 0.0]);
    // The first and the last thread come from nowhere and go nowhere.
    let said = |i: usize, k: &str| !root["log"][i]["payload"]["fillParams"][k].is_null();
    assert_eq!([said(0, "entryPoint"), said(2, "entryPoint"), said(2, "exitPoint")], [false, true, false]);
    // Its own are left alone.
    let own = read(&[column(&[[0.0, 0.0], [0.0, 20.0]], &[[5.0, 0.0], [5.0, 20.0]], json!({"fillType": "satin"}))]);
    assert!(write(&own).0["log"][0]["payload"]["fillParams"].get("exitPoint").is_none());
}

/// It only stops for another color.
#[test]
fn a_stop_gets_a_color_that_looks_the_same() {
    let stop = json!({"after": "stop"});
    let (root, said) = write(&other(json!([bar("a", 0.0, stop.clone()), bar("b", 5.0, json!({})), bar("c", 10.0, stop), bar("d", 15.0, json!({}))])));
    let colors: Vec<&str> = (0..4).map(|i| root["log"][i]["payload"]["color"].as_str().unwrap()).collect();
    assert_eq!(colors, ["#c0b085", "#c0b084", "#c0b084", "#c0b085"]);
    assert_eq!(root["genesis"]["palette"].as_array().unwrap().len(), 2);
    assert_eq!(codes(&said), ["color-changed"; 2]);
}

/// A thread that goes back over the satin it comes from shows. One that the next object covers doesn't.
#[test]
fn threads_that_show_are_cut() {
    let cut = |next: Value| {
        let (root, _) = write(&other(json!([bar("a", 0.0, json!({})), next])));
        root["log"].as_array().unwrap().iter().any(|e| e["type"] == "connection.set_override" && e["payload"]["type"] == "trim")
    };
    let run = |d: &str| json!({"id": "r", "type": "run", "thread": "a", "path": d, "stitch": {"length_mm": 2.5}});
    assert!(cut(run("M 1,12 L 1,5")));
    assert!(!cut(run("M 2.5,20 L 9,20")));
    assert!(!cut(json!({"id": "f", "type": "fill", "thread": "a", "areas": [{"outline": "M -1,10 L 9,10 L 9,30 L -1,30 Z"}], "entry": [1.0, 15.0], "stitch": {"spacing_mm": 0.3}})));
}
