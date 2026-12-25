use super::*;
use embroidery_intent::{Rows, Underlay, UnderlayKind};
use embroidery_intent::parse;

fn design(objects: Vec<Object>) -> Document {
    let mut doc = Document::design("test");
    let ids = (1..).map(|i| format!("o{i}"));
    doc.objects = Some(objects.into_iter().zip(ids).map(|(o, id)| Object { id, thread: o.thread.clone().or(Some("t".into())), ..o }).collect());
    doc
}
fn band(d: &str, width: f64) -> Object {
    Object { kind: ObjectKind::Satin, center: Some(d.into()), width_mm: Some(width), underlay: Some(Underlays::List(vec![])), ..Default::default() }
}
fn line(d: &str) -> Object {
    Object { kind: ObjectKind::Run, path: Some(d.into()), stitch: Some(Stitch { length_mm: Some(Size::Fixed(2.0)), ..Default::default() }), ..Default::default() }
}
fn area(outline: &str, holes: &[&str], s: Stitch) -> Object {
    let areas = vec![Area { outline: outline.into(), holes: holes.iter().map(|h| h.to_string()).collect() }];
    Object { kind: ObjectKind::Fill, areas, stitch: Some(s), ..Default::default() }
}
fn without_locks(mut o: Object) -> Object {
    let s = o.stitch.get_or_insert_default();
    (s.lock_start, s.lock_end) = (Some("none".into()), Some("none".into()));
    o
}
fn points(o: Object) -> Vec<Point> {
    let doc = design(vec![without_locks(o)]);
    let sewn = sew(&doc);
    assert!(sewn.parts[0].needles[1..].iter().all(|n| n.how == How::Sew), "a break");
    sewn.parts[0].needles.iter().map(|n| n.at).collect()
}
fn long(p: &[Point]) -> f64 {
    p.windows(2).map(|w| far(w[0], w[1])).sum()
}
fn close(a: Point, b: Point) -> bool {
    far(a, b) < 0.02
}

#[test]
fn a_line_keeps_its_corners() {
    let p = points(line("M 0,0 L 5,0 L 5,3"));
    assert_eq!(p.len(), 6, "{p:?}");
    assert!(close(p[3], [5.0, 0.0]) && close(p[5], [5.0, 3.0]));
    let mut twice = line("M 0,0 L 6,0");
    twice.stitch.as_mut().unwrap().repeats = Some(2);
    let p = points(twice);
    assert!(close(p[p.len() - 1], [0.0, 0.0]) && (long(&p) - 12.0).abs() < 1e-6);
    let mut bean = line("M 0,0 L 6,0");
    bean.stitch.as_mut().unwrap().bean = Some(1);
    let p = points(bean);
    assert!(close(p[p.len() - 1], [6.0, 0.0]) && (long(&p) - 18.0).abs() < 1e-6);
}

#[test]
fn a_satin_has_the_spacing_it_should() {
    let p = points(band("M 0,0 L 20,0", 4.0));
    let above: Vec<f64> = p.iter().filter(|p| p[1] < 0.0).map(|p| p[0]).collect();
    assert!(above.len().abs_diff(51) <= 1, "{}", above.len());
    assert!(above.windows(2).skip(1).take(40).all(|w| (w[1] - w[0] - 0.4).abs() < 0.01), "{above:?}");
    assert!(p.iter().all(|p| (p[1].abs() - 2.0).abs() < 1e-6));
}

#[test]
fn spacing_counts_at_a_right_angle_to_the_stitch() {
    // Slanted by 45 degrees: along the sides the stitches are further apart.
    let rails = Some(["M 0,0 L 20,0".into(), "M 4,4 L 24,4".into()]);
    let p = points(Object { kind: ObjectKind::Satin, rails, ..Default::default() });
    let above = p.iter().filter(|p| p[1] < 2.0).count() as f64;
    assert!((above - 20.0 / (0.4 * 2f64.sqrt())).abs() < 3.0, "{above}");
}

#[test]
fn wide_stitches_are_split_and_pull_goes_beyond_the_sides() {
    let mut o = band("M 0,0 L 10,0", 9.0);
    o.stitch = Some(Stitch { split_mm: Some(Size::Fixed(4.0)), pull_mm: Some([0.3, 0.1]), short_stitch_inset: Some(0.0), ..Default::default() });
    let p = points(o);
    assert!(p.windows(2).all(|w| far(w[0], w[1]) <= 4.01));
    let (low, high) = p.iter().fold((0f64, 0f64), |(l, h), p| (l.min(p[1]), h.max(p[1])));
    let mut ends = [-low, high];
    ends.sort_by(f64::total_cmp);
    assert!((ends[0] - 4.6).abs() < 0.01 && (ends[1] - 4.8).abs() < 0.01, "{ends:?}");
}

#[test]
fn a_satin_starts_and_ends_where_it_is_told() {
    let under = vec![Underlay { kind: UnderlayKind::Center, ..Default::default() }, Underlay { kind: UnderlayKind::Edge, ..Default::default() }, Underlay { kind: UnderlayKind::Zigzag, ..Default::default() }];
    for (entry, exit) in [(0.0, 30.0), (30.0, 0.0), (12.0, 30.0), (12.0, 0.0), (0.0, 20.0), (30.0, 9.0), (15.0, 15.0)] {
        for repeats in [1, 2] {
            let mut under = under.clone();
            under[0].repeats = Some(repeats);
            let o = Object { entry: Some([entry, 0.0]), exit: Some([exit, 0.0]), underlay: Some(Underlays::List(under)), ..band("M 0,0 L 30,0", 3.0) };
            let p = points(o);
            assert!((p[0][0] - entry).abs() < 0.7, "{entry} {exit}: starts at {:?}", p[0]);
            assert!((p[p.len() - 1][0] - exit).abs() < 0.7, "{entry} {exit}: ends at {:?}", p[p.len() - 1]);
            // Nothing is sewn twice on top.
            assert!((long(&p) - 3.0 * 2.0 * 75.0) < 300.0, "{entry} {exit}: {}", long(&p));
        }
    }
}

#[test]
fn a_ring_ends_where_it_begins() {
    let o = Object { rails: Some(["M 0,0 L 20,0 L 20,20 L 0,20 Z".into(), "M 3,3 L 17,3 L 17,17 L 3,17 Z".into()]), kind: ObjectKind::Satin, exit: Some([18.5, 18.5]), ..Default::default() };
    let p = points(o);
    assert!(far(p[p.len() - 1], [18.5, 18.5]) < 2.5, "{:?}", p[p.len() - 1]);
    assert!(p.iter().all(|p| !(3.1..16.9).contains(&p[0]) || !(3.1..16.9).contains(&p[1])), "a thread over the hole");
}

#[test]
fn a_fill_covers_its_shape_once_and_keeps_out_of_the_hole() {
    let s = Stitch { spacing_mm: Some(Size::Fixed(0.4)), length_mm: Some(Size::Fixed(3.0)), ..Default::default() };
    for angle in [0.0, 30.0, 90.0, 217.0] {
        let p = points(area("M 0,0 L 40,0 L 40,30 L 0,30 Z", &["M 10,8 L 30,8 L 30,22 L 10,22 Z"], Stitch { angle_deg: Some(angle), ..s.clone() }));
        let rows = (40.0 * 30.0 - 20.0 * 14.0) / 0.4;
        assert!((0.99..1.12).contains(&(long(&p) / rows)), "{angle}: {} for {rows}", long(&p));
        let over = p.windows(2).flat_map(|w| (0..10).map(|k| line::mix(w[0], w[1], k as f64 / 10.0)));
        let bad = over.filter(|p| (10.5..29.5).contains(&p[0]) && (8.5..21.5).contains(&p[1])).count();
        assert_eq!(bad, 0, "{angle}: over the hole");
        assert!(p.windows(2).all(|w| far(w[0], w[1]) < 3.01));
    }
}

#[test]
fn ways_through_a_fill_are_covered_later() {
    // A comb: the rows of every tooth are sections of their own.
    let comb = "M 0,0 L 50,0 L 50,20 L 42,20 L 42,6 L 34,6 L 34,20 L 26,20 L 26,6 L 18,6 L 18,20 L 10,20 L 10,6 L 6,6 L 6,20 L 0,20 Z";
    let s = Stitch { spacing_mm: Some(Size::Fixed(0.4)), length_mm: Some(Size::Fixed(3.0)), angle_deg: Some(0.0), ..Default::default() };
    for exit in [None, Some([50.0, 20.0]), Some([25.0, 3.0]), Some([2.0, 19.0])] {
        let p = points(Object { entry: Some([0.0, 0.0]), exit, ..area(comb, &[], s.clone()) });
        // A stitch that isn't a row is a way (or a step along the edge). Rows have to come after it, close by.
        for i in 1..p.len() {
            let (a, b) = (p[i - 1], p[i]);
            if (a[1] - b[1]).abs() > 1.0 {
                let m = line::mix(a, b, 0.5);
                let later = p[i..].windows(2).any(|w| (w[0][1] - w[1][1]).abs() < 1e-6 && (w[0][1] - m[1]).abs() < 0.41 && w[0][0].min(w[1][0]) < m[0] + 0.01 && w[0][0].max(w[1][0]) > m[0] - 0.01);
                assert!(later, "{exit:?}: the way at {m:?} shows");
            }
        }
        if let Some(e) = exit {
            assert!(far(p[p.len() - 1], e) < 1.0, "{:?} instead of {e:?}", p[p.len() - 1]);
        }
    }
}

#[test]
fn between_objects() {
    let to = |x: f64, after| Object { after, ..line(&format!("M {x},0 L {},0", x + 4.0)) };
    let how = |after, gap: f64| {
        let doc = design(vec![without_locks(to(0.0, after)), without_locks(to(4.0 + gap, None))]);
        let s = sew(&doc);
        (s.parts[1].needles[0].how, s.parts[0].stop)
    };
    assert_eq!(how(None, 0.5), (How::Sew, false));
    assert_eq!(how(None, 5.0), (How::Cut, false));
    assert_eq!(how(Some(After::Trim), 0.0), (How::Cut, false));
    assert_eq!(how(Some(After::Stop), 0.0), (How::Cut, true));
    assert_eq!(how(Some(After::Jump), 5.0), (How::Jump, false));
    assert_eq!(how(Some(After::Sew), 40.0), (How::Sew, false));
    let doc = design(vec![to(0.0, None), Object { thread: Some("u".into()), ..to(4.0, None) }]);
    assert_eq!(sew(&doc).parts[1].needles[0].how, How::Cut, "another color");
}

#[test]
fn a_thread_is_locked_where_it_starts_and_ends() {
    let doc = design(vec![line("M 0,0 L 6,0")]);
    let sewn = sew(&doc);
    let x: Vec<f64> = sewn.parts[0].needles.iter().map(|n| (n.at[0] * 10.0).round() / 10.0).collect();
    assert_eq!(x, [0.0, 0.7, 0.0, 2.0, 4.0, 6.0, 5.3, 6.0]);
}

#[test]
fn nothing_is_left_out_in_silence() {
    let bad = |o: Object| {
        let doc = design(vec![o]);
        sew(&doc).warnings.iter().map(|w| w.code.clone()).collect::<Vec<_>>()
    };
    assert_eq!(bad(line("M 1,1")), ["not-sewn"]);
    assert_eq!(bad(line("nonsense")), ["not-sewn"]);
    assert_eq!(bad(line("M 0,0 L 1e300,5")), ["not-sewn"]);
    assert_eq!(bad(area("M 0,0 L 5,0 Z", &[], Stitch::default())), ["not-sewn"]);
    assert_eq!(bad(Object { kind: ObjectKind::Lettering, ..Default::default() }), ["not-sewn"]);
    let round = Stitch { rows: Some(Rows::Round), ..Default::default() };
    assert_eq!(bad(area("M 0,0 L 5,0 L 5,5 L 0,5 Z", &[], round)), ["rows-became-straight"]);
    let auto = Object { underlay: Some(Underlays::Auto("auto".into())), ..band("M 0,0 L 9,0", 2.0) };
    assert_eq!(bad(auto), ["auto-became-fixed"]);
}

#[test]
fn the_sample_sews() {
    let doc = parse(include_str!("../../../tests/synthetic/shapes.intent.json")).unwrap();
    let sewn = sew(&doc);
    assert_eq!((sewn.parts.len(), sewn.warnings.len()), (4, 0));
    assert!(sewn.parts.iter().all(|p| p.needles[0].how == How::Cut && p.underlay < p.needles.len()));
    assert!(sewn.parts[0].underlay > 100 && sewn.parts[1].underlay == 0 && sewn.parts[2].underlay > 20);
}

/// Shapes no one would draw: they may sew badly, but they have to end, and stay near where they are.
#[test]
fn odd_shapes_do_no_harm() {
    let mut seed = 7u64;
    let mut random = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    for round in 0..400 {
        // Whole millimeters, so that corners, edges and whole lines fall together.
        let mut path = |closed: bool| {
            let n = 2 + random(9);
            let p: Vec<String> = (0..n).map(|i| format!("{} {},{}", if i == 0 { "M" } else { "L" }, random(12), random(12))).collect();
            p.join(" ") + if closed { " Z" } else { "" }
        };
        let (a, b, c) = (path(round % 3 == 0), path(round % 3 == 0), path(true));
        let ends = [0, 1].map(|_| (random(2) == 0).then(|| [random(14) as f64, random(14) as f64]));
        let under = [UnderlayKind::Center, UnderlayKind::Edge, UnderlayKind::Zigzag, UnderlayKind::Rows].map(|kind| Underlay { kind, inset_mm: Some(random(3) as f64), repeats: Some(random(4) as u32), ..Default::default() });
        let s = Stitch { angle_deg: Some(random(8) as f64 * 45.0), spacing_mm: Some(Size::Fixed(0.3)), spacing_end_mm: (random(4) == 0).then_some(1.0), pull_mm: Some([random(5) as f64 - 3.0, 0.2]), ..Default::default() };
        let whole = Object { entry: ends[0], exit: ends[1], underlay: Some(Underlays::List(under.to_vec())), stitch: Some(s.clone()), ..Default::default() };
        let rungs = (0..random(4)).map(|_| [[random(12) as f64, random(12) as f64], [random(12) as f64, random(12) as f64]]).collect();
        let doc = design(vec![
            Object { kind: ObjectKind::Satin, rails: Some([a.clone(), b.clone()]), rungs, ..whole.clone() },
            Object { kind: ObjectKind::Satin, center: Some(a), width_mm: Some(random(9) as f64), ..whole.clone() },
            Object { kind: ObjectKind::Satin, outline: Some(Area { outline: c.clone(), holes: vec![] }), ..whole.clone() },
            Object { kind: ObjectKind::Fill, areas: vec![Area { outline: c, holes: vec![b.clone() + " Z"] }, Area { outline: b, holes: vec![] }], ..whole },
        ]);
        let sewn = sew(&doc);
        assert!(sewn.parts.iter().map(|p| p.needles.len()).sum::<usize>() < 60_000, "round {round}");
        assert!(sewn.parts.iter().flat_map(|p| &p.needles).flat_map(|n| n.at).all(|v| (-30.0..45.0).contains(&v)), "round {round}");
        assert_eq!(sewn.parts.len() + sewn.warnings.iter().filter(|w| w.code == "not-sewn").count(), 4, "round {round}");
        for p in &sewn.parts {
            assert!(p.needles.windows(2).all(|w| w[1].how != How::Sew || far(w[0].at, w[1].at) < LONGEST + 0.1), "round {round}: a stitch that is too long");
        }
    }
}

/// Settings written out are the ones that were used: sewn again, every stitch is in the same place.
#[test]
fn settled_objects_sew_the_same() {
    let outline = Area { outline: "M 0,0 L 30,0 L 30,4 L 0,4 Z".into(), holes: vec![] };
    let auto = || Some(Underlays::Auto("auto".into()));
    let doc = design(vec![
        Object { kind: ObjectKind::Satin, outline: Some(outline), underlay: auto(), ..Default::default() },
        Object { underlay: auto(), ..area("M 0,10 L 20,10 L 20,30 L 0,30 Z", &[], Stitch::default()) },
        band("M 0,40 L 20,40", 3.0),
        line("M 0,50 L 20,50"),
    ]);
    let (settled, warnings) = settle(doc.clone());
    assert_eq!(warnings.len(), 3);
    let (a, b) = (sew(&doc), sew(&settled));
    assert_eq!((a.warnings, b.warnings.len()), (warnings, 0));
    assert!(a.parts.iter().zip(&b.parts).all(|(a, b)| a.needles == b.needles && a.underlay == b.underlay && a.needles.len() > 5));
    assert!(settled.walk().iter().all(|o| matches!(o.underlay, Some(Underlays::List(_)))));
}

#[test]
fn a_wild_underlay_leaves_the_rest() {
    for wild in [1e9, 1e300] {
        let under = |kind| Some(Underlays::List(vec![Underlay { kind, inset_mm: Some(wild), ..Default::default() }]));
        for o in [area("M 0,0 L 20,0 L 20,20 L 0,20 Z", &[], Stitch::default()), band("M 0,0 L 20,0", 4.0)] {
            for kind in [UnderlayKind::Edge, UnderlayKind::Rows, UnderlayKind::Zigzag] {
                let doc = design(vec![Object { underlay: under(kind), ..o.clone() }]);
                let sewn = sew(&doc);
                assert!(sewn.parts[0].needles.len() > 20 && sewn.parts[0].needles.iter().flat_map(|n| n.at).all(|v| (-5.0..25.0).contains(&v)), "{kind:?}");
            }
        }
    }
}

#[test]
fn wild_pull_compensation_is_limited() {
    for wild in [1e9, -1e9, 1e300] {
        for o in [area("M 0,0 L 20,0 L 20,20 L 0,20 Z", &[], Stitch::default()), band("M 0,0 L 20,0", 4.0)] {
            let stitch = Stitch { pull_mm: Some([wild, 0.0]), pull_percent: Some([0.0, wild]), ..Default::default() };
            let doc = design(vec![Object { stitch: Some(stitch), ..o }]);
            let sewn = sew(&doc);
            assert_eq!(sewn.warnings.iter().filter(|w| w.code == "pull-limited").count(), 2);
            assert!(sewn.parts.iter().all(|p| p.needles.len() < 20_000));
        }
    }
}
