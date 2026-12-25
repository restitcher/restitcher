//! Fonts for ZigZag. It has no stitched font format of its own: it takes an ordinary font file and makes the stitches itself. So what
//! gets there is the outlines, the widths and the kerning.

use embroidery_intent::*;
use plugin_common::ttf::{only_lines, write as file, Style, CAPITALS, UNITS};

pub const NO_STITCHES: &str = "a .ttf file has only outlines, no stitches; there is nothing to convert. ZigZag opens it as it is";

pub fn write(doc: &Document) -> Result<(Vec<u8>, Vec<Warning>), String> {
    let font = doc.font.as_ref().ok_or("this is not a font")?;
    let lines = only_lines(font);
    let embedding = doc.ext.get("vemb").and_then(|e| e.get("embedding")).and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    // The original can be on the same computer, and many licenses keep its name for the original.
    let name = format!("{} Restitched", font.name);
    let made = file(font, &Style { name: &name, units: UNITS, size_mm: font.height_mm / CAPITALS, lines, embedding })?;
    let mut warnings = vec![Warning::new("stitches-left-out", Severity::Changed, None, if lines {
        "ZigZag gets the lines of the letters and chooses the stitch length itself"
    } else {
        "ZigZag gets the outlines of the letters and makes the satins and fills itself; directions, densities and underlay stay behind"
    })];
    warnings.push(Warning::new("font-renamed", Severity::Changed, None, format!("the font is called \"{name}\" there, so it isn't mixed up with the original")));
    warnings.extend(made.warnings);
    Ok((made.data, warnings))
}
