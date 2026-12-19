#!/bin/sh
# Claude Code status line that also shows the session in Nyx's status bar.
#
# Claude Code runs this with the session as JSON on stdin and shows what it
# prints. The same text (model, context use, session cost and, when Claude
# Code reports them, rate-limit use) goes to Nyx as the status segment
# `claude` of the pane Claude Code runs in.
#
# Enable it in ~/.claude/settings.json:
#   "statusLine": { "type": "command", "command": "/path/to/nyx/scripts/statusline-nyx.sh" }
#
# Needs jq. Field names follow https://code.claude.com/docs/en/statusline

dir=$(dirname "$0")

text=$(jq -r '
  # Each field is read on its own: a missing field, or one of an unexpected
  # type, drops only that field, never the whole line.
  def num: if type == "number" then . elif type == "string" then (tonumber? // null) else null end;
  def str: if type == "string" then select(. != "") elif type == "number" then tostring else empty end;
  def pct: num | if . == null then empty else (floor | tostring) + "%" end;
  # Two decimals ($1.50); an amount under half a cent shows as <$0.01.
  def money: num
    | if . == null or . < 0 then empty
      elif . > 0 and . < 0.005 then "<$0.01"
      else ((. * 100 + 0.5) | floor) as $c
        | ($c % 100) as $cents
        | "$" + (($c - $cents) / 100 | tostring) + "." + (if $cents < 10 then "0" else "" end) + ($cents | tostring)
      end;
  def field(f): [try f catch empty][0] // empty;
  [
    field(.model.display_name | str),
    field(.context_window.used_percentage | pct | "ctx " + .),
    field(.cost.total_cost_usd | money),
    field(.rate_limits.five_hour.used_percentage | pct | "5h " + .),
    field(.rate_limits.seven_day.used_percentage | pct | "7d " + .)
  ] | join(" · ")
' 2>/dev/null)

# What Claude Code shows in its own status line.
printf '%s\n' "$text"

"$dir/nyx-segment.sh" claude "$text"
