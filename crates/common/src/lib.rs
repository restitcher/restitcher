//! What the plugins in this project share. No embroidery program is known here, except by name.

pub mod column;
pub mod files;
pub mod geometry;
pub mod overlap;
pub mod pairs;
pub mod place;
pub mod png;
pub mod svg;
pub mod ttf;
pub mod zip;

use embroidery_intent::{Document, Warning};
use std::io::Read as _;
use std::path::Path;
use std::process::ExitCode;

/// Settings that stay behind. Said for people, who know a program by its name and not by the one in a file.
pub fn only(ext: &str) -> String {
    let name = match ext {
        "inkstitch" => "Ink/Stitch",
        "zigzag" => "ZigZag",
        "vemb" => "Bold Bobbin",
        _ => "the program it comes from",
    };
    format!("a few extra settings that only {name} has")
}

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
    /// The answer to the words after the program's name. `input` is what comes with `write`: the document.
    pub fn answer(&self, words: &[&str], input: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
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
                let doc = embroidery_intent::parse(&input()?).map_err(|e| e.join("; "))?;
                Ok(json(serde_json::to_string(&write(&doc, file)?)))
            }
            _ => Err(USE.into()),
        }
    }

    pub fn run(&self) -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--key-file").collect();
        let input = || {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
            Ok(text)
        };
        match self.answer(&args.iter().map(String::as_str).collect::<Vec<_>>(), input) {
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
    let data = files::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    String::from_utf8(data).map_err(|_| format!("{}: stream did not contain valid UTF-8", file.display()))
}

pub fn save(file: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    files::write(file, text).map_err(|e| format!("{}: {e}", file.display()))
}
