//! Crash messages that survive the reboot, and what writes them: the panic and fault handlers,
//! and the freeze detector, without which a hung game on the cell needs its cell unplugged.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use cortex_m::peripheral::{syst::SystClkSource, SYST};
use cortex_m_rt::ExceptionFrame;
use embassy_rp::peripherals::WATCHDOG;
use embassy_rp::watchdog::Watchdog;
use embassy_rp::Peri;
use embassy_time::Duration;

/// Crash-message persistence: SRAM9 is a direct-mapped 4K bank the linker
/// never places anything in, and a SYSRESETREQ does not clear RAM — so a
/// panic leaves its message there, reboots, and the next boot (or the
/// console's `:panic`) reads it back.
///
/// This replaced `udf()`: the lockup state udf left the core in also wedged
/// the SWD debug port, which made every crash look like a broken probe
/// cable — and left the device frozen instead of recovering to the lobby.
pub mod panic_store {
    const MAGIC: u32 = 0xC0DE_DEAD;
    const BASE: usize = 0x2008_1000; // SRAM9
    const CAP: usize = 1024;

    struct Writer {
        len: usize,
    }

    impl core::fmt::Write for Writer {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            for &b in s.as_bytes() {
                if self.len >= CAP {
                    break;
                }
                unsafe { ((BASE + 8 + self.len) as *mut u8).write_volatile(b) };
                self.len += 1;
            }
            Ok(())
        }
    }

    /// Store a message. Called from the panic path only.
    pub fn store(args: core::fmt::Arguments<'_>) {
        use core::fmt::Write;
        let mut w = Writer { len: 0 };
        let _ = write!(w, "{}", args);
        unsafe {
            ((BASE + 4) as *mut u32).write_volatile(w.len as u32);
            (BASE as *mut u32).write_volatile(MAGIC);
        }
    }

    /// The stored message from the previous run, if any. Does not clear.
    pub fn read(buf: &mut [u8; CAP]) -> Option<&str> {
        unsafe {
            if (BASE as *const u32).read_volatile() != MAGIC {
                return None;
            }
            let len = ((BASE + 4) as *const u32).read_volatile() as usize;
            if len > CAP {
                return None;
            }
            for (i, slot) in buf.iter_mut().take(len).enumerate() {
                *slot = ((BASE + 8 + i) as *const u8).read_volatile();
            }
            core::str::from_utf8(&buf[..len]).ok()
        }
    }

    pub fn clear() {
        unsafe { (BASE as *mut u32).write_volatile(0) };
    }

    pub const CAPACITY: usize = CAP;
}

#[cortex_m_rt::exception]
unsafe fn HardFault(ef: &ExceptionFrame) -> ! {
    cortex_m::interrupt::disable();
    defmt::error!("HardFault! PC=0x{:08x} LR=0x{:08x} PSR=0x{:08x}", ef.pc(), ef.lr(), ef.xpsr());
    panic_store::store(format_args!(
        "HardFault PC=0x{:08x} LR=0x{:08x} PSR=0x{:08x}",
        ef.pc(),
        ef.lr(),
        ef.xpsr()
    ));
    cortex_m::peripheral::SCB::sys_reset()
}

#[panic_handler]
fn panic_handler(info: &core::panic::PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    defmt::error!("{}", defmt::Display2Format(info));
    panic_store::store(format_args!("{}", info));
    cortex_m::peripheral::SCB::sys_reset()
}

#[defmt::panic_handler]
fn defmt_panic() -> ! {
    cortex_m::interrupt::disable();
    panic_store::store(format_args!("defmt panic"));
    cortex_m::peripheral::SCB::sys_reset()
}

/// 100 ms ticks since the executor last ran a task.
static STALLED: AtomicU32 = AtomicU32::new(0);
const FROZEN_TICKS: u32 = 50;
const TICK_CYCLES: u32 = 15_000_000; // 100 ms at 150 MHz

/// Watches that the executor keeps running tasks. After 5 s without one, SysTick stores the
/// address the code is stuck at (`:panic` shows it; `addr2line -e <elf> <pc>` names the line)
/// and resets. Stuck with interrupts off, the hardware watchdog resets at 8 s with no message.
/// On the cell a reset drops PWR_HOLD, so the board may go off instead of restarting.
pub(crate) struct Freeze(Watchdog);

impl Freeze {
    pub(crate) fn start(wd: Peri<'static, WATCHDOG>) -> Self {
        let mut wd = Watchdog::new(wd);
        wd.pause_on_debug(true);
        wd.start(Duration::from_secs(8));
        // Nothing else uses SysTick: embassy's clock is TIMER0.
        let mut syst = unsafe { cortex_m::Peripherals::steal() }.SYST;
        syst.set_clock_source(SystClkSource::Core);
        syst.set_reload(TICK_CYCLES - 1);
        syst.clear_current();
        syst.enable_counter();
        SYST::enable_interrupt(&mut syst);
        Self(wd)
    }

    /// From a task, often.
    pub(crate) fn alive(&mut self) {
        STALLED.store(0, Relaxed);
        self.0.feed();
    }
}

// The interrupted code's registers are on the stack it was using; pass that frame on.
core::arch::global_asm!(
    ".section .text.SysTick,\"ax\",%progbits",
    ".global SysTick",
    ".type SysTick,%function",
    ".thumb_func",
    "SysTick:",
    "tst lr, #4",
    "ite eq",
    "mrseq r0, msp",
    "mrsne r0, psp",
    "b {tick}",
    tick = sym tick,
);

/// `frame`: r0-r3, r12, lr, pc, xpsr.
unsafe extern "C" fn tick(frame: *const u32) {
    if STALLED.fetch_add(1, Relaxed) < FROZEN_TICKS {
        return;
    }
    cortex_m::interrupt::disable();
    panic_store::store(format_args!("Frozen for 5 s at PC=0x{:08x} LR=0x{:08x}", *frame.add(6), *frame.add(5)));
    cortex_m::peripheral::SCB::sys_reset()
}
