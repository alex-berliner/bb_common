//! Diagnostic, to be removed once its bug is found: what the USB side went through, kept in RAM
//! for `:usblog`. On 2026-12-29 the console stopped answering after the cable was pulled for
//! 4.5 minutes and put back, with the game still running; every control request was refused until
//! the hub port was switched off and on. One more real replug and 17 by software did not repeat
//! it. If it happens: replug, then `:usblog`, before any reset.
extern crate alloc;
use core::cell::RefCell;
use core::fmt::Write;
use embassy_rp::pac;
use embassy_sync::blocking_mutex::{raw::CriticalSectionRawMutex, Mutex};
use embassy_time::{Duration, Instant, Timer};

static LOG: Mutex<CriticalSectionRawMutex, RefCell<alloc::collections::VecDeque<alloc::string::String>>> =
    Mutex::new(RefCell::new(alloc::collections::VecDeque::new()));

pub static DUMP: embassy_sync::signal::Signal<CriticalSectionRawMutex, ()> = embassy_sync::signal::Signal::new();

pub fn note(what: &str) {
    let r = pac::USB;
    let d = pac::USB_DPRAM;
    let mut s = alloc::string::String::new();
    let _ = write!(s, "{} {} sie {:08x} intr {:08x} inte {:08x} ints {:08x} buff {:08x} addr {:x} ep0 {:08x}/{:08x} out1-3 {:08x} {:08x} {:08x} in1-3 {:08x} {:08x} {:08x}",
        Instant::now().as_millis(), what, r.sie_status().read().0, r.intr().read().0, r.inte().read().0,
        r.ints().read().0, r.buff_status().read().0, r.addr_endp().read().0,
        d.ep_in_buffer_control(0).read().0, d.ep_out_buffer_control(0).read().0,
        d.ep_out_buffer_control(1).read().0, d.ep_out_buffer_control(2).read().0, d.ep_out_buffer_control(3).read().0,
        d.ep_in_buffer_control(1).read().0, d.ep_in_buffer_control(2).read().0, d.ep_in_buffer_control(3).read().0);
    LOG.lock(|l| {
        let mut l = l.borrow_mut();
        if l.len() >= 60 {
            l.remove(8); // keep the start-up lines
        }
        l.push_back(s);
    });
}

pub struct Watch;
impl embassy_usb::Handler for Watch {
    fn enabled(&mut self, e: bool) {
        note(if e { "enabled" } else { "disabled" });
    }
    fn reset(&mut self) {
        note("reset");
    }
    fn addressed(&mut self, _a: u8) {
        note("addressed");
    }
    fn configured(&mut self, c: bool) {
        note(if c { "configured" } else { "unconfigured" });
    }
    fn suspended(&mut self, s: bool) {
        note(if s { "suspended" } else { "resumed" });
    }
}

/// Notes the registers whenever the status bits that matter change.
#[embassy_executor::task]
pub async fn task() -> ! {
    let mut last = 0;
    loop {
        Timer::after(Duration::from_millis(50)).await;
        let r = pac::USB;
        let now = (r.sie_status().read().0 & 0x000f_0f1d) ^ r.inte().read().0.rotate_left(7);
        if now != last {
            last = now;
            note("poll");
        }
    }
}

/// Prints slowly: the console queue is 16 lines.
#[embassy_executor::task]
pub async fn dump() -> ! {
    loop {
        DUMP.wait().await;
        let lines: alloc::vec::Vec<_> = LOG.lock(|l| l.borrow().iter().cloned().collect());
        for l in lines {
            crate::usb::log_line(&l);
            Timer::after(Duration::from_millis(40)).await;
        }
    }
}
