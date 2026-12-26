#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["weasyprint>=63"]
# ///
"""Builds the NyX User Guide as one PDF for each language.

    docs/manual/build.py            every language that has a folder in src/
    docs/manual/build.py vi ja      only these

Each language is a folder of chapter files, `src/<code>/NN-name.html`, and a
`strings.json` with the words of the cover and the contents page. `00-*.html`
is front matter; every other file is a numbered chapter that holds one
`<section class="chapter">` with an `<h1>`. Chapter numbers, figure numbers,
ids and the contents page are made here, so that a translation cannot break
them. Pictures are named from `docs/`, as in `screenshots/git.png`.

Needs Pango, which WeasyPrint draws text with: `brew install pango`.
"""

import html
import json
import os
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
DOCS = HERE.parent
BREW_LIB = "/opt/homebrew/lib"

# dyld reads this only as a process starts, so start again with it set.
if sys.platform == "darwin" and BREW_LIB not in os.environ.get("DYLD_FALLBACK_LIBRARY_PATH", ""):
    os.environ["DYLD_FALLBACK_LIBRARY_PATH"] = BREW_LIB
    os.execv(sys.executable, [sys.executable, *sys.argv])

from weasyprint import HTML  # noqa: E402


OTHER_SCRIPT = re.compile(r"[\w.-]*[\u0400-\u04ff\u1ea0-\u1eff\u0102\u0103\u0110\u0111\u01a0\u01a1\u01af\u01b0][\w.-]*")


def mark_other_scripts(page: str) -> str:
    """Wraps Cyrillic and Vietnamese words, which a CJK font draws badly."""
    parts = re.split(r"(<[^>]+>)", page)
    return "".join(
        part if part.startswith("<") else OTHER_SCRIPT.sub(lambda m: f'<span class="lat">{m.group(0)}</span>', part)
        for part in parts
    )


def text_of(fragment: str) -> str:
    return html.unescape(re.sub(r"<[^>]+>", "", fragment)).strip()


def chapter(source: str, number: int, strings: dict, toc: list) -> str:
    """Numbers one chapter file: its section, headings and figures."""
    cid = f"ch{number:02d}"
    source = re.sub(r'<section class="chapter"[^>]*>', f'<section class="chapter" id="{cid}">', source, count=1)

    title = re.search(r"<h1[^>]*>(.*?)</h1>", source, re.S)
    if not title:
        raise SystemExit(f"chapter {number}: no <h1>")
    lede = re.search(r'\s*<p class="lede">.*?</p>', source[title.end():], re.S)
    lede_html = lede.group(0) if lede and lede.start() == 0 else ""
    head = (
        f'<header class="chapter-head"><p class="chapter-num">{html.escape(strings["chapter"])}'
        f'<span class="big">{number}</span></p><h1>{title.group(1)}</h1>{lede_html}</header>'
    )
    end = title.end() + (lede.end() if lede_html else 0)
    source = source[: title.start()] + head + source[end:]
    entry = {"id": cid, "n": number, "title": text_of(title.group(1)), "sections": []}
    toc.append(entry)

    count = 0

    def section(match):
        nonlocal count
        count += 1
        sid = f"{cid}-s{count}"
        entry["sections"].append((sid, text_of(match.group(1))))
        return f'<h2 id="{sid}">{match.group(1)}</h2>'

    source = re.sub(r"<h2[^>]*>(.*?)</h2>", section, source, flags=re.S)

    figures = 0

    def figure(_match):
        nonlocal figures
        figures += 1
        label = strings["figure"].format(n=f"{number}.{figures}")
        return f'<figcaption><span class="fig-no">{html.escape(label)}</span>'

    return re.sub(r"<figcaption>", figure, source)


def contents(strings: dict, toc: list) -> str:
    rows = []
    for entry in toc:
        rows.append(
            f'<li class="t1"><a href="#{entry["id"]}"><span class="n">{entry["n"]}</span>'
            f'{html.escape(entry["title"])}</a></li>'
        )
        rows.extend(
            f'<li class="t2"><a href="#{sid}">{html.escape(title)}</a></li>' for sid, title in entry["sections"]
        )
    return f'<section class="toc"><h1>{html.escape(strings["contents"])}</h1><ol>{"".join(rows)}</ol></section>'


def cover(strings: dict) -> str:
    e = html.escape
    return f"""<section class="cover">
<div class="glow"></div>
<div class="inner">
  <img class="icon" src="../assets/icon-1024.png" alt="">
  <p class="brand">NyX</p>
  <h1 class="doc-title" data-running="{e(strings["running"])}">{e(strings["title"])}</h1>
  <p class="tagline">{e(strings["tagline"])}</p>
  <div class="foot">
    <div><b>{e(strings["edition"])}</b>{e(strings["for_version"])}</div>
    <div class="langs"><b>{e(strings["language_name"])}</b>{e(strings["also_in"])}</div>
  </div>
</div>
<div class="band"></div>
</section>"""


def build(code: str) -> Path:
    folder = HERE / "src" / code
    strings = json.loads((folder / "strings.json").read_text(encoding="utf-8"))
    files = sorted(folder.glob("[0-9][0-9]-*.html"))
    front = [f.read_text(encoding="utf-8") for f in files if f.name.startswith("00-")]
    toc: list = []
    chapters = [
        chapter(f.read_text(encoding="utf-8"), number, strings, toc)
        for number, f in enumerate((f for f in files if not f.name.startswith("00-")), start=1)
    ]
    page = (
        f'<!DOCTYPE html><html lang="{code}"><head><meta charset="utf-8">'
        f'<title>{html.escape(strings["pdf_title"])}</title>'
        f'<meta name="author" content="NyX"><meta name="description" content="{html.escape(strings["tagline"])}">'
        f'<link rel="stylesheet" href="manual/guide.css">'
        f'<style>@page {{ @top-left {{ content: {json.dumps(strings["running"], ensure_ascii=False)}; }} }}</style></head><body>'
        + cover(strings) + "".join(front) + contents(strings, toc) + "".join(chapters)
        + "</body></html>"
    )
    if code in ("ja", "zh", "ko"):
        head, body = page.split("<body>", 1)
        page = head + "<body>" + mark_other_scripts(body)
    out = HERE / "pdf" / f"NyX-User-Guide-{code}.pdf"
    out.parent.mkdir(exist_ok=True)
    document = HTML(string=page, base_url=str(DOCS) + "/").render()
    document.write_pdf(out, optimize_images=True, jpeg_quality=88, dpi=200)
    print(f"{code}: {len(document.pages)} pages, {out.stat().st_size / 1e6:.1f} MB  {out}")
    return out


if __name__ == "__main__":
    codes = sys.argv[1:] or sorted(p.name for p in (HERE / "src").iterdir() if (p / "strings.json").exists())
    for code in codes:
        build(code)
