//! Reads and writes ZigZag designs, and writes fonts for it (`font.rs`). ZigZag saves ordinary drawings (SVG) and keeps its settings in the names of the shapes.
//! Written from the files and the documentation, without code from ZigZag.

mod font;
mod read;
mod tokens;
mod write;

use embroidery_intent::{Document, Kind, Warning};
use plugin_common::Plugin;
use std::path::Path;
use std::process::ExitCode;

const INFO: &str = concat!(r#"{
  "contract": 1,
  "version": ""#, env!("CARGO_PKG_VERSION"), r#"",
  "id": "zigzag",
  "name": "ZigZag",
  "extensions": [".zigzag.svg", ".svg", ".ttf"],
  "font_extensions": [".ttf"],
  "recognizes": true,
  "reads": {"design": ["satin", "fill", "run", "manual"]},
  "writes": {"design": ["satin", "fill", "run", "manual"], "font": ["satin", "fill", "run"]}
}"#);

fn is_font(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttf"))
}

fn read(file: &Path) -> Result<Document, String> {
    if is_font(file) {
        return Err(font::NO_STITCHES.into());
    }
    read::read(&plugin_common::text(file)?)
}

fn write(doc: &Document, file: &Path) -> Result<Vec<Warning>, String> {
    if is_font(file) != (doc.kind == Kind::Font) {
        return Err("a font is saved as a .ttf file, a design as an .svg file".into());
    }
    if doc.kind == Kind::Font {
        let (data, warnings) = font::write(doc)?;
        std::fs::write(file, data).map_err(|e| format!("{}: {e}", file.display()))?;
        return Ok(warnings);
    }
    let (svg, warnings) = write::write(doc)?;
    plugin_common::save(file, &svg)?;
    Ok(warnings)
}

fn recognizes(file: &Path) -> Result<bool, String> {
    Ok(!is_font(file) && read::recognizes(&plugin_common::text(file)?))
}

fn main() -> ExitCode {
    Plugin { info: INFO, read: Some(read), write: Some(write), recognizes: Some(recognizes) }.run()
}
