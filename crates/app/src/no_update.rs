//! A web page is always the newest, so there is nothing here.

use crate::{App, Step};
use eframe::egui::{Rect, Ui};

pub enum Updates {}
pub enum Screen {}
pub enum Told {}

impl App {
    pub(crate) fn see_what_is_new(&mut self) {
        if let Some(never) = &self.updates {
            match *never {}
        }
    }
    pub(crate) fn hear(&mut self, told: Told) {
        match told {}
    }
    pub(crate) fn strip(&mut self, _: &mut Ui, _: Rect) -> f32 {
        0.0
    }
    pub(crate) fn show_update(&mut self, _: &mut Ui, _: Rect) -> Option<Step> {
        None
    }
    pub(crate) fn update_row(&mut self, _: &mut Ui, _: f32) {}
}
