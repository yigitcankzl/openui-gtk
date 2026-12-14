#!/usr/bin/env python3
"""Live-model gate for the hosted openui-gtk demo (packaging/demo-live/README.md).

The Workbench slots have no internet and no key. They send OpenAI-compatible
`/v1/chat/completions` requests to this gate, which holds the key and enforces:

- a per-visitor allowance: GATE_PER_IP_HOUR answers per visitor IP in any 60 minutes;
- a global daily cap: GATE_PER_DAY answers per UTC day for everyone;
- size caps: the request body (GATE_MAX_BODY bytes), the visitor's prompt text
  (GATE_MAX_PROMPT characters) and the answer (max_tokens = GATE_MAX_TOKENS).

The model is always GATE_MODEL and the reply always streams. Over a limit the gate answers 429
with an OpenAI-style error whose message says what is left; the Workbench shows it and offers
the recorded answers. Off unless GATE_ENABLED=1.

Who is calling is decided by the network, never by a header a visitor controls: a request from
a slot container (its address resolves from the slot's service name, s1, s2, s3) is that slot.
The visitor's IP comes from Caddy: the slot page posts /api/claim when it connects, Caddy
forwards it with X-Real-IP, and the gate accepts that header only from the caddy container.

Endpoints:
  POST /v1/chat/completions   slots only
  GET  /v1/quota              slots only: the current visitor's allowance
  GET  /api/quota             public (through Caddy): enabled, today's answers left
  POST /api/claim             Caddy only: {"slot": "s1"} binds the slot to X-Real-IP

Counters live in memory and in GATE_STATE (a JSON file on a volume), so a restart keeps the day.
The key is read from the environment and never logged or echoed.

Standard library only (Python >= 3.10).
"""
import http.client
import json
import os
import socket
import ssl
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def env_int(env, name, default):
    try:
        return int(env.get(name, default))
    except ValueError:
        return default


class Config:
    def __init__(self, env=os.environ):
        self.enabled = env.get("GATE_ENABLED", "0") == "1"
        self.upstream = env.get("GATE_UPSTREAM_BASE", "").rstrip("/")
        self.key = env.get("GATE_UPSTREAM_KEY", "")
        self.model = env.get("GATE_MODEL", "")
        self.per_ip_hour = env_int(env, "GATE_PER_IP_HOUR", 5)
        self.per_day = env_int(env, "GATE_PER_DAY", 200)
        self.max_body = env_int(env, "GATE_MAX_BODY", 160 * 1024)
        self.max_prompt = env_int(env, "GATE_MAX_PROMPT", 1200)
        self.max_tokens = env_int(env, "GATE_MAX_TOKENS", 4000)
        self.slots = [s for s in env.get("GATE_SLOTS", "s1,s2,s3").split(",") if s]
        self.proxy_host = env.get("GATE_PROXY_HOST", "caddy")
        self.state = env.get("GATE_STATE", "")
        self.port = env_int(env, "GATE_PORT", 8088)

    def live(self):
        return self.enabled and bool(self.upstream and self.key and self.model)


class Limits:
    """Per-IP sliding hour and a global UTC-day counter. Thread-safe."""

    def __init__(self, cfg, now=time.time):
        self.cfg = cfg
        self.now = now
        self.lock = threading.Lock()
        self.hits = {}  # ip -> [timestamps]
        self.day = time.strftime("%Y-%m-%d", time.gmtime(now()))
        self.day_count = 0
        self.load()

    def load(self):
        if not self.cfg.state:
            return
        try:
            with open(self.cfg.state, encoding="utf-8") as f:
                s = json.load(f)
            if s.get("day") == self.day:
                self.day_count = int(s.get("count", 0))
            self.hits = {k: [float(t) for t in v] for k, v in s.get("hits", {}).items()}
        except (OSError, ValueError):
            pass

    def save(self):
        if not self.cfg.state:
            return
        tmp = self.cfg.state + ".tmp"
        try:
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump({"day": self.day, "count": self.day_count, "hits": self.hits}, f)
            os.replace(tmp, self.cfg.state)
        except OSError:
            pass

    def _roll(self, t):
        day = time.strftime("%Y-%m-%d", time.gmtime(t))
        if day != self.day:
            self.day, self.day_count = day, 0
        for ip in list(self.hits):
            self.hits[ip] = [x for x in self.hits[ip] if t - x < 3600]
            if not self.hits[ip]:
                del self.hits[ip]

    def status(self, ip):
        with self.lock:
            t = self.now()
            self._roll(t)
            used = self.hits.get(ip, [])
            hour_left = max(0, self.cfg.per_ip_hour - len(used))
            reset = 0
            if hour_left == 0 and used:
                reset = int((min(used) + 3600 - t) // 60) + 1
            return {
                "enabled": self.cfg.live(),
                "hourLeft": hour_left,
                "hourLimit": self.cfg.per_ip_hour,
                "dayLeft": max(0, self.cfg.per_day - self.day_count),
                "dayLimit": self.cfg.per_day,
                "resetMinutes": reset,
            }

    def take(self, ip):
        """Counts one answer for `ip`; returns None, or why it is refused."""
        with self.lock:
            t = self.now()
            self._roll(t)
            used = self.hits.setdefault(ip, [])
            if self.day_count >= self.cfg.per_day:
                return "Today's %d live answers for everyone are used up. Recorded answers are in Recordings." % self.cfg.per_day
            if len(used) >= self.cfg.per_ip_hour:
                mins = int((min(used) + 3600 - t) // 60) + 1
                return ("Hourly limit reached: 0 of %d live answers left for you. More in %d min; "
                        "recorded answers are in Recordings." % (self.cfg.per_ip_hour, mins))
            used.append(t)
            self.day_count += 1
            self.save()
            return None


def check_request(cfg, raw):
    """Validates and rewrites a chat request. Returns (body bytes, None) or (None, error)."""
    if len(raw) > cfg.max_body:
        return None, "The request is larger than %d bytes." % cfg.max_body
    try:
        req = json.loads(raw)
    except ValueError:
        return None, "The request is not JSON."
    if not isinstance(req, dict):
        return None, "The request is not a JSON object."
    msgs = req.get("messages")
    if not isinstance(msgs, list) or not msgs:
        return None, "The request has no messages."
    prompt = 0
    clean = []
    for m in msgs:
        if not isinstance(m, dict) or m.get("role") not in ("system", "user", "assistant") \
                or not isinstance(m.get("content"), str):
            return None, "Messages must be {role, content} with text content."
        if m["role"] != "system":
            prompt += len(m["content"])
        clean.append({"role": m["role"], "content": m["content"]})
    if prompt > cfg.max_prompt:
        return None, "The prompt is longer than %d characters." % cfg.max_prompt
    body = {"model": cfg.model, "stream": True, "messages": clean, "max_tokens": cfg.max_tokens}
    if isinstance(req.get("temperature"), (int, float)):
        body["temperature"] = max(0.0, min(2.0, float(req["temperature"])))
    return json.dumps(body).encode(), None


class Gate:
    def __init__(self, cfg, resolve=socket.gethostbyname):
        self.cfg = cfg
        self.limits = Limits(cfg)
        self.resolve = resolve
        self.claims = {}  # slot -> visitor ip
        self.names = {}  # ip -> service name
        self.names_at = 0.0

    def who(self, addr):
        """The docker service name of a peer address (slots and the proxy), refreshed every 30 s."""
        if time.time() - self.names_at > 30 or addr not in self.names:
            names = {}
            for n in self.cfg.slots + [self.cfg.proxy_host]:
                try:
                    names[self.resolve(n)] = n
                except OSError:
                    pass
            self.names, self.names_at = names, time.time()
        return self.names.get(addr)

    def visitor(self, slot):
        return self.claims.get(slot) or "slot:" + slot


def make_handler(gate):
    cfg = gate.cfg

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        server_version = "openui-gate"
        sys_version = ""

        def log_message(self, fmt, *args):  # no request lines (they hold visitor IPs)
            pass

        def send_json(self, status, obj, extra=None):
            data = json.dumps(obj).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            for k, v in (extra or {}).items():
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(data)

        def error(self, status, message, kind="invalid_request"):
            self.send_json(status, {"error": {"message": message, "type": kind}})

        def body(self):
            n = int(self.headers.get("Content-Length") or 0)
            if n > cfg.max_body:
                return None
            return self.rfile.read(n)

        def do_GET(self):
            caller = gate.who(self.client_address[0])
            path = urllib.parse.urlparse(self.path).path
            if path == "/v1/quota" and caller in cfg.slots:
                return self.send_json(200, gate.limits.status(gate.visitor(caller)))
            if path == "/api/quota" and caller == cfg.proxy_host:
                s = gate.limits.status("-")
                return self.send_json(200, {"enabled": s["enabled"], "dayLeft": s["dayLeft"], "dayLimit": s["dayLimit"],
                                            "perVisitorHour": cfg.per_ip_hour})
            self.error(404, "not found")

        def do_POST(self):
            caller = gate.who(self.client_address[0])
            path = urllib.parse.urlparse(self.path).path
            raw = self.body()
            if raw is None:
                return self.error(413, "The request is larger than %d bytes." % cfg.max_body)
            if path == "/api/claim" and caller == cfg.proxy_host:
                try:
                    claim = json.loads(raw or b"{}")
                    slot = claim.get("slot") if isinstance(claim, dict) else None
                except ValueError:
                    slot = None
                ip = (self.headers.get("X-Real-IP") or "").strip()
                if slot not in cfg.slots or not ip:
                    return self.error(400, "bad claim")
                gate.claims[slot] = ip
                return self.send_json(200, {"ok": True})
            if path != "/v1/chat/completions" or caller not in cfg.slots:
                return self.error(404, "not found")
            if not cfg.live():
                return self.error(503, "The live model is switched off on this demo. Recorded answers are in Recordings.",
                                  "unavailable")
            body, why = check_request(cfg, raw)
            if why:
                return self.error(400, why)
            visitor = gate.visitor(caller)
            refused = gate.limits.take(visitor)
            if refused:
                return self.error(429, refused, "rate_limit")
            self.forward(body, gate.limits.status(visitor))

        def forward(self, body, left):
            u = urllib.parse.urlparse(cfg.upstream)
            conn_cls = http.client.HTTPSConnection if u.scheme == "https" else http.client.HTTPConnection
            kw = {"context": ssl.create_default_context()} if u.scheme == "https" else {}
            try:
                conn = conn_cls(u.hostname, u.port, timeout=60, **kw)
                conn.request("POST", u.path + "/chat/completions", body=body, headers={
                    "Authorization": "Bearer " + cfg.key,
                    "Content-Type": "application/json",
                    "Accept": "text/event-stream",
                })
                resp = conn.getresponse()
            except (OSError, http.client.HTTPException) as e:
                return self.error(502, "The model endpoint could not be reached (%s)." % type(e).__name__, "upstream")
            if resp.status != 200:
                detail = resp.read(4096).decode("utf-8", "replace").replace(cfg.key, "[redacted]")
                try:
                    detail = json.loads(detail)["error"]["message"]
                except (ValueError, KeyError, TypeError):
                    detail = detail[:300]
                return self.error(502, "The model endpoint answered %d: %s" % (resp.status, detail), "upstream")
            self.send_response(200)
            self.send_header("Content-Type", resp.getheader("Content-Type", "text/event-stream"))
            self.send_header("Cache-Control", "no-store")
            self.send_header("Transfer-Encoding", "chunked")
            self.send_header("X-Quota-Hour-Left", str(left["hourLeft"]))
            self.send_header("X-Quota-Day-Left", str(left["dayLeft"]))
            self.end_headers()
            try:
                while True:
                    chunk = resp.read1(8192)
                    if not chunk:
                        break
                    self.wfile.write(b"%x\r\n%s\r\n" % (len(chunk), chunk))
                    self.wfile.flush()
                self.wfile.write(b"0\r\n\r\n")
            except OSError:
                pass
            finally:
                conn.close()

    return Handler


def main():
    cfg = Config()
    gate = Gate(cfg)
    srv = ThreadingHTTPServer(("0.0.0.0", cfg.port), make_handler(gate))
    srv.daemon_threads = True
    print("openui gate on :%d, live %s, %d per visitor per hour, %d per day"
          % (cfg.port, "on" if cfg.live() else "off", cfg.per_ip_hour, cfg.per_day), file=sys.stderr, flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
