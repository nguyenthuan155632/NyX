# Browser Swarm

[`nyx web`](command-line.md#web-pages) drives one page for each terminal. With a
swarm, one terminal drives several at once: an agent starts a run, makes a
session in it for each thing to test, and gives each of its helpers one session.
Every session has a page of its own, so no helper clicks in another's.

- A **run** belongs to the terminal that started it. It has a name, a tab
  (`Swarm · checkout`) and up to 16 open sessions. A terminal has up to 8 open
  runs.
- A **session** is one task of a run, with one page. The page opens with the
  first `open`, in the tab of the run, behind the tab you are in. Your tab and
  your keys stay where they are.

## An example

```sh
run=$(nyx web swarm start --name checkout | sed -n '1s/^ok  //p')
login=$(nyx web session create --swarm "$run" --name login | sed -n '1s/^ok  //p')
search=$(nyx web session create --swarm "$run" --name search | sed -n '1s/^ok  //p')

nyx web --session "$login" open localhost:3000/login &
nyx web --session "$search" open localhost:3000/search &
wait
nyx web --session "$login" batch 'click e1' 'read'

nyx web swarm status "$run"
nyx web swarm close "$run"
```

```
ok  run_1 “checkout” is open, 2 of 2 sessions open, 2 at a time
s_login  open  WebKit  http://localhost:3000/login
s_search  open  WebKit  http://localhost:3000/search
```

## Commands

| Command | What it does |
| --- | --- |
| `nyx web swarm start --name NAME [--jobs N]` | Starts a run and prints its handle |
| `nyx web session create --swarm RUN --name NAME [--engine webkit\|chrome] [--isolated]` | Adds a session and prints its handle. Without `--engine` it is in the engine agents have by the [configuration](configuration.md), and it stays in its engine |
| `nyx web --session HANDLE COMMAND...` | Any command for a page, `batch` and `flow` too, for the page of that session |
| `nyx web --session HANDLE cancel` | Stops what the session waits for |
| `nyx web session close HANDLE` | Closes the session and its page |
| `nyx web swarm status RUN` | A line for each session |
| `nyx web swarm cancel RUN --task NAME` | Cancels and closes the session of that name |
| `nyx web swarm close RUN` | Closes all sessions of the run, and the run |

A name is up to 32 of `a-z`, `0-9`, `_` and `-`, and starts with a letter or a
number. The `swarm` and `session` commands take `--json` and then print one JSON
object, with `"ok": false` and `"error"` when it did not work.

`--session` comes before the command: `nyx web --session HANDLE click e1`. Without
it `nyx web` takes the handle in `NYX_WEB_SESSION`, if that is set. Set to nothing it
is an error, so a script whose handle got lost does not click in another page.

**Cancelling.** Each command that waits is answered once, with
`cancelled  before it was sent to the page…`, `cancelled  after it was sent…` or
`cancelled  while it was sent…`. What reached the page is not taken back. The
session goes on and takes the next command. A page that was loading goes on
loading.

**Trying again.** Once a session is closed, `session create` with the same name
makes a new attempt, with a new page and a new handle. The old handle is then
refused as a stale attempt.

**The end.** A session is closed when its page is, also when you close the pane or
the tab by hand. When the program in the terminal ends, or its pane closes, all
its runs close with their pages.

## Who may use a session

`swarm start` and `session create` print a handle, such as
`s_login-5f0c…`: the name and a secret of 96 random bits. No other reply has it;
they say `s_login` and `run_1`. NyX looks at each request itself:

| What is wrong | Reply |
| --- | --- |
| It is no handle, only a name for example | `error  not a handle of a session: …` |
| The secret is wrong | `error  unknown session: …` |
| It comes from another terminal than the one that started the run | `error  wrong terminal: …` |
| The task was made again since | `error  stale attempt: …` |
| The session or its run is closed | `error  session closed: …`, `error  run closed: …` |

None of these ever goes to the page of the terminal instead. The reply to a command
is given only to who sends the same handle from the same terminal.

This keeps helpers that work side by side from taking each other's pages by
mistake. It is no wall against a program of yours that means harm: one that
can read the memory or the environment of the others can read their handles.

## The page of a session

- An agent drives it by the [same rules](browser.md) as the page beside a terminal: you
  are asked about the same things, see what it does and can take over. "Always"
  counts for that session only.
- Nothing of it is kept: it is not in the history, the saved session or the list
  of downloads, and what you set for a site is not changed by it.
- It has one page. A link that asks for a new window opens in place of the page.
  "Open Link in New Tab" does not open there.
- Behind another tab it works as if you saw it: timers and frames run at full speed,
  also while another window covers NyX. It is as large as the whole tab then. In
  front, the sessions of the run share the tab.

## Not yet

- **Storage of its own.** All sessions in WebKit share the cookies and logins that
  the pages of agents have, and those in Chrome share its profile. `--isolated` is
  noted and does nothing.
- **Scheduling.** `--jobs` is noted and holds nobody back.
- **Results.** A run does not collect what its sessions found.
- **An overview.** The tab of the run shows its pages side by side, and no more.
- A window that is minimised, or NyX when it is hidden with ⌘H, rests its WebKit
  pages, those of sessions too.

## How a request is routed

`App::web_request` in [`src/app/webevents.rs`](../src/app/webevents.rs) first asks
`App::swarm_request` in [`src/app/swarm.rs`](../src/app/swarm.rs). That answers every
request that has a session, or is about runs and sessions. Only what has neither
goes on to the page of the terminal. What a run and a session are, and which
handle is good, is in [`src/swarm.rs`](../src/swarm.rs), which knows no window.

These places took it that a terminal has one page:

| Place | Now |
| --- | --- |
| The request had only the number of the pane ([`src/instance.rs`](../src/instance.rs)) | It can have ` session=<handle>` |
| `App::web_request` looked for the page whose `owner` is the terminal | `own_page` does so for requests without a session. A session's page has no `owner` and is found through its session |
| A terminal without a page takes on one that is free in its tab (`App::adopt_page`) | `page_to_adopt` leaves out the pages of sessions |
| `result <ticket>` was answered to anyone ([`src/webpanes.rs`](../src/webpanes.rs)) | A ticket knows its `Asker`, the terminal and the session. To others it does not exist |
| A page whose terminal ended is left to the person (`Teardown`) | So is the terminal's own. Those of its runs close first (`App::close_runs_of`) |
| `batch` and `flow` sent each step for the pane only ([`src/cli.rs`](../src/cli.rs)) | Every step has the session, and so has each `result` |
| A page that asks for a new tab got one, which no session had | The address opens in the page of the session |
| Only a private page kept nothing (`Web::private`) | `Web::kept` is asked where something is written |

`scripts/swarm-check.sh DIR` checks all of this in the real app, in a second NyX with a
home of its own.

---

[Back to the README](../README.md)
