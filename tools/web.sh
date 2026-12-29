#!/usr/bin/env bash
# Run games in a browser, on the HAL's web backend.
#   tools/web.sh hello ../bb_disorder/fw ...    build them and serve the page on localhost
#   OUT=dir tools/web.sh ...                    build a static site there instead, to host anywhere
# PORT (7900) and HOST (127.0.0.1; 0.0.0.0 lets a phone on the network in) change where it serves.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || { sed -n '2,5s/^# \?//p' "$0" >&2; exit 1; }
TARGET=wasm32-unknown-unknown
SITE="${OUT:-$HERE/web/target/site}"

# The tool must be the crate's version exactly; wasm-pack keeps copies of it.
WANT="$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' "$HERE/hal/Cargo.toml")"
BINDGEN=
for b in "$(command -v wasm-bindgen || true)" "$HOME"/.cache/.wasm-pack/wasm-bindgen-*/wasm-bindgen; do
  if [ -x "$b" ] && [ "$("$b" --version)" = "wasm-bindgen $WANT" ]; then BINDGEN="$b"; break; fi
done
[ -n "$BINDGEN" ] || { echo "needs: cargo install wasm-bindgen-cli --version $WANT" >&2; exit 1; }

mkdir -p "$SITE/games"
cp "$HERE"/web/{index.html,style.css,emulator.js} "$SITE/"
NAMES=()
for g in "$@"; do
  if [ -d "$g" ]; then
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
  NAMES+=("$NAME")
done
python3 -c 'import json,sys; print(json.dumps(sys.argv[1:]))' "${NAMES[@]}" > "$SITE/games.json"
echo "built ${NAMES[*]} in $SITE"
[ -z "${OUT:-}" ] || exit 0

exec python3 - "$SITE" "${HOST:-127.0.0.1}" "${PORT:-7900}" <<'PY'
import functools, http.server, sys
site, host, port = sys.argv[1], sys.argv[2], int(sys.argv[3])

class Fresh(http.server.SimpleHTTPRequestHandler):
    """Never cached: a reload always shows the last build."""
    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()
    def log_message(self, *args):
        pass

server = http.server.ThreadingHTTPServer((host, port), functools.partial(Fresh, directory=site))
print(f"http://{'localhost' if host == '127.0.0.1' else host}:{port}  (Ctrl-C stops)", flush=True)
try:
    server.serve_forever()
except KeyboardInterrupt:
    pass
PY
