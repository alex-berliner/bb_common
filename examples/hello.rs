//! A whole game: each seat's D-pad moves its own square, and the console repeats what you type.
//! `tools/flash.sh hello`

#![no_std]
#![no_main]

use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use battleboy_hal::keys::{Action, Key, KeyEvent};
use battleboy_hal::{lcd, usb};

static KEYS: Channel<CriticalSectionRawMutex, KeyEvent, 16> = Channel::new();

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = battleboy_hal::init();
    battleboy_hal::init_heap!(64 * 1024);
    let mut lcd = battleboy_hal::start(
        p,
        &spawner,
        battleboy_hal::Config {
            usb: usb::Config {
                manufacturer: "handheld",
                product: "Hello",
                link_url: None,
                console: true,
                on_line: usb::log_line,
            },
            on_key: |k| {
                let _ = KEYS.try_send(k);
            },
        },
    );
    lcd.start().await;

    const SIZE: u16 = 40;
    let mut at = [(140, 340), (140, 100)]; // seat 1 has the bottom of the screen
    let colors = [0xF800, 0x07FF];
    loop {
        for ((x, y), c) in at.into_iter().zip(colors) {
            lcd.fill_rect(x, y, SIZE, SIZE, c).await;
        }
        let KeyEvent { seat, key, action: Action::Press } = KEYS.receive().await else { continue };
        let i = seat as usize - 1;
        let (x, y) = at[i];
        // Seat 2 sits opposite, so its directions are turned round.
        let step = if seat == 1 { 20i16 } else { -20 };
        let (dx, dy) = match key {
            Key::Up => (0, -step),
            Key::Down => (0, step),
            Key::Left => (-step, 0),
            Key::Right => (step, 0),
            _ => continue,
        };
        lcd.fill_rect(x, y, SIZE, SIZE, 0).await;
        at[i] = (
            x.saturating_add_signed(dx).min(lcd::WIDTH - SIZE),
            y.saturating_add_signed(dy).min(lcd::HEIGHT - SIZE),
        );
    }
}
