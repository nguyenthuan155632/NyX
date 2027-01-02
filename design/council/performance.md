# Performance

NyX today, by [its own measurements](../../docs/performance.md): a start in 19 ms, no CPU at rest, frames within 8.3 ms. Council must not be seen in any of these.

**All numbers on this page are aims. Nothing was measured, as nothing is built.** The last column says how each is to be measured.

## When Council is not used

| | Aim | How it is measured |
| --- | --- | --- |
| Start of NyX | + 0.1 ms: one look for `index.json`, after the first frame | `NYX_TRACE_STARTUP=1` ([src/startup.rs](../../src/startup.rs)), 50 starts with and without |
| Memory | + 0 for the heap; the code adds to the file | `footprint` |
| A hook | + 1 look in an empty map | A benchmark of `App::agent_request` |
| A frame | One `Option` that is `None` | `frame` benchmark |
| At rest | No timer, no thread | `powermetrics`, and the test that counts wake-ups |

The writer thread and the store are made with the first Council and end with the last.

## When it is used

| | Aim | How |
| --- | --- | --- |
| The seam at rest, in a frame | Under 0.05 ms, under 120 rectangles | Render test with 60 rows |
| The open surface | Under 0.5 ms when nothing changed, under 2 ms for a change | The same, 60 rows, 40 turns |
| Opening | First picture in one frame; both terminals resized once | Count of `TIOCSWINSZ` in a test |
| An event, from the socket to the answer | Under 30 ms, with the sync of the drive; 100 ms on a slow disk | `tests/council_socket.rs` |
| A parked wait: news to answer | Under 20 ms | The same |
| A waiting Council | 0 wake-ups by NyX; one sleeping `nyx` for each Claude Code | As at rest |
| Memory of an open Council | Under 2 MB with 60 decisions and 1,000 turns | Allocation counter |
| Memory of one in the background | Under 100 KB | The same |
| Opening a log of 10,000 events | Under 60 ms from `state.json`, under 300 ms from the start | Benchmark |
| A branch | One event; under 20 KB in memory until it is opened | Allocation counter |
| Any moment in Replay, 10,000 events | 30 ms; 8 MB while it is open | Benchmark |
| Comparing two branches or revisions, 60 rows | Under 1 ms: hashes | Benchmark |
| What is held after a change, 200 decisions and tasks in a chain | Under 1 ms, one walk | Benchmark |
| Searching 1,000 decisions | Under 15 ms, file read included, off the main thread | Benchmark |
| The phone: state | Under 40 KB | Size in a test |

## Who pays when

| When | What it costs |
| --- | --- |
| NyX starts | One look for `index.json`, after the first frame |
| A Council is made | The writer thread, the store, two sessions if they are new, two worktrees |
| They work | A sync for each event; a view for each change; Git once for each end of a turn |
| It rests | Its state in memory until another tab is in view for 10 min, then only the line in the index. No timer. One sleeping process for each Claude Code |
| Looking back | The nearest state from the disk and at most 200 events |
| Coming back after a crash | Reading the log behind the last state, one look at Git for each worktree |
| The phone | The short list, when it changes. The rest only while a screen shows it |
| The memory | Reading one file, when it is asked |
| Tokens | Brief: about 1,500. A bell with its page: 300 to 4,000. A branch with new sessions: two briefs and what they read again. Challenge, witness, sealed question: one turn each. Nothing else is asked of a model |

The expensive thing is never NyX but another session, so each act that starts one says so on its button.

## How

- **Nothing in the path of the terminals.** The seam is in the chrome. Rows of terminals, the parser and the reader threads are not touched. `layout_without` gets one comparison for each split.
- **A view for each change, not for each frame.** `CouncilView` is made when `revision` changed. Laid out text stays in the cache of rows by content, as for the Git panel.
- **Only what is in view.** Rows and turns outside the surface are counted, not laid out. Heights are kept by revision and width.
- **Long things stay on disk.** The state has the first 20 lines and a hash. Pictures are decoded off the main thread, and dropped when they leave the view, as `nyx-images` does.
- **Events come together.** Ten events in one turn of the loop are one redraw.
- **No clock.** Limits of time use the one timer of the event loop that is due next, and only while something is due. Times in the surface ("for 4 min") are to the minute, and are drawn again only while it is open.
- **Git only on an event.** Changed files are read at the end of a turn of an agent, in the Git worker, and never more often than every 2 s.
- **Two agents that build** use more of the Mac than Council ever will. So experiments and checks have a limit of threads, which goes into the brief, and two checks that build do not run at the same time unless the person allows it.

## What would be a reason to change the design

| Seen | Then |
| --- | --- |
| The two resizes at opening flicker visibly in one of the clients | The open form always lies over the panes, and never resizes |
| The sync takes more than 100 ms in every twentieth case | Longer groups, 30 ms in place of 10. The meaning of `ok` stays |
| The figure costs more than 0.2 ms | It is drawn once into a picture |

---

[Back to the Council README](README.md)
