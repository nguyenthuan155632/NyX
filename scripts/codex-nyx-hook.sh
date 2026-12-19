#!/bin/sh
# Codex hook that shows the session in Nyx's status bar.
#
# Codex runs hooks with a JSON object on stdin that names the model and the
# session's transcript (its rollout file). The rollout records token use and
# the rate-limit windows in `token_count` events; this reads the last one and
# sets the status segment `codex` of the pane Codex runs in, e.g.
# "gpt-5-codex · ctx 5% · 5h 6% · 7d 21%". SessionEnd clears it.
#
# Enable it in ~/.codex/config.toml (hooks are on by default; see
# `codex features list`):
#
#   [[hooks.SessionStart]]
#   [[hooks.SessionStart.hooks]]
#   type = "command"
#   command = "/path/to/nyx/scripts/codex-nyx-hook.sh"
#
# and the same for Stop (after each turn) and SessionEnd.
#
# Needs jq. Hook fields follow https://learn.chatgpt.com/docs/hooks; the
# rollout format is not documented and may change, in which case only the
# model is shown.

dir=$(dirname "$0")

input=$(cat)
# One field of the hook input as text; empty when absent or not text.
field() {
  printf '%s' "$input" | jq -r "[try (.$1 | if type == \"string\" then . else empty end) catch empty][0] // empty" 2>/dev/null
}
event=$(field hook_event_name)
if [ "$event" = "SessionEnd" ]; then
  "$dir/nyx-segment.sh" codex ""
  exit 0
fi
model=$(field model)
transcript=$(field transcript_path)

usage=''
if [ -n "$transcript" ] && [ -r "$transcript" ]; then
  usage=$(grep '"token_count"' "$transcript" | tail -n 1)
fi

# The event is parsed here, not by jq's input reader, so a line that is not
# JSON (cut short while Codex writes it) still leaves the model.
text=$(jq -nr --arg model "$model" --arg usage "$usage" '
  # Each field is read on its own: a missing field, or one of an unexpected
  # type, drops only that field, never the whole line.
  def num: if type == "number" then . elif type == "string" then (tonumber? // null) else null end;
  def pct: num | if . == null then empty else (floor | tostring) + "%" end;
  # 300 -> "5h", 10080 -> "7d".
  def window:
    num
    | if . == null or . <= 0 then "limit"
      elif . % 1440 == 0 then "\(. / 1440)d"
      elif . % 60 == 0 then "\(. / 60)h"
      else "\(.)m" end;
  def limit: select(type == "object")
    | (.used_percent | pct) as $used
    | (.window_minutes | window) + " " + $used;
  def field(f): [try f catch empty][0] // empty;
  ([try ($usage | fromjson) catch empty][0] // {}) as $event
  | (field($event.payload | select(type == "object")) // {}) as $p
  | (field($p.info | select(type == "object")) // {}) as $i
  | [
      (if $model != "" then $model else empty end),
      field(
        ($i.model_context_window | num) as $size
        | ($i.last_token_usage.total_tokens | num) as $used
        | select($size != null and $size > 0 and $used != null)
        | $used * 100 / $size | pct | "ctx " + .
      ),
      field($p.rate_limits.primary | limit),
      field($p.rate_limits.secondary | limit)
    ]
  | join(" · ")
' 2>/dev/null)

"$dir/nyx-segment.sh" codex "$text"
exit 0
