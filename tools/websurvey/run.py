#!/usr/bin/env python3
"""Surveys real pages: how much of each NyX reads, before a change and now."""
import collections
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
AT_ONCE = 3  # Copies of the survey, each with some pages open.


def main():
    since = sys.argv[1] if len(sys.argv) > 1 else "HEAD"
    pages = [p for p in open(os.path.join(HERE, "pages.txt")).read().split("\n") if p and not p.startswith("#")]
    with tempfile.TemporaryDirectory() as at:
        for name in ("hook.js", "judge.js", "at.js"):
            os.symlink(os.path.join(HERE, name), os.path.join(at, name))
        before = os.path.join(at, "before.js")
        with open(before, "w") as f:
            f.write(subprocess.run(["git", "-C", ROOT, "show", f"{since}:assets/page.js"], check=True, capture_output=True, text=True).stdout)
        survey, sight = os.path.join(at, "survey"), os.path.join(at, "sight.dylib")
        subprocess.run(["swiftc", "-O", "-o", survey, os.path.join(HERE, "survey.swift")], check=True, stderr=subprocess.DEVNULL)
        subprocess.run(["clang", "-dynamiclib", "-fobjc-arc", "-framework", "Cocoa", "-framework", "WebKit", "-o", sight,
                        os.path.join(ROOT, "tools/webbench/sight.m")], check=True)
        runs = []
        for n in range(AT_ONCE):
            listed, out = os.path.join(at, f"{n}.txt"), os.path.join(at, f"{n}.json")
            open(listed, "w").write("\n".join(pages[n::AT_ONCE]))
            runs.append((out, subprocess.Popen([survey, f"{before},{ROOT}/assets/page.js", listed, out, "5"],
                                               env={**os.environ, "DYLD_INSERT_LIBRARIES": sight})))
        done = []
        for out, run in runs:
            if run.wait() == 0:
                done += json.load(open(out))
    report(pages, done)


def report(pages, all_of_them):
    done = [p for p in all_of_them if p.get("chars")]
    print(f"{len(done)} of {len(pages)} pages; not loaded: {[p['url'] for p in all_of_them if not p.get('chars')]}")
    for p in done:
        share = f"{100 * p['letters_known'] / p['letters']:.0f} %" if p.get("letters") else "-"
        lacks = ", ".join(f"{v['none']} {name}" for name, v in p["judge"]["classes"].items() if v["none"]) if p.get("judge") else ""
        print(f"  {p['url'][8:60]:54}{p['chars']:7} characters {p['read_ms']:5.0f} ms  words seen that are read {share:>5}  without a number: {lacks or 'none'}")
    was, now = counted(done, "old_judge"), counted(done, "judge")
    for name in sorted(now):
        n = sum(now[name].values())
        print(f"{name:22}{n:7}  with a number of its own: {100 * was[name]['own'] / max(1, sum(was[name].values())):5.1f} % before, {100 * now[name]['own'] / n:5.1f} % now;"
              f" with none: {was[name]['none']} before, {now[name]['none']} now")
    total = lambda key: sum(p.get(key, 0) for p in done)
    middle = lambda key: sorted(p[key] for p in done if key in p)[len(done) // 2 - 1]
    print(f"characters: {total('old_chars')} before, {total('chars')} now; a number without a name: {total('old_bare')} before, {total('bare')} now")
    print(f"at the median: read {middle('old_ms'):.1f} ms before, {middle('read_ms'):.1f} ms now; a picture {middle('shot_ms'):.1f} ms; its words recognised {middle('ocr_ms'):.0f} ms")
    print(f"words seen that are read: {100 * total('letters_known') / total('letters'):.1f} %")
    on = collections.Counter(line["on"] for p in done for line in p.get("lost", []))
    print("lines that are not are on:", ", ".join(f"{name} {n}" for name, n in on.most_common()))


def counted(pages, key):
    all_of_it = collections.defaultdict(collections.Counter)
    for page in pages:
        for name, how in (page.get(key) or {"classes": {}})["classes"].items():
            all_of_it[name].update(how)
    return all_of_it


if __name__ == "__main__":
    main()
