#!/usr/bin/env bash
# Load an application onto the board over USB, over the boot loader already in its flash.
#   tools/flash.sh <elf>        a game's built image
#   tools/flash.sh <example>    build and load one of examples/
# The running game must have the console (it is sent :bl). Without one: hold seat 1's Select
# while the board powers up, then run this.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ELF="${1:?usage: tools/flash.sh <elf | example>}"
if [ ! -f "$ELF" ]; then
  (cd "$HERE/../hal" && cargo build --release --example "$ELF")
  ELF="$HERE/../hal/target/thumbv8m.main-none-eabihf/release/examples/$ELF"
fi
UF2="$(mktemp --suffix=.uf2)"
trap 'rm -f "$UF2"' EXIT
python3 "$HERE/elf2uf2.py" "$ELF" "$UF2"

DEV=/dev/disk/by-label/RP2350
[ -e "$DEV" ] || timeout 10 python3 "$HERE/console.py" 2 :bl >/dev/null 2>&1 || true
for _ in $(seq 40); do [ -e "$DEV" ] && break; sleep 0.5; done
[ -e "$DEV" ] || { echo "no RP2350 drive appeared" >&2; exit 1; }
sleep 1
MNT="$(findmnt -nro TARGET "$DEV" || true)"
if [ -z "$MNT" ]; then
  udisksctl mount --no-user-interaction -b "$DEV" >/dev/null
  MNT="$(findmnt -nro TARGET "$DEV")"
fi
[ -f "$MNT/INFO_UF2.TXT" ] || { echo "$MNT is not the board's drive" >&2; exit 1; }
cp "$UF2" "$MNT/"
sync
for _ in $(seq 40); do [ -e "$DEV" ] || break; sleep 0.25; done
echo "loaded $(basename "$ELF")"
