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
  your keys stay where they are. It is signed in nowhere, and what it signs in to
  no other page sees: [cookies and logins](#cookies-and-logins).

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
| `nyx web swarm engines` | Which [engines](#engines-and-blocked-sessions) sessions can use now, or why not |
| `nyx web session create --swarm RUN --name NAME [--engine webkit\|chrome] [--isolated \| --shared-auth]` | Adds a session and prints its handle. Without `--engine` it is in the engine agents have by the [configuration](configuration.md), and it stays in its engine. Its [logins](#cookies-and-logins) are its own, or with `--shared-auth` those of the run |
| `nyx web --session HANDLE COMMAND...` | Any command for a page, `batch` and `flow` too, for the page of that session |
| `nyx web --session HANDLE cancel` | Stops what the session waits for |
| `nyx web session close HANDLE` | Closes the session and its page |
| `nyx web swarm status RUN` | A line for each session |
| `nyx web swarm cancel RUN --task NAME` | Cancels and closes the session of that name |
| `nyx web swarm close RUN` | Closes all sessions of the run, and the run |

A name is up to 32 of `a-z`, `0-9`, `_` and `-`, and starts with a letter or a
number. The `swarm` and `session` commands take `--json` and then print one JSON
object, with `"ok": false` and `"error"` when it did not work. `storage` in it is
`isolated` or `shared-auth`, and `state` is `open`, `blocked` or `closed`.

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
`swarm status` shows it. `session create` with the same name makes a new attempt; the
blocked one need not be closed first. It does not count towards the 16.

An engine that fails later, when the page opens, answers that `open` with an error.
The session stays open and can try again.

In Chrome, the [rules for agents](browser.md#agents-are-not-asked-about-there) are other
ones than in WebKit: there nothing is asked. In WebKit each form an agent submits, and each password
it types, waits for your yes, once for every session, as an "Always" counts
only for its session.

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

- **Scheduling.** `--jobs` is noted and holds nobody back.
- **Results.** A run does not collect what its sessions found.
- **An overview.** The tab of the run shows its pages side by side, and no more.
- A window that is minimised, or NyX when it is hidden with ⌘H, rests its WebKit
  pages, those of sessions too.

## How logins are kept apart

`webview::Apart` in [`src/webview/apart.rs`](../src/webview/apart.rs) is a place for
what sites keep, which only the pages have that are given it. A page has either that or
a profile (`webview::Store`), and is told so when it is made. An isolated session
gets one of its own. Those with `--shared-auth` get the one that `RunLogins` in
[`src/app/swarm.rs`](../src/app/swarm.rs) has for the run. It is let go with the last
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
