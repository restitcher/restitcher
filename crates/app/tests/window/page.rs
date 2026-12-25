//! The window as it is in a web page. The browser is played by `Browser`; the rest is real.

use super::*;
use plugin_common::zip;
use restitcher_app::web::{self, Door, File, Page};
use restitcher_core::{convert, Allow};

#[derive(Default)]
struct Seen {
    /// What the person will choose.
    choose: Vec<File>,
    downloads: Vec<(String, Vec<u8>)>,
    sent: Vec<Vec<u8>>,
    broken: bool,
}
struct Browser(Door, Arc<Mutex<Seen>>);

impl Page for Browser {
    fn choose_files(&self) {
        self.0.files(std::mem::take(&mut self.1.lock().unwrap().choose));
    }
    fn work(&self, job: Vec<u8>) {
        let (door, broken) = (self.0.clone(), self.1.lock().unwrap().broken);
        std::thread::spawn(move || door.done((!broken).then(|| web::work(&built_in(), &job))));
    }
    fn download(&self, name: &str, data: &[u8]) {
        self.1.lock().unwrap().downloads.push((name.into(), data.into()));
    }
    fn send(&self, _: &str, body: Vec<u8>) {
        self.1.lock().unwrap().sent.push(body);
        self.0.sent(Some((201, "number ABC-234\n".into())));
    }
}

fn built_in() -> Vec<Plugin> {
    let all = [
        Plugin::built_in(|words, input| restitcher_plugin_inkstitch::PLUGIN.answer(words, || Ok(input.into()))),
        Plugin::built_in(|words, input| restitcher_plugin_vemb::PLUGIN.answer(words, || Ok(input.into()))),
        Plugin::built_in(|words, input| restitcher_plugin_zigzag::PLUGIN.answer(words, || Ok(input.into()))),
    ];
    all.map(Result::unwrap).into()
}

fn page(size: [f32; 2]) -> (Window, Arc<Mutex<Seen>>) {
    let seen = Arc::<Mutex<Seen>>::default();
    let s = seen.clone();
    let make = move |cc: &mut eframe::CreationContext| App::in_page(&cc.egui_ctx, built_in(), |door| Browser(door, s));
    let w = Harness::builder().with_size(vec2(size[0], size[1])).with_pixels_per_point(2.0).with_theme(Theme::Light).build_eframe(make);
    (w, seen)
}
fn choose(w: &mut Window, seen: &Mutex<Seen>, files: Vec<File>) {
    seen.lock().unwrap().choose = files;
    press(w, "Choose a file");
}
fn file(name: &str) -> File {
    (name.into(), std::fs::read(sample(name)).unwrap())
}

/// What the command writes, with the plugins as programs.
fn by_command(input: &Path, to: &str, output: &str) -> Vec<(String, Vec<u8>)> {
    window(None); // sets the folder with the plugins
    let (plugins, _) = plugin::find_with(None);
    let from = restitcher_core::choose(&plugins, input, None, true).unwrap();
    let to = plugins.iter().find(|p| p.info.id == to).unwrap();
    let d = tempfile::tempdir().unwrap();
    convert(from, input, to, &d.path().join(output), Allow { loss: true, replace: false }).unwrap();
    let mut all: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().map(|f| (f.file_name().into_string().unwrap(), std::fs::read(f.path()).unwrap())).collect();
    all.sort();
    all
}

#[test]
fn a_page_gives_the_same_file_as_the_command() {
    for (name, size) in [("page", [540.0, 600.0]), ("phone", [360.0, 540.0])] {
        let (mut w, seen) = page(size);
        until(&mut w, "Drop a design here");
        picture(&mut w, &format!("{name}-1-start"));
        choose(&mut w, &seen, vec![file("shapes.svg")]);
        until(&mut w, "Take it to");
        press(&mut w, "Bold Bobbin");
        picture(&mut w, &format!("{name}-2-opened"));
        press(&mut w, "Convert");
        until(&mut w, "Ready for Bold Bobbin");
        picture(&mut w, &format!("{name}-3-ready"));
        assert!(w.query_by_label("Show file").is_none());
        press(&mut w, "Download");
        assert_eq!(seen.lock().unwrap().downloads, by_command(&sample("shapes.svg"), "vemb", "shapes.vemb"));
        press(&mut w, "Convert another");
        press(&mut w, "3 formats");
        picture(&mut w, &format!("{name}-4-formats"));
        assert!(w.query_by_label("More formats in the download").is_some());
        assert!(w.query_by_label("Add a plugin").is_none() && w.query_by_label("Find plugins").is_none());
    }
}

#[test]
fn a_font_comes_as_a_folder_or_a_zip_and_leaves_as_one() {
    let (mut w, seen) = page([540.0, 600.0]);
    let folder = sample("font");
    let mut files: Vec<File> = std::fs::read_dir(&folder).unwrap().flatten().map(|f| (Path::new("My font").join(f.file_name()), std::fs::read(f.path()).unwrap())).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0.clone())); // the drawings come first; font.json counts all the same
    choose(&mut w, &seen, files.clone());
    until(&mut w, "Take it to");
    press(&mut w, "Bold Bobbin");
    press(&mut w, "Convert");
    until(&mut w, "Ready for Bold Bobbin");
    press(&mut w, "Download");
    let (name, font) = seen.lock().unwrap().downloads.pop().unwrap();
    assert!(name.ends_with(".bbf"), "{name}");
    assert_eq!(font, by_command(&folder.join("font.json"), "vemb", "a.bbf")[0].1);

    press(&mut w, "Convert another");
    choose(&mut w, &seen, vec![("a.bbf".into(), font.clone())]);
    until(&mut w, "Take it to");
    press(&mut w, "Ink/Stitch");
    press(&mut w, "Convert");
    until(&mut w, "Ready for Ink/Stitch");
    press(&mut w, "Download");
    let (name, packed) = seen.lock().unwrap().downloads.pop().unwrap();
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.bbf"), font).unwrap();
    let expected = by_command(&d.path().join("a.bbf"), "inkstitch", "font.json");
    assert!(expected.len() > 1 && name.ends_with(".zip"), "{name}");
    let names = zip::names(&packed).unwrap();
    assert_eq!(names.iter().map(|n| n.split_once('/').unwrap().1).collect::<Vec<_>>(), expected.iter().map(|f| f.0.as_str()).collect::<Vec<_>>());
    for (n, f) in names.iter().zip(&expected) {
        assert!(zip::entry(&packed, n).unwrap() == f.1, "{n}");
    }

    press(&mut w, "Convert another");
    choose(&mut w, &seen, vec![(name.into(), packed)]);
    until(&mut w, "Take it to");
}

#[test]
fn what_goes_wrong_in_a_page_is_said() {
    let (mut w, seen) = page([540.0, 600.0]);
    for (files, title) in [
        (vec![], "I can't open this one"),
        (vec![("a.svg".into(), b"not a drawing".to_vec())], "I can't open this one"),
        (vec![("a.zip".into(), b"not a zip".to_vec())], "I can't open this one"),
        (vec![("a.zip".into(), zip::pack_all(&[]))], "I can't open this one"),
        (vec![("a.xyz".into(), vec![1, 2, 3])], "New to me"),
    ] {
        choose(&mut w, &seen, files);
        until(&mut w, title);
        assert_eq!(w.query_by_label("Get the app").is_some(), title == "New to me");
        press(&mut w, "Try another file");
    }
    seen.lock().unwrap().broken = true;
    choose(&mut w, &seen, vec![file("shapes.svg")]);
    until(&mut w, "Something went wrong");
    press(&mut w, "Try another file");
    seen.lock().unwrap().broken = false;
    choose(&mut w, &seen, vec![file("shapes.svg")]);
    until(&mut w, "Take it to");
}

#[test]
fn a_report_from_a_page_can_take_the_design_along() {
    let (mut w, seen) = page([540.0, 600.0]);
    choose(&mut w, &seen, vec![file("shapes.svg")]);
    until(&mut w, "Take it to");
    press(&mut w, "Something look wrong?");
    press(&mut w, "Gaps");
    w.get_by_label("Include the design file").scroll_to_me();
    w.run_steps(20);
    press(&mut w, "Include the design file");
    press(&mut w, "See what will be sent");
    assert!(seen.lock().unwrap().sent.is_empty());
    press(&mut w, "Send");
    until(&mut w, "Report ABC-234");
    let sent = seen.lock().unwrap().sent.remove(0);
    let end = std::fs::read(sample("shapes.svg")).unwrap();
    assert!(sent.starts_with(b"restitcher-report 1 ") && sent.ends_with(&end));
}
