//! ER-TFT035IPS-6 (ILI9488) 320x480 IPS panel on the 8-bit 8080 bus: the reference board's
//! display (hardware/ref_design/docs/pinmap.md, Panel).
//!
//! D0-D7 on GPIO33-40 and WRX on GPIO30 are driven by PIO0 (GPIOBASE 16) with DMA; DC, CSX,
//! RDX and RESX are plain outputs. The init sequence goes out by GPIO (slow, the nine bus pins
//! switched to SIO), then the pins go to the PIO for pixels. This is the bus code of
//! crates/ref_bringup_fw/src/screen.rs, which board 1 passed on 2026-12-24 (bringup.md section
//! 3: every pixel read back correct at 40 to 107 ns a byte). Settings from that bench run:
//! INVON (the IPS panel's true colours) and MADCTL 0x48 (BGR; portrait, upright for seat 1).
//!
//! [`Lcd::start`] initialises the panel, clears it and raises the backlight (PWM3 A, GPIO22).
//! Binds PIO0_IRQ_0.

extern crate alloc;

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use embassy_rp::bind_interrupts;
use embassy_rp::gpio::Output;
use embassy_rp::pac;
use embassy_rp::pac::io::vals::Gpio0ctrlFuncsel;
use embassy_rp::peripherals::{DMA_CH2, PIN_30, PIN_33, PIN_34, PIN_35, PIN_36, PIN_37, PIN_38, PIN_39, PIN_40, PIO0};
use embassy_rp::pio::{
    Common, Config as PioConfig, FifoJoin, InterruptHandler, Pin as PioPin, Pio, ShiftConfig, ShiftDirection,
    StateMachine,
};
use embassy_rp::pwm::{Config as PwmConfig, Pwm};
use embassy_rp::Peri;
use embassy_time::{Duration, Instant, Timer};
use fixed::types::extra::U8;
use fixed::FixedU32;
use pio::{Assembler, MovDestination, MovOperation, MovSource, OutDestination, SetDestination, SideSet};

bind_interrupts!(struct PioIrqs {
    PIO0_IRQ_0 => InterruptHandler<PIO0>;
});

pub const WIDTH: u16 = 320;
pub const HEIGHT: u16 = 480;

/// Microseconds spent on the bus since it was last read (`swap(0)`).
pub static BUS_US: AtomicU32 = AtomicU32::new(0);

pub(crate) fn now_us() -> u32 {
    Instant::now().as_micros() as u32
}

const WR_GPIO: usize = 30;
const D0_GPIO: usize = 33;
/// D0-D7 in SIO bank 1 (GPIO32-63): bits 1 to 8.
const DATA_MASK: u32 = 0xFF << (D0_GPIO - 32);
const WR_BIT: u32 = 1 << WR_GPIO;

/// PIO clock divider 1.75 (8.8 fixed point): the program's 4 cycles a byte make 46.7 ns a write
/// at 150 MHz, pinmap.md's 7-cycle figure; board 1 read back clean down to 40 ns.
const DIVIDER_BITS: u32 = 448;
/// MADCTL: MX and BGR (pinmap.md, Panel: portrait, not mirrored, upright for seat 1).
const MADCTL: u8 = 0x48;
/// Backlight duty, percent of PWM_TOP (bringup.md step 5's 80 %).
const BACKLIGHT_PCT: u32 = 80;
const PWM_TOP: u16 = 4095;

pub struct Lcd {
    sm: StateMachine<'static, PIO0, 0>,
    cfg: PioConfig<'static, PIO0>,
    dma: Peri<'static, DMA_CH2>,
    _common: Common<'static, PIO0>,
    _bus: [PioPin<'static, PIO0>; 9],
    dc: Output<'static>,
    /// Held low once the panel is up; the panel is the bus's only device.
    cs: Output<'static>,
    rd: Output<'static>,
    rst: Output<'static>,
    bl: Pwm<'static>,
}

pub(crate) type DataPins = (
    Peri<'static, PIN_33>,
    Peri<'static, PIN_34>,
    Peri<'static, PIN_35>,
    Peri<'static, PIN_36>,
    Peri<'static, PIN_37>,
    Peri<'static, PIN_38>,
    Peri<'static, PIN_39>,
    Peri<'static, PIN_40>,
);

impl Lcd {
    /// `dc`, `cs` and `rd` should start high and `rst` low (pinmap.md: drive WRX, RDX and CSX
    /// high before releasing RESX); `bl` at duty 0.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        pio: Peri<'static, PIO0>,
        dma: Peri<'static, DMA_CH2>,
        data: DataPins,
        wr: Peri<'static, PIN_30>,
        dc: Output<'static>,
        cs: Output<'static>,
        rd: Output<'static>,
        rst: Output<'static>,
        bl: Pwm<'static>,
    ) -> Self {
        let Pio { mut common, sm0: mut sm, .. } = Pio::new(pio, PioIrqs);
        // A preamble, run once each time the state machine is (re)configured: WRX and D0-D7 to
        // outputs, WRX high. The program sets its own pin directions because embassy-rp's
        // set_pins()/set_pin_dirs() write raw GPIO numbers into SET_BASE and ignore GPIOBASE,
        // which set_config() turns on here (every pin is GPIO16 or above, some above 31).
        // Then the loop: WRX high 2 cycles (the pull, also while waiting for data), low 2 cycles
        // (the out); the panel latches D0-D7 on WRX's rising edge.
        let mut a: Assembler<32> = Assembler::new_with_side_set(SideSet::new(false, 1, false));
        let mut wrap_target = a.label();
        let mut wrap_source = a.label();
        a.set_with_side_set(SetDestination::PINDIRS, 1, 1);
        a.mov_with_side_set(MovDestination::OSR, MovOperation::Invert, MovSource::NULL, 1);
        a.out_with_side_set(OutDestination::PINDIRS, 8, 1);
        a.bind(&mut wrap_target);
        a.pull_with_delay_and_side_set(false, true, 1, 1);
        a.out_with_delay_and_side_set(OutDestination::PINS, 8, 1, 0);
        a.bind(&mut wrap_source);
        let prog = a.assemble_with_wrap(wrap_source, wrap_target);
        let loaded = common.load_program(&prog);

        let (d0, d1, d2, d3, d4, d5, d6, d7) = data;
        let bus = [
            common.make_pio_pin(d0),
            common.make_pio_pin(d1),
            common.make_pio_pin(d2),
            common.make_pio_pin(d3),
            common.make_pio_pin(d4),
            common.make_pio_pin(d5),
            common.make_pio_pin(d6),
            common.make_pio_pin(d7),
            common.make_pio_pin(wr),
        ];
        let mut cfg = PioConfig::default();
        cfg.use_program(&loaded, &[&bus[8]]);
        cfg.set_out_pins(&[&bus[0], &bus[1], &bus[2], &bus[3], &bus[4], &bus[5], &bus[6], &bus[7]]);
        cfg.set_set_pins(&[&bus[8]]);
        cfg.clock_divider = FixedU32::<U8>::from_bits(DIVIDER_BITS);
        cfg.fifo_join = FifoJoin::TxOnly;
        cfg.shift_out = ShiftConfig { auto_fill: false, threshold: 32, direction: ShiftDirection::Right };
        sm.set_config(&cfg);

        let mut lcd = Self { sm, cfg, dma, _common: common, _bus: bus, dc, cs, rd, rst, bl };
        lcd.to_sio();
        lcd
    }

    // ---- bus by hand (SIO), for the init sequence ----------------------------------------

    /// Bus pins to SIO: WRX high, D0-D7 driven low, the state machine stopped.
    fn to_sio(&mut self) {
        self.sm.set_enable(false);
        pac::SIO.gpio_out(0).value_set().write_value(WR_BIT);
        pac::SIO.gpio_oe(0).value_set().write_value(WR_BIT);
        pac::SIO.gpio_out(1).value_clr().write_value(DATA_MASK);
        pac::SIO.gpio_oe(1).value_set().write_value(DATA_MASK);
        pac::IO_BANK0.gpio(WR_GPIO).ctrl().write(|w| w.set_funcsel(Gpio0ctrlFuncsel::SIOB_PROC_0 as u8));
        for g in D0_GPIO..D0_GPIO + 8 {
            pac::IO_BANK0.gpio(g).ctrl().write(|w| w.set_funcsel(Gpio0ctrlFuncsel::SIOB_PROC_0 as u8));
        }
    }

    /// Bus pins back to the PIO; set_config() jumps to the preamble, which sets the pin
    /// directions and WRX high before the first byte.
    fn to_pio(&mut self) {
        pac::IO_BANK0.gpio(WR_GPIO).ctrl().write(|w| w.set_funcsel(Gpio0ctrlFuncsel::PIO0_0 as u8));
        for g in D0_GPIO..D0_GPIO + 8 {
            pac::IO_BANK0.gpio(g).ctrl().write(|w| w.set_funcsel(Gpio0ctrlFuncsel::PIO0_0 as u8));
        }
        self.sm.clear_fifos();
        self.sm.restart();
        self.sm.set_config(&self.cfg);
        self.sm.set_enable(true);
    }

    fn bb_write(&mut self, byte: u8) {
        let v = (byte as u32) << (D0_GPIO - 32);
        pac::SIO.gpio_out(1).value_clr().write_value(DATA_MASK & !v);
        pac::SIO.gpio_out(1).value_set().write_value(v);
        pac::SIO.gpio_out(0).value_clr().write_value(WR_BIT);
        cortex_m::asm::delay(30);
        pac::SIO.gpio_out(0).value_set().write_value(WR_BIT);
        cortex_m::asm::delay(30);
    }

    fn bb_cmd(&mut self, cmd: u8, params: &[u8]) {
        self.cs.set_low();
        self.dc.set_low();
        self.bb_write(cmd);
        self.dc.set_high();
        for &b in params {
            self.bb_write(b);
        }
        self.cs.set_high();
    }

    /// A read command: the first byte read is a dummy (ILI9488 8080 reads), then `out.len()` bytes.
    fn bb_read(&mut self, cmd: u8, out: &mut [u8]) {
        self.cs.set_low();
        self.dc.set_low();
        self.bb_write(cmd);
        self.dc.set_high();
        pac::SIO.gpio_oe(1).value_clr().write_value(DATA_MASK);
        cortex_m::asm::delay(150);
        for i in 0..=out.len() {
            self.rd.set_low();
            cortex_m::asm::delay(150);
            let v = ((pac::SIO.gpio_in(1).read() & DATA_MASK) >> (D0_GPIO - 32)) as u8;
            self.rd.set_high();
            cortex_m::asm::delay(150);
            if i > 0 {
                out[i - 1] = v;
            }
        }
        pac::SIO.gpio_oe(1).value_set().write_value(DATA_MASK);
        self.cs.set_high();
    }

    async fn init(&mut self) {
        self.rd.set_high();
        self.cs.set_high();
        self.dc.set_high();
        self.rst.set_low();
        Timer::after(Duration::from_millis(20)).await;
        self.rst.set_high();
        Timer::after(Duration::from_millis(150)).await;

        let mut id = [0u8; 3];
        self.bb_read(0xD3, &mut id);
        if id == [0x00, 0x94, 0x88] {
            defmt::info!("ILI9488: ID 00 94 88");
        } else {
            defmt::warn!("ILI9488: ID {=[u8]:02x}, expected 00 94 88 (FPC in J3? JP4?)", id);
        }

        // The common ILI9488 power, frame and gamma settings (as Bodmer's TFT_eSPI
        // ILI9488_Init.h; the panel's datasheet gives none), COLMOD 0x55: two bytes a pixel.
        self.bb_cmd(0xE0, &[0x00, 0x03, 0x09, 0x08, 0x16, 0x0A, 0x3F, 0x78, 0x4C, 0x09, 0x0A, 0x08, 0x16, 0x1A, 0x0F]);
        self.bb_cmd(0xE1, &[0x00, 0x16, 0x19, 0x03, 0x0F, 0x05, 0x32, 0x45, 0x46, 0x04, 0x0E, 0x0D, 0x35, 0x37, 0x0F]);
        self.bb_cmd(0xC0, &[0x17, 0x15]); // power control 1
        self.bb_cmd(0xC1, &[0x41]); // power control 2
        self.bb_cmd(0xC5, &[0x00, 0x12, 0x80]); // VCOM
        self.bb_cmd(0x36, &[MADCTL]);
        self.bb_cmd(0x3A, &[0x55]);
        self.bb_cmd(0xB0, &[0x00]); // interface mode
        self.bb_cmd(0xB1, &[0xA0]); // frame rate
        self.bb_cmd(0xB4, &[0x02]); // inversion control
        self.bb_cmd(0xB6, &[0x02, 0x02, 0x3B]); // display function
        self.bb_cmd(0xE9, &[0x00]); // image function
        self.bb_cmd(0xF7, &[0xA9, 0x51, 0x2C, 0x82]); // adjust control 3
        self.bb_cmd(0x11, &[]); // sleep out
        Timer::after(Duration::from_millis(120)).await;
        self.bb_cmd(0x21, &[]); // INVON: this IPS panel's true colours
        self.bb_cmd(0x29, &[]); // display on
        Timer::after(Duration::from_millis(25)).await;
        self.to_pio();
        self.cs.set_low();
    }

    /// 0 to 100 percent; under about 18 the two halves can look unequal (pinmap.md, Backlight).
    pub fn set_backlight(&mut self, pct: u32) {
        let mut c = PwmConfig::default();
        c.top = PWM_TOP;
        c.compare_a = ((PWM_TOP as u32 + 1) * pct / 100).min(PWM_TOP as u32 + 1) as u16;
        self.bl.set_config(&c);
    }

    // ---- bus through the PIO -------------------------------------------------------------

    /// Wait until the state machine has sent everything: the FIFO empty, then two byte times.
    fn wait_idle(&mut self) {
        while !self.sm.tx().empty() {}
        cortex_m::asm::delay(300); // 2 us
    }

    async fn pio_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.sm.tx().wait_push(b as u32).await;
        }
    }

    async fn pio_cmd(&mut self, cmd: u8, params: &[u8]) {
        self.wait_idle();
        self.dc.set_low();
        self.pio_bytes(&[cmd]).await;
        self.wait_idle();
        self.dc.set_high();
        self.pio_bytes(params).await;
    }
}

impl Lcd {
    /// Set the column and row window and start a memory write (RAMWR). The panel is 320x480,
    /// portrait and upright for seat 1.
    pub async fn window(&mut self, x: u16, y: u16, w: u16, h: u16) {
        let t = now_us();
        let x1 = x + w - 1;
        let y1 = y + h - 1;
        self.pio_cmd(0x2A, &[(x >> 8) as u8, x as u8, (x1 >> 8) as u8, x1 as u8]).await; // CASET
        self.pio_cmd(0x2B, &[(y >> 8) as u8, y as u8, (y1 >> 8) as u8, y1 as u8]).await; // RASET
        self.pio_cmd(0x2C, &[]).await; // RAMWR
        self.wait_idle();
        BUS_US.fetch_add(now_us().wrapping_sub(t), Relaxed);
    }

    /// One DMA burst of pixel bytes, high byte first, into the open window.
    pub async fn dma_bytes(&mut self, bytes: &[u8]) {
        let t = now_us();
        self.sm.tx().dma_push(self.dma.reborrow(), bytes, false).await;
        BUS_US.fetch_add(now_us().wrapping_sub(t), Relaxed);
    }

    /// Fill a rectangle with one RGB565 colour.
    pub async fn fill_rect(&mut self, x: u16, y: u16, w: u16, h: u16, color: u16) {
        self.window(x, y, w, h).await;
        let row: alloc::vec::Vec<u8> = (0..w).flat_map(|_| color.to_be_bytes()).collect();
        for _ in 0..h {
            self.dma_bytes(&row).await;
        }
    }

    /// Bring the panel up, black, backlight on. Before anything else here, once.
    pub async fn start(&mut self) {
        self.init().await;
        self.fill_rect(0, 0, WIDTH, HEIGHT, 0x0000).await;
        self.set_backlight(BACKLIGHT_PCT);
        defmt::debug!("ILI9488 ready: 8080 PIO + DMA");
    }
}
