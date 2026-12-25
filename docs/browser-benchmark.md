# Driving a page: `nyx web` beside screenshots

An agent can drive a page by looking at a picture of all of it after each step
and clicking a point. `nyx web` gives it text, references and parts of pictures
instead ([command line](command-line.md#web-pages)). This compares the two, on
the same local pages in the same engine.

**No model takes part.** The steps are scripted. "Good" says that the mechanics
of a way reach the goal, which is checked in the page or at its server at the
end. It does not say that a model would find the way there.

## Running it

```sh
scripts/compare-web.sh DIR                      # all of it, about an hour
scripts/compare-web.sh DIR chrome-login sight   # only these parts
NYX_COMPARE_RUNS=1 scripts/compare-web.sh DIR   # one run of each, about 12 minutes
```

It prints the table and writes `report.html` (one file, no network, with the
assumptions open to change), `results.json` and `results.md` to `DIR`. The parts
are `sight`, and `webkit-` or `chrome-` with `login`, `form`, `long`, `late`,
`sparse`, `shifting`, `canvas`, `motion`, `complex`, `repeat` or `unchanged`. Most
take one to two minutes; `motion`, `complex` and `repeat` take four to eight. A part that
is run again takes the place of its older numbers in `DIR/parts`.

It runs in a release build, one part after the other. Run nothing else beside it.
It opens no window and no public site, and uses a Chrome profile of its own.

## The ways

| | Way | How |
|---|---|---|
| A1 | Screenshots, fixed pause | One action, 0.5 s, a picture of all that is in view |
| A2 | Screenshots, once still | The same, but pictures are taken every 0.1 s until two are the same, for 3 s at most |
| A3 | Screenshots, several actions a turn | As A2, with all actions one picture is enough for sent together |
| B | `nyx web`, single commands | As the [skill](../skills/nyx-web/SKILL.md) advises, with `--read` and `--until-text` |
| C | `nyx web`, batch and partial reads | `batch`, `--find`, `--changes` |
| D | `nyx web`, saved flow | The first time as C, then `flow save`, then `flow run` |
| P | `nyx web`, pictures of changes | `shot --small` once, then `shot --changes` |

The page is 1280 x 800 with two dots to a pixel, in both engines. The pictures of A
are reduced to 1280 x 800: that is the size Anthropic's documentation advises for web
pages, and none of the models counted here reduces it further. The pause of
0.5 s is the default in the example there. The same documentation lets a model send
several actions in one turn, so A3 is no invention.

What favours A:

- Its points come from the page's true layout at the time of the picture. A model has
  to read them from the picture, and can miss.
- Its actions follow at once. A model takes seconds, in which the page goes on. Only
  the two lines "with 3 s before each action" of task 7 play that.
- In WebKit its page is driven as the person's own, without NyX's prompts.
- What is wanted is seen at once in a picture, however small it is.

What favours `nyx web`: the pages are plain and well made, with labels and real
buttons, and the scripts know which words to look for.

## What is counted

- **Calls** (LLM calls): the replies that go back to the agent and that it has to look at
  before it goes on. The rule is the same for all ways. An action of A and the picture
  after it are one. A command, a batch or a run of a flow is one. So is
  each `wait` for a person's answer. A picture `nyx web shot` wrote takes one more, to
  open the file. The agent's last word is left out everywhere.
- **Picture tokens** are estimates by the published rules of Anthropic's standard models
  (`crates/nyx-sight/src/tokens.rs`). The report has four others too.
- **Text tokens** are estimates: the characters were counted, those the agent was given
  and those it wrote, and divided by 4, a rule of thumb for English. The
  report lets you change it.
- **Time** is measured, without any model. It includes what a page takes to answer (0.1 s
  for each, 2.5 s for the late result) and, in WebKit, half a second for each prompt: the
  least a person can take.
- **CPU** is that of this program and of the engine: WebKit's page and GPU processes, or all
  of Chrome's. WebKit's network process is left out.
- **Memory** is the most at one time: what a run added to this program, and all that the
  engine held. All ways share the program and it keeps some of what it had, so
  the first number says little about one way.
- **With a model** is not measured. It is the time, plus 2.12 s for each call and what is
  written at 104 tokens a second: the figures of one mid-sized hosted model by
  [Artificial Analysis](https://artificialanalysis.ai) in December
  2026. 60 tokens written besides each action are assumed. A context that
  grows is not in it.

## Results

Apple M4 Pro, 24 GB of memory, December 2026, in normal use. Five runs of each way, in
turns. A number is the median, with the 95th percentile in brackets where it is another;
of five runs that is the worst one. Where the engines differ, WebKit comes first and then
Chrome. CPU and memory of every line are in the report.

**1 Login, then a button in one row**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 7 | 9338 | 86 | 3.99 (4.01) / 4.09 (4.11) | 23.7 / 23.8 |
| A2 once still | 5 of 5 | 9 / 7 | 12006 / 9338 | 100 / 86 | 4.75 (4.77) / 2.75 (2.84) | 30.0 / 22.5 |
| A3 several actions a turn | 5 of 5 | 3 | 4002 | 86 | 1.47 / 1.69 (1.71) | 10.4 / 10.6 |
| B single commands | 5 of 5 | 10 / 5 | 0 | 279 / 256 | 2.46 (2.47) / 0.97 (0.98) | 30.0 / 14.9 |
| C batch and partial reads | 5 of 5 | 8 / 3 | 0 | 309 / 196 | 2.43 (2.46) / 0.95 (0.98) | 24.8 / 9.5 |

**2 A form of 8 fields**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 16 | 21344 | 184 | 9.02 (9.06) / 9.26 (9.28) | 53.9 (54.0) / 54.2 |
| A2 once still | 5 of 5 | 17 / 16 | 22678 / 21344 | 191 / 184 | 6.13 (6.17) / 5.42 (5.50) | 53.8 (53.9) / 50.3 (50.4) |
| A3 several actions a turn | 5 of 5 | 2 | 2668 | 184 | 1.25 (1.28) / 1.45 (1.49) | 8.4 / 8.6 |
| B single commands | 5 of 5 | 12 / 10 | 0 | 216 / 224 | 1.71 (1.74) / 1.39 | 34.8 (34.9) / 29.0 (29.1) |
| C batch and partial reads | 5 of 5 | 4 / 2 | 0 | 280 / 266 | 1.72 / 1.38 (1.41) | 13.2 / 7.4 |

**3 A fact in a long page**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 16 | 21344 | 336 | 9.15 (9.17) / 9.71 (9.78) | 55.5 / 56.1 (56.2) |
| A2 once still | 5 of 5 | 16 | 21344 | 336 | 5.06 (5.08) / 6.22 (6.27) | 51.4 (51.5) / 52.6 |
| A3 several actions a turn | 5 of 5 | 16 | 21344 | 336 | 5.49 (5.50) / 6.76 (6.81) | 51.9 / 53.1 (53.2) |
| B single commands | 5 of 5 | 1 | 0 | 13856 / 13880 | 0.28 (0.29) / 0.30 | 3.1 |
| C batch and partial reads | 5 of 5 | 1 | 0 | 284 / 308 | 0.29 (0.30) | 3.1 |

**4 A result that comes late**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 5 | 6670 | 52 | 4.89 (4.93) / 4.94 | 18.9 |
| A2 once still | 5 of 5 | 5 | 6670 | 52 | 3.73 (3.75) / 4.76 (4.77) | 17.7 / 18.7 (18.8) |
| A3 several actions a turn | 5 of 5 | 5 | 6670 | 52 | 3.66 (3.67) / 3.81 (3.83) | 17.6 (17.7) / 17.8 |
| B single commands | 5 of 5 | 3 | 0 | 82 / 106 | 2.94 (2.96) / 2.97 | 11.3 / 11.3 (11.4) |
| C batch and partial reads | 5 of 5 | 3 | 0 | 88 / 112 | 2.95 / 2.97 (2.98) | 11.4 |

**5 Three sparse changes in a still page**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 4 | 5336 | 50 | 2.36 (2.37) / 2.44 (2.45) | 13.6 / 13.7 |
| A2 once still | 5 of 5 | 4 | 5336 | 50 | 1.33 (1.34) / 1.48 (1.53) | 12.6 / 12.7 (12.8) |
| A3 several actions a turn | 5 of 5 | 4 | 5336 | 50 | 1.42 (1.44) / 1.60 (1.63) | 12.7 / 12.9 |
| B single commands | 5 of 5 | 4 | 0 | 1176 / 1201 | 0.80 (0.81) / 0.80 | 11.9 |
| C batch and partial reads | 5 of 5 | 4 | 0 | 430 / 454 | 0.79 (0.81) / 0.79 | 11.9 |
| P pictures of changes | 5 of 5 | 9 | 1526 / 1590 | 750 / 816 | 1.01 (1.03) / 1.18 (1.20) | 27.3 / 27.5 |

**5b The same, where a change also shifts the columns**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 4 | 5336 | 52 | 2.37 / 2.42 (2.46) | 13.7 |
| A2 once still | 5 of 5 | 4 | 5336 | 52 | 1.33 (1.34) / 1.52 (1.56) | 12.6 / 12.8 |
| A3 several actions a turn | 5 of 5 | 4 | 5336 | 52 | 1.42 (1.43) / 1.67 (1.68) | 12.7 / 13.0 |
| B single commands | 5 of 5 | 4 | 0 | 1179 / 1203 | 0.80 / 0.79 (0.81) | 11.9 |
| C batch and partial reads | 5 of 5 | 4 | 0 | 432 / 456 | 0.79 (0.81) / 0.79 (0.80) | 11.9 |
| P pictures of changes | 5 of 5 | 9 | 3686 / 3666 | 752 / 818 | 1.02 / 1.22 | 27.4 / 27.6 |

**6 Text and a button only in a canvas**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 2 | 2668 | 26 | 1.23 (1.24) / 1.25 (1.27) | 6.9 |
| A2 once still | 5 of 5 | 2 | 2668 | 26 | 0.71 (0.72) / 0.79 (0.81) | 6.4 / 6.4 (6.5) |
| A3 several actions a turn | 5 of 5 | 2 | 2668 | 26 | 0.76 (0.77) / 0.83 (0.88) | 6.4 / 6.5 |
| B single commands | 5 of 5 | 4 | 0 | 189 / 213 | 0.73 (1.14) / 0.81 (1.22) | 11.8 (12.2) / 11.9 (12.3) |
| C batch and partial reads | 5 of 5 | 3 | 0 | 204 / 228 | 0.65 (0.74) / 0.71 (0.80) | 9.0 (9.1) / 9.1 (9.2) |
| P pictures of changes | 5 of 5 | 5 | 1398 | 284 / 308 | 0.55 / 0.60 (0.62) | 15.1 / 15.2 |

**7 A page with animation and a feed**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 2 | 2668 | 26 | 1.22 (1.24) / 1.37 (1.38) | 6.9 / 7.0 |
| A1, 3 s before each action | 0 of 5 | 10 | 13340 | 86 | 19.72 (19.74) / 20.25 (20.35) | 47.5 / 48.1 (48.2) |
| A2 once still | 5 of 5 | 2 | 2668 | 26 | 6.23 (6.31) / 6.42 (6.47) | 11.9 (12.0) / 12.1 |
| A3 several actions a turn | 5 of 5 | 2 | 2668 | 26 | 6.24 (6.27) / 6.39 (6.41) | 11.9 / 12.0 (12.1) |
| B single commands | 5 of 5 | 2 | 0 | 160 / 184 | 3.15 / 3.16 (3.18) | 8.8 |
| C batch and partial reads | 5 of 5 | 2 | 0 | 96 / 120 | 0.15 | 5.9 |
| C, 3 s before each action | 5 of 5 | 2 | 0 | 96 / 120 | 6.14 (6.15) / 6.17 (6.19) | 11.9 |

**8 The complex page**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 10 | 13340 | 158 | 5.99 (6.02) / 7.01 (7.16) | 34.5 / 35.5 (35.7) |
| A2 once still | 5 of 5 | 10 | 13340 | 158 | 30.66 (30.82) / 31.02 (31.77) | 59.1 (59.3) / 59.5 (60.3) |
| A3 several actions a turn | 5 of 5 | 6 | 8004 | 158 | 18.72 (18.97) / 19.29 (19.41) | 36.4 (36.7) / 37.0 (37.1) |
| B single commands | 5 of 5 | 5 | 0 | 2722 / 2746 | 1.17 (1.19) / 1.22 (1.23) | 15.1 |
| C batch and partial reads | 5 of 5 | 2 | 0 | 894 / 918 | 1.16 (1.17) / 1.23 (1.24) | 7.0 / 7.0 (7.1) |

**9 Task 1 five times, twice after a new layout**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 35 | 46690 | 428 | 19.96 (20.00) / 20.53 (20.60) | 118.5 / 119.0 (119.1) |
| A2 once still | 5 of 5 | 44 (45) / 35 | 58696 (60030) / 46690 | 496 / 428 | 22.66 (23.85) / 13.83 (13.92) | 146.1 (150.0) / 112.3 (112.4) |
| A3 several actions a turn | 5 of 5 | 15 | 20010 | 428 | 7.31 (7.32) / 8.54 (8.64) | 51.9 / 53.1 (53.2) |
| B single commands | 5 of 5 | 50 / 25 | 0 | 1531 / 1404 | 12.32 (12.33) / 4.81 (4.86) | 150.1 (150.2) / 74.3 |
| C batch and partial reads | 5 of 5 | 40 / 15 | 0 | 1600 / 1034 | 12.28 (12.31) / 4.85 (4.86) | 124.2 / 47.6 |
| D saved flow | 5 of 5 | 25 / 8 | 0 | 1519 / 576 | 12.22 (12.23) / 4.81 (4.84) | 84.0 / 27.7 |

**Nothing changed: asked three times**

| Way | Good | Calls | Picture tokens, est. | Text tokens, est. | Time, s | With a model, s |
|---|---|---|---|---|---|---|
| A1 0.5 s pause | 5 of 5 | 3 | 4002 | 0 | 2.36 (2.37) / 2.43 (2.44) | 10.4 (10.5) / 10.5 |
| A1 0.5 s pause, with a spinner | 5 of 5 | 3 | 4002 | 0 | 2.37 (2.38) / 2.63 (2.66) | 10.5 / 10.7 (10.8) |
| C batch and partial reads | 5 of 5 | 3 | 0 | 67 | 1.80 (1.81) / 1.83 | 10.1 |
| C batch and partial reads, with a spinner | 5 of 5 | 3 | 0 | 67 | 1.81 / 1.82 (1.83) | 10.1 |
| P pictures of changes | 5 of 5 | 3 | 0 | 152 | 2.03 (2.04) / 2.14 (2.17) | 10.9 / 11.0 |
| P pictures of changes, with a spinner | 5 of 5 | 5 / 6 | 128 / 192 | 223 / 259 | 2.06 (2.07) / 2.28 (2.30) | 16.7 / 19.8 |

**Processor time**, in ms: this program + the engine, medians

| Task | A1, WebKit | A2, WebKit | C, WebKit | A1, Chrome | A2, Chrome | C, Chrome |
|---|---|---|---|---|---|---|
| 1 Login, then a button in one row | 406 + 109 | 804 + 116 | 83 + 128 | 76 + 659 | 102 + 836 | 19 + 368 |
| 2 A form of 8 fields | 915 + 214 | 1479 + 195 | 84 + 154 | 186 + 1017 | 242 + 1398 | 26 + 387 |
| 3 A fact in a long page | 1073 + 214 | 1638 + 175 | 17 + 40 | 241 + 1397 | 338 + 2202 | 8 + 116 |
| 4 A result that comes late | 320 + 82 | 506 + 80 | 86 + 97 | 66 + 412 | 80 + 550 | 33 + 303 |
| 5 Three sparse changes in a still page | 255 + 62 | 387 + 57 | 44 + 107 | 57 + 329 | 72 + 442 | 14 + 207 |
| 5b The same, where a change also shifts the columns | 265 + 66 | 392 + 61 | 44 + 110 | 56 + 325 | 80 + 467 | 13 + 215 |
| 6 Text and a button only in a canvas | 126 + 49 | 184 + 38 | 211 + 49 | 23 + 197 | 26 + 252 | 126 + 184 |
| 7 A page with animation and a feed | 135 + 59 | 1756 + 239 | 17 + 35 | 27 + 278 | 215 + 1514 | 5 + 90 |
| 8 The complex page | 985 + 654 | 11700 + 2004 | 79 + 282 | 197 + 2070 | 1482 + 13143 | 18 + 433 |
| 9 Task 1 five times, twice after a new layout | 2056 + 535 | 4007 + 569 | 436 + 688 | 387 + 3354 | 520 + 4063 | 96 + 1936 |

The engine held 202 to 375 MB in WebKit and 554 to 722 MB in Chrome, much the same in all ways of
a task.

### Where screenshots are as good or better

- **Text only in a canvas.** A picture shows it at once: 2 calls, where `nyx web` needs 3
  or 4, as the text has to be recognised first. It is also ahead with a model's time.
- **Several actions a turn (A3).** Most of what `batch` saves in calls comes from sending
  steps together, and that works with screenshots too. For the login and the form A3 needs
  as many calls as C in Chrome, and fewer in WebKit. Only the tokens and what
  the points rest on differ.
- **WebKit's prompts.** A password and a form each cost a call and the person's time. So in
  WebKit a login takes `nyx web` more calls than A1, and a saved flow needs 4 calls
  each time, where A3 needs 3. The prompts are there on purpose; screenshots had none here.
- **Pictures of changes cost calls.** P needs 9 calls where A needs 4, as each file has to
  be opened. When the text says what changed, C is better than either.
- **A page that never is still.** `nyx web open --read` waits 3 s there, so B is slower than
  A1 without a model. `--until-text` avoids it (C). A2 is far worse in such pages.
- **Instructions.** The skill is about 2,929 tokens (estimated), once in each session, and
  each file beside it that a task needs 290 to 990 more. For one short task that is most of
  what the pictures of A3 cost (4002 for the login), and less than those of A1 (9338).

## Real pages

The pages above are made for this. `tools/websurvey/run.py` opens 56 public pages in
WebKit instead, among them documentation, news, shops, upload tools and demos of form
controls, in three languages, and only looks at them. It compares what `nyx web read`
gives with the words macOS recognises on the screen, and with what the page can be
pressed at. Each page is read before and after a change, on the same load.

| | Before | Now |
|---|---|---|
| Links and controls with a reference | 100 % | 100 % |
| Labels of a box, a round button or a file field that is not laid out | 93.2 % | 100 % |
| Pressed by a script, with the hand or a role, and no reference in or around it | 26 of 413 | 7 |
| Characters of all pages | 768,883 | 769,200 |
| Reading a page, at the median | 5.2 ms | 5.2 ms |

98.5 % of the letters seen on the screen are in the text. Most lines that are not are in
pictures (29) and frames (7). A picture took 8.6 ms at
the median and recognising its words 246 ms, some 50 times as long as reading the text. So
a picture is worth its cost for how a page looks and for what is only drawn, and hardly
ever for finding where to click.

What this does not tell: whether a click does what it should (`agent-labels` checks that
in both engines, on a page of its own), and pages behind a login, such as editors.

## Against the targets

| Target | Verdict | Numbers |
|---|---|---|
| Diff of two frames < 5 ms at 1080p | **Met** | p95 at most 0.26 ms |
| Local work < 20 ms a frame | **Met, by little on the largest screen** | A scrolled frame, p95: 11.3 ms at 1920x1080, 12.2 ms at 2560x1600, 19.6 ms at 3840x2160 (1920x1080 on a Retina screen; 32.4 ms before two loops were made faster for it). Writing the picture as PNG takes about 2 ms more, and is not in it |
| 80–95 % fewer visual tokens on sparse changes | **Met in part** | 94–95 % fewer for each change that leaves the rest where it is, but 70–71 % for the whole task with its first picture. When a change moves the columns of a table, 41–42 %. On the complex page, 11 of 12 small changes save at least 80 %, one 77 %; its 5 large ones were sent whole. With Gemini's rules a crop costs as much as a whole picture, so nothing is saved |
| 50–80 % fewer LLM calls on repeated workflows | **Met in part** | Five times, with learning and saving, in Chrome: 8 calls for 35 (A1, 77 % fewer), 25 (B, 68 %), 15 (A3 and C, 47 %). In WebKit: 25 for 35 (A1, 29 %), 50 (B, 50 %), 40 (C, 38 %), and more than the 15 of A3 |
| Nothing sent for unchanged frames | **Met in part** | A still page: no picture, and no observation in 5 s. In these runs `shot --changes` sent a crop of a spinner in 2 or 3 of 3 looks; since then it leaves out what never rests, for some more time to answer, and the table above is not measured again. The watcher sent one observation in 8 s of the busy page left alone. `read --changes` always answers with some 67 characters |

## What this does not show

- Whether a model reaches the goal, how often it misreads a picture or a reply, or takes
  a needless step. The steps here are the best ones, known beforehand.
- Whole tasks on real sites: slow networks, frames, sites that refuse automation. What is
  read of real pages is measured [above](#real-pages).
- What tokens are billed. Text is divided by 4, and references and Vietnamese or Japanese
  text take more. With each call the whole conversation is read again, cached or not;
  that is counted nowhere, and weighs on the way with more calls.
- Other tools. A is written for this comparison and takes its pictures through NyX's web
  view, at two dots to a pixel, and reduces them here. In WebKit that takes most of
  A's processor time; a tool that takes smaller pictures would use less.
- In WebKit, real mouse events: the window is never shown, so the click of A is made by a
  script, as NyX's own are.

---

[Back to Browser](browser.md)
