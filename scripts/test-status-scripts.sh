#!/bin/sh
# Checks the status segment scripts against the sample data in fixtures/.
# Usage: scripts/test-status-scripts.sh   (needs jq)
set -u
# Run inside Nyx, these would send the test segments to a real pane.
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
printf '{"hook_event_name":"Stop","model":"gpt-6-luna","transcript_path":"%s"}' \
  "$fx/codex-rollout.jsonl" | "$dir/codex-nyx-hook.sh"
check "codex: stop" "$(segment)" "gpt-6-luna · ctx 4% · 5h 6% · 7d 21%"

: >"$NYX_STATUS_TTY"
echo '{"hook_event_name":"SessionStart","model":"gpt-6-luna","transcript_path":null}' |
  "$dir/codex-nyx-hook.sh"
check "codex: no transcript yet" "$(segment)" "gpt-6-luna"

: >"$NYX_STATUS_TTY"
printf '{"hook_event_name":"Stop","model":"gpt-6-luna","transcript_path":"%s"}' \
  "$fx/codex-rollout-odd-types.jsonl" | "$dir/codex-nyx-hook.sh"
check "codex: odd field types" "$(segment)" "gpt-6-luna · ctx 5% · 5h 6%"

: >"$NYX_STATUS_TTY"
printf '{"hook_event_name":"Stop","model":"gpt-6-luna","transcript_path":"%s"}' \
  "$fx/codex-rollout-truncated.jsonl" | "$dir/codex-nyx-hook.sh"
check "codex: event cut short keeps the model" "$(segment)" "gpt-6-luna"

: >"$NYX_STATUS_TTY"
echo '{"hook_event_name":"Stop","model":{"id":"x"},"transcript_path":7}' | "$dir/codex-nyx-hook.sh"
check "codex: odd input types" "$(segment)" ""

: >"$NYX_STATUS_TTY"
echo '{"hook_event_name":"SessionEnd"}' | "$dir/codex-nyx-hook.sh"
check "codex: session end clears" "$(cat "$NYX_STATUS_TTY")" "$(printf '\033]1337;SetUserVar=nyx_status_codex=\007')"

: >"$NYX_STATUS_TTY"
"$dir/nyx-segment.sh" build "a b"
check "nyx-segment" "$(segment)" "a b"

# Outside Nyx nothing is written.
unset NYX_STATUS_TTY
out=$(TERM_PROGRAM=other "$dir/nyx-segment.sh" build x 2>&1)
check "outside Nyx" "$out" ""

[ "$fails" -eq 0 ]
