//! What a problem report holds, and `send`, which sends it when a person presses Send. The only other thing in Restitcher that uses the network is the look
//! for new versions (`crates/update`), and that one sends nothing.

use eframe::egui::{Color32, ColorImage};
use plugin_common::{files, png::png};
use restitcher_core::plugin::Plugin;
use std::path::{Path, PathBuf};

/// Where reports go: the address of the Worker in `reports/`, with `/report` at the end. While this is empty there is no inbox, and the app doesn't
/// offer to send anything.
pub const INBOX: &str = "https://reports.restitcher.workers.dev/report";
/// For people who'd rather write in public. Nothing about the design goes into this address.
pub const NEW_ISSUE: &str = "https://github.com/restitcher/restitcher/issues/new";

pub const PROBLEMS: [&str; 6] = ["Gaps", "Wrong direction", "Wrong colors", "Missing parts", "Won't open", "Something else"];
/// The inbox takes no more than this. Its own numbers are in `reports/worker.js`.
pub const MAX_FILE: u64 = 5 * 1024 * 1024;
pub const MAX_NOTE: usize = 4000;
pub const MAX_EMAIL: usize = 200;
const MAX_SAID: usize = 16 * 1024;

/// What the window knows about the design that a report could be about.
#[derive(Clone, Default)]
pub struct Case {
    pub file: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub from: Option<Plugin>,
    pub to: Option<Plugin>,
    pub is_font: bool,
    pub picture: Option<ColorImage>,
    /// What stood on the screen: warnings and errors.
    pub said: Vec<String>,
}

/// What the person filled in.
#[derive(Clone, Default)]
pub struct Answers {
    pub problems: [bool; PROBLEMS.len()],
    pub note: String,
    pub email: String,
    pub with_picture: bool,
    pub with_file: bool,
}

/// Exactly what is sent. The window shows `text` as it is.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Report {
    pub text: String,
    pub picture: Vec<u8>,
    pub file: Vec<u8>,
}

impl Case {
    /// A font can be a folder of files, and is hardly ever the user's to give away, so only designs are offered.
    pub fn design(&self) -> Option<&Path> {
        self.file.as_deref().filter(|f| !self.is_font && files::size(f).is_some())
    }

    /// Words that may say who or what the design is for: names of files and folders, and of the user.
    fn private(&self) -> Private {
        let mut p = Private::default();
        let home = ["HOME", "USERPROFILE"].iter().filter_map(std::env::var_os).map(PathBuf::from).find(|h| h.file_name().is_some());
        let mut names: Vec<String> = ["USER", "USERNAME", "LOGNAME"].iter().filter_map(|v| std::env::var(v).ok()).collect();
        for file in [&self.file, &self.output].into_iter().flatten() {
            p.paths.extend([Some(file.clone()), file.canonicalize().ok()].into_iter().flatten().map(|f| f.to_string_lossy().into_owned()));
            let inside = home.as_ref().and_then(|h| file.strip_prefix(h).ok()).unwrap_or(file);
            names.extend(inside.iter().map(|part| part.to_string_lossy().into_owned()));
            // of the file's own name also every word: an error may only say a part of it
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let plugin = if Some(file) == self.output.as_ref() { &self.to } else { &self.from };
            let end = known_ending(file, plugin.as_ref()).unwrap_or_default();
            let stem = name.len().checked_sub(end.len()).and_then(|n| name.get(..n)).unwrap_or(&name);
            names.push(stem.into());
            names.extend(stem.split(|c: char| !c.is_alphanumeric()).map(String::from));
        }
        // a folder called "a" says nothing about anyone, and that word is everywhere
        p.names.extend(names.into_iter().filter(|n| n.len() > 2));
        p.paths.sort_by_key(|s| std::cmp::Reverse(s.len()));
        p.names.sort_by_key(|s| std::cmp::Reverse(s.len()));
        p
    }
}

/// `.svg` and the like. Something longer after a dot could be a part of a name, so it isn't said.
fn known_ending(file: &Path, plugin: Option<&Plugin>) -> Option<String> {
    let name = file.file_name()?.to_string_lossy().to_lowercase();
    let known = plugin.iter().flat_map(|p| &p.info.extensions).map(|e| e.to_lowercase()).filter(|e| name.ends_with(e.as_str())).max_by_key(String::len);
    let short = || file.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).filter(|e| e.len() < 6 && e[1..].chars().all(|c| c.is_ascii_alphanumeric()));
    known.or_else(short)
}

impl Report {
    pub fn new(case: &Case, answers: &Answers, plugins: &[Plugin], broken: &[String]) -> Result<Report, String> {
        let mut r = Report::default();
        if let Some(p) = case.picture.as_ref().filter(|_| answers.with_picture) {
            let rgba: Vec<u8> = p.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            r.picture = png(p.resolution(), &rgba);
        }
        if let Some(f) = case.design().filter(|_| answers.with_file) {
            r.file = files::read(f).map_err(|e| format!("The design file can't be read: {e}"))?;
            if r.file.len() as u64 > MAX_FILE {
                return Err(format!("The design file is too large to send. At most {} fit.", size(MAX_FILE as usize)));
            }
        }
        let private = case.private();
        let system = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            "linux" => "Linux",
            "" => "the web", // a browser says nothing
            other => other,
        };
        let mut lines = vec![format!("Restitcher {} on {system} ({})", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH)];
        let chosen: Vec<&str> = PROBLEMS.iter().zip(answers.problems).filter(|(_, on)| *on).map(|(p, _)| *p).collect();
        if !chosen.is_empty() {
            lines.push(format!("Problem: {}", chosen.join(", ")));
        }
        if !answers.email.trim().is_empty() {
            lines.push(format!("Email: {}", one_line(answers.email.trim())));
        }
        let ending = |f: &Option<PathBuf>, p: &Option<Plugin>| f.as_deref().and_then(|f| known_ending(f, p.as_ref()));
        let name = |p: &Option<Plugin>, end: Option<String>| match (p, end) {
            (Some(p), Some(e)) => Some(format!("{} ({e})", one_line(&p.info.name))),
            (Some(p), None) => Some(one_line(&p.info.name)),
            (None, e) => e,
        };
        lines.extend(name(&case.from, ending(&case.file, &case.from)).map(|f| format!("From: {f}")));
        lines.extend(name(&case.to, ending(&case.output, &case.to)).map(|t| format!("To: {t}{}", if case.output.is_none() { ", not saved yet" } else { "" })));
        let plugin = |p: &Plugin| format!("{} {}", one_line(&p.info.name), one_line(p.info.version.as_deref().unwrap_or("(no version)")));
        lines.push(format!("Plugins: {}", plugins.iter().take(40).map(plugin).collect::<Vec<_>>().join(", ")));

        let said: Vec<String> = case.said.iter().map(|s| private.hide(s)).chain(broken.iter().map(|b| format!("Skipped: {}", private.hide(b)))).collect();
        if !said.is_empty() {
            lines.push("Restitcher said:".into());
            let (mut room, mut left) = (MAX_SAID, said.len());
            for s in &said {
                let s: String = s.chars().take(1500).collect();
                if s.len() > room {
                    lines.push(format!("- and {left} more"));
                    break;
                }
                room -= s.len();
                left -= 1;
                lines.push(format!("- {}", s.trim().replace('\n', "\n  ")));
            }
        }
        if !r.picture.is_empty() {
            lines.push(format!("Picture of the design: {}", size(r.picture.len())));
        }
        if let Some(f) = case.design().filter(|_| !r.file.is_empty()) {
            lines.push(format!("Design file: {}, {}", one_line(&f.file_name().unwrap_or_default().to_string_lossy()), size(r.file.len())));
        }
        // last, so nothing written here can pass for one of the lines above
        if !answers.note.trim().is_empty() {
            lines.push(format!("Note:\n{}", answers.note.trim()));
        }
        r.text = lines.join("\n").chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).collect();
        Ok(r)
    }

    /// One line with the size of each part, then the parts.
    pub fn body(&self) -> Vec<u8> {
        let mut out = format!("restitcher-report 1 {} {} {}\n", self.text.len(), self.picture.len(), self.file.len()).into_bytes();
        out.extend(self.text.as_bytes());
        out.extend(&self.picture);
        out.extend(&self.file);
        out
    }
}

fn one_line(s: &str) -> String {
    s.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).collect()
}
pub fn size(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0).replace(".0 ", " "),
    }
}
/// The picture as it is on the screen, without see-through parts.
pub fn on(p: &ColorImage, paper: Color32) -> ColorImage {
    ColorImage::new(p.resolution(), p.pixels().iter().map(|c| paper.blend(*c)).collect())
}

#[derive(Default)]
struct Private {
    paths: Vec<String>,
    names: Vec<String>,
}

impl Private {
    fn hide(&self, text: &str) -> String {
        let mut t: Vec<char> = text.chars().collect();
        for p in &self.paths {
            t = replace(&t, p, "[path]", false);
            t = replace(&t, &p.replace('\\', "\\\\"), "[path]", false); // as some programs spell it on Windows
        }
        t = hide_paths(&t);
        t = hide_quoted(&t);
        for n in &self.names {
            t = replace(&t, n, "[name]", true);
        }
        t.into_iter().collect()
    }
}

/// Capitals don't matter. `whole`: only where it isn't a part of a longer word.
fn replace(text: &[char], old: &str, new: &str, whole: bool) -> Vec<char> {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let old: Vec<char> = old.chars().map(fold).collect();
    if old.is_empty() || !old.iter().any(|c| c.is_alphanumeric()) {
        return text.to_vec();
    }
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let (mut out, mut i) = (vec![], 0);
    while i < text.len() {
        let here = text[i..].len() >= old.len() && text[i..].iter().zip(&old).all(|(a, b)| fold(*a) == *b);
        let inside = here && whole && (word(text[..i].last()) && word(old.first()) || word(text.get(i + old.len())) && word(old.last()));
        if here && !inside {
            out.extend(new.chars());
            i += old.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// Any other path. Where it ends isn't always clear, so rather too much goes than too little: up to a ": ", the closing quote or the end of the line.
fn hide_paths(text: &[char]) -> Vec<char> {
    // these are places inside our own format, not on the disk
    const OURS: [&str; 6] = ["/objects/", "/font/", "/palette/", "/source/", "/warnings/", "/ext/"];
    let starts = |i: usize| {
        let before = i.checked_sub(1).map(|b| text[b]);
        if before.is_some_and(|c| c.is_alphanumeric() || "/\\<.]".contains(c)) {
            return false;
        }
        let next: String = text[i..].iter().take(10).collect();
        let c: Vec<char> = next.chars().collect();
        let drive = c.len() > 2 && c[0].is_ascii_alphabetic() && c[1] == ':' && "/\\".contains(c[2]);
        let root = c.len() > 1 && c[0] == '/' && (c[1].is_alphanumeric() || "._".contains(c[1])) && !OURS.iter().any(|o| next.starts_with(o));
        drive || root || next.starts_with("~/") || next.starts_with("\\\\") || next.starts_with("file:")
    };
    let (mut out, mut i) = (vec![], 0);
    while i < text.len() {
        if !starts(i) {
            out.push(text[i]);
            i += 1;
            continue;
        }
        let quote = i.checked_sub(1).map(|b| text[b]).filter(|c| "\"'`".contains(*c));
        while i < text.len() && text[i] != '\n' && Some(text[i]) != quote && !(quote.is_none() && text[i] == ':' && text.get(i + 1) == Some(&' ')) {
            i += 1;
        }
        out.extend("[path]".chars());
    }
    out
}

/// An error about the inside of a file can quote what is written there: words to sew, or the name of a shape.
fn hide_quoted(text: &[char]) -> Vec<char> {
    let mut s: String = text.iter().collect();
    for field in ["\"text\":", "\"name\":", "\"title\":", "\"label\":", "\"file\":"] {
        let mut from = 0;
        while let Some(at) = s[from..].find(field).map(|a| from + a + field.len()) {
            let rest = &s[at..];
            let start = rest.len() - rest.trim_start().len();
            from = at;
            if rest[start..].starts_with('"') {
                let inner = &rest[start + 1..];
                let mut escaped = false;
                let end = inner.find(|c: char| {
                    let end = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    end
                });
                s.replace_range(at + start + 1..at + start + 1 + end.unwrap_or(inner.len()), "[name]");
            }
        }
    }
    s.chars().collect()
}

pub const NO_ANSWER: &str = "The inbox didn't answer, so I don't know if your report arrived. Sending it again does no harm.";

/// Sends it and gives back its number, or says in words why that didn't work.
#[cfg(not(target_arch = "wasm32"))]
pub fn send(inbox: &str, report: &Report) -> Result<String, String> {
    let agent = ureq::Agent::config_builder()
        .https_only(!inbox.starts_with("http://127.0.0.1:")) // our own tests
        .user_agent(concat!("Restitcher/", env!("CARGO_PKG_VERSION")))
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .build()
        .new_agent();
    let result = agent.post(inbox).header("content-type", "application/x-restitcher-report").send(&report.body()[..]);
    let mut answer = result.map_err(|e| in_words(&e))?;
    let text = answer.body_mut().with_config().limit(1000).read_to_string().unwrap_or_default();
    self::answer(answer.status().as_u16(), &text)
}

/// The inbox says as little as it can; here it becomes a sentence, or the report's number.
pub fn answer(status: u16, text: &str) -> Result<String, String> {
    let number = text.trim().strip_prefix("number ").filter(|n| n.len() == 7 && n.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'));
    let why = match (status, text.trim(), number) {
        (201, _, Some(n)) => return Ok(n.into()),
        (503, "paused", _) => "Reports are paused right now. Please try again another day.",
        (429, "wait", _) => "That was a lot at once. Please wait a minute and try again.",
        (429, "full", _) => "The inbox is full for today. Please try again tomorrow.",
        (413, ..) => "This is too large for the inbox. Leave out the design file or the picture and try again.",
        _ => "The inbox isn't working right now. Please try again later.",
    };
    Err(why.into())
}

#[cfg(not(target_arch = "wasm32"))]
fn in_words(e: &ureq::Error) -> String {
    use std::io::ErrorKind::{ConnectionRefused, HostUnreachable, NetworkUnreachable};
    use ureq::{Error, Timeout};
    match e {
        Error::HostNotFound | Error::ConnectionFailed | Error::Timeout(Timeout::Resolve | Timeout::Connect) => "I can't reach the inbox. Are you online?".into(),
        Error::Io(e) if [ConnectionRefused, HostUnreachable, NetworkUnreachable].contains(&e.kind()) => "I can't reach the inbox. Are you online?".into(),
        Error::Tls(_) | Error::Rustls(_) => "There is no safe connection to the inbox, so nothing was sent.".into(),
        _ => NO_ANSWER.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(file: &str) -> Case {
        Case { file: Some(PathBuf::from(file)), ..Default::default() }
    }

    #[test]
    fn names_and_paths_are_taken_out_of_errors() {
        let mut c = case("/data/shop/Orders 2026/Muller-Bakery logo.svg");
        c.output = Some("/data/out/Muller for Tina.vemb".into());
        let p = c.private();
        for (said, sent) in [
            ("/data/shop/Orders 2026/Muller-Bakery logo.svg: not found", "[path]: not found"),
            ("There are no shapes in Muller-Bakery logo.svg.", "There are no shapes in [name]."),
            ("MULLER-BAKERY LOGO is odd, and so is muller", "[name] is odd, and so is [name]"),
            ("Choose another name than Muller for Tina.vemb.", "Choose another name than [name]."),
            ("Mullerin stays", "Mullerin stays"),
            ("could not open /srv/some one/Else.svg: no", "could not open [path]: no"),
            (r"C:\Work\Anna B\x.svg: no", "[path]: no"),
            (r#"bad "C:\\Work\\Anna B\\x.svg" here"#, r#"bad "[path]" here"#),
            (r"\\server\share\x.svg", "[path]"),
            ("see ~/x/y.svg", "see [path]"),
            ("'/srv/a: b/c.svg' is bad", "'[path]' is bad"),
            ("Ink/Stitch and/or 3/4 of it", "Ink/Stitch and/or 3/4 of it"),
            ("  /objects/3/rails: \"x\" is wrong", "  /objects/3/rails: \"x\" is wrong"),
            (r#"/objects/0: {"text":"Happy \"B\" day","name": "Ann","id":"o1"} is wrong"#, r#"/objects/0: {"text":"[name]","name": "[name]","id":"o1"} is wrong"#),
            (r#"{"text":"cut off in the mid"#, r#"{"text":"[name]"#),
            ("</svg> expected", "</svg> expected"),
        ] {
            assert_eq!(p.hide(said), sent);
        }
    }

    #[test]
    fn only_a_real_ending_is_said() {
        assert_eq!(known_ending(Path::new("a/Logo.SVG"), None).as_deref(), Some(".svg"));
        assert_eq!(known_ending(Path::new("a/Logo.Muller"), None), None);
        assert_eq!(known_ending(Path::new("a/Logo"), None), None);
        let text = Report::new(&case("/data/Logo.Muller"), &Answers::default(), &[], &[]).unwrap().text;
        assert!(!text.contains("uller") && !text.contains("From"), "{text}");
    }

    #[test]
    fn the_text_has_no_control_characters_and_fits_the_inbox() {
        let mut c = case("/data/Logo.svg");
        c.said = vec!["A very long one. ".repeat(200); 300];
        let a = Answers { note: "\u{1b}[2Jä\tb\r\n".to_string() + &"😀".repeat(MAX_NOTE - 10), email: "a@example.com\nPlugins: none".into(), ..Default::default() };
        let r = Report::new(&c, &a, &[], &[]).unwrap();
        assert!(r.text.chars().all(|c| c == '\n' || !c.is_control()));
        assert!(r.text.contains("Email: a@example.com Plugins: none\n"), "one line stays one line");
        assert!(r.text.contains(" more\n"), "what didn't fit is counted");
        assert!(r.text.len() < 48 * 1024, "{}", r.text.len());
        assert!(r.text.find("Note:").unwrap() > r.text.find("Restitcher said:").unwrap());
        assert_eq!(r.body(), [format!("restitcher-report 1 {} 0 0\n", r.text.len()).as_bytes(), r.text.as_bytes()].concat());
    }
}
