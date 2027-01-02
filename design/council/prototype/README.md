# The prototype

Two pages, each one file, without network, model or any code of NyX.

| | |
| --- | --- |
| [index.html](index.html) | **Live.** One Council with a real state. What you do changes it, and stays |
| [states.html](states.html) | **Still.** Every state as a picture with numbered notes. Arrow keys go through them |

## The live one

**It is a simulation.** What the agents say is written in `live/script.js`. They answer what you do, not what you mean: a sentence of your own gets a reply that fits the moment, not your words. Nothing is kept when the page is closed.

Three journeys, at the left. Each step can be done by hand in the window, or with *Do the next step for me* (`→`).

| | |
| --- | --- |
| **A. Debate** | Alone, reveal, a dispute, an experiment, a changed mind, your decision over an objection, approval, a changed plan |
| **B. Ideas** | Open talk, a whisper, an idea becomes a point, a branch, comparing, taking over, combining |
| **C. Build** | An approved plan, two at work, a contract changes, only its tasks are held, approval of the change, joining, review, landing |

**Something changes**, at the left: a new objective, `main` that moves (elsewhere, in files of the plan, rewritten), another branch to land on, a Codex that NyX cannot place.

Also try: *Past* (drag, then *Branch from here*), *Memory* (type `polling`), *Codex ends* and *NyX restarts*, *Phone* with *Phone loses its connection* while something changes on the Mac, *Narrow*, *Light*, *Start again*.

| Key | |
| --- | --- |
| `⇧⌘U`, `⇧⌘↩`, `Esc` | Forms of the seam |
| `g c` `g p` `g e` `g h` `g m` | Talk, Plan, Evidence, past, memory |
| `j` `k` `n` `r` `c` | Rows, next open one, write, decide it myself |
| `⇥` in the field | Who gets it |
| `⌘↩` | The main button |

**How it works** is how Council should: a list of events (`live/sim.js`), a state that is worked out from it, and everything drawn from that. Replay, branches and approvals use the same function. The events can be opened at the lower left.

**Not in it:** glass, the fonts of NyX, real terminals, voice, Pilot. Of the moves, *switch sides* and *tripwires* are only in the still pictures, as is blind comparison.

## Tested

In Chromium, by script, on 2 January 2027: the three journeys to their ends, and 61 checks, among them that a whisper is not a turn, that an approval changes no position, that an approval for an older plan is refused, that looking back adds no event, and that a branch leaves the main talk as it was. The rules have [43 tests of their own](../testing-strategy.md#regression-tests-of-21), which need only Node: `node regression.cjs`. Looked at in both looks and at two widths.

## Contrast

Computed from the colours in `style.css`, by the formula of WCAG 2:

| Least of | On the window, the surface and a chosen row | On sealed ground |
| --- | --- | --- |
| Dark: text, quiet text, both agents, states | 6.4 | 8.0 |
| Light: the same | 4.7 | 4.6 (the mint of the person is not used there) |

## Files

`threads.js` draws the figure for both pages. `live/` and `states/` are the parts of each. `python3 build.py` puts them together. Pictures are in `shots/`; those that begin with `live-` are from the live page.

---

[Back to the Council README](../README.md)
