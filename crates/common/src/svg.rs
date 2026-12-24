//! Reading a drawing: page, transforms, simple shapes, colors.

use crate::geometry::Matrix;
use roxmltree::Node;
use std::collections::HashMap;
use std::rc::Rc;
use std::str::FromStr;

pub const INKSCAPE: &str = "http://www.inkscape.org/namespaces/inkscape";
pub const SODIPODI: &str = "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd";
pub const XLINK: &str = "http://www.w3.org/1999/xlink";
pub const MM_PER_PX: f64 = 25.4 / 96.0;

/// `tag.class#id` with what it sets, the strongest last.
struct Rule {
    tag: String,
    classes: Vec<String>,
    id: String,
    set: Vec<(String, String)>,
}

impl Rule {
    /// Plain selectors only; those that depend on where an element is are not read.
    fn new(selector: &str, set: &[(String, String)]) -> Option<Rule> {
        let mut r = Rule { tag: String::new(), classes: vec![], id: String::new(), set: set.to_vec() };
        if selector.is_empty() || selector.contains(|c: char| c.is_whitespace() || ">+~:[@".contains(c)) {
            return None;
        }
        let ends = selector.char_indices().filter(|(_, c)| ".#".contains(*c)).map(|(i, _)| i).chain([selector.len()]);
        let mut from = 0;
        for to in ends {
            let word = &selector[from..to];
            match word.as_bytes().first() {
                Some(b'.') => r.classes.push(word[1..].into()),
                Some(b'#') => r.id = word[1..].into(),
                Some(_) if word != "*" => r.tag = word.into(),
                _ => {}
            }
            from = to;
        }
        Some(r)
    }
    fn fits(&self, n: Node) -> bool {
        let has = |c: &String| n.attribute("class").is_some_and(|v| v.split_whitespace().any(|x| x == c));
        (self.tag.is_empty() || n.tag_name().name() == self.tag)
            && (self.id.is_empty() || n.attribute("id") == Some(&self.id))
            && self.classes.iter().all(has)
    }
}

/// What an element looks like, with what it takes over from the ones around it.
#[derive(Clone, Default)]
pub struct Style {
    pub set: HashMap<String, String>,
    sheet: Rc<Vec<Rule>>,
}

fn settings(text: &str) -> Vec<(String, String)> {
    let one = |(k, v): (&str, &str)| (k.trim().to_string(), v.split("!important").next().unwrap_or_default().trim().to_string());
    text.split(';').filter_map(|p| p.split_once(':')).map(one).collect()
}

impl Style {
    /// With the style sheets of the drawing. The second value: is there something in them that isn't read?
    pub fn new(root: Node) -> (Style, bool) {
        let (mut rules, mut unread) = (vec![], false);
        for n in root.descendants().filter(|n| n.tag_name().name() == "style") {
            let all: String = n.children().filter_map(|c| c.text()).collect();
            let text: String = all.split("/*").enumerate().map(|(i, p)| if i == 0 { p } else { p.split_once("*/").map_or("", |x| x.1) }).collect();
            for block in text.split('}').filter(|b| !b.trim().is_empty()) {
                let Some((selectors, set)) = block.split_once('{') else {
                    unread = true;
                    continue;
                };
                for one in selectors.split(',') {
                    match Rule::new(one.trim(), &settings(set)) {
                        Some(r) => rules.push(r),
                        None => unread = true,
                    }
                }
            }
        }
        rules.sort_by_key(|r: &Rule| (!r.id.is_empty(), r.classes.len(), !r.tag.is_empty()));
        (Style { set: HashMap::new(), sheet: Rc::new(rules) }, unread)
    }

    pub fn inherit(&self, node: Node) -> Style {
        let mut s = self.clone();
        s.set.remove("opacity"); // not taken over
        for k in ["fill", "stroke", "stroke-width", "fill-opacity", "stroke-opacity", "opacity", "display", "visibility", "marker-start"] {
            if let Some(v) = node.attribute(k) {
                s.set.insert(k.into(), v.trim().into());
            }
        }
        s.set.extend(self.sheet.iter().filter(|r| r.fits(node)).flat_map(|r| r.set.iter().cloned()));
        s.set.extend(settings(node.attribute("style").unwrap_or_default()));
        s
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.set.get(key).map(String::as_str)
    }

    pub fn hidden(&self) -> bool {
        self.get("display") == Some("none")
    }

    pub fn color(&self, key: &str, default: &str) -> Option<String> {
        let c = svgtypes::Color::from_str(self.get(key).unwrap_or(default)).ok()?;
        (c.alpha > 0).then(|| format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue))
    }

    /// How wide the stroke is, in the drawing's own units.
    pub fn width(&self) -> f64 {
        self.get("stroke-width").and_then(|w| svgtypes::Length::from_str(w).ok()).map_or(1.0, |l| l.number)
    }
}

pub fn open(svg: &str) -> Result<roxmltree::Document<'_>, String> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let xml = roxmltree::Document::parse_with_options(svg, options).map_err(|e| format!("not a readable SVG: {e}"))?;
    if xml.root_element().tag_name().name() != "svg" {
        return Err("not an SVG".into());
    }
    Ok(xml)
}

/// From the drawing's own units to millimetres. The origin stays where the file has it.
pub fn page(root: Node) -> Matrix {
    let mm = |k: &str| {
        let l = svgtypes::Length::from_str(root.attribute(k)?).ok()?;
        use svgtypes::LengthUnit as U;
        Some(l.number * match l.unit {
            U::Mm => 1.0,
            U::Cm => 10.0,
            U::In => 25.4,
            U::Pt => 25.4 / 72.0,
            U::Pc => 25.4 / 6.0,
            U::Percent | U::Em | U::Ex => return None,
            _ => MM_PER_PX,
        })
    };
    let view = root.attribute("viewBox").and_then(|v| svgtypes::ViewBox::from_str(v).ok());
    let scale = view.and_then(|v| {
        let s = [mm("width").map(|w| w / v.w), mm("height").map(|h| h / v.h)];
        s.into_iter().flatten().reduce(f64::min)
    });
    let s = scale.unwrap_or(MM_PER_PX);
    Matrix::scale(s, s)
}

pub fn transform(node: Node) -> Matrix {
    let t = node.attribute("transform").and_then(|t| svgtypes::Transform::from_str(t).ok());
    t.map_or(Matrix::scale(1.0, 1.0), |t| Matrix([t.a, t.b, t.c, t.d, t.e, t.f]))
}

/// Path data for the simple shapes too.
pub fn path_data(n: Node) -> Option<String> {
    let v = |k: &str| n.attribute(k).and_then(|s| svgtypes::Length::from_str(s).ok()).map_or(0.0, |l| l.number);
    let ellipse = |rx: f64, ry: f64| {
        let (x, y) = (v("cx"), v("cy"));
        format!("M {} {y} A {rx} {ry} 0 1 1 {} {y} A {rx} {ry} 0 1 1 {} {y} Z", x + rx, x - rx, x + rx)
    };
    Some(match n.tag_name().name() {
        "path" => n.attribute("d")?.to_string(),
        "rect" => {
            let (x, y, w, h) = (v("x"), v("y"), v("width"), v("height"));
            // One of the two radiuses is enough, and neither is more than half a side.
            let given = |k| n.attribute(k).filter(|r| *r != "auto").map(|_| v(k));
            let (rx, ry) = (given("rx").or(given("ry")).unwrap_or(0.0).min(w / 2.0), given("ry").or(given("rx")).unwrap_or(0.0).min(h / 2.0));
            if rx <= 0.0 || ry <= 0.0 {
                format!("M {x} {y} h {w} v {h} h {} Z", -w)
            } else {
                let arc = |dx: f64, dy: f64| format!("a {rx} {ry} 0 0 1 {dx} {dy}");
                let (a, b, c, d) = (arc(rx, ry), arc(-rx, ry), arc(-rx, -ry), arc(rx, -ry));
                let (across, down) = (w - 2.0 * rx, h - 2.0 * ry);
                format!("M {} {y} h {across} {a} v {down} {b} h {} {c} v {} {d} Z", x + rx, -across, -down)
            }
        }
        "circle" => ellipse(v("r"), v("r")),
        "ellipse" => ellipse(v("rx"), v("ry")),
        "line" => format!("M {} {} L {} {}", v("x1"), v("y1"), v("x2"), v("y2")),
        "polyline" => format!("M {}", n.attribute("points")?),
        "polygon" => format!("M {} Z", n.attribute("points")?),
        _ => return None,
    })
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::parse;

    #[test]
    fn a_rectangle_with_round_corners() {
        let of = |inside: &str| {
            let text = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><rect x=\"1\" y=\"2\" width=\"10\" height=\"6\" {inside}/></svg>");
            let xml = open(&text).unwrap();
            let d = path_data(xml.root_element().first_child().unwrap()).unwrap();
            let p = parse(&d, Matrix::scale(1.0, 1.0)).unwrap().remove(0);
            let points = p.points();
            let area = points.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs() / 2.0;
            (p.segs.len(), area)
        };
        assert_eq!(of(""), (3, 60.0));
        // The corners take 4 - pi square millimetres per square of the radius.
        assert!((of("rx=\"2\"").1 - (60.0 - 4.0 * (4.0 - std::f64::consts::PI))).abs() < 0.05);
        assert!((of("rx=\"99\"").1 - std::f64::consts::PI * 15.0).abs() < 0.3); // an ellipse
    }

    #[test]
    fn colors_from_a_style_sheet() {
        let text = "<svg xmlns=\"http://www.w3.org/2000/svg\"><style>/* x */ .a, .b{fill:#ff0000} path.a{fill:#00ff00} #c{fill:#0000ff!important} g > .d{fill:red}</style>\
                    <path class=\"b\"/><path class=\"x a\"/><path class=\"a\" id=\"c\"/><path class=\"a\" style=\"fill:#111111\"/><path fill=\"#222222\"/></svg>";
        let xml = open(text).unwrap();
        let (style, unread) = Style::new(xml.root_element());
        let paths = xml.root_element().children().filter(|n| n.has_tag_name(("http://www.w3.org/2000/svg", "path")));
        let colors: Vec<_> = paths.map(|n| style.inherit(n).color("fill", "black").unwrap()).collect();
        assert_eq!(colors, ["#ff0000", "#00ff00", "#0000ff", "#111111", "#222222"]);
        assert!(unread);
    }
}
