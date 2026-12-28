# Browser Swarm

[`nyx web`](command-line.md#web-pages) drives one page for each terminal. With a
swarm, one terminal drives several at once: an agent plans what is to be tested,
makes a session for each part, and gives each of its subagents one session. Every
session has a page of its own, so no helper clicks in another's. NyX holds back what is
too much at once, keeps what the helpers report, and [lists](#the-list-of-workers) for you
what each is at.

The agent plans and its own client starts the subagents; NyX starts none. How Claude
Code and Codex do it is in [the skill](../skills/nyx-web/swarm.md).

- A **run** belongs to the terminal that started it. It has a name, a tab
  (`Swarm · checkout`) and [so many tasks at once](#what-goes-on-when). A terminal has
  up to 8 open runs.
- A **session** is one task of a run, with one page. The page opens with the
  first `open`, once it is the task's turn, in the tab of the run, behind the tab you
  are in. Your tab and
  your keys stay where they are. It is signed in where you are, unless it asks for
  logins of its own: [cookies and logins](#cookies-and-logins).

## An example

```sh
nyx web swarm start --name shop --suite orders-v1        # prints RUN
nyx web session create --swarm RUN --name login --isolated --goal "Sign in" \
    --data url=localhost:3000/login --data user=ada --assert "account=It says who is signed in"
nyx web session create --swarm RUN --name checkout --isolated --after login --assert "single-order=Two clicks make one order"
```

Both sign in by themselves, so each has [logins of its own](#cookies-and-logins). Each `session create` prints a handle for one helper, which does this with it:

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
s_login  passed  WebKit  isolated  4.1 s  “Signed in as ada”
s_checkout  running  WebKit  isolated  1.3 s  http://localhost:3000/checkout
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
| `nyx web --session HANDLE report step \| assert \| evidence \| build \| finish` | What its helper [found](#reports) |
| `nyx web --session HANDLE COMMAND...` | Any command for a page, `batch` and `flow` too, for the page of that session |
| `nyx web --session HANDLE cancel` | Stops what the session waits for |
| `nyx web session close HANDLE` | Closes the session and its page. A task that had not finished is `incomplete` |
| `nyx web swarm status RUN` | How many tasks are at what, and a line for each |
| `nyx web swarm results RUN [--out FILE]` | What [came of](#results) each attempt |
| `nyx web swarm retry RUN --task NAME [--build TEXT]` | [Tries](#trying-again) a task again, on another build if one is given, and prints a new handle |
| `nyx web swarm pause RUN` | Begins [no more tasks](#a-paused-queue) of the run. Those that have a page go on |
| `nyx web swarm resume RUN` | Begins them again |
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
When the program in the terminal ends, or its pane closes, all its runs
[close](#how-a-run-ends).

## The list of workers

While a terminal of the window has a run open, the title bar has a **Swarm** chip. It
counts at a glance: orange who waits for you, mint who runs, grey who waits for a turn,
red who failed. A click on it, or ⇧⌘S, or **Browser workers** in the menu, opens the list:

```
Swarm  ● 1  ● 1  ● 1  ● 1
checkout-suite                          1 needs you, 2 active, 1 queued, 1 failed
● login     Running       WebKit · claude · w1 · 1/2 checks · 0:12
  Checking account name
● checkout  Failed        Chrome · claude · w2 · 1/1 checks · 0:31
  single-order: expected order_count = 1, found order_count = 2
● search    Needs you     WebKit · claude · w3 · 0:08
  waits for you: Submit this form?
● layout    Queued        Chrome · w4
  2 of 2 at a time are running
```

The second line of a task is what its page asks you, else the step that its helper reported
last, else what the page does. Of a task that waits it is the reason, and of one that ended
what came of it. `1/2 checks` are the assertions reported, of those it was given.

Nothing opens the list but you, and it takes the keys only while it is open. Your tab and
what has the keys stay as they are while the workers go on. The tab of the run has a badge
for what matters most: a worker needs you, else one failed, else who drives.

What you can do with the lit row:

| Button | Key | What it does |
| --- | --- | --- |
| **Inspect** | ↩, or a second click on the row | Shows its page, in the tab of the run. The page is live, and goes on |
| **Back to …** | B | Goes back to the tab you came from. It is in the list when you open it again from there |
| **Take over** | T | You have its page, wherever it is, and only that one. Its helper is told `paused` |
| **Hand back** | T | Its helper goes on, and is told which fields you changed |
| **Keep page** | T | The page of a task that failed becomes yours, and stays when the run closes |
| **Cancel task** | ⌘⌫ | Ends this task |
| **Pause queue**, **Resume queue** | P | See [below](#a-paused-queue). There is nothing to pause once all tasks have ended |
| **Stop run** | ⇧⌘⌫ | Closes the run, and the pages of what failed with it. It asks first while tasks still go on |

↑ ↓ go through the rows and Esc closes the list. Nothing ends by a letter typed by mistake:
that takes ⌘. A draft in [Pilot](pilot.md) stays while the list is over it, and has the keys
again when Esc closes that. So does the Git panel when ⇧⌘S opened the list, with the
[finding](review.md) it was on.

**What was under way.** Neither you nor the program that planned the run can take back a
click or an order that has reached the page. When a task is cancelled in the middle of one, its
row and [`interrupted`](#trying-again) in its result say what it was, and whether it had been
sent.

### A paused queue

While it is paused no task of the run gets a page. Those that have one go on to their end,
and those that wait say `the person paused the queue` or `the queue is paused`. `open` is
answered with `queued  …` as with any other wait. The time of the run goes on.

`nyx web swarm pause` does the same for the program that planned the run. What you paused
only you resume: to `swarm resume` it is an error then. `swarm status` has it in its first
line. It is not the state `paused` of a [task](#reports), whose page you took over.

## How a run ends

By **Stop run**, by `nyx web swarm close`, when the program in its terminal ends or when that
terminal closes. It is the same each time, and at once:

- Tasks that have not ended are `cancelled`, and the result says why.
- Each command that waits, for a page or for its turn, is answered once with `cancelled  …`.
- All pages of the run close, those of failed tasks too, and the processes that drew them.
  The logins of sessions with `--isolated` or `--shared-auth` go with them, in both engines.
  Those of your profile stay, also what a session signed in to there.
- **A page that you have taken over stays**, and so does one you kept. It is yours then, and
  no page of the run: no helper gets it back, it takes no place of others, and its tab
  loses the name of the run. It keeps the logins it had: those of the profile, or its own, which
  are nowhere on disk and go with it when you close it. As a [private](browser.md#private-tabs) page it is not in the history and
  not there again after a restart.
- What came of the tasks can still be read with `swarm results`.

The page of a single task that ends some other way while you have it, as its time is over or it
is cancelled, stays yours in the same way. One you handed back goes with the run.

## A task

| Option of `session create` | What it says |
| --- | --- |
| `--goal TEXT` | What is to be done |
| `--data KEY=VALUE` | What the helper needs for it: an address, a user. Up to 32 |
| `--assert ID=TEXT` | What is to be so in the end. Up to 32, and without one no task passes |
| `--after NAME` | That task has to pass first. Up to 16 |
| `--deadline SECONDS` | How long it may take, from its turn on. Without it 600, or what the run has if that is less |
| `--viewport WxH` | The [size of its page](#the-size-of-the-page) in CSS pixels, 200 to 4000 each way |
| `--engine webkit \| chrome` | Its [engine](#engines-and-blocked-sessions). Without it WebKit |
| `--isolated`, `--shared-auth` | Whose [logins](#cookies-and-logins) it has. Without either those of the profile, as any page of an agent |

The reply to `session create`, and `brief` later, have all of this for that task and
nothing about the others. So the helper needs the handle, and no more.

## What goes on when

At most `--jobs` tasks of a run have a page at once: 4 without it, and 8 at most
([why four](browser-swarm-benchmark.md#four-at-a-time)). A task waits for its turn with its
first `open`:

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
| Tasks at once in a run | `--jobs`, up to 8 |
| Tasks at once in all runs of this NyX | 8, whatever their `--jobs` say. The others wait: `8 of 8 at a time are running in all runs of this NyX`. Of the runs that wait, the one that has the fewest goes first |
| Tasks that wait besides | `--queue`, 32 without it and up to 128 |
| Time of a task | `--deadline` of `session create`. Then it is `timed-out` |
| Time of a run | `--deadline` of `swarm start`, 3600 seconds without it. Then what still goes on is `timed-out`, and what waits is `blocked` |
| Reports of an attempt | 100 steps, 64 assertions, 20 pieces of evidence, 20 MB of pictures. One more is an error, and what is there stays |
| Texts of a run | 600 KB together: what is reported, what each task is given, and why it ended. After that it takes no more reports and no more tasks |

## Reports

```
report step TEXT
report assert ID --expected TEXT --actual TEXT [--pass | --fail]
report evidence --text TEXT | --shot
report build TEXT
report finish [--blocked WHY]
```

`--pass` and `--fail` say whether the assertion holds. They can be left out only when both
texts are the same: NyX does not guess whether two wordings mean the same, and asks. A
second report of the same assertion does not take back the first: what failed once has
failed. `--shot` keeps a picture of the page beside the [results](#results).

Both texts take up to 1000 characters. What is longer, however long, is cut there, and the
end of the text says so. With `--fail` they may be empty: the results then have `(nothing)`.

When NyX cannot take a report of an assertion, because it is wrong or there is no room, the
answer is an error. A script that does not look at it still gets no pass: with `--fail` the
task has `failed`, and `not_taken` in the results says which report it was, and why. When
the report did not say whether the assertion holds, the task is `incomplete` until the same
one is reported again: by its ID, or with the same two texts where the first had no ID that
is one. A report that did not say it and whose ID has a [secret](#results) of the task in it
leaves nothing behind, since none is ever taken by that ID.

`report build` says which build the server says it serves, as a page or an address of it
has it. The `--build` of a run or a retry is only what was meant to be tested; a server that
was not started again still serves the one before. The two are compared, so give the build
the name that the server says.

`report finish` ends the task, and NyX says as what:

| State | When |
| --- | --- |
| `waiting` | It has no page yet. The line in `swarm status` says for what it waits |
| `running` | It has its turn |
| `paused` | You took its page over |
| `awaiting-input` | It asks you something |
| `passed` | Each assertion of the task was reported, there is at least one, and all that were reported hold |
| `failed` | One does not hold, or a report with `--fail` could not be taken |
| `blocked` | Its helper could not go on, a task before it did not pass, its engine cannot be used, or the time of the run ended before its turn |
| `timed-out`, `cancelled` | It was stopped |
| `incomplete` | It ended with something not reported, or not known. Never a pass |

After that the page takes no command, and a report is answered with `unchanged  …` and
changes nothing.

The page of a task that passed closes at once. That of one that `failed` or `timed-out`
stays for you to look at, the last 4 of a run, until the run closes or you close it. It
takes no place of the others. **Keep page** in the [list](#the-list-of-workers) keeps it longer.

## Results

`nyx web swarm results RUN --json`, or `--out FILE`, gives an array with an object for
each attempt, those before a retry too. It is there also once the run is closed, from the
same terminal, for the 32 runs that closed last and until NyX quits. `null` is what was not
said, and times are in milliseconds since the run started, where nothing else is said. The time
that the Mac slept is not in these.

| Key | What it is |
| --- | --- |
| `version` | 1 |
| `run`, `task`, `attempt`, `worker` | `run_1`, the name, from 1 on, and `w3` for the third session of the run |
| `run_id`, `run_began_ms` | `run_1.3f9ab2c4d5e6`, which no other run has, also of another NyX, and when it started, in milliseconds since 1970. Nobody can use a page with it |
| `mode` | What drove the page: `direct` for commands, `flow` for [saved flows](command-line.md#workflows), `mixed` for both. NyX does not know whether it was a subagent or a script |
| `engine`, `storage`, `viewport`, `asked_viewport` | `webkit` or `chrome`, `profile`, `isolated` or `shared-auth`, `[width, height]` of the page at the last report, and what `--viewport` asked for |
| `outcome`, `why` | As above |
| `suite`, `seed`, `build` | As given to `swarm start`, the build as given to `swarm retry` when that had one |
| `served` | What `report build` said. Two builds are `shop-1, then shop-2` |
| `assertion_id`, `expected`, `actual` | Of the first that failed, else of the first. `null` when what failed could not be taken |
| `assertions`, `missing` | All that were reported, with `says`, `passed`, `declared` and their `viewport`, and the names of those that were not |
| `not_taken` | The reports of a failure that could not be taken, a line each with the assertion and the reason: up to 4, then `and more`. `why` is the first of them when nothing else failed |
| `steps`, `evidence` | As reported. A picture is `{"kind": "picture", "file": …}` |
| `interrupted` | The command the attempt was cut off in, see [below](#trying-again) |
| `after`, `data` | As given to `session create` |
| `commands`, `asked_ms`, `started_ms`, `ended_ms`, `elapsed_ms` | How many commands went to the page, when its helper first wanted it, when it had its turn and when it ended, and how long that took |
| `started_at_ms`, `ended_at_ms` | When it had its turn and when it ended by the clock of the day, in milliseconds since 1970, so with the time that the Mac slept. These say which of two attempts came first, also of two runs |

No handle is in it, nor the number of a pane. The value of `--data` whose key looks like a
secret, such as `password`, `pass`, `access-code` or `token`, is `•••`. So it is where a report
of the task, the text of an assertion, another value or the address of the page has it, also in
`swarm status` and in the [list](#the-list-of-workers), whichever of its letters are written as
an address (`%40`, `+` for a space), JSON (`\"`, `\u0040`) or HTML (`&amp;`, `&#64;`) has them.
One of fewer than 4 characters stays there, as it could be a part of any word. Only who made the
task and its helper are told all of it, by `session create`, `swarm retry` and `brief`. Names
are told as they are: a task is not made when its name, one after `--after`, the ID of an
assertion, or the name, suite or build of its run has such a value in it, in small or capital
letters, unless that is letters alone, as in `admin-login`. What `report build` says is a name
too, so with `password=demo` the build `demo-2` is told as it is, both as the one asked for and
as the one served; any other secret in it is `•••`. A name may not have a handle in it either,
but `docs_site-` and a commit is none. A picture shows what the page showed. The pictures are in
NyX's folder for its state, in `swarm/`, which only you can read, and are removed after a week.

## Trying again

`nyx web swarm retry RUN --task NAME` makes a new attempt of a task that has ended: a new
handle and a new page. With `--isolated` its storage is new and empty too; with the profile
or a shared login it finds what the attempt before left there. What came of the attempt before stays in the results
as it is. The old handle is refused as a stale attempt. Tasks that were blocked by
this one are named in the reply, and can be tried again too.

An attempt that was stopped in the middle of a command has `interrupted` in its result:

```json
{ "command": "click e16 --until-text \"Order placed\"", "sent": "yes", "what": "…" }
```

`sent` is `yes`, `no` or `unsure`. With anything but `no` the order may be placed: look
before you try again. NyX never sends a command a second time by itself.

`--build TEXT` says that this attempt is of another build than the run. It is only a name:
start the server with that build first.

## From a failure to a repair

What failed can go to the [Git panel](review.md) as a finding, and stay there until an
attempt shows that it is gone. A swarm runs the tests and a review keeps what they found;
a file is all that is between them, so this works after the run and its pages are gone,
and in another NyX.

**1. Take the results.** In the repository of what was tested:

```sh
nyx web swarm results RUN --json | nyx review import --from swarm -     # prints r_1
```

Each assertion that failed becomes one finding, called `TASK.ASSERTION`, such as
`checkout.single-order`. It has the worker, the engine, the build and the attempt, the
steps, what was expected and found, and the evidence, as they were reported. It names no
place in the code, since a page does not tell that.

What was blocked, stopped, too slow or not finished is no finding: it says nothing about
the product. The report counts it apart, and an assertion that failed before the
time was over is a finding all the same.

The same results again change nothing. After a retry, take them again: only the new
attempts are added, to the finding that is there. Another run of the same suite is added to
it too when the same assertion of the same task fails there. Only names count for
that, never the wording of a message, so keep the names of suite, tasks and assertions the
same from run to run. A run without a suite is only itself.

**2. Say where it may come from**, once somebody has read the code:

```sh
nyx review locate r_1 checkout.single-order src/checkout.ts:41-45 --cause "Nothing stops a second click"
```

NyX takes lines only when they are there and the commit is still the one the review began
at. The cause is shown as a guess: "Suspected cause, which nobody has proved".

**3. Repair it.** `nyx review request r_1` prints what to do, with the steps, the lines and how
it will be checked. `nyx review changes r_1 checkout.single-order` says what was changed since
the review began: in the lines of the finding, elsewhere in their files, and in other files.
What was changed there is not known to be the repair, and when it cannot tell, it says so.

**4. Try the same again**, on a server that runs the new build:

```sh
nyx web swarm retry RUN --task checkout --build shop-2       # prints a handle for the helper
nyx web swarm results RUN --json | nyx review import --from swarm -
nyx review verify r_1 checkout.single-order --build shop-2
```

`verify --build` goes by the attempts alone. The finding is verified when

- the assertion that failed was reported again, with the same words for what has to be so,
  in a later attempt of the same task. Later is by the clock of the day, whichever run began
  first and however long the Mac slept; results that an older NyX wrote do not know of the sleep,
- with the engine, the seed and the `--viewport` it failed with. When it failed with several,
  each has to pass,
- the attempt was for that build, which is not the one it failed on, and the server did not
  say that it serves another,
- it holds, and that attempt ended as `passed`. One that failed in something else, was
  stopped or not finished shows nothing, and
- it never failed on that build, and did not fail again later on another. Give each repair a
  build name of its own.

When it does not hold, the check has failed. Anything else is refused with the reason, and
nothing is changed. An attempt that fails again later, on a build that was not known to fail,
opens a finding that was resolved or verified. What you said yourself stays. The first
failure stays as it was.

A check stands only as long as all the attempts say the same. When the results of
another engine come in later and it had failed there too, the finding is not verified
any more until it holds there on the new build as well. The import says so.

A commit is no proof, and neither is `--build` alone. Have the helper read the build from the
page and say it with `report build`. NyX does not compare the `--data` of two attempts, nor the
size of a page for which none was asked: a retry has the same, a new run has what you give it.

**5. The report**:

```sh
nyx review report r_1
nyx review report r_1 --baseline one-at-a-time.json
```

It counts scenarios and attempts apart. A scenario is a task with its engine, seed and size,
and stands as its last attempt says; one whose server served another build than it was to
test is incomplete. One that failed because NyX did not take the report of a failure makes
no finding. It is counted apart, with the reason. Then come the findings: verified, unproven
(somebody says that it is gone, and no attempt shows it) and unresolved. A speedup is told
only beside the results of a run that did the same scenarios one at a time, with the same
outcome.

Finish the review last: a finished one takes no more attempts. `nyx review export` keeps all
of it in a file. No handle is in the results, the review or that file, and no page can be
driven with them.

## Cookies and logins

**A session has the logins of the profile.** Its page keeps cookies, logins and storage
where any page keeps them that an agent opens with `nyx web open`:

- In WebKit it is what [`agent_profile`](configuration.md) says: your own logins with
  `"shared"`, which is the default, and those of the agents with `"separate"`.
- In Chrome it is NyX's [Chrome profile](browser.md#the-chrome-profile).

So a site you are signed in to works at once. It goes both ways: a session that signs in,
signs out or fills a cart does it for your pages and for the other sessions with the profile
as well, and it stays when the run closes. On such a site the agent is you: see
[Logins](browser.md#logins).

**`--isolated` gives a session its own.** Cookies, local storage, session storage, IndexedDB,
caches, service workers and passwords a server asks for are kept for that session
alone. No other session sees them, nor does the page of the terminal, nor your pages, and it
starts with none of your logins. All of it is in memory, none of it is written to disk, and
it is gone once the session closes. A session that is made again starts empty. Use it
for a test that signs in or out by itself, and where two sessions are to be signed in
to one site as two users at the same time.

**`--shared-auth` shares a login within a run.** It is apart from the profile too. The sessions of one run that were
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
- your own logins, and those agents have elsewhere: it starts with none of them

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
WebKit  available, with the profile, isolated or with shared auth  used without --engine
Chrome  not available: another NyX uses the Chrome profile: close its Chrome pages
```

With `--json` each engine has `available`, `profile`, `isolated`, `shared_auth` and `why`. One
that cannot keep a page apart can still be used with the profile.

A session is in WebKit unless `--engine chrome` was given for it, also when
[`agent_engine`](configuration.md) has Chrome for the single page of an agent: several pages at
once take much more memory in Chrome, and there nobody is asked about anything. It stays in its
engine, and `swarm retry` makes the next attempt in the same one.

A session for an engine that cannot be used is made, but it is **blocked**, and the first
word of the reply is not `ok`:

```
blocked  s_pay-5f0c…
note  another NyX uses the Chrome profile: close its Chrome pages
note  it gets no page and none in its place: make it again once that is put right, or without --engine if that is why
```

It never gets a page in the other engine or with other logins than it asked for. Its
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

`--isolated` keeps apart what is in the browser. What a site has on its server is the
same for all: two sessions signed in as the same user have one cart there, and one
that deletes an order deletes it for both. So plan the tests for that:

- **An account for each session**, `tester1` and `tester2`, where a test changes what
  belongs to the user. Each of these takes `--isolated`.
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
| Its page shows a message, such as `confirm()` | In WebKit it stands still until you answer. In Chrome it is answered with Cancel while an agent drives, or with OK if the step has `--accept-dialog` | Go on |
| Its page crashes | In WebKit the page loads again. In Chrome the reply is `error  The page crashed; it can be loaded again`. It is still signed in | Go on, also with a login in common |
| It signs in or out | With the profile that counts for your pages too | Those with the profile are signed in or out with it. Isolated ones hear nothing of it |
| It is closed | With `--isolated` its logins are gone. Those of the profile stay | Keep theirs. Shared logins stay until the run closes |

⌘. and ⇧⌘. take over and hand back a page in the tab you see. A session behind it is not
meant by them, as nothing would show which one it is. The [list](#the-list-of-workers) has
**Take over** for each.

These are of all sessions in one engine:

- **Chrome itself ends.** Each session in Chrome is told so. Those with `--isolated` or
  `--shared-auth` lose their logins, and hear that too. Those with the profile keep
  theirs, but for a login that a site keeps only "until the browser closes". The next `open` works, in
  a new Chrome, and each has its logins where it had them.
- **You clear the [Chrome profile](browser.md#the-chrome-profile).** Chrome stops for that,
  so it is the same, and those with the profile lose their logins as well.
- **You clear cookies and site data** in the [history](browser.md#history). Sessions in WebKit with your
  logins are signed out, as your pages are.
- **WebKit's network process ends.** WebKit has one for all its pages, and starts it
  again by itself, but the cookies of all isolated sessions in WebKit, and of those with a
  shared login, were in it: they are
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
- NyX keeps nothing of it: it is not in the history, the saved session or the list
  of downloads, and what you set for a site is not changed by it. What the site itself
  stores is where its [logins](#cookies-and-logins) are.
- It has one page. A link that asks for a new window opens in place of the page.
  "Open Link in New Tab" does not open there.
- Behind another tab it works as if you saw it, also while another window covers NyX:
  timers run at full speed, and what moves is drawn some 60 times a second, on a faster
  screen too. It is as large as the whole tab then. In front, the sessions of the run
  share the tab.
- A field that gets the focus there does not take the keys from where you type.

### The size of the page

A page without `--viewport` is as large as the tab, also behind another one. With it,
WebKit and Chrome lay the page out at exactly that size while it is out of sight, so a narrow
page is really tested as one. It is only the size: the page is told of no
other device. When you go to the tab, you see it at that size, or cut to what its pane has room
for, and it goes back to its size once the tab is behind again. Each
assertion has the size the page had then.

### Pointing at the page of a worker

With [Pilot](pilot.md) you can point at an element of a worker's page as at one of
[any other page](browser.md#pointing-at-elements), once the page is in front: **Inspect** in
the list shows it. The worker is told nothing of it, and goes on.

- The draft goes to the agent in the terminal that started the run, unless you choose
  another. A helper has no prompt of its own that it could go to.
- What is shared is the same as of other pages, and you see it before it goes. Pilot writes
  none of it down, so nothing of the page is kept by that either.
- The agent's mark is on that page only, never on the one of another worker, also when both
  are at the same address. It is gone when the page is loaded again or closes: at once when
  the task passes, and with the run at the latest unless the page is yours by then.

## Saved flows in several sessions

A [saved flow](command-line.md#workflows) runs in a session as elsewhere, so
several can play at once without a subagent. A few lines of shell that also report
what came of each are in [the skill](../skills/nyx-web/swarm.md#without-helpers-saved-flows).
The results call them `"mode": "flow"`.

## Not yet

- A window that is minimised, or NyX when it is hidden with ⌘H, rests its WebKit
  pages, those of sessions too.
- The page of a failed task that stays goes on working in Chrome while it is out of
  sight. In WebKit it rests.

## How logins are kept apart

`webview::Apart` in [`src/webview/apart.rs`](../src/webview/apart.rs) is a place for
what sites keep, which only the pages have that are given it. A page has either that or
a profile (`webview::Store`), and is told so when it is made. `RunShares::place` in
[`src/app/swarm/shares.rs`](../src/app/swarm/shares.rs) says which: none for a session with the
profile, whose page then goes the way of any page of an agent (`Web::store`), one of its own
for an isolated session, and the one that the run has for those with `--shared-auth`. It is
let go with the last page that has it, or with the run. That nothing of a session's page is
remembered does not go by this: `Web::of_run` says that it is one.

| A place apart | WebKit | Chrome |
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

## How the list is made

`Swarm::overview` ([`src/swarm/overview.rs`](../src/swarm/overview.rs)) makes one value of
all runs: what the chip counts, what the rows say, and what the badge of the tab goes by. No page
is asked for anything: it is made of what was reported, and of what NyX knows of each page
anyway. `App::show_swarm` ([`src/app/swarm/shown.rs`](../src/app/swarm/shown.rs)) makes it
when something changed, and at most every 100 ms, however much comes in. A window is drawn
again only when what it shows of it is another. A clock runs, once a second, only while a list
is open and a task runs.

What is in the list and which button does what is in
[`src/swarmlist.rs`](../src/swarmlist.rs), how it looks in
[`src/ui/workers.rs`](../src/ui/workers.rs), and what a button does in
[`src/app/swarm/chosen.rs`](../src/app/swarm/chosen.rs). Nothing there is a command of
`nyx web`: a program cannot take a page over in your name.

`swarm status --json` also says what is held, to see that nothing is left:

| Key | What it is |
| --- | --- |
| `held` | Of this run: open `pages`, `commands` that wait for an answer, and whether there are shared `logins` |
| `all_runs.running`, `all_runs.most` | Tasks that have a page now, and how many may |
| `all_runs.stores` | Places for logins apart in this NyX: those of isolated sessions, of runs with a shared login, and of pages you kept of either. A session with the profile adds none |
| `all_runs.due_ms` | When a deadline or a wait of a run is next due, `null` when none is |
| `all_runs.frames`, `all_runs.layouts` | How often the window was drawn, and its bars laid out anew |

These places took it that a terminal has one page:

| Place | Now |
| --- | --- |
| The request had only the number of the pane ([`src/instance.rs`](../src/instance.rs)) | It can have ` session=<handle>` |
| `App::web_request` looked for the page whose `owner` is the terminal | `own_page` does so for requests without a session. A session's page has no `owner` and is found through its session |
| A terminal without a page takes on one that is free in its tab (`App::adopt_page`) | `page_to_adopt` leaves out the pages of sessions |
| `result <ticket>` was answered to anyone ([`src/webpanes.rs`](../src/webpanes.rs)) | A ticket knows its `Asker`, the terminal and the session. To others it does not exist |
| A page whose terminal ended is left to the person (`Teardown`) | So is the terminal's own. Those of its runs close first (`App::close_runs_of`), but for the pages the person took over (`Teardown::gives_page_away`) |
| `batch` and `flow` sent each step for the pane only ([`src/cli.rs`](../src/cli.rs)) | Every step has the session, and so has each `result` |
| A page that asks for a new tab got one, which no session had | The address opens in the page of the session |
| Only a private page kept nothing (`Web::private`) | `Web::kept` is asked where something is written |

`scripts/swarm-check.sh DIR` checks all of this in the real app, in a second NyX with a
home of its own, with [a shop](../tools/swarmshop/README.md) made for it. Its helpers are shells
and saved flows. `scripts/swarm-check.sh DIR hands` presses the buttons of the list, which takes a
debug build. `scripts/swarm-agents.sh DIR claude` or `codex` has an agent do it with
subagents of its own, by the skill. That one is paid for. `scripts/swarm-bench.sh DIR`
measures what several at once save: [Browser Swarm, measured](browser-swarm-benchmark.md).
`scripts/swarm-review-demo.sh DIR` goes [from a failure to a repair](#from-a-failure-to-a-repair),
and through what can go wrong on the way.

---

[Back to the README](../README.md)
