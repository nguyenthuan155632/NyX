"""Plays the suite of suite.py in a NyX, with so many tests at once, and measures it.

    bench.py part PART DIR RUNS     a part of scripts/swarm-bench.sh, into DIR/parts/PART.json
    bench.py only TEST DIR          that test alone and once more, into DIR/again.json

For scripts/swarm-bench.sh, which starts the NyX and the shop and says in LAB_... where
they are. No model takes part: each test is played by a thread that sends the commands
an agent would, one `nyx web` for each, and reports what it sees.
"""
import json
import os
import re
import resource
import shutil
import subprocess
import sys
import threading
import time
import urllib.request

import meter
import suite

PARTS = {
    # Engine, ms that each answer of the shop takes, and whether the helpers come one
    # after the other, so that none waits for its turn.
    "webkit": ("webkit", 300, False),
    "webkit-fast": ("webkit", 0, False),
    "webkit-line": ("webkit", 300, True),
    "chrome": ("chrome", 300, False),
    "chrome-fast": ("chrome", 0, False),
}
JOBS = [1, 2, 4, 8]
# The first run of a part starts the engine, and is told apart.
COLD = 2
# One helper after the other asks for its turn, so that they go in the same order.
APART = 0.015
# Other programs may use so many cores before a run begins, and it waits so long for that.
QUIET, PATIENCE = 2.0, int(os.environ.get("NYX_SWARM_PATIENCE", 900))

nyx, home, at_socket, pane, app, at_shop, shop_log = (os.environ["LAB_" + name] for name in "NYX HOME SOCKET PANE APP SHOP LOG".split())
app = int(app)
family = meter.Family(app)
ENV = {name: value for name, value in os.environ.items() if not name.startswith(("NYX_", "LAB_"))} | {"HOME": home, "NYX_PANE": pane, "NYX_SOCKET": at_socket}


def web(*words):
    return subprocess.run([nyx, "web", *words], env=ENV, stdin=subprocess.DEVNULL, capture_output=True, text=True).stdout.strip()


def told(*words):
    return json.loads(web(*words, "--json"))


def reset(space, seed, delay, more):
    asked = "&".join(f"{key}={value}" for key, value in {"seed": seed, "delay": delay, **more}.items())
    urllib.request.urlopen(f"{at_shop}/{space}/reset?{asked}").read()


class Page:
    """What a helper does with its handle."""

    def __init__(self, test, handle, pictures, after=None):
        self.test, self.handle, self.pictures = test, handle, pictures
        # Whom it lets go first, and that it has asked for its own turn.
        self.after, self.asked = after, threading.Event()
        self.data, self.expected = test.data, {id: text for id, _, text in test.asserts}
        self.took, self.trouble = [], []

    def web(self, *words, well=("ok",)):
        began = time.monotonic()
        said = web("--session", self.handle, *words)
        self.took.append((words[0], (time.monotonic() - began) * 1000))
        if not said.startswith(well):
            self.trouble.append(f"{self.test.name}: {' '.join(words)[:60]}: {said[:160]}")
        return said

    def open(self, page):
        while self.web("open", f"{at_shop}/{self.test.name}/{page}", "--timeout", "100", well=("ok", "queued")).startswith("queued"):
            pass

    def ref(self, name):
        # A field with something in it has that after its name.
        found = re.search(rf"\[(e\d+) (?:field )?{re.escape(name)}[\]:]", self.web("read"))
        return found[1] if found else "e0"

    def type(self, field, text, until=None):
        self.web("type", self.ref(field), text, *(["--until-text", until, "--timeout", "10"] if until else []))

    def click(self, button, until, *more):
        self.web("click", self.ref(button), *more, "--until-text", until, "--timeout", "10")

    def step(self, text):
        self.web("report", "step", text)

    def claims(self, id):
        """Reports whether the page has the text of that assertion, or what it has instead."""
        expected, said = self.expected[id], self.web("read")
        so = expected in said
        like = re.search(re.sub(r"\d+", r"\\d+", re.escape(expected)), said)
        actual = expected if so else like[0] if like else " ".join(said.split())[:200]
        if not so and self.pictures:
            self.web("report", "evidence", "--shot")
        self.web("report", "assert", id, "--expected", expected, "--actual", actual, "--pass" if so else "--fail")

    def play(self):
        try:
            self.web("brief")
            if self.after:
                self.after.asked.wait()
                time.sleep(APART)
            self.asked.set()
            self.test.plays(self)
            self.web("report", "finish")
        except Exception as error:
            self.trouble.append(f"{self.test.name}: {error!r}")


def session(run, test, engine):
    """The handle of a new session for `test`."""
    more = ["--viewport", test.viewport] if test.viewport else []
    for key, value in {"url": f"{at_shop}/{test.name}/", **test.data}.items():
        more += ["--data", f"{key}={value}"]
    for id, says, _ in test.asserts:
        more += ["--assert", f"{id}={says}"]
    return handle(web("session", "create", "--swarm", run, "--name", test.name, "--engine", engine, "--isolated", "--goal", test.goal, *more))


def handle(said):
    if not said.startswith("ok  "):
        sys.exit(f"no handle: {said}")
    return said.splitlines()[0][4:]


def keep(run, file, secrets, pictures):
    """Writes the results of `run` to `file`, with its pictures beside it, and gives them."""
    web("swarm", "results", run, "--out", file)
    with open(file, encoding="utf-8") as f:
        text = f.read()
    rows = json.loads(text)
    for row in rows:
        for one in row["evidence"]:
            if pictures and one["kind"] == "picture":
                os.makedirs(pictures, exist_ok=True)
                one["file"] = shutil.copy(one["file"], os.path.join(pictures, f"{row['task']}-{row['attempt']}.png"))
                text = json.dumps(rows, ensure_ascii=False, indent=2)
    with open(file, "w", encoding="utf-8") as f:
        f.write(text)
    return rows, [f"{file} has a secret" for secret in secrets if secret in text]


def times():
    """{(pid, program): processor seconds} of all programs, for who else is at work."""
    rows = {}
    for line in subprocess.run(["ps", "-Ao", "pid=,time=,comm="], capture_output=True, text=True).stdout.splitlines():
        pid, took, name = line.split(None, 2)
        seconds = 0.0
        for part in took.replace("-", ":").split(":"):
            seconds = seconds * 60 + float(part)
        rows[int(pid), os.path.basename(name)] = seconds
    return rows


def quiet():
    """Waits until little else is at work here; how many s that took."""
    began = time.monotonic()
    while time.monotonic() - began < PATIENCE:
        a = meter.busy()
        time.sleep(2)
        if (meter.busy() - a) / 2 < QUIET:
            break
        time.sleep(3)
    return round(time.monotonic() - began - 2, 1)


def settled():
    """Waits until this NyX and its browsers rest: a Chrome with a new profile has things
    of its own to do for half a minute, which are no test's."""
    until = time.monotonic() + 90
    while time.monotonic() < until:
        a = {pid: meter.used(pid) for pid in family.look()}
        time.sleep(3)
        if sum(of[0] - a[pid][0] for pid in a if a[pid] and (of := meter.used(pid))) / 3 < 0.05:
            return


class Bench:
    def __init__(self, dir, part):
        self.dir, self.part, self.engine, self.delay, self.in_line = dir, part, *PARTS[part]
        os.makedirs(f"{dir}/parts/results", exist_ok=True)
        self.meter_file = f"{dir}/out/meter"
        self.meter = subprocess.Popen([sys.executable, meter.__file__, str(app), at_socket, self.meter_file], stdin=subprocess.PIPE)
        # A run that is over, to ask about all runs with: the last one, as NyX forgets old ones.
        self.looks = handle(web("swarm", "start", "--name", "looks"))
        web("swarm", "close", self.looks)
        self.read_to = self.logged = 0

    def drawn(self):
        of = told("swarm", "status", self.looks)["all_runs"]
        return of["frames"], of["layouts"]

    def samples(self):
        with open(self.meter_file, encoding="utf-8") as file:
            file.seek(self.read_to)
            text = file.read()
        whole = text[: text.rfind("\n") + 1]
        self.read_to += len(whole.encode())
        return [json.loads(line) for line in whole.splitlines()]

    def shop_took(self):
        """How much longer than it was to the shop took for each request since."""
        with open(shop_log, encoding="utf-8") as file:
            rows = [json.loads(line) for line in file]
        since, self.logged = rows[self.logged :], len(rows)
        return [row["ms"] - self.delay for row in since if row["page"] != "reset"]

    def idle(self):
        """NyX with nothing to do, for so long, to compare with."""
        self.samples()
        time.sleep(5)
        answers = [ms for s in self.samples() for ms in s["answers"] if ms is not None]
        shell = []
        for _ in range(20):
            began = time.monotonic()
            subprocess.run([nyx, "tabs"], env=ENV, capture_output=True)
            shell.append((time.monotonic() - began) * 1000)
        return {"answer": meter.spread(answers), "nyx_tabs": meter.spread(shell)}

    def run(self, jobs, name, cold=False):
        tests = suite.tests()
        waited = quiet()
        for test in tests:
            reset(test.name, suite.SEED, self.delay, test.shop)
        self.shop_took()
        drawn, others = self.drawn(), times()
        pages = family.pages()
        time.sleep(0.25)
        self.samples()
        time.sleep(0.15)

        mine = [resource.getrusage(who) for who in (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN)]
        marks, wall = [time.monotonic()], time.time()
        mark = lambda: marks.append(time.monotonic())
        run = handle(web("swarm", "start", "--name", "bench", "--jobs", str(jobs), "--suite", suite.VERSION, "--seed", str(suite.SEED), "--build", os.environ.get("LAB_BUILD", "")))
        helpers = []
        for test in tests:
            helpers.append(Page(test, session(run, test, self.engine), False, None if self.in_line or not helpers else helpers[-1]))
        mark()
        threads = [threading.Thread(target=helper.play) for helper in helpers]
        for thread in threads:
            thread.start()
            if self.in_line:
                thread.join()
        for thread in threads:
            thread.join()
        mark()
        file = f"{self.dir}/parts/results/{name}.json"
        secrets = [word.rsplit("-", 1)[1] for word in [run, *(helper.handle for helper in helpers)]] + [test.data["access-code"] for test in tests if "access-code" in test.data]
        rows, trouble = keep(run, file, secrets, None)
        mark()
        web("swarm", "close", run)
        held = told("swarm", "status", run)["held"]
        self.looks = run
        mark()
        # The engine lets go of the processes that drew them.
        until = time.monotonic() + 5
        while family.pages() > pages and time.monotonic() < until:
            time.sleep(0.02)
        left = family.pages() - pages
        mark()
        spent = [resource.getrusage(who) for who in (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN)]
        ended = time.time()
        time.sleep(0.25)

        phases = dict(zip(["setup", "work", "results", "close", "gone"], (round((b - a) * 1000) for a, b in zip(marks, marks[1:]))))
        seconds = marks[-1] - marks[0]
        # Pages that the engine keeps for later are none that this waits for.
        if left > 0:
            seconds -= marks[-1] - marks[-2]
        clients = sum(b.ru_utime + b.ru_stime - a.ru_utime - a.ru_stime for a, b in zip(mine, spent))
        of = meter.told(self.samples(), wall, ended, seconds, clients)
        later = times()
        by = sorted(((round(took - others.get(who, 0), 1), who[1]) for who, took in later.items() if who[0] not in family.look()), reverse=True)[:4]
        frames, layouts = self.drawn()
        trouble += [one for helper in helpers for one in helper.trouble]
        if any(held.values()):
            trouble.append(f"held after the end: {held}")
        most, both = suite.at_once(rows)
        verbs = {}
        for helper in helpers:
            for verb, ms in helper.took:
                verbs.setdefault(verb, []).append(ms)
        if verbs.get("open"):
            # The first of each has its wait for a turn in it.
            verbs["open"] = [ms for helper in helpers for ms in [ms for verb, ms in helper.took if verb == "open"][1:]]
        return {
            "name": name, "engine": self.engine, "delay": self.delay, "jobs": jobs, "cold": cold, "in_line": self.in_line, "waited_s": waited,
            "elapsed_s": round(seconds, 3), "phases": phases, "processes_left": left,
            **suite.counted(rows, tests), "most_at_once": most, "together_ms": both,
            "in_order": [row["task"] for row in sorted(rows, key=lambda row: row["asked_ms"] or 0)] == [test.name for test in tests],
            "queued": meter.spread([row["started_ms"] - row["asked_ms"] for row in rows if row["started_ms"] is not None]),
            "tasks": {row["task"]: row["elapsed_ms"] for row in rows},
            "commands": {verb: meter.spread(all) for verb, all in sorted(verbs.items()) if all},
            "clients_cpu_s": round(clients, 2), **of,
            "others_most": [f"{name} {took} s" for took, name in by if took >= 0.3],
            "frames": frames - drawn[0], "layouts": layouts - drawn[1],
            "shop_ms": meter.spread(self.shop_took()), "trouble": trouble,
        }

    def close(self):
        self.meter.stdin.close()
        self.meter.wait()


def say(run):
    print(f"  {run['name']}: {run['elapsed_s']:.1f} s, {run['passed']}/{run['failed']}/{run['incomplete']}, {run['memory_mb']} MB, {run['cores']} cores, others {run['others_cores']}, "
          f"answers p95 {run['answers']['p95']} ms, waited {run['waited_s']} s{'  COLD' if run['cold'] else ''}{'  ' + '; '.join(run['differs'] + run['trouble'])[:400] if run['differs'] or run['trouble'] else ''}", flush=True)


def part(name, dir, runs):
    bench = Bench(dir, name)
    quiet()
    out = {"part": name, "suite": suite.VERSION, "seed": suite.SEED, "tests": len(suite.tests()), "build": os.environ.get("LAB_BUILD"), "machine": json.loads(os.environ["LAB_MACHINE"]), "at": time.strftime("%Y-%m-%d %H:%M"), "idle": bench.idle(), "runs": []}
    jobs = [1] if bench.in_line else JOBS
    rounds = [(COLD, True)] + [(n, False) for turn in range(runs) for n in jobs[turn % len(jobs) :] + jobs[: turn % len(jobs)]]
    for at, (n, cold) in enumerate(rounds):
        out["runs"].append(bench.run(n, f"{name}-{at}-{n}", cold))
        say(out["runs"][-1])
        with open(f"{dir}/parts/{name}.json", "w", encoding="utf-8") as file:
            json.dump(out, file, indent=1, ensure_ascii=False)
        if cold:
            settled()
    bench.close()


def only(name, dir):
    """That test alone, by the same seed, and a second attempt of it."""
    test = next((test for test in suite.tests() if test.name == name), None) or sys.exit(f"no test is called {name}; they are {', '.join(test.name for test in suite.tests())}")
    run = handle(web("swarm", "start", "--name", "again", "--suite", suite.VERSION, "--seed", str(suite.SEED), "--build", os.environ.get("LAB_BUILD", "")))
    of = session(run, test, os.environ.get("NYX_SWARM_ENGINE", "webkit"))
    for attempt in (1, 2):
        reset(test.name, suite.SEED, 0, test.shop)
        helper = Page(test, of, True)
        helper.play()
        for one in helper.trouble:
            print("  ", one)
        if attempt == 1:
            of = handle(web("swarm", "retry", run, "--task", test.name))
    rows, trouble = keep(run, f"{dir}/again.json", [run.rsplit("-", 1)[1]], f"{dir}/pictures")
    web("swarm", "close", run)
    for row in rows:
        print(f"  {row['task']}, attempt {row['attempt']}: {row['outcome']}" + "".join(f"\n    {a['id']}: expected {a['expected']}, found {a['actual']}" for a in row["assertions"] if not a["passed"]))
        for one in row["evidence"]:
            print(f"    {one.get('file') or one.get('text')}")
    print("".join(f"  {one}\n" for one in trouble) + f"  {dir}/again.json has both attempts")


if __name__ == "__main__":
    what, name, dir, *more = sys.argv[1:]
    part(name, dir, int(more[0])) if what == "part" else only(name, dir)
