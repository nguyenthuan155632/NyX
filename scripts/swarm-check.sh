#!/bin/sh
# Checks Browser Swarm in the real app: docs/browser-swarm.md.
#
#   scripts/bundle.sh                        first, it runs target/NyX.app
#   scripts/swarm-check.sh DIR               all of it, two minutes
#   scripts/swarm-check.sh DIR sessions      only that each session is apart
#   scripts/swarm-check.sh DIR scenarios     only runs: what goes on when, results
#   NYX_SWARM_KEEP=1 scripts/swarm-check.sh DIR   leave the app open at the end
#
# It starts a NyX of its own (see scripts/swarm/lab.sh). A window opens; leave it
# alone until it is gone. DIR is to be new, or one of an earlier check, and to
# have a short path.
set -eu
cd "$(dirname "$0")/.."
case $#:${2:-all} in
    1:* | 2:sessions | 2:scenarios) ;;
    *) sed -n '2,14p' "$0"; exit 2 ;;
esac
part=${2:-all}
. scripts/swarm/lab.sh
[ "$part" = scenarios ] || . scripts/swarm/sessions.sh
[ "$part" = sessions ] || . scripts/swarm/scenarios.sh
ends
