//! New versions, as the window shows them. `restitcher-update` does the work.

use crate::look::*;
use crate::{find, trouble_with, words, App, Help, News, Step, DOWNLOAD};
use eframe::egui::{self, pos2, vec2, Color32, Rect, Ui};
use restitcher_update::{install, Failure, List, Memory, Offer, Place, Signed, Source, Trouble, SYSTEM};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use web_time::Instant;

pub struct Updates {
    source: Source,
    place: Place,
    /// Where `memory` is kept; `None` if there is no home folder.
    file: Option<PathBuf>,
    memory: Memory,
    list: Option<List>,
    /// There is something, but only a person can get it: this version is too old.
    by_hand: bool,
    offer: Option<Offer>,
    /// It is in place and only needs a new start.
    ready: Option<String>,
    looking: bool,
    /// The answer to "Look now", and whether it was seen: it can be below the end of a long list.
    said: Option<(String, bool)>,
}

/// How far it is. The other side is on a thread of its own.
#[derive(Default)]
pub struct Way {
    done: AtomicU64,
    stop: AtomicBool,
}

pub enum Screen {
    Getting { title: String, size: u64, way: Arc<Way>, since: Instant },
    Ready { title: String, news: String },
}

pub enum Told {
    Looked(Result<Signed, Trouble>, bool),
    Installed(Result<(), Failure>, Offer),
}

impl Updates {
    /// For the real app. Call it before anything looks for plugins: an update that was cut off is put right here.
    pub fn ours(plugins: Option<PathBuf>) -> Option<Updates> {
        SYSTEM?;
        let file = plugins.as_ref().and_then(|f| Some(f.parent()?.join("updates.json")));
        let updates = Updates::new(Source::ours(), Place::here(plugins)?, file);
        if !updates.place.tidy() {
            // after a new start the old window may need a moment to close
            let place = updates.place.clone();
            std::thread::spawn(move || (0..10).any(|_| {
                std::thread::sleep(std::time::Duration::from_secs(1));
                place.tidy()
            }));
        }
        Some(updates)
    }

    pub fn new(source: Source, place: Place, file: Option<PathBuf>) -> Updates {
        let memory = file.as_deref().map(Memory::load).unwrap_or_default();
        let mut u = Updates { source, place, file, memory, list: None, by_hand: false, offer: None, ready: None, looking: false, said: None };
        if let Some(last) = u.memory.last().filter(|_| u.memory.look) {
            let _ = u.take(&last);
        }
        u
    }

    fn take(&mut self, signed: &Signed) -> Result<(), Trouble> {
        let list = signed.open(&self.source);
        if matches!(list, Ok(_) | Err(Trouble::TooNew)) {
            // a list that isn't ours changes nothing
            (self.by_hand, self.list) = (list.is_err(), list.as_ref().ok().cloned());
        }
        list.map(drop)
    }
    fn save(&self) {
        if let Some(file) = &self.file {
            let _ = self.memory.save(file); // then it looks again at the next start
        }
    }
}

impl App {
    /// From now on it looks for new versions, today if it hasn't yet.
    pub fn with_updates(mut self, updates: Option<Updates>) -> App {
        self.updates = updates;
        if self.updates.as_ref().is_some_and(|u| u.memory.is_time()) {
            self.look_for_updates(false);
        }
        self
    }

    fn look_for_updates(&mut self, asked: bool) {
        let Some(u) = self.updates.as_mut().filter(|u| !u.looking) else { return };
        (u.looking, u.said) = (true, None);
        let source = u.source.clone();
        self.work(move || News::Update(Told::Looked(Signed::fetch(&source), asked)));
    }

    /// What is new for the plugins that are here now.
    pub(crate) fn see_what_is_new(&mut self) {
        if let (Some(u), Some(plugins)) = (&mut self.updates, &self.plugins) {
            u.offer = u.list.as_ref().filter(|_| u.ready.is_none()).and_then(|l| l.offer(env!("CARGO_PKG_VERSION"), plugins, &u.place));
        }
    }

    pub(crate) fn hear(&mut self, told: Told) {
        match told {
            Told::Looked(result, asked) => {
                let Some(u) = &mut self.updates else { return };
                u.looking = false;
                let answered = result != Err(Trouble::Offline);
                let result = result.and_then(|signed| u.take(&signed).map(|()| signed.clone()).or_else(|e| if e == Trouble::TooNew { Ok(signed) } else { Err(e) }));
                if answered {
                    u.memory.looked(result.as_ref().ok());
                    u.save();
                }
                self.see_what_is_new();
                let Some(u) = self.updates.as_mut().filter(|_| asked) else { return };
                if let Err(e) = result {
                    u.said = Some((e.to_string(), false));
                } else if u.offer.is_none() && !u.by_hand {
                    u.said = Some((format!("You have the newest: {}.", env!("CARGO_PKG_VERSION")), false));
                } else if matches!(self.step, Step::Formats(_)) {
                    self.step = Step::Start;
                }
            }
            Told::Installed(result, offer) => {
                let waiting = matches!(self.step, Step::Update(_));
                match result {
                    Err(Failure::Because(why)) if waiting => self.step = trouble_with("The update didn't work", why, Help::Download),
                    Err(_) => {}
                    Ok(()) if offer.app.is_some() => {
                        if let Some(u) = &mut self.updates {
                            (u.ready, u.offer) = (Some(offer.title()), None);
                        }
                        if waiting {
                            self.step = Step::Update(Screen::Ready { title: offer.title(), news: offer.news() });
                        }
                    }
                    Ok(()) => {
                        let (folder, said) = (self.folder.clone(), waiting.then(|| format!("{}: ready to use.", offer.title())));
                        self.work(move || find(folder.as_deref(), said));
                    }
                }
            }
        }
    }

    /// The one tap that starts it.
    fn update(&mut self) {
        let Some(u) = &self.updates else { return };
        let Some(offer) = u.offer.clone() else { return };
        let (source, place, ctx, way) = (u.source.clone(), u.place.clone(), self.ctx.clone(), Arc::<Way>::default());
        self.step = Step::Update(Screen::Getting { title: offer.title(), size: offer.size(), way: way.clone(), since: Instant::now() });
        self.work(move || {
            let progress = |done, _| {
                way.done.store(done, Relaxed);
                ctx.request_repaint();
                !way.stop.load(Relaxed)
            };
            News::Update(Told::Installed(install(&source, &offer, &place, &progress), offer))
        });
    }

    /// Starts the new version and closes this window.
    fn start_again(&mut self) {
        let Some(u) = &self.updates else { return };
        match u.place.start() {
            Ok(()) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.step = trouble_with("Please start it yourself", format!("The new version is in place, but I couldn't start it ({e}). Close this window and open Restitcher again."), Help::Nothing),
        }
    }

    /// On the first screen, if there is something new. Gives back how much room it took.
    pub(crate) fn strip(&mut self, ui: &mut Ui, page: Rect) -> f32 {
        let Some(u) = &self.updates else { return 0.0 };
        let (title, more, label) = match (&u.ready, &u.offer) {
            (Some(title), _) => (format!("{title} is ready"), "It starts with the next window.".into(), "Restart"),
            (None, Some(o)) => (format!("{} is here", o.title()), o.news(), "Update"),
            (None, None) if u.by_hand => ("A new Restitcher is here".into(), "This one can't fetch it by itself.".into(), "Get it"),
            _ => return 0.0,
        };
        let r = Rect::from_min_size(page.min, vec2(page.width(), 66.0));
        shape(ui, r, 30.0, MINT);
        let press = Rect::from_min_size(pos2(r.right() - 122.0, r.top() + 11.0), vec2(110.0, 44.0));
        let room = Rect::from_min_max(r.min + vec2(26.0, 0.0), pos2(press.left() - 12.0, r.bottom()));
        let line = |y: f32, h: f32| Rect::from_min_size(pos2(room.left(), r.top() + y), vec2(room.width(), h));
        if more.is_empty() {
            say_left(ui, line(20.0, 26.0), &title, 18.0, true, INK);
        } else {
            say_left(ui, line(9.0, 26.0), &title, 18.0, true, INK);
            say_left(ui, line(35.0, 20.0), &more, 14.0, false, SOFT_INK);
        }
        if button(ui, press, label, CORAL, 17.0) {
            match label {
                "Restart" => self.start_again(),
                "Update" => self.update(),
                _ => ui.ctx().open_url(egui::OpenUrl::new_tab(DOWNLOAD)),
            }
        }
        r.height() + 12.0
    }

    pub(crate) fn show_update(&mut self, ui: &mut Ui, page: Rect) -> Option<Step> {
        let Step::Update(screen) = &self.step else { return None };
        match screen {
            Screen::Getting { title, size, way, since } => {
                let back = mix(CREAM, PEACH, 0.45);
                shape(ui, page, 56.0, back);
                let done = way.done.load(Relaxed);
                let c = page.center() - vec2(0.0, 60.0);
                sewing_ring(ui, c, 62.0, since.elapsed().as_secs_f32(), back, 1.0);
                let all_here = done >= *size;
                say(ui, words(page, c.y + 112.0, 34.0), &if all_here { "Putting it in place".into() } else { format!("Getting {title}") }, 24.0, true, INK);
                let bar = Rect::from_center_size(pos2(c.x, c.y + 152.0), vec2(260.0, 16.0));
                shape(ui, bar, 8.0, PAPER);
                let part = (done as f32 / (*size).max(1) as f32).clamp(0.0, 1.0);
                shape(ui, Rect::from_min_size(bar.min, vec2(bar.height() + (bar.width() - bar.height()) * part, bar.height())), 8.0, CORAL);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
                if !all_here {
                    let mb = |n: u64| format!("{:.1}", n as f64 / 1_048_576.0);
                    say(ui, words(page, c.y + 178.0, 24.0), &format!("{} of {} MB", mb(done), mb(*size)), 15.0, false, SOFT_INK);
                    if link(ui, pos2(c.x, c.y + 212.0), "Stop", 16.0, back) {
                        way.stop.store(true, Relaxed);
                        return Some(Step::Start);
                    }
                }
                None
            }
            Screen::Ready { title, news } => {
                let mut card = page;
                card.max.y -= 74.0;
                shape(ui, card, 56.0, MINT);
                let c = card.center() - vec2(0.0, 66.0);
                ui.painter().circle_filled(c, 46.0, PAPER);
                tick(ui, c, 19.0, 7.5, deeper(MINT, 1.0));
                say(ui, words(card, c.y + 78.0, 38.0), &format!("{title} is ready"), 27.0, true, INK);
                say(ui, words(card, c.y + 140.0, 80.0), news, 17.0, false, SOFT_INK);
                if button(ui, Rect::from_min_size(pos2(page.left(), page.bottom() - 58.0), vec2(page.width(), 58.0)), "Restart", CORAL, 19.0) {
                    self.start_again();
                }
                None
            }
        }
    }

    /// At the end of the list of formats: whether to look, and a way to do it now.
    pub(crate) fn update_row(&mut self, ui: &mut Ui, wide: f32) {
        let Some(u) = &mut self.updates else { return };
        let (r, _) = ui.allocate_exact_size(vec2(wide, 66.0), egui::Sense::hover());
        let press = Rect::from_min_max(pos2(r.right() - 116.0, r.top()), r.max);
        let switch = Rect::from_min_max(r.min, pos2(press.left() - 10.0, r.bottom()));
        if yes_no(ui, switch, "Look for updates", "Once a day, without a word about you", SKY, u.memory.look) {
            u.memory.look = !u.memory.look;
            u.save();
        }
        if let Some((text, seen)) = &mut u.said {
            let galley = ui.painter().layout(text.clone(), font(15.0, false), INK, wide - 52.0);
            let (r, _) = ui.allocate_exact_size(vec2(wide, galley.size().y + 24.0), egui::Sense::hover());
            shape(ui, r, 24.0, MINT);
            say(ui, r.shrink2(vec2(26.0, 12.0)), text, 15.0, false, INK);
            if !std::mem::replace(seen, true) {
                ui.scroll_to_rect(r, None);
            }
        }
        let label = if u.looking { "Looking" } else { "Look now" };
        if button(ui, press, label, BUTTER, 17.0) {
            self.look_for_updates(true);
        }
    }
}

/// `say_short`, but from the left.
fn say_left(ui: &mut Ui, rect: Rect, text: &str, size: f32, strong: bool, color: Color32) {
    let words = egui::Label::new(egui::RichText::new(text).font(font(size, strong)).color(color)).truncate();
    ui.new_child(egui::UiBuilder::new().id_salt((rect.left() as i32, rect.top() as i32)).max_rect(rect)).add(words);
}
