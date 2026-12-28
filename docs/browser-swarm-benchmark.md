# Browser Swarm, measured

How much sooner is a suite of browser tests done when [several pages](browser-swarm.md) are
driven at once, and what does it cost? The same sixteen tests were played with 1, 2, 4 and
8 at a time, in the real app, in WebKit and in Chrome.

There are two kinds of numbers here, and they are not to be mixed:

- **[The browser alone](#the-browser-alone).** Scripts play the tests. No model takes part. It
  says what NyX and the engines can do.
- **[Agents with subagents](#agents-with-subagents).** An agent plans, and a subagent of its own does each
  test. Most of that time is the model's.

In short: with four at once the suite takes a little more than a quarter of the time in
WebKit and less than a third in Chrome, and every run finds the same. With eight it is faster
again, by less, and Chrome then needs 2.4 GB. A run goes on with **four** at a time unless
`--jobs` says otherwise.

## Running it

```sh
scripts/bundle.sh                              # first: it runs target/NyX.app
scripts/swarm-bench.sh DIR                     # the browser alone, about 35 minutes
scripts/swarm-bench.sh DIR webkit report       # only these parts
NYX_SWARM_RUNS=1 scripts/swarm-bench.sh DIR webkit report    # a quick look
NYX_SWARM_JOBS=4 scripts/swarm-agents.sh DIR claude          # one agent run. It is paid for
scripts/swarm-bench.sh DIR report              # the tables again, with the agent's
```

`DIR` gets `results.md` with all tables, `results.json`, and in `parts/` the numbers and
the exported results of each run. It is not kept in the repository.

It starts a second NyX with a home of its own, and opens a window. Leave that alone and
run nothing else beside it: it measures time. Before each run it waits until other
programs use less than two cores, for a quarter of an hour at most.

## The suite

`shop-bench-v1`, seed 47, is in [`scripts/swarm/suite.py`](../scripts/swarm/suite.py). It
tests [the shop](../tools/swarmshop/README.md) on this machine. Sixteen tests, eight kinds
twice: signing in, a wrong access code and then the right one, looking for an item, looking for a
kind of item, what a cart adds up to, a cart in a page of 390 x 844, an order, and
two clicks on Place order. Each has an account, a cart and orders of its own, in a session with
`--isolated`, and needs none of the others. Each says before it starts what has to be so in the end, 30 assertions in all.

One test fails each time, and is to: the shop of `double-order-1` takes an order
twice. So a run is right with **15 passed, 1 failed, 0 incomplete, 29 assertions that hold, 1
that does not and 0 missing**, and with the same text found for each.

The shop waits **300 ms** before each answer. A server on the same Mac takes a few
milliseconds, and [web.dev](https://web.dev/articles/ttfb) calls up to 0.8 s good for a site on
the web: a test site is between the two. The longer the wait, the more several at once save, so the
suite is also played with a shop that answers at once.

## How it is measured

- The steps are the commands a helper is told to use, each a `nyx web` process of its own, and each
  test reports what it found. Sixteen scripts start at once, and NyX lets `--jobs` of them go on.
- **Elapsed** is all of it: starting the run, making the sessions, waiting for a turn, the
  tests, writing the results, closing the pages, until the engine's processes for them are gone. Chrome
  keeps up to three for its next pages; those are not waited for.
- **Speedup** is the median with one worker divided by the median with several.
- **Memory** is the most at one time of NyX and all processes of its engine, as the
  physical footprint that Activity Monitor shows. macOS says which program WebKit's processes work for.
  Chrome's are the descendants of the NyX that started it.
- **CPU** is the processor time of the same processes and of the `nyx web` commands, divided by the
  time elapsed. One core all the time is 1.
- **Answers p95** stands for how soon NyX takes a key. The app is asked for its list of tabs every 50 ms.
  Its event loop answers, the same that takes keys and the mouse. No key is
  pressed, so this is a stand-in and not the time from a key to the screen.
- Five runs of each number of workers, in turns, so that what changes on the Mac in the meantime touches all alike.
  Numbers are medians. The first run of each part starts the engine; it is not among them.
- A run that found something else than it should is told of, and not timed.

Apple M4 Pro with 8 fast and 4 slow cores, 24 GB of memory, macOS 26.6.2, WebKit 21624.5.1, Chrome
156.0.8078.159, December 2026, on mains power. The Mac was in normal use: another NyX, a Chrome with pages open
and two security programs that look at each process that starts. Others used 1.1 to 3.4 cores meanwhile, WindowServer among them.

## The browser alone

**WebKit, each answer after 300 ms**

| Workers | Median elapsed (range) | Speedup | Peak memory | CPU | Answers p95 | Passed / failed / incomplete |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 41.6 s (40.7–41.6) | 1.00× | 482 MB | 0.17 cores | 0.6 ms | 15 / 1 / 0 |
| 2 | 20.7 s (20.4–20.7) | 2.01× | 535 MB | 0.26 cores | 0.6 ms | 15 / 1 / 0 |
| 4 | 11.3 s (11.3–11.6) | 3.67× | 633 MB | 0.40 cores | 0.8 ms | 15 / 1 / 0 |
| 8 | 7.7 s (7.6–7.8) | 5.40× | 819 MB | 0.54 cores | 2.5 ms | 15 / 1 / 0 |

**Chrome, each answer after 300 ms**

| Workers | Median elapsed (range) | Speedup | Peak memory | CPU | Answers p95 | Passed / failed / incomplete |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 41.3 s (41.2–41.9) | 1.00× | 1313 MB | 0.72 cores | 0.2 ms | 15 / 1 / 0 |
| 2 | 21.1 s (21.0–21.5) | 1.96× | 1477 MB | 1.14 cores | 0.2 ms | 15 / 1 / 0 |
| 4 | 12.3 s (11.9–12.4) | 3.37× | 1812 MB | 1.63 cores | 0.2 ms | 15 / 1 / 0 |
| 8 | 8.9 s (8.9–9.1) | 4.65× | 2405 MB | 2.02 cores | 0.3 ms | 15 / 1 / 0 |

**The shop answers at once**

| Engine, workers | Median elapsed (range) | Speedup | Peak memory | CPU | Answers p95 | Passed / failed / incomplete |
| --- | --- | --- | --- | --- | --- | --- |
| WebKit, 1 | 14.8 s (14.7–14.8) | 1.00× | 493 MB | 0.29 cores | 0.7 ms | 15 / 1 / 0 |
| WebKit, 2 | 7.4 s (7.4–7.5) | 2.00× | 556 MB | 0.50 cores | 2.5 ms | 15 / 1 / 0 |
| WebKit, 4 | 4.3 s (4.2–4.3) | 3.45× | 662 MB | 0.82 cores | 16.1 ms | 15 / 1 / 0 |
| WebKit, 8 | 3.1 s (3.0–3.1) | 4.84× | 822 MB | 1.19 cores | 30.3 ms | 15 / 1 / 0 |
| Chrome, 1 | 16.3 s (16.3–16.4) | 1.00× | 1353 MB | 1.20 cores | 0.2 ms | 15 / 1 / 0 |
| Chrome, 2 | 8.8 s (8.8–8.9) | 1.85× | 1500 MB | 1.89 cores | 0.2 ms | 15 / 1 / 0 |
| Chrome, 4 | 5.9 s (5.9–6.0) | 2.75× | 1809 MB | 2.56 cores | 0.3 ms | 15 / 1 / 0 |
| Chrome, 8 | 4.9 s (4.8–5.1) | 3.32× | 2375 MB | 2.98 cores | 0.4 ms | 15 / 1 / 0 |

**All came out the same.** 90 runs are in these tables or warmed up for them, with 1440 tests. Each run had
the outcomes and the assertions named [above](#the-suite), and found the same text, word for word,
however many went on at once. In each there were as many at once as `--jobs` allows, and
they had their turns in the order they asked.

**The waiting line costs nothing that shows.** The same suite with each script started only
when the one before had ended took 41.2 s in WebKit. With sixteen that wait for their turn and one worker it
took 41.6 s. Making the run and its sessions, writing the results and closing take about 0.15 s together.

## What limits it

"Tests' own time" is what the sixteen tests took from their turn to their end, added
up. "Best to be had" is what a run would take if none got slower beside others: the last ones
do not end together, so eight at once cannot be eight times as fast.

| 300 ms | Tests' own time, 1 → 8 workers | Best to be had with 8 | Measured |
| --- | --- | --- | --- |
| WebKit | 41.4 s → 40.4 s | 7.6 s | 7.7 s |
| Chrome | 41.2 s → 49.8 s | 7.5 s | 8.9 s |
| **No delay** | | | |
| WebKit | 14.6 s → 15.6 s | 2.7 s | 3.1 s |
| Chrome | 16.1 s → 30.3 s | 2.9 s | 4.9 s |

- **WebKit is limited by the suite.** No test gets slower beside others, and with eight at once less
  than 1.2 cores are busy even without a delay. The longest test takes 4.5 s of the 7.7 s.
- **Chrome is limited by itself.** One process has the windows, the keys and the mouse of all pages, and
  its main thread was busy 19 % of the time with one worker and 60 % with eight, without a delay. Clicks
  wait for it: their median goes from 88 to 153 ms. With 300 ms a page waits for the shop
  most of the time, and four at once lose 5 %, eight 21 %.
- NyX is not what limits either. It takes 1.3 s of processor time for a run with eight in WebKit and
  0.6 s in Chrome.

## What a worker costs

| | NyX and the engine, one worker | Each worker more | CPU of a run, 1 → 8 workers |
| --- | --- | --- | --- |
| WebKit | 482 MB | about 50 MB | 7.0 s → 4.2 s |
| Chrome | 1313 MB | about 155 MB | 29.9 s → 18.0 s |

A run needs less processor time in all with more at once, as it is over sooner. All of it is given
back: with WebKit, NyX and its engine were at 85 to 96 MB before each run, from the second to the
last of 21.

## Whether NyX still answers

With 300 ms the event loop answered 95 of 100 times within 2.5 ms, with eight at once, and in
Chrome within 0.3 ms. The slowest answer of all was 95 ms. Without a delay WebKit with eight
at once had 30 ms and at most 69 ms: that is making a page, which WebKit does on the app's main thread, and
sixteen are made in three seconds.

## Four at a time

Without `--jobs` two tasks went on at once before this. Now it is four:

- Four are 1.8 times as fast as two in WebKit and 1.7 times in Chrome, and found the same in all runs.
- They cost 100 MB more in WebKit and 340 MB in Chrome, and NyX answers as soon as with two, or within one
  frame of a screen with 60 a second when the server has no delay.
- Eight are faster by another 1.5 times in WebKit and 1.4 in Chrome, and cost 190 and 590 MB more. A run of eight takes
  all the places there are in [all runs](browser-swarm.md#what-goes-on-when), so another one would wait.
- What several at once do to the server that is tested is not known here. Where it
  is slow, or works on one request at a time, `--jobs 2` or `--jobs 1` is right.

## Agents with subagents

Here a model reads each page and decides each step. An agent was given the [skill](../skills/nyx-web/swarm.md)
and the first eight tests, one of each kind and `double-order-1` among them, in WebKit with 300 ms. It planned, and a
subagent of its own did each test. **Each line is one run.** Compare these times with each other only, and not
with those above.

| Client, models | Workers | Elapsed | Speedup | Peak memory | CPU | Answers p95 | Passed / failed / incomplete |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Claude Code 2.1, Sonnet with Haiku | 1 | 319 s | 1.00× | 438 MB | 0.02 cores | 0.5 ms | 7 / 1 / 0 |
| Claude Code 2.1, Sonnet with Haiku | 4 | 97 s | 3.29× | 547 MB | 0.04 cores | 0.5 ms | 7 / 1 / 0 |
| Codex 0.180, gpt-6.2-sol with gpt-6-luna | 4, of which it used 3 | 217 s | — | 508 MB | 0.04 cores | 0.5 ms | 7 / 1 / 0 |

| Run | Until the first page | The tests | After the last | Tests' own time | `nyx web` calls | Assertions held / not / missing | Cost, as the client tells it |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Claude Code, 1 | 28 s | 281 s | 10 s | 281 s | 155 | 14 / 1 / 0 | $0.39 |
| Claude Code, 4 | 25 s | 61 s | 11 s | 182 s | 147 | 14 / 1 / 0 | $0.37 |
| Codex, 4 | 38 s | 169 s | 10 s | 312 s | 166 | 14 / 1 / 0 | not told |

- **They came to the same results.** The mistake was found in each of the three, by a helper that knew nothing of the others.
- **3.3 times is more than four at once gave.** The helpers were quicker in the second run by
  themselves, 182 s instead of 281 s: `double-order-1` alone took 89 s and then 22 s. Had they
  taken as long in both, it would be about twice as fast. One run each cannot say it more exactly.
- Planning, about half a minute, and the last answer are not done at once. The fewer or shorter the tests, the more
  they count.
- NyX has little to do: a page waits for the model nearly all the time.
- Memory and CPU are those of NyX and its engine. What the client itself takes is not in them.
- **Codex lets an agent have three subagents at a time** unless `agents.max_concurrent_threads_per_session` says otherwise.
  In a run before this one it was refused the fourth, and gave up before any test was done. The skill
  now says to go on when one has ended, and with that it did all eight. There is no run of Codex
  with one worker, so no speedup.

## A failure, afterwards

The pages are closed when a run is over. What it found is not:

```sh
scripts/swarm-bench.sh DIR failures             # what failed in the results in DIR, and how to try it again
scripts/swarm-bench.sh DIR only double-order-1  # that test alone, with the same seed, and then `swarm retry`
```

```
double-order-1 failed in webkit, 50 times: single-order: expected order_count = 1, found order_count = 2
```

The second one takes a picture of the page where something is not as it should be, for each attempt, and leaves it in
`DIR/pictures`. It is the only one that does. No result has a handle or an access code in it: the
runner looks for them in each file, and none of the 90 had one.

## What measuring found

Five things in NyX that were in the way, and are changed:

| What | Before | After |
| --- | --- | --- |
| A field that got the focus in a page of a session behind another tab took the keys from the window, and NyX took them back. macOS changes the input method each time, which held up the app for 3 s now and then with the Vietnamese one. Commands then failed with `NyX is busy` | 8 times in 5 runs with eight workers | not once in the runs above. The page [leaves the keys alone](browser-swarm.md#the-page-of-a-session) |
| macOS does not always wake NyX up for the end of a request. Nobody got an answer for 3 s then | in 4 of 92 runs with eight workers, one of them not looked into | not once in the runs above. NyX looks again after 20 ms |
| Each page of WebKit left half a megabyte behind when it closed | NyX at 252 MB after 20 runs | 92 MB |
| A page of a session behind another tab drew 120 times a second on a fast screen | four pages with something that moves: 76–80 % of a core | 60 times a second, 49–56 % |
| Chrome gave each key of an agent that the page did not use to its own menu, and all pages waited for that | eight workers: 10.0 s, without a delay 6.1 s | 8.9 s and 4.9 s |

## What this does not say

- It is one Mac and five runs for each number. A difference of a few percent is none.
- The pages are small, plain and on this machine. Pages that are heavy to draw need more memory and
  processor time each, and there eight at once can be too many sooner.
- The Mac was in use. The ranges in the tables show how little that changed the times. It may have changed CPU by more.
- The parts for WebKit were measured before the last of the five changes, which is only about Chrome, and
  all of them before four became the default. Each run names its number of workers.
- Answers p95 is not the time from a key to the screen.

---

[Back to Browser Swarm](browser-swarm.md)
