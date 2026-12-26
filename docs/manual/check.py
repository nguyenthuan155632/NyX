#!/usr/bin/env python3
"""Checks a translation against English: same files, same tags in the same
order, and the parts that must stay as they are (code, keys, links).

    docs/manual/check.py vi
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TAG = re.compile(r"<[^>]+>")
KEEP = re.compile(r"<(code|kbd)>(.*?)</\1>", re.S)


def main(code: str) -> int:
    en, other = HERE / "src" / "en", HERE / "src" / code
    bad = 0
    keys_en = json.loads((en / "strings.json").read_text(encoding="utf-8")).keys()
    strings = json.loads((other / "strings.json").read_text(encoding="utf-8"))
    if set(keys_en) != set(strings) or "{n}" not in strings.get("figure", ""):
        print("strings.json: keys differ, or {n} is missing in figure")
        bad += 1
    for source in sorted(en.glob("*.html")):
        target = other / source.name
        if not target.exists():
            print(f"{source.name}: missing")
            bad += 1
            continue
        a, b = source.read_text(encoding="utf-8"), target.read_text(encoding="utf-8")
        ta, tb = TAG.findall(a), TAG.findall(b)
        if ta != tb:
            at = next((i for i, (x, y) in enumerate(zip(ta, tb)) if x != y), min(len(ta), len(tb)))
            print(f"{source.name}: tags differ at tag {at}: en {ta[at:at + 2]} / {code} {tb[at:at + 2]}")
            bad += 1
        ka, kb = [m[1] for m in KEEP.findall(a)], [m[1] for m in KEEP.findall(b)]
        if ka != kb:
            at = next((i for i, (x, y) in enumerate(zip(ka, kb)) if x != y), min(len(ka), len(kb)))
            print(f"{source.name}: code or key changed: en {ka[at:at + 1]} / {code} {kb[at:at + 1]}")
            bad += 1
        if "—" in b:
            print(f"{source.name}: has an em dash")
            bad += 1
    print(f"{code}: {'ok' if not bad else f'{bad} problems'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(max(main(code) for code in sys.argv[1:]))
