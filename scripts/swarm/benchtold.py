"""What came of scripts/swarm-bench.sh, from what it left in DIR/parts.

    benchtold.py report DIR      DIR/results.md and results.json
    benchtold.py failures DIR    each test that did not pass, and how to try it again
"""
import glob
import heapq
import json
import os
import statistics
import sys

middle = statistics.median
PARTS = ["webkit", "webkit-fast", "webkit-line", "chrome", "chrome-fast"]


def table(head, rows):
    line = lambda cells: "| " + " | ".join(str(cell) for cell in cells) + " |"
    return "\n".join([line(head), line(["---"] * len(head)), *map(line, rows)])


def schedule(tasks, slots):
    """How long `tasks` take with so many at once when none gets slower: each in its
    order takes the place that is free first."""
    free = [0] * slots
    for took in tasks:
        heapq.heappush(free, heapq.heappop(free) + took)
    return max(free)


def of_part(part):
    """The tables of one part."""
    warm = [run for run in part["runs"] if not run["cold"]]
    jobs = sorted({run["jobs"] for run in warm})
    # A run whose outcomes are others than they should be is told, and not timed.
    good = {n: [run for run in warm if run["jobs"] == n and not run["differs"]] for n in jobs}
    first = part["runs"][0]
    delay = f"each answer of the shop after {first['delay']} ms" if first["delay"] else "the shop answers at once"
    out = [f"## {part['part']}: {first['engine']}, {delay}", ""]
    if not all(good.values()):
        return out + ["No run is as it should be for some number of workers."]
    pick = lambda n, get: middle([get(run) for run in good[n]])
    base = pick(jobs[0], lambda run: run["elapsed_s"])
    names = list(good[jobs[0]][0]["tasks"])
    alone = {name: pick(jobs[0], lambda run: run["tasks"][name]) for name in names}
    rows, why = [], []
    for n in jobs:
        elapsed = [run["elapsed_s"] for run in good[n]]
        counts = {(run["passed"], run["failed"], run["incomplete"]) for run in warm if run["jobs"] == n}
        rows.append([n, f"{middle(elapsed):.1f} s ({min(elapsed):.1f}–{max(elapsed):.1f})", f"{base / middle(elapsed):.2f}×", f"{pick(n, lambda run: run['memory_mb']):.0f} MB",
                     f"{pick(n, lambda run: run['cores']):.2f} cores", f"{pick(n, lambda run: run['answers']['p95']):.1f} ms", ", ".join(" / ".join(map(str, c)) for c in sorted(counts))])
        own = pick(n, lambda run: sum(run["tasks"].values())) / 1000
        why.append([n, f"{own:.1f} s", f"{own / (sum(alone.values()) / 1000):.2f}", f"{schedule([alone[name] for name in names], n) / 1000:.1f} s", f"{pick(n, lambda run: run['phases']['work']) / 1000:.1f} s",
                    f"{pick(n, lambda run: sum(ms for phase, ms in run['phases'].items() if phase != 'work')):.0f} ms", f"{pick(n, lambda run: run['queued']['median']) / 1000:.1f} s", f"{pick(n, lambda run: sum(run['cpu_s'].values())):.1f} s", f"{pick(n, lambda run: run['clients_cpu_s']):.1f} s",
                    f"{pick(n, lambda run: run['cores_most']):.1f}", f"{pick(n, lambda run: run['others_cores']):.1f}", f"{max(run['answers']['most'] for run in good[n]):.0f} ms", f"{pick(n, lambda run: run['frames']):.0f} / {pick(n, lambda run: run['layouts']):.0f}"])
    out += [table(["Workers", "Median elapsed (range)", "Speedup", "Peak memory", "CPU", "Answers p95", "Passed / failed / incomplete"], rows), ""]
    out += [table(["Workers", "Tests' own time", "Times that of 1", "Best to be had", "Work", "Setup and end", "Waited, median", "CPU, NyX and engine", "CPU, `nyx web`", "Cores, most in 1 s", "Cores of others", "Answer, slowest", "Frames / layouts"], why), ""]
    kinds = ["nyx", "browser", "pages", "gpu", "network", "other"]
    rows = []
    for n in jobs:
        at = lambda kind, of: pick(n, lambda run: run["memory_of"].get(kind, [0, 0])[of])
        rows.append([n, *(f"{at(kind, 1):.0f}" + (f" in {at(kind, 0):.0f}" if at(kind, 0) > 1 else "") if at(kind, 0) else "—" for kind in kinds), *(f"{pick(n, lambda run: run['cpu_s'].get(kind, 0)):.1f}" for kind in kinds)])
    out += [table(["Workers", *(f"MB, {kind}" for kind in kinds), *(f"CPU s, {kind}" for kind in kinds)], rows), ""]
    verbs = ["open", "read", "type", "click", "report"]
    out += [table(["Workers", *(f"`{verb}`, median (p95)" for verb in verbs)], [[n, *(f"{pick(n, lambda run: run['commands'][verb]['median']):.0f} ({pick(n, lambda run: run['commands'][verb]['p95']):.0f}) ms" for verb in verbs)] for n in jobs]), ""]
    # The right outcomes before how soon they came.
    same = all(run["found"] == good[jobs[0]][0]["found"] for run in warm)
    told = sorted({tuple(run["assertions"]) for run in warm})
    out += [f"Runs: {len(part['runs'])}, of which {len(warm)} are timed and {sum(len(of) for of in good.values())} came out as they should. Each reported {' or '.join(f'{a} assertions that hold, {b} that does not and {c} missing' for a, b, c in told)}. " + ("Every run found the same, word for word." if same else "Not all runs found the same.")]
    out += [f"- {run['name']} differs: {'; '.join(run['differs'])}" for run in part["runs"] if run["differs"]]
    out += [f"- {run['name']}: {'; '.join(run['trouble'])}" for run in part["runs"] if run["trouble"]]
    out += [f"- {run['name']}: {run['most_at_once']} at once, of {run['jobs']}" for run in warm if run["most_at_once"] != run["jobs"]]
    idle, cold = part["idle"], [run for run in part["runs"] if run["cold"]]
    out += [f"- The first run, which starts the engine: {run['elapsed_s']:.1f} s with {run['jobs']} at once." for run in cold]
    out += [f"- At rest NyX answers within {idle['answer']['p95']:.1f} ms (p95), and `nyx tabs` takes {idle['nyx_tabs']['median']:.0f} ms with the start of its process."]
    return out + [""]


def of_agents(runs):
    """What scripts/swarm-agents.sh found. Its times are those of a model that plans and
    decides, one run each, and are compared with nothing above."""
    out, rows, why = ["## Agents with subagents", "", "One run each, with the first eight tests. No comparison with the tables above: here a model reads each page and decides each step.", ""], [], []
    first = {(run["client"], run["model"], run["small"]): run["elapsed_s"] for run in reversed(runs) if run["jobs"] == 1}
    for run in runs:
        who = (run["client"], run["model"], run["small"])
        rows.append([f"{who[0]}, {who[1]} with {who[2]}", run["jobs"], f"{run['elapsed_s']:.0f} s", f"{first[who] / run['elapsed_s']:.2f}×" if who in first else "—", f"{run['memory_mb']:.0f} MB", f"{run['cores']:.2f} cores",
                     f"{run['answers']['p95']:.1f} ms", f"{run['passed']} / {run['failed']} / {run['incomplete']}"])
        seconds = lambda key: f"{run[key]:.0f} s" if run[key] is not None else "—"
        why.append([f"{who[0]}, {run['jobs']}", seconds("planned_s"), seconds("tested_s"), seconds("closed_s"), run["most_at_once"], f"{sum(run['tasks'].values()) / 1000:.0f} s", f"{middle(run['tasks'].values()) / 1000:.0f} s", run["calls"],
                    " / ".join(map(str, run["assertions"])), "; ".join(run["differs"]) or "nothing", f"${run['cost_usd']:.2f}" if run["cost_usd"] is not None else "not told"])
    out += [table(["Client, models", "Workers", "Elapsed", "Speedup", "Peak memory", "CPU", "Answers p95", "Passed / failed / incomplete"], rows), ""]
    out += [table(["Run", "Until the first page", "Tests", "After the last", "At once, most", "Tests' own time", "One test, median", "`nyx web` calls", "Assertions held / not / missing", "Other than it should be", "Cost, as the client tells it"], why), ""]
    return out


def report(dir):
    parts = [json.load(open(file, encoding="utf-8")) for file in (f"{dir}/parts/{name}.json" for name in PARTS) if os.path.exists(file)]
    agents = [json.load(open(file, encoding="utf-8")) for file in sorted(glob.glob(f"{dir}/parts/agents-*.json"))]
    if not parts and not agents:
        sys.exit(f"nothing was measured in {dir}")
    out = ["# Browser Swarm, measured", ""]
    for made in sorted({json.dumps([part["machine"], part["build"], part["suite"], part["seed"], part["tests"]]) for part in parts}):
        machine, build, suite, seed, tests = json.loads(made)
        out += [f"{machine['chip']} ({machine['model']}), {machine['cores'][0]} fast and {machine['cores'][1]} slow cores, {machine['memory_gb']} GB, macOS {machine['macos']}, WebKit {machine['webkit']}, Chrome {machine['chrome']}. NyX {build}. {tests} tests of {suite}, seed {seed}.", ""]
    for part in parts:
        out += of_part(part)
    if agents:
        out += of_agents(agents)
    with open(f"{dir}/results.md", "w", encoding="utf-8") as file:
        file.write("\n".join(out))
    with open(f"{dir}/results.json", "w", encoding="utf-8") as file:
        json.dump({"browser": parts, "agents": agents}, file, ensure_ascii=False)
    print("\n".join(out))


def failures(dir):
    seen = {}
    for file in sorted(glob.glob(f"{dir}/parts/results/*.json") + glob.glob(f"{dir}/again.json")):
        for row in json.load(open(file, encoding="utf-8")):
            if row["outcome"] != "passed":
                seen.setdefault((row["task"], row["engine"], row["outcome"], row["why"]), []).append((file, row))
    for (task, engine, outcome, why), all in seen.items():
        file, row = all[0]
        print(f"{task} {outcome} in {engine}, {len(all)} times: {why}")
        for step in row["steps"]:
            print(f"    {step}")
        print(f"  suite {row['suite']}, seed {row['seed']}, build {row['build']}, {file}")
        print(f"  again: {'NYX_SWARM_ENGINE=chrome ' if engine == 'chrome' else ''}scripts/swarm-bench.sh {dir} only {task}")


if __name__ == "__main__":
    {"report": report, "failures": failures}[sys.argv[1]](sys.argv[2].rstrip("/"))
