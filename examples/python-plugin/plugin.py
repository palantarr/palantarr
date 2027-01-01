"""A palantarr plugin in Python, with nothing but the standard library.

A demo: a calendar marking the first of each month. It serves the contract
(docs/developing/plugins/contract.md) and does what the Rust SDK's runtime
would: registers and keeps registered, and answers only its server.

    PALANTARR_SERVER_URL=http://palantarr-server:8081 python plugin.py

Environment: PORT (8080), PALANTARR_SERVER_URL (unset: serves without
registering), PALANTARR_ADVERTISE_URL (where the server reaches it),
PALANTARR_PLUGIN_TOKEN (its own, derived for its id: palantarr-server plugin-token <id>).
"""

import datetime
import json
import os
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HEARTBEAT = 30
MEDIA_TYPE = "event"

MANIFEST = {
    "id": "demo-python",
    "name": "Python (demo)",
    "version": "0.1.0",
    "api_version": "v1",
    "media_types": [{"id": MEDIA_TYPE, "name": "Events (demo)"}],
    "offers": [{"capability": "calendar"}],
}


def calendar(query):
    """The first of each month between `start` and `end`."""
    start = datetime.date.fromisoformat(query["start"])
    end = datetime.date.fromisoformat(query["end"])
    day, entries = start.replace(day=1), []
    while day <= end:
        if day >= start:
            entries.append({
                "id": day.isoformat(),
                "media_type": MEDIA_TYPE,
                "title": day.strftime("%B %Y"),
                "label": "Month begins (demo)",
                "at": f"{day.isoformat()}T00:00:00Z",
                "all_day": True,
            })
        day = (day.replace(day=28) + datetime.timedelta(days=4)).replace(day=1)
    return entries


SERVICES = {"calendar": calendar}


class Registration:
    """Its key, once its server has given one."""

    def __init__(self):
        self.key = None

    def register(self, server, url, token):
        body = {"url": url}
        if self.key:
            body["key"] = self.key
        req = urllib.request.Request(
            f"{server}/api/v1/plugins", data=json.dumps(body).encode(), method="POST",
            headers={"Content-Type": "application/json"})
        if token:
            req.add_header("Authorization", f"Bearer {token}")
        with urllib.request.urlopen(req, timeout=10) as r:
            self.key = json.load(r)["key"]

    def keep(self, server, url, token):
        """Every heartbeat; after a failure, again in a second, doubling."""
        wait = None
        while True:
            try:
                self.register(server, url, token)
                wait = HEARTBEAT
            except (urllib.error.URLError, OSError, ValueError, KeyError):
                wait = 1 if wait in (None, HEARTBEAT) else min(wait * 2, HEARTBEAT)
            time.sleep(wait)


def handler(registration):
    class Handler(BaseHTTPRequestHandler):
        def answer(self, status, body):
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def from_the_server(self):
            if self.path in ("/v1/manifest", "/healthz") or registration.key is None:
                return True
            if self.headers.get("X-Palantarr-Key") == registration.key:
                return True
            self.answer(401, {"error": "only the server this plugin is registered with may call it"})
            return False

        def do_GET(self):
            if not self.from_the_server():
                return
            if self.path == "/healthz":
                self.answer(200, "ok")
            elif self.path == "/v1/manifest":
                self.answer(200, MANIFEST)
            else:
                self.answer(404, {"error": f"no {self.path}"})

        def do_POST(self):
            # Read before any answer: a connection closed on an unread body
            # can lose the answer.
            body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            if not self.from_the_server():
                return
            prefix = "/v1/capabilities/"
            service = SERVICES.get(self.path[len(prefix):]) if self.path.startswith(prefix) else None
            if service is None:
                self.answer(404, {"error": f"not offered: {self.path}"})
                return
            try:
                payload = json.loads(body or b"{}")
                self.answer(200, service(payload))
            except (ValueError, KeyError, TypeError) as e:
                self.answer(400, {"error": f"bad payload: {e}"})

        def log_message(self, *args):
            pass

    return Handler


def serve(port, server=None, advertise=None, token=None):
    """Serves on `port` (0: any); registers with `server` if given."""
    registration = Registration()
    httpd = ThreadingHTTPServer(("0.0.0.0", port), handler(registration))
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    if server:
        url = advertise or f"http://127.0.0.1:{httpd.server_address[1]}"
        threading.Thread(target=registration.keep, args=(server, url, token), daemon=True).start()
    return httpd, registration


if __name__ == "__main__":
    serve(int(os.environ.get("PORT", "8080")), os.environ.get("PALANTARR_SERVER_URL"),
          os.environ.get("PALANTARR_ADVERTISE_URL"), os.environ.get("PALANTARR_PLUGIN_TOKEN"))
    threading.Event().wait()
