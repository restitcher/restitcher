//! Colors, soft shapes and the few things to press. No outlines anywhere: shapes are told apart by their color.

use eframe::egui::{
    self, epaint::CubicBezierShape, epaint::text::VariationCoords, pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, Role, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo,
};
use std::f32::consts::TAU;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub const CREAM: Color32 = rgb(0xFFF8EF);
pub const PAPER: Color32 = rgb(0xFFFDF9);
pub const PEACH: Color32 = rgb(0xFFDFCE);
pub const CORAL: Color32 = rgb(0xFFB09A);
pub const BUTTER: Color32 = rgb(0xFFE9AE);
pub const MINT: Color32 = rgb(0xCBEBDA);
pub const SKY: Color32 = rgb(0xCDE4F6);
pub const LILAC: Color32 = rgb(0xE0D6F6);
pub const PINK: Color32 = rgb(0xFBD3DC);
pub const INK: Color32 = rgb(0x4A3A55);
pub const SOFT_INK: Color32 = rgb(0x6F5F7B);
/// One for every format, in turn.
pub const PASTELS: [Color32; 5] = [MINT, LILAC, SKY, BUTTER, PINK];

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let part = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(part(a.r(), b.r()), part(a.g(), b.g()), part(a.b(), b.b()))
}
/// The same color, a little stronger.
pub fn deeper(c: Color32, t: f32) -> Color32 {
    let strong = |v: u8| (v as f32 - (255.0 - v as f32) * 0.9 - 14.0).max(0.0) as u8;
    mix(c, Color32::from_rgb(strong(c.r()), strong(c.g()), strong(c.b())), t)
}

pub static FONT: &[u8] = include_bytes!("../assets/Fredoka.ttf");

pub fn set_up(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, family, weight) in [("Fredoka", FontFamily::Proportional, 420.0), ("Fredoka bold", bold(), 600.0)] {
        let mut data = FontData::from_static(FONT);
        data.tweak.coords = VariationCoords::new([(b"wght", weight), (b"wdth", 100.0)]);
        fonts.font_data.insert(name.into(), data.into());
        fonts.families.insert(family, vec![name.into()]);
    }
    fonts.families.insert(FontFamily::Monospace, vec!["Fredoka".into()]);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        s.visuals.panel_fill = CREAM;
        s.visuals.override_text_color = Some(INK);
        s.interaction.selectable_labels = false;
        s.visuals.extreme_bg_color = Color32::TRANSPARENT;
    });
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn font(size: f32, strong: bool) -> FontId {
    FontId::new(size, if strong { bold() } else { FontFamily::Proportional })
}

/// A rounded rectangle whose sides flow into the corners, without the visible start of an arc.
pub fn smooth(rect: Rect, radius: f32) -> Vec<Pos2> {
    let half = rect.width().min(rect.height()) / 2.0;
    let r = (radius * 1.3).min(half);
    let power = 2.0 / if r < half { 2.7 } else { 2.25 };
    let (c, inner) = (rect.center(), rect.size() / 2.0 - Vec2::splat(r));
    let steps = 18;
    let mut out = vec![];
    for (sx, sy, back) in [(1.0, 1.0, false), (-1.0, 1.0, true), (-1.0, -1.0, false), (1.0, -1.0, true)] {
        for i in 0..=steps {
            let t = if back { steps - i } else { i } as f32 / steps as f32 * TAU / 4.0;
            out.push(c + vec2(sx * (inner.x + r * t.cos().max(0.0).powf(power)), sy * (inner.y + r * t.sin().max(0.0).powf(power))));
        }
    }
    out.dedup_by(|a, b| a.distance(*b) < 0.05);
    out
}
pub fn shape(ui: &Ui, rect: Rect, radius: f32, fill: Color32) {
    ui.painter().add(Shape::convex_polygon(smooth(rect, radius), fill, Stroke::NONE));
}

/// Words in the middle of a box, wrapped to its width. Also read out by a screen reader.
pub fn say(ui: &mut Ui, rect: Rect, text: &str, size: f32, strong: bool, color: Color32) {
    let high = ui.painter().layout(text.into(), font(size, strong), color, rect.width()).size().y;
    let words = egui::Label::new(egui::RichText::new(text).font(font(size, strong)).color(color)).wrap();
    middle(ui, rect, high).add(words);
}
/// The same on one line, cut off with an ellipsis if it doesn't fit.
pub fn say_short(ui: &mut Ui, rect: Rect, text: &str, size: f32, strong: bool, color: Color32) {
    let high = ui.painter().layout_no_wrap(text.into(), font(size, strong), color).size().y;
    let words = egui::Label::new(egui::RichText::new(text).font(font(size, strong)).color(color)).truncate();
    middle(ui, rect, high).add(words);
}
fn middle(ui: &mut Ui, rect: Rect, high: f32) -> Ui {
    let rect = Rect::from_center_size(rect.center(), vec2(rect.width(), high));
    ui.new_child(egui::UiBuilder::new().id_salt((rect.left() as i32, rect.top() as i32)).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Center)))
}
pub fn width(ui: &Ui, text: &str, size: f32, strong: bool) -> f32 {
    ui.painter().layout_no_wrap(text.into(), font(size, strong), INK).size().x
}

/// Makes a place pressable: with the mouse, and with Tab and Space. Returns the box to draw, which grows and shrinks a little, and how
/// lively it is (0 to 1).
fn press(ui: &mut Ui, rect: Rect, label: &str, selected: Option<(Role, bool)>) -> (Response, Rect, f32) {
    let r = ui.interact(rect, ui.scope_id().with(("press", label)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| match selected {
        Some((role, on)) => WidgetInfo::selected(role, true, on, label),
        None => WidgetInfo::labeled(Role::Button, true, label),
    });
    if r.gained_focus() && !ui.clip_rect().contains_rect(rect) {
        r.scroll_to_me(None); // Tab went to something further down
    }
    let live = ui.ctx().animate_bool_with_time(r.id, r.hovered() || r.has_focus(), 0.14);
    let down = ui.ctx().animate_bool_with_time(r.id.with("down"), r.is_pointer_button_down_on(), 0.08);
    let lively = live * if r.has_focus() { 0.62 } else { 0.4 };
    (r, rect.expand(2.0 * live - 4.0 * down), lively)
}

pub fn button(ui: &mut Ui, rect: Rect, label: &str, fill: Color32, size: f32) -> bool {
    let (r, rect, live) = press(ui, rect, label, None);
    shape(ui, rect, rect.height() / 2.0, deeper(fill, live));
    ui.painter().text(rect.center() + vec2(0.0, 0.5), Align2::CENTER_CENTER, label, font(size, true), INK);
    r.clicked()
}

/// Small and quiet: words that can be pressed.
pub fn link(ui: &mut Ui, center: Pos2, label: &str, size: f32, behind: Color32) -> bool {
    let rect = Rect::from_center_size(center, vec2(width(ui, label, size, false) + 28.0, size + 13.0));
    let (r, rect, live) = press(ui, rect, label, None);
    if live > 0.0 {
        shape(ui, rect, rect.height() / 2.0, deeper(behind, live));
    }
    ui.painter().text(rect.center() + vec2(0.0, 0.5), Align2::CENTER_CENTER, label, font(size, false), mix(SOFT_INK, INK, live * 2.0));
    r.clicked()
}

/// One of several choices. The chosen one has a stronger color and a tick.
pub fn choice(ui: &mut Ui, rect: Rect, label: &str, fill: Color32, on: bool) -> bool {
    pick(ui, rect, label, fill, on, Role::RadioButton)
}
/// The same where more than one can be chosen.
pub fn several(ui: &mut Ui, rect: Rect, label: &str, fill: Color32, on: bool) -> bool {
    pick(ui, rect, label, fill, on, Role::CheckBox)
}
fn pick(ui: &mut Ui, rect: Rect, label: &str, fill: Color32, on: bool, role: Role) -> bool {
    let (r, rect, live) = press(ui, rect, label, Some((role, on)));
    let t = ui.ctx().animate_bool_with_time(r.id.with("on"), on, 0.16);
    shape(ui, rect, rect.height() / 2.0, deeper(fill, (t * 0.9).max(live)));
    let text = ui.painter().text(rect.center() + vec2(11.0 * t, 0.5), Align2::CENTER_CENTER, label, font(17.0, true), INK);
    if t > 0.05 {
        tick(ui, pos2(text.left() - 15.0, rect.center().y), 7.0 * t, 2.6, INK);
    }
    r.clicked()
}

/// Yes or no, with a round place for a tick in front of the words. `more` is what else there is to know.
pub fn yes_no(ui: &mut Ui, rect: Rect, label: &str, more: &str, fill: Color32, on: bool) -> bool {
    let (r, rect, live) = press(ui, rect, label, Some((Role::CheckBox, on)));
    let t = ui.ctx().animate_bool_with_time(r.id.with("on"), on, 0.16);
    shape(ui, rect, 26.0, deeper(fill, live));
    let c = pos2(rect.left() + 32.0, rect.center().y);
    ui.painter().circle_filled(c, 14.0, mix(mix(fill, SOFT_INK, 0.22), deeper(MINT, 0.9), t));
    if t > 0.05 {
        tick(ui, c, 6.5 * t, 2.8, INK);
    }
    let room = Rect::from_min_max(pos2(rect.left() + 58.0, rect.top()), rect.max - vec2(18.0, 0.0));
    let title = ui.painter().layout(label.into(), font(17.0, true), INK, room.width());
    let more = ui.painter().layout(more.into(), font(14.0, false), SOFT_INK, room.width());
    let top = room.center().y - (title.size().y + more.size().y) / 2.0;
    let below = top + title.size().y;
    ui.painter().galley(pos2(room.left(), top), title, INK);
    ui.painter().galley(pos2(room.left(), below), more, INK);
    r.clicked()
}

/// A place to write. `label` is what a screen reader says. It grows with the text.
pub fn field(ui: &mut Ui, label: &str, hint: &str, text: &mut String, rows: usize, most: usize) {
    let back = ui.painter().add(Shape::Noop);
    let wide = ui.available_width();
    let edit = if rows > 1 { egui::TextEdit::multiline(text) } else { egui::TextEdit::singleline(text) };
    let hint = egui::RichText::new(hint).font(font(16.0, false)).color(SOFT_INK);
    let edit = edit.id_salt(label).hint_text(hint).font(font(16.0, false)).text_color(INK).desired_rows(rows).desired_width(wide).char_limit(most);
    let r = ui.add(edit.frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(18, 13)))).accessible_name(label);
    let live = ui.ctx().animate_bool_with_time(r.id.with("live"), r.has_focus(), 0.14);
    ui.painter().set(back, Shape::convex_polygon(smooth(r.rect, 23.0), mix(PAPER, BUTTER, live * 0.55), Stroke::NONE));
}

#[derive(Clone, Copy)]
pub enum Icon {
    Back,
    Remove,
}
pub fn icon(ui: &mut Ui, center: Pos2, label: &str, what: Icon, fill: Color32) -> bool {
    let size = if let Icon::Back = what { 40.0 } else { 28.0 };
    let (r, rect, live) = press(ui, Rect::from_center_size(center, Vec2::splat(size)), label, None);
    shape(ui, rect, size, deeper(fill, live));
    let (c, s) = (rect.center(), size * 0.16);
    match what {
        Icon::Back => line(ui, &[c + vec2(s * 0.6, -s * 1.25), c + vec2(-s * 0.7, 0.0), c + vec2(s * 0.6, s * 1.25)], 3.2, INK),
        Icon::Remove => {
            line(ui, &[c - Vec2::splat(s), c + Vec2::splat(s)], 2.6, INK);
            line(ui, &[c + vec2(-s, s), c + vec2(s, -s)], 2.6, INK);
        }
    }
    r.clicked()
}

/// A line with round ends.
pub fn line(ui: &Ui, points: &[Pos2], width: f32, color: Color32) {
    ui.painter().add(Shape::line(points.to_vec(), Stroke::new(width, color)));
    for p in points {
        ui.painter().circle_filled(*p, width / 2.0, color);
    }
}
pub fn tick(ui: &Ui, c: Pos2, s: f32, width: f32, color: Color32) {
    line(ui, &[c + vec2(-s, 0.05 * s), c + vec2(-0.25 * s, 0.75 * s), c + vec2(s, -0.7 * s)], width, color);
}

/// A spool of thread. `s` is its height; `wave` moves the loose end.
pub fn spool(ui: &Ui, c: Pos2, s: f32, wave: f32) {
    let p = |x: f32, y: f32| c + vec2(x, y) * s;
    let part = |x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color32| shape(ui, Rect::from_center_size(p(x, y), vec2(w, h) * s), r * s, fill);
    let (thread, dark) = (rgb(0xFF9C86), rgb(0xF6876F));
    let sway = (wave * 1.7).sin() * 0.05;
    let loose = CubicBezierShape::from_points_stroke(
        [p(0.28, 0.2), p(0.62, 0.52 + sway), p(0.62, -0.28 - sway), p(0.93, 0.08 + sway)],
        false,
        Color32::TRANSPARENT,
        Stroke::new(0.05 * s, dark),
    );
    let end = loose.points[3];
    ui.painter().add(loose);
    ui.painter().circle_filled(end, 0.025 * s, dark);
    part(0.0, 0.0, 0.66, 0.74, 0.14, thread);
    for i in 0..5 {
        let y = -0.22 + i as f32 * 0.11;
        line(ui, &[p(-0.25, y + 0.025), p(0.25, y - 0.025)], 0.028 * s, dark);
    }
    part(0.0, -0.4, 0.86, 0.2, 0.09, rgb(0xFFD98A));
    part(0.0, 0.4, 0.86, 0.2, 0.09, rgb(0xFFD98A));
    part(0.0, -0.435, 0.3, 0.05, 0.025, rgb(0xEDBE66));
}

/// A button, the kind you sew on. What is `behind` it shows through the holes.
pub fn sewn_button(ui: &Ui, c: Pos2, r: f32, fill: Color32, behind: Color32, turn: f32) {
    ui.painter().circle_filled(c, r, fill);
    ui.painter().circle_filled(c, r * 0.76, deeper(fill, 0.35));
    for i in 0..4 {
        ui.painter().circle_filled(c + Vec2::angled(turn + (i as f32 + 0.5) * TAU / 4.0) * r * 0.34, r * 0.13, behind);
    }
}

/// Stitches around a circle, sewn one after the other.
pub fn sewing_ring(ui: &Ui, c: Pos2, r: f32, time: f32, behind: Color32, strength: f32) {
    let n = 22;
    let head = (time * 0.75).fract() * n as f32;
    for i in 0..n {
        let age = (head - i as f32).rem_euclid(n as f32) / n as f32;
        let color = mix(behind, mix(rgb(0xF6876F), PEACH, (age * 1.25).min(1.0)), strength);
        let at = |t: f32| c + Vec2::angled((i as f32 + t) / n as f32 * TAU - TAU / 4.0) * r;
        line(ui, &[at(0.2), at(0.5), at(0.8)], r * 0.12, color);
    }
}
