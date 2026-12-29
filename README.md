# bb_common

What every game on the two-player handheld shares (RP2350B, 320x480 panel, one Li-Po cell):

| Part | What it is |
|---|---|
| `hal/` | the `bb-hal` crate a game builds on |
| `bootloader/` | the first 64 KB of flash: starts the game, or USB update mode |
| `tools/` | load a game (`flash.sh`), talk to the board (`console.py`), make UF2s (`elf2uf2.py`) |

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
2. Depend on `bb-hal = { path = "../bb_common/hal" }`, `embassy-executor`, `embassy-sync`,
   `cortex-m-rt` and `defmt`, at the versions in `hal/Cargo.toml`. No build script or memory.x is
   needed; copy `[profile.release]` too.
3. Start from `hal/examples/hello.rs`.
4. `cargo build --release`, then `tools/flash.sh <the built file>`.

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
