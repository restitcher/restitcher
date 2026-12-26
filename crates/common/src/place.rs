//! Where a design is on the hoop. Most programs put it in the middle unless the file says otherwise, so only another place is written down.
use crate::geometry::{parse, round2, Matrix, Path};
use embroidery_intent::{Document, Point, Severity, Warning, PLACE_LOST};

/// Closer to the middle than this, in mm, a design is in the middle.
const NEAR: f64 = 0.05;

/// The middle of everything that is drawn.
fn middle(doc: &Document) -> Result<Option<Point>, String> {
    let mut all: Vec<Point> = vec![];
    for o in doc.walk() {
        let areas = o.areas.iter().chain(&o.outline).map(|a| &a.outline);
        // The drawing of a motif is around 0,0; its finished lines are among the objects.
        for d in areas.chain(o.rails.iter().flatten()).chain(&o.center).chain(&o.path) {
            all.extend(parse(d, Matrix::scale(1.0, 1.0))?.iter().flat_map(Path::points));
        }
        all.extend(&o.points);
    }
    let edge = |i: usize, f: fn(f64, f64) -> f64| all.iter().map(|p| p[i]).reduce(f);
    let one = |i| Some((edge(i, f64::min)? + edge(i, f64::max)?) / 2.0);
    Ok(one(0).zip(one(1)).map(|(x, y)| [x, y]))
}

/// For a reader: the file says that the middle of the hoop is here.
pub fn put(doc: &mut Document, hoop: Point) -> Result<(), String> {
    let away = middle(doc)?.filter(|m| (0..2).any(|i| (m[i] - hoop[i]).abs() >= NEAR));
    doc.hoop_center = away.map(|_| round2(hoop));
    Ok(())
}

/// For a writer whose program always puts a design in the middle: what to say, if that isn't where it was.
pub fn lost(doc: &Document, program: &str) -> Option<Warning> {
    let text = format!("where the design was on the hoop: {program} puts every design in the middle");
    doc.hoop_center.map(|_| Warning::new(PLACE_LOST, Severity::Lost, None, text))
}

/// For a writer: the middle of the hoop. Without a place of its own that is the middle of the design, to a whole tenth of a millimetre, so
/// that a design moved there keeps its exact points.
pub fn hoop(doc: &Document) -> Result<Point, String> {
    Ok(match doc.hoop_center {
        Some(p) => p,
        None => middle(doc)?.unwrap_or_default().map(|v| (v * 10.0).round() / 10.0),
    })
}
