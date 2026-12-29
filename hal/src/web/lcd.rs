//! The panel as a picture in memory that the page copies to a canvas.

use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use embassy_time::Instant;
use wasm_bindgen::prelude::*;

pub const WIDTH: u16 = 320;
pub const HEIGHT: u16 = 480;
const BACKLIGHT_PCT: u32 = 80;

/// Microseconds spent on the bus since it was last read (`swap(0)`): none here.
pub static BUS_US: AtomicU32 = AtomicU32::new(0);
static BACKLIGHT: AtomicU32 = AtomicU32::new(0);
/// Counts writes, so the page copies only what is new.
static WRITES: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// RGBA, a canvas's order.
    static PANEL: RefCell<Vec<[u8; 4]>> = RefCell::new(vec![[0, 0, 0, 255]; WIDTH as usize * HEIGHT as usize]);
}

pub(crate) fn now_us() -> u32 {
    Instant::now().as_micros() as u32
}

pub struct Lcd {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    /// Bytes written into the window so far.
    at: usize,
    high: u8,
}

impl Lcd {
    pub(crate) fn new() -> Self {
        Self { x: 0, y: 0, w: 1, h: 1, at: 0, high: 0 }
    }

    /// 0 to 100 percent.
    pub fn set_backlight(&mut self, pct: u32) {
        BACKLIGHT.store(pct.min(100), Relaxed);
    }

    /// Set the window the next bytes fill, row by row.
    pub async fn window(&mut self, x: u16, y: u16, w: u16, h: u16) {
        assert!(w > 0 && h > 0 && x + w <= WIDTH && y + h <= HEIGHT, "window {x},{y} {w}x{h} is off the panel");
        *self = Self { x: x.into(), y: y.into(), w: w.into(), h: h.into(), at: 0, high: 0 };
    }

    /// Pixel bytes, RGB565 high byte first. Past the window's end they start over, as the panel's do.
    pub async fn dma_bytes(&mut self, bytes: &[u8]) {
        PANEL.with_borrow_mut(|panel| {
            for &b in bytes {
                if self.at % 2 == 0 {
                    self.high = b;
                } else {
                    let i = self.at / 2 % (self.w * self.h);
                    let c = u16::from_be_bytes([self.high, b]);
                    let (r, g, b) = ((c >> 11) as u8, (c >> 5 & 63) as u8, (c & 31) as u8);
                    panel[(self.y + i / self.w) * WIDTH as usize + self.x + i % self.w] =
                        [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, 255];
                }
                self.at += 1;
            }
        });
        WRITES.fetch_add(1, Relaxed);
    }

    /// Fill a rectangle with one RGB565 colour.
    pub async fn fill_rect(&mut self, x: u16, y: u16, w: u16, h: u16, color: u16) {
        self.window(x, y, w, h).await;
        self.dma_bytes(&color.to_be_bytes().repeat(w as usize * h as usize)).await;
    }

    /// Bring the panel up, black, backlight on. Before anything else here, once.
    pub async fn start(&mut self) {
        self.fill_rect(0, 0, WIDTH, HEIGHT, 0x0000).await;
        self.set_backlight(BACKLIGHT_PCT);
    }
}

/// Where the picture is in wasm memory: [`WIDTH`] x [`HEIGHT`] RGBA.
#[wasm_bindgen]
pub fn bb_panel() -> *const u8 {
    PANEL.with_borrow(|p| p.as_ptr().cast())
}

#[wasm_bindgen]
pub fn bb_writes() -> u32 {
    WRITES.load(Relaxed)
}

/// Brightness as a percentage of the panel's usual.
#[wasm_bindgen]
pub fn bb_backlight() -> u32 {
    BACKLIGHT.load(Relaxed) * 100 / BACKLIGHT_PCT
}
