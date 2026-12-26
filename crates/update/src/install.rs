//! Puts new versions in the place of the old ones: all of them or none.
//!
//! Everything happens in a folder `.restitcher-update` right next to what is replaced, so each file only has to be renamed, which works or doesn't but never
//! half. The old files wait there until the next start. If the computer goes off in the middle, the next start puts them back.

use crate::list::{Item, Offer, Source, Trouble};
use crate::{get, unpack};
use restitcher_core::plugin::{self, Plugin, CONTRACT, PREFIX};
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const DESK: &str = ".restitcher-update";
const APP: &str = "restitcher-app";
const COMMAND: &str = "restitcher";
/// Every download of ours has this file, and it starts like this. Then the readme beside it is ours too.
const OURS: (&str, &str) = ("LICENSES-LIBRARIES.txt", "Restitcher is built with these libraries.");

/// Where the app is, and the plugins the user added.
#[derive(Debug, Clone)]
pub struct Place {
    pub app: PathBuf,
    pub plugins: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    Stopped,
    /// Nothing was changed. Why, in words.
    Because(String),
}

impl From<Trouble> for Failure {
    fn from(t: Trouble) -> Self {
        if t == Trouble::Stopped { Failure::Stopped } else { Failure::Because(t.to_string()) }
    }
}
fn because<T>(why: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Because(why.into()))
}

/// Windows spells it in a way that some programs can't work with, so there it stays as it is.
fn full(p: &Path) -> PathBuf {
    if cfg!(windows) { p.into() } else { p.canonicalize().unwrap_or_else(|_| p.into()) }
}

impl Place {
    /// Of the running app.
    pub fn here(plugins: Option<PathBuf>) -> Option<Place> {
        Some(Place { app: full(&std::env::current_exe().ok()?), plugins })
    }

    /// `Restitcher.app`, if the app is in one.
    fn bundle(&self) -> Option<&Path> {
        self.app.parent().filter(|f| f.ends_with("Contents/MacOS"))?;
        self.app.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app"))
    }
    /// Where the download was unpacked.
    fn folder(&self) -> &Path {
        self.bundle().unwrap_or(&self.app).parent().unwrap_or(Path::new("."))
    }
    fn folders(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.folder()).chain(self.plugins.as_deref())
    }

    /// Is this a program where the user's plugins are, and not a script, or something of somebody else that is only linked from there?
    pub(crate) fn may_replace(&self, p: &Plugin) -> bool {
        let beside = self.app.parent().filter(|_| self.bundle().is_none());
        let kind = p.program.extension().unwrap_or_default();
        kind == std::env::consts::EXE_EXTENSION && p.program.parent().is_some_and(|at| self.plugins.as_deref().into_iter().chain(beside).any(|f| full(f) == full(at)))
    }

    /// At the start: throws the old versions away, or puts them back if the last update was cut off. False if something is still in use.
    pub fn tidy(&self) -> bool {
        self.folders().filter(|f| !Desk::tidy(f)).count() == 0
    }

    /// Starts the app that is there now.
    pub fn start(&self) -> std::io::Result<()> {
        let mut c = match self.bundle().filter(|_| cfg!(target_os = "macos")) {
            Some(bundle) => {
                let mut c = std::process::Command::new("/usr/bin/open");
                c.arg("-n").arg(bundle);
                c
            }
            None => std::process::Command::new(&self.app),
        };
        c.spawn().map(drop)
    }
}

/// The folder where the new files wait to go in, and the old ones after that.
struct Desk {
    folder: PathBuf,
    /// Held as long as this window works here.
    lock: Option<fs::File>,
    /// What goes in, seen from `folder`. `Restitcher.app` is one of them, with all that is in it.
    names: Vec<PathBuf>,
}

impl Desk {
    fn path(&self, part: &str) -> PathBuf {
        self.folder.join(DESK).join(part)
    }

    fn open(folder: &Path) -> Result<Desk, Failure> {
        let no = |e: std::io::Error| Failure::Because(format!("I can't write in {} ({e}).", folder.display()));
        if !Desk::tidy(folder) {
            return because("Restitcher is still open in another window. Please close that one first.");
        }
        let desk = folder.join(DESK);
        fs::create_dir(&desk).map_err(no)?;
        let mut d = Desk { folder: folder.into(), lock: None, names: vec![] };
        let lock = fs::File::create(d.path("lock")).map_err(no)?;
        hold(&lock).map_err(no)?;
        d.lock = Some(lock);
        for part in ["new", "old"] {
            fs::create_dir(d.path(part)).map_err(no)?;
        }
        Ok(d)
    }

    fn put(&self, name: &Path, data: &[u8], is_program: bool) -> std::io::Result<()> {
        let file = self.path("new").join(name);
        fs::create_dir_all(file.parent().expect("it is in `new`"))?;
        let mut f = fs::File::create(&file)?;
        f.write_all(data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(if is_program { 0o755 } else { 0o644 }))?;
        }
        let _ = is_program; // Windows goes by the name
        f.sync_all()
    }

    /// Old out, new in. If anything fails, everything is as it was.
    fn swap(&self) -> std::io::Result<()> {
        let list: Vec<&str> = self.names.iter().map(|n| n.to_str().ok_or(ErrorKind::InvalidFilename)).collect::<Result<_, _>>()?;
        fs::write(self.path("names"), list.join("\n"))?;
        let all = self.names.iter().try_for_each(|name| {
            let to = self.folder.join(name);
            if fs::symlink_metadata(&to).is_ok() {
                rename(&to, &self.path("old").join(name))?;
            }
            rename(&self.path("new").join(name), &to)
        });
        all.inspect_err(|_| self.undo())
    }

    fn undo(&self) {
        undo(&self.folder, &self.names);
    }

    /// From here on the new versions count, also if the computer goes off now.
    fn keep(&self) -> std::io::Result<()> {
        fs::File::create(self.path("done"))?.sync_all()
    }

    fn tidy(folder: &Path) -> bool {
        let desk = folder.join(DESK);
        match fs::symlink_metadata(&desk) {
            Err(_) => return true,
            Ok(m) if !m.is_dir() => return false,
            Ok(_) => {}
        }
        // another window that is at work here holds it
        let lock = fs::File::open(desk.join("lock")).ok();
        if lock.as_ref().is_some_and(|l| hold(l).is_err()) {
            return false;
        }
        Desk::clear(folder, lock)
    }

    /// Everything goes, but an old version only if the new one is in or it is back in its place itself.
    fn clear(folder: &Path, lock: Option<fs::File>) -> bool {
        let desk = folder.join(DESK);
        if !desk.join("done").exists() {
            let names = fs::read_to_string(desk.join("names")).unwrap_or_default();
            let names: Vec<PathBuf> = names.lines().map(PathBuf::from).collect();
            // somebody else could have put this here, so it can't reach out of the folder
            let inside = names.iter().all(|n| n.components().all(|c| matches!(c, Component::Normal(_))));
            if !inside || !undo(folder, &names) {
                return false;
            }
        }
        for part in ["old", "new"] {
            let part = desk.join(part);
            if part.exists() && fs::remove_dir_all(&part).is_err() {
                return false;
            }
        }
        drop(lock); // Windows keeps a file until nobody has it open
        for part in ["names", "done", "lock"] {
            let _ = fs::remove_file(desk.join(part));
        }
        fs::remove_dir(&desk).is_ok()
    }
}

/// Not at the first try: a program that was started this very moment can have the file too, until it really runs.
fn hold(lock: &fs::File) -> std::io::Result<()> {
    let mut left = 10;
    loop {
        match lock.try_lock() {
            Err(fs::TryLockError::WouldBlock) if left > 0 => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            done => return done.map_err(Into::into),
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        if !self.path("done").exists() {
            Desk::clear(&self.folder, self.lock.take());
        }
    }
}

/// Puts back what was moved, last first. What had nothing in its place goes out again.
fn undo(folder: &Path, names: &[PathBuf]) -> bool {
    let (new, old) = (folder.join(DESK).join("new"), folder.join(DESK).join("old"));
    let there = |p: &Path| fs::symlink_metadata(p).is_ok();
    let mut all = true;
    for name in names.iter().rev() {
        let to = folder.join(name);
        if !there(&new.join(name)) && there(&to) {
            all &= rename(&to, &new.join(name)).is_ok();
        }
        if there(&old.join(name)) {
            all &= rename(&old.join(name), &to).is_ok();
        }
    }
    all
}

/// On Windows a virus scanner can hold a new file for a moment.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut left = if cfg!(windows) { 20 } else { 0 };
    loop {
        match fs::rename(from, to) {
            Err(e) if left > 0 && e.kind() != ErrorKind::NotFound => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(150));
            }
            done => return done,
        }
    }
}

/// Fetches everything first, then tries it, then puts it in place. `progress` hears how much of how much is here, and says whether to go on.
pub fn install(source: &Source, offer: &Offer, place: &Place, progress: &dyn Fn(u64, u64) -> bool) -> Result<(), Failure> {
    if place.app.components().any(|c| c.as_os_str() == "AppTranslocation") {
        return because("macOS lets Restitcher run only from a hidden copy, because it was never moved. Move it to your Applications folder, start it there and try again.");
    }
    // before anything is fetched: can it work at all?
    for folder in folders(offer, place) {
        Desk::open(&folder)?;
    }
    let (all, mut before) = (offer.size(), 0);
    let mut fetched = vec![];
    for item in offer.items() {
        let data = get::file(source, &item.file, &mut |n| progress(before + n, all))?;
        before += item.file.size;
        fetched.push((item, data));
    }

    let mut desks = folders(offer, place).iter().map(|f| Desk::open(f)).collect::<Result<Vec<_>, _>>()?;
    let mut contract = CONTRACT;
    // the app comes first: its own plugins show what the new one speaks
    for (item, data) in fetched {
        let folder = if item.id.is_empty() { place.folder() } else { item.program.parent().unwrap_or(Path::new(".")) };
        let desk = desks.iter_mut().find(|d| d.folder == folder).expect("there is one for every item");
        if item.id.is_empty() {
            contract = lay_out_app(desk, item, &data, place)?;
        } else {
            lay_out_plugin(desk, item, &data, contract)?;
        }
    }
    if !progress(all, all) {
        return Err(Failure::Stopped);
    }
    if offer.app.is_some() {
        keep_what_was_added(place, &desks);
    }
    for (i, desk) in desks.iter().enumerate() {
        if let Err(e) = desk.swap() {
            desks[..i].iter().rev().for_each(Desk::undo);
            return because(format!("I couldn't replace the old version ({e}), so it stays."));
        }
    }
    if desks.iter().any(|d| d.keep().is_err()) {
        desks.iter().rev().for_each(|d| {
            let _ = fs::remove_file(d.path("done"));
            d.undo();
        });
        return because("The disk is full, so the old version stays.");
    }
    drop(desks);
    if offer.app.is_none() {
        place.tidy(); // no plugin is running now
    }
    Ok(())
}

fn folders(offer: &Offer, place: &Place) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = offer.app.iter().map(|_| place.folder().into()).chain(offer.plugins.iter().filter_map(|p| Some(p.program.parent()?.into()))).collect();
    all.sort();
    all.dedup();
    all
}

/// Plugins that were put into `Restitcher.app` by hand would go away with it.
fn keep_what_was_added(place: &Place, desks: &[Desk]) {
    let (Some(bundle), Some(own)) = (place.bundle(), &place.plugins) else { return };
    let Some(desk) = desks.iter().find(|d| d.folder == place.folder()) else { return };
    let inside = Path::new("Contents/MacOS");
    for file in fs::read_dir(bundle.join(inside)).into_iter().flatten().flatten() {
        let name = file.file_name();
        let came_along = desk.path("new").join(bundle.file_name().unwrap_or_default()).join(inside).join(&name).exists();
        if name.to_string_lossy().starts_with(PREFIX) && !came_along && !own.join(&name).exists() {
            let _ = fs::create_dir_all(own).and_then(|()| fs::copy(file.path(), own.join(&name)));
        }
    }
}

fn no_room(e: std::io::Error) -> Failure {
    Failure::Because(format!("I couldn't save the new version ({e})."))
}

/// Which files of the download go in, under which name. Gives back the contract that the new version speaks.
fn lay_out_app(desk: &mut Desk, item: &Item, data: &[u8], place: &Place) -> Result<u32, Failure> {
    let end = std::env::consts::EXE_SUFFIX;
    let (app, command) = (format!("{APP}{end}"), format!("{COMMAND}{end}"));
    let is_ours = fs::read(desk.folder.join(OURS.0)).is_ok_and(|text| text.starts_with(OURS.1.as_bytes()));
    let bundle = place.bundle().and_then(Path::file_name);
    let itself = place.app.file_name().unwrap_or_default();
    let (mut programs, mut has_app) = (vec![], false);
    for file in unpack(data).map_err(Failure::Because)? {
        let first = file.path.iter().next().unwrap_or_default();
        let alone = file.path.iter().count() == 1;
        let name = file.path.to_str().unwrap_or_default();
        let is_plugin = alone && name.starts_with(PREFIX);
        let is_program = is_plugin || alone && (name == app || name == command);
        // where it goes, and what is swapped for that
        let (to, whole) = match bundle {
            Some(b) if first == OsStr::new("Restitcher.app") => (Path::new(b).join(file.path.strip_prefix(first).unwrap_or(&file.path)), PathBuf::from(b)),
            None if alone && name == app => (itself.into(), itself.into()),
            _ => (file.path.clone(), file.path.clone()),
        };
        let in_bundle = bundle.is_some_and(|b| whole == Path::new(b));
        let is_program = is_program || in_bundle && to.parent().is_some_and(|f| f.ends_with("Contents/MacOS"));
        // the app may have been put among other people's files, or moved away from the rest of its download
        let needed = in_bundle || bundle.is_none() && (is_plugin || name == app);
        let is_there = fs::symlink_metadata(desk.folder.join(&file.path)).is_ok();
        if !(needed || is_ours || is_program && is_there) {
            continue;
        }
        desk.put(&to, &file.data, file.is_program || is_program).map_err(no_room)?;
        if is_program {
            let name = file.path.file_name().and_then(OsStr::to_str).unwrap_or_default();
            has_app |= name == app;
            programs.push((desk.path("new").join(&to), name.to_string()));
        }
        if !desk.names.contains(&whole) {
            desk.names.push(whole);
        }
    }
    if !has_app {
        return because("The new version isn't complete, so the old one stays.");
    }
    let mut contract = CONTRACT;
    for (program, name) in programs {
        if name.starts_with(PREFIX) {
            contract = ask(&program)?.contract;
        } else if name == command {
            say(&program, "plugins")?;
        } else if say(&program, "--version")?.trim() != format!("Restitcher {}", item.version) {
            return because("The new version isn't the one it should be, so the old one stays.");
        }
    }
    Ok(contract)
}

fn lay_out_plugin(desk: &mut Desk, item: &Item, data: &[u8], contract: u32) -> Result<(), Failure> {
    let name = PathBuf::from(item.program.file_name().unwrap_or_default());
    desk.put(&name, data, true).map_err(no_room)?;
    let info = ask(&desk.path("new").join(&name))?;
    if (info.id.as_str(), info.version.as_str(), info.contract) != (&item.id, &item.version, contract) {
        return because(format!("The new {} isn't the one it should be, so the old one stays.", item.name));
    }
    desk.names.push(name);
    Ok(())
}

/// What an update has to know of a plugin. The rest may have changed.
#[derive(serde::Deserialize)]
struct Card {
    contract: u32,
    id: String,
    #[serde(default)]
    version: String,
}
fn ask(program: &Path) -> Result<Card, Failure> {
    serde_json::from_str(&say(program, "info")?).or_else(|_| because("The new version doesn't answer, so the old one stays."))
}

/// Does it start here at all? Its answer to one word.
fn say(program: &Path, word: &str) -> Result<String, Failure> {
    let mut tries = 0;
    loop {
        tries += 1;
        match plugin::run(program, &[word.as_ref()], None, Duration::from_secs(60)) {
            Ok(out) => return Ok(String::from_utf8_lossy(&out).into_owned()),
            // Linux doesn't start a file that is still open for writing, and another program that was started just now can have it for a moment
            Err(e) if tries < 4 && e.to_string().contains("could not start") => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => return because(format!("The new version doesn't run on this computer, so the old one stays. ({e})")),
        }
    }
}
