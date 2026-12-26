#!/bin/sh
# Checks Browser Swarm in the real app: docs/browser-swarm.md.
#
#   scripts/bundle.sh                        first, it runs target/NyX.app
#   scripts/swarm-check.sh DIR               all of it but hands, three minutes
#   scripts/swarm-check.sh DIR sessions      only that each session is apart
#   scripts/swarm-check.sh DIR scenarios     only runs: what goes on when, results
#   scripts/swarm-check.sh DIR control       only pausing and stopping, and that
#                                            nothing is left of a run then
#   scripts/swarm-check.sh DIR hands         the buttons of the list of workers,
#                                            which only a debug build can have
#                                            pressed: cargo build first
#   NYX_SWARM_KEEP=1 scripts/swarm-check.sh DIR   leave the app open at the end
#
# It starts a NyX of its own (see scripts/swarm/lab.sh). A window opens; leave it
# alone until it is gone. DIR is to be new, or one of an earlier check, and to
# have a short path.
set -eu
cd "$(dirname "$0")/.."
case $#:${2:-all} in
    1:* | 2:sessions | 2:scenarios | 2:control) ;;
    2:hands) NYX_SWARM_BUILD=target/debug/nyx ;;
    *) sed -n '2,19p' "$0"; exit 2 ;;
esac
part=${2:-all}
. scripts/swarm/lab.sh
case $part in all | sessions) . scripts/swarm/sessions.sh ;; esac
case $part in all | scenarios) . scripts/swarm/scenarios.sh ;; esac
case $part in all | control) . scripts/swarm/control.sh ;; esac
case $part in hands) . scripts/swarm/hands.sh ;; esac
ends
