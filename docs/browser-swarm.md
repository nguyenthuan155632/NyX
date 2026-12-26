# Browser Swarm

[`nyx web`](command-line.md#web-pages) drives one page for each terminal. With a
swarm, one terminal drives several at once: an agent plans what is to be tested,
makes a session for each part, and gives each of its subagents one session. Every
session has a page of its own, so no helper clicks in another's. NyX holds back what is
too much at once, and keeps what the helpers report.

The agent plans and its own client starts the subagents; NyX starts none. How Claude
Code and Codex do it is in [the skill](../skills/nyx-web/swarm.md).

- A **run** belongs to the terminal that started it. It has a name, a tab
  (`Swarm · checkout`) and [so many tasks at once](#what-goes-on-when). A terminal has
  up to 8 open runs.
- A **session** is one task of a run, with one page. The page opens with the
  first `open`, once it is the task's turn, in the tab of the run, behind the tab you
  are in. Your tab and
  your keys stay where they are. It is signed in nowhere, and what it signs in to
  no other page sees: [cookies and logins](#cookies-and-logins).

## An example

```sh
nyx web swarm start --name shop --jobs 2 --suite orders-v1        # prints RUN
nyx web session create --swarm RUN --name login --goal "Sign in" \
    --data url=localhost:3000/login --data user=ada --assert "account=It says who is signed in"
nyx web session create --swarm RUN --name checkout --after login --assert "single-order=Two clicks make one order"
```

Each `session create` prints a handle for one helper, which does this with it:

```sh
nyx web --session HANDLE brief                   # what am I to do?
nyx web --session HANDLE open localhost:3000/login
nyx web --session HANDLE click e4 --until-text "Account of"
nyx web --session HANDLE report step "Signed in as ada"
nyx web --session HANDLE report assert account --expected "Account of ada" --actual "Account of ada" --pass
nyx web --session HANDLE report finish
```

And who planned it looks at what came of all:

```
$ nyx web swarm status RUN
ok  run_1 “shop” is open: 1 passed, 1 running, 2 at a time
s_login  passed  WebKit  4.1 s  “Signed in as ada”
s_checkout  running  WebKit  1.3 s  http://localhost:3000/checkout
$ nyx web swarm results RUN --out results.json
$ nyx web swarm close RUN
```

## Commands

| Command | What it does |
| --- | --- |
| `nyx web swarm start --name NAME [--jobs N] [--queue N] [--deadline SECONDS] [--suite NAME] [--seed N] [--build TEXT]` | Starts a run and prints its handle. Suite, seed and build are for its [results](#results) |
| `nyx web swarm engines` | Which [engines](#engines-and-blocked-sessions) sessions can use now, or why not |
| `nyx web session create --swarm RUN --name NAME` | Adds a task and prints the handle of its session. Its options are [below](#a-task) |
| `nyx web --session HANDLE brief` | What the task is to do |
| `nyx web --session HANDLE report step \| assert \| evidence \| finish` | What its helper [found](#reports) |
| `nyx web --session HANDLE COMMAND...` | Any command for a page, `batch` and `flow` too, for the page of that session |
| `nyx web --session HANDLE cancel` | Stops what the session waits for |
| `nyx web session close HANDLE` | Closes the session and its page. A task that had not finished is `incomplete` |
| `nyx web swarm status RUN` | How many tasks are at what, and a line for each |
| `nyx web swarm results RUN [--out FILE]` | What [came of](#results) each attempt |
| `nyx web swarm retry RUN --task NAME` | [Tries](#trying-again) a task again and prints a new handle |
| `nyx web swarm cancel RUN --task NAME` | Cancels the task of that name and closes its page |
| `nyx web swarm close RUN` | Cancels what still goes on, closes all pages of the run, and the run |

A name is up to 32 of `a-z`, `0-9`, `_` and `-`, and starts with a letter or a
number. These commands, `brief` and `report` too, take `--json` and then print one JSON
object, with `"ok": false` and `"error"` when it did not work, or for `results` the
[array](#results).

`--session` comes before the command: `nyx web --session HANDLE click e1`. Without
it `nyx web` takes the handle in `NYX_WEB_SESSION`, if that is set. Set to nothing it
is an error, so a script whose handle got lost does not click in another page.

**Cancelling.** Each command that waits is answered once, with
`cancelled  before it was sent to the page…`, `cancelled  after it was sent…` or
`cancelled  while it was sent…`. What reached the page is not taken back. The
session goes on and takes the next command. A page that was loading goes on
loading.

**The end.** A task is cancelled when you close its page, its pane or its tab by hand.
When the program in the terminal ends, or its pane closes, all its runs close with
their pages.

## A task

| Option of `session create` | What it says |
| --- | --- |
| `--goal TEXT` | What is to be done |
| `--data KEY=VALUE` | What the helper needs for it: an address, a user. Up to 32 |
| `--assert ID=TEXT` | What is to be so in the end. Up to 32, and without one no task passes |
| `--after NAME` | That task has to pass first. Up to 16 |
| `--deadline SECONDS` | How long it may take, from its turn on. Without it 600, or what the run has if that is less |
| `--viewport WxH` | The [size of its page](#the-size-of-the-page) in CSS pixels, 200 to 4000 each way |
| `--engine webkit \| chrome` | Its [engine](#engines-and-blocked-sessions). Without it the one agents have by the [configuration](configuration.md) |
| `--isolated`, `--shared-auth` | Whose [logins](#cookies-and-logins) it has |

The reply to `session create`, and `brief` later, have all of this for that task and
nothing about the others. So the helper needs the handle, and no more.

## What goes on when

At most `--jobs` tasks of a run have a page at once: 2 without it, and 8 at most. A
task waits for its turn with its first `open`:

- It gets one as soon as there is room and all it comes `--after` have passed. Of
  several that wait, the first that asked goes first.
- A task whose helper has not asked for a page yet holds no place.
- The command is held meanwhile and carried out once it is the task's turn, so the helper
  sees only that `open` took longer. When that would be longer than `--timeout`, the
  answer is `queued  2 of 2 at a time are running: nothing was done, …`: the same command
  again goes on waiting, at the same place.
- Any end of a task makes room at once: finished, failed, cancelled, out of time, or its
  page closed by hand.
- When a task ends as anything but `passed`, those after it are `blocked` and say why. A
  circle of `--after` is refused, and a task that never came blocks those after it when
  the run closes.

| Limit | How many |
| --- | --- |
| Tasks at once | `--jobs`, up to 8 |
| Tasks that wait besides | `--queue`, 32 without it and up to 128 |
| Time of a task | `--deadline` of `session create`. Then it is `timed-out` |
| Time of a run | `--deadline` of `swarm start`, 3600 seconds without it. Then what still goes on is `timed-out`, and what waits is `blocked` |
| Reports of an attempt | 100 steps, 64 assertions, 20 pieces of evidence, 20 MB of pictures; all texts of a run together 600 KB. One more is an error, and what is there stays |

## Reports

```
report step TEXT
report assert ID --expected TEXT --actual TEXT [--pass | --fail]
report evidence --text TEXT | --shot
report finish [--blocked WHY]
```

`--pass` and `--fail` say whether the assertion holds. They can be left out only when both
texts are the same: NyX does not guess whether two wordings mean the same, and asks. A
second report of the same assertion does not take back the first: what failed once has
failed. `--shot` keeps a picture of the page beside the [results](#results).

`report finish` ends the task, and NyX says as what:

| State | When |
| --- | --- |
| `waiting` | It has no page yet. The line in `swarm status` says for what it waits |
| `running` | It has its turn |
| `paused` | You took its page over |
| `awaiting-input` | It asks you something |
| `passed` | Each assertion of the task was reported, there is at least one, and all that were reported hold |
| `failed` | One does not hold |
| `blocked` | Its helper could not go on, a task before it did not pass, or its engine cannot be used |
| `timed-out`, `cancelled` | It was stopped |
| `incomplete` | It ended with something not reported. Never a pass |

After that the page takes no command, and a report is answered with `unchanged  …` and
changes nothing.

The page of a task that passed closes at once. That of one that `failed` or `timed-out`
stays for you to look at, the last 4 of a run, until the run closes or you close it. It
is yours then, and takes no place of the others.

## Results

`nyx web swarm results RUN --json`, or `--out FILE`, gives an array with an object for
each attempt, those before a retry too. It is there also once the run is closed, from the
same terminal, for the last 32 closed runs and until NyX quits. `null` is what was not
said, and times are in milliseconds since the run started.

| Key | What it is |
| --- | --- |
| `version` | 1 |
| `run`, `task`, `attempt`, `worker` | `run_1`, the name, from 1 on, and `w3` for the third session of the run |
| `mode` | What drove the page: `direct` for commands, `flow` for [saved flows](command-line.md#workflows), `mixed` for both. NyX does not know whether it was a subagent or a script |
| `engine`, `storage`, `viewport` | `webkit` or `chrome`, `isolated` or `shared-auth`, and `[width, height]` of the page at the last report |
| `outcome`, `why` | As above |
| `suite`, `seed`, `build` | As given to `swarm start` |
| `assertion_id`, `expected`, `actual` | Of the first that failed, else of the last |
| `assertions`, `missing` | All that were reported, with `says`, `passed`, `declared` and their `viewport`, and the names of those that were not |
| `steps`, `evidence` | As reported. A picture is `{"kind": "picture", "file": …}` |
| `interrupted` | The command the attempt was cut off in, see [below](#trying-again) |
| `after`, `data` | As given to `session create` |
| `commands`, `asked_ms`, `started_ms`, `ended_ms`, `elapsed_ms` | How many commands went to the page, when its helper first wanted it, when it had its turn and when it ended, and how long that took |

No handle is in it, nor the number of a pane. The value of `--data` whose key looks like a
secret, such as `password`, `access-code` or `token`, is `•••`, also where a report has it. A
picture shows what the page showed. The pictures are in NyX's folder for its state, in
`swarm/`, which only you can read, and are removed after a week.

## Trying again

`nyx web swarm retry RUN --task NAME` makes a new attempt of a task that has ended: a new
handle, a new page and new storage. What came of the attempt before stays in the results
as it is. The old handle is refused as a stale attempt. Tasks that were blocked by
this one are named in the reply, and can be tried again too.

An attempt that was stopped in the middle of a command has `interrupted` in its result:

```json
{ "command": "click e16 --until-text \"Order placed\"", "sent": "yes", "what": "…" }
```

`sent` is `yes`, `no` or `unsure`. With anything but `no` the order may be placed: look
before you try again. NyX never sends a command a second time by itself.

## Cookies and logins

**Each session has its own.** Cookies, local storage, session storage, IndexedDB,
caches, service workers and passwords a server asks for are kept for that session
alone. No other session sees them, nor does the page of the terminal, nor your pages. It
starts with none of your logins either, whatever `agent_profile` says. So two
sessions can be signed in to one site as two users at the same time. All of it is in
memory, none of it is written to disk, and it is gone once the session closes. A session
that is made again starts empty. This is what `--isolated` says too, and it is the
default.

**`--shared-auth` shares a login within a run.** The sessions of one run that were
made with it, in the same engine, have one place for all of these:

| Shared among them | Not shared |
| --- | --- |
| Cookies, and so most logins | Session storage: as with two tabs of a browser |
| Local storage, IndexedDB, caches, service workers | What is on the page, and its history of back and forward |

So one session signs in, and the others are signed in with it. A cart that a site
keeps in local storage is shared as well: sessions that change it get in
each other's way. Do not count on a password that a server itself asks for (HTTP
authentication) being shared: that is up to the engine. The login stays until the
run closes, also when the session that signed in has closed. Never shared are:

- sessions of another run, and those that did not ask for it
- a session in WebKit and one in Chrome: sign in once in each
- your own logins, and those agents have elsewhere

```sh
first=$(nyx web session create --swarm "$run" --name sign-in --shared-auth | sed -n '1s/^ok  //p')
# sign in there, wait until that is done, and only then:
orders=$(nyx web session create --swarm "$run" --name orders --shared-auth | sed -n '1s/^ok  //p')
```

`--isolated` and `--shared-auth` together are an error.

## Engines and blocked sessions

```
$ nyx web swarm engines
ok  1 of 2 engines can be used for sessions
WebKit  available, with isolated sessions and shared auth  used without --engine
Chrome  not available: another NyX uses the Chrome profile: close its Chrome pages
```

With `--json` each engine has `available`, `isolated`, `shared_auth` and `why`.

A session for an engine that cannot be used is made, but it is **blocked**, and the first
word of the reply is not `ok`:

```
blocked  s_pay-5f0c…
note  another NyX uses the Chrome profile: close its Chrome pages
note  it gets no page and none in its place: make it again with another --engine, or once that is put right
```

It never gets a page in the other engine or with shared logins instead. Its
commands are answered with `error  session blocked: …` and the reason, and
`swarm status` shows it. `session create` with the same name makes a new attempt, also in
another engine, and so does `swarm retry` once the engine can be used. It takes no place of
the others.

An engine that fails later, when the page opens, answers that `open` with an error.
The session stays open and can try again.

In Chrome, the [rules for agents](browser.md#agents-are-not-asked-about-there) are other
ones than in WebKit: there nothing is asked. In WebKit each form an agent submits, and each password
it types, waits for your yes, in each session. Those questions have no "Always" anywhere
in NyX. "Always" for a site to go on to, or for what a site may use of your Mac, counts for
[all sessions of the run](#the-page-of-a-session).

## Data on the server

A session keeps apart what is in the browser. What a site has on its server is the
same for all: two sessions signed in as the same user have one cart there, and one
that deletes an order deletes it for both. So plan the tests for that:

- **An account for each session**, `tester1` and `tester2`, where a test changes what
  belongs to the user.
- **Names of its own** where an account is shared: records that start with the name of
  the task, such as `search-order-1`, and a test that looks only at those.
- **One after the other** what changes the same thing, such as the settings of the shop.
  Give both to one session, or start the second when the first is done.
- **What all need comes first**: fill the database before the first session is made, not
  in one of them.

## When something goes wrong in one

Each of these is of one session. The others, and the page of the terminal, go on.

| What happens | That session | The others |
| --- | --- | --- |
| You are asked about something | Waits for your answer | Go on. An answer counts for the session whose page asked |
| You choose Don’t allow | Its command is answered with `denied` | Hear nothing of it |
| You take over its page | Its commands are answered with `paused`, until you hand it back | Go on, driven by their agents |
| Its page shows a message, such as `confirm()` | In WebKit it stands still until you answer. In Chrome the message is dismissed while an agent drives | Go on |
| Its page crashes | In WebKit the page loads again. In Chrome the reply is `error  The page crashed; it can be loaded again`. It is still signed in | Go on, also with a login in common |
| It is closed | Its logins are gone | Keep theirs. Shared logins stay until the run closes |

⌘. and ⇧⌘. take over and hand back a page in the tab you see. A session behind it is not
meant by them, as nothing would show which one it is: go to its page first.

These are of all sessions in one engine:

- **Chrome itself ends**, or you clear the [Chrome profile](browser.md#the-chrome-profile). All sessions
  in Chrome lose their logins, and each is told so. Their next `open` works, in
  a new Chrome, and they are as far apart there.
- **WebKit's network process ends.** WebKit has one for all its pages, and starts it
  again by itself, but the cookies of all sessions in WebKit were in it: they are
  signed out, and nothing says so. The pages stay as they are until they load again.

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
  are asked about the same things, see what it does and can take over. "Always" counts for
  the sessions of that run, for the same site and the same question. It is not
  stored, and no other run and no other page has it.
- Nothing of it is kept: it is not in the history, the saved session or the list
  of downloads, and what you set for a site is not changed by it.
- It has one page. A link that asks for a new window opens in place of the page.
  "Open Link in New Tab" does not open there.
- Behind another tab it works as if you saw it: timers and frames run at full speed,
  also while another window covers NyX. It is as large as the whole tab then. In
  front, the sessions of the run share the tab.

### The size of the page

A page without `--viewport` is as large as the tab, also behind another one. With it,
WebKit and Chrome lay the page out at exactly that size while it is out of sight, so a narrow
page is really tested as one. It is only the size: the page is told of no
other device. When you go to the tab, you see it at that size, or cut to what its pane has room
for, and it goes back to its size once the tab is behind again. Each
assertion has the size the page had then.

## Saved flows in several sessions

A [saved flow](command-line.md#workflows) runs in a session as elsewhere, so
several can play at once without a subagent. A few lines of shell that also report
what came of each are in [the skill](../skills/nyx-web/swarm.md#without-helpers-saved-flows).
The results call them `"mode": "flow"`.

## Not yet

- **An overview.** The tab of the run shows its pages side by side, and no more.
- **A limit for all runs together.** `--jobs` counts for one run.
- A window that is minimised, or NyX when it is hidden with ⌘H, rests its WebKit
  pages, those of sessions too.
- The page of a failed task that stays goes on working in Chrome while it is out of
  sight. In WebKit it rests.

## How logins are kept apart

`webview::Apart` in [`src/webview/apart.rs`](../src/webview/apart.rs) is a place for
what sites keep, which only the pages have that are given it. A page has either that or
a profile (`webview::Store`), and is told so when it is made. An isolated session
gets one of its own. Those with `--shared-auth` get the one that `RunShares` in
[`src/app/swarm/shares.rs`](../src/app/swarm/shares.rs) has for the run. It is let go with the last
page that has it, or with the run.

| | WebKit | Chrome |
| --- | --- | --- |
| What it is | A `WKWebsiteDataStore` that is not persistent | A browser context in the one Chrome of NyX |
| Made | With the first page | With the first page, and again in a Chrome that was started again |
| Costs | A process to draw each page, and none more for the network. It has no cache on disk, so each session loads a site anew | No other Chrome. Quitting NyX with one open takes about 2 seconds, as Chrome takes its time |
| Set for each | Its delegate, which answers what WebKit asks of a store | The 17 refused permissions and where downloads go: in a context that is not told, Chrome grants some and asks for the rest |
| Set once for all | | The flags it starts with, and how NyX hears of windows and frames |

## How a request is routed

`App::web_request` in [`src/app/webevents.rs`](../src/app/webevents.rs) first asks
`App::swarm_request` in [`src/app/swarm.rs`](../src/app/swarm.rs). That answers every
request that has a session, or is about runs and sessions. Only what has neither
goes on to the page of the terminal. What a run and a session are, and which
handle is good, is in [`src/swarm.rs`](../src/swarm.rs), which knows no window.

The first `open` of a session then asks `Swarm::asks`
([`src/swarm/admission.rs`](../src/swarm/admission.rs)) for its turn. If it is not, the
command waits in `Line` ([`src/app/swarm/line.rs`](../src/app/swarm/line.rs)) with its
ticket, and the client is told `queued <ticket>` in place of `pending <ticket>`. After every
event `App::swarm_time` stops what is out of time and lets the next ones go, with
that ticket. Nothing counts places: a task has one as long as its state is
`Running`, so whatever ends it makes room.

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
home of its own, with [a shop](../tools/swarmshop/README.md) made for it. Its helpers are shells
and saved flows. `scripts/swarm-agents.sh DIR claude` or `codex` has an agent do it with
subagents of its own, by the skill. That one is paid for.

---

[Back to the README](../README.md)
