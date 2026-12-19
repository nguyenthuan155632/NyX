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
  def pct: if . == null then empty else (. | floor | tostring) + "%" end;
  [
    (.model.display_name // empty),
    (.context_window.used_percentage | pct | "ctx " + .),
    (.cost.total_cost_usd // empty | "$" + ((. * 100 | round) / 100 | tostring)),
    (.rate_limits.five_hour.used_percentage | pct | "5h " + .),
    (.rate_limits.seven_day.used_percentage | pct | "7d " + .)
  ] | join(" · ")
' 2>/dev/null)

# What Claude Code shows in its own status line.
printf '%s\n' "$text"

"$dir/nyx-segment.sh" claude "$text"
