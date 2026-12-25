//! Reads and writes Bold Bobbin designs (.vemb): a zip file with `document.json` in it.
//! Its maker is fine with this plugin. Written from files made with the program, without code from it.

mod parts;
mod read;
mod replay;
mod write;
mod zip;

use embroidery_intent::{Document, Warning};
use plugin_common::Plugin;
use std::path::Path;
use std::process::ExitCode;

const INFO: &str = concat!(r#"{
  "contract": 1,
  "version": ""#, env!("CARGO_PKG_VERSION"), r#"",
  "id": "vemb",
  "name": "Bold Bobbin",
  "extensions": [".vemb"],
  "reads": {"design": ["satin", "fill", "run", "manual", "lettering"]},
  "writes": {"design": ["satin", "fill", "run", "manual"]}
}"#);

/// The file in the zip that has the design.
const DOCUMENT: &str = "document.json";

fn read(file: &Path) -> Result<Document, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let text = zip::entry(&bytes, DOCUMENT)?;
    read::read(&serde_json::from_slice(&text).map_err(|e| format!("{DOCUMENT}: {e}"))?)
}

fn write(doc: &Document, file: &Path) -> Result<Vec<Warning>, String> {
    let (json, warnings) = write::write(doc)?;
    let bytes = zip::pack(DOCUMENT, json.to_string().as_bytes());
    std::fs::write(file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(warnings)
}

fn main() -> ExitCode {
    Plugin { info: INFO, read: Some(read), write: Some(write), recognizes: None }.run()
}
