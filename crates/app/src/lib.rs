//! The window: drop a file, choose a format, done. All the work is done by the core and its plugins, on a thread of their own.

mod drawing;
mod form;
mod look;
mod report;
#[cfg_attr(target_arch = "wasm32", path = "no_update.rs")]
mod update;
pub mod web;

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Ui};
use embroidery_intent::{Document, Severity, Warning};
use form::{Form, ASK};
pub use look::FONT;
use look::*;
use report::Case;
use restitcher_core::plugin::{self, Plugin};
use restitcher_core::{choose, deliver, fit, Allow, Error};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
pub use update::Updates;
use web::{Door, File, Job, Page, Web};
use web_time::Instant;

/// Repositories that say they are a plugin. Nobody has to keep a list, and this project doesn't vouch for what is on it.
const MORE_PLUGINS: &str = "https://github.com/topics/restitcher-plugin";
const DOWNLOAD: &str = "https://github.com/restitcher/restitcher/releases/latest";
/// When the program itself broke.
const MISTAKE: (&str, &str) = ("Something went wrong", "Restitcher made a mistake with this file. Please report it.");

/// A question only the system's own windows can answer.
pub enum Ask {
    Design(Vec<String>),
    Plugin,
    Save { folder: PathBuf, name: String, extension: String },
    Folder(PathBuf),
}
/// Asks, and returns at once. What the user chose comes later, through the [`Reply`].
pub type Answer = Box<dyn Fn(Ask, &eframe::Frame, Reply)>;

/// Takes what the user chose. Dropped without an answer, it counts as "nothing", so the app never waits for a window that is gone.
pub struct Reply(Option<(Sender<News>, egui::Context)>);

impl Reply {
    pub fn give(mut self, file: Option<PathBuf>) {
        self.send(file);
    }

    fn send(&mut self, file: Option<PathBuf>) {
        if let Some((tell, ctx)) = self.0.take() {
            let _ = tell.send(News::Chosen(file));
            ctx.request_repaint();
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.send(None);
    }
}

/// Never waits here: this runs while the app draws, and a Mac hands it the next event during a window that is waited for. It can't take one
/// in the middle of another and would crash.
#[cfg(not(target_arch = "wasm32"))]
pub fn ask_the_system(what: Ask, frame: &eframe::Frame, reply: Reply) {
    let window = rfd::AsyncFileDialog::new().set_parent(frame);
    let open = move || {
        let answer: std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>> = match what {
            Ask::Design(extensions) => Box::pin(window.add_filter("Designs and fonts", &extensions).pick_file()),
            Ask::Plugin => Box::pin(window.pick_file()),
            Ask::Save { folder, name, extension } => {
                Box::pin(window.set_directory(folder).set_file_name(name).add_filter(extension.clone(), &[extension]).save_file())
            }
            Ask::Folder(folder) => Box::pin(window.set_directory(folder).pick_folder()),
        };
        std::thread::spawn(move || reply.give(pollster::block_on(answer).map(|file| file.path().to_path_buf())));
    };
    // a Mac opens its windows only from the main thread, so it does that when this drawing is over
    #[cfg(target_os = "macos")]
    dispatch2::DispatchQueue::main().exec_async(open);
    #[cfg(not(target_os = "macos"))]
    open();
}

/// What the file is for that the user is choosing now.
enum Wanted {
    Design,
    Plugin,
    /// Where the open design goes. `design` is its file: by the time the answer comes, another one may be open.
    Save { design: PathBuf, to: Plugin, extension: String },
    Folder { design: PathBuf, to: Plugin, target: String },
}

/// A file that was read.
struct Opened {
    file: PathBuf,
    doc: Document,
    from: Plugin,
    picture: Option<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
    light: bool,
    facts: String,
    /// The formats it can become, with what each would leave out.
    choices: Vec<(Plugin, Option<String>)>,
    chosen: usize,
}

enum Step {
    Start,
    Busy(&'static str, Instant),
    Opened(Box<Opened>),
    Saved { file: PathBuf, format: String, notes: Vec<(Severity, String)> },
    Trouble { title: String, text: String, help: Help },
    /// Not started yet: a plugin is a program, so the user says yes first.
    NewPlugin(PathBuf),
    Formats(Option<String>),
    Report(Box<Form>),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Update(update::Screen),
}

/// Where else to go when something didn't work.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Help {
    Nothing,
    Plugins,
    Download,
}

enum News {
    Plugins(Vec<Plugin>, Vec<Error>, Option<String>),
    Step(Step),
    Sent(Result<String, String>),
    /// From a web page.
    Files(Vec<File>),
    /// In one of the system's windows; `None` if it was closed.
    Chosen(Option<PathBuf>),
    Done(Option<Vec<u8>>),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Update(update::Told),
}

pub struct App {
    pub plugins: Option<Vec<Plugin>>,
    /// Plugins that didn't start, in words.
    broken: Vec<String>,
    step: Step,
    ask: Answer,
    /// Set while one of the system's windows is open.
    wanted: Option<Wanted>,
    /// Where problem reports go; empty if there is no inbox.
    pub inbox: String,
    /// What a problem report would be about.
    case: Case,
    /// Where added plugins go; `None` if there is no home folder.
    folder: Option<PathBuf>,
    news: (Sender<News>, Receiver<News>),
    ctx: egui::Context,
    /// Set if this is a web page. Then there are no other windows, no plugins to add and nothing to wait for.
    web: Option<Web>,
    /// `None`: it never looks for new versions.
    updates: Option<Updates>,
}

impl App {
    pub fn new(ctx: &egui::Context, ask: Answer, folder: Option<PathBuf>, file: Option<PathBuf>) -> App {
        let mut app = App::empty(ctx, ask, folder);
        app.look_for_plugins();
        if let Some(file) = file {
            app.step = app.opening(file);
        }
        app
    }

    /// The same in a web page, with the plugins that are built in.
    pub fn in_page<P: Page + 'static>(ctx: &egui::Context, plugins: Vec<Plugin>, page: impl FnOnce(Door) -> P) -> App {
        let mut app = App::empty(ctx, Box::new(|_, _, _| {}), None);
        let page = Box::new(page(Door { tell: app.news.0.clone(), ctx: ctx.clone() }));
        app.plugins = Some(plugins);
        app.web = Some(Web { page, input: vec![], output: vec![] });
        app
    }

    fn empty(ctx: &egui::Context, ask: Answer, folder: Option<PathBuf>) -> App {
        look::set_up(ctx);
        App {
            plugins: None,
            broken: vec![],
            step: Step::Start,
            ask,
            wanted: None,
            inbox: report::INBOX.into(),
            case: Case::default(),
            folder,
            news: channel(),
            ctx: ctx.clone(),
            web: None,
            updates: None,
        }
    }

    fn work(&self, job: impl FnOnce() -> News + Send + 'static) {
        let (tell, ctx) = (self.news.0.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let news = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            let _ = tell.send(news.unwrap_or_else(|_| News::Step(trouble(MISTAKE.0, MISTAKE.1.into()))));
            ctx.request_repaint();
        });
    }

    fn look_for_plugins(&self) {
        let folder = self.folder.clone();
        self.work(move || find(folder.as_deref(), None));
    }

    /// A dropped or chosen file: a design, or a plugin.
    fn opening(&mut self, file: PathBuf) -> Step {
        self.case = Case::default();
        if plugin::is_named_like_one(&file) {
            return Step::NewPlugin(file);
        }
        self.case.file = Some(file.clone());
        let (plugins, folder) = (self.plugins.clone(), self.folder.clone());
        self.work(move || News::Step(read(&plugins.unwrap_or_else(|| plugin::find_with(folder.as_deref()).0), file)));
        busy("Opening")
    }

    fn opening_in_page(&mut self, files: Vec<File>) -> Step {
        let Some(web) = &mut self.web else { return Step::Start };
        self.case = Case::default();
        if files.is_empty() {
            return trouble("I can't open this one", "Your browser couldn't read it.".into());
        }
        web.page.work(web::pack(&Job::Open, &files));
        plugin_common::files::keep_in_memory(); // a problem report may take the design along
        for (name, data) in &files {
            let _ = plugin_common::files::write(name, data);
        }
        self.case.file = Some(files[0].0.clone());
        web.input = files;
        busy("Opening")
    }

    fn convert_in_page(&mut self) {
        let (Some(web), Step::Opened(o)) = (&self.web, &self.step) else { return };
        let to = o.choices[o.chosen].0.clone();
        let mut output = PathBuf::from(target_name(o, &to));
        if let Some(font) = o.doc.font.as_ref().filter(|_| to.info.extensions.iter().any(|e| output.as_os_str() == e.as_str())) {
            output = Path::new(&file_name(&font.name)).join(output);
        }
        web.page.work(web::pack(&Job::Convert { from: o.from.info.id.clone(), to: to.info.id.clone(), output: output.clone() }, &web.input));
        (self.case.output, self.case.to) = (Some(output), Some(to));
        self.step = busy("Restitching");
    }

    fn convert(&mut self, frame: &eframe::Frame) {
        if self.web.is_some() {
            return self.convert_in_page();
        }
        let Step::Opened(o) = &self.step else { return };
        let to = o.choices[o.chosen].0.clone();
        let home = o.file.parent().unwrap_or(Path::new(".")).to_path_buf();
        let target = target_name(o, &to);
        let design = o.file.clone();
        if to.info.extensions.contains(&target) {
            // a font is a folder of files with fixed names
            return self.ask_for(Ask::Folder(home), Wanted::Folder { design, to, target }, frame);
        }
        let extension = target.rsplit('.').next().unwrap_or_default().to_string();
        self.ask_for(Ask::Save { folder: home, name: target, extension: extension.clone() }, Wanted::Save { design, to, extension }, frame);
    }

    fn ask_for(&mut self, what: Ask, wanted: Wanted, frame: &eframe::Frame) {
        // one window at a time
        if self.wanted.is_none() {
            self.wanted = Some(wanted);
            (self.ask)(what, frame, Reply(Some((self.news.0.clone(), self.ctx.clone()))));
        }
    }

    fn chosen(&mut self, file: Option<PathBuf>) {
        let wanted = self.wanted.take();
        let (Some(wanted), Some(mut file)) = (wanted, file) else { return };
        match wanted {
            Wanted::Design | Wanted::Plugin if self.is_busy() => {}
            Wanted::Design => self.step = self.opening(file),
            Wanted::Plugin if plugin::is_named_like_one(&file) => self.step = Step::NewPlugin(file),
            Wanted::Plugin => self.step = trouble("That isn't a plugin", format!("A plugin is a program called {}NAME.", plugin::PREFIX)),
            Wanted::Folder { design, to, target } => {
                let Step::Opened(o) = &self.step else { return };
                let font = file_name(&o.doc.font.as_ref().map(|f| f.name.clone()).unwrap_or_default());
                self.convert_to(&design, to, file.join(font).join(target));
            }
            Wanted::Save { design, to, extension } => {
                if !file.to_string_lossy().to_lowercase().ends_with(&format!(".{extension}")) {
                    file.as_mut_os_string().push(format!(".{extension}"));
                    if file.exists() {
                        (self.case.output, self.case.to) = (Some(file.clone()), Some(to));
                        self.step = trouble("That file exists already", format!("Choose another name than {}.", name_of(&file)));
                        return;
                    }
                }
                self.convert_to(&design, to, file);
            }
        }
    }

    fn convert_to(&mut self, design: &Path, to: Plugin, output: PathBuf) {
        let Step::Opened(o) = &self.step else { return };
        if o.file != design {
            return;
        }
        (self.case.output, self.case.to) = (Some(output.clone()), Some(to.clone()));
        if same(&output, &o.file) {
            self.step = trouble("That is the file you opened", "Give the new one another name, so you keep both.".into());
            return;
        }
        let (doc, from) = (o.doc.clone(), o.from.clone());
        self.step = busy("Restitching");
        self.work(move || {
            // The system's window asked before replacing a file. A font's folder it didn't ask about, so nothing is replaced there.
            let allow = Allow { loss: true, replace: doc.font.is_none() };
            News::Step(match deliver(doc, &from, &to, &output, allow) {
                Ok(report) => Step::Saved { file: output, format: to.info.name, notes: notes(&report.warnings) },
                Err(e) => trouble("That didn't work", e.to_string()),
            })
        });
    }

    fn add_plugin(&mut self, file: PathBuf) {
        let Some(folder) = self.folder.clone() else {
            self.step = trouble("There is no place for plugins", "Your home folder was not found.".into());
            return;
        };
        self.step = busy("Adding");
        self.work(move || match plugin::add(&file, &folder) {
            Ok(p) => find(Some(&folder), Some(format!("{} is ready to use.", p.info.name))),
            Err(e) => News::Step(trouble("This plugin didn't start", format!("{e}\n\nIs it the download for your system?"))),
        });
    }

    /// Then a new design would throw away what was written, or come in between.
    fn is_busy(&self) -> bool {
        matches!(self.step, Step::Busy(..) | Step::Report(_) | Step::Update(_))
    }

    fn listen(&mut self) {
        while let Ok(news) = self.news.1.try_recv() {
            let news = match news {
                News::Done(answer) => {
                    let (step, output) = web::understand(self.plugins.as_deref().unwrap_or_default(), answer);
                    if let Some(web) = &mut self.web {
                        web.output = output;
                    }
                    News::Step(step)
                }
                News::Files(_) if self.is_busy() => continue,
                News::Files(files) => News::Step(self.opening_in_page(files)),
                other => other,
            };
            match news {
                News::Files(_) | News::Done(_) => {}
                News::Chosen(file) => self.chosen(file),
                News::Update(told) => self.hear(told),
                News::Step(step) => {
                    if let Step::Opened(o) = &step {
                        self.case = Case { file: Some(o.file.clone()), from: Some(o.from.clone()), is_font: o.doc.font.is_some(), ..Default::default() };
                        self.case.picture = o.picture.as_ref().map(|p| report::on(p, under(o.light)));
                    }
                    self.step = step;
                }
                News::Sent(result) => {
                    if let Step::Report(form) = &mut self.step {
                        form.sent(result);
                    }
                }
                News::Plugins(list, broken, added) => {
                    self.plugins = Some(list);
                    self.broken = broken.iter().map(ToString::to_string).collect();
                    self.see_what_is_new();
                    if added.is_some() {
                        self.step = Step::Formats(added);
                    }
                }
            }
        }
    }
}

impl App {
    /// The form for a problem report, with what stands on the screen now.
    fn report(&mut self) {
        let back = std::mem::replace(&mut self.step, Step::Start);
        let mut case = self.case.clone();
        match &back {
            Step::Opened(o) => {
                let (to, left_out) = &o.choices[o.chosen];
                case.to = Some(to.clone());
                case.said = left_out.iter().cloned().collect();
            }
            Step::Saved { notes, .. } => case.said = notes.iter().map(|(s, text)| format!("{}{text}", in_front(*s))).collect(),
            Step::Trouble { title, text, .. } => case.said = vec![format!("{title}. {text}")],
            _ => {}
        }
        let plugins = self.plugins.clone().unwrap_or_default();
        self.step = Step::Report(Box::new(Form::new(&self.ctx, back, case, plugins, self.broken.clone())));
    }

    /// The one place that sends anything, and only after a press on Send.
    fn send(&self, report: report::Report) {
        match &self.web {
            Some(web) => web.page.send(&self.inbox, report.body()),
            #[cfg(not(target_arch = "wasm32"))]
            None => self.send_from_here(report),
            #[cfg(target_arch = "wasm32")]
            None => {}
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn send_from_here(&self, report: report::Report) {
        let (tell, ctx, inbox) = (self.news.0.clone(), self.ctx.clone(), self.inbox.clone());
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| report::send(&inbox, &report));
            let _ = tell.send(News::Sent(result.unwrap_or_else(|_| Err("Something went wrong here, and I don't know if your report arrived.".into()))));
            ctx.request_repaint();
        });
    }
}

fn find(folder: Option<&Path>, added: Option<String>) -> News {
    let (list, broken) = plugin::find_with(folder);
    News::Plugins(list, broken, added)
}

fn busy(what: &'static str) -> Step {
    Step::Busy(what, Instant::now())
}

fn trouble(title: &str, text: String) -> Step {
    trouble_with(title, text, Help::Nothing)
}
fn trouble_with(title: &str, text: String, help: Help) -> Step {
    Step::Trouble { title: title.into(), text, help }
}

fn read(plugins: &[Plugin], file: PathBuf) -> Step {
    // A font can be a folder; people drop that, not the file in it.
    let file = Some(file.join("font.json")).filter(|f| f.is_file()).unwrap_or(file);
    let name = name_of(&file).to_lowercase();
    if !plugins.iter().any(|p| p.info.extensions.iter().any(|e| name.ends_with(&e.to_lowercase()))) {
        let kind = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or("This kind of file".into());
        let text = format!("{kind} can't be opened yet. Maybe there is a plugin for it.");
        return trouble_with("New to me", text, Help::Plugins);
    }
    let result = choose(plugins, &file, None, true).and_then(|p| Ok((p, p.read(&file)?)));
    let (from, doc) = match result {
        Ok((p, doc)) => (p.clone(), doc),
        Err(e) => return trouble("I can't open this one", e.to_string()),
    };
    if doc.walk().is_empty() {
        return trouble("Nothing to sew", format!("There are no shapes in {}.", name_of(&file)));
    }
    let writers: Vec<&Plugin> = plugins.iter().filter(|p| p.info.writes.contains_key(&doc.kind) && p.info.id != from.info.id).collect();
    if writers.is_empty() {
        let what = if doc.font.is_some() { "font" } else { "design" };
        let text = format!("This is a {what} for {}. None of your other formats can save a {what}; maybe there is a plugin that can.", from.info.name);
        return trouble_with("Nowhere to go", text, Help::Plugins);
    }
    let choices = writers.into_iter().map(|p| (p.clone(), left_out(&doc, p))).collect();
    let show = drawing::sample(&doc);
    let picture = drawing::draw(show.as_ref().unwrap_or(&doc), [920, 520]);
    let (light, facts) = (drawing::has_light_thread(&doc), drawing::facts(&doc));
    Step::Opened(Box::new(Opened { file, doc, from, picture, texture: None, light, facts, choices, chosen: 0 }))
}

/// What this format has no place for, in words.
fn left_out(doc: &Document, to: &Plugin) -> Option<String> {
    let warnings = fit(&mut doc.clone(), to, true).ok()?;
    let n = warnings.iter().filter(|w| w.severity == Severity::Lost).count();
    match n {
        0 => None,
        1 => Some(format!("1 shape will be left out: {} has nothing like it.", to.info.name)),
        _ => Some(format!("{n} shapes will be left out: {} has nothing like them.", to.info.name)),
    }
}

/// Same messages together, the worst first.
fn notes(warnings: &[Warning]) -> Vec<(Severity, String)> {
    let mut count: BTreeMap<(std::cmp::Reverse<Severity>, &str), u32> = BTreeMap::new();
    for w in warnings {
        *count.entry((std::cmp::Reverse(w.severity), &w.message)).or_default() += w.count.unwrap_or(1);
    }
    let text = |m: &str, n: u32| if n > 1 { format!("{m} ({n}×)") } else { m.to_string() };
    count.into_iter().map(|((s, m), n)| (s.0, text(m, n))).collect()
}

fn name_of(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}
/// Letters that every system allows in a name.
fn file_name(s: &str) -> String {
    let ok: String = s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    let ok = ok.trim();
    if ok.is_empty() { "Font".into() } else { ok.into() }
}

/// The opened file's name with the new ending. Formats that always use one name for their file (`font.json`) keep that.
fn target_name(o: &Opened, to: &Plugin) -> String {
    let fixed = to.info.extensions.iter().find(|e| !e.starts_with('.'));
    let ends = || to.info.extensions.iter().filter(|e| e.starts_with('.'));
    let end = ends().find(|e| to.info.font_extensions.contains(e) == o.doc.font.is_some()).or(ends().next());
    let (Some(end), None) = (end, fixed.filter(|_| o.doc.font.is_some())) else {
        return fixed.cloned().unwrap_or_default();
    };
    let name = name_of(&o.file);
    let old = o.from.info.extensions.iter().filter(|e| name.to_lowercase().ends_with(&e.to_lowercase())).map(|e| e.len()).max().unwrap_or(0);
    let stem = Some(&name[..name.len() - old]).filter(|s| !s.is_empty()).unwrap_or("design");
    let new = format!("{stem}{end}");
    if new.eq_ignore_ascii_case(&name) { format!("{stem} restitched{end}") } else { new }
}

fn show_in_folder(file: &Path) {
    use std::process::Command;
    let result = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(file).spawn()
    } else if cfg!(windows) {
        let mut select = std::ffi::OsString::from("/select,");
        select.push(file);
        Command::new("explorer").arg(select).spawn()
    } else {
        Command::new("xdg-open").arg(file.parent().unwrap_or(Path::new("."))).spawn()
    };
    if let Ok(mut child) = result {
        std::thread::spawn(move || child.wait());
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        CREAM.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.listen();
        let busy = self.is_busy();
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        // a web page takes them itself, whole folders too
        if let Some(file) = dropped.filter(|_| !busy && self.web.is_none() && self.wanted.is_none()) {
            self.step = self.opening(file);
        }
        let hovering = !busy && ui.input(|i| !i.raw.hovered_files.is_empty());
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, CREAM);
        let page = Rect::from_min_max(all.min + vec2(22.0, if cfg!(target_os = "macos") { 34.0 } else { 22.0 }), all.max - vec2(22.0, 22.0));
        let page = Rect::from_center_size(page.center(), vec2(page.width().min(680.0), page.height()));
        if hovering {
            return hover(ui, page);
        }
        let can_report = !self.inbox.is_empty();
        let in_page = self.web.is_some();
        let mut press = Press::Nothing;
        let next = match &mut self.step {
            Step::Start => self.start(ui, page, frame),
            Step::Busy(what, since) => {
                wait(ui, page, what, *since);
                None
            }
            Step::Opened(o) => {
                press = opened(ui, page, o, can_report);
                None
            }
            Step::Saved { file, format, notes } => {
                press = saved(ui, page, file, format, notes, in_page, can_report);
                None
            }
            Step::Trouble { title, text, help } => {
                press = sorry(ui, page, title, text, *help, in_page, can_report);
                None
            }
            Step::Report(form) => {
                match form.show(ui, page) {
                    form::Press::Nothing => {}
                    form::Press::Back => self.step = std::mem::replace(&mut form.back, Step::Start),
                    form::Press::Send(report) => self.send(report),
                }
                None
            }
            Step::NewPlugin(file) => match new_plugin(ui, page, file) {
                Some(true) => {
                    let file = file.clone();
                    self.add_plugin(file);
                    None
                }
                Some(false) => Some(Step::Start),
                None => None,
            },
            Step::Formats(_) => self.formats(ui, page, frame),
            Step::Update(_) => self.show_update(ui, page),
        };
        if let Some(step) = next {
            self.step = step;
        }
        match press {
            Press::Nothing => {}
            Press::Back => self.step = Step::Start,
            Press::Convert => self.convert(frame),
            Press::Take => match (&self.web, &self.step) {
                (Some(web), Step::Saved { file, .. }) => web.page.download(&name_of(file), &web.output),
                (None, Step::Saved { file, .. }) => show_in_folder(file),
                _ => {}
            },
            Press::Report => self.report(),
        }
    }
}

pub(crate) fn row(page: Rect, bottom: f32, height: f32, wide: f32) -> Rect {
    Rect::from_center_size(pos2(page.center().x, page.bottom() - bottom - height / 2.0), vec2(wide.min(page.width()), height))
}
pub(crate) fn words(page: Rect, y: f32, height: f32) -> Rect {
    Rect::from_center_size(pos2(page.center().x, y), vec2(page.width() - 48.0, height))
}
fn time(ui: &Ui) -> f32 {
    ui.input(|i| i.time) as f32
}

fn hover(ui: &mut Ui, page: Rect) {
    shape(ui, page, 56.0, MINT);
    let c = page.center();
    spool(ui, c - vec2(0.0, 40.0), 150.0, time(ui) * 4.0);
    say(ui, words(page, c.y + 86.0, 40.0), "Let go!", 32.0, true, INK);
    ui.ctx().request_repaint();
}

pub(crate) fn wait(ui: &mut Ui, page: Rect, what: &str, since: Instant) {
    let back = mix(CREAM, PEACH, 0.45);
    shape(ui, page, 56.0, back);
    // most work is done before anyone could read this, so it comes up slowly instead of flashing
    let strength = ((since.elapsed().as_secs_f32() - 0.15) * 4.0).clamp(0.0, 1.0);
    let c = page.center() - vec2(0.0, 26.0);
    sewing_ring(ui, c, 62.0, time(ui), back, strength);
    say(ui, words(page, c.y + 112.0, 34.0), what, 24.0, true, mix(back, INK, strength));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
}

enum Press {
    Nothing,
    Back,
    Convert,
    /// Show the new file, or download it.
    Take,
    Report,
}

impl App {
    fn start(&mut self, ui: &mut Ui, page: Rect, frame: &eframe::Frame) -> Option<Step> {
        let mut drop = page;
        drop.min.y += self.strip(ui, page);
        drop.max.y -= 62.0;
        shape(ui, drop, 56.0, PEACH);
        let c = drop.center();
        if drop.width() > 380.0 { // on a phone there is no room beside the spool
            sewn_button(ui, drop.left_top() + vec2(74.0, 78.0), 25.0, LILAC, PEACH, 0.3);
            sewn_button(ui, drop.right_bottom() - vec2(70.0, 84.0), 20.0, MINT, PEACH, 0.9);
            sewn_button(ui, drop.right_top() + vec2(-96.0, 62.0), 13.0, BUTTER, PEACH, 0.6);
        }
        spool(ui, c - vec2(14.0, 96.0), 138.0, 0.6);
        say(ui, words(drop, c.y + 22.0, 40.0), "Drop a design here", 30.0, true, INK);
        say(ui, words(drop, c.y + 56.0, 26.0), "and take it to another program", 17.0, false, SOFT_INK);
        if button(ui, Rect::from_center_size(c + vec2(0.0, 116.0), vec2(184.0, 54.0)), "Choose a file", CORAL, 19.0) {
            if let Some(web) = &self.web {
                web.page.choose_files();
                return None;
            }
            let mut ends: Vec<String> = self.plugins.iter().flatten().flat_map(|p| &p.info.extensions).filter_map(|e| Some(e.rsplit('.').next()?.into())).collect();
            ends.sort();
            ends.dedup();
            self.ask_for(Ask::Design(ends), Wanted::Design, frame);
        }
        let n = self.plugins.as_ref().map_or(0, Vec::len);
        let label = if n == 0 { "Formats".to_string() } else { format!("{n} formats") };
        if button(ui, row(page, 0.0, 42.0, 150.0), &label, BUTTER, 16.0) {
            return Some(Step::Formats(None));
        }
        None
    }

    fn formats(&mut self, ui: &mut Ui, page: Rect, frame: &eframe::Frame) -> Option<Step> {
        let Step::Formats(news) = &self.step else { return None };
        let news = news.clone();
        if icon(ui, page.left_top() + vec2(20.0, 20.0), "Back", Icon::Back, LILAC) {
            return Some(Step::Start);
        }
        say(ui, words(page, page.top() + 20.0, 32.0), "Formats", 25.0, true, INK);
        let list = Rect::from_min_max(page.min + vec2(0.0, 58.0), page.max - vec2(0.0, 76.0));
        let mut gone = None;
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut area, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            if let Some(text) = news {
                let (r, _) = ui.allocate_exact_size(vec2(list.width(), 52.0), egui::Sense::hover());
                shape(ui, r, 26.0, CORAL);
                say_short(ui, r.shrink2(vec2(20.0, 0.0)), &text, 17.0, true, INK);
            }
            // the ones the user added first: a new one shouldn't have to be looked for
            let mine = |p: &Plugin| self.folder.as_deref().zip(p.program.parent()).is_some_and(|(f, at)| same(f, at));
            let (own, came_along): (Vec<&Plugin>, Vec<&Plugin>) = self.plugins.iter().flatten().partition(|p| mine(p));
            for (i, p) in own.iter().chain(&came_along).enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(list.width(), 66.0), egui::Sense::hover());
                shape(ui, r, 30.0, PASTELS[i % PASTELS.len()]);
                let what = match (p.info.reads.is_empty(), p.info.writes.is_empty()) {
                    (false, false) => "opens and saves",
                    (false, true) => "opens",
                    _ => "saves",
                };
                let mut at = |y: f32, text: &str, size: f32, strong: bool, color: Color32| {
                    let r = Rect::from_min_size(r.min + vec2(56.0, y), vec2(r.width() - 112.0, size * 1.4));
                    say_short(ui, r, text, size, strong, color);
                };
                at(9.0, &p.info.name, 19.0, true, INK);
                at(35.0, &format!("{what} {}", p.info.extensions.join("  ")), 14.0, false, SOFT_INK);
                if i < own.len() && icon(ui, pos2(r.right() - 34.0, r.center().y), &format!("Remove {}", p.info.name), Icon::Remove, PAPER) {
                    gone = Some(p.info.id.clone());
                }
            }
            for text in &self.broken {
                let galley = ui.painter().layout(format!("Skipped: {text}"), font(14.0, false), INK, list.width() - 52.0);
                let (r, _) = ui.allocate_exact_size(vec2(list.width(), galley.size().y + 28.0), egui::Sense::hover());
                shape(ui, r, 26.0, PINK);
                ui.painter().galley(r.min + vec2(26.0, 14.0), galley, INK);
            }
            self.update_row(ui, list.width());
        });
        if let (Some(id), Some(folder)) = (gone, self.folder.clone()) {
            self.work(move || match plugin::remove(&id, &folder) {
                Ok(()) => find(Some(&folder), None),
                Err(e) => News::Step(trouble("It is still there", e.to_string())),
            });
        }
        if self.web.is_some() {
            if button(ui, row(page, 0.0, 56.0, page.width()), "More formats for the app", BUTTER, 18.0) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(MORE_PLUGINS));
            }
            return None;
        }
        let half = (page.width() - 12.0) / 2.0;
        let bottom = Rect::from_min_size(pos2(page.left(), page.bottom() - 56.0), vec2(half, 56.0));
        if button(ui, bottom, "Add a plugin", CORAL, 18.0) {
            self.ask_for(Ask::Plugin, Wanted::Plugin, frame);
        }
        if button(ui, bottom.translate(vec2(half + 12.0, 0.0)), "Find plugins", BUTTER, 18.0) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(MORE_PLUGINS));
        }
        None
    }
}

/// What the picture lies on.
fn under(light: bool) -> Color32 {
    if light { deeper(SKY, 0.35) } else { PAPER }
}

fn opened(ui: &mut Ui, page: Rect, o: &mut Opened, can_report: bool) -> Press {
    if icon(ui, page.left_top() + vec2(20.0, 20.0), "Back", Icon::Back, LILAC) {
        return Press::Back;
    }
    let head = Rect::from_center_size(pos2(page.center().x, page.top() + 20.0), vec2(page.width() - 110.0, 30.0));
    let title = o.doc.font.as_ref().map(|f| f.name.clone()).unwrap_or_else(|| name_of(&o.file));
    say_short(ui, head, &title, 20.0, true, INK);

    // from the bottom up: the button, a warning if there is one, the choices, and the picture gets the rest
    let warning = o.choices[o.chosen].1.clone();
    let mut y = page.bottom() - 60.0;
    let go = button(ui, Rect::from_min_size(pos2(page.left(), y), vec2(page.width(), 60.0)), if warning.is_some() { "Convert anyway" } else { "Convert" }, CORAL, 21.0);
    if let Some(text) = &warning {
        y -= 52.0;
        let r = Rect::from_min_size(pos2(page.left(), y), vec2(page.width(), 42.0));
        shape(ui, r, 21.0, PINK);
        say_short(ui, r.shrink2(vec2(18.0, 0.0)), text, 15.0, false, INK);
    }
    let mut rows: Vec<(f32, Vec<(usize, f32)>)> = vec![];
    for (i, (p, _)) in o.choices.iter().enumerate() {
        let w = (width(ui, &p.info.name, 17.0, true) + 64.0).min(page.width());
        match rows.last_mut() {
            Some((sum, r)) if *sum + 10.0 + w <= page.width() => {
                *sum += 10.0 + w;
                r.push((i, w));
            }
            _ => rows.push((w, vec![(i, w)])),
        }
    }
    y -= 18.0 + rows.len() as f32 * 56.0 - 10.0;
    let mut chosen = o.chosen;
    for (n, (sum, r)) in rows.iter().enumerate() {
        let mut x = page.center().x - sum / 2.0;
        for (i, w) in r {
            let at = Rect::from_min_size(pos2(x, y + n as f32 * 56.0), vec2(*w, 46.0));
            if choice(ui, at, &o.choices[*i].0.info.name, PASTELS[i % PASTELS.len()], *i == o.chosen) {
                chosen = *i;
            }
            x += w + 10.0;
        }
    }
    o.chosen = chosen;
    y -= 34.0;
    say(ui, words(page, y + 14.0, 24.0), "Take it to", 16.0, false, SOFT_INK);

    let card = Rect::from_min_max(page.min + vec2(0.0, 54.0), pos2(page.right(), y - 8.0));
    shape(ui, card, 44.0, under(o.light));
    let ask = if can_report { 26.0 } else { 0.0 };
    if let Some(p) = o.picture.take() {
        o.texture = Some(ui.ctx().load_texture("design", p, egui::TextureOptions::LINEAR));
    }
    if let Some(t) = &o.texture {
        let room = Rect::from_min_max(card.min + vec2(24.0, 20.0), card.max - vec2(24.0, 44.0 + ask));
        let size = t.resolution_vec2() * (room.width() / t.resolution_vec2().x).min(room.height() / t.resolution_vec2().y);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        ui.painter().image(t.id(), Rect::from_center_size(room.center(), size), uv, Color32::WHITE);
    }
    say_short(ui, words(card, card.bottom() - 24.0 - ask, 22.0), &format!("{} · {}", o.from.info.name, o.facts), 15.0, false, if o.light { INK } else { SOFT_INK });
    if can_report && link(ui, pos2(card.center().x, card.bottom() - 24.0), ASK, 15.0, under(o.light)) {
        return Press::Report;
    }
    if go { Press::Convert } else { Press::Nothing }
}

/// What comes before a warning.
fn in_front(severity: Severity) -> &'static str {
    match severity {
        Severity::Lost => "Left out: ",
        Severity::Changed => "Changed: ",
        Severity::Info => "",
    }
}

fn saved(ui: &mut Ui, page: Rect, file: &Path, format: &str, notes: &[(Severity, String)], in_page: bool, can_report: bool) -> Press {
    let mut card = page;
    card.max.y -= 74.0;
    shape(ui, card, 56.0, MINT);
    let top = if notes.is_empty() { card.center().y - 66.0 } else { card.top() + 78.0 };
    let c = pos2(card.center().x, top);
    ui.painter().circle_filled(c, 46.0, PAPER);
    tick(ui, c, 19.0, 7.5, deeper(MINT, 1.0));
    say(ui, words(card, top + 78.0, 38.0), &format!("Ready for {format}"), 27.0, true, INK);
    say_short(ui, words(card, top + 108.0, 26.0), &name_of(file), 17.0, false, SOFT_INK);
    let ask = if can_report { 24.0 } else { 0.0 };
    if !notes.is_empty() {
        let list = Rect::from_min_max(pos2(card.left() + 22.0, top + 136.0), card.max - vec2(22.0, 22.0 + ask));
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut area, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for (severity, text) in notes {
                let what = in_front(*severity);
                let fill = match severity {
                    Severity::Lost => PINK,
                    Severity::Changed => BUTTER,
                    Severity::Info => PAPER,
                };
                let galley = ui.painter().layout(format!("{what}{text}"), font(15.0, false), INK, list.width() - 40.0);
                let (r, _) = ui.allocate_exact_size(vec2(list.width(), galley.size().y + 22.0), egui::Sense::hover());
                shape(ui, r, 21.0, fill);
                say(ui, r.shrink2(vec2(20.0, 11.0)), &format!("{what}{text}"), 15.0, false, INK);
            }
        });
    }
    let half = (page.width() - 12.0) / 2.0;
    let bottom = Rect::from_min_size(pos2(page.left(), page.bottom() - 58.0), vec2(half, 58.0));
    // in a page the file isn't there yet, so getting it is what comes next
    let (take, colors) = if in_page { ("Download", [CORAL, BUTTER]) } else { ("Show file", [BUTTER, CORAL]) };
    if button(ui, bottom, take, colors[0], 19.0) {
        return Press::Take;
    }
    if can_report && link(ui, pos2(card.center().x, card.bottom() - 24.0), ASK, 15.0, MINT) {
        return Press::Report;
    }
    if button(ui, bottom.translate(vec2(half + 12.0, 0.0)), "Convert another", colors[1], 19.0) { Press::Back } else { Press::Nothing }
}

fn sorry(ui: &mut Ui, page: Rect, title: &str, text: &str, help: Help, in_page: bool, can_report: bool) -> Press {
    let mut card = page;
    card.max.y -= 74.0;
    shape(ui, card, 56.0, PINK);
    let c = card.center() - vec2(0.0, 90.0);
    sewn_button(ui, c, 44.0, PAPER, PINK, 0.4);
    say(ui, words(card, c.y + 82.0, 36.0), title, 26.0, true, INK);
    let room = Rect::from_min_max(pos2(card.left() + 36.0, c.y + 108.0), card.max - vec2(36.0, if can_report { 44.0 } else { 24.0 }));
    let mut area = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Center)));
    egui::ScrollArea::vertical().auto_shrink(false).show(&mut area, |ui| {
        ui.vertical_centered(|ui| ui.add(egui::Label::new(egui::RichText::new(text).font(font(17.0, false)).color(INK)).wrap()));
    });
    let half = (page.width() - 12.0) / 2.0;
    let mut bottom = Rect::from_min_size(pos2(page.left(), page.bottom() - 58.0), vec2(page.width(), 58.0));
    if help != Help::Nothing {
        bottom.set_width(half);
        let (label, address) = match help {
            Help::Download => ("Open web page", DOWNLOAD),
            _ if in_page => ("Get the app", DOWNLOAD), // plugins can't be added to a page
            _ => ("Find plugins", MORE_PLUGINS),
        };
        if button(ui, bottom.translate(vec2(half + 12.0, 0.0)), label, BUTTER, 19.0) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(address));
        }
    }
    if can_report && link(ui, pos2(card.center().x, card.bottom() - 24.0), ASK, 15.0, PINK) {
        return Press::Report;
    }
    if button(ui, bottom, if help == Help::Download { "Back" } else { "Try another file" }, CORAL, 19.0) { Press::Back } else { Press::Nothing }
}

/// Yes, no or nothing yet.
fn new_plugin(ui: &mut Ui, page: Rect, file: &Path) -> Option<bool> {
    let mut card = page;
    card.max.y -= 74.0;
    shape(ui, card, 56.0, LILAC);
    let c = card.center() - vec2(0.0, 112.0);
    sewn_button(ui, c, 46.0, BUTTER, LILAC, 0.4);
    say(ui, words(card, c.y + 88.0, 38.0), "Add this plugin?", 28.0, true, INK);
    say_short(ui, words(card, c.y + 122.0, 26.0), &name_of(file), 16.0, false, SOFT_INK);
    let text = "It teaches Restitcher a new format. A plugin is a program and can do anything you can do on this computer, so only add one from someone you trust.";
    say(ui, words(card, c.y + 186.0, 90.0), text, 16.5, false, INK);
    let half = (page.width() - 12.0) / 2.0;
    let bottom = Rect::from_min_size(pos2(page.left(), page.bottom() - 58.0), vec2(half, 58.0));
    if button(ui, bottom, "No thanks", BUTTER, 19.0) {
        return Some(false);
    }
    button(ui, bottom.translate(vec2(half + 12.0, 0.0)), "Add it", CORAL, 19.0).then_some(true)
}

/// Our own icon, drawn like everything else. A test makes the picture from it.
pub fn icon_art(ui: &mut Ui) {
    let all = ui.max_rect();
    ui.painter().rect_filled(all, 0.0, PEACH);
    let s = all.width();
    sewn_button(ui, all.min + vec2(0.75, 0.27) * s, 0.08 * s, LILAC, PEACH, 0.3);
    spool(ui, all.center() - vec2(0.12, -0.01) * s, 0.54 * s, 0.6);
}
