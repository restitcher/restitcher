//! What the plugins in this project share. No embroidery program is known here.

pub mod column;
pub mod geometry;
pub mod overlap;
pub mod pairs;
pub mod svg;
pub mod ttf;

use embroidery_intent::{Document, Warning};
use std::io::Read as _;
use std::path::Path;
use std::process::ExitCode;

type Read = fn(&Path) -> Result<Document, String>;
type Write = fn(&Document, &Path) -> Result<Vec<Warning>, String>;
type Recognizes = fn(&Path) -> Result<bool, String>;

/// What a plugin can do. `None`: it can't.
pub struct Plugin {
    /// The answer to `info`.
    pub info: &'static str,
    pub read: Option<Read>,
    pub write: Option<Write>,
    /// Is this file from the plugin's program? Only for plugins that say `"recognizes": true`.
    pub recognizes: Option<Recognizes>,
}

impl Plugin {
    fn answer(&self, words: &[&str]) -> Result<String, String> {
        const USE: &str = "use: info | read FILE | write FILE < document.json";
        let json = |v: serde_json::Result<String>| v.expect("a document is always JSON");
        let (verb, file) = match words {
            ["info"] => return Ok(self.info.into()),
            [verb, .., file] => (*verb, Path::new(file)),
            _ => return Err(USE.into()),
        };
        match (verb, self.read, self.write, self.recognizes) {
            ("read", Some(read), ..) => Ok(json(serde_json::to_string(&read(file)?))),
            ("recognizes", _, _, Some(ask)) => Ok(ask(file)?.to_string()),
            ("write", _, Some(write), _) => {
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
                let doc = embroidery_intent::parse(&text).map_err(|e| e.join("; "))?;
                Ok(json(serde_json::to_string(&write(&doc, file)?)))
            }
            _ => Err(USE.into()),
        }
    }

    pub fn run(&self) -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--key-file").collect();
        match self.answer(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        }
    }
}

pub fn text(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

pub fn save(file: &Path, text: &str) -> Result<(), String> {
    std::fs::write(file, text).map_err(|e| format!("{}: {e}", file.display()))
}
