# What a run may leave behind when it is over, and how the scripts here find it.
# Sourced after lab.sh and workers.sh.

chrome=
[ ! -d "/Applications/Google Chrome.app" ] || chrome=yes
engines="webkit${chrome:+ chrome}"

# told_of TERMINAL RUN EXPRESSION: of `swarm status --json` of that run, as `it`.
told_of() {
    web "$1" swarm status "$2" --json | "$PYTHON" -c 'import json, sys
it = json.load(sys.stdin); print(eval(sys.argv[1]))' "$3"
}
drawing() { draws "$1" | wc -l | tr -d ' '; }

# Pages that are not of a run, so that each engine is up before and after; and a
# run of the first terminal that is over, to ask about all runs with.
settles() {
    web "$one" open "$shop_at/own/" >/dev/null
    [ -z "$chrome" ] || web "$two" open --chrome "$shop_at/own/" >/dev/null
    looks=$(web "$one" swarm start --name looks | handle)
    web "$one" swarm close "$looks" >/dev/null
    sleep 3
    for engine in $engines; do eval "base_$engine=$(drawing "$engine")"; done
    echo "        before any run: ${base_webkit} WebKit and ${base_chrome:-0} Chrome processes draw pages"
}

fewer() { [ "$(drawing "$1")" -le "$2" ]; }
# nothing_left WHAT [STORES]: all is as before the runs, but for so many places for
# logins of pages that the person has.
nothing_left() {
    is "$(told_of "$one" "$looks" '[it["all_runs"][k] for k in ("running", "stores", "due_ms")]')" "$1: no task runs, no logins are held, nothing is due" "[0, ${2:-0}, None]"
    for engine in $engines; do
        eval "base=\$base_$engine"
        began=$(now)
        until_so fewer "$engine" "$((base + ${2:-0}))" || true
        n=$(drawing "$engine")
        [ "$n" -le "$((base + ${2:-0}))" ] && ok "$1: $n $engine processes draw pages, as before, $(($(now) - began)) ms later" ||
            no "$1: as many $engine processes draw pages as before, $base" "$n: $(draws "$engine" | tr '\n' ' ')"
    done
}
