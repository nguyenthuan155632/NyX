#!/bin/bash
# The hook that waits: ends with 2 as soon as the lab writes the flag for this seat.
L=${LAB:?}
cat >/dev/null
echo "$(date +%s) wake-start $$ $LAB_TAG" >> $L/wake.log
f=$L/flag.$LAB_TAG
n0=$(cat "$f" 2>/dev/null)
while [ "$(cat "$f" 2>/dev/null)" = "$n0" ]; do sleep .2; done
echo "NyX Council: something is waiting for you. Run: nyx council inbox ($(cat "$f"))" >&2
echo "$(date +%s) wake-end $$ $LAB_TAG" >> $L/wake.log
exit 2
