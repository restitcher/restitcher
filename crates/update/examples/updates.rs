//! The updater without a window.
//!
//!   updates check LIST FOLDER            would the app take this list and the files in FOLDER? Before a list is published
//!   updates run ADDRESS KEY PLUGINS OLD  acts as the app OLD in the place where this program lies (call it `restitcher-app`), with a list from a server
//!                                        on this computer, signed with another key than ours. The app itself can't be talked into that
//!   updates tidy PLUGINS                 what the app does first when it starts

use restitcher_core::plugin;
use restitcher_update::{install, unpack, Place, Signed, Source};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["check", list, folder] => check(list, Path::new(folder)),
        ["run", address, key, plugins, old] => run(address, key, plugins, old),
        ["tidy", plugins] => Place::here(Some(plugins.into())).filter(Place::tidy).map(|_| println!("tidy")).ok_or("something is still in use".into()),
        _ => Err("see the top of crates/update/examples/updates.rs".into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn check(list: &str, folder: &Path) -> Result<(), String> {
    let text = |name: &str| std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"));
    let signed = Signed { list: text(list)?, signature: text(&format!("{list}.sig"))? };
    let list = signed.open(&Source::ours()).map_err(|e| e.to_string())?;
    for (id, release) in std::iter::once(("", &list.app)).chain(list.plugins.iter().map(|(id, r)| (id.as_str(), r))) {
        for (system, file) in &release.files {
            let name = file.url.rsplit('/').next().unwrap_or_default();
            let data = std::fs::read(folder.join(name)).map_err(|e| format!("{name}: {e}"))?;
            if !file.is(&data) {
                return Err(format!("{name} isn't what the list says"));
            }
            let inside = if id.is_empty() { unpack(&data)?.len() } else { 1 };
            println!("ok  {:12} {:8} {system:12} {name}, {inside} files", if id.is_empty() { "app" } else { id }, release.version);
        }
    }
    Ok(())
}

fn run(address: &str, key: &str, plugins: &str, old: &str) -> Result<(), String> {
    let digits = |i: usize| key.get(2 * i..2 * i + 2).and_then(|d| u8::from_str_radix(d, 16).ok()).ok_or("the key has 64 digits");
    let mut bytes = [0; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = digits(i)?;
    }
    if !address.starts_with("http://127.0.0.1:") {
        return Err("only from this computer".into());
    }
    let source = Source { list: format!("{address}updates.json"), files: address.into(), keys: vec![bytes] };
    let place = Place::here(Some(plugins.into())).ok_or("where am I?")?;
    let list = Signed::fetch(&source).and_then(|s| s.open(&source)).map_err(|e| e.to_string())?;
    let (installed, broken) = plugin::find_with(Some(Path::new(plugins)));
    broken.iter().for_each(|e| println!("skipped: {e}"));
    let Some(offer) = list.offer(old, &installed, &place) else {
        println!("nothing new");
        return Ok(());
    };
    for i in offer.items() {
        println!("{} {}, {} bytes, for {}", i.name, i.version, i.file.size, i.program.display());
    }
    install(&source, &offer, &place, &|_, _| true).map_err(|e| format!("{e:?}"))?;
    println!("{} is in place", offer.title());
    Ok(())
}
