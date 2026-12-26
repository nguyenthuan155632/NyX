# A NyX of its own to try sessions of Browser Swarm in, for the scripts here: sourced
# with the folder it may use as $1, which is to be new or one of an earlier try, and
# to have a short path: a socket's may be 103 characters long.
#
# A second NyX starts with DIR/h as its home, so its lock, socket, session and
# settings are there, and as a copy with another bundle identifier, so what
# WebKit keeps is apart too. The NyX you work in is not asked anything. A window
# opens; leave it alone until it is gone. It ends with the script.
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
# Another build of it in the same bundle, for what is tried only there.
[ -z "${NYX_SWARM_BUILD:-}" ] || cp "$NYX_SWARM_BUILD" "$dir/NyX.app/Contents/MacOS/nyx"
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

app= others=
caches=$(getconf DARWIN_USER_CACHE_DIR)
temps=$(getconf DARWIN_USER_TEMP_DIR)
finish() {
    # Only what was started here.
    for other in $others; do kill "$other" 2>/dev/null || true; done
    [ -z "$app" ] || kill "$app" 2>/dev/null || true
    ended=0
    [ -z "$app" ] || wait "$app" 2>/dev/null || ended=$?
    # 143 is what the line above does to it.
    [ -z "$app" ] || [ "$ended" -eq 143 ] || echo "NyX $app had ended before, with $ended"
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
web() { (. "$dir/panes/$1"; shift; HOME="$home" NYX_PANE="$pane" NYX_SOCKET="$socket" "$nyx" web "$@") 2>&1; }
tabs() { HOME="$home" "$nyx" tabs; }
# Waits up to 20 s for a command to succeed.
until_so() { n=0; until "$@" >/dev/null 2>&1; do n=$((n + 1)); [ $n -lt 200 ] || return 1; sleep 0.1; done; }
handle() { sed -n '1s/^ok  //p'; }
is() { [ "$1" = "$3" ] && ok "$2: $1" || no "$2 (wanted: $3)" "$1"; }
create() { name=$1; shift; web "$one" session create --name "$name" "$@"; }
# on SESSION WORD...: `nyx web`, for the page of a terminal when SESSION is empty.
on() { s=$1; shift; if [ -n "$s" ]; then web "$one" --session "$s" "$@"; else web "$owns" "$@"; fi; }
# ref SESSION NAME: the reference of what is called NAME.
ref() { on "$1" read | sed -n "s/.*\[\(e[0-9]*\) \(field \)\{0,1\}$2\].*/\1/p" | head -1; }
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
# The terminal whose own page `on` drives without a session.
owns=
# What a script says at its end.
ends() {
    [ "$bad" -eq 0 ] && echo "All of it is so." || echo "$bad of it is not so."
    if [ -n "${NYX_SWARM_KEEP:-}" ]; then echo "NyX $app is left open: press Return to end it"; read -r _; fi
    [ "$bad" -eq 0 ]
}

if HOME="$home" "$nyx" tabs >/dev/null 2>&1; then echo "a NyX runs in $home already"; exit 2; fi
HOME="$home" CFFIXED_USER_HOME="$home" SHELL=/bin/zsh python3 "$dir/answers.py" run "$nyx" </dev/null > "$dir/out/app" 2>&1 &
app=$!
first() { ls "$dir/panes" | sort -n | head -1; }
until_so sh -c "ls '$dir/panes' | grep -q ." || { echo "no shell started:"; cat "$dir/out/app"; exit 1; }
one=$(first)
# Another terminal, which is $two then, asked for at the socket itself: `nyx --tab`
# has macOS bring NyX to the front, which could start one more, in the real home.
terminal() {
    had=$(ls "$dir/panes" | wc -l)
    python3 -c 'import socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.sendall(b"nyx 1 open tab\n" + sys.argv[2].encode()); s.shutdown(socket.SHUT_WR); s.recv(99)' "$state/nyx.sock" "$home"
    until_so sh -c "[ \$(ls '$dir/panes' | wc -l) -gt $had ]" || { echo "no other shell"; exit 1; }
    two=$(ls "$dir/panes" | sort -n | tail -1)
}
terminal
echo "NyX $app, terminals $one and $two"

