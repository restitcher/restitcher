//! Knows the intent format and how to talk to plugins. Knows nothing about any embroidery program.

pub mod kit;
pub mod plugin;
pub mod sewing;

use embroidery_intent::{Document, Object, ObjectKind, Severity, Warning};
use plugin::Plugin;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

#[derive(Debug)]
pub enum Error {
    Plugin(String),
    /// Which plugin, and what is wrong with the document it made.
    BadDocument(String, Vec<String>),
    Unsupported(String),
    File(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Plugin(m) | Error::Unsupported(m) | Error::File(m) => f.write_str(m),
            Error::BadDocument(who, list) => write!(f, "{who} made a file that breaks the format:\n  {}", list.join("\n  ")),
        }
    }
}
impl std::error::Error for Error {}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub from: String,
    pub to: String,
    pub objects: BTreeMap<ObjectKind, usize>,
    pub warnings: Vec<Warning>,
}

impl Report {
    pub fn lost(&self) -> usize {
        self.warnings.iter().filter(|w| w.severity == Severity::Lost).count()
    }
}

/// Picks the plugin for a file by the end of its name; the longest one that fits wins. If several are left, those that can tell their
/// own files are asked. What none of them recognizes, and every new file, is for the plugin that takes all files with that name.
pub fn choose<'a>(plugins: &'a [Plugin], file: &Path, id: Option<&str>, reading: bool) -> Result<&'a Plugin, Error> {
    if let Some(id) = id {
        return plugins.iter().find(|p| p.info.id == id).ok_or_else(|| Error::Unsupported(format!("no plugin called {id}")));
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let fits = |p: &Plugin| p.info.extensions.iter().map(|e| e.to_lowercase()).filter(|e| name.ends_with(e)).map(|e| e.len()).max();
    let known: Vec<(usize, &Plugin)> = plugins.iter().filter_map(|p| Some((fits(p)?, p))).collect();
    let able: Vec<_> = known.iter().filter(|(_, p)| !if reading { &p.info.reads } else { &p.info.writes }.is_empty()).collect();
    let longest = able.iter().map(|x| x.0).max().unwrap_or(0);
    let mut left: Vec<&Plugin> = able.iter().filter(|x| x.0 == longest).map(|x| x.1).collect();
    if left.len() > 1 {
        let mut own = vec![];
        for p in left.iter().filter(|_| reading) {
            if p.recognizes(file)? {
                own.push(*p);
            }
        }
        let open: Vec<&Plugin> = left.iter().copied().filter(|p| !p.info.recognizes).collect();
        left = [own, open, left].into_iter().find(|l| !l.is_empty()).expect("the last one isn't empty");
    }
    match (left.as_slice(), known.first()) {
        ([one], _) => Ok(one),
        ([], Some((_, p))) => Err(Error::Unsupported(format!("{} is {}", p.info.name, if reading { "write-only" } else { "read-only" }))),
        ([], None) => Err(Error::Unsupported(format!("no plugin for {name}"))),
        (many, _) => {
            let ids: Vec<&str> = many.iter().map(|p| p.info.id.as_str()).collect();
            Err(Error::Unsupported(format!("several plugins know {name}: {}. Name one with --from or --to", ids.join(", "))))
        }
    }
}

/// Makes a document fit the writer, or says why it can't. Runs before anything is written.
pub fn fit(doc: &mut Document, writer: &Plugin, allow_loss: bool) -> Result<Vec<Warning>, Error> {
    let name = &writer.info.name;
    let Some(can) = writer.info.writes.get(&doc.kind) else {
        return Err(Error::Unsupported(match writer.info.writes.is_empty() {
            true => format!("{name} is read-only"),
            false => format!("{name} can't write a {:?}", doc.kind).to_lowercase(),
        }));
    };
    let mut warnings = vec![];
    let mut missing: BTreeMap<ObjectKind, Vec<String>> = BTreeMap::new();
    let mut sort = |list: &mut Vec<Object>| {
        let mut out = vec![];
        place(std::mem::take(list), can, &mut out, &mut missing, &mut warnings);
        *list = out;
    };
    doc.objects.iter_mut().for_each(&mut sort);
    doc.font.iter_mut().flat_map(|f| &mut f.glyphs).for_each(|g| sort(&mut g.objects));
    if !missing.is_empty() && !allow_loss {
        let list: Vec<String> = missing.iter().map(|(k, v)| format!("{} {k:?}", v.len()).to_lowercase()).collect();
        return Err(Error::Unsupported(format!("{name} can't write: {}. Use --allow-loss to leave them out", list.join(", "))));
    }
    for (kind, ids) in missing {
        for id in ids {
            let text = format!("{name} has no {kind:?}").to_lowercase();
            warnings.push(Warning::new("object-left-out", Severity::Lost, Some(&id), text));
        }
    }
    Ok(warnings)
}

fn place(
    list: Vec<Object>,
    can: &[ObjectKind],
    out: &mut Vec<Object>,
    missing: &mut BTreeMap<ObjectKind, Vec<String>>,
    warnings: &mut Vec<Warning>,
) {
    for mut o in list {
        if can.contains(&o.kind) {
            out.push(o);
        } else if let ObjectKind::Lettering | ObjectKind::Motif = o.kind {
            let (code, text) = match o.kind {
                ObjectKind::Lettering => ("lettering-flattened", "text became plain shapes, it can't be retyped"),
                _ => ("motif-flattened", "a motif became plain lines, its drawing can't be swapped"),
            };
            warnings.push(Warning::new(code, Severity::Changed, Some(&o.id), text));
            place(o.objects.take().unwrap_or_default(), can, out, missing, warnings);
        } else {
            missing.entry(o.kind).or_default().push(o.id);
        }
    }
}

pub fn count(doc: &Document) -> BTreeMap<ObjectKind, usize> {
    let mut n = BTreeMap::new();
    for o in doc.walk() {
        *n.entry(o.kind).or_default() += 1;
    }
    n
}

/// Writes into a new folder next to the target and moves the files at the end, so a failure leaves nothing behind.
/// A format may need several files (a font and its drawings): all of them are moved. Returns the warnings.
pub fn save(doc: &Document, writer: &Plugin, target: &Path, replace: bool) -> Result<Vec<Warning>, Error> {
    if writer.is_built_in() {
        return writer.write(doc, target); // there is no disk: it hands the files to the page
    }
    let fail = |p: &Path, e: std::io::Error| Error::File(format!("{}: {e}", p.display()));
    let name = target.file_name().ok_or_else(|| Error::File("no file name".into()))?;
    let home = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(home).map_err(|e| fail(home, e))?;
    let draft = home.join(format!(".restitcher-{}", std::process::id()));
    std::fs::create_dir(&draft).map_err(|e| fail(&draft, e))?;
    let done = writer.write(doc, &draft.join(name)).and_then(|warnings| {
        let files: Vec<_> = std::fs::read_dir(&draft).map_err(|e| fail(&draft, e))?.flatten().map(|f| f.file_name()).collect();
        if let Some(f) = files.iter().map(|f| home.join(f)).find(|f| f.exists() && !replace) {
            return Err(Error::File(format!("{} exists already. Use --force to replace it", f.display())));
        }
        for f in files {
            std::fs::rename(draft.join(&f), home.join(&f)).map_err(|e| fail(&home.join(&f), e))?;
        }
        Ok(warnings)
    });
    let _ = std::fs::remove_dir_all(&draft);
    done
}

/// What the user allows: leaving out what the writer can't hold, and replacing files.
#[derive(Debug, Default, Clone, Copy)]
pub struct Allow {
    pub loss: bool,
    pub replace: bool,
}

pub fn convert(from: &Plugin, input: &Path, to: &Plugin, output: &Path, allow: Allow) -> Result<Report, Error> {
    deliver(from.read(input)?, from, to, output, allow)
}

/// The second half of a conversion: fit, write, report.
pub fn deliver(mut doc: Document, from: &Plugin, to: &Plugin, output: &Path, allow: Allow) -> Result<Report, Error> {
    let objects = count(&doc);
    let mut warnings = std::mem::take(&mut doc.warnings);
    if objects.is_empty() {
        warnings.push(Warning::new("empty", Severity::Info, None, "there is nothing to sew in this file"));
    }
    warnings.extend(fit(&mut doc, to, allow.loss)?);
    warnings.extend(save(&doc, to, output, allow.replace)?);
    Ok(Report { from: from.info.id.clone(), to: to.info.id.clone(), objects, warnings })
}
