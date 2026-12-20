#!/bin/sh
# Set or clear a segment of NyX's status bar for the pane this runs in.
#
# Usage: nyx-segment.sh <key> [text]
#   With no text (or empty text) the segment is cleared.
#
# In a pane of a NyX that sets NYX_PANE, NYX_SOCKET and NYX_BIN, this runs
# `$NYX_BIN segment <key> [text]`, which hands the segment to the app over
# its socket. The terminal is left alone: a sequence written to it from here
# can land in the middle of one the program in the pane is writing, and
# garble both.
#
# Otherwise (an older NyX, or a development build that does not listen on
# the socket) it writes OSC 1337 SetUserVar to /dev/tty, or, when this runs
# without a controlling terminal (as status line and hook commands of coding
# agents often do), to the terminal of the nearest ancestor process that has
# one. Set NYX_STATUS_TTY to write it to that file instead, whatever the
# environment (for testing). Outside NyX it does nothing.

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

if [ -z "${NYX_STATUS_TTY-}" ] && [ -n "${NYX_PANE-}" ] && [ -n "${NYX_SOCKET-}" ] &&
  [ -n "${NYX_BIN-}" ] && [ -x "$NYX_BIN" ]; then
  "$NYX_BIN" segment "$key" "$text" 2>/dev/null
  exit 0
fi

case "$TERM_PROGRAM" in
  nyx | Nyx) ;;
  *) [ -n "$NYX_STATUS_TTY" ] || exit 0 ;;
esac
tty=$(tty_path) || exit 0
value=$(printf '%s' "$text" | base64 | tr -d '\n')
printf '\033]1337;SetUserVar=nyx_status_%s=%s\007' "$key" "$value" >>"$tty" 2>/dev/null
exit 0
