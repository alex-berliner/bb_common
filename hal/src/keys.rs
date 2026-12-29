//! The buttons: each seat's D-pad, A, B, X, Y, Select and Start, one GPIO each, no matrix.
//!
//! Each contact pulls its line to GND against a pull-up on the board, so the pads' own pulls
//! stay off and LOW is pressed. Debounced 10 ms (2 samples at 5 ms). The Starts are also the
//! power keys (power.rs) and seat 1's Select is the boot loader's update-mode key at power-on.

use core::sync::atomic::{AtomicU16, Ordering};

#[cfg(target_os = "none")]
use embassy_rp::pac;
use embassy_time::{Duration, Instant, Timer};

/// In the order of [`held`]'s bits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(target_os = "none", derive(defmt::Format))]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    Select,
    Start,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(target_os = "none", derive(defmt::Format))]
pub enum Action {
    Press,
    /// Still down after [`HOLD_MS`]; sent once a press.
    Hold,
    /// `held`: a `Hold` was sent for this press, so it was no tap.
    Release { held: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(target_os = "none", derive(defmt::Format))]
pub struct KeyEvent {
    /// 1 or 2.
    pub seat: u8,
    pub key: Key,
    pub action: Action,
}

pub const HOLD_MS: u64 = 500;
const STABLE: u8 = 2;

use Key::*;
const ORDER: [Key; 10] = [Up, Down, Left, Right, A, B, X, Y, Select, Start];
/// GPIOs in `ORDER`, seat 1 then seat 2 (pinmap.md, Buttons).
const GPIO: [[usize; 10]; 2] = [
    [10, 11, 14, 15, 18, 19, 20, 21, 13, 12],
    [6, 7, 8, 9, 0, 1, 4, 5, 2, 3],
];

static HELD: [AtomicU16; 2] = [AtomicU16::new(0), AtomicU16::new(0)];

/// The keys down now, debounced: bit `Key as u16` set while held.
pub fn held(seat: u8) -> u16 {
    HELD[(seat == 2) as usize].load(Ordering::Relaxed)
}

#[cfg(target_os = "none")]
fn low(gpio: usize) -> bool {
    pac::SIO.gpio_in(gpio / 32).read() >> (gpio % 32) & 1 == 0
}

/// The page's buttons, as the pins they would pull low.
#[cfg(target_arch = "wasm32")]
static PULLED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[cfg(target_arch = "wasm32")]
fn low(gpio: usize) -> bool {
    PULLED.load(Ordering::Relaxed) >> gpio & 1 == 1
}

/// What the page holds down on one seat, in the order of [`held`]'s bits.
#[cfg(target_arch = "wasm32")]
pub(crate) fn pull(seat: usize, down: u32) {
    let mut pins = PULLED.load(Ordering::Relaxed);
    for (i, gpio) in GPIO[seat].iter().enumerate() {
        pins = pins & !(1 << gpio) | (down >> i & 1) << gpio;
    }
    PULLED.store(pins, Ordering::Relaxed);
}

/// Each seat's Start as the pin reads now, not debounced.
pub fn starts_down() -> [bool; 2] {
    GPIO.map(|seat| low(seat[Start as usize]))
}

#[derive(Clone, Copy)]
struct State {
    down: bool,
    run: u8,
    pressed_at: Instant,
    hold_sent: bool,
}

/// The pins are set up by [`start`](crate::start). `on_key` runs in this task: hand the event
/// to a channel and return.
#[embassy_executor::task]
pub(crate) async fn task(on_key: fn(KeyEvent)) -> ! {
    let mut keys = [[State { down: false, run: 0, pressed_at: Instant::MIN, hold_sent: false }; 10]; 2];
    loop {
        for seat in 0..2 {
            for (i, &key) in ORDER.iter().enumerate() {
                let k = &mut keys[seat][i];
                let send = |action| on_key(KeyEvent { seat: seat as u8 + 1, key, action });
                let down = low(GPIO[seat][i]);
                if down == k.down {
                    k.run = 0;
                    if down && !k.hold_sent && k.pressed_at.elapsed().as_millis() >= HOLD_MS {
                        k.hold_sent = true;
                        send(Action::Hold);
                    }
                    continue;
                }
                k.run += 1;
                if k.run < STABLE {
                    continue;
                }
                k.run = 0;
                k.down = down;
                if down {
                    HELD[seat].fetch_or(1 << i, Ordering::Relaxed);
                    k.pressed_at = Instant::now();
                    k.hold_sent = false;
                    send(Action::Press);
                } else {
                    HELD[seat].fetch_and(!(1 << i), Ordering::Relaxed);
                    send(Action::Release { held: k.hold_sent });
                }
            }
        }
        Timer::after(Duration::from_millis(5)).await;
    }
}
