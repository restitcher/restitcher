#![cfg_attr(windows, windows_subsystem = "windows")] // no black window behind ours

use eframe::egui;
use restitcher_app::{ask_the_system, App};
use restitcher_core::plugin;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("our own icon is fine");
    let mut window = egui::ViewportBuilder::default()
        .with_title("Restitcher")
        .with_app_id("restitcher")
        .with_icon(icon)
        .with_inner_size([540.0, 600.0])
        .with_min_inner_size([440.0, 540.0]);
    if cfg!(target_os = "macos") {
        window = window.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    let options = eframe::NativeOptions { viewport: window, ..Default::default() };
    let file = std::env::args_os().nth(1).map(Into::into);
    eframe::run_native("Restitcher", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx, Box::new(ask_the_system), plugin::folder(), file)))))
}
