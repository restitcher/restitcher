//! Writes the letters of a font as an ordinary TrueType font: outlines, widths and kerning, no stitches.
//! After Microsoft's OpenType specification.

use crate::geometry::{parse, Matrix, Path};
use crate::overlap::whole;
use embroidery_intent::{Font, Glyph, ObjectKind, Point, Severity, Warning};
use std::collections::{BTreeMap, HashMap};

/// The usual number of units for outlines like these.
pub const UNITS: u16 = 2048;
/// Capitals are about this share of the letter size in most fonts.
pub const CAPITALS: f64 = 0.7;
/// A table for kerning says its own length in 16 bits.
const PAIRS: usize = 10_000;
const LARGEST: f64 = 32_000.0;

pub struct Style<'a> {
    pub name: &'a str,
    /// Units in the letter size: `UNITS`, or those of the font it was, so that its widths come out the same.
    pub units: u16,
    /// The letter size the shapes are drawn at. A program that is asked for 20 mm letters makes this 20 mm.
    pub size_mm: f64,
    /// A font of single lines: every line goes there and back, as an outline has to be closed.
    pub lines: bool,
    /// What the font allows (`fsType`), if its file said so.
    pub embedding: u16,
}

pub struct Written {
    pub data: Vec<u8>,
    /// For every letter of the font: its number in the file. None if it isn't in there.
    pub numbers: Vec<Option<u16>>,
    pub warnings: Vec<Warning>,
}

/// One letter in the file, in its own units, with y up.
struct Letter {
    chars: String,
    advance: u16,
    rings: Vec<Vec<[i16; 2]>>,
}

fn many(code: &str, severity: Severity, count: usize, text: String) -> Option<Warning> {
    (count > 0).then(|| Warning { count: Some(count as u32), ..Warning::new(code, severity, None, text) })
}

/// Is there nothing in this font but lines?
pub fn only_lines(font: &Font) -> bool {
    let mut all = font.glyphs.iter().flat_map(|g| &g.objects).peekable();
    all.peek().is_some() && all.all(|o| o.kind == ObjectKind::Run)
}

fn rings(g: &Glyph, lines: bool) -> Vec<Vec<Point>> {
    if !lines {
        return whole(&g.objects);
    }
    let all = g.objects.iter().filter_map(|o| parse(o.path.as_deref()?, Matrix::scale(1.0, 1.0)).ok()).flatten();
    let there_and_back = |p: Path| {
        let mut p = p.points();
        p.dedup();
        let back: Vec<Point> = p.iter().rev().skip(1).take(p.len().saturating_sub(2)).copied().collect();
        [p, back].concat()
    };
    all.map(there_and_back).collect()
}

pub fn write(font: &Font, style: &Style) -> Result<Written, String> {
    let k = f64::from(style.units) / style.size_mm;
    if !(k.is_finite() && k > 0.0) {
        return Err(format!("a letter size of {} mm makes no sense", style.size_mm));
    }
    let gap = font.letter_spacing_mm.unwrap_or(0.0);
    let width = |mm: f64| ((mm + gap) * k).round().clamp(0.0, LARGEST) as u16;
    let mut warnings = vec![];
    if gap != 0.0 {
        let text = "the fixed gap between letters is now part of each letter's width";
        warnings.push(Warning::new("letter-spacing-merged", Severity::Changed, None, text));
    }
    let space = width(font.space_mm.unwrap_or(font.height_mm / 2.0));
    let empty = |chars: &str, advance| Letter { chars: chars.into(), advance, rings: vec![] };
    // The first one is shown for letters the font doesn't have.
    let mut letters = vec![empty("", space), empty(" ", space)];
    let mut known: HashMap<&str, u16> = HashMap::from([(" ", 1)]);
    let mut numbers = vec![None; font.glyphs.len()];
    let mut order: Vec<usize> = (0..font.glyphs.len()).collect();
    // A letter with versions for several sizes has the outline of the smallest. Ligatures come last: they are made of the others.
    let size = |i: &usize| font.glyphs[*i].from_height_mm.unwrap_or(0.0);
    order.sort_by(|a, b| (font.glyphs[*a].char.chars().count() > 1).cmp(&(font.glyphs[*b].char.chars().count() > 1)).then(size(a).total_cmp(&size(b))));
    let (mut forms, mut joined) = (0, 0);
    for i in order {
        let g = &font.glyphs[i];
        if g.variant.is_some() || g.char.is_empty() {
            forms += 1;
            continue;
        }
        if g.char.chars().count() > 1 && g.char.chars().any(|c| !known.contains_key(c.to_string().as_str())) {
            joined += 1;
            continue;
        }
        if let Some(n) = known.get(g.char.as_str()) {
            if *n == 1 {
                letters[1].advance = width(g.advance_mm);
            }
            numbers[i] = Some(*n);
            continue;
        }
        let mut all = vec![];
        for ring in rings(g, style.lines) {
            let mut out: Vec<[i16; 2]> = vec![];
            for p in ring {
                let q = [p[0] * k, -p[1] * k].map(f64::round);
                if q.iter().any(|v| v.abs() > LARGEST / 2.0) {
                    return Err(format!("the letter \"{}\" is too large for a font file", g.char));
                }
                let q = q.map(|v| v as i16);
                if out.last() != Some(&q) {
                    out.push(q);
                }
            }
            if out.len() > if style.lines { 1 } else { 2 } {
                all.push(out);
            }
        }
        let number = u16::try_from(letters.len()).ok().filter(|n| *n < u16::MAX).ok_or("the font has too many letters")?;
        letters.push(Letter { chars: g.char.clone(), advance: width(g.advance_mm), rings: all });
        known.insert(&g.char, number);
        numbers[i] = Some(number);
    }
    warnings.extend(many("letter-left-out", Severity::Lost, forms, "other forms of a letter; a font file here has one shape per letter".into()));
    warnings.extend(many("letter-left-out", Severity::Lost, joined, "joined letters whose single letters aren't in the font".into()));

    let mut kerning: BTreeMap<(u16, u16), i16> = BTreeMap::new();
    let mut lost = 0;
    for p in &font.kerning {
        match (known.get(p.left.as_str()), known.get(p.right.as_str())) {
            (Some(l), Some(r)) => {
                kerning.insert((*l, *r), (p.mm * k).round().clamp(-LARGEST, LARGEST) as i16);
            }
            _ => lost += 1,
        }
    }
    warnings.extend(many("kerning-left-out", Severity::Lost, lost, "kerning of letters that aren't in the file".into()));
    let line = font.line_mm.unwrap_or(font.height_mm * 1.5) * k;
    Ok(Written { data: file(font, style, &letters, &known, &kerning, line, k), numbers, warnings })
}

fn file(font: &Font, style: &Style, letters: &[Letter], known: &HashMap<&str, u16>, kerning: &BTreeMap<(u16, u16), i16>, line: f64, k: f64) -> Vec<u8> {
    let corners = || letters.iter().flat_map(|l| &l.rings).flatten();
    let edge = |i: usize, f: fn(i16, i16) -> i16| corners().map(|p| p[i]).reduce(f).unwrap_or(0);
    let (low, high) = ([edge(0, i16::min), edge(1, i16::min)], [edge(0, i16::max), edge(1, i16::max)]);
    // Programs take the distance between two lines from these two.
    let line = line.clamp(1.0, LARGEST);
    let up = (f64::from(high[1]).clamp(line * 0.5, line * 0.9)).round() as i16;
    let down = up - line.round() as i16;

    let (mut glyf, mut loca, mut hmtx, mut most) = (vec![], Out::default(), Out::default(), (0, 0));
    for l in letters {
        loca.long(glyf.len() as u32);
        let left = l.rings.iter().flatten().map(|p| p[0]).min().unwrap_or(0);
        hmtx.word(l.advance).short(left);
        most = (most.0.max(l.rings.iter().map(Vec::len).sum()), most.1.max(l.rings.len()));
        glyf.extend(shape(l));
    }
    loca.long(glyf.len() as u32);
    let count = letters.len() as u16;

    let mut head = Out::default();
    head.long(0x0001_0000).long(0x0001_0000).long(0).long(0x5F0F_3CF5).word(0b1011).word(style.units);
    head.long(0).long(0).long(0).long(0); // made and changed: never, so the same font always gives the same file
    head.short(low[0]).short(low[1]).short(high[0]).short(high[1]).word(0).word(8).short(2).short(1).short(0);
    let mut hhea = Out::default();
    let widest = letters.iter().map(|l| l.advance).max().unwrap_or(0);
    hhea.long(0x0001_0000).short(up).short(down).short(0).word(widest).short(low[0]).short(0).short(high[0]).short(1);
    (0..7).for_each(|_| _ = hhea.word(0));
    hhea.word(count);
    let mut maxp = Out::default();
    maxp.long(0x0001_0000).word(count).word(most.0 as u16).word(most.1 as u16).word(0).word(0).word(2);
    (0..8).for_each(|_| _ = maxp.word(0));
    let mut post = Out::default();
    post.long(0x0003_0000).long(0).short(-150).short(100).long(0).long(0).long(0).long(0).long(0);
    let chars: BTreeMap<u32, u16> = {
        let single = known.iter().filter_map(|(c, n)| Some((c.chars().next().filter(|_| c.chars().count() == 1)? as u32, *n)));
        single.chain([(0xA0, 1)]).collect()
    };
    let capitals = (font.height_mm * k).round() as i16;
    let tables = [
        (b"GSUB", joined(letters, known)),
        (b"OS/2", os2(style, letters, &chars, up, down, high, low, capitals)),
        (b"cmap", cmap(&chars)),
        (b"glyf", glyf),
        (b"head", head.0),
        (b"hhea", hhea.0),
        (b"hmtx", hmtx.0),
        (b"kern", kern(kerning)),
        (b"loca", loca.0),
        (b"maxp", maxp.0),
        (b"name", names(font, style)),
        (b"post", post.0),
    ];
    pack(tables.into_iter().filter(|t| !t.1.is_empty()).collect())
}

#[derive(Default)]
struct Out(Vec<u8>);
impl Out {
    fn word(&mut self, v: u16) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn short(&mut self, v: i16) -> &mut Self {
        self.word(v as u16)
    }
    fn long(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    /// How many, and the same number again in the way these tables want it for a quick search.
    fn search(&mut self, n: usize, size: u16) -> &mut Self {
        let power = n.max(1).ilog2() as u16;
        let range = (1u16 << power).wrapping_mul(size);
        self.word(n as u16).word(range).word(power).word((n as u16).wrapping_mul(size).wrapping_sub(range))
    }
}

fn shape(l: &Letter) -> Vec<u8> {
    if l.rings.is_empty() {
        return vec![];
    }
    let all = || l.rings.iter().flatten();
    let edge = |i: usize, f: fn(i16, i16) -> i16| all().map(|p| p[i]).reduce(f).unwrap_or(0);
    let mut out = Out::default();
    out.short(l.rings.len() as i16).short(edge(0, i16::min)).short(edge(1, i16::min)).short(edge(0, i16::max)).short(edge(1, i16::max));
    let mut n = 0;
    for r in &l.rings {
        n += r.len();
        out.word((n - 1) as u16);
    }
    out.word(0);
    out.0.extend(all().map(|_| 1)); // every point is a corner
    for i in 0..2 {
        let mut last = 0;
        for p in all() {
            out.short(p[i] - last);
            last = p[i];
        }
    }
    while out.0.len() % 4 > 0 {
        out.0.push(0);
    }
    out.0
}

/// Which character is which letter, twice: in the way every program knows, and for characters beyond 65535.
fn cmap(chars: &BTreeMap<u32, u16>) -> Vec<u8> {
    let mut runs: Vec<(u32, u32, u16)> = vec![];
    for (&c, &n) in chars {
        match runs.last_mut() {
            Some((from, to, first)) if *to + 1 == c && u32::from(*first) + c - *from == u32::from(n) => *to = c,
            _ => runs.push((c, c, n)),
        }
    }
    let mut short: Vec<_> = runs.iter().filter(|r| r.1 < 0xFFFF).map(|r| (r.0 as u16, r.1 as u16, r.2)).collect();
    short.push((0xFFFF, 0xFFFF, 0));
    let mut old = Out::default();
    old.word(4).word((16 + 8 * short.len()) as u16).word(0).word(2 * short.len() as u16);
    let power = short.len().ilog2() as u16;
    old.word(2 << power).word(power).word(2 * short.len() as u16 - (2 << power));
    short.iter().for_each(|s| _ = old.word(s.1));
    old.word(0);
    short.iter().for_each(|s| _ = old.word(s.0));
    short.iter().for_each(|s| _ = old.word(s.2.wrapping_sub(s.0)));
    short.iter().for_each(|_| _ = old.word(0));
    let mut out = Out::default();
    out.word(0).word(2).word(3).word(1).long(20).word(3).word(10).long(20 + old.0.len() as u32);
    out.0.extend(old.0);
    out.word(12).word(0).long(16 + 12 * runs.len() as u32).long(0).long(runs.len() as u32);
    runs.iter().for_each(|r| _ = out.long(r.0).long(r.1).long(r.2.into()));
    out.0
}

fn kern(pairs: &BTreeMap<(u16, u16), i16>) -> Vec<u8> {
    let all: Vec<_> = pairs.iter().filter(|p| *p.1 != 0).collect();
    if all.is_empty() {
        return vec![];
    }
    let parts = all.chunks(PAIRS);
    let mut out = Out::default();
    out.word(0).word(parts.len() as u16);
    for part in parts {
        out.word(0).word((14 + 6 * part.len()) as u16).word(1).search(part.len(), 6);
        part.iter().for_each(|((l, r), v)| _ = out.word(*l).word(*r).short(**v));
    }
    out.0
}

/// "f" and "i" become "fi": one table with one list.
fn joined(letters: &[Letter], known: &HashMap<&str, u16>) -> Vec<u8> {
    let mut sets: BTreeMap<u16, Vec<(Vec<u16>, u16)>> = BTreeMap::new();
    for (n, l) in letters.iter().enumerate().filter(|l| l.1.chars.chars().count() > 1) {
        let parts: Vec<u16> = l.chars.chars().filter_map(|c| known.get(c.to_string().as_str()).copied()).collect();
        sets.entry(parts[0]).or_default().push((parts[1..].to_vec(), n as u16));
    }
    if sets.is_empty() {
        return vec![];
    }
    let mut out = Out::default();
    out.long(0x0001_0000).word(10).word(30).word(44);
    out.word(1).0.extend(b"DFLT");
    out.word(8).word(4).word(0).word(0).word(0xFFFF).word(1).word(0); // one script, one language, the first feature
    out.word(1).0.extend(b"liga");
    out.word(8).word(0).word(1).word(0);
    out.word(1).word(4).word(4).word(0).word(1).word(8); // one lookup of the kind that joins letters
    let mut table = Out::default();
    let start = 6 + 2 * sets.len();
    let mut body = Out::default();
    let mut places = vec![];
    for list in sets.values_mut() {
        list.sort_by_key(|l| std::cmp::Reverse(l.0.len())); // the longest first
        places.push(start + body.0.len());
        body.word(list.len() as u16);
        let mut at = 2 + 2 * list.len();
        for (rest, _) in list.iter() {
            body.word(at as u16);
            at += 4 + 2 * rest.len();
        }
        for (rest, n) in list.iter() {
            body.word(*n).word(rest.len() as u16 + 1);
            rest.iter().for_each(|r| _ = body.word(*r));
        }
    }
    table.word(1).word((start + body.0.len()) as u16).word(sets.len() as u16);
    places.iter().for_each(|p| _ = table.word(*p as u16));
    table.0.extend(body.0);
    table.word(1).word(sets.len() as u16);
    sets.keys().for_each(|k| _ = table.word(*k));
    out.0.extend(table.0);
    out.0
}

fn names(font: &Font, style: &Style) -> Vec<u8> {
    let plain: String = style.name.chars().filter(|c| c.is_ascii_alphanumeric()).take(50).collect();
    let license = font.license.clone().unwrap_or_default();
    let list = [
        (0, license.clone()),
        (1, style.name.to_string()),
        (2, "Regular".into()),
        (3, format!("Restitcher: {}", style.name)),
        (4, style.name.to_string()),
        (5, "Version 1.0".into()),
        (6, format!("{}-Regular", if plain.is_empty() { "Font".into() } else { plain })),
        (13, license),
    ];
    let list: Vec<(u16, Vec<u8>)> =
        list.into_iter().filter(|n| !n.1.is_empty()).map(|(id, t)| (id, t.encode_utf16().take(8000).flat_map(u16::to_be_bytes).collect())).collect();
    let mut out = Out::default();
    out.word(0).word(list.len() as u16).word(6 + 12 * list.len() as u16);
    let mut at = 0;
    for (id, t) in &list {
        out.word(3).word(1).word(0x409).word(*id).word(t.len() as u16).word(at);
        at += t.len() as u16;
    }
    list.into_iter().for_each(|(_, t)| out.0.extend(t));
    out.0
}

#[allow(clippy::too_many_arguments)]
fn os2(style: &Style, letters: &[Letter], chars: &BTreeMap<u32, u16>, up: i16, down: i16, high: [i16; 2], low: [i16; 2], capitals: i16) -> Vec<u8> {
    let average = letters.iter().map(|l| u32::from(l.advance)).sum::<u32>() / letters.len() as u32;
    let edge = |c: Option<(&u32, &u16)>| c.map_or(0, |c| (*c.0).min(0xFFFF) as u16);
    let mut out = Out::default();
    out.word(4).short(average as i16).word(400).word(5).word(style.embedding);
    (0..10).for_each(|_| _ = out.short(0)); // sub- and superscript, strikeout
    out.short(0);
    out.0.extend([0; 10]);
    out.long(1).long(0).long(0).long(0);
    out.0.extend(b"NONE");
    // Bit 7: the distance between lines is up - down.
    out.word(0b1100_0000).word(edge(chars.first_key_value())).word(edge(chars.last_key_value()));
    out.short(up).short(down).short(0).word(up.max(high[1]).max(0) as u16).word(down.min(low[1]).min(0).unsigned_abs());
    out.long(1).long(0).short(capitals / 2).short(capitals).word(0).word(32).word(8);
    out.0
}

fn pack(tables: Vec<(&[u8; 4], Vec<u8>)>) -> Vec<u8> {
    let sum = |d: &[u8]| d.chunks(4).fold(0u32, |s, c| s.wrapping_add(c.iter().enumerate().fold(0, |v, (i, b)| v | u32::from(*b) << (24 - 8 * i))));
    let mut out = Out::default();
    out.long(0x0001_0000).search(tables.len(), 16);
    let mut at = 12 + 16 * tables.len();
    let mut body = vec![];
    let mut head = 0;
    for (tag, data) in &tables {
        if *tag == b"head" {
            head = at;
        }
        out.0.extend(*tag);
        out.long(sum(data)).long(at as u32).long(data.len() as u32);
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
        at = 12 + 16 * tables.len() + body.len();
    }
    out.0.extend(body);
    let check = 0xB1B0_AFBAu32.wrapping_sub(sum(&out.0));
    out.0[head + 8..head + 12].copy_from_slice(&check.to_be_bytes());
    out.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use embroidery_intent::{Area, Kern, Object};
    use ttf_parser::{Face, GlyphId};

    fn letter(c: &str, advance_mm: f64, objects: Vec<Object>) -> Glyph {
        Glyph { char: c.into(), advance_mm, objects, ..Default::default() }
    }
    fn block(x: f64) -> Object {
        let outline = format!("M {x},0 L {},0 L {},-7 L {x},-7 Z", x + 2.0, x + 2.0);
        let holes = vec![format!("M {},-2 L {},-2 L {},-4 L {},-4 Z", x + 0.5, x + 1.5, x + 1.5, x + 0.5)];
        Object { kind: ObjectKind::Fill, areas: vec![Area { outline, holes }], ..Default::default() }
    }
    fn font() -> Font {
        let kern = |l: &str, r: &str, mm| Kern { left: l.into(), right: r.into(), mm };
        Font {
            name: "Test".into(),
            height_mm: 7.0,
            space_mm: Some(3.0),
            line_mm: Some(12.0),
            license: Some("OFL-1.1 © Somebody".into()),
            glyphs: vec![
                letter("fi", 8.0, vec![block(0.0), block(4.0)]),
                letter("f", 4.0, vec![block(0.0), block(1.0)]),
                letter("i", 3.5, vec![block(0.5)]),
                letter("𝄞", 5.0, vec![block(0.5)]),
                Glyph { from_height_mm: Some(50.0), ..letter("f", 4.0, vec![block(0.0)]) },
                Glyph { variant: Some("ss01".into()), ..letter("f", 4.0, vec![block(0.0)]) },
            ],
            kerning: vec![kern("f", "i", -0.5), kern("i", " ", 1.0), kern("f", "Q", 1.0)],
            ..Default::default()
        }
    }
    fn style(lines: bool) -> Style<'static> {
        Style { name: "Test Font", units: UNITS, size_mm: 10.0, lines, embedding: 4 }
    }

    /// The corners of a letter.
    #[derive(Default)]
    struct Pen(Vec<Vec<[f32; 2]>>);
    impl ttf_parser::OutlineBuilder for Pen {
        fn move_to(&mut self, x: f32, y: f32) {
            self.0.push(vec![[x, y]]);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.0.last_mut().unwrap().push([x, y]);
        }
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
            panic!("there are no curves")
        }
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
            panic!("there are no curves")
        }
        fn close(&mut self) {}
    }

    #[test]
    fn another_program_reads_what_we_wrote() {
        let made = write(&font(), &style(false)).unwrap();
        assert_eq!(made.numbers[4], made.numbers[1]); // both sizes are the same letter
        assert_eq!(made.numbers[5], None);
        let codes: Vec<_> = made.warnings.iter().map(|w| (w.code.as_str(), w.count)).collect();
        assert_eq!(codes, [("letter-left-out", Some(1)), ("kerning-left-out", Some(1))]);
        let face = Face::parse(&made.data, 0).unwrap();
        let units = |mm: f64| (mm * 204.8).round();
        let id = |c| face.glyph_index(c).unwrap();
        assert_eq!(Some(id('f').0), made.numbers[1]);
        assert_eq!(Some(id('𝄞').0), made.numbers[3]);
        assert_eq!(face.glyph_index('x'), None);
        assert_eq!(face.units_per_em(), UNITS);
        assert_eq!(f64::from(face.glyph_hor_advance(id('f')).unwrap()), units(4.0));
        assert_eq!(f64::from(face.glyph_hor_advance(id(' ')).unwrap()), units(3.0));
        assert_eq!(id(' '), id('\u{a0}'));
        assert_eq!(f64::from(face.ascender() - face.descender() + face.line_gap()), units(12.0));
        assert_eq!(f64::from(face.capital_height().unwrap()), units(7.0));
        let name = |id| face.names().into_iter().find(|n| n.name_id == id).and_then(|n| n.to_string());
        assert_eq!((name(1).as_deref(), name(6).as_deref()), (Some("Test Font"), Some("TestFont-Regular")));
        assert_eq!(name(13).as_deref(), Some("OFL-1.1 © Somebody"));
        let table = face.tables().kern.unwrap().subtables.into_iter().next().unwrap();
        assert_eq!(table.glyphs_kerning(id('f'), id('i')).map(f64::from), Some(units(-0.5)));
        assert_eq!(table.glyphs_kerning(id('i'), id(' ')).map(f64::from), Some(units(1.0)));
        // Two blocks that overlap are one shape. Its edge and its hole run in opposite directions.
        let mut pen = Pen::default();
        face.outline_glyph(id('i'), &mut pen).unwrap();
        let turn = |r: &Vec<[f32; 2]>| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>();
        assert_eq!(pen.0.len(), 2);
        assert!(turn(&pen.0[0]) * turn(&pen.0[1]) < 0.0);
        let frame = face.glyph_bounding_box(id('i')).unwrap();
        assert_eq!([frame.x_min, frame.y_min, frame.x_max, frame.y_max].map(f64::from), [0.5, 0.0, 2.5, 7.0].map(units));
        let mut pen = Pen::default();
        face.outline_glyph(id('f'), &mut pen).unwrap();
        assert!(pen.0.iter().filter(|r| turn(r).signum() == turn(&pen.0[0]).signum()).count() == 1);
        // f and i, one after the other, are "fi".
        use ttf_parser::gsub::SubstitutionSubtable::Ligature;
        let lookup = face.tables().gsub.unwrap().lookups.get(0).unwrap();
        let Some(Ligature(l)) = lookup.subtables.get(0) else { panic!("not a table for joined letters") };
        let one = l.ligature_sets.get(l.coverage.get(id('f')).unwrap()).unwrap().get(0).unwrap();
        assert_eq!((one.components.get(0), Some(one.glyph.0)), (Some(id('i')), made.numbers[0]));
    }

    #[test]
    fn lines_go_there_and_back() {
        let line = |d: &str| Object { kind: ObjectKind::Run, path: Some(d.into()), ..Default::default() };
        let mut f = font();
        f.glyphs = vec![letter("L", 5.0, vec![line("M 0,-7 L 0,0 L 4,0")]), letter("I", 2.0, vec![line("M 1,-7 L 1,0")])];
        assert!(only_lines(&f) && !only_lines(&font()));
        let made = write(&f, &style(true)).unwrap();
        let face = Face::parse(&made.data, 0).unwrap();
        for (c, n) in [('L', 4), ('I', 2)] {
            let mut pen = Pen::default();
            face.outline_glyph(face.glyph_index(c).unwrap(), &mut pen);
            let ring = &pen.0[0][..pen.0[0].len() - 1]; // the reader closes it with the first point
            assert_eq!(ring.len(), n);
            assert!((1..n).all(|i| ring[i] == ring[n - i]), "{ring:?}");
        }
    }

    #[test]
    fn much_kerning_fits() {
        let mut f = font();
        let chars: Vec<String> = (0x4E00..0x4E00 + 150).filter_map(char::from_u32).map(String::from).collect();
        f.glyphs = chars.iter().map(|c| letter(c, 4.0, vec![block(0.0)])).collect();
        f.kerning = chars.iter().flat_map(|l| chars.iter().map(|r| Kern { left: l.clone(), right: r.clone(), mm: -0.1 })).collect();
        let made = write(&f, &style(false)).unwrap();
        let face = Face::parse(&made.data, 0).unwrap();
        let (l, r) = (GlyphId(made.numbers[149].unwrap()), GlyphId(made.numbers[148].unwrap()));
        let found: Vec<i16> = face.tables().kern.unwrap().subtables.into_iter().filter_map(|t| t.glyphs_kerning(l, r)).collect();
        assert_eq!(found, [-20]);
        assert_eq!(face.glyph_index('一'), Some(GlyphId(2)));
        assert_eq!(face.glyph_index(chars[149].chars().next().unwrap()), Some(l));
        assert!(write(&f, &Style { size_mm: 0.0, ..style(false) }).is_err());
        assert!(write(&f, &Style { size_mm: 0.1, ..style(false) }).is_err());
    }
}
