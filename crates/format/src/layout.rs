//! Sets words from a font. Only advances and kerning, the way every program does it.

use crate::*;
use std::collections::HashMap;

/// One lettering object holding the text and the finished shapes. `height_mm`: capital height; without it the font's own.
pub fn set_text(source: &Document, text: &str, height_mm: Option<f64>) -> Result<Document, String> {
    let font = source.font.as_ref().ok_or("this file is a design, not a font")?;
    // Some fonts are drawn larger than they may be sewn, so without a wish it is the drawn size, kept within the font's limits.
    let (low, high) = (font.min_height_mm.unwrap_or(0.0), font.max_height_mm.unwrap_or(f64::MAX));
    let height = height_mm.unwrap_or(font.height_mm.min(high).max(low));
    let k = height / font.height_mm;
    if !(k.is_finite() && k > 0.0) {
        return Err(format!("a letter height of {height} mm makes no sense"));
    }
    let mut doc = Document { palette: source.palette.clone(), source: source.source.clone(), ..Document::design(&source.source.format) };
    for (limit, name, bad) in [
        (font.min_height_mm, "smallest", font.min_height_mm.is_some_and(|m| height < m - 1e-6)),
        (font.max_height_mm, "largest", font.max_height_mm.is_some_and(|m| height > m + 1e-6)),
    ] {
        if bad {
            let text = format!("{height} mm is beyond the {name} size the font is made for, {} mm", limit.unwrap_or_default());
            doc.warnings.push(Warning::new("size-out-of-range", Severity::Info, None, text));
        }
    }
    // Later glyphs replace earlier ones only if they fit the height better.
    let mut glyphs: HashMap<&str, &Glyph> = HashMap::new();
    for g in font.glyphs.iter().filter(|g| g.variant.is_none() && g.from_height_mm.unwrap_or(0.0) <= height) {
        let old = glyphs.get(g.char.as_str()).map_or(-1.0, |o| o.from_height_mm.unwrap_or(0.0));
        if g.from_height_mm.unwrap_or(0.0) > old {
            glyphs.insert(&g.char, g);
        }
    }
    let kerning: HashMap<(&str, &str), f64> = font.kerning.iter().map(|p| ((p.left.as_str(), p.right.as_str()), p.mm)).collect();
    let longest = glyphs.keys().map(|c| c.chars().count()).max().unwrap_or(1);
    let mut shapes: Vec<Object> = vec![];
    let mut y = 0.0;
    let leftward = font.direction == Some(Direction::Rtl);
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        // The letters in the order they are typed; nothing for a space.
        let mut letters: Vec<(&str, Option<&Glyph>)> = vec![];
        let mut i = 0;
        while i < chars.len() {
            // The longest match first, so ligatures win.
            let found = (1..=longest.min(chars.len() - i)).rev().find_map(|n| {
                let part: String = chars[i..i + n].iter().collect();
                glyphs.get_key_value(part.as_str()).map(|(c, g)| (n, *c, *g))
            });
            i += found.map_or(1, |f| f.0);
            match found {
                Some((_, name, glyph)) => letters.push((name, Some(glyph))),
                None if chars[i - 1].is_whitespace() => letters.push((" ", None)),
                None => {
                    let text = format!("the font has no \"{}\"", chars[i - 1]);
                    doc.warnings.push(Warning::new("letter-missing", Severity::Lost, None, text));
                    letters.push(("", None));
                }
            }
        }
        if leftward {
            turn(&mut letters);
        }
        let (mut x, mut previous) = (0.0, None::<&str>);
        for (name, glyph) in letters {
            let typed = |p| if leftward && !(onward(p) && onward(name)) { (name, p) } else { (p, name) };
            x += previous.and_then(|p| kerning.get(&typed(p))).copied().unwrap_or(0.0);
            if let Some(glyph) = glyph {
                for o in &glyph.objects {
                    let mut o = o.clone();
                    o.id = format!("{}-{}", shapes.len() + 1, o.id);
                    o.group = Some(name.to_string());
                    move_object(&mut o, k, [x * k, y * k])?;
                    shapes.push(o);
                }
            }
            if !name.is_empty() {
                x += glyph.map_or(font.space_mm.unwrap_or(font.height_mm / 2.0), |g| g.advance_mm) + font.letter_spacing_mm.unwrap_or(0.0);
            }
            previous = Some(name).filter(|n| !n.is_empty());
        }
        y += font.line_mm.unwrap_or(font.height_mm * 1.5);
    }
    // One color through the whole word before the next, if the font says which part belongs to which layer.
    shapes.sort_by_key(|o| o.layer.unwrap_or(0));
    shapes.iter_mut().for_each(|o| o.layer = None);
    doc.objects = Some(vec![Object {
        id: "text".into(),
        kind: ObjectKind::Lettering,
        text: Some(Text { value: text.into(), font: font.name.clone(), height_mm: Some(height), ..Default::default() }),
        objects: Some(shapes),
        ..Default::default()
    }]);
    Ok(doc)
}

/// Does it run to the right, also in a text that runs to the left? Numbers and Latin letters do.
fn onward(name: &str) -> bool {
    let first = name.chars().next();
    first.is_some_and(|c| c.is_numeric() || c.is_alphabetic() && !matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'))
}

/// From the order they are typed to the order they stand in, for a text that runs to the left.
fn turn(letters: &mut [(&str, Option<&Glyph>)]) {
    letters.reverse();
    for word in letters.chunk_by_mut(|a, b| onward(a.0) && onward(b.0)) {
        if word.len() > 1 {
            word.reverse();
        }
    }
}

/// Shapes and widths grow with the letters; densities, stitch lengths and insets stay as they are.
pub(crate) fn move_object(o: &mut Object, k: f64, by: Point) -> Result<(), String> {
    let r = |v: f64| (v * 1e4).round() / 1e4 + 0.0;
    let point = |p: Point| [r(p[0] * k + by[0]), r(p[1] * k + by[1])];
    let path = |d: &mut String| -> Result<(), String> {
        let parts: Result<Vec<String>, String> = d
            .split_whitespace()
            .map(|t| {
                let Some((x, y)) = t.split_once(',') else { return Ok(t.to_string()) };
                let n = |v: &str| v.parse::<f64>().map_err(|_| format!("bad number in a path: {t}"));
                let p = point([n(x)?, n(y)?]);
                Ok(format!("{},{}", p[0], p[1]))
            })
            .collect();
        *d = parts?.join(" ");
        Ok(())
    };
    let area = |a: &mut Area| std::iter::once(&mut a.outline).chain(&mut a.holes).try_for_each(&path);
    o.rails.iter_mut().flatten().chain(&mut o.center).chain(&mut o.path).chain(&mut o.guide).try_for_each(&path)?;
    o.areas.iter_mut().chain(&mut o.outline).try_for_each(area)?;
    o.rungs.iter_mut().flatten().chain(&mut o.points).chain(&mut o.entry).chain(&mut o.exit).for_each(|p| *p = point(*p));
    o.width_mm = o.width_mm.map(|w| r(w * k));
    if let Some(m) = &mut o.motif {
        // The drawing itself stays around 0,0.
        m.path = {
            let mut one = Object { path: Some(std::mem::take(&mut m.path)), ..Default::default() };
            move_object(&mut one, k, [0.0; 2])?;
            one.path.unwrap_or_default()
        };
        m.step_mm = r(m.step_mm * k);
        m.row_mm = m.row_mm.map(|v| r(v * k));
        m.shift_mm = m.shift_mm.map(|v| r(v * k));
    }
    o.objects.iter_mut().flatten().try_for_each(|c| move_object(c, k, by))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Document {
        let glyph = |c: &str, advance_mm: f64| Glyph {
            char: c.into(),
            advance_mm,
            objects: vec![Object { id: "s".into(), kind: ObjectKind::Run, path: Some("M 1,0 L 1,-10".into()), ..Default::default() }],
            ..Default::default()
        };
        let kern = |l: &str, r: &str| Kern { left: l.into(), right: r.into(), mm: -2.0 };
        let font = Font {
            name: "Test".into(),
            height_mm: 10.0,
            max_height_mm: Some(20.0),
            space_mm: Some(5.0),
            glyphs: vec![glyph("A", 8.0), glyph("V", 7.0), glyph("fi", 9.0), glyph("f", 4.0)],
            kerning: vec![kern("A", "V"), kern("V", "A")],
            ..Default::default()
        };
        Document { kind: Kind::Font, objects: None, font: Some(font), ..Document::design("test") }
    }
    fn starts(text: &str, height: Option<f64>) -> Vec<String> {
        let doc = set_text(&font(), text, height).unwrap();
        let shapes = doc.objects.unwrap()[0].objects.clone().unwrap();
        shapes.iter().map(|o| o.path.as_ref().unwrap().split(' ').nth(1).unwrap().to_string()).collect()
    }

    #[test]
    fn advance_kerning_space_and_ligature() {
        assert_eq!(starts("AVA", None), ["1,0", "7,0", "12,0"]);
        assert_eq!(starts("A VfiA", None), ["1,0", "14,0", "21,0", "30,0"]); // no kerning across the space
        assert_eq!(starts("AV", Some(20.0)), ["2,0", "14,0"]);
        assert_eq!(starts("A\nA", None), ["1,0", "1,15"]);
    }

    #[test]
    fn hebrew_runs_to_the_left_and_its_numbers_to_the_right() {
        let mut f = font();
        let set = f.font.as_mut().unwrap();
        set.direction = Some(Direction::Rtl);
        for (g, c) in set.glyphs.iter_mut().zip(["א", "ב", "1", "2"]) {
            g.char = c.into();
        }
        set.kerning = vec![Kern { left: "א".into(), right: "ב".into(), mm: -2.0 }];
        let doc = set_text(&f, "אב 12", None).unwrap();
        let all: Vec<(String, String)> = doc.objects.unwrap()[0].objects.clone().unwrap().into_iter().map(|o| (o.group.unwrap(), o.path.unwrap())).collect();
        // Widths: "1" 9, "2" 4, space 5, "ב" 7, "א" 8, and 2 less between the last two.
        let at = |x: f64| format!("M {x},0 L {x},-10");
        let expected = [("1", 1.0), ("2", 10.0), ("ב", 19.0), ("א", 24.0)].map(|(c, x)| (c.to_string(), at(x)));
        assert_eq!(all, expected);
    }

    #[test]
    fn a_word_is_sewn_layer_by_layer() {
        let mut f = font();
        for g in &mut f.font.as_mut().unwrap().glyphs {
            let more = |id: &str, layer| Object { id: id.into(), layer, ..g.objects[0].clone() };
            g.objects = vec![more("fill", None), more("line", Some(1)), more("back", Some(0))];
        }
        let doc = set_text(&f, "AV", None).unwrap();
        let shapes = doc.objects.unwrap()[0].objects.clone().unwrap();
        assert_eq!(shapes.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["1-fill", "3-back", "4-fill", "6-back", "2-line", "5-line"]);
        assert!(shapes.iter().all(|o| o.layer.is_none()));
    }

    #[test]
    fn a_motif_in_a_letter_grows_with_it() {
        let mut f = font();
        let line = f.font.as_ref().unwrap().glyphs[0].objects[0].clone();
        let motif = Motif { path: "M -1,0 L 1,0".into(), step_mm: 3.0, ..Default::default() };
        f.font.as_mut().unwrap().glyphs[0].objects =
            vec![Object { kind: ObjectKind::Motif, path: Some("M 0,0 L 5,0".into()), motif: Some(motif), objects: Some(vec![line]), ..Default::default() }];
        let o = set_text(&f, "AA", Some(20.0)).unwrap().objects.unwrap()[0].objects.clone().unwrap().remove(1);
        assert_eq!(o.path.as_deref(), Some("M 16,0 L 26,0"));
        let m = o.motif.unwrap();
        assert_eq!((m.path.as_str(), m.step_mm), ("M -2,0 L 2,0", 6.0));
    }

    #[test]
    fn missing_letters_and_sizes_are_reported() {
        let codes = |t: &str, h| set_text(&font(), t, h).unwrap().warnings.iter().map(|w| w.code.clone()).collect::<Vec<_>>();
        assert_eq!(codes("A?", None), ["letter-missing"]);
        assert_eq!(codes("A", Some(25.0)), ["size-out-of-range"]);
        assert!(set_text(&font(), "A", Some(0.0)).is_err());
        assert!(set_text(&Document::design("test"), "A", None).is_err());
    }
}
