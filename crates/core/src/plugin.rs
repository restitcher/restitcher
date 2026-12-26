//! Plugins are separate programs, also the ones that come along. Only where no program can be started, in a web page, a plugin is built in; it gets the
//! same questions in the same words, so there is no second way in.

use crate::Error;
use embroidery_intent::{Document, Kind, ObjectKind, Warning};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const CONTRACT: u32 = 1;
pub const PREFIX: &str = "restitcher-plugin-";
/// Folders with plugins, separated like PATH.
pub const PATH_VAR: &str = "RESTITCHER_PLUGIN_PATH";
const PROGRAMS: [&str; 4] = ["", "exe", "py", "sh"];
const MAX_OUTPUT: u64 = 512 * 1024 * 1024;

/// The answer to `plugin info`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub contract: u32,
    pub id: String,
    pub name: String,
    /// The plugin's own version, in any form it likes. A problem report names it, and the app can tell from three numbers whether there is a newer one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub extensions: Vec<String>,
    /// Which of the extensions are for fonts, if designs and fonts are different files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub font_extensions: Vec<String>,
    /// It can tell its own files from others with the same extension: `recognizes FILE` answers true or false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recognizes: bool,
    /// What it reads; empty = write-only.
    #[serde(default)]
    pub reads: BTreeMap<Kind, Vec<ObjectKind>>,
    /// What it writes; empty = read-only.
    #[serde(default)]
    pub writes: BTreeMap<Kind, Vec<ObjectKind>>,
    /// Its fills can have a line that the rows follow. Other writers get the finished lines instead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guides: bool,
}

/// How a built-in plugin is asked: the words a program would get, and what it would get on its standard input.
pub type Answer = fn(&[&str], &str) -> Result<String, String>;

#[derive(Debug, Clone)]
pub struct Plugin {
    /// Empty if it is built in.
    pub program: PathBuf,
    built_in: Option<Answer>,
    pub info: Info,
    pub timeout: Duration,
    pub key_file: Option<PathBuf>,
}

impl Plugin {
    pub fn load(program: &Path) -> Result<Plugin, Error> {
        let program = full_path(program).map_err(|e| Error::Plugin(format!("{}: {e}", program.display())))?;
        // The first start can take long: the system looks a new program over, and Python has to wake up.
        let out = run(&program, &["info".as_ref()], None, Duration::from_secs(30))?;
        Ok(Plugin { info: understand(&out, &program.display().to_string())?, program, built_in: None, timeout: Duration::from_secs(300), key_file: None })
    }

    pub fn built_in(answer: Answer) -> Result<Plugin, Error> {
        let out = answer(&["info"], "").map_err(Error::Plugin)?;
        let info = understand(out.as_bytes(), "a built-in plugin")?;
        Ok(Plugin { program: PathBuf::new(), info, built_in: Some(answer), timeout: Duration::MAX, key_file: None })
    }

    pub fn is_built_in(&self) -> bool {
        self.built_in.is_some()
    }

    pub fn read(&self, file: &Path) -> Result<Document, Error> {
        if self.info.reads.is_empty() {
            return Err(Error::Unsupported(format!("{} can only write", self.info.name)));
        }
        let out = self.ask("read", file, None)?;
        let text = String::from_utf8(out).map_err(|_| Error::Plugin(format!("{}: output is not UTF-8", self.info.id)))?;
        let mut doc = embroidery_intent::parse(&text).map_err(|e| Error::BadDocument(self.info.id.clone(), e))?;
        doc.source.reader = Some(self.info.id.clone());
        Ok(doc)
    }

    pub fn write(&self, doc: &Document, file: &Path) -> Result<Vec<Warning>, Error> {
        if self.info.writes.is_empty() {
            return Err(Error::Unsupported(format!("{} is read-only", self.info.name)));
        }
        let json = serde_json::to_vec(doc).expect("a document is always JSON");
        let out = self.ask("write", file, Some(json))?;
        if !self.is_built_in() && !file.exists() {
            return Err(Error::Plugin(format!("{} reported success but wrote no file", self.info.id)));
        }
        serde_json::from_slice(&out).map_err(|e| Error::Plugin(format!("{}: warnings are not understood: {e}", self.info.id)))
    }

    /// Is this file from the plugin's own program? Always false for a plugin that can't tell.
    pub fn recognizes(&self, file: &Path) -> Result<bool, Error> {
        if !self.info.recognizes {
            return Ok(false);
        }
        let out = self.ask("recognizes", file, None)?;
        serde_json::from_slice(&out).map_err(|e| Error::Plugin(format!("{}: `recognizes` is not understood: {e}", self.info.id)))
    }

    fn ask(&self, verb: &str, file: &Path, input: Option<Vec<u8>>) -> Result<Vec<u8>, Error> {
        let args = self.args(verb, file);
        let Some(answer) = self.built_in else {
            return run(&self.program, &args, input, self.timeout);
        };
        let args: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
        let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
        let input = String::from_utf8(input.unwrap_or_default()).expect("JSON is UTF-8");
        answer(&args, &input).map(String::into_bytes).map_err(|e| Error::Plugin(format!("{PREFIX}{}: {}", self.info.id, e.trim().chars().take(1000).collect::<String>())))
    }

    fn args<'a>(&'a self, verb: &'a str, file: &'a Path) -> Vec<&'a std::ffi::OsStr> {
        let mut args = vec![verb.as_ref()];
        if let Some(key) = &self.key_file {
            args.extend(["--key-file".as_ref(), key.as_os_str()]);
        }
        args.push(file.as_os_str());
        args
    }
}

fn understand(out: &[u8], who: &str) -> Result<Info, Error> {
    let info: Info = serde_json::from_slice(out).map_err(|e| Error::Plugin(format!("{who}: `info` is not understood: {e}")))?;
    if info.contract != CONTRACT {
        return Err(Error::Plugin(format!("{} speaks contract {}, this program speaks {CONTRACT}", info.id, info.contract)));
    }
    Ok(info)
}

/// The user's own plugins. The folder may not exist yet.
pub fn folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(windows) {
        var("APPDATA")?.join("Restitcher")
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support/Restitcher")
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?.join("restitcher")
    };
    Some(base.join("plugins"))
}

/// Could this file be a plugin? Only its name is looked at; nothing is started.
pub fn is_named_like_one(file: &Path) -> bool {
    file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(PREFIX)) && PROGRAMS.contains(&kind_of(file).as_str())
}

/// Copies a plugin into `folder`, where it is found from then on. This starts it once, to ask what it can do: the user has to agree first.
/// Downloads are called things like `restitcher-plugin-abc-windows-x64 (1).exe`; here it gets its own name back.
pub fn add(file: &Path, folder: &Path) -> Result<Plugin, Error> {
    if !is_named_like_one(file) {
        return Err(Error::Unsupported(format!("a plugin is a program called {PREFIX}NAME")));
    }
    let fail = |p: &Path, e: std::io::Error| Error::File(format!("{}: {e}", p.display()));
    let end = match kind_of(file).as_str() {
        "" => String::new(),
        kind => format!(".{kind}"),
    };
    let draft = folder.join(format!(".new-{}", std::process::id()));
    std::fs::create_dir_all(&draft).map_err(|e| fail(&draft, e))?;
    let done = (|| {
        let new = draft.join(format!("{PREFIX}new{end}"));
        // Read and written, not copied: a browser's mark on a download would keep it from starting, and the user just agreed to it.
        std::fs::read(file).and_then(|data| std::fs::write(&new, data)).map_err(|e| fail(file, e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(|e| fail(&new, e))?;
        }
        let mut plugin = Plugin::load(&new)?;
        let id = plugin.info.id.clone();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(Error::Plugin(format!("{id:?} can't be the name of a plugin")));
        }
        for old in PROGRAMS.map(|k| folder.join(if k.is_empty() { format!("{PREFIX}{id}") } else { format!("{PREFIX}{id}.{k}") })) {
            if old.exists() {
                std::fs::remove_file(&old).map_err(|e| fail(&old, e))?; // an earlier version, maybe in another language
            }
        }
        plugin.program = folder.join(format!("{PREFIX}{id}{end}"));
        std::fs::rename(&new, &plugin.program).map_err(|e| fail(&plugin.program, e))?;
        Ok(plugin)
    })();
    let _ = std::fs::remove_dir_all(&draft);
    done
}

/// Takes a plugin out of `folder`. The ones that came with Restitcher are not in there and stay.
pub fn remove(id: &str, folder: &Path) -> Result<(), Error> {
    let mine = search([folder.to_path_buf()]).0.into_iter().find(|p| p.info.id == id);
    let plugin = mine.ok_or_else(|| Error::Unsupported(format!("you haven't added a plugin called {id}")))?;
    std::fs::remove_file(&plugin.program).map_err(|e| Error::File(format!("{}: {e}", plugin.program.display())))
}

/// Every plugin in `RESTITCHER_PLUGIN_PATH`, among the user's own and next to this program. Never the current folder.
pub fn find() -> (Vec<Plugin>, Vec<Error>) {
    find_with(folder().as_deref())
}

/// The same with another folder for the user's own plugins.
pub fn find_with(own: Option<&Path>) -> (Vec<Plugin>, Vec<Error>) {
    let mut folders: Vec<PathBuf> = std::env::var_os(PATH_VAR)
        .map(|v| std::env::split_paths(&v).filter(|p| p.is_absolute()).collect())
        .unwrap_or_default();
    folders.extend(own.map(Path::to_path_buf));
    folders.extend(std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)));
    search(folders)
}

fn search(folders: impl IntoIterator<Item = PathBuf>) -> (Vec<Plugin>, Vec<Error>) {
    let (mut plugins, mut errors): (Vec<Plugin>, Vec<Error>) = (vec![], vec![]);
    for folder in folders {
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| is_plugin(p)).collect())
            .unwrap_or_default();
        files.sort();
        for f in files {
            match Plugin::load(&f) {
                Ok(p) if plugins.iter().any(|q| q.info.id == p.info.id) => {} // the first one found wins
                Ok(p) => plugins.push(p),
                Err(e) => errors.push(e),
            }
        }
    }
    (plugins, errors)
}

fn is_plugin(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    name.starts_with(PREFIX) && p.is_file() && PROGRAMS.contains(&extension(p).as_str())
}

fn extension(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

/// Like `extension`, but `restitcher-plugin-abc-1.2-linux` has none: that is a version, not a kind of file.
fn kind_of(p: &Path) -> String {
    let e = extension(p);
    if e.starts_with(|c: char| c.is_ascii_digit()) { String::new() } else { e }
}

/// Windows spells a resolved path as `\\?\C:\...`, which many scripts can't work with, so links stay unresolved there.
fn full_path(p: &Path) -> std::io::Result<PathBuf> {
    if cfg!(windows) {
        std::fs::metadata(p)?;
        std::path::absolute(p)
    } else {
        p.canonicalize()
    }
}

#[derive(Debug, PartialEq)]
enum Start {
    Itself,
    Python,
}

/// Linux and macOS start a script by its first line (`#!`). Windows only starts programs, so there a Python plugin needs Python named.
fn start_with(program: &Path, windows: bool) -> Result<Start, String> {
    if !windows || extension(program) == "exe" {
        return Ok(Start::Itself);
    }
    let mut first = vec![];
    let file = std::fs::File::open(program).map_err(|e| e.to_string())?;
    std::io::BufReader::new(file.take(200)).read_until(b'\n', &mut first).map_err(|e| e.to_string())?;
    let python = first.starts_with(b"#!") && String::from_utf8_lossy(&first).contains("python");
    if python || extension(program) == "py" {
        return Ok(Start::Python);
    }
    Err("Windows can't start this kind of script. It has to be a Python script or an .exe".into())
}

fn command(program: &Path, args: &[&std::ffi::OsStr], input: bool) -> Command {
    let mut c = Command::new(program);
    c.args(args).stdin(if input { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: the app would flash a black window for every plugin otherwise
    }
    c
}

fn start(program: &Path, args: &[&std::ffi::OsStr], input: bool) -> Result<Child, String> {
    let failed = |e: std::io::Error| format!("could not start: {e}");
    if start_with(program, cfg!(windows))? == Start::Itself {
        return command(program, args, input).spawn().map_err(failed);
    }
    let args: Vec<_> = std::iter::once(program.as_os_str()).chain(args.iter().copied()).collect();
    // `py` is Python's own launcher for Windows; some installs only have `python`.
    for python in ["py", "python"] {
        // Without this, Python on Windows talks to us in the local code page instead of UTF-8.
        match command(Path::new(python), &args, input).env("PYTHONUTF8", "1").spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            done => return done.map_err(failed),
        }
    }
    Err("this plugin needs Python, which was not found. Get it from python.org".into())
}

/// Starts a program without a window, waits for it and gives back what it said.
pub fn run(program: &Path, args: &[&std::ffi::OsStr], input: Option<Vec<u8>>, timeout: Duration) -> Result<Vec<u8>, Error> {
    let name = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let fail = |m: String| Error::Plugin(format!("{name}: {m}"));
    let mut child = start(program, args, input.is_some()).map_err(fail)?;
    if let (Some(data), Some(mut pipe)) = (input, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&data); // a plugin that stops reading reports its own error
        });
    }
    let collect = |pipe: Box<dyn Read + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = vec![];
            let _ = pipe.take(MAX_OUTPUT).read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
        rx
    };
    let out = collect(Box::new(child.stdout.take().expect("piped")));
    let err = collect(Box::new(child.stderr.take().expect("piped")));
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| fail(e.to_string()))? {
            Some(s) => break s,
            None if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(fail(format!("no answer after {} s", timeout.as_secs_f32())));
            }
            None => std::thread::sleep(Duration::from_millis(3)),
        }
    };
    let wait = Duration::from_secs(5);
    let out = out.recv_timeout(wait).map_err(|_| fail("its output never ended".into()))?;
    let err = err.recv_timeout(wait).unwrap_or_default();
    if status.success() {
        return Ok(out);
    }
    let text = String::from_utf8_lossy(&err);
    let text = text.trim();
    Err(fail(if text.is_empty() { format!("failed ({status})") } else { text.chars().take(1000).collect() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_starts_a_plugin() {
        let d = tempfile::tempdir().unwrap();
        let on = |windows: bool, name: &str, text: &str| {
            let file = d.path().join(name);
            std::fs::write(&file, text).unwrap();
            start_with(&file, windows).ok()
        };
        let python = "#!/usr/bin/env python3\r\nprint()";
        assert_eq!(on(true, "restitcher-plugin-a", python), Some(Start::Python));
        assert_eq!(on(true, "restitcher-plugin-a.py", "print()"), Some(Start::Python));
        assert_eq!(on(true, "restitcher-plugin-a.PY", ""), Some(Start::Python));
        assert_eq!(on(true, "restitcher-plugin-a.exe", "MZ"), Some(Start::Itself));
        assert_eq!(on(true, "restitcher-plugin-b", "#!/bin/sh\necho python"), None);
        assert_eq!(on(true, "restitcher-plugin-c", "python"), None);
        for name in ["restitcher-plugin-a", "restitcher-plugin-a.py", "restitcher-plugin-b"] {
            assert_eq!(on(false, name, python), Some(Start::Itself));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_download_becomes_a_plugin_and_goes_away_again() {
        let d = tempfile::tempdir().unwrap();
        let mine = d.path().join("own/plugins");
        let script = |name: &str, id: &str| {
            let file = d.path().join(name);
            let info = format!(r#"{{"contract":1,"id":"{id}","name":"Abc","extensions":[".abc"],"reads":{{"design":["run"]}}}}"#);
            std::fs::write(&file, format!("#!/bin/sh\necho '{info}'\n")).unwrap(); // not allowed to run, like every download
            file
        };
        let names = || {
            let mut v: Vec<String> = std::fs::read_dir(&mine).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
            v.sort();
            v
        };
        for name in ["restitcher-plugin-abc-linux-x64", "restitcher-plugin-abc-1.2-macos", "restitcher-plugin-abc (1).sh"] {
            let p = add(&script(name, "abc"), &mine).unwrap();
            assert_eq!(p.info.name, "Abc", "{name}");
            assert_eq!(names(), [p.program.file_name().unwrap().to_str().unwrap()], "one version at a time, and no draft left behind");
        }
        assert_eq!(names(), ["restitcher-plugin-abc.sh"]);
        assert_eq!(search([mine.clone()]).0.len(), 1);

        assert!(add(&script("setup.sh", "abc"), &mine).is_err(), "not called a plugin");
        assert!(add(&script("restitcher-plugin-bad", "../../evil"), &mine).is_err(), "a name can't leave the folder");
        let broken = d.path().join("restitcher-plugin-broken");
        std::fs::write(&broken, "#!/bin/sh\nexit 3\n").unwrap();
        assert!(add(&broken, &mine).is_err());
        assert_eq!(names(), ["restitcher-plugin-abc.sh"], "a failure changes nothing");

        assert!(remove("other", &mine).is_err());
        remove("abc", &mine).unwrap();
        assert!(names().is_empty());
    }
}
