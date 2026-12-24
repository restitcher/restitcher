//! The test kit: what does a plugin keep, and what does it lose without saying so?

use crate::{fit, plugin::Plugin, Error};
use embroidery_intent::{Document, Severity};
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
