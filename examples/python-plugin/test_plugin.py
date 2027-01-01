"""The plugin's own tests; CI also holds it to the contract with
palantarr-conformance."""

import json
import threading
import time
import unittest
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import plugin


def call(url, path, body=None, key=None):
    req = urllib.request.Request(url + path, data=None if body is None else json.dumps(body).encode(),
                                 method="GET" if body is None else "POST")
    if key:
        req.add_header("X-Palantarr-Key", key)
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            return r.status, json.load(r)
    except urllib.error.HTTPError as e:
        return e.code, json.load(e)


class Calendar(unittest.TestCase):
    def test_the_first_of_each_month_in_range(self):
        entries = plugin.calendar({"start": "2026-01-15", "end": "2026-04-01"})
        self.assertEqual([e["id"] for e in entries], ["2026-02-01", "2026-03-01", "2026-04-01"])
        self.assertEqual(entries[0]["title"], "February 2026")
        self.assertTrue(entries[0]["label"].endswith("(demo)"))


class Serving(unittest.TestCase):
    def setUp(self):
        self.httpd, _ = plugin.serve(0)
        self.url = f"http://127.0.0.1:{self.httpd.server_address[1]}"

    def tearDown(self):
        self.httpd.shutdown()
        self.httpd.server_close()

    def test_a_bad_payload_is_an_error_that_says_why(self):
        status, body = call(self.url, "/v1/capabilities/calendar", {"start": "soon"})
        self.assertEqual(status, 400)
        self.assertIn("error", body)

    def test_a_service_it_does_not_offer_is_not_found(self):
        status, body = call(self.url, "/v1/capabilities/library", {})
        self.assertEqual(status, 404)
        self.assertIn("error", body)


class Registering(unittest.TestCase):
    def test_it_registers_and_then_answers_only_its_server(self):
        registered = threading.Event()

        class Server(BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers["Content-Length"]))
                data = json.dumps({"key": "k1", "settings_version": 0}).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                registered.set()

            def log_message(self, *args):
                pass

        server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        httpd, registration = plugin.serve(0, f"http://127.0.0.1:{server.server_address[1]}")
        url = f"http://127.0.0.1:{httpd.server_address[1]}"
        try:
            self.assertTrue(registered.wait(5))
            for _ in range(50):
                if registration.key:
                    break
                time.sleep(0.1)
            self.assertEqual(call(url, "/v1/capabilities/calendar", {})[0], 401)
            # A refusal is heard however much was sent with the call: a body
            # left unread cuts the connection before it is.
            large = {"start": "x" * 5_000_000}
            self.assertEqual(call(url, "/v1/capabilities/calendar", large)[0], 401)
            self.assertEqual(call(url, "/v1/capabilities/library", large, "k1")[0], 404)
            status, _ = call(url, "/v1/capabilities/calendar", {"start": "2026-01-01", "end": "2026-01-31"}, "k1")
            self.assertEqual(status, 200)
            self.assertEqual(call(url, "/v1/manifest")[0], 200)
        finally:
            for s in (httpd, server):
                s.shutdown()
                s.server_close()


if __name__ == "__main__":
    unittest.main()
