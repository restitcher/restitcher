//! ZigZag's settings: words in the `id` of a shape or a group, such as `leaf_satin_s=0.4_trim`.

use std::collections::BTreeMap;

/// Settings by their short name. A word on its own is "1"; the stitch type is under `kind`.
pub type Set = BTreeMap<String, String>;

pub fn kind(word: &str) -> Option<&'static str> {
    Some(match word {
        "fill" | "tatami" => "fill",
        "satin" => "satin",
        "run" | "running" => "run",
        "skip" | "off" | "nostitch" => "skip",
        "contour" => "contour",
        "blanket" | "estitch" => "blanket",
        "couching" => "couching",
        "applique" | "appliqué" => "applique",
        "manual" => "manual",
        "meander" => "meander",
        "ripple" => "ripple",
        "cross" | "crossstitch" | "cross-stitch" => "cross",
        "tartan" | "plaid" => "tartan",
        "motif" => "motif",
        "photo" => "photo",
        _ => return None,
    })
}

/// Settings that are on when their name stands there alone.
const ALONE: [&str; 10] = ["border", "trim", "trimbefore", "spiral", "stop", "even", "overlap", "cut", "mitred", "nobg"];

fn short(key: &str) -> &str {
    match key {
        "angle" => "a",
        "d" | "spacing" | "density" => "s",
        "len" | "length" => "l",
        "underlay" => "u",
        "pull" => "pc",
        "repeats" => "r",
        "width" => "w",
        "thread" => "t",
        "order" => "o",
        "start" => "st",
        "end" => "en",
        k => k,
    }
}

/// A setting, or None for a word that belongs to the name.
pub fn setting(word: &str) -> Option<(String, String)> {
    let word = word.to_lowercase();
    if let Some(k) = kind(&word) {
        return Some(("kind".into(), k.into()));
    }
    if ALONE.contains(&word.as_str()) {
        return Some((word, "1".into()));
    }
    let (k, v) = word.split_once('=')?;
    let v = match v {
        "on" | "yes" | "true" => "1",
        "off" | "no" | "false" if k != "tack" => "0",
        v => v,
    };
    Some((short(k).into(), v.into()))
}

/// Everything an `id` says.
#[derive(Default, Debug)]
pub struct Words {
    pub name: String,
    /// For the shape itself.
    pub shape: Set,
    /// `stroke.` in front: only for the outline of a filled shape.
    pub stroke: Set,
}

impl Words {
    pub fn new(id: &str) -> Words {
        let mut w = Words::default();
        let mut name = vec![];
        let all = decode(id);
        for word in all.split([' ', '_', ',', ';']).filter(|w| !w.is_empty() && !w.starts_with('#')) {
            let bare = word.strip_prefix("stroke.");
            match setting(bare.unwrap_or(word)) {
                Some((k, v)) => {
                    if bare.is_some() { &mut w.stroke } else { &mut w.shape }.insert(k, v);
                }
                None => name.push(word),
            }
        }
        w.name = name.join(" ");
        w
    }
}

/// Illustrator can't keep every character in an id: `=` is `_x3D_` there.
fn decode(id: &str) -> String {
    let mut out = String::new();
    let mut rest = id;
    while let Some(i) = rest.find("_x") {
        let tail = &rest[i + 2..];
        let code = tail.find('_').filter(|n| (1..=6).contains(n)).and_then(|n| Some((n, char::from_u32(u32::from_str_radix(&tail[..n], 16).ok()?)?)));
        out += &rest[..i];
        rest = match code {
            Some((n, c)) => {
                out.push(c);
                &tail[n + 1..]
            }
            None => {
                out += "_x";
                tail
            }
        };
    }
    out + rest
}

/// `child` wins.
pub fn merged(parent: &Set, child: &Set) -> Set {
    let mut s = parent.clone();
    s.extend(child.clone());
    s
}

/// What a fabric changes about shapes that don't say it themselves, in millimetres.
#[derive(Clone, Copy)]
pub struct Fabric {
    pub id: &'static str,
    pub fill: f64,
    pub length: f64,
    pub fill_pull: f64,
    /// A line along the edge under every fill.
    pub walk: bool,
    pub under: f64,
    pub satin: f64,
    pub satin_pull: f64,
    /// Satins narrower than this have nothing under them.
    pub under_from: f64,
    pub run: f64,
}

#[rustfmt::skip]
pub const FABRICS: [Fabric; 8] = {
    const fn f(id: &'static str, n: [f64; 8], walk: bool) -> Fabric {
        let [fill, length, fill_pull, under, satin, satin_pull, under_from, run] = n;
        Fabric { id, fill, length, fill_pull, walk, under, satin, satin_pull, under_from, run }
    }
    [
        f("standard",         [0.25, 3.0, 0.2,  1.5, 0.4,  0.15, 1.5, 2.5], false),
        f("light-woven",      [0.32, 3.0, 0.25, 2.0, 0.42, 0.2,  1.5, 2.3], true),
        f("thin-cap",         [0.35, 3.0, 0.2,  2.0, 0.42, 0.2,  1.5, 2.2], true),
        f("structured-cap",   [0.3,  3.5, 0.15, 1.8, 0.4,  0.2,  1.5, 2.5], true),
        f("knit",             [0.3,  2.8, 0.3,  1.2, 0.38, 0.3,  1.0, 2.0], true),
        f("performance-knit", [0.38, 3.0, 0.35, 1.5, 0.42, 0.35, 1.0, 2.2], true),
        f("pile",             [0.3,  3.5, 0.35, 1.0, 0.36, 0.35, 1.0, 2.5], true),
        f("leather",          [0.45, 4.0, 0.1,  2.5, 0.5,  0.1,  2.0, 3.0], false),
    ]
};

impl Fabric {
    pub fn find(id: &str) -> Option<Fabric> {
        FABRICS.into_iter().find(|f| f.id == id)
    }
    /// Narrow satins are sewn more openly, wide ones a little closer.
    pub fn satin_spacing(&self, width: f64) -> f64 {
        self.satin
            * match width {
                w if w < 1.5 => 1.25,
                w if w < 2.5 => 1.1,
                w if w > 5.0 => 0.92,
                _ => 1.0,
            }
    }
    /// What lies under a satin of this width when nobody chose it.
    pub fn satin_underlay(&self, width: f64) -> &'static str {
        match width {
            w if w < self.under_from => "none",
            w if w <= 4.0 => "center",
            _ => "contour+zigzag",
        }
    }
    pub fn fill_underlay(&self) -> &'static str {
        if self.walk { "walk+rows" } else { "rows" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_an_id() {
        let w = Words::new("Big_leaf_satin_s=0.38_trim_stroke.run_stroke.t=FF0000_#2");
        assert_eq!(w.name, "Big leaf");
        assert_eq!((w.shape["kind"].as_str(), w.shape["s"].as_str(), w.shape["trim"].as_str()), ("satin", "0.38", "1"));
        assert_eq!((w.stroke["kind"].as_str(), w.stroke["t"].as_str()), ("run", "ff0000"));
        assert_eq!(Words::new("disc_fill_a_x3D_45_s_x3D_0_x2E_3").shape["s"], "0.3");
        assert_eq!(Words::new("_x_xyz_").name, "x xyz");
    }
}
