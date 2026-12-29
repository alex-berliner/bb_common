# bb_common

What BattleBoy games share. README.md has the details.

- **Someone wants to test, try, play or see a game:** run `../bb_common/tools/web.sh` in the game's
  directory (here, `tools/web.sh` runs the example). It builds the game and opens it in their
  browser. Do not only tell them the command.
- **After changing a game or the HAL:** run it again. The open page reloads itself.
- **Someone wants it on the device:** `cargo build --release`, then `tools/flash.sh <the built file>`.
  This replaces the game on the board.
- A change to `hal/` must build for both: `cargo build --release --example hello`, and
  `tools/web.sh hello`.
