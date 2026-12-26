#!/usr/bin/env python3
"""Check the structure and protected technical literals of guide translations."""

import json
import re
import sys
from pathlib import Path


SOURCE = Path(__file__).resolve().parent / "src"
LANGUAGES = ("vi", "ja", "zh", "ko", "fr", "de", "es", "pt", "ru")
TAGS = re.compile(r"<[^>]+>")
PROTECTED = re.compile(
    r"<(code|kbd|cite)>(.*?)</\1>|<span class=\"ui\">(.*?)</span>", re.S
)
PRE = re.compile(r"<pre>.*?</pre>", re.S)
COMMENT = re.compile(r'<span class="c">.*?</span>', re.S)


def literals(document: str) -> list[str]:
    return [match.group(0) for match in PROTECTED.finditer(document)]


def examples(document: str) -> list[str]:
    return [COMMENT.sub('<span class="c"></span>', block) for block in PRE.findall(document)]


def check(language: str) -> list[str]:
    reference = SOURCE / "en"
    target = SOURCE / language
    problems = []
    reference_files = {file.name for file in reference.glob("[0-9][0-9]-*.html")}
    target_files = {file.name for file in target.glob("[0-9][0-9]-*.html")}

    if reference_files != target_files:
        problems.append(f"chapter files differ: {sorted(reference_files ^ target_files)}")

    reference_strings = json.loads((reference / "strings.json").read_text())
    target_strings = json.loads((target / "strings.json").read_text())
    if reference_strings.keys() != target_strings.keys() or "{n}" not in target_strings.get("figure", ""):
        problems.append("cover and figure strings differ in structure")

    for filename in sorted(reference_files & target_files):
        original = (reference / filename).read_text()
        translated = (target / filename).read_text()
        if TAGS.findall(original) != TAGS.findall(translated):
            problems.append(f"{filename}: markup differs")
        if literals(original) != literals(translated):
            problems.append(f"{filename}: command, key, citation or UI label differs")
        if examples(original) != examples(translated):
            problems.append(f"{filename}: executable example differs")

    return problems


if __name__ == "__main__":
    failed = False
    for language in sys.argv[1:] or LANGUAGES:
        problems = check(language)
        failed |= bool(problems)
        print(f"{language}: {len(problems)} problems" if problems else f"{language}: ok")
        for problem in problems:
            print(f"  {problem}")
    sys.exit(int(failed))
