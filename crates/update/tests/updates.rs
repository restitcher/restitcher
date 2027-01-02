//! Old versions become new ones: with a server of our own on this computer, a key of our own, and small programs that only say who they are.

use plugin_common::zip;
use restitcher_core::plugin::Plugin;
use restitcher_update::*;
use ring::digest::{digest, SHA256};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const EXE: &str = std::env::consts::EXE_SUFFIX;
type Files = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// A program that answers these words.
fn program(answers: &[(&str, &str)]) -> Vec<u8> {
    if cfg!(windows) {
        let test = std::env::current_exe().unwrap();
        let stand_in = test.ancestors().map(|f| f.join("examples/stand_in.exe")).find(|f| f.is_file()).expect("cargo test builds the examples too");
        let lines: String = answers.iter().map(|(word, answer)| format!("{word}={answer}\n")).collect();
        return [std::fs::read(stand_in).unwrap(), format!("\n#ANSWERS\n{lines}").into_bytes()].concat();
    }
    let cases: String = answers.iter().map(|(word, answer)| format!("{word}) echo '{answer}';;\n")).collect();
    format!("#!/bin/sh\ncase \"$1\" in\n{cases}*) exit 3;;\nesac\n").into_bytes()
}
fn plugin(id: &str, version: &str, contract: u32) -> Vec<u8> {
    program(&[("info", &format!(r#"{{"contract":{contract},"id":"{id}","name":"Plugin {id}","version":"{version}","extensions":[".{id}"],"reads":{{"design":["run"]}}}}"#))])
}
fn app(version: &str) -> Vec<u8> {
    program(&[("--version", &format!("Restitcher {version}"))])
}

type Content = Vec<(String, Vec<u8>)>;
/// What is in a download of the app.
fn files(version: &str) -> Content {
    let mut all = vec![
        ("LICENSES-LIBRARIES.txt".to_string(), b"Restitcher is built with these libraries.\n".to_vec()),
        ("README.md".into(), format!("Readme {version}").into()),
        ("docs/FORMAT.md".into(), format!("Format {version}").into()),
        (format!("restitcher{EXE}"), program(&[("plugins", version)])),
        (format!("restitcher-plugin-own{EXE}"), plugin("own", version, 1)),
    ];
    if cfg!(target_os = "macos") {
        all.push(("Restitcher.app/Contents/Info.plist".into(), version.into()));
        all.push(("Restitcher.app/Contents/MacOS/restitcher-app".into(), app(version)));
        all.push(("Restitcher.app/Contents/MacOS/restitcher-plugin-own".into(), plugin("own", version, 1)));
    } else {
        all.push((format!("restitcher-app{EXE}"), app(version)));
    }
    all
}
fn packed(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    zip::pack_all(&files.iter().map(|(n, d)| (format!("restitcher-x/{n}"), d.clone())).collect::<Vec<_>>())
}
fn write(file: &Path, data: &[u8]) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, data).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

struct World {
    home: tempfile::TempDir,
    place: Place,
    source: Source,
    key: Ed25519KeyPair,
    files: Files,
    /// The requests, as they came.
    asked: Arc<Mutex<Vec<String>>>,
    app: serde_json::Value,
    plugins: serde_json::Map<String, serde_json::Value>,
}

/// The app 0.4.0 with a plugin `abc` 0.1.0 that the user added, and a server that has nothing yet.
fn world() -> World {
    let home = tempfile::tempdir().unwrap();
    let (at, own) = (home.path().canonicalize().unwrap().join("restitcher"), home.path().canonicalize().unwrap().join("own"));
    for (name, data) in files("0.4.0") {
        write(&at.join(name), &data);
    }
    write(&own.join(format!("restitcher-plugin-abc{EXE}")), &plugin("abc", "0.1.0", 1));
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", door.local_addr().unwrap());
    let (files, asked) = (Files::default(), Arc::<Mutex<Vec<String>>>::default());
    let (f, a) = (files.clone(), asked.clone());
    std::thread::spawn(move || {
        for mut s in door.incoming().flatten() {
            let (mut head, mut b) = (vec![], [0]);
            while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
                head.push(b[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let name = head.split(' ').nth(1).unwrap_or_default().trim_start_matches('/').to_string();
            a.lock().unwrap().push(head);
            let data = f.lock().unwrap().get(&name).cloned();
            let (status, data) = data.map_or((404, vec![]), |d| (200, d));
            let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", data.len());
            let _ = s.write_all(&data);
        }
    });
    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let source = Source { list: format!("{address}updates.json"), files: address, keys: vec![[1; 32], key.public_key().as_ref().try_into().unwrap()] };
    let program = if cfg!(target_os = "macos") { "Restitcher.app/Contents/MacOS/restitcher-app".into() } else { format!("restitcher-app{EXE}") };
    let place = Place { app: at.join(program), plugins: Some(own) };
    let mut w = World { home, place, source, key, files, asked, app: serde_json::Value::Null, plugins: Default::default() };
    w.app = w.release("0.5.0", packed(&self::files("0.5.0")));
    w
}

impl World {
    fn put(&self, name: &str, data: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(name.into(), data.into());
    }
    fn release(&self, version: &str, data: Vec<u8>) -> serde_json::Value {
        let name = format!("{}-{version}", &hex(digest(&SHA256, &data).as_ref())[..12]);
        let mut files = serde_json::Map::new();
        files.insert(SYSTEM.unwrap().into(), serde_json::json!({"url": format!("{}{name}", self.source.files), "size": data.len(), "sha256": hex(digest(&SHA256, &data).as_ref())}));
        self.put(&name, data);
        serde_json::json!({"version": version, "news": "Better.", "files": files})
    }
    fn plugin(&mut self, id: &str, version: &str, data: Vec<u8>) {
        let r = self.release(version, data);
        self.plugins.insert(id.into(), r);
    }
    fn sign(&self, text: &str) {
        self.put("updates.json", text);
        self.put("updates.json.sig", hex(self.key.sign(text.as_bytes()).as_ref()) + "\n");
    }
    fn list(&self) -> serde_json::Value {
        serde_json::json!({"format": 1, "date": "2026-12-26", "app": self.app, "plugins": self.plugins, "something later": true})
    }
    fn publish(&self) {
        self.sign(&self.list().to_string());
    }
    fn look(&self) -> Result<List, Trouble> {
        Signed::fetch(&self.source)?.open(&self.source)
    }
    fn installed(&self) -> Vec<Plugin> {
        let own = self.place.plugins.clone().unwrap();
        let mut all: Vec<PathBuf> = std::fs::read_dir(own).unwrap().flatten().map(|f| f.path()).filter(|p| p.is_file()).collect();
        all.sort();
        all.iter().map(|p| Plugin::load(p).unwrap()).collect()
    }
    fn offer(&self) -> Option<Offer> {
        self.look().unwrap().offer("0.4.0", &self.installed(), &self.place)
    }
    fn install(&self) -> Result<(), Failure> {
        install(&self.source, &self.offer().expect("there is something new"), &self.place, &|_, _| true)
    }
    /// Every file with what is in it, but not what an update leaves for the next start.
    fn everything(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(at: &Path, all: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for f in std::fs::read_dir(at).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() { walk(&f, all) } else { drop(all.insert(f.clone(), std::fs::read(&f).unwrap())) }
            }
        }
        let mut all = BTreeMap::new();
        walk(self.home.path(), &mut all);
        all
    }
    fn stays(&self, why: &str) {
        let before = self.everything();
        match self.install() {
            Err(Failure::Because(text)) => assert!(text.contains(why), "{text}"),
            other => panic!("{other:?} instead of {why}"),
        }
        assert!(self.everything() == before, "nothing changed, and nothing is left behind: {:?}", self.everything().keys());
    }
    fn folder(&self) -> PathBuf {
        self.home.path().canonicalize().unwrap().join("restitcher")
    }
    fn version(&self) -> String {
        let out = std::process::Command::new(&self.place.app).arg("--version").output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().into()
    }
}

#[test]
fn the_app_and_a_plugin_together() {
    let mut w = world();
    w.plugin("abc", "0.2.0", plugin("abc", "0.2.0", 1));
    w.plugin("other", "9.0.0", plugin("other", "9.0.0", 1)); // not here, so nobody's business
    w.publish();
    let offer = w.offer().unwrap();
    assert_eq!((offer.title(), offer.news(), offer.plugins.len()), ("Restitcher 0.5.0".into(), "Better.".into(), 1));
    write(&w.folder().join("mine.svg"), b"mine");
    let heard = Mutex::new(vec![]);
    install(&w.source, &offer, &w.place, &|n, all| {
        heard.lock().unwrap().push((n, all));
        true
    })
    .unwrap();
    let heard = heard.into_inner().unwrap();
    assert!(heard.windows(2).all(|p| p[0].0 <= p[1].0) && heard.last() == Some(&(offer.size(), offer.size())), "{heard:?}");

    assert_eq!(w.version(), "Restitcher 0.5.0");
    assert_eq!(w.installed()[0].info.version.as_deref(), Some("0.2.0"));
    let read = |name: &str| String::from_utf8(std::fs::read(w.folder().join(name)).unwrap()).unwrap();
    assert_eq!([read("README.md"), read("docs/FORMAT.md"), read("mine.svg")], ["Readme 0.5.0", "Format 0.5.0", "mine"]);
    assert_eq!(Plugin::load(&w.folder().join(format!("restitcher-plugin-own{EXE}"))).unwrap().info.version.as_deref(), Some("0.5.0"));
    assert!(w.folder().join(".restitcher-update/old").exists(), "the old ones wait for the next start");
    assert!(w.place.tidy());
    let left: Vec<PathBuf> = w.everything().into_keys().filter(|f| f.to_string_lossy().contains(".restitcher-update")).collect();
    assert!(left.is_empty() && !w.folder().join(".restitcher-update").exists(), "{left:?}");
    assert_eq!(w.version(), "Restitcher 0.5.0");
    assert!(w.look().unwrap().offer("0.5.0", &w.installed(), &w.place).is_none(), "that was all");

    // the server learned nothing: what was asked for, and the least that a request needs
    for head in w.asked.lock().unwrap().iter() {
        let names: Vec<String> = head.lines().skip(1).filter_map(|l| Some(l.split_once(':')?.0.to_lowercase())).collect();
        assert!(names.iter().all(|n| ["host", "user-agent", "accept"].contains(&n.as_str())), "{head}");
        assert!(head.to_lowercase().contains("user-agent: restitcher\r\n") && !head.contains("0.4.0"), "{head}");
    }
}

#[test]
fn a_plugin_alone_needs_no_new_start() {
    let mut w = world();
    w.app = w.release("0.4.0", vec![]);
    w.plugin("abc", "0.2.0", plugin("abc", "0.2.0", 1));
    w.publish();
    let offer = w.offer().unwrap();
    assert_eq!((offer.app.is_none(), offer.title()), (true, "Plugin abc 0.2.0".into()));
    w.install().unwrap();
    assert_eq!(w.installed()[0].info.version.as_deref(), Some("0.2.0"));
    assert!(!w.place.plugins.as_ref().unwrap().join(".restitcher-update").exists());
}

#[test]
fn a_list_that_isnt_ours_is_refused() {
    let w = world();
    let refused = |what: &str, why: &str| match w.look() {
        Err(Trouble::Refused(text)) => assert!(text.contains(why), "{what}: {text}"),
        other => panic!("{what}: {other:?}"),
    };
    refused("nothing there", "isn't there right now");
    w.publish();
    assert!(w.look().is_ok());
    let text = w.list().to_string();
    w.put("updates.json", text.replace("0.5.0", "0.6.0"));
    refused("changed afterwards", "isn't signed by us");
    let other = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    w.put("updates.json", text.clone());
    w.put("updates.json.sig", hex(other.sign(text.as_bytes()).as_ref()));
    refused("somebody else's key", "isn't signed by us");
    for signature in ["", "zz", "00", &"0".repeat(128)] {
        w.put("updates.json.sig", signature);
        refused("no real signature", "isn't signed by us");
    }
    w.files.lock().unwrap().remove("updates.json.sig");
    refused("no signature", "isn't there right now");
    w.sign(&text.replace(&w.source.files, "http://127.0.0.1:1/"));
    refused("another place", "another place");
    w.sign("{\"format\":1}");
    refused("signed, but not a list", "damaged");
    w.sign(&"x".repeat((1 << 20) + 1));
    refused("too long", "damaged");
    w.sign(&text.replace("\"format\":1", "\"format\":2"));
    assert_eq!(w.look().unwrap_err(), Trouble::TooNew);
    w.sign(r#"{"format":2,"all":"different"}"#);
    assert_eq!(w.look().unwrap_err(), Trouble::TooNew);
    // the real app believes our keys only, and no other place
    w.publish();
    assert!(Signed::fetch(&w.source).unwrap().open(&Source::ours()).is_err());
}

#[test]
fn nobody_there() {
    let mut w = world();
    w.source.list = "http://127.0.0.1:1/updates.json".into();
    assert_eq!(w.look().unwrap_err(), Trouble::Offline);
}

#[test]
fn older_versions_and_other_peoples_plugins_are_left_alone() {
    let mut w = world();
    w.app = w.release("0.3.0", packed(&files("0.3.0")));
    w.plugin("abc", "0.0.9", plugin("abc", "0.0.9", 1));
    w.publish();
    assert!(w.offer().is_none());
    w.plugin("abc", "0.1.0", plugin("abc", "0.1.0", 1));
    w.publish();
    assert!(w.offer().is_none(), "the same is not newer");
    w.plugin("abc", "0.2.0", plugin("abc", "0.2.0", 1));
    w.publish();
    assert!(w.offer().is_some());
    let elsewhere = w.home.path().join(format!("work/restitcher-plugin-abc{EXE}"));
    write(&elsewhere, &plugin("abc", "0.1.0", 1));
    // Another test that starts a program right now can hold the new file open for a moment ("Text file busy").
    let load = || (0..20).find_map(|_| Plugin::load(&elsewhere).map_err(|_| std::thread::sleep(std::time::Duration::from_millis(50))).ok());
    let theirs = [load().expect("it starts")];
    assert!(w.look().unwrap().offer("0.4.0", &theirs, &w.place).is_none(), "not in a folder of ours");
    let mut release = w.app.clone();
    release["version"] = "0.5.0".into();
    release["files"] = serde_json::json!({"another system": release["files"][SYSTEM.unwrap()]});
    w.app = release;
    w.plugins.clear();
    w.publish();
    assert!(w.offer().is_none(), "nothing for this system");
}

#[test]
fn a_file_that_isnt_what_the_list_says_is_never_used() {
    let w = world();
    w.publish();
    let name = w.app["files"][SYSTEM.unwrap()]["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let good = w.files.lock().unwrap()[&name].clone();
    w.put(&name, &good[..good.len() - 1]);
    w.stays("isn't what we published");
    w.put(&name, [good.as_slice(), b"x"].concat());
    w.stays("isn't what we published");
    let mut other = good.clone();
    other[100] ^= 1;
    w.put(&name, other);
    w.stays("isn't what we published");
    w.files.lock().unwrap().remove(&name);
    w.stays("isn't there right now");
    w.put(&name, good);
    w.install().unwrap();
}

#[test]
fn a_new_version_that_doesnt_work_stays_out() {
    let mut w = world();
    let mut without = |change: &dyn Fn(&mut Content), why: &str| {
        let mut all = files("0.5.0");
        change(&mut all);
        w.app = w.release("0.5.0", packed(&all));
        w.publish();
        w.stays(why);
    };
    without(&|all| all.retain(|f| !f.0.ends_with(&format!("restitcher-app{EXE}"))), "isn't complete");
    without(&|all| all.iter_mut().filter(|f| f.0.ends_with(&format!("restitcher-app{EXE}"))).for_each(|f| f.1 = app("0.4.9")), "isn't the one");
    without(&|all| all.iter_mut().filter(|f| f.0.ends_with(&format!("restitcher-app{EXE}"))).for_each(|f| f.1 = program(&[])), "doesn't run");
    without(&|all| all.iter_mut().filter(|f| f.0.ends_with(&format!("plugin-own{EXE}"))).for_each(|f| f.1 = b"rubbish".to_vec()), "doesn't");
    without(&|all| all.push(("../out".into(), vec![])), "no place");
    // the app is fine, but not the plugin: then neither goes in
    w.app = w.release("0.5.0", packed(&files("0.5.0")));
    for bad in [plugin("abc", "0.3.0", 1), plugin("xyz", "0.2.0", 1), plugin("abc", "0.2.0", 2)] {
        w.plugin("abc", "0.2.0", bad);
        w.publish();
        w.stays("isn't the one");
    }
}

#[test]
fn a_new_contract_comes_with_app_and_plugins_together() {
    let mut w = world();
    let mut all = files("0.5.0");
    all.iter_mut().filter(|f| f.0.ends_with(&format!("plugin-own{EXE}"))).for_each(|f| f.1 = plugin("own", "0.5.0", 2));
    w.app = w.release("0.5.0", packed(&all));
    w.plugin("abc", "0.2.0", plugin("abc", "0.2.0", 2));
    w.publish();
    w.install().unwrap();
    assert_eq!(w.version(), "Restitcher 0.5.0");
}

#[test]
fn stopping_changes_nothing() {
    let w = world();
    w.publish();
    let (before, offer) = (w.everything(), w.offer().unwrap());
    assert_eq!(install(&w.source, &offer, &w.place, &|n, _| n < 100), Err(Failure::Stopped));
    assert_eq!(install(&w.source, &offer, &w.place, &|n, all| n < all), Err(Failure::Stopped), "at the last moment");
    assert_eq!(w.everything(), before);
}

#[test]
fn a_failure_in_the_middle_puts_everything_back() {
    let mut w = world();
    w.plugin("abc", "0.2.0", plugin("abc", "0.2.0", 1));
    w.publish();
    let offer = w.offer().unwrap();
    // `docs` is a file, so the new `docs/FORMAT.md` can't go there. By then some of the others are in already.
    let docs = w.folder().join("docs");
    std::fs::remove_dir_all(&docs).unwrap();
    std::fs::write(&docs, "in the way").unwrap();
    let before = w.everything();
    let result = install(&w.source, &offer, &w.place, &|_, _| true);
    assert!(matches!(&result, Err(Failure::Because(t)) if t.contains("couldn't replace")), "{result:?}");
    assert!(w.everything() == before, "{:?}", w.everything().keys());
    assert_eq!(w.version(), "Restitcher 0.4.0");
}

/// The power went off between two files.
#[test]
fn the_next_start_repairs_a_cut_off_update() {
    let w = world();
    let (at, before) = (w.folder(), w.everything());
    let desk = at.join(".restitcher-update");
    write(&desk.join("names"), b"README.md\nadded.txt\nLICENSES-LIBRARIES.txt");
    write(&desk.join("new/LICENSES-LIBRARIES.txt"), b"new");
    std::fs::create_dir_all(desk.join("old")).unwrap();
    std::fs::rename(at.join("README.md"), desk.join("old/README.md")).unwrap();
    write(&at.join("README.md"), b"new");
    write(&at.join("added.txt"), b"new");
    assert!(w.place.tidy());
    assert_eq!(w.everything(), before);

    // a list of names from somebody else moves nothing out there
    write(&w.home.path().join("precious"), b"mine");
    write(&desk.join("names"), b"../precious");
    std::fs::create_dir_all(desk.join("new")).unwrap();
    assert!(!w.place.tidy() && w.home.path().join("precious").exists());
    std::fs::remove_file(desk.join("names")).unwrap();
    assert!(w.place.tidy());

    // while another window is at work there, it is left alone
    write(&desk.join("lock"), b"");
    let lock = std::fs::File::open(desk.join("lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(!w.place.tidy() && desk.exists());
    w.publish();
    assert!(matches!(w.install(), Err(Failure::Because(t)) if t.contains("another window")));
    drop(lock);
    w.install().unwrap();
}

/// Only the program was copied to a folder with other things in it.
#[test]
fn other_peoples_files_stay() {
    if cfg!(target_os = "macos") {
        return;
    }
    let mut w = world();
    let bin = w.home.path().canonicalize().unwrap().join("bin");
    let mine = bin.join(format!("my-restitcher{EXE}"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(&w.place.app, &mine).unwrap();
    write(&bin.join("README.md"), b"about something else");
    write(&bin.join("docs/FORMAT.md"), b"something else");
    w.place.app = mine;
    w.publish();
    w.install().unwrap();
    assert!(w.place.tidy());
    assert_eq!(w.version(), "Restitcher 0.5.0");
    let mut names: Vec<String> = std::fs::read_dir(&bin).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["README.md".to_string(), "docs".into(), format!("my-restitcher{EXE}"), format!("restitcher-plugin-own{EXE}")]);
    assert_eq!(std::fs::read(bin.join("README.md")).unwrap(), b"about something else");
    assert_eq!(std::fs::read(bin.join("docs/FORMAT.md")).unwrap(), b"something else");
}

/// This is only about folders, so it can be tried on every system that can start a script.
#[cfg(unix)]
#[test]
fn a_mac_app_is_replaced_as_a_whole() {
    let mut w = world();
    let apps = w.home.path().canonicalize().unwrap().join("Applications");
    let bundle = apps.join("Stitches.app");
    write(&bundle.join("Contents/MacOS/restitcher-app"), &app("0.4.0"));
    write(&bundle.join("Contents/MacOS/restitcher-plugin-own"), &plugin("own", "0.4.0", 1));
    write(&bundle.join("Contents/MacOS/restitcher-plugin-extra"), &plugin("extra", "1.0.0", 1));
    write(&bundle.join("Contents/old.txt"), b"gone later");
    w.place.app = bundle.join("Contents/MacOS/restitcher-app");
    let new = [
        ("README.md", b"readme".to_vec()),
        ("restitcher", program(&[("plugins", "")])),
        ("Restitcher.app/Contents/Info.plist", b"0.5.0".to_vec()),
        ("Restitcher.app/Contents/MacOS/restitcher-app", app("0.5.0")),
        ("Restitcher.app/Contents/MacOS/restitcher-plugin-own", plugin("own", "0.5.0", 1)),
    ];
    w.app = w.release("0.5.0", packed(&new.map(|(n, d)| (n.to_string(), d))));
    w.publish();
    w.install().unwrap();
    assert!(w.place.tidy());
    assert_eq!(w.version(), "Restitcher 0.5.0");
    let names: Vec<_> = std::fs::read_dir(&apps).unwrap().flatten().map(|f| f.file_name()).collect();
    assert_eq!(names, ["Stitches.app"], "under the name it had, and nothing beside it");
    assert!(!bundle.join("Contents/old.txt").exists() && bundle.join("Contents/Info.plist").exists());
    assert!(w.place.plugins.as_ref().unwrap().join("restitcher-plugin-extra").exists(), "a plugin that was added inside moved to the user's own");

    w.place.app = "/private/var/folders/x/AppTranslocation/1/d/Restitcher.app/Contents/MacOS/restitcher-app".into();
    let offer = w.look().unwrap().offer("0.4.0", &[], &w.place).unwrap();
    assert!(matches!(install(&w.source, &offer, &w.place, &|_, _| true), Err(Failure::Because(t)) if t.contains("Applications")));
}

#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let mut w = world();
    w.plugin("abc", "0.2.0", plugin("abc", "0.2.0", 1));
    w.publish();
    for folder in [w.folder(), w.place.plugins.clone().unwrap()] {
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o555)).unwrap();
        if std::fs::write(folder.join("try"), "").is_ok() {
            return; // the administrator can write everywhere
        }
        let asked = w.asked.lock().unwrap().len();
        w.stays("can't write");
        assert_eq!(w.asked.lock().unwrap().len(), asked + 2, "only the list, because it can't work anyway");
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o755)).unwrap();
    }
}
