#!/bin/sh
# Compares `nyx web` with automation by screenshots, on local pages in WebKit
# and in Chrome: docs/browser-benchmark.md.
#
#   scripts/compare-web.sh DIR                      all of it
#   scripts/compare-web.sh DIR chrome-login sight   only these parts
#   scripts/compare-web.sh DIR report               only the report anew
#   NYX_COMPARE_RUNS=1 scripts/compare-web.sh DIR   a quick look
#
# Writes DIR/report.html, results.json and results.md, with what earlier runs
# left in DIR/parts. Run nothing else beside it: it measures time.
set -eu
cd "$(dirname "$0")/.."
[ $# -ge 1 ] || { sed -n '2,11p' "$0"; exit 2; }
mkdir -p "$1/parts" "$1/logs"
dir=$(cd "$1" && pwd)
shift
# The NyX this may be typed in is not to be touched.
unset NYX_BIN NYX_PANE
export NYX_COMPARE="$dir"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" CARGO_INCREMENTAL=0

tasks="login form long late sparse shifting canvas motion complex repeat unchanged"
if [ $# -eq 0 ]; then
    set -- sight
    for engine in webkit chrome; do
        for task in $tasks; do set -- "$@" "$engine-$task"; done
    done
fi

cargo build --release -q -p nyx-sight --example measure
cargo test --release -q -p nyx --bin nyx --test webkit --no-run

for part in "$@"; do
    # Only the end again, with the numbers that are there.
    [ "$part" = report ] && continue
    log="$dir/logs/$part.log"
    began=$(date +%s)
    case $part in
        sight) cargo run --release -q -p nyx-sight --example measure -- --json "$dir/parts/sight.json" ;;
        webkit-*) cargo test --release -q -p nyx --test webkit -- --ignored "compare-${part#webkit-}" ;;
        chrome-*) NYX_COMPARE_TASKS="${part#chrome-}" cargo test --release -q -p nyx --bin nyx compare_in_chrome -- --ignored --nocapture ;;
        *) echo "no part is called $part; they are sight, report, and webkit- or chrome- with one of: $tasks" >&2; exit 2 ;;
    esac > "$log" 2>&1 || { echo "$part failed:" >&2; tail -20 "$log" >&2; exit 1; }
    echo "$part: $(($(date +%s) - began)) s"
done
cargo test --release -q -p nyx --bin nyx compare_report -- --ignored --nocapture
