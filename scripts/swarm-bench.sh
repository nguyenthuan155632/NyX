#!/bin/sh
# Measures how much sooner a suite of browser tests is done when several go on at
# once, in the real app: docs/browser-swarm-benchmark.md.
#
#   scripts/bundle.sh                         first, it runs target/NyX.app
#   scripts/swarm-bench.sh DIR                all of it, about 35 minutes
#   scripts/swarm-bench.sh DIR webkit report  only these parts
#   NYX_SWARM_RUNS=1 scripts/swarm-bench.sh DIR webkit   a quick look
#   scripts/swarm-bench.sh DIR failures       what failed, by the results in DIR
#   scripts/swarm-bench.sh DIR only TEST      that test alone, and a second attempt
#
# The parts are webkit, webkit-fast, webkit-line, chrome, chrome-fast and report. Each
# plays sixteen tests with 1, 2, 4 and 8 at once, by scripts and without any model. It
# writes DIR/results.md and results.json, with what earlier parts left in DIR/parts.
#
# It starts a NyX of its own for each part (see scripts/swarm/lab.sh). A window opens;
# leave it alone until it is gone. Run nothing else beside it: it measures time. DIR is
# to be new, or one of an earlier time, and to have a short path.
set -eu
cd "$(dirname "$0")/.."
[ $# -ge 1 ] || { sed -n '2,20p' "$0"; exit 2; }
at=$1
shift
PYTHON=${PYTHON:-python3}
export PYTHONDONTWRITEBYTECODE=1
[ $# -gt 0 ] || set -- webkit webkit-fast webkit-line chrome chrome-fast report
test=
[ "$1" != only ] || { test=${2:?which test?}; set -- only; }

machine() {
    "$PYTHON" - <<'PY'
import json, plistlib, subprocess
said = lambda *words: subprocess.run(words, capture_output=True, text=True).stdout.strip()
def version(at, key="CFBundleShortVersionString"):
    try: return plistlib.load(open(at, "rb"))[key]
    except OSError: return None
print(json.dumps({"model": said("sysctl", "-n", "hw.model"), "chip": said("sysctl", "-n", "machdep.cpu.brand_string"),
    "cores": [int(said("sysctl", "-n", f"hw.perflevel{n}.physicalcpu") or 0) for n in (0, 1)], "memory_gb": int(said("sysctl", "-n", "hw.memsize")) >> 30,
    "macos": f"{said('sw_vers', '-productVersion')} ({said('sw_vers', '-buildVersion')})",
    "webkit": version("/System/Library/Frameworks/WebKit.framework/Resources/Info.plist", "CFBundleVersion"),
    "chrome": version("/Applications/Google Chrome.app/Contents/Info.plist")}))
PY
}

for part in "$@"; do
    case $part in
        report | failures) "$PYTHON" scripts/swarm/benchtold.py "$part" "$at"; continue ;;
        webkit | webkit-fast | webkit-line | only) ;;
        chrome | chrome-fast) [ -d "/Applications/Google Chrome.app" ] || { echo "$part: no Chrome here"; continue; } ;;
        *) echo "no part is called $part; they are webkit, webkit-fast, webkit-line, chrome, chrome-fast and report" >&2; exit 2 ;;
    esac
    runs=${NYX_SWARM_RUNS:-5}
    began=$(date +%s)
    # The NyX of a part ends with it.
    (
        set -- "$at"
        . scripts/swarm/lab.sh
        . scripts/swarm/workers.sh
        . "$dir/panes/$one"
        LAB_MACHINE=$(machine) LAB_BUILD=$(git describe --always --dirty --abbrev=7)
        export LAB_MACHINE LAB_BUILD LAB_NYX="$nyx" LAB_HOME="$home" LAB_SOCKET="$socket" LAB_PANE="$pane" LAB_APP="$app" LAB_SHOP="$shop_at" LAB_LOG="$dir/out/shop"
        if [ "$part" = only ]; then
            "$PYTHON" scripts/swarm/bench.py only "$test" "$dir"
        else
            "$PYTHON" scripts/swarm/bench.py part "$part" "$dir" "$runs"
        fi
    )
    echo "$part: $(($(date +%s) - began)) s"
done
