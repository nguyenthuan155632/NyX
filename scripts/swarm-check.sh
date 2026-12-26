#!/bin/sh
# Checks sessions of Browser Swarm in the real app: docs/browser-swarm.md.
#
#   scripts/bundle.sh                       first, it runs target/NyX.app
#   scripts/swarm-check.sh DIR              all of it, a minute
#   NYX_SWARM_KEEP=1 scripts/swarm-check.sh DIR   leave the app open at the end
#
# A second NyX starts with DIR/h as its home, so its lock, socket, session and
# settings are there, and as a copy with another bundle identifier, so what
# WebKit keeps is apart too. The NyX you work in is not asked anything. A
# window opens; leave it alone until it is gone. DIR is to be new, or one of an
# earlier check, and to have a short path: a socket's may be 103 characters long.
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 1 ] || { sed -n '2,14p' "$0"; exit 2; }
[ -x target/NyX.app/Contents/MacOS/nyx ] || { echo "no target/NyX.app: run scripts/bundle.sh first"; exit 2; }
mkdir -p "$1"
dir=$(cd "$1" && pwd -P)
# What is in it is deleted: not anything of somebody's.
[ -e "$dir/.swarm-check" ] || [ -z "$(ls -A "$dir")" ] || { echo "$dir is not empty"; exit 2; }
: > "$dir/.swarm-check"
home="$dir/h"
state="$home/Library/Application Support/Nyx"
[ "$(printf %s "$state/nyx.sock" | wc -c)" -le 103 ] || { echo "$dir is too long a path for a socket"; exit 2; }
# The NyX this may be typed in is not to be touched.
unset NYX_BIN NYX_PANE NYX_SOCKET NYX_WEB_SESSION ZDOTDIR
id=dev.nyx.swarmcheck
rm -rf "$home" "$dir/NyX.app" "$dir/out" "$dir/panes"
mkdir -p "$home" "$dir/out" "$dir/panes"
cp -R target/NyX.app "$dir/NyX.app"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $id" "$dir/NyX.app/Contents/Info.plist"
codesign --force --deep -s - "$dir/NyX.app" 2>/dev/null
nyx="$dir/NyX.app/Contents/MacOS/nyx"
# Each shell of that NyX says how its page is reached, and its number.
cat > "$home/.zshrc" <<EOF
printf 'pane=%s\nsocket="%s"\nshell=%s\n' "\$NYX_PANE" "\$NYX_SOCKET" "\$\$" > "$dir/panes/.new.\$\$"
mv "$dir/panes/.new.\$\$" "$dir/panes/\${NYX_PANE#*:}"
EOF
cp "$home/.zshrc" "$home/.bashrc"
cp "$home/.zshrc" "$home/.bash_profile"

# Pages to test. Every one has a button, which is e1, that counts its clicks.
cat > "$dir/serve.py" <<'EOF'
import json, secrets, sys, threading, time, urllib.parse as u
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
LIVE = """<p id=o>nothing yet</p><script>let t=0,f=0,s=performance.now();setInterval(()=>t++,50);
(function n(){f++;requestAnimationFrame(n)})();setInterval(()=>{let ms=performance.now()-s;
o.textContent=`${document.visibilityState} ticks ${Math.round(t*1000/ms)} frames ${Math.round(f*1000/ms)} width ${innerWidth}`},250)</script>"""
# A shop with accounts: who is signed in is a cookie; one cart is kept in the page,
# and one here for each account. FORM is a plain form, SIGN sends the same from a
# script.
FORM = """<!doctype html><title>form</title><form method=post action=/shop/form><input name=user aria-label=User>
<input name=password type=password aria-label=Password><button>Sign in</button></form>"""
SIGN = """<!doctype html><title>signin</title><input id=u aria-label=User><button id=go>Sign in</button>
<script>go.onclick=async()=>{await fetch('/shop/signin',{method:'POST',body:u.value});location='/shop'}</script>"""
SHOP = """<!doctype html><title>shop</title><p id=o></p><input id=i aria-label=Item><button id=add>Add</button><button id=busy>Busy</button><script>
const mine=()=>localStorage.getItem('cart')||'';
const show=async()=>{const s=await(await fetch('/shop/me')).json();o.textContent=`who=${s.who} server=${s.cart} local=${mine()} end`};show();
add.onclick=async()=>{localStorage.setItem('cart',mine()+i.value);await fetch('/shop/cart',{method:'POST',body:i.value});show()};
busy.onclick=()=>setTimeout(()=>{const t=performance.now();while(performance.now()-t<3000);},50)</script>"""
signed, carts, lock = {}, {}, threading.Lock()
class Page(BaseHTTPRequestHandler):
    def who(self):
        kept = dict(c.strip().split("=", 1) for c in self.headers.get("Cookie", "").split(";") if "=" in c)
        return signed.get(kept.get("sid"))
    def say(self, body, kind="text/html; charset=utf-8", code=200, more=()):
        body = body.encode(); self.send_response(code); self.send_header("Content-Type", kind)
        for name, value in more: self.send_header(name, value)
        self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_POST(self):
        sent = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        with lock:
            if self.path == "/shop/cart":
                if self.who(): carts[self.who()] = carts.get(self.who(), "") + sent
                return self.say("ok")
            form = self.path == "/shop/form"
            user = dict(u.parse_qsl(sent)).get("user") if form else sent
            sid = f"sid-of-{user}-{secrets.token_hex(8)}"; signed[sid] = user
        kept = [("Set-Cookie", f"sid={sid}; Max-Age=86400; Path=/; HttpOnly")]
        self.say("ok", code=303 if form else 200, more=kept + ([("Location", "/shop")] if form else []))
    def do_GET(self):
        if self.path == "/shop/me":
            return self.say(json.dumps({"who": self.who() or "nobody", "cart": carts.get(self.who(), "")}), "application/json")
        for path, page in (("/shop", SHOP), ("/shop/form", FORM), ("/shop/signin", SIGN)):
            if self.path == path: return self.say(page)
        at = u.urlparse(self.path); ask = dict(u.parse_qsl(at.query)); name = at.path.strip("/") or "none"
        time.sleep(float(ask.get("wait", 0)))
        body = f"""<!doctype html><title>{name}</title><h1>Page {name}</h1><button id=b>Add to {name}</button>
<p>{name} has <b id=n>0</b> clicks</p><a href=/more target=_blank>More</a>
<script>b.onclick=()=>n.textContent=+n.textContent+1</script>{LIVE if "live" in ask else ""}""".encode()
        try:
            self.send_response(200); self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
        except OSError: pass
    def log_message(self, *a): print(self.path, flush=True)
server = ThreadingHTTPServer(("127.0.0.1", 0), Page)
open(sys.argv[1], "w").write(str(server.server_address[1]))
server.serve_forever()
EOF

# Where a text is written down, in any file under some folders. WebKit writes some
# of it with two bytes for a letter.
cat > "$dir/written.py" <<'EOF'
import os, sys
looks = [sys.argv[1].encode(), sys.argv[1].encode("utf-16-le")]
for top in sys.argv[2:]:
    for at, _, names in os.walk(top):
        for name in names:
            try: data = open(os.path.join(at, name), "rb").read()
            except OSError: continue
            if any(look in data for look in looks): print(os.path.join(at, name))
EOF

# macOS says for which program WebKit's processes work: the one a terminal is in,
# for what is started there. `run PROGRAM` becomes a program that answers for
# itself, and `of PID` prints which processes draw pages for that one, so none of
# another NyX is ever taken for one of this check.
cat > "$dir/answers.py" <<'EOF'
import ctypes, os, subprocess, sys
system = ctypes.CDLL(None)
if sys.argv[1] == "of":
    for pid in subprocess.run(["pgrep", "-f", "com.apple.WebKit.WebContent"], capture_output=True, text=True).stdout.split():
        if system.responsibility_get_pid_responsible_for_pid(int(pid)) == int(sys.argv[2]): print(pid)
    sys.exit()
how, pid, become = ctypes.c_void_p(), ctypes.c_int(), 0x40
system.posix_spawnattr_init(ctypes.byref(how))
system.responsibility_spawnattrs_setdisclaim(ctypes.byref(how), 1)
system.posix_spawnattr_setflags(ctypes.byref(how), ctypes.c_short(become))
texts = lambda all: (ctypes.c_char_p * (len(all) + 1))(*[os.fsencode(one) for one in all], None)
sys.exit(system.posix_spawn(ctypes.byref(pid), os.fsencode(sys.argv[2]), None, ctypes.byref(how),
    texts(sys.argv[2:]), texts([f"{name}={value}" for name, value in os.environ.items()])))
EOF

app= serve= holds=
caches=$(getconf DARWIN_USER_CACHE_DIR)
temps=$(getconf DARWIN_USER_TEMP_DIR)
finish() {
    # Only what was started here.
    [ -z "$holds" ] || kill "$holds" 2>/dev/null || true
    [ -z "$serve" ] || kill "$serve" 2>/dev/null || true
    [ -z "$app" ] || kill "$app" 2>/dev/null || true
    [ -z "$app" ] || wait "$app" 2>/dev/null || true
    rm -rf "$HOME/Library/WebKit/$id" "$HOME/Library/Caches/$id" "$HOME/Library/HTTPStorages/$id"
    rm -rf "$caches$id" "$caches"com.apple.WebKit.*"+$id" "$temps$id" "$temps"com.apple.WebKit.*"+$id"
    rm -f "$HOME/Library/Preferences/$id.plist"
}
trap finish EXIT
trap 'exit 130' INT TERM

bad=0
ok() { printf '  ok    %s\n' "$1"; }
no() { printf '  FAIL  %s\n        got: %s\n' "$1" "$2"; bad=$((bad + 1)); }
# has TEXT WHAT WANT: TEXT holds WANT.
has() { case $1 in *"$3"*) ok "$2" ;; *) no "$2 (wanted: $3)" "$1" ;; esac; }
hasnt() { case $1 in *"$3"*) no "$2 (not wanted: $3)" "$1" ;; *) ok "$2" ;; esac; }
now() { python3 -c 'import time; print(int(time.time()*1000))'; }
# web TERMINAL WORD...: `nyx web WORD...` as run in that terminal.
web() { file="$dir/panes/$1"; shift; (. "$file"; HOME="$home" NYX_PANE="$pane" NYX_SOCKET="$socket" "$nyx" web "$@") 2>&1; }
tabs() { HOME="$home" "$nyx" tabs; }
# Waits up to 20 s for a command to succeed.
until_so() { n=0; until "$@" >/dev/null 2>&1; do n=$((n + 1)); [ $n -lt 200 ] || return 1; sleep 0.1; done; }
handle() { sed -n '1s/^ok  //p'; }
# The reference of the button on the page of a session.
button() { web "$one" --session "$1" read --find "Add to" | sed -n 's/.*\[\(e[0-9]*\) Add to.*/\1/p'; }
url() { echo "http://127.0.0.1:$port/$1"; }
is() { [ "$1" = "$3" ] && ok "$2: $1" || no "$2 (wanted: $3)" "$1"; }
create() { name=$1; shift; web "$one" session create --name "$name" "$@"; }
# on SESSION WORD...: `nyx web`, for the page of a terminal when SESSION is empty.
on() { s=$1; shift; if [ -n "$s" ]; then web "$one" --session "$s" "$@"; else web "$owns" "$@"; fi; }
# ref SESSION NAME: the reference of what is called NAME.
ref() { on "$1" read | sed -n "s/.*\[\(e[0-9]*\) \(field \)\{0,1\}$2\].*/\1/p" | head -1; }
# What the shop knows of the page now.
shop() {
    on "$1" open "$(url shop)" >/dev/null
    on "$1" wait --text " end" --timeout 10 >/dev/null
    on "$1" read | sed -n 's/.*\(who=.*\) end.*/\1/p'
}
# signs_in SESSION USER
signs_in() {
    on "$1" open "$(url shop/signin)"
    on "$1" type "$(ref "$1" User)" "$2"
    on "$1" click "$(ref "$1" "Sign in")"
    on "$1" wait --text "who=$2" --timeout 10
}
# puts SESSION THING: into both carts.
puts() {
    on "$1" type "$(ref "$1" Item)" "$2"
    on "$1" click "$(ref "$1" Add)"
    on "$1" wait --text "local=$2" --timeout 10
}
# All that this NyX, WebKit for it and its Chrome have on disk.
written() { python3 "$dir/written.py" "$1" "$home" "$HOME/Library/WebKit/$id" "$HOME/Library/Caches/$id" "$HOME/Library/HTTPStorages/$id" "$caches$id" "$caches"com.apple.WebKit.*"+$id" "$temps$id" "$temps"com.apple.WebKit.*"+$id"; }
# The processes that draw pages of this NyX, those of its Chrome by whose children
# they are.
draws() {
    if [ "$1" = webkit ]; then
        python3 "$dir/answers.py" of "$app"
    else
        for p in $(pgrep -P "$app"); do pgrep -P "$p" -f -- --type=renderer || true; done
    fi
}
spent() { ps -o time= -p "$1" 2>/dev/null | awk -F'[:.]' '{ print ($1 * 60 + $2) * 100 + $3 }'; }
# drawn_by ENGINE SESSION: the one that works while the page of SESSION does.
drawn_by() {
    for p in $(draws "$1"); do echo "$p $(spent "$p")"; done > "$dir/out/before"
    on "$2" click "$(ref "$2" Busy)" >/dev/null 2>&1 &
    sleep 3
    while read -r p was; do if [ "$(($(spent "$p") - ${was:-0}))" -ge 120 ]; then echo "$p"; fi; done < "$dir/out/before"
    wait $! || true
}

if HOME="$home" "$nyx" tabs >/dev/null 2>&1; then echo "a NyX runs in $home already"; exit 2; fi
rm -f "$dir/port"
python3 "$dir/serve.py" "$dir/port" > "$dir/out/hits" 2>&1 &
serve=$!
until_so test -s "$dir/port" || { echo "the pages are not served"; exit 1; }
port=$(cat "$dir/port")
HOME="$home" CFFIXED_USER_HOME="$home" SHELL=/bin/zsh python3 "$dir/answers.py" run "$nyx" </dev/null > "$dir/out/app" 2>&1 &
app=$!
first() { ls "$dir/panes" | sort -n | head -1; }
until_so sh -c "ls '$dir/panes' | grep -q ." || { echo "no shell started:"; cat "$dir/out/app"; exit 1; }
one=$(first)
# A second terminal, asked for at the socket itself: `nyx --tab` has macOS bring
# NyX to the front, which could start one more, in the real home.
python3 -c 'import socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.sendall(b"nyx 1 open tab\n" + sys.argv[2].encode()); s.shutdown(socket.SHUT_WR); s.recv(99)' "$state/nyx.sock" "$home"
until_so sh -c "[ \$(ls '$dir/panes' | wc -l) -ge 2 ]" || { echo "no second shell"; exit 1; }
two=$(ls "$dir/panes" | sort -n | tail -1)
echo "NyX $app, terminals $one and $two, pages on port $port"

echo "Two sessions of one terminal, beside its own page"
has "$(web "$one" open "$(url own)")" "the terminal opens a page of its own" "ok  “own”"
before=$(tabs)
run=$(web "$one" swarm start --name suite | handle)
a=$(web "$one" session create --swarm "$run" --name login | handle)
b=$(web "$one" session create --swarm "$run" --name search | handle)
has "$run" "a run has a handle" "run_1-"
has "$a $b" "so has each session" "s_search-"
began=$(now)
(web "$one" --session "$a" open "$(url "login?wait=2")" > "$dir/out/a"; now > "$dir/out/a.at") &
pa=$!
sleep 0.3
(web "$one" --session "$b" open "$(url "search?wait=0.5")" > "$dir/out/b"; now > "$dir/out/b.at") &
pb=$!
wait $pa $pb
took=$(($(cat "$dir/out/a.at") - began))
has "$(cat "$dir/out/a")" "the first client gets its own page" "ok  “login”"
has "$(cat "$dir/out/b")" "the second gets its own" "ok  “search”"
[ "$(cat "$dir/out/b.at")" -lt "$(cat "$dir/out/a.at")" ] && ok "the reply asked for last came first" || no "the reply asked for last came first" "$(cat "$dir/out/a.at" "$dir/out/b.at")"
[ $took -lt 3500 ] && ok "both loaded at once: $took ms" || no "both loaded at once" "$took ms"
after=$(tabs)
has "$after" "the run has a tab" "Swarm · suite"
[ "$(echo "$before" | awk -F'\t' '$3 == 1 { print $4, $6 }')" = "$(echo "$after" | awk -F'\t' '$3 == 1 { print $4, $6 }')" ] && ok "the tab in front is still the same" || no "the tab in front is still the same" "$after"

echo "e1 is another button in each"
has "$(cat "$dir/out/a")" "e1 in the first" "e1  button  Add to login"
has "$(cat "$dir/out/b")" "e1 in the second" "e1  button  Add to search"
web "$one" --session "$a" click e1 > "$dir/out/click"
has "$(cat "$dir/out/click")" "e1 is clicked in the first" "ok"
has "$(web "$one" --session "$a" read)" "that page changed" "login has 1 clicks"
has "$(web "$one" --session "$b" read)" "the other did not" "search has 0 clicks"
has "$(web "$one" read)" "nor did the terminal's own" "own has 0 clicks"
has "$(web "$one" --session "$b" batch 'click e1' 'click e1' 'read')" "a batch goes to its session" "search has 2 clicks"
file="$dir/panes/$one"
has "$( (. "$file"; HOME="$home" NYX_PANE="$pane" NYX_SOCKET="$socket" NYX_WEB_SESSION="$a" "$nyx" web read) 2>&1)" "NYX_WEB_SESSION names it too" "login has 1 clicks"
has "$(web "$one" swarm status "$run")" "the run says what is where" "s_login  open  WebKit  $(url login)"
hasnt "$(web "$one" swarm status "$run" --json)" "and no handle" "${a#s_login-}"

echo "Nothing of them is kept"
until_so grep -q /own "$state/session.toml" || true
until_so grep -q /own "$state/history.json" || true
saved=$(cat "$state/session.toml" 2>/dev/null || true)
seen=$(cat "$state/history.json" 2>/dev/null || true)
has "$saved" "the terminal's page is in the saved session" "$(url own)"
hasnt "$saved" "those of the run are not" "/search"
hasnt "$saved" "nor is its tab" "Swarm"
has "$seen" "the history has the terminal's page" "$(url own)"
hasnt "$seen" "and none of theirs" "/search"

echo "Nobody else gets in"
last=${a#"${a%?}"}
wrong="${a%?}$([ "$last" = 0 ] && echo 1 || echo 0)"
has "$(web "$one" --session "$wrong" click e1)" "a wrong secret" "error  unknown session"
has "$(web "$one" --session s_login click e1)" "a name alone" "error  not a handle of a session"
has "$(web "$two" --session "$a" click e1)" "another terminal with the right handle" "error  wrong terminal"
has "$(web "$two" swarm status "$run")" "or that of the run" "error  wrong terminal"
has "$(web "$two" read)" "another terminal without one" "error  no page yet"
has "$(NYX_WEB_SESSION='' && export NYX_WEB_SESSION && web "$one" read)" "a session set to nothing" "NYX_WEB_SESSION is empty"
has "$(web "$one" click e1 --session "$a")" "a session after the command" "--session goes before the command"

echo "Cancelling"
(web "$one" --session "$a" open "$(url "slow?wait=15")" > "$dir/out/slow") &
ps=$!
(web "$one" --session "$b" wait --text "never there" --timeout 6 > "$dir/out/waits") &
pw=$!
sleep 1
has "$(web "$one" swarm status "$run")" "a command is under way" "1 waiting"
began=$(now)
has "$(web "$one" --session "$a" cancel)" "it is cancelled" "ok  1 command of s_login was cancelled"
wait $ps
took=$(($(now) - began))
has "$(cat "$dir/out/slow")" "its client is told, and that it was sent" "cancelled  after it was sent to the page"
[ $took -lt 2000 ] && ok "at once: $took ms" || no "at once" "$took ms"
has "$(web "$one" --session "$a" cancel)" "nothing is left to cancel" "ok  s_login waited for nothing"
has "$(web "$one" --session "$a" open "$(url login)")" "the session goes on" "ok  “login”"
wait $pw
has "$(cat "$dir/out/waits")" "the other's wait was left alone" "timed-out"

echo "Behind another tab"
web "$one" --session "$a" open "$(url "login?live=1")" >/dev/null
web "$one" --session "$b" open "$(url "search?live=1")" >/dev/null
sleep 3
la=$(web "$one" --session "$a" read --find width)
lb=$(web "$one" --session "$b" read --find width)
echo "        $(echo "$la" | grep ticks)"
echo "        $(echo "$lb" | grep ticks)"
wide() { sed -n 's/.*width \([0-9]*\).*/\1/p'; }
fps() { sed -n 's/.*frames \([0-9]*\).*/\1/p'; }
ticks() { sed -n 's/.*ticks \([0-9]*\).*/\1/p'; }
wa=$(echo "$la" | wide) wb=$(echo "$lb" | wide)
[ -n "$wa" ] && [ "$wa" = "$wb" ] && ok "both are as wide as the tab: $wa" || no "both are as wide as the tab" "$wa and $wb"
for one_of in "$la" "$lb"; do
    has "$one_of" "it takes itself for one in sight" "visible"
    [ "$(echo "$one_of" | ticks)" -ge 15 ] && ok "its timers run, 20 times a second" || no "its timers run, 20 times a second" "$one_of"
    [ "$(echo "$one_of" | fps)" -ge 30 ] && ok "and its frames" || no "and its frames" "$one_of"
done
web "$one" --session "$a" click "$(button "$a")" >/dev/null
has "$(web "$one" --session "$a" read)" "it is clicked there" "login has 1 clicks"
count=$(tabs | wc -l)
more=$(web "$one" --session "$a" read --find More | sed -n 's/.*\[\(e[0-9]*\) More.*/\1/p')
web "$one" --session "$a" click "$more" > "$dir/out/more"
web "$one" --session "$a" wait --text "Page more" --timeout 5 >/dev/null
has "$(web "$one" --session "$a" read)" "a link that asks for a new window opens in the session" "Page more"
[ "$(tabs | wc -l)" = "$count" ] && ok "and no tab for it" || no "and no tab for it" "$(tabs)"
web "$one" --session "$a" open "$(url "login?live=1")" >/dev/null
has "$(web "$one" --session "$a" shot "$dir/out/a.png")" "a picture is taken" "ok"
at=$(tabs | awk -F'\t' '$4 ~ /^Swarm/ { print $6 }')
back=$(tabs | awk -F'\t' '$3 == 1 { print $6 }')
HOME="$home" "$nyx" tab --id "$at"
sleep 1.5
half=$(web "$one" --session "$a" read --find width | wide)
[ -n "$half" ] && [ "$half" -lt "$wa" ] && ok "in front they share the tab: $half" || no "in front they share the tab" "$half"
HOME="$home" "$nyx" tab --id "$back"
sleep 1.5
again=$(web "$one" --session "$a" read --find width | wide)
[ "$again" = "$wa" ] && ok "behind it they are as wide as before" || no "behind it they are as wide as before" "$again"
sleep 2
has "$(web "$one" --session "$a" read --find width)" "and work on" "visible"

echo "Which engines there are"
has "$(web "$one" swarm engines)" "WebKit can be used" "WebKit  available, with isolated sessions and shared auth"
has "$(web "$one" swarm engines --json)" "also as JSON" '"shared_auth":true'
has "$(create both --swarm "$run" --isolated --shared-auth)" "a session is isolated or shares" "error  --isolated and --shared-auth do not go together"
if [ -d "/Applications/Google Chrome.app" ]; then
    # As if another NyX had the profile. One that starts waits 4 s for it.
    mkdir -p -m 700 "$state/chrome"
    python3 -c 'import fcntl, sys, time
held = open(sys.argv[1], "a"); fcntl.flock(held, fcntl.LOCK_EX); open(sys.argv[2], "w").write("held"); time.sleep(300)' "$state/chrome/lock" "$dir/out/held" &
    holds=$!
    until_so test -s "$dir/out/held"
    sleep 4.5
    has "$(web "$one" swarm engines)" "one that cannot be had says why" "Chrome  not available: another NyX uses the Chrome profile: close its Chrome pages"
    x=$(create blocked --swarm "$run" --engine chrome)
    has "$x" "a session for it is blocked" "blocked  s_blocked-"
    x=$(echo "$x" | sed -n '1s/^blocked  //p')
    has "$(web "$one" --session "$x" open "$(url shop)")" "it takes no command" "error  session blocked: s_blocked has no page, as another NyX uses the Chrome profile"
    has "$(web "$one" swarm status "$run")" "the run says so" "s_blocked  blocked  Chrome  another NyX uses"
    has "$(create blocked --swarm "$run" --engine chrome --json)" "in JSON it is not ok" '"ok":false'
    y=$(create blocked --swarm "$run" --engine webkit | handle)
    is "$(shop "$y")" "made again in WebKit it works" "who=nobody server= local="
    has "$(web "$one" --session "$x" read)" "and the blocked one is stale" "error  stale attempt"
    web "$one" session close "$y" >/dev/null
    kill "$holds"; wait "$holds" 2>/dev/null || true; holds=
    has "$(web "$one" swarm engines)" "Chrome is there again" "Chrome  available"

    echo "In Chrome"
    g=$(web "$one" session create --swarm "$run" --name chrome --engine chrome | handle)
    has "$(web "$one" --session "$g" open "$(url "chrome?live=1")")" "a session opens there" "ok  “chrome”"
    web "$one" --session "$g" click "$(button "$g")" >/dev/null
    sleep 2
    lg=$(web "$one" --session "$g" read)
    has "$lg" "and is clicked" "chrome has 1 clicks"
    echo "        $(echo "$lg" | grep ticks)"
    [ "$(echo "$lg" | ticks)" -ge 15 ] && ok "its timers run" || no "its timers run" "$lg"
    has "$(web "$one" --session "$g" open --webkit "$(url chrome)")" "it stays in its engine" "error  s_chrome is in Chrome"
    [ -d "$state/chrome" ] && ok "its profile is in the home of this check" || no "its profile is in the home of this check" "none"
    has "$(web "$one" session close "$g")" "it closes" "ok  s_chrome is closed"
fi

accounts() {
    engine=$1
    echo "Accounts in $2: one site, and who is signed in there"
    on "" open "--$engine" "$(url shop)" >/dev/null
    puts "" "$own" >/dev/null
    anna=$(create "anna-$engine" --swarm "$run" --engine "$engine" --isolated | handle)
    ben=$(create "ben-$engine" --swarm "$run" --engine "$engine" | handle)
    began=$(now)
    (signs_in "$anna" "anna-$engine"; puts "$anna" "apple-$engine") > "$dir/out/anna" & pa=$!
    (signs_in "$ben" "ben-$engine"; puts "$ben" "book-$engine") > "$dir/out/ben" & pb=$!
    wait $pa $pb
    echo "        two signed in and filled a cart at once in $(($(now) - began)) ms"
    is "$(shop "$anna")" "the first" "who=anna-$engine server=apple-$engine local=apple-$engine"
    is "$(shop "$ben")" "the second" "who=ben-$engine server=book-$engine local=book-$engine"
    is "$(shop "")" "the terminal's own page" "who=nobody server= local=$own"
    twin=$(create "twin-$engine" --swarm "$run" --engine "$engine" | handle)
    signs_in "$twin" "anna-$engine" >/dev/null
    is "$(shop "$twin")" "one with the first's account: the server's cart, not the page's" "who=anna-$engine server=apple-$engine local="

    cara=$(create "cara-$engine" --swarm "$run" --engine "$engine" --shared-auth | handle)
    signs_in "$cara" "cara-$engine" >/dev/null
    puts "$cara" "cake-$engine" >/dev/null
    pays=$(create "pays-$engine" --swarm "$run" --engine "$engine" --shared-auth | handle)
    is "$(shop "$pays")" "one that shares a login" "who=cara-$engine server=cake-$engine local=cake-$engine"
    has "$(web "$one" session close "$cara")" "the one that signed in closes" "is closed"
    late=$(create "late-$engine" --swarm "$run" --engine "$engine" --shared-auth | handle)
    is "$(shop "$late")" "one made later has the login too" "who=cara-$engine server=cake-$engine local=cake-$engine"
    bare=$(create "bare-$engine" --swarm "$run" --engine "$engine" | handle)
    is "$(shop "$bare")" "one that did not ask has not" "who=nobody server= local="
    second=$(web "$one" swarm start --name second | handle)
    elsewhere=$(create elsewhere --swarm "$second" --engine "$engine" --shared-auth | handle)
    is "$(shop "$elsewhere")" "nor one in another run" "who=nobody server= local="
    web "$one" swarm close "$second" >/dev/null
    has "$(web "$one" swarm status "$run")" "the run says who shares" "s_pays-$engine  open  $2  shared auth"

    dies=$(drawn_by "$engine" "$anna")
    if [ "$(echo "$dies" | wc -w)" -eq 1 ]; then
        kill -9 "$dies"
        sleep 1
        echo "        the process of the first page, $dies, is killed. It says: $(on "$anna" read | head -1)"
        is "$(shop "$ben")" "the second goes on" "who=ben-$engine server=book-$engine local=book-$engine"
        is "$(shop "$pays")" "and so does the one with the shared login" "who=cara-$engine server=cake-$engine local=cake-$engine"
        is "$(shop "$anna")" "the first opens again, signed in as before" "who=anna-$engine server=apple-$engine local=apple-$engine"
    else
        no "the process of one page is known" "$dies"
    fi
    has "$(web "$one" session close "$anna")" "the first closes" "is closed"
    anna=$(create "anna-$engine" --swarm "$run" --engine "$engine" | handle)
    is "$(shop "$anna")" "made again it has nothing of that" "who=nobody server= local="
    is "$(shop "$ben")" "and the second all of its own" "who=ben-$engine server=book-$engine local=book-$engine"
    for h in "$anna" "$ben" "$twin" "$pays" "$late" "$bare"; do web "$one" session close "$h" >/dev/null; done
}

# What the pages of the terminals keep: it is to be there at the end.
own=own-thing
owns=$one
accounts webkit WebKit

echo "One session asks the person"
asks=$(create asks --swarm "$run" --engine webkit | handle)
goes=$(create goes --swarm "$run" --engine webkit | handle)
on "$asks" open "$(url shop/form)" >/dev/null
on "$asks" type "$(ref "$asks" User)" anna >/dev/null
has "$(on "$asks" click "$(ref "$asks" "Sign in")")" "a form in WebKit needs a yes" "needs-permission p1"
has "$(on "$asks" read)" "which holds that session up" "needs-permission p1"
is "$(shop "$goes")" "and not the other" "who=nobody server= local="
is "$(shop "")" "nor the terminal's page" "who=nobody server= local=$own"
has "$(web "$one" session close "$asks")" "it closes with its question" "is closed"
has "$(on "$goes" read)" "and the other goes on" "who=nobody"
web "$one" session close "$goes" >/dev/null
on "" open "$(url own)" >/dev/null

if [ -d "/Applications/Google Chrome.app" ]; then
    owns=$two
    accounts chrome Chrome
    f=$(create form --swarm "$run" --engine chrome | handle)
    on "$f" open "$(url shop/form)" >/dev/null
    on "$f" type "$(ref "$f" User)" dora-chrome >/dev/null
    on "$f" type "$(ref "$f" Password)" "open sesame" >/dev/null
    on "$f" click "$(ref "$f" "Sign in")" >/dev/null
    is "$(shop "$f")" "a form with a password needs no yes in Chrome" "who=dora-chrome server= local="
    web "$one" session close "$f" >/dev/null
fi

echo "Nothing of them is on disk"
sleep 2
for text in sid-of- apple-webkit book-webkit cake-webkit apple-chrome book-chrome cake-chrome; do
    at=$(written "$text")
    [ -z "$at" ] && ok "no file has $text" || no "no file has $text" "$at"
done
at=$(written "$own")
[ -n "$at" ] && ok "what the terminals' pages keep is found: in $(echo "$at" | wc -l | tr -d ' ') files" || no "what the terminals' pages keep is found" "nowhere"

echo "Closing"
(web "$one" --session "$a" open "$(url "slow?wait=15")" > "$dir/out/slow") &
ps=$!
sleep 1
has "$(web "$one" session close "$a")" "a session closes" "ok  s_login is closed, and the command it waited for is cancelled"
wait $ps
has "$(cat "$dir/out/slow")" "its command is answered" "cancelled"
has "$(web "$one" --session "$a" click e1)" "it takes no more" "error  session closed"
has "$(web "$one" --session "$a" open "$(url login)")" "nor does it open again" "error  session closed"
new=$(web "$one" session create --swarm "$run" --name login | handle)
has "$(web "$one" --session "$a" read)" "its handle is stale once it is made again" "error  stale attempt"
has "$(web "$one" --session "$new" read)" "the new one starts empty" "error  no page yet"
has "$(web "$one" --session "$b" read)" "the other session works" "search has 0 clicks"
web "$one" --session "$b" click "$(button "$b")" >/dev/null
has "$(web "$one" --session "$b" read)" "and is clicked" "search has 1 clicks"
has "$(web "$one" read)" "nothing refused or closed reached the terminal's page" "own has 0 clicks"
owns=$one
on "" click "$(ref "" "Add to own")" >/dev/null
has "$(web "$one" read)" "which works as well" "own has 1 clicks"

echo "A terminal ends, and its runs with it"
other=$(web "$two" swarm start --name other | handle)
c=$(web "$two" session create --swarm "$other" --name login | handle)
web "$two" --session "$c" open "$(url theirs)" >/dev/null
has "$(tabs)" "it has a tab" "Swarm · other"
(web "$two" --session "$c" open "$(url "slow?wait=15")" > "$dir/out/slow") &
ps=$!
sleep 1
(. "$dir/panes/$two"; kill -HUP "$shell")
wait $ps
has "$(cat "$dir/out/slow")" "its command is answered" "error  session closed"
hasnt "$(tabs)" "its tab is gone" "Swarm · other"
has "$(web "$one" --session "$b" read)" "the other terminal's session works" "search has 1 clicks"
has "$(web "$one" swarm close "$run")" "a run closes with its sessions" "ok  run_1 is closed with its 2 sessions"
hasnt "$(tabs)" "and its tab" "Swarm"
has "$(web "$one" --session "$b" read)" "none takes a command then" "error  run closed"
has "$(web "$one" read)" "the terminal's page is still there" "own has 1 clicks"
kill -0 "$app" 2>/dev/null && ok "NyX still runs" || no "NyX still runs" "$(tail -5 "$dir/out/app")"

[ "$bad" -eq 0 ] && echo "All of it is so." || echo "$bad of it is not so."
if [ -n "${NYX_SWARM_KEEP:-}" ]; then echo "NyX $app is left open: press Return to end it"; read -r _; fi
[ "$bad" -eq 0 ]
