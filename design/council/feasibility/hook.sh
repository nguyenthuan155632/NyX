#!/bin/bash
# logs the input; prints what out/<client>.<event> holds, once if it is there
c=$1; e=$2; L=${LAB:?}; in=$(cat)
printf '%s %s %s\n' "$(date +%s.%N)" "$c.$e" "$(echo "$in" | tr '\n' ' ' | cut -c1-900)" >> $L/hooks.log
printf 'env %s NYX_PANE=%s LAB=%s SOCK=%s ppid=%s\n' "$c.$e" "$NYX_PANE" "$LAB_TAG" "$CLAUDE_CODE_MESSAGING_SOCKET" "$(ps -o ppid= -p $PPID | tr -d ' ')" >> $L/hookenv.log
f=$L/out/$c.$e; if [ -f "$f" ]; then cat "$f"; rm -f "$f"; fi; exit 0
