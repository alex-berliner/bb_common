# battleboy_hal

Board support for the two-player handheld (RP2350B, 320x480 panel, one Li-Po cell). A game
brings its rules and its drawing; this crate brings the rest:

| Module | What it does |
|---|---|
| `power` | keeps the board on, `:on` / `:off`, the 2.5 s Start hold |
| `battery` | cell voltage, charger state, turns off a flat cell, `:batt` |
| `usb` | the console, `log_line`, and an optional line link to a web page |
| `keys` | press, hold and release of all 20 buttons |
| `lcd`, `tiles` | the panel and its backlight; `tiles` sends only what changed |
| `crash`, `heap` | crash messages that survive a restart, a freeze detector, the allocator |

Not here yet: sound (no game has used the speaker) and a battery percentage (`battery::millivolts`
is the raw voltage).

## Try it

```
tools/flash.sh hello               # examples/hello.rs: a whole game, two squares and a console
tools/console.py 3 :help :batt     # talk to the board
```

## Start a game

1. `cargo new` a crate beside this repo and copy `.cargo/config.toml` and `rust-toolchain.toml` into it.
2. Depend on `battleboy-hal = { path = "../battleboy_hal" }`, `embassy-executor`, `embassy-sync`,
   `cortex-m-rt` and `defmt`, at the versions in this Cargo.toml. No build script or memory.x is
   needed; copy `[profile.release]` too.
3. Start from `examples/hello.rs`.
4. `cargo build --release`, then `tools/flash.sh <the built file>`.

## Console commands every game gets

`:help` `:off` `:on` `:batt` `:charge on|off` `:panic` `:panic clear` `:usblog` `:freeze` `:reset` `:bl`

Every other line goes to the game's `on_line`. If the game hangs for 5 s the board restarts and
`:panic` gives the address it was stuck at: `addr2line -e <elf> <PC>` names the line. On the cell
alone it may turn off instead of restarting.

## Where the rest is

The board's schematic, pin map and boot loader are in the mega_blastoise repo
(`hardware/ref_design`, `crates/ref_bootloader`). Games are linked at 0x10010000, above the boot
loader; `elf2uf2.py` refuses to write over it.
