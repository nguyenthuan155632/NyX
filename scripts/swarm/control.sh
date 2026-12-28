# Runs held up, and runs that end early: what goes on meanwhile, how each command is
# answered, and that nothing is left of a run. Sourced by swarm-check.sh.

. scripts/swarm/workers.sh
. scripts/swarm/leaks.sh
# An earlier part may have ended the second one.
terminal

# makes TERMINAL RUN NAME ENGINE [OPTION...]: a session, whose handle it prints. It is
# apart from the profile, so that what is left of it can be looked for.
makes() {
    t=$1 r=$2 n=$3 e=$4; shift 4
    case " $* " in *" --shared-auth "*) ;; *) set -- --isolated "$@" ;; esac
    web "$t" session create --swarm "$r" --name "$n" --engine "$e" "$@" | handle
}
# at TERMINAL SESSION WORD...
at() { t=$1 s=$2; shift 2; web "$t" --session "$s" "$@"; }

# burst SESSION: a helper that reports as fast as it can.
burst() { for i in 1 2 3 4 5 6 7 8 9 10; do on "$1" report step "Step $i"; on "$1" read; done; }

reset own "seed=47"
settles
has "$(web "$one" swarm press - look)" "no program presses a button of the list for the person" "error  swarm takes one of engines, start"

echo "A queue is paused"
suite=$(web "$one" swarm start --name paused --jobs 2 | handle)
pa=$(makes "$one" "$suite" a webkit); pb=$(makes "$one" "$suite" b webkit)
has "$(on "$pa" open "$shop_at/pause/")" "a task runs" "ok  “Shop”"
has "$(web "$one" swarm pause "$suite")" "the queue is paused" "ok  the queue of run_"
has "$(web "$one" swarm pause "$suite")" "once" "was paused already"
has "$(on "$pb" open "$shop_at/pause/" --timeout 1)" "no other task begins, though there is room" "queued  the queue is paused"
has "$(on "$pa" read)" "the one that runs goes on" "24 of 24 items"
has "$(web "$one" swarm status "$suite")" "the run says so" "is open, its queue paused: 1 running, 1 waiting"
is "$(told_of "$one" "$suite" '[it["paused"], it["paused_by"]]')" "also as JSON" "[True, 'planner']"
on "$pb" open "$shop_at/pause/" > "$dir/out/paused" & ps=$!
sleep 1
has "$(web "$one" swarm resume "$suite")" "it goes on" "goes on"
wait $ps
has "$(cat "$dir/out/paused")" "and the task that waited with it" "ok  “Shop”"
web "$one" swarm close "$suite" >/dev/null

echo "Eight pages in two runs, which may have twelve"
runs= all=
for r in x y; do
    run=$(web "$one" swarm start --name "many-$r" --jobs 6 | handle)
    runs="$runs${runs:+ }$run"
    for n in 1 2 3 4 5 6; do all="$all $(makes "$one" "$run" "$r$n" webkit)"; done
done
# How long NyX takes to answer something else meanwhile.
: > "$dir/out/opening"
while [ -e "$dir/out/opening" ]; do asked=$(now); tabs >/dev/null; echo $(($(now) - asked)); done > "$dir/out/took" & asking=$!
n=0 pids=
for s in $all; do
    n=$((n + 1))
    on "$s" open "$shop_at/many/" --timeout 6 > "$dir/out/many.$n" & pids="$pids $!"
    # Those of the first run come first: it has six, and two are left for the other.
    # shellcheck disable=SC2086
    [ $n -ne 6 ] || { wait $pids; pids=; }
done
# shellcheck disable=SC2086
wait $pids
rm "$dir/out/opening"
wait $asking
echo "        NyX answered nyx tabs $(wc -l < "$dir/out/took" | tr -d ' ') times while they opened, in $(sort -n "$dir/out/took" | awk '{ all[NR] = $1 } END { print all[int((NR + 1) / 2)] " ms, and " all[NR] " at most" }')"
is "$(cat "$dir"/out/many.* | grep -c '^ok  “Shop”')" "so many opened" 8
is "$(cat "$dir"/out/many.* | grep -c '^queued  8 of 8 at a time are running in all runs of this NyX')" "and so many were told what they wait for" 4
is "$(told_of "$one" "$looks" '[it["all_runs"][k] for k in ("running", "most")]')" "NyX says the same" "[8, 8]"

opened=
n=0
for s in $all; do n=$((n + 1)); ! grep -q '^ok' "$dir/out/many.$n" || opened="$opened $s"; done
before=$(told_of "$one" "$looks" '"%d %d" % (it["all_runs"]["frames"], it["all_runs"]["layouts"])')
began=$(now) pids= n=0
for s in $opened; do n=$((n + 1)); burst "$s" > "$dir/out/burst.$n" & pids="$pids $!"; done
# shellcheck disable=SC2086
wait $pids
took=$(($(now) - began))
is "$(cat "$dir"/out/burst.* | grep -c '^ok  noted\|24 of 24 items')" "eight helpers report and read ten times each at once" 160
after=$(told_of "$one" "$looks" '"%d %d" % (it["all_runs"]["frames"], it["all_runs"]["layouts"])')
layouts=$((${after#* } - ${before#* })) frames=$((${after% *} - ${before% *}))
[ "$layouts" -le $((took / 100 + 5)) ] && ok "that took $took ms, and the title bar was laid out $layouts times, in $frames frames" ||
    no "in those $took ms the title bar is laid out at most every 100 ms" "$layouts times"
n=0
for s in $all; do n=$((n + 1)); if grep -q '^queued' "$dir/out/many.$n"; then on "$s" open "$shop_at/many/" > "$dir/out/then.$n" & fi; done
sleep 0.5
web "$one" swarm close "${runs% *}" >/dev/null
sleep 3
is "$(cat "$dir"/out/then.* | grep -c '^ok  “Shop”')" "when one run closes those of the other go on" 4
web "$one" swarm close "${runs#* }" >/dev/null
nothing_left "both closed"

echo "One waits for the person, and the others go on"
suite=$(web "$one" swarm start --name stuck --jobs 2 | handle)
asks=$(makes "$one" "$suite" asks webkit)
on "$asks" open "$shop_at/stuck/login?form=1" >/dev/null
on "$asks" type "$(ref "$asks" User)" ada >/dev/null
has "$(on "$asks" click "$(ref "$asks" "Sign in")")" "a form in WebKit needs a yes" "needs-permission p1"
is "$(told_of "$one" "$suite" '[s["state"] for s in it["sessions"]]')" "the run says who waits" "['awaiting-input']"
pids= began=$(now)
for n in 1 2 3 4; do
    s=$(makes "$one" "$suite" "search-$n" webkit --data "url=$shop_at/stuck/" --data "sku=SKU-10$n" --assert "found=It is listed" --assert "full-list=All are listed again")
    search "$s" > "$dir/out/stuck.$n" & pids="$pids $!"
done
# shellcheck disable=SC2086
wait $pids
is "$(cat "$dir"/out/stuck.* | grep -c 'has ended as passed')" "four others pass through the slot that is left, in $(($(now) - began)) ms" 4
is "$(told_of "$one" "$suite" 'it["sessions"][0]["state"]')" "it still waits" awaiting-input
has "$(web "$one" swarm cancel "$suite" --task asks)" "and is cancelled with its question" "ok  s_asks has ended as cancelled"
web "$one" swarm close "$suite" >/dev/null
nothing_left "then"

# A run whose end finds a page that loads, one that waits, and one that has no page
# yet. begins TERMINAL ENGINE: starts it, with the handle of the run in $suite.
begins() {
    mark="marks-this-$2-$(now)"
    suite=$(web "$1" swarm start --name "ends-$2" --jobs 2 | handle)
    la=$(makes "$1" "$suite" loads "$2") lb=$(makes "$1" "$suite" waits "$2" --shared-auth) lc=$(makes "$1" "$suite" queued "$2")
    at "$1" "$lb" open "$shop_at/ends/?q=$mark" >/dev/null
    at "$1" "$lb" wait --text "never there" --timeout 60 > "$dir/out/end.b" & p2=$!
    at "$1" "$la" open "$shop_at/ends/account?delay=20000&q=$mark" --timeout 60 > "$dir/out/end.a" & p1=$!
    sleep 1
    at "$1" "$lc" open "$shop_at/ends/" --timeout 60 > "$dir/out/end.c" & p3=$!
    sleep 1
}
# answered WHY: each of the three, and at once.
answered() {
    wait $p1 $p2 $p3
    took=$(($(now) - began))
    [ "$took" -lt 5000 ] && ok "all three commands are answered, in $took ms" || no "all three commands are answered at once" "$took ms"
    has "$(cat "$dir/out/end.a")" "the page that loads" "cancelled  after it was sent to the page"
    has "$(cat "$dir/out/end.b")" "the one that waits" "cancelled  "
    has "$(cat "$dir/out/end.c")" "the one with no page" "cancelled  before it was sent to the page: the task had no page yet"
    is "$(cat "$dir"/out/end.[abc] | grep -c '^cancelled')" "and each once" 3
    hasnt "$(tabs)" "the tab of the run is gone" "Swarm · ends"
}

for engine in $engines; do
    echo "A run in $engine is closed with work under way"
    begins "$one" "$engine"
    began=$(now)
    has "$(web "$one" swarm close "$suite")" "it closes" "and 3 tasks that still went on are cancelled"
    answered
    is "$(told_of "$one" "$suite" 'it["held"]')" "it holds nothing" "{'pages': 0, 'commands': 0, 'logins': False}"
    file="$dir/out/ends.json"
    web "$one" swarm results "$suite" --out "$file" >/dev/null
    is "$(told "$file" '[(r["outcome"], (r["interrupted"] or {}).get("sent")) for r in rows]')" "its results say what had reached a page" "[('cancelled', 'yes'), ('cancelled', None), ('cancelled', None)]"
    nothing_left "closed"
    for i in 1 2; do sleep 1; found=$(written "$mark"); done
    [ -z "$found" ] && ok "no file has what its pages opened" || no "no file has what its pages opened" "$found"
done

echo "The program that started a run ends"
begins "$two" webkit
if [ -n "$chrome" ]; then
    ld=$(makes "$two" "$(web "$two" swarm start --name also | handle)" more chrome)
    at "$two" "$ld" open "$shop_at/ends/?q=$mark" >/dev/null
fi
stays=$(web "$one" swarm start --name stays | handle)
began=$(now)
(. "$dir/panes/$two"; kill -HUP "$shell")
answered
hasnt "$(tabs)" "nor has the other run of that terminal one" "Swarm · also"
has "$(web "$one" swarm status "$stays")" "the other terminal's run is there" "is open"
web "$one" swarm close "$stays" >/dev/null
nothing_left "ended"
found=$(written "$mark")
[ -z "$found" ] && ok "no file has what its pages opened" || no "no file has what its pages opened" "$found"
has "$(web "$one" read)" "the terminal's own page is still there" "24 of 24 items"
kill -0 "$app" 2>/dev/null && ok "NyX still runs" || no "NyX still runs" "$(tail -5 "$dir/out/app")"
