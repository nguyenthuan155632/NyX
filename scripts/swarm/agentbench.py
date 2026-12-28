"""The suite of suite.py for an agent with subagents, for scripts/swarm-agents.sh.

    agentbench.py ask JOBS SHOP HOW        what the agent is asked, on standard output
    agentbench.py reset SHOP DELAY         makes the shop new for it
    agentbench.py told OUT KEPT CLIENT MODEL SMALL JOBS BEGAN ENDED
                                           what came of it, into KEPT, from the files in OUT

It is the first half of the suite, one test of each kind, `double-order-1` among them. How
long an agent takes depends on its model and on the day: this is one run, and no
measurement of the browser. That is bench.py.
"""
import json
import re
import sys
import urllib.request

import meter
import suite

TESTS = suite.tests()[:8]


def ask(jobs, at, how):
    lines = []
    for n, test in enumerate(TESTS, 1):
        data = {"url": f"{at}/{test.name}/", **test.data}
        narrow = f" Its session has --viewport {test.viewport}." if test.viewport else ""
        lines.append(f"{n}. {test.name}: {test.goal}{narrow}\n   data: " + ", ".join(f"{key}={value}" for key, value in data.items())
                     + "\n   to be reported: " + "; ".join(f"{id}={says}, with the text “{text}”" for id, says, text in test.asserts))
    at_a_time = "one at a time" if jobs == 1 else f"{jobs} at a time"
    print(f"""You are in a terminal of NyX. Follow skills/nyx-web/swarm.md, which stands in this folder: you plan, and a subagent of yours does each scenario. Do not drive a page yourself.

Test a shop with these {len(TESTS)} scenarios, in a run of the suite {suite.VERSION} with the seed {suite.SEED} and {at_a_time} (--jobs {jobs}), in WebKit. Make all {len(TESTS)} sessions, then start a subagent for each, as many at once as you can{how}: NyX holds back those that are too many. Where you can have fewer at once, start the next when one has ended. Give each session the name, the goal, the data and the assertions that stand here. The pages login, cart, checkout and orders are below the url of a scenario, as in URLlogin: say so in its goal. Those that sign in do so as users of their own: make each session with --isolated.

{chr(10).join(lines)}

A mistake in the shop is something to report, not to work around. When all subagents are done, read the results from NyX, close the run, and answer with a line for each scenario: its name, its outcome, and for one that failed what was expected and what was there.""")


def reset(at, delay):
    for test in TESTS:
        asked = "&".join(f"{key}={value}" for key, value in {"seed": suite.SEED, "delay": delay, **test.shop}.items())
        urllib.request.urlopen(f"{at}/{test.name}/reset?{asked}").read()


def told(out, kept, client, model, small, jobs, began, ended):
    jobs, began, ended = int(jobs), int(began) / 1000, int(ended) / 1000
    read = lambda name: open(f"{out}/{name}", encoding="utf-8", errors="replace").read().splitlines()
    rows = json.load(open(f"{out}/results.json", encoding="utf-8"))
    calls = [(int(a) / 1000, int(b) / 1000, words) for a, b, _, words in (line.split("\t") for line in read("calls"))]
    first = lambda what: min((a for a, _, words in calls if re.search(what, words)), default=None)
    last = lambda what: max((b for _, b, words in calls if re.search(what, words)), default=None)
    opened, finished = first(r"--session \S+ open "), last(r"report finish")
    said = []
    for line in read("said"):
        try:
            said.append(json.loads(line))
        except ValueError:
            pass
    ends = [event for event in said if event.get("type") in ("result", "turn.completed")]
    samples = [s for s in map(json.loads, read("meter")) if "at" in s]
    counted = suite.counted(rows, TESTS)
    most, both = suite.at_once(rows)
    result = {
        "client": client, "model": model, "small": small, "jobs": jobs, "elapsed_s": round(ended - began, 1),
        "planned_s": opened and round(opened - began, 1), "tested_s": opened and finished and round(finished - opened, 1), "closed_s": finished and round(ended - finished, 1),
        **counted, "most_at_once": most, "together_ms": both, "calls": len(calls), "waits": sum("open " in words and b - a > 90 for a, b, words in calls),
        "tasks": {row["task"]: row["elapsed_ms"] or 0 for row in rows}, "commands": {row["task"]: row["commands"] for row in rows},
        "cost_usd": next((end["total_cost_usd"] for end in ends if "total_cost_usd" in end), None), "turns": next((end["num_turns"] for end in ends if "num_turns" in end), None),
        "usage": [end.get("usage") for end in ends], **meter.told(samples, began, ended, ended - began),
    }
    with open(kept, "w", encoding="utf-8") as file:
        json.dump(result, file, indent=1, ensure_ascii=False)
    for key in ("elapsed_s", "planned_s", "tested_s", "closed_s", "passed", "failed", "incomplete", "assertions", "differs", "most_at_once", "together_ms", "calls", "cost_usd", "memory_mb", "cores", "answers", "tasks", "commands"):
        print(f"        {key}: {result[key]}")


if __name__ == "__main__":
    what, *rest = sys.argv[1:]
    if what == "ask":
        ask(int(rest[0]), rest[1], rest[2] if len(rest) > 2 else "")
    else:
        {"reset": reset, "told": told}[what](*rest)
