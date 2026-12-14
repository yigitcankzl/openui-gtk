"""Tests for gate.py (standard library only): python3 -I packaging/demo-live/gate/test_gate.py"""
import http.client
import json
import os
import sys
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate  # noqa: E402

KEY = "sk-gate-test-SECRET-7"


class Clock:
    def __init__(self, t=1_800_000_000.0):
        self.t = t

    def __call__(self):
        return self.t


def config(**over):
    env = {"GATE_ENABLED": "1", "GATE_UPSTREAM_BASE": "http://127.0.0.1:9/v1", "GATE_UPSTREAM_KEY": KEY,
           "GATE_MODEL": "the-model", "GATE_PER_IP_HOUR": "2", "GATE_PER_DAY": "3"}
    env.update(over)
    return gate.Config(env)


class LimitsTest(unittest.TestCase):
    def test_hour_per_ip_and_day_cap(self):
        clock = Clock()
        lim = gate.Limits(config(), now=clock)
        self.assertIsNone(lim.take("a"))
        self.assertIsNone(lim.take("a"))
        why = lim.take("a")
        self.assertIn("Hourly limit reached: 0 of 2", why)
        self.assertEqual(lim.status("a")["hourLeft"], 0)
        self.assertEqual(lim.status("a")["resetMinutes"], 61)
        self.assertIsNone(lim.take("b"))
        self.assertIn("Today's 3 live answers", lim.take("c"))
        clock.t += 3601  # the hour slides, the day does not
        self.assertEqual(lim.status("a")["hourLeft"], 2)
        self.assertIn("Today's 3", lim.take("a"))
        clock.t += 86400  # next UTC day
        self.assertIsNone(lim.take("a"))
        self.assertEqual(lim.status("a")["dayLeft"], 2)

    def test_state_file_keeps_the_day(self):
        path = os.path.join(os.environ.get("TMPDIR", "/tmp"), "openui-gate-test-%d.json" % os.getpid())
        try:
            clock = Clock()
            lim = gate.Limits(config(GATE_STATE=path), now=clock)
            lim.take("a")
            again = gate.Limits(config(GATE_STATE=path), now=clock)
            self.assertEqual(again.status("x")["dayLeft"], 2)
            self.assertEqual(again.status("a")["hourLeft"], 1)
        finally:
            for p in (path, path + ".tmp"):
                if os.path.exists(p):
                    os.remove(p)


class RequestTest(unittest.TestCase):
    def test_rewrites_and_caps(self):
        cfg = config(GATE_MAX_PROMPT="10", GATE_MAX_TOKENS="99")
        body, why = gate.check_request(cfg, json.dumps({
            "model": "other", "stream": False, "temperature": 9, "tools": ["x"],
            "messages": [{"role": "system", "content": "long system prompt " * 50}, {"role": "user", "content": "hi"}],
        }).encode())
        self.assertIsNone(why)
        b = json.loads(body)
        self.assertEqual((b["model"], b["stream"], b["max_tokens"], b["temperature"]), ("the-model", True, 99, 2.0))
        self.assertNotIn("tools", b)
        _, why = gate.check_request(cfg, json.dumps({"messages": [{"role": "user", "content": "x" * 11}]}).encode())
        self.assertIn("longer than 10", why)
        _, why = gate.check_request(config(GATE_MAX_BODY="5"), b"{\"messages\": []}")
        self.assertIn("larger than 5", why)
        _, why = gate.check_request(cfg, b"[]")
        self.assertIsNotNone(why)


class Upstream(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    seen = []

    def log_message(self, *a):
        pass

    def do_POST(self):
        n = int(self.headers["Content-Length"])
        Upstream.seen.append((self.headers.get("Authorization"), json.loads(self.rfile.read(n))))
        events = b"data: {\"choices\":[{\"delta\":{\"content\":\"root = \"}}]}\n\ndata: [DONE]\n\n"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(events)))
        self.end_headers()
        self.wfile.write(events)


def serve(handler):
    srv = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def call(port, method, path, body=None, headers=None):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    c.request(method, path, body=json.dumps(body) if body is not None else None, headers=headers or {})
    r = c.getresponse()
    data = r.read()
    c.close()
    return r.status, data, r


class EndToEndTest(unittest.TestCase):
    def test_slot_streams_through_the_gate_until_the_limit(self):
        up = serve(Upstream)
        cfg = config(GATE_UPSTREAM_BASE="http://127.0.0.1:%d/v1" % up.server_port, GATE_PER_IP_HOUR="1")
        g = gate.Gate(cfg, resolve=lambda n: "127.0.0.1" if n == "s1" else "10.0.0.9")
        srv = serve(gate.make_handler(g))
        port = srv.server_port
        req = {"model": "x", "messages": [{"role": "user", "content": "a card"}]}
        status, data, resp = call(port, "POST", "/v1/chat/completions", req, {"Authorization": "Bearer visitor"})
        self.assertEqual(status, 200)
        self.assertIn(b"[DONE]", data)
        self.assertEqual(resp.getheader("X-Quota-Hour-Left"), "0")
        auth, body = Upstream.seen[-1]
        self.assertEqual(auth, "Bearer " + KEY)
        self.assertEqual(body["model"], "the-model")
        status, data, _ = call(port, "POST", "/v1/chat/completions", req)
        self.assertEqual(status, 429)
        self.assertIn("Hourly limit reached", json.loads(data)["error"]["message"])
        self.assertNotIn(KEY.encode(), data)
        status, data, _ = call(port, "GET", "/v1/quota")
        q = json.loads(data)
        self.assertEqual((q["enabled"], q["hourLeft"], q["hourLimit"]), (True, 0, 1))
        # Public endpoints only answer the proxy; a slot cannot claim.
        self.assertEqual(call(port, "GET", "/api/quota")[0], 404)
        self.assertEqual(call(port, "POST", "/api/claim", {"slot": "s1"}, {"X-Real-IP": "1.2.3.4"})[0], 404)
        srv.shutdown()
        up.shutdown()

    def test_proxy_claims_a_slot_for_a_visitor(self):
        cfg = config()
        g = gate.Gate(cfg, resolve=lambda n: "127.0.0.1" if n == "caddy" else "10.0.0.9")
        srv = serve(gate.make_handler(g))
        port = srv.server_port
        self.assertEqual(call(port, "POST", "/api/claim", {"slot": "s2"}, {"X-Real-IP": "203.0.113.5"})[0], 200)
        self.assertEqual(g.visitor("s2"), "203.0.113.5")
        self.assertEqual(call(port, "POST", "/api/claim", {"slot": "s9"}, {"X-Real-IP": "1.1.1.1"})[0], 400)
        status, data, _ = call(port, "GET", "/api/quota")
        self.assertEqual(json.loads(data), {"enabled": True, "dayLeft": 3, "dayLimit": 3, "perVisitorHour": 2})
        # The proxy is not a slot: no model calls from it.
        self.assertEqual(call(port, "POST", "/v1/chat/completions", {"messages": []})[0], 404)
        srv.shutdown()

    def test_off_by_default(self):
        cfg = gate.Config({"GATE_UPSTREAM_BASE": "http://x/v1", "GATE_UPSTREAM_KEY": KEY, "GATE_MODEL": "m"})
        self.assertFalse(cfg.live())
        g = gate.Gate(cfg, resolve=lambda n: "127.0.0.1" if n == "s1" else "10.0.0.9")
        srv = serve(gate.make_handler(g))
        status, data, _ = call(srv.server_port, "POST", "/v1/chat/completions", {"messages": [{"role": "user", "content": "x"}]})
        self.assertEqual(status, 503)
        self.assertIn("switched off", json.loads(data)["error"]["message"])
        srv.shutdown()


if __name__ == "__main__":
    unittest.main(verbosity=2)
