//! Reads and writes Bold Bobbin designs (.vemb), a zip file with `document.json` in it, and fonts (.bbf), see `font.rs`.
//! Its maker is fine with this plugin. Written from files made with the program, without code from it.

mod font;
mod parts;
mod read;
mod replay;
mod write;
mod zip;

use embroidery_intent::{Document, Kind, Warning};
use plugin_common::Plugin;
use std::path::Path;
use std::process::ExitCode;

const INFO: &str = concat!(r#"{
  "contract": 1,
  "version": ""#, env!("CARGO_PKG_VERSION"), r#"",
  "id": "vemb",
  "name": "Bold Bobbin",
  "extensions": [".vemb", ".bbf"],
  "font_extensions": [".bbf"],
  "reads": {"design": ["satin", "fill", "run", "manual", "lettering"], "font": ["satin", "fill", "run"]},
  "writes": {"design": ["satin", "fill", "run", "manual"], "font": ["satin", "fill", "run"]}
}"#);

/// The file in the zip that has the design.
const DOCUMENT: &str = "document.json";

fn is_font(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("bbf"))
}

fn read(file: &Path) -> Result<Document, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    if is_font(file) {
        return font::read(&bytes);
    }
    let text = zip::entry(&bytes, DOCUMENT)?;
    read::read(&serde_json::from_slice(&text).map_err(|e| format!("{DOCUMENT}: {e}"))?)
}

fn write(doc: &Document, file: &Path) -> Result<Vec<Warning>, String> {
    if is_font(file) != (doc.kind == Kind::Font) {
        return Err("a font is saved as a .bbf file, a design as a .vemb file".into());
    }
    let (bytes, warnings) = if doc.kind == Kind::Font {
        font::write(doc)?
    } else {
        let (json, warnings) = write::write(doc)?;
        (zip::pack(DOCUMENT, json.to_string().as_bytes()), warnings)
    };
    std::fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(warnings)
}

fn main() -> ExitCode {
    Plugin { info: INFO, read: Some(read), write: Some(write), recognizes: None }.run()
}
