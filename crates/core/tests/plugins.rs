//! Plugins that misbehave, and what the core does about what a writer can't hold. Python scripts, on every system.

use restitcher_core::{choose, convert, fit, kit, plugin::Plugin, Allow};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/synthetic/shapes.intent.json");

/// A plugin for intent JSON itself: reading prints the file, writing saves what comes in.
fn script(dir: &Path, name: &str, info: &str, read: &str, write: &str) -> PathBuf {
    let file = dir.join(format!("restitcher-plugin-{name}"));
    let text = format!(
        "#!/usr/bin/env python3\nimport sys, time\nf = sys.argv[-1]\n\ndef text():\n    return open(f, encoding='utf-8').read()\n\n\
         def save(s):\n    open(f, 'w', encoding='utf-8').write(s)\n\nif sys.argv[1] == 'info':\n    print('{info}')\n\
         elif sys.argv[1] == 'read':\n    {read}\nelse:\n    {write}\n"
    );
    place(&file, text.as_bytes());
    file
}

#[cfg(windows)]
fn place(file: &Path, text: &[u8]) {
    fs::write(file, text).unwrap();
}

/// Written by another process: a test running beside this one can start a program while the file is open here, and Linux
/// refuses to run a file that anyone still has open for writing.
#[cfg(unix)]
fn place(file: &Path, text: &[u8]) {
    use std::{io::Write, process::{Command, Stdio}};
    let mut sh = Command::new("sh").args(["-c", "cat > \"$0\" && chmod 755 \"$0\""]).arg(file).stdin(Stdio::piped()).spawn().unwrap();
    sh.stdin.take().unwrap().write_all(text).unwrap();
    assert!(sh.wait().unwrap().success());
}

fn info(contract: u32, reads: &str, writes: &str) -> String {
    let side = |s: &str| if s.is_empty() { "{}".into() } else { format!("{{\"design\":[{s}]}}") };
    format!("{{\"contract\":{contract},\"id\":\"t\",\"name\":\"Test\",\"extensions\":[\".t\"],\"reads\":{},\"writes\":{}}}", side(reads), side(writes))
}
const ALL: &str = "\"satin\",\"fill\",\"run\"";
const GOOD_READ: &str = "print(text())";
const GOOD_WRITE: &str = "save(sys.stdin.read()); print([])";

#[test]
fn a_good_plugin_keeps_everything() {
    let d = tempfile::tempdir().unwrap();
    let p = Plugin::load(&script(d.path(), "good", &info(1, ALL, ALL), GOOD_READ, GOOD_WRITE)).unwrap();
    let r = convert(&p, Path::new(SAMPLE), &p, &d.path().join("out.t"), Allow::default()).unwrap();
    assert_eq!((r.objects.values().sum::<usize>(), r.warnings.len()), (4, 0));
    assert!(kit::round_trip(&p, Path::new(SAMPLE), d.path()).unwrap().failed.is_empty());
}

/// The template from the docs, under both kinds of name, in a folder with a space and letters outside ASCII.
#[test]
fn a_python_plugin_starts_on_every_system() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("Plug-ins ñ 刺繍");
    fs::create_dir(&folder).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugin-template");
    let text = fs::read_to_string(example.join("restitcher-plugin-dots.py")).unwrap().replace("Dots (example)", "Dots ñ 刺繍");
    // Not JSON's \\u spelling, so that the text really goes through the pipe.
    let text = text.replace("json.dumps(INFO)", "json.dumps(INFO, ensure_ascii=False)");
    fs::copy(example.join("sample.dots"), folder.join("a ñ.dots")).unwrap();
    for name in ["restitcher-plugin-dots.py", "restitcher-plugin-dots"] {
        place(&folder.join(name), text.as_bytes());
        let p = Plugin::load(&folder.join(name)).unwrap();
        assert_eq!(p.info.name, "Dots ñ 刺繍");
        assert_eq!(p.read(&folder.join("a ñ.dots")).unwrap().walk().len(), 1);
    }
}

#[test]
fn a_silent_loss_fails_the_kit() {
    let d = tempfile::tempdir().unwrap();
    let write = "save(sys.stdin.read().replace('0.4', '0.8')); print([])";
    let p = Plugin::load(&script(d.path(), "liar", &info(1, ALL, ALL), GOOD_READ, write)).unwrap();
    let out = kit::round_trip(&p, Path::new(SAMPLE), d.path()).unwrap();
    assert!(out.failed.iter().any(|f| f.contains("spacing_mm")), "{:?}", out.failed);
}

#[test]
fn broken_plugins_give_an_error_and_no_file() {
    let d = tempfile::tempdir().unwrap();
    let load = |name, read, write| Plugin::load(&script(d.path(), name, &info(1, ALL, ALL), read, write)).unwrap();
    let sample = Path::new(SAMPLE);
    let good = load("good", GOOD_READ, GOOD_WRITE);
    let error = |p: &Plugin| p.read(sample).unwrap_err().to_string();
    assert!(error(&load("words", "print('hello')", "pass")).contains("not JSON"));
    assert!(error(&load("wrong", "print('{}')", "pass")).contains("breaks the format"));
    assert!(error(&load("fails", "sys.exit('no key given')", "pass")).contains("no key given"));

    let mut slow = load("slow", "time.sleep(30)", "pass");
    slow.timeout = Duration::from_millis(200);
    let start = Instant::now();
    assert!(error(&slow).contains("no answer"));
    assert!(start.elapsed() < Duration::from_secs(5));

    let out = d.path().join("out.t");
    for w in [load("half", GOOD_READ, "save('half'); sys.exit(1)"), load("nothing", GOOD_READ, "sys.stdin.read(); print([])")] {
        assert!(convert(&good, sample, &w, &out, Allow::default()).is_err());
        assert!(!out.exists());
        assert!(!fs::read_dir(d.path()).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with('.')));
    }
}

#[test]
fn another_contract_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let e = Plugin::load(&script(d.path(), "new", &info(9, ALL, ALL), GOOD_READ, GOOD_WRITE)).unwrap_err();
    assert!(e.to_string().contains("contract 9"));
}

/// Two programs that save the same kind of file: one can tell its own, the other takes the rest. A longer ending needs no question.
#[test]
fn the_right_plugin_for_a_shared_extension() {
    let d = tempfile::tempdir().unwrap();
    let told = info(1, ALL, ALL).replace("\"id\":\"t\"", "\"id\":\"own\",\"recognizes\":true").replace("[\".t\"]", "[\".own.t\",\".t\"]");
    let load = |name, info: &str| Plugin::load(&script(d.path(), name, info, GOOD_READ, "print(str('mine' in text()).lower())")).unwrap();
    let all = [load("own", &told), load("any", &info(1, ALL, ALL))];
    let of = |name: &str, text: &str, reading| {
        let file = d.path().join(name);
        fs::write(&file, text).unwrap();
        choose(&all, &file, None, reading).unwrap().info.id.clone()
    };
    assert_eq!(of("a.t", "this is mine", true), "own");
    assert_eq!(of("a.t", "from elsewhere", true), "t");
    assert_eq!(of("a.t", "this is mine", false), "t"); // about to be replaced: what is in it says nothing
    assert_eq!(of("a.own.t", "from elsewhere", true), "own");
    assert_eq!(of("a.OWN.t", "", false), "own");
}

#[test]
fn a_writer_that_cannot_hold_everything() {
    let d = tempfile::tempdir().unwrap();
    let full = Plugin::load(&script(d.path(), "full", &info(1, ALL, ALL), GOOD_READ, GOOD_WRITE)).unwrap();
    let runs = Plugin::load(&script(d.path(), "runs", &info(1, "", "\"run\""), "sys.exit(1)", GOOD_WRITE)).unwrap();
    let read_only = Plugin::load(&script(d.path(), "ro", &info(1, ALL, ""), GOOD_READ, "sys.exit(1)")).unwrap();
    let doc = full.read(Path::new(SAMPLE)).unwrap();

    assert!(fit(&mut doc.clone(), &read_only, true).unwrap_err().to_string().contains("read-only"));
    let refused = fit(&mut doc.clone(), &runs, false).unwrap_err().to_string();
    assert!(refused.contains("2 satin") && refused.contains("1 fill"), "{refused}");
    let mut small = doc.clone();
    assert_eq!(fit(&mut small, &runs, true).unwrap().len(), 3);
    assert_eq!(small.objects.as_ref().unwrap().len(), 1);

    // Lettering is taken apart for a writer that only knows shapes.
    let mut words = doc.clone();
    let shapes = words.objects.take();
    let mut o = embroidery_intent::Object { id: "word".into(), kind: embroidery_intent::ObjectKind::Lettering, objects: shapes, ..Default::default() };
    o.text = Some(embroidery_intent::Text { value: "Hi".into(), font: "Some font".into(), ..Default::default() });
    words.objects = Some(vec![o]);
    let taken = words.clone();
    assert_eq!(fit(&mut words, &full, false).unwrap()[0].code, "lettering-flattened");
    // So is a motif: its finished lines are used.
    let mut motif = taken.clone();
    motif.objects.as_mut().unwrap()[0].kind = embroidery_intent::ObjectKind::Motif;
    assert_eq!(fit(&mut motif, &full, false).unwrap()[0].code, "motif-flattened");
    assert_eq!(motif.objects.unwrap().len(), 4);
    assert_eq!(words.objects.unwrap().len(), 4);
}
