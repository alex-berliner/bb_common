//! The board in a browser page: the same calls, with a canvas for the panel, the page's buttons
//! on the button pins and its console on the USB console. `web/emulator.js` is the other half.
//!
//! Not the chip: a game runs as fast as the browser does, with all the memory it asks for.

pub mod battery;
pub mod lcd;
pub mod power;
pub mod usb;

use embassy_executor::Spawner;
use wasm_bindgen::prelude::*;

use crate::{keys, Config};

/// Stands in for the chip's, which a game only passes on.
pub struct Peripherals(());

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(s: &str);
}

/// First thing in `main`.
pub fn init() -> Peripherals {
    std::panic::set_hook(Box::new(|p| {
        console_error(&p.to_string());
        usb::log_line(&format!("[panic] {p}"));
    }));
    Peripherals(())
}

/// The panel stays dark until [`lcd::Lcd::start`].
pub fn start(_p: Peripherals, spawner: &Spawner, cfg: Config) -> lcd::Lcd {
    spawner.spawn(keys::task(cfg.on_key)).expect("button task");
    usb::init(cfg.usb);
    lcd::Lcd::new()
}

/// The browser has its own allocator.
#[macro_export]
macro_rules! init_heap {
    ($size:expr) => {{
        const _: usize = $size;
    }};
}

/// What one seat holds down, in the order of `keys::Key`.
#[wasm_bindgen]
pub fn bb_keys(seat: usize, down: u32) {
    keys::pull(seat, down);
}
