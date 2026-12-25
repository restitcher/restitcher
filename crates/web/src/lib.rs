//! The app as a web page, with the three plugins built in. The page itself is in `web/`; `page.js` there does what only a browser can.
#![cfg(target_arch = "wasm32")]

use eframe::web_sys::HtmlCanvasElement;
use restitcher_app::web::{self, Door, File};
use restitcher_app::App;
use restitcher_core::plugin::Plugin;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// An object from `page.js`.
    pub type Page;
    #[wasm_bindgen(method, js_name = chooseFiles)]
    fn choose_files(this: &Page);
    #[wasm_bindgen(method)]
    fn work(this: &Page, job: Vec<u8>);
    #[wasm_bindgen(method)]
    fn download(this: &Page, name: &str, data: Vec<u8>);
    #[wasm_bindgen(method)]
    fn send(this: &Page, inbox: &str, body: Vec<u8>);
}

struct ThisPage(Page);

impl web::Page for ThisPage {
    fn choose_files(&self) {
        self.0.choose_files();
    }
    fn work(&self, job: Vec<u8>) {
        self.0.work(job);
    }
    fn download(&self, name: &str, data: &[u8]) {
        self.0.download(name, data.to_vec());
    }
    fn send(&self, inbox: &str, body: Vec<u8>) {
        self.0.send(inbox, body);
    }
}

fn plugins() -> Vec<Plugin> {
    let all = [
        Plugin::built_in(|words, input| restitcher_plugin_inkstitch::PLUGIN.answer(words, || Ok(input.into()))),
        Plugin::built_in(|words, input| restitcher_plugin_vemb::PLUGIN.answer(words, || Ok(input.into()))),
        Plugin::built_in(|words, input| restitcher_plugin_zigzag::PLUGIN.answer(words, || Ok(input.into()))),
    ];
    all.into_iter().flatten().collect()
}

/// What `page.js` tells the window.
#[wasm_bindgen]
pub struct Window {
    runner: eframe::WebRunner,
    door: Door,
    files: RefCell<Vec<File>>,
}

#[wasm_bindgen]
impl Window {
    /// One of the files that were dropped or chosen; `open` comes after the last one.
    pub fn file(&self, name: String, data: Vec<u8>) {
        self.files.borrow_mut().push((name.into(), data));
    }
    pub fn open(&self) {
        self.door.files(self.files.take());
    }
    pub fn done(&self, answer: Option<Vec<u8>>) {
        self.door.done(answer);
    }
    /// The browser took the picture away, so there is nothing left to draw on. `start` makes a new window.
    pub fn close(self) {
        self.runner.destroy();
    }
    /// Without a status if the inbox didn't answer.
    pub fn sent(&self, status: Option<u16>, text: String) {
        self.door.sent(status.map(|s| (s, text)));
    }
}

#[wasm_bindgen]
pub async fn start(canvas: HtmlCanvasElement, page: Page) -> Result<Window, JsValue> {
    let door = Rc::new(OnceCell::new());
    let keep = door.clone();
    let make = move |cc: &eframe::CreationContext| {
        let page = |door| {
            let _ = keep.set(door);
            ThisPage(page)
        };
        Ok(Box::new(App::in_page(&cc.egui_ctx, plugins(), page)) as Box<dyn eframe::App>)
    };
    let runner = eframe::WebRunner::new();
    runner.start(canvas, eframe::WebOptions::default(), Box::new(make)).await?;
    let door = door.get().cloned().ok_or("the window didn't start")?;
    Ok(Window { runner, door, files: RefCell::default() })
}

/// The second copy, in a worker, does what the first one asks for.
#[wasm_bindgen]
pub fn work(job: &[u8]) -> Vec<u8> {
    web::work(&plugins(), job)
}

/// The window's letters, for the words around it.
#[wasm_bindgen]
pub fn font() -> Vec<u8> {
    restitcher_app::FONT.to_vec()
}
