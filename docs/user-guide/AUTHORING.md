# Writing the NyX User Guide

The guide is a printed manual, built by `build.py` into one PDF for each
language. This page says how a chapter is written, which pieces of a page
exist, and how a translation is made.

## Who reads it

Someone who has just installed NyX and has never used it. They know what a
terminal is, and no more. They read a chapter from top to bottom, on paper or
as a PDF, away from the app.

## What a chapter does

It explains **how a feature works**, in prose, the way the maker of a camera
or a car explains it:

- what the feature is for, in one or two plain sentences;
- the idea behind it: what NyX does when you use it, where things go, who
  decides what, what is kept and what is not;
- a short walk through a first use, as a story of a real task;
- what it will not do, what it asks you first, what leaves the Mac.

It is **not a key reference**. Do not list every key or every option; the
reference pages in `docs/` do that. Name only the one or two keys or buttons
that open a feature, in passing. Never write a table of shortcuts.

Every fact must come from `docs/*.md`, `README.md` or the code. Do not invent
a feature, a number, a menu or a behaviour. When the docs do not say, leave
it out.

## Voice

- Plain words, short sentences, active verbs, "you" for the reader. One idea
  in a paragraph. Explain a term the first time it is used.
- Calm and exact, like a manufacturer: no hype, no jokes, no exclamation
  marks, no emoji, no "simply" or "just".
- Paragraphs carry the explanation. Lists are for things that are truly a
  list. Aim at 700 to 1,300 words a chapter, with two to five pictures.
- No em dashes; use a comma, a colon or two sentences.

## A chapter file

`src/en/NN-name.html` holds exactly one section. The build adds the chapter
number, the ids, the figure numbers and the contents page, so write none of
those:

```html
<section class="chapter">
<h1>Voice typing</h1>
<p class="lede">One or two sentences that say what the chapter gives you.</p>

<div class="glance"><p class="glance-title">In this chapter</p>
<ul><li>…</li><li>…</li></ul></div>

<h2>How it works</h2>
<p>…</p>
…
<p class="sources"><b>Sources</b> <code>docs/voice.md</code></p>
</section>
```

- `<h2>` for the sections (they appear in the contents page), `<h3>` under
  them. Three to six `<h2>` in a chapter.
- A link to another chapter: `<a class="xref" href="#ch13">Chapter 13</a>`.
  The build adds the page number. The chapters and their ids:
  ch01 Meet NyX, ch02 Getting started, ch03 The window, tabs and panes,
  ch04 Working in the terminal, ch05 Finding files and text, ch06 Editing and
  previewing files, ch07 The Git panel, ch08 Reviews by your coding agents,
  ch09 The web browser, ch10 Pages your coding agent can drive, ch11 Browser
  Swarm, ch12 Pilot, ch13 Voice typing, ch14 The status bar, ch15 Settings
  and the command line, ch16 Privacy and safety, ch17 When something goes
  wrong, ch18 Glossary.
- Do not write "Figure 3" or "the figure on page 12" in the text: say "the
  picture below".
- End every chapter with the `sources` line, naming the docs it was taken
  from.

## Pieces of a page

`src/zz/01-sample.html` shows every one of them in use, and
`pdf/NyX-User-Guide-zz.pdf` shows how they print. Use only these classes.

| Piece | Markup |
|---|---|
| A key | `<kbd>⌘</kbd><kbd>P</kbd>`, one `kbd` for each key |
| A name on screen | `<span class="ui">Pilot</span>` |
| A new term, first use | `<span class="term">pane</span>` |
| Something typed | `<code>nyx setup</code>`; a block: `<pre>…</pre>`, with `<span class="c">` for a comment and `<span class="o">` for output |
| A screenshot | `<figure class="shot"><img src="screenshots/git.png" alt=""><figcaption>…</figcaption></figure>` |
| A smaller screenshot | add `half` to the figure's classes |
| Two side by side | `<figure class="pair shot"><div class="pair-row"><img …><img …></div><figcaption>…</figcaption></figure>` |
| A screenshot with numbered pins | `<div class="shot-wrap"><img …><span class="pin" style="left:8%;top:3%">1</span>…</div><ol class="legend"><li><b>Title bar.</b> …</li>…</ol>` inside the figure, before the caption |
| A diagram of steps | `<figure class="diagram-fig"><div class="diagram"><ol class="flow"><li><span class="step">1</span><b>Title</b>A line of text.</li>…</ol></div><figcaption>…</figcaption></figure>`; `flow down` stacks them; at most four across |
| Cards side by side | `<div class="cards"><div class="card mint"><p class="card-title">…</p><p>…</p></div>…</div>`; colours `mint`, `violet`, `amber`, `grey`, `red`; two to four cards |
| A drawing of the window | the `mock` pieces: `mock`, `mock-bar`, `mock-chip` (`on`), `mock-grow`, `mock-body`, `mock-side`, `mock-pane` (`mint`, `violet`, `amber` for its outline), `mock-col` to stack panes, `mock-status`, with `lbl`, `dim` and `prompt` for the text |
| A coloured dot | `<span class="dot mint"></span>` (`violet`, `amber`, `red`, or none for grey) |
| A callout | `<aside class="tip"><p class="callout-title">Tip</p><p>…</p></aside>`; kinds `note`, `tip`, `important`, `privacy`, `warning` |
| A quotation | `<blockquote><p>…</p><footer>NyX documentation, <cite>Voice typing</cite></footer></blockquote>`; add class `principle` for a rule NyX keeps |
| A first use, step by step | `<div class="example"><p class="example-title">Try it</p><ol class="steps"><li>…</li></ol></div>` |
| A table | `<table><thead><tr><th>…</th></tr></thead><tbody>…</tbody></table>`, for a true comparison only |
| Glossary | `<dl class="glossary"><dt>…</dt><dd>…</dd></dl>` |

Rules for pictures:

- Screenshots are in `docs/screenshots/`; look at one before you use it, and
  describe in the caption what the reader should notice in it. Use each
  screenshot once in the whole guide, in the chapter it belongs to.
- Look at the screenshot before placing pins: `left` and `top` are the centre
  of the pin, in percent of the picture. Three to six pins.
- A diagram is made of the boxes above, never of text inside an `<svg>`:
  words must be able to grow in another language. A small inline `<svg>`
  without words is fine as an icon.
- Keep text in a `flow` step or a card short: a title and one or two lines.
- Captions are full sentences that add something; they are not labels.

Quotations: each chapter carries one or two sentences quoted word for word
from the docs of that feature, the ones that state a rule or a promise
(`blockquote`, with the page it comes from in `<cite>`). Quote exactly; in a
translation the quotation is translated, and the name of the page stays.

## Translating

A language is a copy of `src/en/` under its code (`vi`, `ja`, `zh`, `ko`,
`fr`, `de`, `es`, `pt`, `ru`), with the same file names.

- Translate the text between the tags and the values in `strings.json`
  (keep its keys, and `{n}` in `figure`). Change no tag, class, `href`,
  `src`, `style` or file name, and drop no element.
- Keep as they are: `NyX`, names of products and programs (Claude Code,
  Codex, GitHub, WebKit, Chrome, ElevenLabs, Starship), everything in
  `<code>`, `<pre>` (translate only `<span class="c">` comments) and `<kbd>`,
  paths, and the names of files under `docs/`.
- Names that NyX shows on screen (`<span class="ui">`) stay in English, as
  the app shows them. Where it helps, add the meaning in brackets once.
- Spoken commands are words NyX listens for: keep “send”, “gửi”, “clear”,
  “xoá”, “stop listening”, “tắt mic” as they are, and explain them.
- Write as a native technical writer of that language would write a
  manufacturer's manual: natural, polite, exact, with the terms that
  language's Mac and developer community really use. Do not translate word
  for word. Keep the same facts, and add none.
- Preserve technical vocabulary where developers already use the English
  term. In particular, Git operations (`stage`, `commit`, `fetch`, `pull`,
  `push`, `force push`) must be recognizable as the corresponding Git
  operation. Use the established local terms for repository, branch, remote,
  upstream, diff and pull request, or retain the English where that is more
  natural. Never translate these terms as ordinary verbs or unrelated
  everyday nouns.
- Distinguish an API key from a keyboard key, a remote repository from a
  remote control, and a coding agent from a commercial agent. Explain a
  technical term at first use when necessary, then use it consistently.
- In Vietnamese, prefer the vocabulary developers use in practice: terminal,
  shell, repository, branch, commit, stage, push, pull, fetch, diff, remote,
  upstream, pull request (PR), API key, agent, workspace, tab, log and test.
  Translate the surrounding explanation into natural Vietnamese. A keyboard
  key is a phím, while an API key remains an API key. Common interface concepts
  such as thanh trạng thái, cửa sổ and thanh bên may be translated naturally.
- Preserve executable examples, including commands and their sample output
  inside window illustrations. Review translated headings, captions, glossary
  definitions and explanatory paragraphs for meaning and idiomatic technical
  usage, including text surrounding inline code and UI labels.
- Use the punctuation and quotation marks of the language. No em dashes.

Run `python3 docs/user-guide/check.py` before building the translated PDFs.
The check compares markup and protected technical literals against English.
Read the translated prose separately to check idiomatic usage and meaning.
