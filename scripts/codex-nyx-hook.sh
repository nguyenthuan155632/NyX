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
event=$(printf '%s' "$input" | jq -r '.hook_event_name // empty' 2>/dev/null)
if [ "$event" = "SessionEnd" ]; then
  "$dir/nyx-segment.sh" codex ""
  exit 0
fi
model=$(printf '%s' "$input" | jq -r '.model // empty' 2>/dev/null)
transcript=$(printf '%s' "$input" | jq -r '.transcript_path // empty' 2>/dev/null)

usage='{}'
if [ -n "$transcript" ] && [ -r "$transcript" ]; then
  usage=$(grep '"token_count"' "$transcript" | tail -n 1)
  [ -n "$usage" ] || usage='{}'
fi

text=$(printf '%s' "$usage" | jq -r --arg model "$model" '
  def pct: if . == null then empty else (. | floor | tostring) + "%" end;
  # 300 -> "5h", 10080 -> "7d".
  def window:
    if . == null then "limit"
    elif . % 1440 == 0 then "\(. / 1440)d"
    elif . % 60 == 0 then "\(. / 60)h"
    else "\(.)m" end;
  def limit: select(. != null and .used_percent != null)
    | (.window_minutes | window) + " " + (.used_percent | pct);
  (.payload // {}) as $p
  | ($p.info // {}) as $i
  | [
      (if $model != "" then $model else empty end),
      (if ($i.model_context_window // 0) > 0 and $i.last_token_usage.total_tokens != null
       then $i.last_token_usage.total_tokens * 100 / $i.model_context_window | pct | "ctx " + .
       else empty end),
      ($p.rate_limits.primary | limit),
      ($p.rate_limits.secondary | limit)
    ]
  | join(" · ")
' 2>/dev/null)

"$dir/nyx-segment.sh" codex "$text"
exit 0
