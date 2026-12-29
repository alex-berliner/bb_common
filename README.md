# bb_common

What every game on the two-player handheld shares (RP2350B, 320x480 panel, one Li-Po cell):

| Part | What it is |
|---|---|
| `hal/` | the `bb-hal` crate a game builds on |
| `bootloader/` | the first 64 KB of flash: starts the game, or USB update mode |
| `web/` | the page that runs a game in a browser |
| `tools/` | load a game (`flash.sh`), run it in a browser (`web.sh`), talk to the board (`console.py`), make UF2s (`elf2uf2.py`) |

## The HAL

A game brings its rules and its drawing; `hal/` brings the rest:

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
tools/flash.sh hello               # hal/examples/hello.rs: a whole game, two squares and a console
tools/console.py 3 :help :batt     # talk to the board
```

## Start a game

1. `cargo new` a crate beside this repo and copy `hal/.cargo/config.toml` and `rust-toolchain.toml` into it.
2. Depend on `bb-hal = { path = "../bb_common/hal" }` and on `embassy-executor`, `embassy-sync` and
   `embassy-time` as `hal/Cargo.toml` does, with `cortex-m-rt`, `defmt` and `arch-cortex-m` in its
   `target_os = "none"` table, and `arch-wasm` and `wasm-bindgen` in its wasm32 one. No build script
   or memory.x is needed; copy `[profile.release]` too.
3. Start from `hal/examples/hello.rs`, with its `#![cfg_attr(target_os = "none", no_std)]`.
4. `cargo build --release`, then `tools/flash.sh <the built file>`.

## In a browser

```
tools/web.sh hello ../bb_disorder/fw           # build, and serve on http://localhost:7900
OUT=site tools/web.sh hello ../bb_disorder/fw  # a static site instead, to host anywhere
```

The HAL has a second backend for wasm32 (`hal/src/web/`), so a game's own `main.rs` runs as it is:
the panel is a canvas, the page's buttons and the keyboard are the button pins, and the console is
the USB console. It is not the chip: speed, memory limits, battery, power and crashes are only
real on the board. A game made before this needs the two `target` tables and the
`#![cfg_attr(...)]` line below. It also needs wasm-bindgen's command-line tool, at the version
`web.sh` names.

## Console commands every game gets

`:help` `:off` `:on` `:batt` `:charge on|off` `:panic` `:panic clear` `:usblog` `:freeze` `:reset` `:bl`

Every other line goes to the game's `on_line`. If the game hangs for 5 s the board restarts and
`:panic` gives the address it was stuck at: `addr2line -e <elf> <PC>` names the line. On the cell
alone it may turn off instead of restarting.

## Flash layout

| Address | What |
|---|---|
| 0x10000000, 64 KB | the boot loader |
| 0x10010000 to the end of 16 MB | the game (`hal/memory.x`, which a game gets by linking the HAL) |

One game at a time: loading one replaces the last. Nothing is reserved for saves yet.

The schematic and pin map are in the mega_blastoise repo (`hardware/ref_design`).
