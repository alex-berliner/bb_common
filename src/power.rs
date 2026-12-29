//! PWR_HOLD: keeping the regulator on once seat 1's or seat 2's Start has turned it on.
//!
//! hardware/ref_design/docs/pinmap.md, Power control: either Start powers the board through
//! PWR_EN; the firmware latches PWR_HOLD (GPIO44) high only once a Start has been held 2.5 s,
//! counted from power-up if the press began before the firmware booted, so a knock in a bag
//! doesn't turn the device on. After a reset that was not a power-on (RUN from U11's long-hold
//! reset, the watchdog, a brown-out) only a press that begins after Start was seen released
//! counts, or the long-hold reset meant to turn the device off would latch it on again.
//! With USB in, 3V3 stays up whatever PWR_HOLD does.
//!
//! [`AUTO_ON`], until the Start domes are fitted (Alex, 2026-12-29): a boot with neither Start
//! down latches PWR_HOLD by itself, so a board started by USB stays on when USB goes. The
//! console's `:off` and `:on` set the latch, and a flat cell clears it.
//!
//! The Starts read low when pressed: seat 1's on GPIO12 (PWR_BTN_N, through Q1), seat 2's on
//! GPIO3 (P2_START, through Q7), each with its own pull-up.

use core::sync::atomic::{AtomicU8, Ordering};

use embassy_rp::gpio::Output;
use embassy_rp::pac;
use embassy_time::{Duration, Instant, Timer};

const HOLD_MS: u64 = 2500;

/// Latch at boot without a Start press. Turn off once the Start domes are in: with it a
/// device that restarts on its cell comes back on instead of staying off.
const AUTO_ON: bool = true;

const NONE: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;
static REQUEST: AtomicU8 = AtomicU8::new(NONE);

/// Set or clear the latch. Cleared, the board goes off at once on its cell, or when USB is
/// unplugged.
pub fn set(on: bool) {
    REQUEST.store(if on { ON } else { OFF }, Ordering::Relaxed);
}

#[embassy_executor::task]
pub(crate) async fn task(mut hold: Output<'static>, mut freeze: crate::crash::Freeze) -> ! {
    let power_on = pac::POWMAN.chip_reset().read().had_por();
    let down = || crate::keys::starts_down().contains(&true);
    // A press already down at boot counts from power-up, but only after a power-on reset.
    let mut armed = power_on || !down();
    let mut since = if power_on && down() { Some(Instant::from_ticks(0)) } else { None };
    // Not with a Start down: that is a knock in a bag, or the long hold that turns it off.
    if AUTO_ON && !down() {
        hold.set_high();
    }
    loop {
        Timer::after(Duration::from_millis(10)).await;
        freeze.alive();
        match REQUEST.swap(NONE, Ordering::Relaxed) {
            OFF => {
                hold.set_low();
                // A Start still down must be let go before it can latch again.
                armed = !down();
                since = None;
            }
            ON => hold.set_high(),
            _ => {}
        }
        if !down() {
            armed = true;
            since = None;
            continue;
        }
        if !armed {
            continue;
        }
        let t = *since.get_or_insert_with(Instant::now);
        if Instant::now().duration_since(t).as_millis() >= HOLD_MS {
            hold.set_high();
        }
    }
}
