//! Boot loader for the reference board's RP2350B: the first 64 KB of flash.
//!
//! The boot ROM starts this image (it carries the IMAGE_DEF block, embassy-rp's
//! imagedef-secure-exe). It then either:
//! - opens the ROM's USB boot loader (the RP2350 drive) when seat 1's Select (SW20, GPIO13) is
//!   held at start-up (pinmap.md, Buttons: "read by GPIO alone at power-on, before anything else
//!   starts, for update mode", REQ-SOC-10), or when no application is in flash; or
//! - starts the application linked at 0x10010000 (APP), as a reset would: its stack pointer and
//!   reset vector from its vector table, VTOR pointed at it.
//!
//! Application UF2s only write from 0x10010000 up (tools/elf2uf2.py refuses lower blocks unless
//! told), so updating the application never touches this image. A UF2 built for the start of
//! flash (any foreign one, or an old bring-up UF2) does overwrite it; reload
//! bb_bootloader.uf2 or a combined UF2 afterwards.
//!
//! It never calls embassy_rp::init(): the clocks stay as the ROM left them, and the only blocks
//! it touches (IO_BANK0, PADS_BANK0) go back into reset before the application starts, so the
//! application sees the chip as it would straight from the ROM.

#![no_std]
#![no_main]

use core::ptr::read_volatile;

use embassy_rp::pac;

/// Where the application's vector table starts (its memory.x FLASH origin).
const APP: u32 = 0x1001_0000;
const FLASH_END: u32 = 0x1100_0000; // 16 MB GD25Q128
const RAM: core::ops::RangeInclusive<u32> = 0x2000_0000..=0x2008_2000; // SRAM0-9
/// Seat 1's Select: a dome to GND with its own 47k pull-up (R86), low = pressed.
const SELECT_GPIO: usize = 13;
/// Funcsel 5 = SIO on every GPIO (RP2350 datasheet, GPIO function table).
const FUNC_SIO: u8 = 5;

#[cortex_m_rt::entry]
fn main() -> ! {
    let select = select_held();
    if select || !app_valid() {
        usb_boot();
    }
    unsafe { start_app() }
}

/// Seat 1's Select read low on every one of 16 samples over a few milliseconds.
fn select_held() -> bool {
    let resets = pac::RESETS;
    resets.reset().modify(|w| {
        w.set_io_bank0(false);
        w.set_pads_bank0(false);
    });
    while !(resets.reset_done().read().io_bank0() && resets.reset_done().read().pads_bank0()) {}

    // Input, no pulls (the board's 47k pulls it up), isolation off (RP2350 pads latch while ISO is set).
    pac::PADS_BANK0.gpio(SELECT_GPIO).write(|w| {
        w.set_ie(true);
        w.set_od(false);
        w.set_pue(false);
        w.set_pde(false);
        w.set_schmitt(true);
        w.set_iso(false);
    });
    pac::SIO.gpio_oe(0).value_clr().write_value(1 << SELECT_GPIO);
    pac::IO_BANK0.gpio(SELECT_GPIO).ctrl().write(|w| w.set_funcsel(FUNC_SIO));

    // The clock is whatever the ROM runs (well under 150 MHz): 200k cycles is 1.3 ms at most
    // speed, far longer than the 47k pull-up needs to lift the line once the pull-down is off.
    cortex_m::asm::delay(200_000);
    let mut low = 0;
    for _ in 0..16 {
        if pac::SIO.gpio_in(0).read() & (1 << SELECT_GPIO) == 0 {
            low += 1;
        }
        cortex_m::asm::delay(20_000);
    }

    // Back as the ROM left them, so the application starts from the reset state.
    pac::IO_BANK0.gpio(SELECT_GPIO).ctrl().write(|w| w.set_funcsel(0x1f));
    resets.reset().modify(|w| {
        w.set_io_bank0(true);
        w.set_pads_bank0(true);
    });
    low == 16
}

/// An application is there: its first word is a stack pointer in RAM and its second an odd
/// (Thumb) address inside its own flash area. Erased flash (all ones) fails both.
fn app_valid() -> bool {
    let sp = unsafe { read_volatile(APP as *const u32) };
    let reset = unsafe { read_volatile((APP + 4) as *const u32) };
    RAM.contains(&sp) && sp & 3 == 0 && reset & 1 == 1 && (APP..FLASH_END).contains(&(reset & !1))
}

/// The ROM's USB boot loader: the RP2350 drive and picoboot, as after BOOTSEL.
fn usb_boot() -> ! {
    // REBOOT_TYPE_BOOTSEL (0x2) | NO_RETURN_ON_SUCCESS (0x100); p0 = 0: drive and picoboot both on.
    embassy_rp::rom_data::reboot(0x0102, 10, 0, 0);
    loop {
        cortex_m::asm::nop();
    }
}

unsafe fn start_app() -> ! {
    // The application's vector table, then its stack and reset vector, as the ROM would.
    (*cortex_m::peripheral::SCB::PTR).vtor.write(APP);
    // No stack limit carried over from this image.
    core::arch::asm!("msr MSPLIM, {}", in(reg) 0u32, options(nomem, nostack, preserves_flags));
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    cortex_m::asm::bootload(APP as *const u32)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    usb_boot()
}
