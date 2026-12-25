//! Reads and writes Ink/Stitch designs. Written from the file format (attribute names, defaults and
//! `docs/FORMAT.md`), without code from Ink/Stitch, which has a stricter license.

mod font;
mod read;
mod write;

use embroidery_intent::{Document, Kind, Warning};
use plugin_common::Plugin;
use std::path::Path;
use std::process::ExitCode;

const INFO: &str = concat!(r#"{
  "contract": 1,
  "version": ""#, env!("CARGO_PKG_VERSION"), r#"",
  "id": "inkstitch",
  "name": "Ink/Stitch",
  "extensions": [".svg", "font.json", "font.json.xz"],
  "reads": {"design": ["satin", "fill", "run", "manual"], "font": ["satin", "fill", "run", "manual"]},
  "writes": {"design": ["satin", "fill", "run", "manual"], "font": ["satin", "fill", "run", "manual"]}
}"#);

fn is_font(file: &Path) -> bool {
    file.file_name().is_some_and(|n| n.to_string_lossy().contains(".json"))
}

fn read_file(file: &Path) -> Result<Document, String> {
    if is_font(file) {
        return font::read(file);
    }
    read::read(&plugin_common::text(file)?)
}

fn write_file(doc: &Document, file: &Path) -> Result<Vec<Warning>, String> {
    if is_font(file) != (doc.kind == Kind::Font) {
        return Err("a font is saved as font.json, a design as an .svg file".into());
    }
    if doc.kind == Kind::Font {
        return font::write(doc, file);
    }
    let (svg, warnings) = write::write(doc)?;
    plugin_common::save(file, &svg)?;
    Ok(warnings)
}

fn main() -> ExitCode {
    Plugin { info: INFO, read: Some(read_file), write: Some(write_file), recognizes: None }.run()
}
