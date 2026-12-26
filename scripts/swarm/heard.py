"""What came of scripts/swarm-agents.sh: heard.py claude|codex DIR/out

Tells from what the client printed which subagents it started, with which model,
and what it answered; and from the calls of `nyx web` how much of the time those
of two sessions were under way or took turns.
"""

import json
import re
import sys
from collections import Counter

client, out = sys.argv[1:]


def lines(name):
    with open(f"{out}/{name}", encoding="utf-8", errors="replace") as file:
        return file.read().splitlines()


events = []
for line in lines("said"):
    try:
        events.append(json.loads(line))
    except ValueError:
        pass

if client == "claude":
    models, spawned, calls = {}, [], Counter()
    for event in events:
        parent = event.get("parent_tool_use_id")
        message = event.get("message") or {}
        if event.get("type") == "assistant":
            models.setdefault(parent, message.get("model"))
            for part in message.get("content", []):
                if part.get("type") == "tool_use":
                    calls[parent, part["name"]] += 1
                    if part["name"] in ("Agent", "Task"):
                        spawned.append((message.get("id"), part["id"], part["input"]))
        if event.get("type") == "result":
            print(f"        {event.get('num_turns')} turns, {event.get('duration_ms')} ms, {event.get('total_cost_usd'):.2f} USD")
            print("        denied:", len(event.get("permission_denials", [])))
            print("        it answered:\n" + "\n".join("          " + line for line in str(event.get("result")).splitlines()))
    print(f"        {len(spawned)} subagents, in {len({m for m, _, _ in spawned})} message(s); the agent is {models.get(None)}")
    for _, id, given in spawned:
        handles = re.findall(r"\bs_[a-z0-9_-]+-[0-9a-f]{24}\b", given.get("prompt", ""))
        print(f"        {given.get('description')}: {models.get(id)}, {len(set(handles))} handle, {sum(n for (p, _), n in calls.items() if p == id)} calls of tools")
else:
    kinds = Counter((e.get("type"), (e.get("item") or {}).get("type"), (e.get("item") or {}).get("tool")) for e in events)
    for kind, n in kinds.items():
        print("       ", n, *[k for k in kind if k])
    ran = [e["item"] for e in events if e.get("type") == "item.completed" and (e.get("item") or {}).get("type") == "command_execution"]
    print("        commands of the agent itself that failed:", [c["command"][:80] for c in ran if c.get("exit_code")])
    for event in events:
        if event.get("type") == "turn.completed":
            print("        used:", json.dumps(event.get("usage")))
    try:
        print("        it answered:\n" + "\n".join("          " + line for line in lines("answer")))
    except OSError:
        print("        it answered nothing")

# Each call: from, to, session, words. Codex says in which of its threads it is.
calls, threads = [], {}
for line in lines("calls"):
    began, ended, thread, words = line.split("\t")
    session = re.search(r"--session (s_[a-z0-9_-]+)-[0-9a-f]{24}", words)
    if session:
        calls.append((int(began), int(ended), session[1], words.split(session[0])[1].strip()))
        threads.setdefault(session[1], set()).add(thread)
calls.sort()
print(f"        {len(calls)} calls for a page, of {len({c[2] for c in calls})} sessions")
if any(any(of) for of in threads.values()):
    apart = len(set().union(*threads.values())) == len(threads) and all(len(of) == 1 for of in threads.values())
    print("        each session was driven by a thread of its own:", apart, {name: sorted(of) for name, of in threads.items()})
both = [(a, b) for i, a in enumerate(calls) for b in calls[i + 1:] if b[0] < a[1] and a[2] != b[2]]
print(f"        {len(both)} times two of them were under way at once for two sessions")
turns = sum(a[2] != b[2] for a, b in zip(calls, calls[1:]))
print(f"        {turns} times the next call was for another session than the one before")
queued = [c for c in calls if c[3].startswith("open") and c[1] - c[0] > 5000]
for began, ended, session, words in queued:
    print(f"        {session} waited {ended - began} ms for its first page")
