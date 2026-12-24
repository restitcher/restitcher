//! What reading and writing share: settings of an object, and points. Bold Bobbin counts y upwards.

use embroidery_intent::{Object, Point};
use plugin_common::geometry::{parse, round, Matrix, Path, Seg};
use serde_json::{json, Map, Value};

/// Thread stays connected over this distance, is only not cut up to the next, and is cut beyond it.
pub const CONNECTED: f64 = 3.0;
pub const JUMP: f64 = 10.0;
/// The satin border along a closed line, when the file doesn't say.
pub const BORDER: f64 = 2.0;

/// Which settings count for which kind of stitching; an object also keeps the ones of kinds it had before.
const FILL: &[&str] = &["tatami", "fillStitch", "fillUnderlay", "fillCentre", "stipple", "curved", "maze", "offset", "radial", "applique", "motifFill"];
const SATIN: &[&str] = &["satin", "center", "contour", "zigzag", "shortStitch", "motifColumn", "flexi", "runHand"];
const RUN: &[&str] = &["run", "pathConnection"];

pub struct Settings(Map<String, Value>);

impl Settings {
    pub fn new(kind: &str, all: impl IntoIterator<Item = (String, Value)>) -> Settings {
        let own = match kind {
            "satin" => SATIN,
            "running" => RUN,
            _ => FILL,
        };
        let plain = ["angle", "rowSpacing", "stitchLength", "staggers", "beanRepeats", "pullCompensation", "entryPoint", "exitPoint", "textConnection"];
        let fits = |k: &str| plain.contains(&k) || own.iter().any(|p| k.starts_with(p));
        Settings(all.into_iter().filter(|(k, v)| !v.is_null() && fits(k)).collect())
    }
    pub fn number(&mut self, key: &str) -> Option<f64> {
        self.0.remove(key)?.as_f64()
    }
    pub fn count(&mut self, key: &str) -> Option<u32> {
        self.number(key).map(|v| v.round().max(0.0) as u32)
    }
    pub fn yes(&mut self, key: &str) -> bool {
        self.0.remove(key).is_some_and(|v| v == true)
    }
    pub fn word(&mut self, key: &str) -> Option<String> {
        self.0.remove(key)?.as_str().map(Into::into)
    }
    pub fn point(&mut self, key: &str, m: Matrix) -> Option<Point> {
        point(&self.0.remove(key)?, m)
    }
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub fn is(&self, key: &str, v: &str) -> bool {
        self.0.get(key).is_some_and(|x| x == v)
    }
    /// What nobody asked for, without what is usual or means nothing here.
    pub fn rest(mut self) -> Map<String, Value> {
        for k in ["angle", "rowSpacing", "stitchLength", "staggers", "beanRepeats", "pullCompensation"] {
            self.0.remove(k);
        }
        self.0.retain(|k, v| *v != false && usual(k).as_ref() != Some(v));
        self.0
    }
}

/// Settings that came later: an object from an older version doesn't have them and is sewn the way it was then.
pub const NEWER: &[&str] = &["tatamiBackstitch", "satinUnderlayBands", "satinCornerMethod"];

/// What the program itself puts into every new object.
pub fn usual(key: &str) -> Option<Value> {
    Some(match key {
        "tatamiBackstitch" | "satinUnderlayBands" => "standard".into(),
        "runTolerance" => json!(0.07),
        "satinCornerMethod" => "miter".into(),
        "textConnection" => "auto".into(),
        _ => return None,
    })
}

pub fn point(v: &Value, m: Matrix) -> Option<Point> {
    Some(m.apply(v["x"].as_f64()?, v["y"].as_f64()?))
}

/// The place of an object, with y turned over.
pub fn matrix(v: Option<&Value>) -> Matrix {
    let list: Vec<f64> = v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).collect();
    Matrix::scale(1.0, -1.0).then(Matrix(list.try_into().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])))
}

pub fn path(contour: &Value, m: Matrix) -> Option<Path> {
    let nodes: Vec<&Value> = contour["points"].as_array()?.iter().collect();
    let closed = contour["closed"].as_bool().unwrap_or(true);
    let start = point(nodes.first()?, m)?;
    let mut out = Path { start, segs: vec![], closed };
    let ends = nodes.iter().skip(1).chain(closed.then(|| &nodes[0]));
    for (a, b) in nodes.iter().zip(ends) {
        let end = point(b, m)?;
        let (one, two) = (point(&a["handleOut"], m), point(&b["handleIn"], m));
        out.segs.push(if one.is_none() && two.is_none() { Seg::Line(end) } else { Seg::Curve(one.unwrap_or(point(a, m)?), two.unwrap_or(end), end) });
    }
    if closed && matches!(out.segs.last(), Some(Seg::Line(_))) {
        out.segs.pop(); // closing it draws that line
    }
    Some(out).filter(|p| !p.segs.is_empty())
}

pub fn xy(p: Point) -> Value {
    json!({"x": round(p[0]), "y": round(-p[1])})
}

pub fn contour(p: &Path, id: &str) -> Value {
    let near = |a: Point, b: Point| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
    let mut nodes = vec![node(p.start)];
    for s in &p.segs {
        if let Seg::Curve(a, b, _) = s {
            nodes.last_mut().expect("it has a start")["handleOut"] = xy(*a);
            let mut n = node(s.end());
            n["handleIn"] = xy(*b);
            nodes.push(n);
        } else {
            nodes.push(node(s.end()));
        }
    }
    // The last place of a closed line is its first one.
    if p.closed && nodes.len() > 1 && p.segs.last().is_some_and(|s| near(s.end(), p.start)) {
        let last = nodes.pop().expect("there are two");
        if let Some(h) = last.get("handleIn") {
            nodes[0]["handleIn"] = h.clone();
        }
    }
    json!({"id": id, "closed": p.closed, "points": nodes})
}

fn node(p: Point) -> Value {
    let mut n = xy(p);
    n["nodeType"] = "corner".into();
    n
}

/// Where the thread leaves one object and starts the next, as far as that can be told: the program works it out for fills.
pub fn way(a: &Object, b: &Object) -> Option<[Point; 2]> {
    let side = |o: &Object, k: usize, end: bool| {
        let line = parse(&o.rails.as_ref()?[k], Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()?.nodes();
        Some(line[if end { line.len() - 1 } else { 0 }])
    };
    let line = |o: &Object, end: bool| {
        let line = parse(o.path.as_ref()?, Matrix::scale(1.0, 1.0)).ok()?.into_iter().next()?.nodes();
        Some(line[if end { line.len() - 1 } else { 0 }])
    };
    // A satin starts in the middle of its first stitch and ends on the second side.
    let from = a.exit.or(a.points.last().copied()).or_else(|| line(a, true)).or_else(|| side(a, 1, true))?;
    let middle = || Some([side(b, 0, false)?, side(b, 1, false)?]).map(|[p, q]| [0, 1].map(|i| (p[i] + q[i]) / 2.0));
    let to = b.entry.or(b.points.first().copied()).or_else(|| line(b, false)).or_else(middle)?;
    Some([from, to])
}
