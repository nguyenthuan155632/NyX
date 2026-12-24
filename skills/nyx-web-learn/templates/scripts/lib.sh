#!/bin/bash
# Helpers to drive a page with `nyx web` by label, not by reference.
# Always in Chrome: there the person is asked nothing, so a script runs through.
# Shared by all drive-* skills: change the template, not a copy.
export LC_ALL=en_US.UTF-8
[ -n "${NYX_PANE:-}" ] || { echo "error  not inside NyX" >&2; exit 1; }

nw_fail() { echo "FAILED  $*" >&2; exit 1; }

# Prints a reply that is not ok and returns 1
nw_check() {
  case "$1" in
    ok*) return 0 ;;
    *) echo "$1" | head -3 >&2; return 1 ;;
  esac
}

# nw_ref LABEL: the reference of the first element whose name starts with LABEL
nw_ref() {
  nyx web read --find "$1" | awk -v l="$1" '
    { s = $0
      while (match(s, /\[e[0-9]+ /)) {
        r = substr(s, RSTART + 1, RLENGTH - 2); s = substr(s, RSTART + RLENGTH)
        if (!f && index(s, l) == 1) { print r; f = 1 }
      } }'
}

nw_has() { ! nyx web read --find "$1" | head -1 | grep -q 'no match for'; }

# nw_click LABEL [nyx option...]
nw_click() {
  local label=$1 ref; shift
  ref=$(nw_ref "$label")
  [ -n "$ref" ] || { echo "no element is called “$label”" >&2; return 1; }
  nw_check "$(nyx web click "$ref" "$@")"
}

nw_go() { local l; for l in "$@"; do nw_click "$l" || nw_fail "at “$l”"; done; }

# nw_dismiss LABEL...: click those that are there, until none is
nw_dismiss() {
  local round l found
  for round in 1 2 3 4; do
    found=
    for l in "$@"; do
      [ -n "$(nw_ref "$l")" ] || continue
      nw_click "$l" --timeout 5 && found=1
      nyx web wait --quiet --timeout 3 >/dev/null
    done
    [ -n "$found" ] || return 0
  done
}

# nw_open URL TEXT: open it in Chrome and wait for TEXT
nw_open() {
  nw_check "$(nyx web open --chrome "$1" --until-text "$2" --timeout 45)" || nw_fail "open $1"
  nyx web wait --quiet --timeout 8 >/dev/null
}

# nw_point TEXT: X,Y of TEXT as it is drawn, for what has no reference
nw_point() { nyx web read --ocr | awk -v t="$1" 'index($0, t) && !f { print $1; f = 1 }'; }

# nw_until REGEX SECONDS: the first line of the page that matches
nw_until() {
  local end=$((SECONDS + $2)) line
  while :; do
    line=$(nyx web read | grep -E -m1 "$1") && { echo "$line"; return 0; }
    [ $SECONDS -lt $end ] || return 1
    nyx web wait --changed --timeout 2 >/dev/null
  done
}

# --- A file upload with a result on the page -------------------------------------
# Settings: URL READY (text) NOTICES=() DIRECT (element that takes a file by itself)
# OPEN=() (labels up to the dialog) PICK (words on a file button without a reference)
# ACCEPTED (regex) REJECTED (regex) PLACE BACK (labels that end the dialog)

up_give() { # FILE: prints the reply
  local ref point
  if [ -n "${DIRECT:-}" ]; then ref=$(nw_ref "$DIRECT"); fi
  if [ -n "${ref:-}" ]; then nyx web click "$ref" --file "$1" --timeout 30; return; fi
  if ! nw_has "$PICK"; then
    local l; for l in "${OPEN[@]}"; do nw_click "$l" --timeout 10 || return; done
    nw_until "$PICK" 10 >/dev/null || { echo "error  “$PICK” did not appear"; return; }
  fi
  nyx web wait --quiet --timeout 3 >/dev/null
  point=$(nw_point "$PICK")
  [ -n "$point" ] || { echo "error  “$PICK” is not in view"; return; }
  nyx web click --at "$point" --file "$1" --timeout 30
}

up_result() { # FILE
  local name start=$SECONDS line verdict=ACCEPTED button=$PLACE
  name=$(basename "$1")
  line=$(nw_until "$ACCEPTED|$REJECTED" "$LIMIT") || { echo "NO RESULT  $name  after ${LIMIT}s"; return 1; }
  if echo "$line" | grep -qE "$REJECTED"; then verdict=REJECTED button=$BACK; fi
  echo "$verdict  $name  $((SECONDS - start))s  $line"
  if [ -n "$SHOTS" ]; then
    nyx web wait --changed --timeout 2 >/dev/null # the pictures come after the text
    nyx web shot --small "$SHOTS/$name.png" | head -1
  fi
  nw_click "$button" --until-gone "$line" --timeout 15 || return 1
}

nw_upload_main() {
  local fresh= reply file status
  SHOTS= LIMIT=90
  while [ $# -gt 0 ]; do
    case "$1" in
      --shots) SHOTS=$2; mkdir -p "$SHOTS"; shift ;;
      --limit) LIMIT=$2; shift ;;
      --url) URL=$2; shift ;;
      --fresh) fresh=1 ;;
      -*) echo "options: --fresh --shots DIR --limit SECONDS --url URL" >&2; exit 2 ;;
      *) break ;;
    esac
    shift
  done
  [ $# -gt 0 ] || { echo "give at least one file" >&2; exit 2; }
  for file in "$@"; do [ -f "$file" ] || { echo "no such file: $file" >&2; exit 2; }; done

  status=$(nyx web status)
  if [ -n "$fresh" ] || ! echo "$status" | grep -qF "${URL%%\?*}" || ! echo "$status" | grep -q 'is in Chrome'; then
    nw_open "$URL" "$READY"
  fi
  nw_dismiss ${NOTICES[@]+"${NOTICES[@]}"}

  while [ $# -gt 0 ]; do
    reply=$(up_give "$1")
    case "$reply" in
      *"another size now"*) continue ;; # the pane was resized: nothing was given yet
      *"asked for no file"*) nw_fail "the page asked for no file" ;;
      ok*|*"not settled"*) ;;
      *) echo "$reply" | head -3; exit 1 ;;
    esac
    up_result "$1" || exit 1
    shift
  done
}
