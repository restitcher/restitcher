//! The window inside a web page. A page can't wait for anything: files are chosen, work is done and reports are sent while it goes on, and each of
//! them answers later through the `Door`. The work is done by a second copy of this program (`work`), so the window never stands still, and a
//! mistake in there can't take it down.

use crate::{read, report, trouble, News, Opened, Step, MISTAKE};
use eframe::egui::{self, Color32, ColorImage};
use embroidery_intent::{Document, Font, Severity};
use plugin_common::{files, zip};
use restitcher_core::plugin::Plugin;
use restitcher_core::{deliver, Allow};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

/// Name with the folders it was in, and what is in it.
pub type File = (PathBuf, Vec<u8>);

/// What the page does for the window.
pub trait Page {
    fn choose_files(&self);
    /// Gives this to `work` in the other copy.
    fn work(&self, job: Vec<u8>);
    fn download(&self, name: &str, data: &[u8]);
    fn send(&self, inbox: &str, body: Vec<u8>);
}

/// Where the page's answers come in.
#[derive(Clone)]
pub struct Door {
    pub(crate) tell: Sender<News>,
    pub(crate) ctx: egui::Context,
}

impl Door {
    fn news(&self, news: News) {
        let _ = self.tell.send(news);
        self.ctx.request_repaint();
    }
    /// Dropped or chosen. A font can be a folder or a zip file.
    pub fn files(&self, files: Vec<File>) {
        self.news(News::Files(files));
    }
    /// What `work` gave back; `None` if it broke.
    pub fn done(&self, answer: Option<Vec<u8>>) {
        self.news(News::Done(answer));
    }
    /// The inbox's answer; `None` if there was none.
    pub fn sent(&self, answer: Option<(u16, String)>) {
        self.news(News::Sent(answer.map_or(Err(report::NO_ANSWER.into()), |(status, text)| report::answer(status, &text))));
    }
}

pub(crate) struct Web {
    pub page: Box<dyn Page>,
    /// As they were dropped or chosen.
    pub input: Vec<File>,
    pub output: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Job {
    Open,
    Convert { from: String, to: String, output: PathBuf },
}

#[derive(Serialize, Deserialize)]
enum Done {
    Opened { file: PathBuf, font: Option<Box<Font>>, from: String, size: Option<[usize; 2]>, light: bool, facts: String, choices: Vec<(String, Option<String>)> },
    Saved { file: PathBuf, format: String, notes: Vec<(Severity, String)> },
    Trouble { title: String, text: String, plugin_may_help: bool },
}

/// How long the first part is, that part as JSON with the names and sizes of the files, then the files.
pub(crate) fn pack(head: &impl Serialize, files: &[File]) -> Vec<u8> {
    let list: Vec<(&Path, usize)> = files.iter().map(|(name, data)| (name.as_path(), data.len())).collect();
    let head = serde_json::to_vec(&(head, list)).expect("always JSON");
    let mut out = (head.len() as u64).to_le_bytes().to_vec();
    out.extend(head);
    files.iter().for_each(|f| out.extend(&f.1));
    out
}

fn unpack<T: DeserializeOwned>(message: &[u8]) -> Option<(T, Vec<File>)> {
    let (size, rest) = message.split_first_chunk::<8>()?;
    let (head, mut rest) = rest.split_at_checked(u64::from_le_bytes(*size).try_into().ok()?)?;
    let (head, list): (T, Vec<(PathBuf, usize)>) = serde_json::from_slice(head).ok()?;
    let mut files = vec![];
    for (name, size) in list {
        let (data, more) = rest.split_at_checked(size)?;
        files.push((name, data.to_vec()));
        rest = more;
    }
    Some((head, files))
}

fn ends_with(file: &Path, end: &str) -> bool {
    file.to_string_lossy().to_lowercase().ends_with(&end.to_lowercase())
}

/// Puts the files where the plugins look for them, and says which one to open: a font's `font.json` before its drawings.
fn put(plugins: &[Plugin], mut input: Vec<File>) -> Result<PathBuf, String> {
    if let [(name, data)] = input.as_slice() {
        if ends_with(name, ".zip") {
            let hidden = |n: &str| n.ends_with('/') || n.split('/').any(|part| part.starts_with('.') || part == "__MACOSX");
            let names = zip::names(data)?.into_iter().filter(|n| !hidden(n));
            input = names.map(|n| Ok((PathBuf::from(&n), zip::entry(data, &n)?))).collect::<Result<_, String>>()?;
        }
    }
    let known = |fixed: bool| plugins.iter().flat_map(|p| &p.info.extensions).filter(move |e| e.starts_with('.') != fixed);
    let mut names: Vec<&PathBuf> = input.iter().map(|f| &f.0).collect();
    names.sort_by_key(|n| (n.components().count(), n.as_path()));
    let best = [true, false].into_iter().find_map(|fixed| names.iter().find(|n| known(fixed).any(|e| ends_with(n, e))));
    let first = best.or(names.first()).ok_or("There is nothing in it.")?.to_path_buf();
    files::keep_in_memory();
    for (name, data) in &input {
        files::write(name, data).map_err(|e| e.to_string())?;
    }
    Ok(first)
}

/// Does a job, away from the window.
pub fn work(plugins: &[Plugin], job: &[u8]) -> Vec<u8> {
    let Some((job, input)) = unpack::<Job>(job) else { return vec![] };
    let file = match put(plugins, input) {
        Ok(file) => file,
        Err(text) => return pack(&Done::Trouble { title: "I can't open this one".into(), text, plugin_may_help: false }, &[]),
    };
    let (step, mut output) = match job {
        Job::Open => (read(plugins, file), vec![]),
        Job::Convert { from, to, output } => convert(plugins, &file, &from, &to, output),
    };
    let done = match step {
        Step::Opened(o) => {
            let size = o.picture.as_ref().map(|p| p.resolution());
            output = o.picture.iter().map(|p| (PathBuf::new(), p.pixels().iter().flat_map(|c| c.to_array()).collect())).collect();
            let font = o.doc.font.map(|f| Box::new(Font { glyphs: vec![], kerning: vec![], ..f })); // the window only needs its name
            let choices = o.choices.into_iter().map(|(p, text)| (p.info.id, text)).collect();
            Done::Opened { file: o.file, font, from: o.from.info.id, size, light: o.light, facts: o.facts, choices }
        }
        Step::Saved { file, format, notes } => Done::Saved { file, format, notes },
        Step::Trouble { title, text, plugin_may_help } => Done::Trouble { title, text, plugin_may_help },
        _ => return vec![],
    };
    pack(&done, &output)
}

/// Reads the file again instead of keeping it from the first time: then this does exactly what the `restitcher` command does.
fn convert(plugins: &[Plugin], file: &Path, from: &str, to: &str, output: PathBuf) -> (Step, Vec<File>) {
    let plugin = |id: &str| plugins.iter().find(|p| p.info.id == id);
    let (Some(from), Some(to)) = (plugin(from), plugin(to)) else { return (trouble(MISTAKE.0, MISTAKE.1.into()), vec![]) };
    let result = from.read(file).and_then(|doc| {
        files::keep_in_memory(); // only what is written from here on
        deliver(doc, from, to, &output, Allow { loss: true, replace: true })
    });
    let report = match result {
        Ok(report) => report,
        Err(e) => return (trouble("That didn't work", e.to_string()), vec![]),
    };
    let mut all = files::take();
    let mut file = PathBuf::from(output.file_name().unwrap_or_default());
    if all.len() > 1 {
        // a font is a folder of files, and a page can only hand over one
        let names = all.iter().map(|(name, data)| (name.to_string_lossy().replace('\\', "/"), data.clone())).collect::<Vec<_>>();
        file = output.parent().and_then(Path::file_name).map_or("font".into(), PathBuf::from);
        file.as_mut_os_string().push(".zip");
        all = vec![(file.clone(), zip::pack_all(&names))];
    }
    (Step::Saved { file, format: to.info.name.clone(), notes: crate::notes(&report.warnings) }, all)
}

/// What the window shows next, and the file to download if there is one.
pub(crate) fn understand(plugins: &[Plugin], answer: Option<Vec<u8>>) -> (Step, Vec<u8>) {
    let broken = || (trouble(MISTAKE.0, MISTAKE.1.into()), vec![]);
    let Some((done, files)) = answer.and_then(|a| unpack::<Done>(&a)) else { return broken() };
    let data = files.into_iter().next().map(|f| f.1).unwrap_or_default();
    let step = match done {
        Done::Saved { file, format, notes } => return (Step::Saved { file, format, notes }, data),
        Done::Trouble { title, text, plugin_may_help } => Step::Trouble { title, text, plugin_may_help },
        Done::Opened { file, font, from, size, light, facts, choices } => {
            let plugin = |id: &str| plugins.iter().find(|p| p.info.id == id).cloned();
            let choices: Vec<_> = choices.into_iter().filter_map(|(id, text)| Some((plugin(&id)?, text))).collect();
            let Some(from) = plugin(&from).filter(|_| !choices.is_empty()) else { return broken() };
            let picture = size.filter(|s| s[0] * s[1] * 4 == data.len()).map(|size| {
                let color = |c: &[u8; 4]| Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]);
                ColorImage::new(size, data.as_chunks().0.iter().map(color).collect())
            });
            let doc = Document { font: font.map(|f| *f), ..Document::design("") };
            Step::Opened(Box::new(Opened { file, doc, from, picture, texture: None, light, facts, choices, chosen: 0 }))
        }
    };
    (step, vec![])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_comes_out_as_it_went_in() {
        let files = vec![(PathBuf::from("a b/ä.svg"), vec![1, 2, 3]), (PathBuf::from("x"), vec![])];
        let message = pack(&"head", &files);
        assert_eq!(unpack::<String>(&message), Some(("head".to_string(), files)));
        for n in 0..message.len() {
            assert_eq!(unpack::<String>(&message[..n]), None);
        }
        assert_eq!(unpack::<String>(&[255; 20]), None);
    }
}
