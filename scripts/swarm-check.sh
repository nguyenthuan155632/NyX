#!/bin/sh
# Checks sessions of Browser Swarm in the real app: docs/browser-swarm.md.
#
#   scripts/bundle.sh                       first, it runs target/NyX.app
#   scripts/swarm-check.sh DIR              all of it, half a minute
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
import sys, time, urllib.parse as u
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
LIVE = """<p id=o>nothing yet</p><script>let t=0,f=0,s=performance.now();setInterval(()=>t++,50);
(function n(){f++;requestAnimationFrame(n)})();setInterval(()=>{let ms=performance.now()-s;
o.textContent=`${document.visibilityState} ticks ${Math.round(t*1000/ms)} frames ${Math.round(f*1000/ms)} width ${innerWidth}`},250)</script>"""
class Page(BaseHTTPRequestHandler):
    def do_GET(self):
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

app= serve=
finish() {
    # Only what was started here.
    [ -z "$serve" ] || kill "$serve" 2>/dev/null || true
    [ -z "$app" ] || kill "$app" 2>/dev/null || true
    [ -z "$app" ] || wait "$app" 2>/dev/null || true
    rm -rf "$HOME/Library/WebKit/$id" "$HOME/Library/Caches/$id" "$HOME/Library/HTTPStorages/$id"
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

if HOME="$home" "$nyx" tabs >/dev/null 2>&1; then echo "a NyX runs in $home already"; exit 2; fi
rm -f "$dir/port"
python3 "$dir/serve.py" "$dir/port" > "$dir/out/hits" 2>&1 &
serve=$!
until_so test -s "$dir/port" || { echo "the pages are not served"; exit 1; }
port=$(cat "$dir/port")
HOME="$home" CFFIXED_USER_HOME="$home" SHELL=/bin/zsh "$nyx" </dev/null > "$dir/out/app" 2>&1 &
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

if [ -d "/Applications/Google Chrome.app" ]; then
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
web "$one" click e1 >/dev/null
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
