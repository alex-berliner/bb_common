//! Battery sense: VBAT through the R17/R18 halving divider and the unity buffer U10 into
//! GPIO47 = ADC7 (pinmap.md, Battery voltage), sampled slowly in the background.
//!
//! The task keeps a 16-sample average, turns the board off when the cell is flat, and answers
//! `:batt`. What percentage a voltage means is the game's business. Anything under [`ABSENT_MV`] reads as no
//! cell (with no cell the charger's battery-detection cycle leaves whatever it
//! likes on BAT; bringup.md section 2).

extern crate alloc;

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use embassy_rp::adc::{Adc, Channel, Config as AdcConfig, InterruptHandler as AdcInterruptHandler};
use embassy_rp::gpio::{Input, Output, Pull};
use embassy_rp::pac;
use embassy_rp::peripherals::{ADC, ADC_TEMP_SENSOR, PIN_45, PIN_46, PIN_47};
use embassy_rp::Peri;
use embassy_time::{Duration, Instant, Timer};

embassy_rp::bind_interrupts!(struct AdcIrqs {
    ADC_IRQ_FIFO => AdcInterruptHandler;
});

/// Latest battery-side millivolts (pin reading doubled for the divider).
static VBAT_MV: AtomicU32 = AtomicU32::new(0);

/// Below this the tap is floating, not a discharged cell.
const ABSENT_MV: u32 = 2500;

/// The cell's millivolts, or `None` with no cell. Uncalibrated, and high while charging.
pub fn millivolts() -> Option<u32> {
    Some(VBAT_MV.load(Ordering::Relaxed)).filter(|&mv| mv >= ABSENT_MV)
}

/// Turn off below this, computed as here, off USB (pinmap.md, Battery voltage: never lower,
/// the ADC's own reference sags with a flatter cell and the reading stops falling).
const CUTOFF_MV: u32 = 3500;
/// Readings in a row, about 2 s apart, so a load step does not turn it off.
const CUTOFF_READINGS: u32 = 5;

/// The board's power pins and the ADC channels that say what they are doing.
pub(crate) struct Pins {
    pub vbat: Peri<'static, PIN_47>,
    pub cc1: Peri<'static, PIN_46>,
    pub cc2: Peri<'static, PIN_45>,
    pub temp: Peri<'static, ADC_TEMP_SENSOR>,
    /// CHG_STAT_N: low while charging, 2 Hz on a safety-timer fault.
    pub stat: Input<'static>,
    /// CHG_OFF: high stops charging.
    pub chg_off: Output<'static>,
}

static CC1_MV: AtomicU32 = AtomicU32::new(0);
static CC2_MV: AtomicU32 = AtomicU32::new(0);
static TEMP_RAW: AtomicU32 = AtomicU32::new(0);
/// CHG_STAT_N's last 32 samples, 100 ms apart, newest in bit 0.
static STAT_BITS: AtomicU32 = AtomicU32::new(u32::MAX);
static PAUSE_CHARGE: AtomicBool = AtomicBool::new(false);

/// `:charge off` / `:charge on`. Off lasts until `on` or a reset.
pub fn pause_charge(pause: bool) {
    PAUSE_CHARGE.store(pause, Ordering::Relaxed);
}

/// `:batt`: the power side as the chip sees it.
pub fn report(mut out: impl FnMut(&str)) {
    let mut s = alloc::string::String::new();
    let mv = VBAT_MV.load(Ordering::Relaxed);
    let _ = write!(s, "[batt] cell {} mV (uncalibrated)", mv);
    out(&s);
    s.clear();
    let (cc1, cc2) = (CC1_MV.load(Ordering::Relaxed), CC2_MV.load(Ordering::Relaxed));
    // Bands and the 0.2 V floor: pinmap.md, Charger and USB power.
    let offer = match cc1.max(cc2) {
        0..=200 => "none",
        201..=655 => "default USB",
        656..=1235 => "1.5 A",
        _ => "3 A",
    };
    let _ = write!(s, "[batt] usb offer {} (cc1 {} mV, cc2 {} mV)", offer, cc1, cc2);
    out(&s);
    s.clear();
    let bits = STAT_BITS.load(Ordering::Relaxed);
    let changes = (bits ^ (bits >> 1)) & (u32::MAX >> 1);
    let paused = PAUSE_CHARGE.load(Ordering::Relaxed);
    let charge = match (changes.count_ones(), bits & 1) {
        (4.., _) => "FAULT or no cell (status blinking)",
        (_, 0) => "charging",
        _ if paused => "paused by :charge off",
        _ => "not charging (full, paused by temperature, or no usb)",
    };
    let _ = write!(s, "[batt] charger: {} (status samples {:08x})", charge, bits);
    out(&s);
    s.clear();
    // RP2350 datasheet 12.4.6: T = 27 - (V - 0.706) / 0.001721.
    let uv = TEMP_RAW.load(Ordering::Relaxed) as i32 * 806;
    let latch = pac::SIO.gpio_in(1).read() >> (44 - 32) & 1;
    let [start1, start2] = crate::keys::starts_down();
    let _ = write!(
        s,
        "[batt] power latch {}, start keys seat 1 {} seat 2 {}, chip {} C, up {} s, reset cause {:08x}",
        if latch == 1 { "ON" } else { "off" },
        if start1 { "DOWN" } else { "up" },
        if start2 { "DOWN" } else { "up" },
        27 - (uv - 706_000) / 1721,
        Instant::now().as_secs(),
        pac::POWMAN.chip_reset().read().0
    );
    out(&s);
}

#[embassy_executor::task]
pub(crate) async fn task(adc: Peri<'static, ADC>, pins: Pins) -> ! {
    let mut adc = Adc::new(adc, AdcIrqs, AdcConfig::default());
    let mut vbat = Channel::new_pin(pins.vbat, Pull::None);
    let mut cc1 = Channel::new_pin(pins.cc1, Pull::None);
    let mut cc2 = Channel::new_pin(pins.cc2, Pull::None);
    let mut temp = Channel::new_temp_sensor(pins.temp);
    let (stat, mut chg_off) = (pins.stat, pins.chg_off);
    defmt::debug!("Battery sense ready: GPIO47/ADC7, divider x2");
    let mut low = 0;
    loop {
        let mut sum = [0u32; 4];
        for _ in 0..16 {
            for (s, ch) in sum.iter_mut().zip([&mut vbat, &mut cc1, &mut cc2, &mut temp]) {
                *s += adc.read(ch).await.unwrap_or(0) as u32;
            }
            Timer::after(Duration::from_millis(2)).await;
        }
        let mv = |s: u32| (s / 16) * 3300 / 4095;
        VBAT_MV.store(mv(sum[0]) * 2, Ordering::Relaxed);
        CC1_MV.store(mv(sum[1]), Ordering::Relaxed);
        CC2_MV.store(mv(sum[2]), Ordering::Relaxed);
        TEMP_RAW.store(sum[3] / 16, Ordering::Relaxed);
        // On USB (a CC offer, or charging from a source with none) the cell is being charged.
        let usb = mv(sum[1]).max(mv(sum[2])) > 200 || STAT_BITS.load(Ordering::Relaxed) & 1 == 0;
        low = if !usb && mv(sum[0]) * 2 < CUTOFF_MV { low + 1 } else { 0 };
        if low >= CUTOFF_READINGS {
            super::usb::log_line("[batt] cell flat: turning off");
            super::power::set(false);
            low = 0;
        }
        for _ in 0..20 {
            chg_off.set_level(PAUSE_CHARGE.load(Ordering::Relaxed).into());
            let bits = STAT_BITS.load(Ordering::Relaxed);
            STAT_BITS.store(bits << 1 | stat.is_high() as u32, Ordering::Relaxed);
            Timer::after(Duration::from_millis(100)).await;
        }
    }
}
