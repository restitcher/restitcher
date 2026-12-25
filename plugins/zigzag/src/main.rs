//! Reads and writes ZigZag designs. ZigZag saves ordinary drawings (SVG) and keeps its settings in the names of the shapes.
//! Written from the files and the documentation, without code from ZigZag.

mod read;
mod tokens;
mod write;

use embroidery_intent::{Document, Warning};
use plugin_common::Plugin;
use std::path::Path;
use std::process::ExitCode;

const INFO: &str = concat!(r#"{
  "contract": 1,
  "version": ""#, env!("CARGO_PKG_VERSION"), r#"",
  "id": "zigzag",
  "name": "ZigZag",
  "extensions": [".zigzag.svg", ".svg"],
  "recognizes": true,
  "reads": {"design": ["satin", "fill", "run", "manual"]},
  "writes": {"design": ["satin", "fill", "run", "manual"]}
}"#);

fn read(file: &Path) -> Result<Document, String> {
    read::read(&plugin_common::text(file)?)
}

fn write(doc: &Document, file: &Path) -> Result<Vec<Warning>, String> {
    let (svg, warnings) = write::write(doc)?;
    plugin_common::save(file, &svg)?;
    Ok(warnings)
}

fn recognizes(file: &Path) -> Result<bool, String> {
    Ok(read::recognizes(&plugin_common::text(file)?))
}

fn main() -> ExitCode {
    Plugin { info: INFO, read: Some(read), write: Some(write), recognizes: Some(recognizes) }.run()
}
