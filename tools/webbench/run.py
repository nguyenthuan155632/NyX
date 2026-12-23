"""Judges what `nyx web` answers about pages of which it is known what they show
once they are done. See README.md.

    python3 tools/webbench/run.py [--nyx FILE] [--dir DIR] [--delays 0,300,3000] [CASE...]
"""
import argparse
import os
import pathlib
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

import server

ROOT = pathlib.Path(__file__).resolve().parents[2]
RIGHT, EARLY, WRONG, HUNG = "right", "early, said so", "WRONG", "hung"
REFUSED, BROKEN = "refused", "BROKEN PAGE"

# What a reply says of a page that may not be done yet.
SAYS = re.compile(r"^note  (not settled|nothing on the page changed|the page was still)|^(loading|timed-out)\b", re.M)
BOTTOM = re.compile(r"^note  at the bottom", re.M)

WAITS = 25  # Seconds a command waits. One that takes nearly that long hung.

# Case: how it goes, its page, what the page shows once it is done, and what
# goes with the command.
CASES = {
    "still": ("open", "still", "Nothing moves here (done)"),
    "timers": ("open", "timers", "All 15 rows (done)"),
    "fetch": ("open", "fetch", "The answer (done)"),
    "chain": ("open", "chain", "part 3 (done)"),
    "script": ("open", "script", "The script ran (done)"),
    "pictures": ("open", "pictures", "A text with pictures (done)"),
    "events": ("open", "events", "A text with an event stream (done)"),
    "events-fetch": ("open", "events-fetch", "A text with a stream read by a script (done)"),
    "events-button": ("click", "events-button", "Shown (done)"),
    "long-poll": ("open", "long-poll", "News came (done)"),
    "long-poll-button": ("click", "long-poll-button", "Shown at once (done)"),
    "polling": ("open", "polling", "A text that looks for news (done)"),
    "polling-button": ("click", "polling-button", "Shown at once (done)"),
    "polling-fetch": ("click", "polling-fetch", "Fetched (done)"),
    "polling-feed": ("scroll", "polling-feed", "post 80 (done)"),
    "redirect": ("open", "redirect", "You are there now (done)"),
    "splash": ("open", "splash", "The page itself (done)"),
    "splash-fetch": ("open", "splash-fetch", "The page itself (done)"),
    "clock": ("open", "clock", "A text with a clock (done)"),
    "clock-fetch": ("open", "clock-fetch", "The answer (done)"),
    "button-now": ("click", "button-now", "Shown at once (done)"),
    "button-fetch": ("click", "button-fetch", "It is loaded (done)"),
    "button-chain": ("click", "button-chain", "It is loaded (done)"),
    "button-busy": ("click", "button-busy", "It is loaded (done)"),
    "button-timer": ("click", "button-timer", "It is loaded (done)"),
    "button-link": ("click", "button-link", "part 3 (done)"),
    "abort": ("click", "abort", "Cancelled (done)"),
    "abort-again": ("click", "abort-again", "Found it (done)"),
    "abort-open": ("open", "abort-open", "Found it (done)"),
    "after-load": ("open", "after-load", "The answer (done)"),
    "select": ("type", "select", "Two is loaded (done)", "Two"),
    "typed": ("type", "typed", "Hello Two (done)", "Two"),
    "feed": ("scroll", "feed", "post 80 (done)"),
    "virtual": ("scroll", "virtual", "post 80 (done)"),
    "covered": ("aim", "covered", "Pressed in time (done)"),
    "disabled": ("aim", "disabled", "Pressed in time (done)"),
    "moving": ("aim", "moving", "Pressed in time (done)"),
    "covered-ever": ("never", "covered", r"^error  e\d+ is covered by .*A banner"),
    "disabled-ever": ("never", "disabled", r"^error  e\d+ is disabled"),
    "moving-ever": ("never", "moving", r"^error  e\d+ keeps moving"),
    "timer-until": ("click", "button-timer", "It is loaded (done)", "--until-text", "It is loaded"),
    "spinner-until": ("click", "limit-spinner", "It is loaded (done)", "--until-gone", "Loading…"),
    "poll-until": ("open", "long-poll", "News came (done)", "--until-text", "News came"),
    "quiet": ("quiet", "chain", "part 3 (done)"),
    # What nothing in a page tells of: see README.md.
    "limit-spinner": ("click", "limit-spinner", "It is loaded (done)"),
    "limit-feed": ("scroll", "limit-feed", "post 80 (done)"),
    "limit-abort": ("click", "limit-abort", "Cancelled (done)"),
}


class Nyx:
    """A copy of NyX with a home of its own, and the page of its first pane."""

    def __init__(self, binary, where, sight):
        app = where / "NyXBench.app"
        self.home = where / "home"
        self.binary = app / "Contents/MacOS/nyx"
        self.binary.parent.mkdir(parents=True, exist_ok=True)
        self.home.mkdir(exist_ok=True)
        shutil.copy2(binary, self.binary)
        with open(app / "Contents/Info.plist", "wb") as file:
            plistlib.dump({
                "CFBundleName": "NyXBench",
                "CFBundleIdentifier": "dev.nyx.bench",
                "CFBundleExecutable": "nyx",
                "CFBundlePackageType": "APPL",
                "NSHighResolutionCapable": True,
                "NSPrincipalClass": "NSApplication",
                "NSAppTransportSecurity": {"NSAllowsArbitraryLoadsInWebContent": True, "NSAllowsLocalNetworking": True},
            }, file)
        subprocess.run(["codesign", "--force", "--deep", "-s", "-", str(app)], check=True, capture_output=True)
        env = {k: v for k, v in os.environ.items() if not k.startswith("NYX_")} | {"HOME": str(self.home)}
        self.socket = self.home / "Library/Application Support/Nyx/nyx.sock"
        self.log = open(where / "app.log", "w")
        in_sight = {"DYLD_INSERT_LIBRARIES": str(sight)} if sight else {}
        self.app = subprocess.Popen([str(self.binary)], env=env | in_sight, cwd=self.home, stdout=self.log, stderr=self.log)
        self.env = env | {"NYX_PANE": f"{self.app.pid}:1", "NYX_SOCKET": str(self.socket)}
        for _ in range(100):
            time.sleep(0.2)
            if self.web("status")[0].startswith(("ok", "error  no page")):
                return
        self.end()
        sys.exit(f"NyX did not start; see {where / 'app.log'}")

    def web(self, *words, timeout=WAITS):
        """The reply, and how long it took."""
        began = time.monotonic()
        done = subprocess.run([str(self.binary), "web", *words, "--timeout", str(timeout)], env=self.env, capture_output=True, text=True)
        return (done.stdout + done.stderr).strip(), time.monotonic() - began

    def end(self):
        self.app.terminate()
        try:
            self.app.wait(10)
        except subprocess.TimeoutExpired:
            self.app.kill()
        self.log.close()


def gist(reply):
    """The first line, cut, and the notes."""
    first, *rest = reply.split("\n") or [""]
    return " / ".join([first[:70], *(line for line in rest if line.startswith("note"))])


def judge(reply, took, shows):
    """`shows`: the reply has the final text of the page."""
    if took > WAITS - 2:
        return HUNG
    if shows:
        return RIGHT
    if reply.startswith("error"):
        return REFUSED
    return EARLY if SAYS.search(reply) else WRONG


def opens(nyx, url):
    """Opens a page for a step in it: the reference of its button."""
    opened, _ = nyx.web("open", url)
    found = re.search(r"^(e\d+)\s", opened, re.M)
    return found and found[1], opened


def run(nyx, base, case, delay):
    way, page, wants, *more = CASES[case]
    url = f"{base}/{page}?delay={delay}"
    if way == "scroll":
        return scrolls(nyx, url, wants)
    if way == "open":
        reply, took = nyx.web("open", url, "--read", *more)
        verdict = judge(reply, took, wants in reply)
    elif way == "quiet":
        nyx.web("open", url)
        reply, took = nyx.web("wait", "--quiet")
        verdict = judge(reply, took, wants in nyx.web("read")[0])
    else:
        ready = time.time() + delay / 1000 + 2.5
        if way in ("aim", "never"):
            url += f"&ready={int(ready * 1000)}" + ("&never" if way == "never" else "")
        button, opened = opens(nyx, url)
        if not button:
            return BROKEN, 0, gist(opened)
        if way in ("aim", "never"):
            left = ready - 0.3 - time.time()
            if left < 0:
                return BROKEN, 0, "the page was not open in time"
            time.sleep(left)
        words = ["type", button] if way == "type" else ["click", button]
        reply, took = nyx.web(*words, *more, "--read")
        if way == "never":
            pressed = "too soon" in reply or "too soon" in nyx.web("read")[0]
            return RIGHT if re.search(wants, reply) and not pressed else WRONG, took, gist(reply)
        verdict = judge(reply, took, wants in reply)
    # The page has to come to what the case says it does.
    if verdict in (EARLY, WRONG) and way != "aim" and not nyx.web("wait", "--text", wants, timeout=30)[0].startswith("ok"):
        verdict = BROKEN
    return verdict, took, gist(reply)


def scrolls(nyx, url, wants):
    """Goes down until a reply says that is the bottom, as a program would."""
    nyx.web("open", url)
    seen, took, said = False, 0, []
    for _ in range(12):
        reply, step = nyx.web("scroll", "bottom", "--read")
        took = max(took, step)
        seen |= wants in reply
        said.append(gist(reply))
        if step > WAITS - 2:
            return HUNG, took, said[-1]
        if BOTTOM.search(reply):
            return RIGHT if seen else WRONG, took, f"{len(said)} scrolls; {said[-1]}"
    return HUNG, took, "never at the bottom; " + said[-1]


def main():
    args = argparse.ArgumentParser(description="Judge the replies of nyx web on local pages.")
    args.add_argument("--nyx", default=ROOT / "target/debug/nyx", help="the program to judge")
    args.add_argument("--dir", help="where its copy, its home and its log go; a new folder by default")
    args.add_argument("--sight", help="the library built from sight.m, for a window that others may cover")
    args.add_argument("--delays", default="0,300,3000", help="how late the server answers, in ms")
    args.add_argument("cases", nargs="*", metavar="CASE", help=", ".join(CASES))
    args = args.parse_args()
    unknown = [c for c in args.cases if c not in CASES]
    if unknown:
        sys.exit(f"no such case: {', '.join(unknown)}")
    delays = [int(d) for d in args.delays.split(",")]
    where = pathlib.Path(args.dir or tempfile.mkdtemp(prefix="nyx-webbench-")).resolve()
    where.mkdir(parents=True, exist_ok=True)

    pages = server.serve()
    threading.Thread(target=pages.serve_forever, daemon=True).start()
    nyx = Nyx(args.nyx, where, args.sight and pathlib.Path(args.sight).resolve())
    counts, limits, swings, covered = {}, {}, [], False
    try:
        print(f"{'case':17} {'delay':>5}  {'verdict':15} {'seconds':>7}  reply", flush=True)
        for case in args.cases or CASES:
            verdicts = []
            for delay in delays:
                verdict, took, said = run(nyx, f"http://localhost:{pages.server_port}", case, delay)
                verdicts.append(verdict)
                covered = covered or "(hidden)" in said
                into = limits if case.startswith("limit-") else counts
                into[verdict] = into.get(verdict, 0) + 1
                print(f"{case:17} {delay:5}  {verdict:15} {took:7.2f}  {said}", flush=True)
            if len(set(verdicts)) > 1:
                swings.append(case)
    finally:
        nyx.end()
    told = lambda c: ", ".join(f"{n} {verdict}" for verdict, n in sorted(c.items())) or "none"
    print(f"\n{told(counts)}\nknown limits: {told(limits)}")
    print("verdict changes with the delay: " + (", ".join(swings) or "none"))
    if covered:
        print("other windows covered NyX, so WebKit ran the pages' timers once a second at most: see README.md")


if __name__ == "__main__":
    main()
