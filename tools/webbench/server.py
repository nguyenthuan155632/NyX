"""The pages of the bench, served to this machine only.

Everything the server answers, the pages themselves included, comes
`?delay=MS` late; a page hands its own delay on to all it asks for. A page says
that it is done by showing its final text, which ends in "(done)": `run.py`
names that text for each case. Run alone, this serves the pages for a look by
hand:

    python3 tools/webbench/server.py 8790
"""
import http.server
import re
import socket
import sys
import time
from urllib.parse import parse_qs, urlsplit

# What the pages share. `get` asks for something as late as the page came.
COMMON = """
const query = new URLSearchParams(location.search);
const delay = Number(query.get('delay') || 0);
const late = (path) => path + (path.includes('?') ? '&' : '?') + 'delay=' + delay;
const get = (path, more) => fetch(late(path), more).then((r) => r.text());
const $ = (id) => document.getElementById(id);
const add = (text, to = document.body, kind = 'p') => {
  const el = document.createElement(kind);
  el.textContent = text;
  to.append(el);
  return el;
};
const after = (ms) => new Promise((done) => setTimeout(done, ms));
const click = (what) => addEventListener('DOMContentLoaded', () => { $('go').onclick = what; });
if (document.hidden) document.title += ' (hidden)';
"""

GO = "<p>A page with a button.</p><button id=go>Go</button>"
ROWS = "<style>article{height:180px;border-bottom:1px solid}</style>"
TICKS = "setInterval(() => { $('t').textContent = new Date().toISOString() }, 40);"
# Asks again every second, and each answer takes longer than that: something is
# always on its way that nobody's step began.
POLLS = "const ask = () => fetch('/text?delay=' + (delay + 1300)); ask(); setInterval(ask, 1000);"
# The button is in order when the page is opened, gets in a state in which it
# cannot be pressed at `ready - 800`, and is in order again at `ready`, which is
# a time of the clock. A press meanwhile is told.
READY = """<p>A page with a button.</p><div id=box style="position:relative;width:200px;height:60px">
<button id=go style="position:absolute;left:0;top:0;width:120px;height:40px">Go</button></div>
<script>
const ready = Number(query.get('ready') || 0);
let hindered = false;
const hinder = (on, off) => {
  setTimeout(() => { hindered = true; on() }, Math.max(ready - 800 - Date.now(), 0));
  if (!query.has('never')) setTimeout(() => { hindered = false; off() }, Math.max(ready - Date.now(), 0));
};
click(() => add(hindered ? 'Pressed too soon' : 'Pressed in time (done)'));
addEventListener('DOMContentLoaded', () => { HOW });
</script>"""
COVER = """const c = document.createElement('div'); c.textContent = 'A banner'; c.id = 'banner';
c.style.cssText = 'position:absolute;left:0;top:0;width:200px;height:60px;background:#ccc';
hinder(() => $('box').append(c), () => c.remove());"""
DISABLE = "hinder(() => { $('go').disabled = true }, () => { $('go').disabled = false });"
MOVE = """let way; hinder(
() => { way = $('go').animate([{ left: '0px' }, { left: '500px' }], { duration: 700, iterations: Infinity, direction: 'alternate' }) },
() => way.cancel());"""

FEED = """let n = 0, got = 1, busy = false;
const more = () => { for (let i = 0; i < 20; i++) add('post ' + ++n + (n === 80 ? ' (done)' : '.'), $('m'), 'article') };"""

PAGES = {
    "still": "<p>Nothing moves here (done)</p>",
    "timers": "<ul id=list></ul><script>let n = 0; const t = setInterval(() => { add('row ' + ++n, $('list'), 'li');"
              "if (n === 15) { clearInterval(t); add('All 15 rows (done)') } }, 100)</script>",
    "fetch": "<p>Shell</p><script>get('/text').then(() => add('The answer (done)'))</script>",
    "chain": "<p>Shell</p><script>(async () => { for (const n of [1, 2, 3]) { await get('/text');"
             "add('part ' + n + (n === 3 ? ' (done)' : '')) } })()</script>",
    "script": "<p>Shell</p><script>const s = document.createElement('script'); s.src = late('/late.js'); document.head.append(s)</script>",
    "pictures": "<p>A text with pictures (done)</p><script>for (let i = 0; i < 4; i++) {"
                "const p = new Image(40, 40); p.src = late('/picture?slow&n=' + i); document.body.append(p) }</script>",
    "events": "<p>A text with an event stream (done)</p><script>new EventSource(late('/at/events'))</script>",
    "events-fetch": "<p>A text with a stream read by a script (done)</p><script>"
                    "fetch(late('/at/events')).then(async (r) => { const b = r.body.getReader(); for (;;) await b.read() })</script>",
    "events-button": GO + "<script>new EventSource(late('/at/events')); click(async () => { await get('/text'); add('Shown (done)') })</script>",
    "long-poll": "<p>Waiting for news.</p><script>get('/at/poll').then(() => add('News came (done)'))</script>",
    "long-poll-button": GO + "<script>get('/at/poll'); click(() => add('Shown at once (done)'))</script>",
    "polling": f"<p>A text that looks for news (done)</p><script>{POLLS}</script>",
    "polling-button": GO + f"<script>{POLLS} click(() => add('Shown at once (done)'))</script>",
    "polling-fetch": GO + f"<script>{POLLS} click(async () => {{ await get('/text'); add('Fetched (done)') }})</script>",
    "polling-feed": ROWS + f"<main id=m></main><script>{POLLS}{FEED} n = 60; more()</script>",
    "redirect": "<p>One moment</p><script>addEventListener('load', () => setTimeout(() => location.replace(late('/landing')), 50))</script>",
    "landing": "<p>You are there now (done)</p>",
    "splash": "<script>setTimeout(() => add('The page itself (done)'), 900)</script>",
    "splash-fetch": "<script>get('/text').then(() => after(400)).then(() => add('The page itself (done)'))</script>",
    "clock": f"<p>A text with a clock (done)</p><p id=t></p><script>{TICKS}</script>",
    "clock-fetch": f"<p id=t></p><script>{TICKS} get('/text').then(() => add('The answer (done)'))</script>",
    "button-now": GO + "<script>click(() => add('Shown at once (done)'))</script>",
    "button-fetch": GO + "<script>click(async () => { const p = add('Loading…'); await get('/text'); p.textContent = 'It is loaded (done)' })</script>",
    "button-chain": GO + "<script>click(async () => { await get('/text'); await get('/text'); add('It is loaded (done)') })</script>",
    # The page is at work for a while before it asks the server.
    "button-busy": GO + "<script>click(() => { setTimeout(() => { const end = Date.now() + 250; while (Date.now() < end);"
                        "get('/text').then(() => add('It is loaded (done)')) }) })</script>",
    "button-timer": GO + "<script>click(() => setTimeout(() => add('It is loaded (done)'), 700))</script>",
    "button-link": "<p>A page with a link.</p><a id=go href='#'>Next</a>"
                   "<script>addEventListener('DOMContentLoaded', () => { $('go').href = late('/chain') })</script>",
    "abort": GO + "<script>click(async () => { const a = new AbortController();"
                  "get('/text', { signal: a.signal }).catch(() => {}); await after(20); a.abort(); add('Cancelled (done)') })</script>",
    "abort-again": GO + "<script>click(async () => { const a = new AbortController();"
                        "get('/text', { signal: a.signal }).catch(() => {}); await after(20); a.abort();"
                        "await get('/text'); add('Found it (done)') })</script>",
    # As a page does that sets itself up twice, and gives up the first try.
    "abort-open": "<p>A page that starts twice.</p><script>(async () => { const a = new AbortController();"
                  "get('/text', { signal: a.signal }).catch(() => {}); await after(20); a.abort();"
                  "await get('/text'); add('Found it (done)') })()</script>",
    "after-load": "<p>Shell</p><script>addEventListener('load', () => setTimeout(() =>"
                  "get('/text').then(() => add('The answer (done)')), 0))</script>",
    "select": "<p>A page with a list.</p><select id=go><option>One<option>Two</select><script>addEventListener('DOMContentLoaded', () => {"
              "$('go').onchange = async () => { await get('/text'); add('Two is loaded (done)') } })</script>",
    "typed": "<p>A page with a field.</p><input id=go placeholder=Name><script>addEventListener('DOMContentLoaded', () => {"
             "$('go').oninput = () => add('Hello ' + $('go').value + ' (done)') })</script>",
    "feed": ROWS + f"<main id=m></main><script>{FEED} addEventListener('scroll', async () => {{"
            "if (busy || got > 3 || innerHeight + scrollY < document.documentElement.scrollHeight - 400) return;"
            "busy = true; await get('/text'); got++; more(); busy = false }); more()</script>",
    # As the feed, but takes away at its start what it adds at its end.
    "virtual": ROWS + f"<style>#m{{height:70vh;overflow:auto}}</style><main id=m></main><script>{FEED} const m = $('m');"
               "const goes = () => { more(); while (m.children.length > 30) { const h = m.firstChild.offsetHeight; m.firstChild.remove(); m.scrollBy(0, -h) } };"
               "m.addEventListener('scroll', async () => { if (busy || got > 3 || m.clientHeight + m.scrollTop < m.scrollHeight - 400) return;"
               "busy = true; await get('/text'); got++; goes(); busy = false }); more()</script>",
    "covered": READY.replace("HOW", COVER),
    "disabled": READY.replace("HOW", DISABLE),
    "moving": READY.replace("HOW", MOVE),
    # Known limits: see README.md.
    "limit-spinner": GO + "<script>click(() => { const p = add('Loading…'); setTimeout(() => { p.textContent = 'It is loaded (done)' }, 700) })</script>",
    "limit-feed": ROWS + f"<main id=m></main><script>{FEED} let timer = 0; addEventListener('scroll', () => {{ clearTimeout(timer);"
                  "timer = setTimeout(async () => { if (got > 3 || innerHeight + scrollY < document.documentElement.scrollHeight - 400) return;"
                  "got++; await get('/text'); more() }, 700) }); more()</script>",
    "limit-abort": GO + f"<script>{POLLS} click(async () => {{ const a = new AbortController();"
                   "get('/at/poll', { signal: a.signal }).catch(() => {}); await after(20); a.abort(); add('Cancelled (done)') })</script>",
}

PICTURE = b'<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" fill="teal"/></svg>'
POLL = 14  # Seconds until the server has news: longer than any step waits.
SLOW = 2  # Seconds a picture takes on top of the delay.
PROMPT = {"after-load"}  # Pages that come at once, though what they ask for is late.


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def give(self, body, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        url = urlsplit(self.path)
        name = url.path.strip("/")
        delay = re.fullmatch(r"\d{1,5}", parse_qs(url.query).get("delay", ["0"])[0])
        try:
            time.sleep(int(delay[0]) / 1000 if delay and name not in PROMPT else 0)
            if name in PAGES:
                page = f"<!doctype html><meta charset=utf-8><title>{name}</title><body><script>{COMMON}</script>{PAGES[name]}"
                self.give(page.encode(), "text/html")
            elif name == "text":
                self.give(b"text", "text/plain")
            elif name == "late.js":
                self.give("add('The script ran (done)')".encode(), "text/javascript")
            elif name == "picture":
                time.sleep(SLOW)
                self.give(PICTURE, "image/svg+xml")
            elif name == "at/poll":
                time.sleep(POLL)
                self.give(b"news", "text/plain")
            elif name == "at/events":
                self.events()
            else:
                self.send_error(404)
        except OSError:
            self.close_connection = True

    def events(self):
        self.close_connection = True
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        while True:
            self.wfile.write(b"data: tick\n\n")
            self.wfile.flush()
            time.sleep(1)


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 64
    address_family = socket.AF_INET

    def handle_error(self, *_):
        pass


def serve(port=0):
    return Server(("127.0.0.1", port), Handler)


if __name__ == "__main__":
    with serve(int(sys.argv[1]) if len(sys.argv) > 1 else 8790) as server:
        print(f"http://localhost:{server.server_port}/still?delay=300  ({', '.join(PAGES)})", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
