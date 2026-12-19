#!/bin/sh
# Set or clear a segment of Nyx's status bar for the pane this runs in.
#
# Usage: nyx-segment.sh <key> [text]
#   With no text (or empty text) the segment is cleared.
#
# The sequence goes to /dev/tty, or, when this runs without a controlling
# terminal (as status line and hook commands of coding agents often do), to
# the terminal of the nearest ancestor process that has one. Set
# NYX_STATUS_TTY to write it to another file instead (for testing).
# Outside Nyx (TERM_PROGRAM other than nyx) it does nothing.

key=$1
text=${2-}
[ -n "$key" ] || {
  echo "usage: $0 <key> [text]" >&2
  exit 2
}

tty_path() {
  if [ -n "$NYX_STATUS_TTY" ]; then
    printf '%s\n' "$NYX_STATUS_TTY"
    return 0
  fi
  if { : >/dev/tty; } 2>/dev/null; then
    printf '/dev/tty\n'
    return 0
  fi
  pid=$PPID
  while [ "${pid:-0}" -gt 1 ]; do
    t=$(ps -o tty= -p "$pid" 2>/dev/null | tr -d ' ')
    case "$t" in
      '' | '?' | '??') ;;
      *)
        printf '/dev/%s\n' "$t"
        return 0
        ;;
    esac
    pid=$(ps -o ppid= -p "$pid" 2>/dev/null | tr -d ' ')
  done
  return 1
}

case "$TERM_PROGRAM" in
  nyx | Nyx) ;;
  *) [ -n "$NYX_STATUS_TTY" ] || exit 0 ;;
esac
tty=$(tty_path) || exit 0
value=$(printf '%s' "$text" | base64 | tr -d '\n')
printf '\033]1337;SetUserVar=nyx_status_%s=%s\007' "$key" "$value" >>"$tty" 2>/dev/null
exit 0
