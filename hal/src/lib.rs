//! Board support for the two-player handheld (RP2350B, ILI9488 320x480 panel, one Li-Po cell):
//! everything a game needs that is not the game. `examples/hello.rs` is a whole game.
//!
//! 1. [`init`]: clocks, flash speed, RTT logging.
//! 2. [`init_heap!`]: the game's choice of heap size.
//! 3. [`start`]: spawns the power, battery, button and USB tasks and returns the [`lcd::Lcd`].
//!
//! The board: `hardware/ref_design` in the mega_blastoise repo; pins are in its docs/pinmap.md.

#![no_std]

pub mod battery;
pub mod crash;
pub mod heap;
pub mod keys;
pub mod lcd;
pub mod power;
pub mod tiles;
pub mod usb;
mod usblog;

pub use embassy_rp;

use embassy_executor::Spawner;
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::pwm::{Config as PwmConfig, Pwm};
use embassy_rp::Peripherals;

pub struct Config {
    pub usb: usb::Config,
    /// Every press, hold and release. Runs in the button task: hand it to a channel and return.
    pub on_key: fn(keys::KeyEvent),
}

/// Read flash at half the system clock, 75 MHz: the bootrom leaves it at a
/// third. It is the Pico SDK's own default divider for this chip at 150 MHz.
/// In RAM, interrupts off, so no flash read is in flight across the change.
#[link_section = ".data.fast_flash"]
#[inline(never)]
fn fast_flash() {
    cortex_m::interrupt::disable();
    let timing = 0x400D_000C as *mut u32; // QMI M0_TIMING, CLKDIV in bits 0..8
    unsafe {
        timing.write_volatile(timing.read_volatile() & !0xff | 2);
        timing.read_volatile();
    }
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    unsafe { cortex_m::interrupt::enable() };
}

/// First thing in `main`.
pub fn init() -> Peripherals {
    let p = embassy_rp::init(Default::default());
    fast_flash();
    // Small: the heap wants the RAM, and nothing streams bulk data over RTT.
    let channels = rtt_target::rtt_init! {
        up: { 0: { size: 16 * 1024, name: "defmt" } }
    };
    rtt_target::set_defmt_channel(channels.up.0);
    p
}

/// Bring the board up. Needs the heap. The panel stays dark until [`lcd::Lcd::start`].
pub fn start(p: Peripherals, spawner: &Spawner, cfg: Config) -> lcd::Lcd {
    // Inputs with the pads' pulls off (the board has its own); read through SIO from here on.
    macro_rules! inputs {
        ($($pin:ident)*) => { $( core::mem::forget(Input::new(p.$pin, Pull::None)); )* };
    }
    inputs!(PIN_10 PIN_11 PIN_14 PIN_15 PIN_18 PIN_19 PIN_20 PIN_21 PIN_13 PIN_12);
    inputs!(PIN_6 PIN_7 PIN_8 PIN_9 PIN_0 PIN_1 PIN_4 PIN_5 PIN_2 PIN_3);

    // PWR_HOLD: what keeps the board on once USB or a Start has started it.
    let hold = Output::new(p.PIN_44, Level::Low);
    spawner.spawn(power::task(hold, crash::Freeze::start(p.WATCHDOG))).expect("power task");

    // Panel: RESX low, CSX/RDX/DC high until it is reset; the backlight's PWM
    // (PWM3 A, 12-bit at 36.6 kHz) at 0 until the panel is set up.
    let mut bl_cfg = PwmConfig::default();
    bl_cfg.top = 4095;
    bl_cfg.compare_a = 0;
    let lcd = lcd::Lcd::new(
        p.PIO0,
        p.DMA_CH2,
        (p.PIN_33, p.PIN_34, p.PIN_35, p.PIN_36, p.PIN_37, p.PIN_38, p.PIN_39, p.PIN_40), // D0-D7
        p.PIN_30,                           // WRX
        Output::new(p.PIN_31, Level::High), // D/CX
        Output::new(p.PIN_32, Level::High), // CSX
        Output::new(p.PIN_29, Level::High), // RDX
        Output::new(p.PIN_26, Level::Low),  // RESX
        Pwm::new_output_a(p.PWM_SLICE3, p.PIN_22, bl_cfg),
    );

    spawner.spawn(keys::task(cfg.on_key)).expect("button task");
    usb::init(p.USB, spawner, cfg.usb);
    spawner
        .spawn(battery::task(
            p.ADC,
            battery::Pins {
                vbat: p.PIN_47,
                cc1: p.PIN_46,
                cc2: p.PIN_45,
                temp: p.ADC_TEMP_SENSOR,
                stat: Input::new(p.PIN_41, Pull::None), // CHG_STAT_N (R10 pull-up)
                chg_off: Output::new(p.PIN_43, Level::Low),
            },
        ))
        .expect("battery task");
    lcd
}
