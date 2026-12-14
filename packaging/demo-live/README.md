# Live model on the hosted demo (off by default)

The hosted demo (`openui-gtk-demo/`, three browser-streamed Workbench slots behind Caddy) runs
offline: Gallery and Recordings only. This folder adds an optional live model without giving
the slots a key or internet access:

```
browser --HTTPS--> caddy --> s1 | s2 | s3   (Workbench, internal network only)
                     |            |
                     |  /api/*    |  /v1/chat/completions, /v1/quota
                     +----> gate <+
                             |
                             +--HTTPS--> model API (the key lives only here)
```

- **gate** (`gate/gate.py`, Python standard library, 96 MB, read-only, non-root) holds the key
  and enforces the limits:
  - **per visitor:** `GATE_PER_IP_HOUR` answers (default 5) per visitor IP in any 60 minutes;
  - **global:** `GATE_PER_DAY` answers (default 200) per UTC day for everyone;
  - **size:** request body 160 KB, visitor prompt `GATE_MAX_PROMPT` characters (default 1,200),
    answer `max_tokens` `GATE_MAX_TOKENS` (default 4,000); the model is always the gate's
    and the reply always streams.
  Counters survive restarts (`gate_state` volume). Off unless `GATE_ENABLED=1`.
- **Who is who.** The gate tells slots from the proxy by their container addresses (Docker
  DNS), never by a header. The slot page posts `/api/claim` when the viewer connects; Caddy
  adds `X-Real-IP` and the gate accepts that header only from Caddy, so a slot's answers count
  against its current visitor's IP.
- **What the visitor sees.** The Workbench's Live tab shows "Live answers left: 4 of 5 this
  hour for you, 183 of 200 today for everyone." (`OPENUI_QUOTA_URL`). At the limit it shows
  the gate's reason and an **Open recorded answers** button that opens Recordings on the live
  recordings of the same model. The landing page shows today's allowance when the gate is on.

Tests: `python3 -I packaging/demo-live/gate/test_gate.py` (limits, caps, slot/proxy identity,
streaming pass-through, off by default) and the `workbench_gtk` suite (quota line, 429, the
recorded-answers button, no further model call at the limit).

## Files

| File | Goes to (on the host, `~/openui-gtk-demo/`) |
| --- | --- |
| `gate/Dockerfile`, `gate/gate.py` | `gate/` |
| `docker-compose.live.yml` | next to `docker-compose.yml` |
| `overlay/Caddyfile.live` | `Caddyfile.live` (the base `Caddyfile` stays for the offline stack) |
| `overlay/slot/index.html` | `slot/index.html` (claims the slot on connect; harmless without the gate) |
| `overlay/site/index.html` | `site/index.html` (shows the allowance when the gate is on) |
| `overlay/Dockerfile` | `Dockerfile` (`OPENUI_PKG` set to the 0.2.0 tarball) |
| `make-gate-env.sh` | run locally; writes `gate.env` (key, mode 600, never committed) |

## Apply (the parent session; nothing here touches the server)

```bash
# 1. Locally: the 0.2.0 package and the gate files into the demo bundle.
DEMO=~/Desktop/hackathon/burnthechat/openui-gtk-demo
REPO=~/Desktop/hackathon/burnthechat/openui-gtk
cp $REPO/dist/openui-gtk-0.2.0-linux-x86_64.tar.gz $DEMO/
(cd $DEMO && sha256sum openui-gtk-0.2.0-linux-x86_64.tar.gz > openui-gtk.sha256)
mkdir -p $DEMO/gate && cp $REPO/packaging/demo-live/gate/{Dockerfile,gate.py} $DEMO/gate/
cp $REPO/packaging/demo-live/docker-compose.live.yml $DEMO/
cp $REPO/packaging/demo-live/overlay/Caddyfile.live $DEMO/Caddyfile.live
cp $REPO/packaging/demo-live/overlay/slot/index.html $DEMO/slot/index.html
cp $REPO/packaging/demo-live/overlay/site/index.html $DEMO/site/index.html
cp $REPO/packaging/demo-live/overlay/Dockerfile $DEMO/Dockerfile
sh $REPO/packaging/demo-live/make-gate-env.sh ~/Desktop/hackathon/burnthechat/application/.env $DEMO/gate.env

# 2. Copy to the host (same as the first deploy) and rebuild, still offline (gate off).
rsync -a --exclude .env --exclude 'openui-gtk-0.1.0-*' $DEMO/ ubuntu@HOST:~/openui-gtk-demo/   # keeps the host's .env (DEMO_SITE)
ssh ubuntu@HOST 'cd ~/openui-gtk-demo && rm -f openui-gtk-0.1.0-linux-x86_64.tar.gz \
  && sha256sum -c openui-gtk.sha256 \
  && sudo docker compose -f docker-compose.yml -f docker-compose.live.yml build \
  && sudo docker compose -f docker-compose.yml -f docker-compose.live.yml up -d'

# 3. Only if the owner decides to switch the live model on (limits can be changed here too):
ssh ubuntu@HOST 'cd ~/openui-gtk-demo && printf "GATE_ENABLED=1\nGATE_MODEL_LABEL=%s\nGATE_PER_IP_HOUR=5\nGATE_PER_DAY=200\n" qwen3-next-80b-instruct | sudo tee -a .env >/dev/null \
  && sudo docker compose -f docker-compose.yml -f docker-compose.live.yml up -d'
#    Off again: set GATE_ENABLED=0 and GATE_MODEL_LABEL= in .env and run the same `up -d`.

# 4. Check: the landing page lists the allowance; /api/quota answers {"enabled": true, ...}.
curl -s https://openui-gtk.yigitcankzl.dev/api/quota
```

`GATE_MODEL_LABEL` is what the Workbench shows and records as the model id; set it to the
gate's `GATE_MODEL`. With the label empty the Live tab stays off even if the gate runs.

Tear down as before (`docker compose ... down -v --rmi all`), then delete `gate.env`.
