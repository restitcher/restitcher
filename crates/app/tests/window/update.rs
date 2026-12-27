//! New versions, from the look at the start to the new start. The server is on this computer and the key is our own; what goes wrong when is tested in
//! `crates/update`.

use super::*;
use restitcher_app::Updates;
use restitcher_update::{Place, Source, SYSTEM};
use ring::digest::{digest, SHA256};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Where the app is and where it leaves its note. On a Mac it is in a bundle, as in the download.
const HERE: &str = if cfg!(target_os = "macos") { "here/Restitcher.app/Contents/MacOS" } else { "here" };
/// So that the Mac can start it.
const PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>restitcher-app</string><key>CFBundleIdentifier</key><string>io.github.restitcher.test</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>"#;

type Files = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

struct World {
    d: tempfile::TempDir,
    files: Files,
    /// What was asked for.
    asked: Arc<Mutex<Vec<String>>>,
    /// The new app stops after a third, until this is false.
    hold: Arc<AtomicBool>,
    source: Source,
    key: Ed25519KeyPair,
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn write(file: &Path, data: &[u8]) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, data).unwrap();
    std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}
/// Started without a word, it leaves a note that it was.
fn app(version: &str) -> String {
    format!("#!/bin/sh\n[ \"$1\" = --version ] && echo 'Restitcher {version}' || echo {version} > \"$(dirname \"$0\")/started\"\n")
}
fn plugin(version: &str) -> String {
    let info = format!(r#"{{"contract":1,"id":"abc","name":"Abc Stitch","version":"{version}","extensions":[".abc"],"reads":{{"design":["run"]}}}}"#);
    format!("#!/bin/sh\necho '{info}'\n")
}

fn world() -> World {
    let d = tempfile::tempdir().unwrap();
    write(&d.path().join(HERE).join("restitcher-app"), app("0.0.1").as_bytes());
    write(&d.path().join("plugins/restitcher-plugin-abc"), plugin("0.1.0").as_bytes());
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", door.local_addr().unwrap());
    let (files, asked) = (Files::default(), Arc::<Mutex<Vec<String>>>::default());
    let hold = Arc::new(AtomicBool::new(true));
    let (f, a, h) = (files.clone(), asked.clone(), hold.clone());
    std::thread::spawn(move || {
        for mut s in door.incoming().flatten() {
            let (mut head, mut b) = (vec![], [0]);
            while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
                head.push(b[0]);
            }
            let name = String::from_utf8_lossy(&head).split(' ').nth(1).unwrap_or_default().trim_start_matches('/').to_string();
            a.lock().unwrap().push(name.clone());
            let data = f.lock().unwrap().get(&name).cloned();
            let (status, data) = data.map_or((404, vec![]), |d| (200, d));
            let _ = write!(s, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", data.len());
            let _ = s.write_all(&data[..data.len() / 3]);
            while name == "app" && h.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = s.write_all(&data[data.len() / 3..]);
        }
    });
    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let source = Source { list: format!("{address}updates.json"), files: address, keys: vec![key.public_key().as_ref().try_into().unwrap()] };
    World { d, files, asked, hold, source, key }
}

impl World {
    fn release(&self, name: &str, version: &str, news: &str, data: Vec<u8>) -> serde_json::Value {
        let sum = hex(digest(&SHA256, &data).as_ref());
        let mut files = serde_json::Map::new();
        files.insert(SYSTEM.unwrap().into(), serde_json::json!({"url": format!("{}{name}", self.source.files), "size": data.len(), "sha256": sum}));
        self.files.lock().unwrap().insert(name.into(), data);
        serde_json::json!({"version": version, "news": news, "files": files})
    }
    fn publish(&self, app_version: &str, plugin_version: &str, format: u32) {
        let mut x = 1u64;
        let noise = std::iter::repeat_with(|| {
            x = (x ^ x << 13) ^ (x ^ x << 13) >> 7;
            x ^= x << 17;
            (x >> 32) as u8
        });
        let filling: Vec<u8> = noise.take(1_500_000).collect(); // so that packing doesn't make it small
        let bin = [("x/restitcher-app".to_string(), app(app_version).into_bytes()), ("x/restitcher-plugin-own".into(), plugin("9.9.9").into_bytes()), ("x/more".into(), filling)];
        let mac = [
            ("x/Restitcher.app/Contents/Info.plist".to_string(), PLIST.into()),
            ("x/Restitcher.app/Contents/MacOS/restitcher-app".into(), app(app_version).into_bytes()),
            ("x/more".into(), bin[2].1.clone()),
        ];
        let zip = plugin_common::zip::pack_all(if cfg!(target_os = "macos") { &mac } else { &bin });
        let list = serde_json::json!({
            "format": format, "date": "2026-12-26",
            "app": self.release("app", app_version, "New versions come by themselves.", zip),
            "plugins": {"abc": self.release("abc", plugin_version, "Letters are smoother.", plugin(plugin_version).into())},
        })
        .to_string();
        let mut files = self.files.lock().unwrap();
        files.insert("updates.json.sig".into(), hex(self.key.sign(list.as_bytes()).as_ref()).into());
        files.insert("updates.json".into(), list.into());
    }
    fn memory(&self) -> PathBuf {
        self.d.path().join("updates.json")
    }
    fn window(&self) -> Window {
        let plugins = self.d.path().join("plugins");
        let (mut w, _) = window_with(Some(plugins.clone()), None);
        let place = Place { app: self.d.path().canonicalize().unwrap().join(HERE).join("restitcher-app"), plugins: Some(plugins) };
        let updates = Updates::new(self.source.clone(), place, Some(self.memory()));
        let empty = App::new(&w.ctx, Box::new(|_, _, _| {}), None, None);
        let app = std::mem::replace(w.state_mut(), empty);
        *w.state_mut() = app.with_updates(Some(updates));
        plugins_are_there(&mut w);
        w
    }
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
    fn waits_for_an_answer(&self, w: &mut Window) {
        let start = Instant::now();
        while !self.memory().exists() && start.elapsed() < Duration::from_secs(20) {
            w.run_steps(3);
            std::thread::sleep(Duration::from_millis(10));
        }
        w.run_steps(20);
    }
}

fn formats(w: &Window) -> String {
    format!("{} formats", w.state().plugins.as_ref().unwrap().len())
}

#[test]
fn one_tap_brings_the_new_app_and_its_plugins() {
    let world = world();
    world.publish("9.0.0", "0.2.0", 1);
    let mut w = world.window();
    until(&mut w, "Restitcher 9.0.0 is here");
    picture(&mut w, "u1-here");
    assert_eq!(world.asked(), ["updates.json", "updates.json.sig"], "nothing else is fetched without the tap");
    press(&mut w, "Update");
    until(&mut w, "Getting Restitcher 9.0.0");
    picture(&mut w, "u2-getting");
    world.hold.store(false, Relaxed);
    until(&mut w, "Restitcher 9.0.0 is ready");
    picture(&mut w, "u3-ready");
    let started = world.d.path().join(HERE).join("started");
    assert!(!started.exists());
    press(&mut w, "Restart");
    let start = Instant::now();
    while std::fs::read_to_string(&started).unwrap_or_default().is_empty() && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(std::fs::read_to_string(started).unwrap(), "9.0.0\n");
    let new = Plugin::load(&world.d.path().join("plugins/restitcher-plugin-abc")).unwrap();
    assert_eq!(new.info.version.as_deref(), Some("0.2.0"));
}

#[test]
fn a_new_plugin_is_ready_at_once() {
    let world = world();
    world.publish("0.0.1", "0.2.0", 1);
    let mut w = world.window();
    until(&mut w, "Abc Stitch 0.2.0 is here");
    picture(&mut w, "u4-plugin");
    press(&mut w, "Update");
    until(&mut w, "Abc Stitch 0.2.0: ready to use.");
    picture(&mut w, "u5-plugin-ready");
    press(&mut w, "Back");
    assert!(w.query_by_label("Update").is_none());
}

#[test]
fn it_looks_once_a_day_and_not_at_all_if_switched_off() {
    let world = world();
    world.publish("0.0.1", "0.1.0", 1);
    let mut w = world.window();
    world.waits_for_an_answer(&mut w);
    assert_eq!(world.asked().len(), 2);
    assert!(w.query_by_label("Update").is_none(), "nothing new, so not a word");
    drop(w);
    let mut w = world.window();
    w.run_steps(20);
    let formats = formats(&w);
    press(&mut w, &formats);
    picture(&mut w, "u6-formats");
    assert!(world.asked().is_empty(), "it looked today already");
    press(&mut w, "Look now");
    until(&mut w, &format!("You have the newest: {}.", env!("CARGO_PKG_VERSION")));
    picture(&mut w, "u7-newest");
    assert_eq!(world.asked().len(), 2);

    press(&mut w, "Look for updates");
    world.publish("9.0.0", "0.1.0", 1);
    let day = std::fs::read_to_string(world.memory()).unwrap();
    let at = day.find("\"looked\":").unwrap() + 9;
    std::fs::write(world.memory(), format!("{}0{}", &day[..at], &day[day[at..].find(',').unwrap() + at..])).unwrap();
    let mut w = world.window();
    w.run_steps(20);
    std::thread::sleep(Duration::from_millis(300));
    w.run_steps(20);
    assert!(world.asked().is_empty() && w.query_by_label("Update").is_none(), "a day later, but switched off");
    press(&mut w, &formats);
    press(&mut w, "Look now");
    until(&mut w, "Restitcher 9.0.0 is here");
    assert!(w.query_by_label("Choose a file").is_some());
}

#[test]
fn trouble_is_said_only_if_someone_asked() {
    let world = world();
    let mut away = world.window();
    world.waits_for_an_answer(&mut away);
    assert!(away.query_by_label("Update").is_none() && away.query_by_label("Choose a file").is_some());
    let formats = formats(&away);
    press(&mut away, &formats);
    press(&mut away, "Look now");
    until(&mut away, "What I looked for isn't there right now. Please try again later.");
    picture(&mut away, "u8-trouble");

    world.publish("9.0.0", "0.1.0", 1);
    press(&mut away, "Look now");
    until(&mut away, "Restitcher 9.0.0 is here");
    let app = world.files.lock().unwrap().remove("app").unwrap();
    press(&mut away, "Update");
    until(&mut away, "The update didn't work");
    picture(&mut away, "u9-failed");
    assert!(away.query_by_label("Open web page").is_some());
    press(&mut away, "Back");
    world.files.lock().unwrap().insert("app".into(), app);
    press(&mut away, "Update");
    until(&mut away, "Getting Restitcher 9.0.0");
    press(&mut away, "Stop");
    world.hold.store(false, Relaxed);
    assert!(away.query_by_label("Update").is_some(), "and it can be tried again");
    std::thread::sleep(Duration::from_millis(500));
    away.run_steps(20);
    assert!(away.query_by_label("Update").is_some());
    assert!(std::fs::read_to_string(world.d.path().join(HERE).join("restitcher-app")).unwrap().contains("0.0.1"));

    world.publish("9.0.0", "0.1.0", 2);
    press(&mut away, &formats);
    press(&mut away, "Look now");
    until(&mut away, "A new Restitcher is here");
    picture(&mut away, "u10-too-old");
}
