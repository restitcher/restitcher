//! "Something look wrong?": ask, show what will be sent word for word, and send it if the person says so.

use crate::look::*;
use crate::report::{self, Answers, Case, Report};
use crate::{row, words, Step};
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Ui};
use plugin_common::files;
use restitcher_core::plugin::Plugin;
use web_time::Instant;

pub const ASK: &str = "Something look wrong?";

enum Page {
    Questions,
    /// What will be sent, and why it didn't work if it was tried already.
    Look(Report, Option<String>),
    Sending(Report, Instant),
    /// With its number.
    Sent(String),
}

pub struct Form {
    /// Where the person came from, and goes back to.
    pub back: Step,
    case: Case,
    answers: Answers,
    page: Page,
    /// Why it can't go on yet.
    hint: Option<String>,
    picture: Option<egui::TextureHandle>,
    plugins: Vec<Plugin>,
    broken: Vec<String>,
}

pub enum Press {
    Nothing,
    Back,
    Send(Report),
}

impl Form {
    pub fn new(ctx: &egui::Context, back: Step, case: Case, plugins: Vec<Plugin>, broken: Vec<String>) -> Form {
        let picture = case.picture.clone().map(|p| ctx.load_texture("report", p, egui::TextureOptions::LINEAR));
        let answers = Answers { with_picture: picture.is_some(), ..Default::default() };
        Form { back, case, answers, page: Page::Questions, hint: None, picture, plugins, broken }
    }

    pub fn sent(&mut self, result: Result<String, String>) {
        let page = std::mem::replace(&mut self.page, Page::Questions);
        self.page = match (page, result) {
            (Page::Sending(..), Ok(number)) => Page::Sent(number),
            (Page::Sending(r, _), Err(why)) => Page::Look(r, Some(why)),
            (other, _) => other,
        };
    }

    pub fn show(&mut self, ui: &mut Ui, page: Rect) -> Press {
        match &self.page {
            Page::Questions => self.questions(ui, page),
            Page::Look(..) => self.look(ui, page),
            Page::Sending(_, since) => {
                crate::wait(ui, page, "Sending", *since);
                Press::Nothing
            }
            Page::Sent(number) => sent(ui, page, number),
        }
    }

    fn questions(&mut self, ui: &mut Ui, page: Rect) -> Press {
        if head(ui, page, ASK) {
            return Press::Back;
        }
        let high = self.hint.as_ref().map_or(0.0, |h| banner(ui, page, h, false));
        let room = Rect::from_min_max(page.min + vec2(0.0, 54.0), page.max - vec2(0.0, 72.0 + high));
        let a = &mut self.answers;
        card(ui, "questions", room, |ui, wide| {
            say_line(ui, "Tap what's wrong");
            chips(ui, wide, &mut a.problems);
            field(ui, "What happened? You can leave this out", "What did you expect? You can leave this out.", &mut a.note, 3, report::MAX_NOTE);
            if let Some(t) = &self.picture {
                let at = place(ui, wide, 64.0);
                if yes_no(ui, at, "Include this picture", "It shows the design, not the stitches.", PAPER, a.with_picture) {
                    a.with_picture = !a.with_picture;
                }
                if a.with_picture {
                    picture(ui, wide, t);
                }
            }
            if let Some(f) = self.case.design() {
                let large = files::size(f).is_some_and(|size| size > report::MAX_FILE);
                let more = "Only used to fix this problem, deleted after 90 days.";
                if large {
                    a.with_file = false;
                    say_line(ui, &format!("The design file can't come along: it is larger than {}.", report::size(report::MAX_FILE as usize)));
                } else {
                    let at = place(ui, wide, 64.0);
                    if yes_no(ui, at, "Include the design file", more, PAPER, a.with_file) {
                        a.with_file = !a.with_file;
                    }
                }
            }
            field(ui, "Email, if you want an answer", "Email, if you want an answer", &mut a.email, 1, report::MAX_EMAIL);
            let at = place(ui, wide, 30.0);
            github(ui, at.center(), LILAC);
        });
        if a.problems.contains(&true) || !a.note.trim().is_empty() {
            self.hint = self.hint.take().filter(|h| h != TELL);
        }
        if button(ui, row(page, 0.0, 58.0, page.width()), "See what will be sent", CORAL, 19.0) {
            if !self.answers.problems.contains(&true) && self.answers.note.trim().is_empty() {
                self.hint = Some(TELL.into());
                return Press::Nothing;
            }
            match Report::new(&self.case, &self.answers, &self.plugins, &self.broken) {
                Ok(r) => (self.page, self.hint) = (Page::Look(r, None), None),
                Err(why) => self.hint = Some(why),
            }
        }
        Press::Nothing
    }

    fn look(&mut self, ui: &mut Ui, page: Rect) -> Press {
        let Page::Look(r, why) = &self.page else { return Press::Nothing };
        if head(ui, page, "This will be sent") {
            self.page = Page::Questions;
            return Press::Nothing;
        }
        let high = why.as_ref().map_or(0.0, |w| banner(ui, page, w, true));
        let room = Rect::from_min_max(page.min + vec2(0.0, 54.0), page.max - vec2(0.0, 72.0 + high));
        card(ui, "look", room, |ui, wide| {
            let galley = ui.painter().layout(r.text.clone(), font(15.0, false), INK, wide - 36.0);
            let at = place(ui, wide, galley.size().y + 28.0);
            shape(ui, at, 23.0, PAPER);
            let text = egui::Label::new(egui::RichText::new(&r.text).font(font(15.0, false)).color(INK)).wrap();
            ui.new_child(egui::UiBuilder::new().max_rect(at.shrink2(vec2(18.0, 14.0)))).add(text);
            if let Some(t) = self.picture.as_ref().filter(|_| !r.picture.is_empty()) {
                picture(ui, wide, t);
            }
            say_line(ui, "Deleted after 90 days. Your internet address isn't kept.");
        });
        let label = if why.is_some() { "Try again" } else { "Send" };
        if button(ui, row(page, 0.0, 58.0, page.width()), label, CORAL, 21.0) {
            let r = r.clone();
            self.page = Page::Sending(r.clone(), Instant::now());
            return Press::Send(r);
        }
        Press::Nothing
    }
}

const TELL: &str = "Tap what's wrong, or write a few words.";

fn sent(ui: &mut Ui, page: Rect, number: &str) -> Press {
    let mut all = page;
    all.max.y -= 74.0;
    shape(ui, all, 56.0, MINT);
    let c = all.center() - vec2(0.0, 80.0);
    ui.painter().circle_filled(c, 46.0, PAPER);
    tick(ui, c, 19.0, 7.5, deeper(MINT, 1.0));
    say(ui, words(all, c.y + 82.0, 38.0), "Sent, thank you", 28.0, true, INK);
    say(ui, words(all, c.y + 118.0, 28.0), &format!("Report {number}"), 19.0, true, INK);
    say(ui, words(all, c.y + 152.0, 24.0), "Name this number if you ask about it.", 16.0, false, SOFT_INK);
    if button(ui, row(page, 0.0, 58.0, page.width()), "Done", CORAL, 19.0) { Press::Back } else { Press::Nothing }
}

/// The way back and a title.
fn head(ui: &mut Ui, page: Rect, title: &str) -> bool {
    let back = icon(ui, page.left_top() + vec2(20.0, 20.0), "Back", Icon::Back, LILAC);
    say_short(ui, Rect::from_center_size(pos2(page.center().x, page.top() + 20.0), vec2(page.width() - 110.0, 32.0)), title, 24.0, true, INK);
    back
}

/// A colored card whose inside can be longer than the window.
fn card(ui: &mut Ui, name: &str, room: Rect, inside: impl FnOnce(&mut Ui, f32)) {
    shape(ui, room, 40.0, LILAC);
    let list = room.shrink2(vec2(18.0, 14.0));
    let mut area = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(list));
    egui::ScrollArea::vertical().id_salt(name).auto_shrink(false).show(&mut area, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let pages = ui.input(|i| i.num_presses(egui::Key::PageUp) as f32 - i.num_presses(egui::Key::PageDown) as f32);
        if pages != 0.0 {
            ui.scroll_with_delta(vec2(0.0, pages * list.height() * 0.8));
        }
        inside(ui, list.width());
    });
}
fn place(ui: &mut Ui, wide: f32, high: f32) -> Rect {
    ui.allocate_exact_size(vec2(wide, high), egui::Sense::hover()).0
}
fn say_line(ui: &mut Ui, text: &str) {
    let wide = ui.available_width();
    let high = ui.painter().layout(text.into(), font(15.0, false), INK, wide).size().y;
    let at = place(ui, wide, high);
    say(ui, at, text, 15.0, false, SOFT_INK);
}

fn chips(ui: &mut Ui, wide: f32, on: &mut [bool; report::PROBLEMS.len()]) {
    let across = if wide > 420.0 { 3 } else { 2 };
    let w = (wide - 10.0 * (across - 1) as f32) / across as f32;
    let rows = on.len().div_ceil(across);
    let all = place(ui, wide, rows as f32 * 54.0 - 10.0);
    for (i, label) in report::PROBLEMS.iter().enumerate() {
        let at = all.min + vec2((i % across) as f32 * (w + 10.0), (i / across) as f32 * 54.0);
        if several(ui, Rect::from_min_size(at, vec2(w, 44.0)), label, PASTELS[[0, 2, 3, 4][i % 4]], on[i]) {
            on[i] = !on[i];
        }
    }
}

fn picture(ui: &mut Ui, wide: f32, t: &egui::TextureHandle) {
    let size = t.resolution_vec2();
    let at = place(ui, wide, (wide * size.y / size.x).min(150.0) + 20.0);
    shape(ui, at, 26.0, PAPER);
    let scale = ((at.width() - 20.0) / size.x).min((at.height() - 20.0) / size.y);
    let image = egui::Image::new((t.id(), size * scale)).alt_text("Picture of the design");
    ui.new_child(egui::UiBuilder::new().max_rect(at)).put(Rect::from_center_size(at.center(), size * scale), image);
}

/// For people who'd rather write in public, and for when the inbox can't take it. The address holds nothing about the design.
fn github(ui: &mut Ui, center: Pos2, behind: Color32) {
    if link(ui, center, "Open a GitHub issue", 15.0, behind) {
        ui.ctx().open_url(egui::OpenUrl::new_tab(report::NEW_ISSUE));
    }
}

/// Above the big button. Gives back how much room it takes.
fn banner(ui: &mut Ui, page: Rect, text: &str, other_way: bool) -> f32 {
    let galley = ui.painter().layout(text.into(), font(15.0, false), INK, page.width() - 40.0);
    let more = if other_way { 30.0 } else { 0.0 };
    let high = galley.size().y + 22.0 + more;
    let at = Rect::from_min_size(pos2(page.left(), page.bottom() - 66.0 - high), vec2(page.width(), high));
    shape(ui, at, 21.0, PINK);
    say(ui, Rect::from_min_max(at.min + vec2(20.0, 11.0), at.max - vec2(20.0, 11.0 + more)), text, 15.0, false, INK);
    if other_way {
        github(ui, pos2(at.center().x, at.bottom() - 21.0), PINK);
    }
    high + 8.0
}
