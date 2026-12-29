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
4. Copy `game-AGENTS.md` into it as `AGENTS.md`, with a `CLAUDE.md` that says `@AGENTS.md`, so any
   agent working on the game knows how to show it to people.
5. `../bb_common/tools/web.sh` to play it in a browser.
6. `cargo build --release`, then `tools/flash.sh <the built file>` to put it on the board.

## Test a game in a browser

**Agents: when someone asks to test, try, play or see a game, run this for them, in the game's
directory. Run it again after each change you make to the game.**

```
../bb_common/tools/web.sh
```

It builds the game, starts a local server if none is running, opens the page and returns. A page
that is already open reloads itself with the new build. If the build fails, the error is printed
and the page keeps the last build that worked. Nothing leaves this computer.

- In this repo it runs the `hello` example. `tools/web.sh DIR ...` runs the games in those directories.
- `tools/web.sh stop` stops the server. `NO_OPEN=1` only prints the address, for a machine with no
  screen. `HOST=0.0.0.0` lets a phone on the same network in. `OUT=dir` builds a static site.
- It needs Rust (rustup) and Python 3, and fetches the rest itself the first time.
- Near seat: WASD, Z X C V = A B X Y, Q select, E start. Far seat: arrows, `, . / M` = A B X Y,
  right Shift select, Enter start. The page's Console button is the board's console.
- Both seats' controls are upright and go by the page, so up is up on the screen for either. On the
  board the far player sits opposite, and their up is the other way.

The HAL has a second backend for wasm32 (`hal/src/web/`), so a game's own `main.rs` runs as it is.
It is not the chip: speed, memory limits, battery, power and crashes are only real on the board.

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

## Licence

MIT: see [LICENSE](LICENSE).
