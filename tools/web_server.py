#!/usr/bin/env python3
"""The local server behind web.sh.
  web_server.py open <site> <game>   start it if it is not running, and show the game
  web_server.py stop <site>
  web_server.py run <site> <port>    be it
A page keeps /events open, so the server knows which games are on screen and tells them when
they have been rebuilt."""
import collections
import functools
import http.server
import json
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import threading
import time
import urllib.parse
import urllib.request

PORTS = range(int(os.environ.get("PORT", 7900)), int(os.environ.get("PORT", 7900)) + 10)
HOST = os.environ.get("HOST", "127.0.0.1")
watching = collections.Counter()
lock = threading.Lock()


class Handler(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-store")  # a reload always shows the last build
        super().end_headers()

    def log_message(self, *args):
        pass

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        if url.path == "/status":
            with lock:
                body = json.dumps({"site": self.directory, "pid": os.getpid(), "watching": dict(+watching)})
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(body.encode())
        elif url.path == "/events":
            self.events(urllib.parse.parse_qs(url.query).get("game", [""])[0])
        else:
            super().do_GET()

    def events(self, game):
        games = pathlib.Path(self.directory, "games")
        if game not in {p.name for p in games.iterdir()}:
            return self.send_error(404)
        stamp = games / game / "build.txt"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        with lock:
            watching[game] += 1
        try:
            while True:
                # Sent every time: a write is also how a closed page is noticed.
                self.wfile.write(f"data: {stamp.read_text().strip()}\n\n".encode())
                time.sleep(0.5)
        except OSError:
            pass
        finally:
            with lock:
                watching[game] -= 1


def status(port):
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/status", timeout=1) as r:
            return json.load(r)
    except (OSError, ValueError):
        return None


def running(site):
    for port in PORTS:
        s = status(port)
        if isinstance(s, dict) and s.get("site") == site:
            return port, s
    return None


def start(site):
    log = open(pathlib.Path(site).parent / "server.log", "w")
    for port in PORTS:
        child = subprocess.Popen([sys.executable, __file__, "run", site, str(port)], stdin=subprocess.DEVNULL,
                                 stdout=log, stderr=log, start_new_session=True)
        while child.poll() is None:
            s = status(port)
            if s and s.get("pid") == child.pid:
                return port, s
            time.sleep(0.05)
        # It ended at once: something else has the port. Try the next.
    sys.exit(f"could not start the server; see {log.name}")


def show(url):
    opener = {"darwin": "open"}.get(sys.platform, "xdg-open")
    screen = sys.platform == "darwin" or os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")
    if os.environ.get("NO_OPEN") or not screen or not shutil.which(opener):
        return False
    subprocess.Popen([opener, url], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                     start_new_session=True)
    return True


def main():
    what, site = sys.argv[1], str(pathlib.Path(sys.argv[2]).resolve())
    if what == "run":
        # Not to share a port with another server that happens to listen there.
        http.server.ThreadingHTTPServer.allow_reuse_port = False
        http.server.ThreadingHTTPServer((HOST, int(sys.argv[3])), functools.partial(Handler, directory=site)).serve_forever()
    elif what == "stop":
        found = running(site)
        if found:
            os.kill(found[1]["pid"], signal.SIGTERM)
        print("stopped" if found else "not running")
    else:
        game = sys.argv[3]
        port, now = running(site) or start(site)
        url = f"http://localhost:{port}/?game={urllib.parse.quote(game)}"
        if now["watching"].get(game):
            print(f"{url} is open already and reloads itself")
        else:
            print(f"{url} {'opened in the browser' if show(url) else 'is ready: open it in a browser'}")


main()
