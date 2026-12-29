//! Board support for the two-player handheld (RP2350B, ILI9488 320x480 panel, one Li-Po cell):
//! everything a game needs that is not the game. `examples/hello.rs` is a whole game.
//!
//! 1. [`init`]: clocks, flash speed, RTT logging.
//! 2. [`init_heap!`]: the game's choice of heap size.
//! 3. [`start`]: spawns the power, battery, button and USB tasks and returns the [`lcd::Lcd`].
//!
//! The board: `hardware/ref_design` in the mega_blastoise repo; pins are in its docs/pinmap.md.
//!
//! Built for wasm32 the same calls run in a browser page instead (`web/`, `tools/web.sh`).

#![cfg_attr(target_os = "none", no_std)]

pub mod keys;
pub mod tiles;

#[cfg(target_os = "none")]
pub mod battery;
#[cfg(target_os = "none")]
mod board;
#[cfg(target_os = "none")]
pub mod crash;
#[cfg(target_os = "none")]
pub mod heap;
#[cfg(target_os = "none")]
pub mod lcd;
#[cfg(target_os = "none")]
pub mod power;
#[cfg(target_os = "none")]
pub mod usb;
#[cfg(target_os = "none")]
mod usblog;
#[cfg(target_os = "none")]
pub use {board::{init, start}, embassy_rp};

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::{battery, init, lcd, power, start, usb};

pub struct Config {
    pub usb: usb::Config,
    /// Every press, hold and release. Runs in the button task: hand it to a channel and return.
    pub on_key: fn(keys::KeyEvent),
}
