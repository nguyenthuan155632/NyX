# The command for agents

`nyx review` publishes the findings of a code review into the Git panel of the
NyX it runs in. [Reviews by your agents](review.md) says what the person sees of
them. This page has everything the command takes and answers;
`nyx review help` has the same in short.

It works in a terminal pane of NyX, where the variable `NYX_PANE` is set, and
anywhere below the top folder of the repository that is reviewed. It only reads
Git, and changes neither files nor the index nor a branch.

## An example

An agent that reviews a branch, with a second one that looks for what is slow.
First the review, of what the branch changed since it left `main`:

```sh
review=$(nyx review start --base main --title "Checkout" --agent lead)
echo "$review"
```

```text
r_1
```

Then each finding as soon as there is one. The person sees it from here on:

```sh
nyx review add "$review" --json - <<'JSON'
{
  "version": 1,
  "id": "duplicate-submit",
  "sequence": 1,
  "severity": "high",
  "category": "correctness",
  "confidence": "reproduced",
  "title": "A second click submits the same order twice",
  "impact": "One checkout creates two orders.",
  "evidence": "The fixture recorded two POST requests before the first reply.",
  "reproduce": ["Delay the first response", "Click Place order twice"],
  "expected": "One order",
  "actual": "Two orders",
  "locations": [
    {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 41, "end": 45},
    {"kind": "file", "path": "src/order.ts", "start": 18, "end": 21}
  ],
  "suggestion": "Prevent a second submission while the first is pending."
}
JSON
nyx review add "$review" --json - <<'JSON'
{
  "version": 1,
  "id": "lost-error",
  "sequence": 1,
  "severity": "medium",
  "category": "reliability",
  "confidence": "likely",
  "title": "The error of a refused payment is not shown",
  "impact": "The person waits for an order that never comes.",
  "evidence": "Nothing reads the reply when its status is not 200.",
  "locations": [
    {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 44, "end": 44}
  ]
}
JSON
```

```text
added duplicate-submit
added lost-error
```

The second reviewer gets a token. With it, it publishes from whichever pane it
runs in. It may use an id that somebody else has too:

```sh
token=$(nyx review contributor "$review" --name speed --role "What is slow")
nyx review add "$review" --as "$token" --json - <<'JSON'
{
  "version": 1,
  "id": "duplicate-submit",
  "sequence": 1,
  "severity": "low",
  "category": "correctness",
  "confidence": "possible",
  "title": "A second click sends the order a second time",
  "impact": "The server drops the same order when it comes twice, so one request is lost.",
  "evidence": "The orders table has a unique index on the cart.",
  "locations": [
    {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 42, "end": 42}
  ]
}
JSON
```

```text
added duplicate-submit
```

What there is by now, and that no more comes:

```sh
nyx review list "$review"
nyx review finish "$review"
```

```text
r_1	Checkout	open	feat against main	3
duplicate-submit	high	open	unverified	resolved	src/checkout.ts:41-45	A second click submits the same order twice
lost-error	medium	open	unverified	resolved	src/checkout.ts:44	The error of a refused payment is not shown
speed/duplicate-submit	low	open	unverified	resolved	src/checkout.ts:42	A second click sends the order a second time
finished r_1 with 3 findings
```

Once one is repaired and checked, say so, also when the review is finished. What
is left can be asked for as a request, and the review kept as a file:

```sh
nyx review status "$review" duplicate-submit resolved --note "The button waits for the reply"
nyx review verify "$review" duplicate-submit --result passed --note "Two clicks, one POST"
nyx review request "$review" lost-error > request.md
nyx review export "$review" review.json
nyx review import review.json
```

```text
duplicate-submit is resolved, unverified
duplicate-submit is resolved, verified
r_2
```

## Commands

REVIEW is the id that `start` prints, such as `r_1`. FINDING is the id of a
finding of yours, or `NAME/ID` for one of the contributor NAME, as `list` prints
it. Yours are those of the parent, or with `--as TOKEN` those of that contributor;
an id that only one reviewer has is that one in any case. An option's value is the
next word, or follows a `=`.

### start

`nyx review start [--base REF | --staged | --commit REV | --pr NUMBER] [--title TEXT] [--agent NAME] [--json]`

Begins a review and prints its id. What is reviewed:

| Option | Compares |
|---|---|
| none | the working tree with HEAD, with files Git does not track yet |
| `--staged` | what is staged with HEAD |
| `--base REF` | the branch you are on with where it left REF, such as `main`; not what is not committed |
| `--commit REV` | that commit with its parent |
| `--pr NUMBER` | a pull request of this repository's GitHub, as it is there now. Its commits have to be fetched already; `gh` says which ones they are |

A review with `--base` goes on with both: with the branch, also while another one is
checked out, and with REF when that is a branch or a tag. Any other REF, such as
`HEAD~1`, is the commit it was when the review began. What is gone by now is what
it was then.

`--title` is what the card says (one line, at most 200 bytes; without it "Review
of" and what is compared). `--agent` is the name shown with each finding (at most
60 bytes; not `person`, and no dash first). `--json` prints an object with `review`, `root`, `title`,
`agent`, `comparison`, `snapshot` and `origin` instead of the id.

The pane that starts a review is its parent: only from there it is finished,
dismissed and given contributors. It has to be there: `start` is refused in a shell
that outlived its pane, as one in tmux can.

### contributor

`nyx review contributor REVIEW --name NAME [--role TEXT] [--json]`

Lets another reviewer in and prints its token (`--json`: `review`, `name` and
`token`). NAME is unlike that of any other reviewer of the review, also but for
small and capital letters, starts with no dash and has at most 60 bytes; TEXT says what it looks for,
in at most 200. A review has at most 16 contributors, and takes none once it is
finished.

The token is told here and nowhere else: no list and no export has it, NyX keeps
it in memory only, and it is good for this one review. Whoever has it is that
contributor, from any pane of this NyX, so give it to nobody else, and do not
write it to a file of the repository.

### add

`nyx review add REVIEW [--as TOKEN] --json -|FILE`

Publishes one finding, [as below](#a-finding), from standard input (`-`) or a file,
and prints `added ID`, `updated ID` or `unchanged ID`. The parent leaves out
`--as`.

Ids and sequences are each reviewer's own. The same id with a higher `sequence`
takes the place of the finding: its status stays, its check goes. The same
finding again is `unchanged`, so a command that may have failed can be run again.
A lower sequence, or the same one with another content, is refused.

### list

`nyx review list REVIEW [--json]`

Prints the review and then a line for each finding, from any pane. Columns are
split by tabs. Of the review: id, title, `open` or `finished`, what is compared,
how many findings. Of a finding: FINDING, severity, status, verification, where
its lines are, its first place in the diff (or `-`), title. Where the lines are is
`resolved` (they are there), `stale` (they say something else now, or could be
another place with the same text) or `unavailable` (they never were there, or cannot
be looked up, as those of a file while another branch than the reviewed one is
checked out).

`--json` has all fields of each finding, and beside them:

| Field | |
|---|---|
| `ref` | what the other commands take for it |
| `reviewer` | the name of who found it |
| `status` | `open`, `acknowledged`, `assigned`, `resolved` or `dismissed` |
| `assigned_to`, `status_by`, `status_note` | when there is any; `status_by` is a reviewer or `person` |
| `verification` | `unverified`, `verified` or `failed` |
| `verification_by`, `verification_note` | when there is any |
| `verification_attempt` | the attempt that showed it: `run`, `task` and `attempt`, when it was checked with `--build` |
| `duplicates` | the `ref` of each finding that is shown together with it, by [this rule](review.md#several-reviewers) |

The review has `attempts`, how many it has of browser tests, when there are any.

Each location has its `state` too, a `reason` when it is unavailable, and `moved`,
the place the person says it is at by now.

### status

`nyx review status REVIEW FINDING open|assigned|resolved [--to NAME] [--note TEXT] [--as TOKEN]`

Says how a finding stands, and prints that. `assigned` needs `--to`, who works on
it (at most 60 bytes), and no other status takes it. A note has at most 500 bytes.
A contributor says it of its own findings, the parent of any.

`acknowledged` and `dismissed` are refused: only the person says so. Refused is
also to change what the person dismissed or resolved, or to open what they
acknowledged or assigned. You may go on with what they acknowledged or assigned, and
say who is at it or that it is resolved; that does not undo their word. `open` after
that makes it what they said again, and the answer says so
(`ID is acknowledged, unverified`).

`resolved` takes away a check that failed before, and `open` one that passed.

### verify

`nyx review verify REVIEW FINDING --result passed|failed [--note TEXT] [--as TOKEN]`

Says that you looked again and what came of it; the note says how. It changes
nothing about the status: after a check that failed, say `open` too. The last
check counts.

`nyx review verify REVIEW FINDING --build BUILD [--as TOKEN]`

The same for what a run of browser tests found, by the attempts the review has and nobody's
word. It is verified when the assertion that failed was tried again on BUILD and
holds, and failed when it does not. When the attempts say neither, it is refused with the
reason (exit status 4) and nothing is changed: it was not tried again, or on another build,
with another engine, seed or size, it did not end as `passed`, or the server said that it
serves another build. It is refused too when

- it holds on BUILD now and failed there before: give the build that has the repair a name of
  its own,
- it holds on BUILD and failed again after that, on a build that came later, or
- it failed on BUILD, and a later attempt, or a look of the person's own after that, says that
  it is gone.

Of an assertion without words for what has to be so, what is expected has to be the same.
Spaces in BUILD count as they do in results: several are one, and those around it are none.
[What counts](browser-swarm.md#from-a-failure-to-a-repair) has all of it.

### locate

`nyx review locate REVIEW FINDING PATH:LINE[-LINE] [--cause TEXT] [--as TOKEN]`

Adds a place in a file to a finding of yours that has none, or not that one, and says why
you think so. The cause goes to its suggestion after "Suspected cause, which nobody has
proved". Lines that are not there are refused, and so are any when another commit is
checked out than the one a review of the working tree began at (exit status 2). It prints
`updated ID` or `unchanged ID`. Another cause is added below the one that is there. A check
that was there goes, as with any change of a finding.

### changes

`nyx review changes REVIEW FINDING [--as TOKEN] [--json]`

Prints what was changed in the repository since the review began, committed or not: a line
that says since when, then one for each change, split by tabs. The first column is
`lines` (in or beside those of the finding), `file` (elsewhere in one of its files) or
`elsewhere`. When it cannot tell what belongs to the finding, a line that begins with
`unsure` says why: the finding has no place in the code, or its lines are not at their
numbers in the commit the review began at, as when the file had changes that were not
committed. Then its changes are `file` and never `lines`. It never says that a change is the
repair.

It is refused (exit status 1) while another branch than the reviewed one is checked out,
unless that one goes on from the commit the review began at: what it does not have would
read as taken away. When the commits of the branch were written anew, a line with `unsure`
says so.

### request

`nyx review request REVIEW [FINDING...] [--as TOKEN]`

Prints a request to repair these findings, as Markdown: what each says, its lines
as they were reviewed, and when it is done. Without FINDING it is about all that
are neither resolved nor dismissed, and those whose check failed after they were
resolved; when there are none, it prints nothing and a
warning. It has at most 32 KB, and says what it left out, with the command that
prints that. `--as` only says whose a FINDING without a name is.

Printing it asks nobody for anything. A repair begins when the person asks for it:
in your prompt, or with this text, which they can [send from the
panel](review.md#asking-an-agent).

### finish, dismiss

`nyx review finish REVIEW` says that nothing more comes. Findings and
contributors are refused after that, `status` and `verify` are not.

`nyx review dismiss REVIEW` removes a review with everything in it (it is not the
status `dismissed`, which is of a finding and the person's to say), finished or
not.

### export, import

`nyx review export REVIEW [FILE]` writes the whole review as JSON to FILE, which
may not be there yet, or to standard output.

`nyx review import FILE|-` shows such a review of the repository you are in, as a
new one that is yours, and prints its id. It has at most 16 MB. All findings keep
their reviewer, status and check. The contributors have no token there: the
parent says what is to be said of their findings. All of the file is checked before
any of it is sent, and when NyX refuses a part of it, nothing is kept.

`nyx review import --from swarm [--to REVIEW] [--title TEXT] FILE|-` takes the results of
a run of browser tests, as `nyx web swarm results RUN --json` prints them, at most 8 MB. It
prints the id of the review they are in, and on standard error how many attempts and
findings were new. That is REVIEW, or your open review of this repository that has the same suite, or
else a new one of the working tree. Each assertion that failed is a finding
`TASK.ASSERTION`, and there is one of it however often it fails or is imported. Its
`severity` is `medium`, since a run does not know better: send the finding again to change
that. An attempt that is there already is `unchanged`; the same attempt with another
content is refused. `--json FILE|-` is taken for `FILE|-` too.

An attempt that `failed` with no assertion that does makes no finding: NyX did not take the
report of what failed, and nothing could be seen to hold later. It is named on standard error
with the reason, and the report counts it apart. Look at it and try the scenario again.

A finding that was resolved or verified and fails again in a new attempt is named on
standard error, with how it stands now: open again, or as the person said, whose word stays.
What fails on a build on which it was known to fail before it was gone opens nothing, and
neither does an attempt on a server that said it serves another build, one after which a
later attempt holds, or one that ended before the person looked for themselves.

A check that `verify --build` made stands only as long as it would say the same again. When
the new attempts take the ground from it, as those of another engine in which it failed too,
or a later one on that build that was stopped, the finding is `unverified`, its status stays,
and standard error says `no longer verified` and what is missing. Try that, import it, and
verify again.

### report

`nyx review report REVIEW [--baseline FILE] [--json]`

Prints what came of the browser tests in a review: scenarios and attempts, assertions,
findings, how long it took, and what is still to be looked at: what is not known, the
findings that are not seen to be gone, and the scenarios that failed last, unless the person
dismissed what failed in them. A scenario that failed without a finding is counted apart
(`failed_without_finding`) and says why. `--json` has the same with
every attempt, its build and what the server said it serves. FILE has the results of a run
of the same scenarios one after the other; with it, the report says how much sooner this run
was, or why the two do not compare.

## A finding

One JSON object. Any field not listed here is an error, and so is a value outside
of its list.

| Field | Type | |
|---|---|---|
| `version` | number | 1 |
| `id` | text | your own name for it: 1 to 80 letters, digits, and `. _ : -`, no dash first |
| `sequence` | number | counts up with each change of the finding, from any number |
| `severity` | text | `critical`, `high`, `medium` or `low`: how bad it is when it happens |
| `category` | text | `correctness`, `performance`, `reliability`, `maintainability`, or `improvement` when nothing is wrong but it could be better |
| `confidence` | text | `reproduced` (you made it happen), `likely` or `possible`: how sure you are, whatever the severity |
| `title` | text | one line, at most 200 bytes |
| `impact` | text | what comes of it, at most 4 KB |
| `evidence` | text | what you saw that shows it, at most 16 KB |
| `reproduce` | list of text | may be left out; at most 20 steps of 500 bytes |
| `expected`, `actual`, `suggestion` | text | may be left out, or empty, which is the same; at most 4 KB each |
| `locations` | list | may be left out; at most 10 |

A location is one of

| Field | `diff` | `file` |
|---|---|---|
| `kind` | `"diff"`: lines of the review's diff | `"file"`: lines of a file, changed or not |
| `path` | from the top folder of the repository, at most 1024 bytes; a renamed file goes by either of its names | the same |
| `side` | `"new"` for added and unchanged lines, `"old"` for removed ones | not there |
| `start`, `end` | the first and the last line, from 1; at most 2000 lines, all within one hunk | the same, anywhere in the file |

A path may not be absolute nor have `..` in it. Texts are shown as Markdown: code
in backticks, blocks of code and lists. A text may have new lines and tabs, but no
other control character.

The panel opens a finding at its first `diff` location. One that is not there does
not stop the finding: it is published without that place, and a warning on standard
error says why. Mend it by sending the finding again with a higher `sequence`.
Lines that are not UTF-8 text are `unavailable` too: whether they changed could not
be told.

A finding has at most 32 KB (32768 bytes) as JSON. A review has at most 500
findings, and 8 MB of them with the text of their lines. NyX keeps the last 20
reviews; for one more, the oldest finished one goes, or else the oldest.

## Exit status

What was done is on standard output. Errors and warnings are on standard error,
and start with `nyx review:`.

| Status | |
|---|---|
| 0 | done, perhaps with a warning |
| 1 | Git or a file could not be read or written, or `gh` could not say what a pull request is |
| 2 | the command or the JSON is not valid. Nothing was sent; the message says what to mend |
| 3 | not in a pane of a running NyX, or it did not answer in time. Then it does not act on the message later either, so the command can be run again |
| 4 | NyX refused, and nothing changed: no such review or finding, a pane that is gone, a review of another pane, a finished one, a token it does not know, a finding of somebody else, a status that is the person's, a sequence out of order, a name that is taken, too much (findings, their bytes, attempts or contributors), or attempts that do not say whether a finding is gone |

## Between the command and NyX

This is for whoever changes either; use the command for everything else. The two
are of one build, and the format may change with any version.

A message goes to NyX's socket (`NYX_SOCKET`), as every other `nyx` command does:
the line `nyx 1 review PID:PANE sent=MS`, then a JSON object, at most 64 KB
together. `PID:PANE` is what `NYX_PANE` says. MS is when the message was sent, in
milliseconds since the Mac started (not counting sleep), the clock that `nyx web`
has too. The command waits 3 seconds for an answer; a message that NyX comes to
later than about 2 seconds after it was sent is answered with "NyX is busy" and not
acted on, so what a command says has failed was not done. The object's `op` says
what it asks:

| `op` | Other fields | Answer |
|---|---|---|
| `start` | `new`: `root`, `title`, `agent`, `comparison`, `snapshot`, `origin` | `review` |
| `describe` | `review` | the review without its findings |
| `contributor` | `review`, `name`, `role` | `review`, `name`, `token` |
| `add` | `review`, `as`, `finding`, `bindings` | `result`: `added`, `updated` or `unchanged` |
| `import` | `review`, `item` | the same |
| `status` | `review`, `as`, `finding`, `status`, `to`, `note` | `finding`, `status`, `verification` |
| `verify` | `review`, `as`, `finding`, `passed`, `note` | the same |
| `kept` | `root`, `suite`, `run` | `review`: which open one of this pane has that suite or run, or `null` |
| `attempt` | `review`, `attempt` | `result`, and `undone`: the findings that were taken for gone and failed again in it |
| `attempts` | `review`, `from` | `attempts`, `next`: a page of them |
| `prove` | `review`, `as`, `finding`, `build` | as `verify` |
| `read` | `review`, `as`, `from` | `review`, `you`, `findings`, `next`: a page of findings, and where the next one starts; `you` is which of the reviewers asked |
| `finish` | `review` | `findings`: how many |
| `dismiss` | `review` | `review` |

The command reads Git, not NyX: `bindings` has for each location the text of its
lines (at most 2 KB; of a longer first line its beginning and `…`) and a digest of
all of it, or why there are none. `before` and `after` are digests of the line on
each side, when the diff or the file has one: with the same text twice, they tell
which one it is. They may be left out, and the text is refused when the digest is
not of it. NyX checks everything once more that the command has checked, and takes
no field it does not know. The pane in a
message tells reviewers apart; it is no lock, since every program of yours can
reach the socket.

---

[Back to the README](../README.md)
