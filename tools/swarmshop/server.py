"""A small shop to test browser helpers with, served to this machine only.

    python3 tools/swarmshop/server.py [PORT] [--log FILE] [--build NAME]

It prints its address. The first part of a path is a namespace, `/checkout/cart`,
with accounts, carts and orders of its own, so that helpers do not get in each
other's way; `/NAMESPACE/reset?seed=47` makes it new. With --build every page and
`/NAMESPACE/api/build` say which build is served. README.md has the rest.
"""
import hashlib
import html
import json
import random
import re
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

SEED = 47
USERS = ["ada", "grace", "linus", "margaret"]
KINDS = ["Lamp", "Chair", "Kettle", "Clock", "Radio", "Basket"]
LOOKS = ["Amber", "Birch", "Cobalt", "Dune", "Ember", "Fern", "Granite", "Hazel"]
ITEMS = 24
IN_CART = 12


def code_of(user):
    return f"{user}-code"


class Space:
    """What one namespace has. The same seed gives the same of everything."""

    def __init__(self, name, seed=SEED, double=False, delay=0, layout="fine"):
        self.name, self.seed, self.double, self.delay, self.layout = name, seed, double, delay, layout
        pick = random.Random(seed)
        looks = [f"{look} {kind}" for look in LOOKS for kind in KINDS]
        names = pick.sample(looks, ITEMS)
        self.catalog = [{"sku": f"SKU-{100 + n}", "name": name, "price": pick.randrange(5, 120)} for n, name in enumerate(names)]
        self.carts = {user: pick.sample(range(ITEMS), IN_CART) for user in USERS}
        self.orders = {user: [] for user in USERS}
        self.signed = {}

    def sign_in(self, user):
        # As good as a random one for a test, and the same each time.
        token = hashlib.sha256(f"{self.name}/{self.seed}/{user}/{len(self.signed)}".encode()).hexdigest()[:24]
        self.signed[token] = user
        return token

    def order(self, user, key):
        """An order of what is in the cart. The same `key` is the same order, but
        for a shop with the mistake that a test is to find."""
        orders = self.orders[user]
        if not self.double and any(order["key"] == key for order in orders):
            return
        orders.append({"key": key, "items": len(self.carts[user])})

    def told(self):
        return {"namespace": self.name, "seed": self.seed, "double": self.double, "delay": self.delay, "layout": self.layout}


STYLE = """<meta charset=utf-8><meta name=viewport content="width=device-width, initial-scale=1">
<style>body{font:16px system-ui;margin:0;padding:12px}header,footer{display:flex;gap:12px;flex-wrap:wrap;align-items:center;padding:8px 0}
button,input{font:inherit;padding:8px 12px}li{padding:10px 0;border-bottom:1px solid #ddd}ul{list-style:none;padding:0}
.broken{overflow-x:hidden}.broken footer{width:1100px;flex-wrap:nowrap;justify-content:space-between}</style>"""
SCRIPT = """const $ = (id) => document.getElementById(id);
const size = () => { $('size').textContent = `page ${innerWidth} x ${innerHeight} px`; };
addEventListener('DOMContentLoaded', size);
addEventListener('resize', size);
const ask = (path, body) => fetch(BASE + 'api/' + path, body === undefined ? {} : {method: 'POST', body: JSON.stringify(body)}).then((r) => r.json());"""
SHOP = """<h1>Shop</h1><label>Search <input id=q aria-label=Search placeholder="Name or SKU"></label> <button id=clear>Clear</button>
<p id=count>Loading</p><ul id=list></ul><script>
let last = 0;
const show = async () => {
  const mine = ++last, found = await ask('search?q=' + encodeURIComponent($('q').value));
  if (mine !== last) return;
  $('count').textContent = `${found.length} of ${ITEMS} items`;
  $('list').replaceChildren(...found.map((item) => Object.assign(document.createElement('li'), {textContent: `${item.sku}  ${item.name}  ${item.price} €`})));
};
$('q').oninput = show;
$('clear').onclick = () => { $('q').value = ''; show(); };
show();
</script>"""
LOGIN = """<h1>Sign in</h1><label>User <input id=user aria-label=User autocomplete=off></label>
<label>Access code <input id=code aria-label="Access code" autocomplete=off></label> <button id=go>Sign in</button><p id=said></p><script>
$('go').onclick = async () => {
  const got = await ask('login', {user: $('user').value, code: $('code').value});
  if (got.user) location = BASE + 'account'; else $('said').textContent = got.error;
};
</script>"""
FORM = """<h1>Sign in</h1><form method=post action="BASEform"><label>User <input name=user aria-label=User autocomplete=off></label>
<label>Password <input name=code type=password aria-label=Password></label> <button>Sign in</button></form>"""
CHECKOUT = """<h1>Checkout</h1><p>IN_CART items for USER</p><button id=place>Place order</button><p id=said>No order placed yet</p><script>
const key = 'KEY';
let sent = 0;
$('place').onclick = async () => {
  sent += 1;
  $('said').textContent = 'Placing the order';
  await ask('orders', {key});
  sent -= 1;
  if (!sent) $('said').textContent = 'Order placed';
};
</script>"""


class Shop(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    spaces, lock, log, keys, build = {}, threading.Lock(), None, 0, None

    def do_POST(self):
        self.answer(self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode())

    def do_GET(self):
        self.answer(None)

    def answer(self, sent):
        at = urlsplit(self.path)
        given = {key: values[-1] for key, values in parse_qs(at.query).items()}
        found = re.fullmatch(r"/([a-z0-9_-]{1,64})/(.*)", at.path)
        if not found:
            return self.say(404, {"error": "a path is /NAMESPACE/PAGE"})
        name, page = found.groups()
        began = time.time()
        with self.lock:
            space = self.spaces.setdefault(name, Space(name))
            user = space.signed.get(self.cookie())
        if page not in ("reset", "slow"):
            time.sleep(min(float(given.get("delay", space.delay)), 60_000) / 1000)
        with self.lock:
            code, body, more = self.page(space, page, given, sent, user)
        self.say(code, body, more)
        if self.log:
            line = {"at": round(began, 3), "ms": round((time.time() - began) * 1000), "namespace": name, "user": user, "method": self.command, "page": page, "code": code}
            with self.lock:
                self.log.write(json.dumps(line) + "\n")
                self.log.flush()

    def page(self, space, page, given, sent, user):
        """The status, what is answered, and headers. Called with the lock."""
        base = f"/{space.name}/"
        if page == "reset":
            seed = int(given.get("seed", SEED))
            fresh = Space(space.name, seed, given.get("double") == "1", int(given.get("delay", 0)), given.get("layout", "fine"))
            self.spaces[space.name] = fresh
            return 200, fresh.told(), []
        if page == "slow":
            space.delay = int(given.get("delay", 0))
            return 200, space.told(), []
        if page in ("api/login", "form") and sent is not None:
            told = json.loads(sent) if page == "api/login" else {key: values[-1] for key, values in parse_qs(sent).items()}
            who = str(told.get("user", ""))
            if who not in USERS or told.get("code") != code_of(who):
                return (200, {"error": "Wrong user or access code"}, []) if page == "api/login" else (303, "", [("Location", base + "login?form=1")])
            cookie = [("Set-Cookie", f"shop={space.sign_in(who)}; Path=/; HttpOnly; SameSite=Lax")]
            return (200, {"user": who}, cookie) if page == "api/login" else (303, "", cookie + [("Location", base + "account")])
        if page == "api/build":
            return 200, {"build": self.build}, []
        if page == "api/me":
            return 200, {"user": user}, []
        if page == "api/search":
            q = given.get("q", "").strip().lower()
            return 200, [item for item in space.catalog if q in item["name"].lower() or q in item["sku"].lower()], []
        if page == "api/orders":
            if not user:
                return 401, {"error": "Sign in first"}, []
            if sent is not None:
                space.order(user, str(json.loads(sent).get("key")))
            return 200, {"user": user, "count": len(space.orders[user])}, []
        if page == "":
            return self.html(space, user, "Shop", SHOP.replace("${ITEMS}", str(ITEMS)))
        if page == "login":
            return self.html(space, user, "Sign in", FORM.replace("BASE", base) if given.get("form") == "1" else LOGIN)
        if page not in ("account", "cart", "checkout", "orders"):
            return 404, {"error": "no such page"}, []
        if not user:
            return self.html(space, user, "Sign in first", f"<h1>Sign in first</h1><p><a href={base}login>Sign in</a></p>")
        cart = [space.catalog[n] for n in space.carts[user]]
        if page == "account":
            return self.html(space, user, "Account", f"<h1>Account of {user}</h1><p>{user}@shop.test</p>")
        if page == "orders":
            count = len(space.orders[user])
            return self.html(space, user, "Orders", f"<h1>Orders</h1><p>order_count = {count}</p>")
        if page == "checkout":
            Shop.keys += 1
            return self.html(space, user, "Checkout", CHECKOUT.replace("IN_CART", str(len(cart))).replace("USER", user).replace("KEY", f"order-{Shop.keys}"))
        rows = "".join(f"<li>{item['sku']}  {html.escape(item['name'])}  {item['price']} €</li>" for item in cart)
        footer = f"<footer><b>Total {sum(item['price'] for item in cart)} €</b><button id=go onclick=\"location='{base}checkout'\">Checkout</button></footer>"
        return self.html(space, user, "Cart", f"<h1>Cart</h1><ul>{rows}</ul>{footer}", "broken" if space.layout == "broken" else "")

    def html(self, space, user, title, body, kind=""):
        base = f"/{space.name}/"
        links = "".join(f"<a href={base}{page}>{name}</a>" for page, name in [("", "Shop"), ("cart", "Cart"), ("orders", "Orders"), ("login", "Log in")])
        who = f"Signed in as {user}" if user else "Signed out"
        build = f"<small id=build>build {html.escape(self.build)}</small>" if self.build else ""
        script = f"<script>const BASE = '{base}';\n{SCRIPT}</script>"
        return 200, f"<!doctype html><html lang=en><title>{title}</title>{STYLE}{script}<body class='{kind}'><header>{links}<span id=who>{who}</span><small id=size></small>{build}</header>{body}", []

    def cookie(self):
        kept = dict(part.strip().split("=", 1) for part in self.headers.get("Cookie", "").split(";") if "=" in part)
        return kept.get("shop")

    def say(self, code, body, more=()):
        kind = "text/html; charset=utf-8" if isinstance(body, str) else "application/json"
        data = (body if isinstance(body, str) else json.dumps(body, ensure_ascii=False)).encode()
        try:
            self.send_response(code)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            for name, value in more:
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(data)
        except OSError:
            # Who asked is gone.
            self.close_connection = True

    def log_message(self, *_):
        pass


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, *_):
        pass


def main(words):
    if "--log" in words:
        at = words.index("--log")
        Shop.log = open(words[at + 1], "a", encoding="utf-8")
        del words[at : at + 2]
    if "--build" in words:
        at = words.index("--build")
        Shop.build = words[at + 1]
        del words[at : at + 2]
    server = Server(("127.0.0.1", int(words[0]) if words else 0), Shop)
    print(f"http://127.0.0.1:{server.server_address[1]}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except KeyboardInterrupt:
        pass
