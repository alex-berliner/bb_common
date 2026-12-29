#!/usr/bin/env bash
# Play a game in a browser on this computer, on the HAL's web backend.
#   tools/web.sh              the game in this directory (or its fw/): build it, serve it, open it
#   tools/web.sh DIR ...      these games instead; "hello" is the HAL's example
#   tools/web.sh stop         stop the server
# Run it again after a change: an open page reloads itself. It returns once the page is up; the
# server stays, and keeps every game built so far in its menu.
#   NO_OPEN=1        do not open a browser
#   HOST=0.0.0.0     let other devices on the network in (stop the server first if it is running)
#   OUT=dir          only build a static site there, to host anywhere
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET=wasm32-unknown-unknown
SITE="${OUT:-$HERE/web/target/site}"
case "${1:-}" in
  stop) exec python3 "$HERE/tools/web_server.py" stop "$SITE" ;;
  -h | --help) sed -n '2,/^set /{/^set /d;s/^# \?//p}' "$0"; exit 0 ;;
esac

GAMES=("$@")
if [ $# -eq 0 ]; then
  if [ "$PWD" = "$HERE" ]; then GAMES=(hello)
  elif [ -f fw/Cargo.toml ]; then GAMES=(fw)
  elif [ -f Cargo.toml ]; then GAMES=(.)
  else echo "no game here: run this in a game's directory, or name one" >&2; exit 1; fi
fi

# The tool must be the crate's version exactly. wasm-pack keeps copies; failing that, get our own.
WANT="$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' "$HERE/hal/Cargo.toml")"
OWN="$HERE/web/target/tools"
find_bindgen() {
  local b
  for b in "$(command -v wasm-bindgen || true)" "$OWN/bin/wasm-bindgen" "$HOME"/.cache/.wasm-pack/wasm-bindgen-*/wasm-bindgen; do
    if [ -x "$b" ] && [ "$("$b" --version)" = "wasm-bindgen $WANT" ]; then echo "$b"; return; fi
  done
}
BINDGEN="$(find_bindgen)"
if [ -z "$BINDGEN" ]; then
  echo "installing wasm-bindgen $WANT in $OWN (once, a minute or two)" >&2
  cargo install wasm-bindgen-cli --version "$WANT" --locked --root "$OWN" >&2
  BINDGEN="$(find_bindgen)"
fi

mkdir -p "$SITE/games"
cp "$HERE"/web/{index.html,style.css,emulator.js} "$SITE/"
NAMES=()
for g in "${GAMES[@]}"; do
  if [ -d "$g" ]; then
    [ -f "$g/Cargo.toml" ] || g="$g/fw"
    # In its own directory, for its toolchain file; the binary's path comes from cargo.
    WASM="$(cd "$g" && cargo build --release --target $TARGET --message-format=json-render-diagnostics |
      python3 -c 'import json,sys
for l in sys.stdin:
    m = json.loads(l)
    if m["reason"] == "compiler-artifact" and "bin" in m["target"]["kind"]:
        print(next(f for f in m["filenames"] if f.endswith(".wasm")))' | tail -1)"
    [ -n "$WASM" ] || { echo "$g builds no program" >&2; exit 1; }
    NAME="$(basename "$WASM" .wasm)"
  else
    (cd "$HERE/hal" && cargo build --release --target $TARGET --example "$g")
    NAME="$g"
    WASM="$HERE/hal/target/$TARGET/release/examples/$g.wasm"
  fi
  "$BINDGEN" --target web --no-typescript --remove-name-section --out-name game --out-dir "$SITE/games/$NAME" "$WASM"
  date +%s.%N > "$SITE/games/$NAME/build.txt" # last: open pages reload when it changes
  NAMES+=("$NAME")
done
(cd "$SITE/games" && python3 -c 'import json,pathlib
print(json.dumps(sorted(p.parent.name for p in pathlib.Path().glob("*/build.txt"))))' > ../games.json)
echo "built ${NAMES[*]}"
if [ -n "${OUT:-}" ]; then echo "in $SITE"; exit 0; fi
exec python3 "$HERE/tools/web_server.py" open "$SITE" "${NAMES[0]}"
