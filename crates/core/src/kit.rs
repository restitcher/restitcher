//! The test kit: what does a plugin keep, and what does it lose without saying so?

use crate::{fit, plugin::Plugin, Error};
use embroidery_intent::{Area, Document, Kind, Object, ObjectKind, Point, Severity, Size, Stitch, Thread, PLACE_LOST};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Default)]
pub struct Outcome {
    pub passed: Vec<String>,
    pub failed: Vec<String>,
}

/// Reads the sample, writes it, reads that again. Every difference must have been announced by the writer.
pub fn round_trip(plugin: &Plugin, sample: &Path, folder: &Path) -> Result<Outcome, Error> {
    let mut out = Outcome::default();
    let mut first = plugin.read(sample)?;
    out.passed.push(format!("reads {}, and the result follows the format", sample.display()));
    if plugin.info.writes.is_empty() {
        out.passed.push("read-only, so nothing more to check".into());
        return Ok(out);
    }
    first.warnings.clear();
    let mut announced = fit(&mut first, plugin, false)?;
    let name = sample.file_name().unwrap_or_default().to_string_lossy().trim_end_matches(".xz").to_string();
    announced.extend(crate::save(&first, plugin, &folder.join(&name), true)?);
    let mut second = plugin.read(&folder.join(&name))?;
    second.warnings.clear();
    let mut found = vec![];
    compare(&strip(&first), &strip(&second), "", &mut found);
    let known: Vec<&str> =
        announced.iter().filter(|w| w.severity != Severity::Info).filter_map(|w| w.object.as_deref()).collect();
    let count = first.walk().len();
    for f in found {
        match object_at(&first, &f) {
            Some(id) if known.contains(&id) => out.passed.push(format!("announced: {f}")),
            _ => out.failed.push(f),
        }
    }
    if out.failed.is_empty() {
        out.passed.push(format!("{count} objects come back the same, or the writer said what changed"));
    }
    Ok(out)
}

/// Where a design is on the hoop has to survive the way from every plugin to every other one, and back to itself: in the middle if nobody chose
/// a place, or as far from the middle as it was. A writer that can't keep a place says so with the code `place-lost`.
pub fn place(plugins: &[&Plugin], folder: &Path) -> Result<Outcome, Error> {
    /// More than one step of the coarsest file, less than anyone would see.
    const CLOSE: f64 = 0.15;
    let writers: Vec<&&Plugin> = plugins.iter().filter(|p| p.info.writes.contains_key(&Kind::Design) && p.info.reads.contains_key(&Kind::Design)).collect();
    let mut out = Outcome::default();
    for (a, b) in writers.iter().flat_map(|a| writers.iter().map(move |b| (a, b))) {
        // Near a corner of a page, as in a drawing; and both near and far from the middle.
        for away in [None, Some([20.8, -7.3]), Some([-33.3, 12.2]), Some([0.0, 41.0]), Some([0.4, -0.2])] {
            let mut doc = framed(away);
            let mut kept = away;
            for (n, p) in [a, b].into_iter().enumerate() {
                let end = p.info.extensions.first().map_or("", String::as_str);
                let file = folder.join(format!("place-{n}{end}"));
                if p.write(&doc, &file)?.iter().any(|w| w.code == PLACE_LOST) {
                    kept = None;
                }
                doc = p.read(&file)?;
            }
            let name = format!("{} to {}, {}", a.info.id, b.info.id, away.map_or("no place".into(), |v| format!("{} and {} mm from the middle", v[0], v[1])));
            let is = off(&doc);
            let near = |x: Point, y: Point| (0..2).all(|i| (x[i] - y[i]).abs() < CLOSE);
            match (kept, is) {
                (None, None) if away.is_some() => out.passed.push(format!("{name}: announced that it goes to the middle")),
                (None, None) => out.passed.push(name),
                (Some(x), Some(y)) if near(x, y) => out.passed.push(name),
                _ => out.failed.push(format!("{name}: {is:?} instead of {kept:?}")),
            }
        }
    }
    Ok(out)
}

/// A frame of 60 by 30 mm with a filled square in it.
fn framed(away: Option<Point>) -> Document {
    let mut doc = Document::design("test");
    doc.palette = vec![Thread { id: "t".into(), hex: "#204080".into(), ..Default::default() }];
    let square = Area { outline: "M 120,50 L 140,50 L 140,60 L 120,60 Z".into(), ..Default::default() };
    let rows = Stitch { spacing_mm: Some(Size::Fixed(0.4)), angle_deg: Some(0.0), ..Default::default() };
    let thing = |id: &str, kind| Object { id: id.into(), thread: Some("t".into()), kind, ..Default::default() };
    doc.objects = Some(vec![
        Object { areas: vec![square], stitch: Some(rows), ..thing("square", ObjectKind::Fill) },
        Object { path: Some("M 100,40 L 160,40 L 160,70 L 100,70 L 100,40".into()), ..thing("frame", ObjectKind::Run) },
    ]);
    doc.hoop_center = away.map(|v| [130.0 - v[0], 55.0 - v[1]]);
    doc
}

/// How far the middle of the design is from the middle of the hoop. The frame has straight sides, so its corners are enough.
fn off(doc: &Document) -> Option<Point> {
    let hoop = doc.hoop_center?;
    let paths = doc.walk().into_iter().filter_map(|o| o.path.as_deref());
    let corners: Vec<Point> = paths.flat_map(|d| d.split(' ')).filter_map(|w| w.split_once(',')).filter_map(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?])).collect();
    let edge = |i: usize, f: fn(f64, f64) -> f64| corners.iter().map(|p| p[i]).reduce(f);
    let one = |i: usize| Some((edge(i, f64::min)? + edge(i, f64::max)?) / 2.0 - hoop[i]);
    Some([one(0)?, one(1)?])
}

/// The object a difference is in: "/objects/3/..." or "/font/glyphs/7/objects/0/...".
fn object_at<'a>(doc: &'a Document, at: &str) -> Option<&'a str> {
    let parts: Vec<&str> = at.split(['/', ':']).collect();
    let (list, i) = match parts.as_slice() {
        ["", "objects", i, ..] => (doc.objects.as_ref()?, i),
        ["", "font", "glyphs", g, "objects", i, ..] => (&doc.font.as_ref()?.glyphs.get(g.parse::<usize>().ok()?)?.objects, i),
        _ => return None,
    };
    list.get(i.parse::<usize>().ok()?).map(|o| o.id.as_str())
}

fn strip(doc: &Document) -> Value {
    let mut v = serde_json::to_value(doc).expect("a document is always JSON");
    v.as_object_mut().expect("an object").remove("source");
    v
}

/// Lists differences; numbers may be 0.002 apart, also inside path data.
pub fn compare(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if near(x.as_f64(), y.as_f64()) => {}
        (Value::String(x), Value::String(y)) if x == y || same_path(x, y) => {}
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                compare(p, q, &format!("{at}/{i}"), out);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                compare(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{at}/{k}"), out);
            }
        }
        _ if a == b => {}
        _ => {
            let show = |v: &Value| v.to_string().chars().take(80).collect::<String>();
            out.push(format!("{at}: {} became {}", show(a), show(b)));
        }
    }
}

fn near(a: Option<f64>, b: Option<f64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() <= 0.002)
}

fn same_path(a: &str, b: &str) -> bool {
    let split = |s: &str| s.split([' ', ',']).map(str::to_owned).collect::<Vec<_>>();
    let (a, b) = (split(a), split(b));
    a.first().is_some_and(|m| m == "M")
        && a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| x == y || near(x.parse().ok(), y.parse().ok()))
}
