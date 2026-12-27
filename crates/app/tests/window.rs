//! Presses the real buttons, with the real plugins. Set RESTITCHER_PICTURES to a folder to get a picture of every screen.

#[path = "window/page.rs"]
mod page;
#[path = "window/report.rs"]
mod report;
#[cfg(unix)] // the programs in there are scripts
#[path = "window/update.rs"]
mod update;

use eframe::egui::{vec2, Event, Key, Theme};
use egui_kittest::{kittest::{NodeT, Queryable}, Harness};
use restitcher_app::{Answer, App, Ask, Reply};
use restitcher_core::plugin::{self, Plugin};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

type Window = Harness<'static, App>;
/// What the user will choose in the system's windows, and what they were asked.
type Hands = Arc<Mutex<(Vec<PathBuf>, Vec<String>)>>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn sample(name: &str) -> PathBuf {
    root().join("tests/synthetic").join(name)
}

fn window(file: Option<PathBuf>) -> (Window, Hands) {
    window_with(None, file)
}
/// With a folder for added plugins. The user's own one is never touched.
fn window_with(folder: Option<PathBuf>, file: Option<PathBuf>) -> (Window, Hands) {
    let hands = Hands::default();
    let h = hands.clone();
    let ask = move |a: Ask, _: &eframe::Frame, reply: Reply| {
        let mut h = h.lock().unwrap();
        h.1.push(match a {
            Ask::Design(ends) => format!("open {}", ends.join(" ")),
            Ask::Plugin => "plugin".into(),
            Ask::Save { name, extension, .. } => format!("save {name} as {extension}"),
            Ask::Folder(_) => "folder".into(),
        });
        reply.give(h.0.pop());
    };
    (window_asking(Box::new(ask), folder, file), hands)
}
fn window_asking(ask: Answer, folder: Option<PathBuf>, file: Option<PathBuf>) -> Window {
    static PLUGINS: Once = Once::new();
    PLUGINS.call_once(|| {
        // the plugins are built in a folder above the one the tests are in; how far above depends on the version of cargo
        let plugin = format!("restitcher-plugin-inkstitch{}", std::env::consts::EXE_SUFFIX);
        let test = std::env::current_exe().unwrap();
        let built = test.ancestors().skip(1).find(|f| f.join(&plugin).is_file()).expect("run cargo test --workspace, that builds the plugins too");
        std::env::set_var("RESTITCHER_PLUGIN_PATH", built);
    });
    Harness::builder().with_size(vec2(540.0, 600.0)).with_pixels_per_point(2.0).with_theme(Theme::Light).build_eframe(move |cc| App::new(&cc.egui_ctx, ask, folder, file))
}

fn until(w: &mut Window, label: &str) {
    let start = Instant::now();
    loop {
        w.run_steps(12);
        if w.query_by_label(label).is_some() {
            return w.run_steps(20); // let the small movements finish
        }
        if start.elapsed() > Duration::from_secs(60) {
            panic!("never saw {label:?}, only {:?}", labels(w));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
fn labels(w: &Window) -> Vec<String> {
    w.query_all_by(|_| true).filter_map(|n| n.accesskit_node().label().or(n.accesskit_node().value())).collect()
}
fn press(w: &mut Window, label: &str) {
    w.get_by_label(label).click();
    w.run_steps(12);
    w.remove_cursor();
    w.run_steps(20);
}
fn picture(w: &mut Window, name: &str) {
    if let Some(d) = std::env::var_os("RESTITCHER_PICTURES") {
        w.render().unwrap().save(Path::new(&d).join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn a_design_goes_from_one_program_to_another() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("shapes.svg");
    std::fs::copy(sample("shapes.svg"), &file).unwrap();
    let (mut w, hands) = window(None);
    until(&mut w, "Drop a design here");
    w.run_steps(20);
    picture(&mut w, "1-start");
    hands.lock().unwrap().0.push(file.clone());
    press(&mut w, "Choose a file");
    assert!(hands.lock().unwrap().1[0].starts_with("open "), "{:?}", hands.lock().unwrap().1);
    until(&mut w, "Take it to");
    picture(&mut w, "2-opened");
    assert!(w.query_by_label("Ink/Stitch").is_none(), "it is an Ink/Stitch file already");
    press(&mut w, "Bold Bobbin");
    picture(&mut w, "3-chosen");

    let out = d.path().join("shapes.vemb");
    hands.lock().unwrap().0.push(d.path().join("shapes")); // the ending is added if it was typed away
    press(&mut w, "Convert");
    until(&mut w, "Ready for Bold Bobbin");
    picture(&mut w, "4-saved");
    assert_eq!(hands.lock().unwrap().1[1], "save shapes.vemb as vemb");
    assert!(std::fs::metadata(&out).unwrap().len() > 500);

    press(&mut w, "Convert another");
    assert!(w.query_by_label("Choose a file").is_some());
}

#[test]
fn the_opened_file_is_never_replaced_and_closing_a_dialog_is_fine() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("shapes.svg");
    std::fs::copy(sample("shapes.svg"), &file).unwrap();
    let before = std::fs::read(&file).unwrap();
    let (mut w, hands) = window(Some(file.clone()));
    until(&mut w, "Take it to");
    press(&mut w, "ZigZag");
    press(&mut w, "Convert"); // no answer: the dialog was closed
    assert!(w.query_by_label("Take it to").is_some());
    assert_eq!(hands.lock().unwrap().1, ["save shapes.zigzag.svg as svg"]);
    hands.lock().unwrap().0.push(file.clone());
    press(&mut w, "Convert");
    until(&mut w, "That is the file you opened");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    press(&mut w, "Try another file");
    assert!(w.query_by_label("Choose a file").is_some());
}

fn plugins_are_there(w: &mut Window) {
    while w.state().plugins.is_none() {
        w.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_font_without_anywhere_to_go() {
    let (mut w, hands) = window(None);
    until(&mut w, "Drop a design here");
    plugins_are_there(&mut w);
    w.state_mut().plugins.as_mut().unwrap().retain(|p| p.info.id == "inkstitch");
    hands.lock().unwrap().0.push(sample("font/font.json"));
    press(&mut w, "Choose a file");
    until(&mut w, "Nowhere to go");
    assert!(w.query_by_label("Find plugins").is_some());
    picture(&mut w, "5-font-alone");
}

#[test]
fn a_font_gets_the_ending_for_fonts() {
    let d = tempfile::tempdir().unwrap();
    let (mut w, hands) = window(Some(sample("font")));
    until(&mut w, "Take it to");
    press(&mut w, "Bold Bobbin");
    hands.lock().unwrap().0.push(d.path().join("blocks.bbf"));
    press(&mut w, "Convert");
    until(&mut w, "Ready for Bold Bobbin");
    let asked = hands.lock().unwrap().1.last().unwrap().clone();
    assert!(asked.starts_with("save ") && asked.ends_with(".bbf as bbf"), "{asked}");
    assert!(std::fs::metadata(d.path().join("blocks.bbf")).unwrap().len() > 500);
}

/// On a Mac, waiting for the Save window inside a drawing ended the whole app (0.5.0 and before). So the app asks, goes on, and is told later.
#[test]
fn the_app_goes_on_while_a_window_is_open() {
    let d = tempfile::tempdir().unwrap();
    let open = Arc::<Mutex<Vec<Reply>>>::default();
    let o = open.clone();
    let mut w = window_asking(Box::new(move |_, _, reply| o.lock().unwrap().push(reply)), None, Some(sample("shapes.svg")));
    let answer = |file: Option<PathBuf>| open.lock().unwrap().pop().expect("a window is open").give(file);
    until(&mut w, "Take it to");
    press(&mut w, "Bold Bobbin");
    press(&mut w, "Convert");
    w.run_steps(30);
    assert!(w.query_by_label("Take it to").is_some());
    press(&mut w, "Convert");
    assert_eq!(open.lock().unwrap().len(), 1, "one window at a time");

    answer(None);
    w.run_steps(5);
    assert!(w.query_by_label("Take it to").is_some(), "closed: nothing happens");

    // the window goes away without a word
    press(&mut w, "Convert");
    open.lock().unwrap().clear();
    w.run_steps(5);

    // the user leaves the design before answering
    press(&mut w, "Convert");
    press(&mut w, "Back");
    let late = d.path().join("late.vemb");
    answer(Some(late.clone()));
    w.run_steps(30);
    assert!(w.query_by_label("Choose a file").is_some() && !late.exists());

    press(&mut w, "Choose a file");
    answer(Some(sample("shapes.svg")));
    until(&mut w, "Take it to");
    press(&mut w, "Bold Bobbin");
    press(&mut w, "Convert");
    let made = d.path().join("made.vemb");
    answer(Some(made.clone()));
    until(&mut w, "Ready for Bold Bobbin");
    assert!(made.exists());
}

/// A font from a program of its own: a plugin that always answers with our test font.
#[cfg(unix)]
#[test]
fn a_font_becomes_a_folder() {
    let d = tempfile::tempdir().unwrap();
    let (mut w, hands) = window(None);
    let built = PathBuf::from(std::env::var_os("RESTITCHER_PLUGIN_PATH").unwrap());
    let font = Plugin::load(&built.join("restitcher-plugin-inkstitch")).unwrap().read(&sample("font/font.json")).unwrap();
    std::fs::write(d.path().join("font.intent"), serde_json::to_vec(&font).unwrap()).unwrap();
    let info = r#"{"contract":1,"id":"other","name":"Other","extensions":[".other"],"reads":{"font":["satin","fill","run"]}}"#;
    let script = format!("#!/bin/sh\n[ $1 = info ] && echo '{info}' || cat '{}'\n", d.path().join("font.intent").display());
    let download = d.path().join("restitcher-plugin-other");
    std::fs::write(&download, script).unwrap();
    let other = plugin::add(&download, &d.path().join("plugins")).unwrap();
    until(&mut w, "Drop a design here");
    plugins_are_there(&mut w);
    w.state_mut().plugins.as_mut().unwrap().push(other);

    std::fs::write(d.path().join("Blocks.other"), "").unwrap();
    hands.lock().unwrap().0.push(d.path().join("Blocks.other"));
    press(&mut w, "Choose a file");
    until(&mut w, "Take it to");
    picture(&mut w, "5-font");
    hands.lock().unwrap().0.push(d.path().join("out"));
    press(&mut w, "Convert");
    until(&mut w, "Ready for Ink/Stitch");
    assert!(d.path().join("out/Test Blocks/font.json").exists());
}

/// What only shows for a moment, and the icon: just the pictures.
#[test]
fn moments() {
    let (mut w, _) = window(None);
    until(&mut w, "Drop a design here");
    w.input_mut().hovered_files.push(Default::default());
    w.run_steps(3);
    assert!(w.query_by_label("Let go!").is_some());
    picture(&mut w, "b-hover");
    if let Some(d) = std::env::var_os("RESTITCHER_PICTURES") {
        let mut icon = Harness::builder().with_size(vec2(512.0, 512.0)).with_pixels_per_point(2.0).build_ui(|ui| {
            let all = ui.ctx().content_rect();
            restitcher_app::icon_art(&mut ui.new_child(eframe::egui::UiBuilder::new().max_rect(all)));
        });
        icon.render().unwrap().save(Path::new(&d).join("icon.png")).unwrap();
    }
}

#[test]
fn what_cannot_be_opened_says_so() {
    let d = tempfile::tempdir().unwrap();
    let (mut w, _) = window(Some(d.path().join("logo.xyz")));
    until(&mut w, "New to me");
    assert!(w.query_by_label("Find plugins").is_some());
    picture(&mut w, "6-unknown");
    let bad = d.path().join("bad.svg");
    std::fs::write(&bad, "<svg").unwrap();
    let (mut w, _) = window(Some(bad));
    until(&mut w, "I can't open this one");
    picture(&mut w, "7-broken");
}

#[test]
fn the_keyboard_is_enough() {
    let (mut w, hands) = window(None);
    until(&mut w, "Drop a design here");
    w.key_press(Key::Tab);
    w.run_steps(20);
    picture(&mut w, "8-keyboard");
    w.event(Event::Key { key: Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
    w.run_steps(5);
    assert_eq!(hands.lock().unwrap().1.len(), 1, "Space presses the button that Tab went to");
}

#[test]
fn a_plugin_is_added_after_a_yes_and_can_go_again() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("own");
    // the template, as someone would download it
    let file = d.path().join("restitcher-plugin-dots-any-system.py");
    std::fs::copy(root().join("examples/plugin-template/restitcher-plugin-dots.py"), &file).unwrap();
    let (mut w, hands) = window_with(Some(folder.clone()), Some(file.clone()));
    until(&mut w, "Add this plugin?");
    picture(&mut w, "9-new-plugin");
    press(&mut w, "No thanks");
    assert!(!folder.join("restitcher-plugin-dots.py").exists(), "nothing happens without a yes");

    until(&mut w, "Drop a design here");
    let formats = w.query_all_by(|n| n.label().is_some_and(|l| l.ends_with("ormats"))).next().unwrap().accesskit_node().label().unwrap();
    press(&mut w, &formats);
    hands.lock().unwrap().0.push(file);
    press(&mut w, "Add a plugin");
    until(&mut w, "Add this plugin?");
    press(&mut w, "Add it");
    let name = "Dots (example)";
    until(&mut w, name);
    picture(&mut w, "a-formats");
    assert!(folder.join("restitcher-plugin-dots.py").exists());
    press(&mut w, &format!("Remove {name}"));
    let start = Instant::now();
    while w.query_by_label(name).is_some() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(15));
        w.run_steps(5);
    }
    assert!(!folder.join("restitcher-plugin-dots.py").exists(), "{:?}", labels(&w));
}
