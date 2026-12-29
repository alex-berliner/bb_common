//! The USB console as the page's console. The line link to a web page has nothing to link to:
//! what a game sends is dropped, and nothing arrives.

use core::cell::{Cell, RefCell};
use std::collections::VecDeque;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use wasm_bindgen::prelude::*;

pub type OnLine = fn(&str);

/// As the board's.
pub struct Config {
    pub manufacturer: &'static str,
    pub product: &'static str,
    pub link_url: Option<&'static str>,
    pub console: bool,
    pub on_line: OnLine,
}

pub enum LinkEvent {
    Line(String),
    Down,
}

pub static LINK_IN: Channel<CriticalSectionRawMutex, LinkEvent, 6> = Channel::new();

pub fn link_send(_line: &str) {}

const LOG_LINES: usize = 200;

thread_local! {
    static LOG: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
    static ON_LINE: Cell<Option<OnLine>> = const { Cell::new(None) };
    static PRODUCT: Cell<&'static str> = const { Cell::new("") };
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = location)]
    fn reload();
}

pub fn log_line(line: &str) {
    LOG.with_borrow_mut(|log| {
        if log.len() == LOG_LINES {
            log.pop_front();
        }
        log.push_back(line.into());
    });
}

pub(crate) fn init(cfg: Config) {
    ON_LINE.set(cfg.console.then_some(cfg.on_line));
    PRODUCT.set(cfg.product);
}

/// The next line the game has said, if any.
#[wasm_bindgen]
pub fn bb_log() -> Option<String> {
    LOG.with_borrow_mut(|log| log.pop_front())
}

/// What the game calls itself over USB.
#[wasm_bindgen]
pub fn bb_product() -> String {
    PRODUCT.get().into()
}

/// A line typed at the console.
#[wasm_bindgen]
pub fn bb_line(line: &str) {
    let Some(on_line) = ON_LINE.get() else { return };
    match line.trim() {
        "" => {}
        ":reset" | ":restart" => reload(),
        ":batt" => crate::battery::report(log_line),
        ":help" => {
            log_line("[browser] :batt :reset");
            on_line(":help");
        }
        ":off" | ":on" | ":charge on" | ":charge off" | ":panic" | ":panic clear" | ":usblog" | ":freeze" | ":bl"
        | ":bootloader" => log_line("[browser] only the board has that"),
        other => on_line(other),
    }
}
