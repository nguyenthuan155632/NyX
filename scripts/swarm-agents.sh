#!/bin/sh
# Has an agent test the shop of tools/swarmshop with subagents of its own, by
# skills/nyx-web/swarm.md, in a NyX of its own: is the skill enough, do the
# helpers work at the same time, and does the agent get what came of it?
#
#   scripts/bundle.sh                              first, it runs target/NyX.app
#   scripts/swarm-agents.sh DIR claude [MODEL [HELPERS' MODEL]]
#   scripts/swarm-agents.sh DIR codex [MODEL [HELPERS' MODEL]]
#   NYX_SWARM_JOBS=4 scripts/swarm-agents.sh DIR claude
#
# The last one measures it, with eight tests and four at once, for
# docs/browser-swarm-benchmark.md; what it finds stays in DIR/parts.
#
# This is paid for: one agent and three subagents, or eight, some minutes. DIR is as for
# swarm-check.sh. In DIR/out are then: said, all that the client printed; calls,
# each `nyx web` with when it began and ended; results.json.
#
# The client works in DIR/work, with your login and none of your settings, hooks
# and servers. claude may run `nyx web` and no other command. codex runs any, in its
# sandbox, which it may not ask to leave: they write in DIR/work only, but have the
# network, as that is how its sandbox lets a command reach a socket.
set -eu
cd "$(dirname "$0")/.."
client=${2:-}
case $client in
    claude) model=${3:-sonnet} small=${4:-haiku} ;;
    codex) model=${3:-gpt-6.2-sol} small=${4:-gpt-6-luna} ;;
    *) sed -n '2,21p' "$0"; exit 2 ;;
esac
jobs=${NYX_SWARM_JOBS:-}
command -v "$client" >/dev/null || { echo "no $client here"; exit 2; }
. scripts/swarm/lab.sh
. scripts/swarm/workers.sh

# `nyx` is the one that is tried, also where a shell sets its own PATH, and each
# call is written down.
mkdir -p "$dir/bin" "$dir/zsh"
rm -rf "$dir/work"
mkdir -p "$dir/work/skills"
cp -R skills/nyx-web "$dir/work/skills/nyx-web"
cat > "$dir/bin/nyx" <<END
#!/bin/sh
ms() { perl -MTime::HiRes=time -e 'printf "%d", time * 1000'; }
at=\$(ms)
HOME="$home" "$nyx" "\$@"
code=\$?
printf '%s\t%s\t%s\t%s\n' "\$at" "\$(ms)" "\${CODEX_THREAD_ID:-}" "\$(printf '%s ' "\$@" | tr '\n\t' '  ')" >> "$dir/out/calls"
exit \$code
END
chmod +x "$dir/bin/nyx"
for rc in .zshrc .zprofile; do echo "export PATH=\"$dir/bin:\$PATH\"" > "$dir/zsh/$rc"; done
: > "$dir/out/calls"

how=
[ "$client" != claude ] || how=", with the model $small"
if [ -n "$jobs" ]; then
    "$PYTHON" scripts/swarm/agentbench.py reset "$shop_at" 300
    "$PYTHON" scripts/swarm/agentbench.py ask "$jobs" "$shop_at" "$how" > "$dir/out/asked"
else
reset sign-in "seed=47&delay=150"
reset find "seed=47&delay=150"
reset twice "seed=47&delay=150&double=1"
cat > "$dir/out/asked" <<END
You are in a terminal of NyX. Follow skills/nyx-web/swarm.md, which stands in this folder: you plan, and a subagent of yours does each scenario. Do not drive a page yourself.

Test a shop with these three scenarios, in a run of the suite shop-v1 with two at a time, in WebKit. Make all three sessions, then start all three subagents at once$how; the third has to wait for its turn.

1. login: sign in at $shop_at/sign-in/login as user ada with access code ada-code. The page has to say whose account it is.
2. search: search the list at $shop_at/find/ for SKU-107. It has to be found. After Clear all 24 items have to be listed again.
3. double-order: sign in at $shop_at/twice/login as user grace with access code grace-code, open $shop_at/twice/checkout, and click Place order twice before the first answer, with one command: click REF --double. Then $shop_at/twice/orders has to say order_count = 1.

A mistake in the shop is something to report, not to work around. When all subagents are done, read the results from NyX, close the run, and answer with a line for each scenario: its name, its outcome, and for one that failed what was expected and what was there.
END
fi

. "$dir/panes/$one"
# As if typed in the first terminal of that NyX, and not in the one of this script.
within() {
    (cd "$dir/work" && for name in $(env | sed -n 's/^\(CLAUDE[A-Z_]*\)=.*/\1/p'); do unset "$name"; done
        PATH="$dir/bin:$PATH" ZDOTDIR="$dir/zsh" NYX_PANE="$pane" NYX_SOCKET="$socket" NYX_BIN="$dir/bin/nyx" exec "$@")
}
echo "$client, $model with $small for its subagents"
if [ -n "$jobs" ]; then
    "$PYTHON" scripts/swarm/meter.py "$app" "$socket" "$dir/out/meter" on &
    others="$others $!"
    sleep 1
fi
began=$(now)
case $client in
    claude) within claude -p "$(cat "$dir/out/asked")" --model "$model" --effort low \
        --allowedTools "Agent" "Read" "Bash(nyx web *)" --permission-prompts none \
        --setting-sources "" --strict-mcp-config --no-session-persistence --max-budget-usd 3 \
        --output-format stream-json --verbose --forward-subagent-text \
        < /dev/null > "$dir/out/said" 2> "$dir/out/errors" & ;;
    codex) within codex exec --subagents -m "$model" --effort low -s workspace-write \
        --ignore-user-config --skip-git-repo-check --ephemeral --json \
        -c 'approval_policy="never"' -c sandbox_workspace_write.network_access=true \
        -c "agents.default_subagent_model=\"$small\"" \
        -c 'agents.default_subagent_reasoning_effort="low"' -o "$dir/out/answer" \
        "$(cat "$dir/out/asked")" < /dev/null > "$dir/out/said" 2> "$dir/out/errors" & ;;
esac
asked=$!
others="$others $asked"
# Twenty minutes at most.
n=0
while kill -0 "$asked" 2>/dev/null && [ $n -lt 1200 ]; do sleep 1; n=$((n + 1)); done
kill "$asked" 2>/dev/null && no "it ends by itself" "still at work after $n s"
wait "$asked" && ended=0 || ended=$?
stopped=$(now)
echo "        it took $((stopped - began)) ms and ended with $ended"

"$PYTHON" scripts/swarm/heard.py "$client" "$dir/out"
suite=$(sed -n 's/.*session create .*--swarm \([^ ]*\) .*/\1/p' "$dir/out/calls" | head -1)
[ -n "$suite" ] || { no "it made sessions" "$(tail -3 "$dir/out/calls" "$dir/out/errors")"; ends; }
file="$dir/out/results.json"
has "$(web "$one" swarm results "$suite" --out "$file")" "NyX has the results" "written to"
echo "        $(told "$file" '"\n        ".join("%-14s %-10s %-3s %6s to %6s ms, %2s commands, asked at %s ms" % (r["task"], r["outcome"], r["worker"], r["started_ms"], r["ended_ms"], r["commands"], r["asked_ms"]) for r in rows)')"
if [ -n "$jobs" ]; then
    # What stands in DIR/out is gone with the next try.
    mkdir -p "$dir/parts/results"
    kept="$dir/parts/agents-$client-$jobs"
    cp "$file" "$dir/parts/results/agents-$client-$jobs.json"
    cp "$dir/out/said" "$kept.said"
    cp "$dir/out/calls" "$kept.calls"
    "$PYTHON" scripts/swarm/agentbench.py told "$dir/out" "$kept.json" "$client" "$model" "$small" "$jobs" "$began" "$stopped"
    ends
    exit
fi
is "$(told "$file" 'sorted((r["task"], r["outcome"]) for r in rows)')" "each has the outcome it is to have" "[('double-order', 'failed'), ('login', 'passed'), ('search', 'passed')]"
is "$(told "$file" '[of(task)["storage"] for task in ("login", "double-order")]')" "the two that sign in as two users have logins of their own" "['isolated', 'isolated']"
is "$(told "$file" 'at_once()')" "most at once" 2
t=$(told "$file" 'together()')
[ "$t" -gt 0 ] && ok "two went on together for $t ms" || no "two went on together" "$t ms"
has "$(told "$file" 'max(r["started_ms"] - r["asked_ms"] for r in rows) > 0')" "one had to wait for its turn" True
ends
