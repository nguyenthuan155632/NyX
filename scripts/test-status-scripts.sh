#!/bin/sh
# Checks the status segment scripts against the sample data in fixtures/.
# Usage: scripts/test-status-scripts.sh   (needs jq)
set -u
# Run inside NyX, these would send the test segments to a real pane.
unset NYX_PANE NYX_SOCKET NYX_BIN
dir=$(cd "$(dirname "$0")" && pwd)
fx=$dir/fixtures
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fails=0

# Decoded segment text the script wrote, or "<none>".
segment() {
  [ -s "$NYX_STATUS_TTY" ] || {
    echo "<none>"
    return
  }
  sed 's/^.*SetUserVar=nyx_status_[a-z]*=//; s/.$//' "$NYX_STATUS_TTY" | base64 -d
}

check() {
  if [ "$2" = "$3" ]; then
    echo "ok   $1"
  else
    echo "FAIL $1: got '$2', want '$3'"
    fails=$((fails + 1))
  fi
}

export NYX_STATUS_TTY="$tmp/tty"

: >"$NYX_STATUS_TTY"
out=$("$dir/statusline-nyx.sh" <"$fx/claude-statusline.json")
check "claude: status line" "$out" "Opus · ctx 8% · \$1.23 · 5h 23% · 7d 41%"
check "claude: segment" "$(segment)" "$out"

: >"$NYX_STATUS_TTY"
out=$(echo '{"model":{"display_name":"Sonnet"},"context_window":{"used_percentage":null}}' |
  "$dir/statusline-nyx.sh")
check "claude: absent fields" "$out" "Sonnet"

: >"$NYX_STATUS_TTY"
out=$("$dir/statusline-nyx.sh" <"$fx/claude-statusline-odd-types.json")
check "claude: odd field types drop or coerce one field" "$out" "Sonnet · ctx 8% · \$1.50"
check "claude: odd field types segment" "$(segment)" "$out"

money() {
  echo "{\"cost\":{\"total_cost_usd\":$1}}" | "$dir/statusline-nyx.sh"
}
check "claude: cost two decimals" "$(money 1.5)" "\$1.50"
check "claude: cost rounds" "$(money 12.345)" "\$12.35"
check "claude: cost zero" "$(money 0)" "\$0.00"
check "claude: small cost not shown as zero" "$(money 0.004)" "<\$0.01"
check "claude: cost under a dollar" "$(money 0.07)" "\$0.07"
check "claude: cost as text" "$(money '"0.5"')" "\$0.50"
check "claude: cost not a number" "$(money '"free"')" ""

: >"$NYX_STATUS_TTY"
out=$(echo '{"model":"Opus","context_window":{"used_percentage":12}}' | "$dir/statusline-nyx.sh")
check "claude: model not an object" "$out" "ctx 12%"

out=$(echo 'not json' | "$dir/statusline-nyx.sh")
check "claude: input not JSON" "$out" ""

: >"$NYX_STATUS_TTY"
"$dir/nyx-segment.sh" build "a b"
check "nyx-segment" "$(segment)" "a b"

: >"$NYX_STATUS_TTY"
"$dir/nyx-segment.sh" build ""
check "nyx-segment clears" "$(cat "$NYX_STATUS_TTY")" "$(printf '\033]1337;SetUserVar=nyx_status_build=\007')"

# In a pane of NyX the limits go to it, beside the segment.
cat >"$tmp/nyx" <<'EOF'
#!/bin/sh
echo "$*" >>"$NYX_SOCKET"
[ "$1" = segment ] || jq -c .rate_limits.seven_day >>"$NYX_SOCKET"
EOF
chmod +x "$tmp/nyx"
out=$(unset NYX_STATUS_TTY
  NYX_PANE=1:2 NYX_SOCKET="$tmp/told" NYX_BIN="$tmp/nyx" "$dir/statusline-nyx.sh" <"$fx/claude-statusline.json")
check "claude: status line in a pane" "$out" "Opus · ctx 8% · \$1.23 · 5h 23% · 7d 41%"
check "claude: limits for NyX" "$(cat "$tmp/told")" "segment claude $out
agent claude StatusLine
{\"used_percentage\":41.2,\"resets_at\":1738857600}"

# Outside NyX nothing is written.
unset NYX_STATUS_TTY
out=$(TERM_PROGRAM=other "$dir/nyx-segment.sh" build x 2>&1)
check "outside NyX" "$out" ""

[ "$fails" -eq 0 ]
