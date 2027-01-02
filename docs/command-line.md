# Command line

The `nyx` command opens directories in the app from any shell.

```sh
nyx setup path         # once: link `nyx` into ~/.local/bin
nyx                    # open the current directory
nyx ~/work/project     # open a directory
nyx --tab src          # as a tab in the front window instead
nyx edit FILE[:LINE]   # edit a file in this terminal
nyx preview FILE       # show a file as a preview in a new tab
nyx web open URL       # open a web page beside this terminal
nyx review start       # show the findings of a code review in the Git panel
nyx council new "…"    # have several agents think alone, debate and sign one plan
nyx remote pair        # pair a phone, to follow and answer agents from it
```

Run as `/Applications/NyX.app/Contents/MacOS/nyx setup path` the first time.
`nyx [DIR]` opens a new window with the shell in DIR (the current directory
when none is given; relative paths are taken from where you run it) and
returns at once. If NyX is running, the window opens there; otherwise NyX
starts, restores the last session as usual and opens DIR on top of it. A
path that is not a directory is an error and opens nothing. Started from
Finder or the Dock, NyX behaves as before; `open -a NyX --args DIR` opens
DIR like `nyx DIR` (relative paths are taken from `/`).

`nyx edit FILE[:LINE]` opens FILE in NyX's built-in [editor](editor.md) in
this terminal, at LINE when given. `nyx edit +LINE[:COL] [--] FILE` does the
same with the place given apart, and takes FILE as it is, even when its
name ends in `:12`. `--wrap` or `--no-wrap` before FILE (with or without
`+LINE`) wraps long lines or not, over `[editor] wrap` in the
[config](configuration.md).

`--reviewed FIRST-LAST:DIGEST` before FILE starts at those lines and marks them
when their text has that digest: so the Git panel opens
[a finding](editor.md#lines-of-a-review).

`nyx preview FILE` opens a Markdown, image, HTML or CSV file as a
[preview](preview.md) in a new tab of the front window, and returns at once
(NyX starts first if it is not running). When the file is open in a tab
already, that tab is selected and shows the preview. Other files are an
error. The pane under an image's preview runs `nyx view FILE`, which only
names the image and waits for q.

Only one NyX runs at a time, so two of them never restore and overwrite the
same session: the app holds `nyx.lock` in `~/Library/Application Support/Nyx`
and takes requests on `nyx.sock` next to it. A development build run while
the app is open (`cargo run`) still starts, but without restoring or saving
the session, as does a NyX that cannot take the lock for any other reason.

## Tabs

Other programs can list the running app's tabs and switch between them:

```sh
nyx tabs              # one line per tab
nyx tab 4521 2        # make the third tab of window 4521 the active one
nyx tab --id 17       # make the tab with id 17 the active one
```

`nyx tabs` prints a line per tab, windows from front to back and each
window's tabs in tab bar order (sessions, then files, then web pages: see
[tab groups](shortcuts.md#tab-groups)), with six fields separated by tab
characters: the window's number (the `windowNumber` macOS gives it, which is
also its CGWindowID, so window lists and screen capture find the same
window), the tab's place in the tab bar from 0, `1` for the window's active
tab or `0`, and the title the tab bar shows (its name, the file being
edited or the directory, see [tab titles](shortcuts.md#tab-titles); only
`Private` for a [private tab](browser.md#private-tabs)), with
tabs, newlines and other control characters turned into spaces, and the
tab's group, `session`, `file` or `web`, and the tab's id. The group and the id
came last, after the first four, so scripts that read those keep working.
A window not on screen yet is not listed.

```
4521	0	0	nyx	session	3
4521	1	1	main.rs	file	12
88	0	1	~	session	7
```

`nyx tab WINDOW INDEX` selects a tab as a click on it in the tab bar does; it
does not bring the window to the front. A tab's place can change between
`nyx tabs` and `nyx tab` (a tab closed, or moved to another group);
`nyx tab --id ID` selects by the id from the sixth field instead, which
stays with its tab until the tab closes and is never reused while NyX runs.
Neither command starts NyX; with no app running they fail.

## Reviews

`nyx review` shows what a program found in your code in the
[Git panel](review.md), over the lines it is about. It is for coding agents, in a
pane of NyX:

```sh
nyx review start --base main --agent lead     # begin a review of this branch; prints r_1
nyx review add r_1 --json finding.json        # show a finding (- for standard input)
nyx review contributor r_1 --name speed       # let another reviewer in; prints its token
nyx review add r_1 --as TOKEN --json -        # show a finding of that one
nyx review list r_1                           # the findings, and where their lines are
nyx review status r_1 slow-list resolved      # say how one stands
nyx review verify r_1 slow-list --result passed --note "2 s, was 9 s"   # and what a check came to
nyx review locate r_1 slow-list src/list.ts:12-20   # say where in the code it may come from
nyx review changes r_1 slow-list              # what was changed since, near those lines and elsewhere
nyx review request r_1                        # print a request to repair what is left
nyx review finish r_1                         # nothing more comes
nyx review export r_1 review.json             # keep all of it as a file
nyx review import review.json                 # show it again
nyx review import --from swarm results.json   # show what failed in a run of browser tests
nyx review verify r_1 checkout.single-order --build shop-2   # whether that is gone, by its attempts
nyx review report r_1                         # what came of the tests and the repairs
nyx review dismiss r_1                        # remove the review; no finding is "dismissed" by it
```

[The command for agents](review-agents.md) has every option, what a finding looks
like, the exit status and an example from start to end.

## Councils

`nyx council` has two or more coding agents work on one question: each thinks alone and seals
what it would do, all is shown at once, they debate the points where they differ and sign one
wording of each, and you approve. It is not finished, so it is off until you
[turn it on](configuration.md). You begin one from a shell of NyX, and can have it ready for
your agents with `nyx setup claude codex --council`:

```sh
nyx council panes                             # the agents that run, by pane
nyx council new "How do we sync?" --seat 12 --seat codex --mode debate   # one that runs, and a new one
nyx council status                            # how far it is, and what waits for you
nyx council read d3                           # a point, with all that was said about it
nyx council rule d3@2#9f2c41 yes --why "…"    # decide it, in exactly that wording
nyx council read plan                         # the plan, and its hash
nyx council approve 9f2c…                     # approve the plan with that hash
nyx council pause                             # stop everything; `resume` goes on
nyx council export --to docs/decisions/       # what it came to, as Markdown
nyx council close
```

An agent that runs is given a sentence with a code for its pane; paste it there. A new one
is started with it. No agent can run these commands: NyX looks at the processes above the
command. What agents say (`join`, `propose`, `say`, `stand`, …) is in `nyx council help`, and
what you can do in `nyx council help person`. Nobody is woken, which would cost tokens,
unless you add `--wakes`.

It prints JSON where the output is no terminal, or with `--json`. The exit status is 0 when it is done, 1 when a file could not be
read or written, 2 for a wrong use, 3 when NyX did not answer (send the same again with the `--op` it names; it is
not done twice) and 4 when it was refused.

## Web pages

`nyx web` drives the web page beside your terminal from a program running in
it, such as an agent. You watch the page, are asked before the program opens
a new site, submits a form, fills in a password, downloads a file or gives one
to the page, and can take over at any time. [Browser](browser.md) says what you see and what each prompt shows.

```sh
nyx web open docs.nyx.test/surface   # open a page and list its references
nyx web open --chrome localhost:3000 # the same in Chrome; --webkit for WebKit
nyx web read                         # the page as text
nyx web read --part 2                # go on reading a long page
nyx web read --find "3 results"      # only the lines around this text
nyx web read --changes               # only what is new since the last time
nyx web read --changes=3             # the same, if text 3 is still the last you were given
nyx web read --main                  # without menus, side columns and footers
nyx web read --ocr                   # the words in the picture of what is in view
nyx web read --ocr e11               # the words in the picture of one element
nyx web read e3 e4                   # only the text of these elements
nyx web click e14                    # click a link or a button
nyx web type e4 "Present modes"      # type into a field
nyx web press Return e4              # press a key in a field, or on an element
nyx web press PageDown               # press a key where the focus is
nyx web wait p2 --timeout 90         # wait for the answer to a prompt
nyx web wait                         # wait until the page is handed back or needs you
nyx web wait --text "3 results"      # wait until this text is on the page
nyx web wait --gone "Loading…"       # wait until this text is gone
nyx web wait --quiet                 # wait until all of the page is silent
nyx web wait --changed               # wait until something in view looks different
nyx web click e7 --until-text "3 results"   # click, and wait for this text
nyx web click e7 --until-gone "Loading…"    # click, and wait until this is gone
nyx web back                         # go back a page
nyx web forward                      # go forward a page
nyx web reload                       # load the page again
nyx web shot page.png                # save the visible page as a PNG
nyx web shot --small page.png        # the same, reduced
nyx web shot e9 button.png           # only this element
nyx web shot --changes new.png       # only what looks different since the last picture
nyx web status                       # where the page is and who drives it
nyx web click e14 --read             # click, and give the page as text after it
nyx web click e6 --find "results"    # click, and give the lines around this text
nyx web batch 'type e2 "Hà Nội"' 'click e6 --changes'   # several, one after the other
nyx web flow save search             # keep the steps done since the last open
nyx web flow run search city="Hà Nội"   # and do them again
nyx web --session HANDLE read        # another page, one of several: see Browser Swarm
nyx web swarm status RUN             # how several tests at once are getting on
nyx web scroll                       # scroll a screen down
nyx web scroll bottom e7             # scroll a list or a box to its end
nyx web shot --marks page.png        # the picture with the references on it
nyx web click --at 300,200           # click a point of the picture
nyx web click e8 --file logo.png     # click, and give the page this file when it asks
nyx web click e3 --double            # double-click
nyx web click e3 --right             # right-click, for the page's own menu
nyx web click e6 --with shift        # click with a key held
nyx web click e5 --accept-dialog "Sure?"    # in Chrome: answer OK if the page asks this
nyx web click e5 --dialog-answer "Anna"     # in Chrome: enter this when the page asks for a text
nyx web hover e14                    # move the mouse there, and leave it
nyx web drag e5 --to e9              # drag one thing onto another
nyx web drag e7 --by 40,0            # drag it 40 px to the right
nyx web point e4 "Sign in here"      # show the person something on the page
nyx web point --area 300,200,120,40 "This total is wrong"   # the same for a part of the page
nyx web point --off                  # take that away
```

When `open` goes to a pane that holds a page of yours, the program is not
shown that page. Until a page it may open is there, `read`, `click`, `hover`,
`drag`, `type`, `press`, `shot`, `point`, `back`, `forward` and `reload` end with
`error  no page is open`, or with why its address did not load, and `status` says
that no page is open.
That page is mostly the one it opened, but it can be yours, when yours loads
again or goes on by itself on a site the program may open without a question.
After that, `back` goes no further than that first page; `forward` can reach a
page of yours that was ahead. Handing the page back lifts all of this.
[Known limits](browser.md#a-pane-that-held-a-page-of-yours) has the details.

`open`, `reload`, `back`, `forward`, `click`, `hover`, `drag`, `press`, `type` and `scroll`
answer once what they started is done, not once the whole page is silent. What
the page does on its own account, such as asking for news every second, holds
no command:

- After a click, Return, Space, a choice in a list or a scroll, NyX looks which
  loads the page begins because of it, waits for those and for what they lead
  to in turn, and then until what can be read has not changed for 0.15 seconds.
  When nothing was started, that moment is all.
- When the command leads to another page, it waits for the document of that
  page and for what the page itself loads at its start.
- Typing, and any other key, waits only for a few frames.

Pictures, fonts, sound, video, event streams, and what only tells a server
something are not waited for, nor what a frame loads. Colours, places and
classes do not count as changes, nor does the mark NyX puts on what the agent
points at.

A command that waited too long is answered all the same, with a `note` that
always starts with `not settled after` and says what is still going on:

```
$ nyx web click e9
ok  “Prices”, clicked e9 “Show prices”
note  not settled after 5.0 s: 2 loads this click started are open (GET /api/search…, GET /api/me); the page changed 40 ms ago
```

That is so when no load of the command began or ended for 5 seconds, when the
page goes on changing for 3 seconds with all its loads there, and after 10
seconds in any case, but never later than `--timeout` allows. Without a `note`
the command is done as far as NyX can see. `nyx web status` says the same of the
last command, as it is by then. An address is told without what follows its `?`.

When a click, Return or Space started no load and changed nothing at all, the
reply says `note  nothing on the page changed yet, and this click started no
load`. A page that does something only later, on a timer, looks like that: say
what you expect with `--until-text` (see below). A page opened that shows nothing
is looked at again for up to 3 seconds after it has loaded, but not past the time
the command waits.

Before a click, a key on an element or typing lands, that element has to be one a
person could use: in view, not disabled, not covered, and in the same place for
two frames. NyX scrolls to it and waits up to 2 seconds for that. If it does not
come to that, nothing is done, and the reply says why:

```
$ nyx web click e14
error  e14 is covered by <div> “We use cookies”
```

It is looked at before you are asked anything, and once more after you allowed
it. A key without a reference goes to what has the focus, seen or not, and
`click --at` clicks whatever is at the point.

In Chrome a click, a key and typing are those of a real mouse and keyboard. In
WebKit, where a page that is out of sight takes none, NyX makes the same events in
the same order. In both the mouse is over an element for a moment before it
presses it, and a click beside a field leaves the field. When something comes over
the element in that moment, it is not clicked, and the reply says so.

Some pages use an element again for something else, such as the next row of a list
after one was deleted. NyX keeps what it told of each reference: its name, and what
its row or card says that no other does. When that is another thing by now, also
when it only becomes one as the mouse arrives, nothing is done:

```
$ nyx web click e14
stale-ref  e14 was “Delete” in “Order 4” and is “Delete” in “Order 5” now; read it again
```

A count, a price or a countdown that goes on, `Follow` that became `Following`, and
what a field holds are no such change. `Play` that became `Pause` is one, and so is a
number that tells which one it is, as in `Order 5`, `report (2).pdf`, a version or a
day of a month. `read --changes` is enough to go on: what it shows as new counts as
told. Lists that
open as a menu, and what only scrolls or goes on with Tab, NyX does by itself in
both.

`type` puts the whole text in at once, with one key down and up for it. The lines
of a text go into an editor without Return, which would send it in many a chat.
When a field holds something else after it than it was given, a `note` says what:

```
$ nyx web type e4 "1234567890"
ok
note  the field holds “12345” now
```

A check box or a list that the page sets back has such a `note` too. With `--read`
and the like after `type`, NyX waits a little over half a second for what the page
asks its server for, such as suggestions, and then until that is there. `note
nothing else on the page changed yet` says that nothing came of it so far. Without
them typing is answered at once.

In a list that takes several, name them with commas between, also when one has a
comma of its own: what was chosen before is dropped.

A browser does not send a form in which a field is not filled in as it has to be.
Nobody is asked about such a click then, and the reply names the fields:

```
$ nyx web click e6
ok  “Sign up”, clicked e6 “Create account”
note  the browser did not send the form, for e4 “Email” (Fill out this field)
```

`--until-text TEXT` and `--until-gone TEXT` go with the same commands. The reply
then comes as soon as TEXT is on the page, or is not any more, and NyX waits for
nothing else. It looks after the command did what it does, in the page it led to
when it led to one; `--until-gone` first lets the page come to rest, as a
“Loading…” may only come a moment after the click. It waits up to 30 seconds, or
as long as `--timeout` says, and then ends with `timed-out`, the `note` above,
and a line saying that the step itself was done: do not do it twice.

```
$ nyx web click e7 --until-text "3 results" --read
ok  “Orders”, clicked e7 “Search”, 1 table, text 2
3 results
…
```

TEXT is matched as by `wait --text`. One that was there before the command ends
it at once, so take something new. In `type e4 --until-text`, that is the text
to type: put the option before the reference or after the text.

When NyX stopped something the page tried by itself, such as sending a form,
the next reply that starts with `ok` ends with a line that starts with `note`
and says so, also when the `open` was answered before. It is not told once
another page has taken that page's place, unless NyX stops the same there or
the `open` was still under way.

In the text of a page a reference stands with the name of its element, as in
`[e14 Sign in]`. `[e14 …]` is one whose words follow right after it, such as a
card with other references in it. A link without a name says where it leads, as
in `[e15 link to files.nyx.test/a…]`: the `…` is for what is left out. An
element whose name is not what it shows has those words after it, as in
`[e7 Cart] 3 items`. What only looks as if it can be pressed, with the hand for a
pointer or a stop of the Tab key, such as a day of a calendar, has a reference too; in a row with other
references in it that is on its first words. So has the label of a box, a round
button or a file field that the page hides to draw its own: `[e5 radio Express: true]`,
or `[e6 Choose a file]`, which takes `click e6 --file PATH`. A small picture to press
that has no name is told by what the page's code calls it, if that is a common
word such as `close`, `search` or `next`, as in `[e8 (icon: close)]`; else it is
only `[e8]`. What is crossed out stands as
`~~$25~~`, and small raised digits as in `$19^99`. A page in a frame is not read:
its place says `(a page inside this one, not read: …)`, without an address when it
has none. A PDF file has no text here: a `note` says so, and how to read it. Characters
that show nothing, which some pages put between the letters of a word, are left
out of names and text.

A long page is read in parts, each of up to 60,000 characters and 400
references. The reply then ends with a line such as

```
note  part 1 of 3; nyx web read --part 2 reads on
```

and the last one with `part 3 of 3, the last`. References of all parts work
until their element leaves the page. If the page changed in a way that
`--part 2` would not follow part 1 any more, the reply is `stale-ref`: start
again with `nyx web read`. If it changed only before that part, as when
something was typed there, the part is given and a `note` says so. NyX reads
no more than 3 million characters of a page, and says so in the last part.

An element that looks different without a word for it says so at the end of its
reference: `[e4 Region (collapsed)]`, `[e5 field Email: me (invalid)]`. The
states are `expanded`, `collapsed`, `pressed`, `partly pressed`, `selected`,
`current` and `invalid`, and only what is so is told. What is disabled has no
reference and says `Pay (disabled)`.

### Read only some of the page

Three options give less than the whole page. They go with `read`, and in place of
`--read` with every command that takes it. References in what they give work
like those of a `read`.

**`--find TEXT`** gives the lines with TEXT in them and two around each, `…`
where lines are left out, and says how many matches there are. It looks
through all parts of the page.

```
$ nyx web click e6 --find "3 results"
ok  “Orders”, clicked e6 “Search”, 1 match for “3 results”
[e2 field City: Hà Nội]
[e6 Search]
3 results
[e9 Hotel Hoa Sen]
```

Small and capital letters are the same here, unlike in `wait --text`, and so are
a space and a line break, and letters written in one piece or with their accents
apart. Accents count: `ha noi` does not find `Hà Nội`. A reference that begins or
ends within the words hides no match. Very long lines are cut, and about 8,000
characters are given at the most; a `note` then says how many matches are not
there. When there is no match the reply is `ok  no match for …`, with a `note`.

**`--changes`** gives what is another in the text of the page since the program
was last given it: `- ` stands before a line that is gone, `+ ` before one that
is new, and `…` between two places.

```
$ nyx web click e4 --changes
ok  “Orders”, clicked e4 “Add”, 1 change since text 3, now text 4
- Total: 0
+ Total: 5
```

- It is compared with what was given, not with the page as it last was. When only
  one part was read, or some lines by `--find`, a change anywhere else is told by
  the next `--changes`; a `note` says when some of the page was never given.
- Use no reference from a line with `- `.
- When no text of this page was given yet, or most of it changed, the page comes
  as by `read`, and a `note` says why. `open` begins anew, and so does every
  page that is loaded.
- When nothing changed the reply is `ok  no changes since text 4`, with a `note`.
- The text of single elements (`read e3`) does not count as given.

**`text 4`** is the number of what the program was given of the page's text so far.
It stands at the end of the first line of each reply that gives some of that text,
as in `ok  1 table, text 4` or `ok  part 2 of 3, text 5`. What gives the program
something it did not have yet has the next number; the same text once more has the
number it had. The numbers of a pane never start again, also not in another page.
Lines that `--find` gives before the text of the page was read have none, as there
is nothing to compare with later.

NyX knows what it gave, not what the program still has: its output may have been
cut, or an agent's context shortened since. **`--changes=N`** says which text it
has:

- When N is the last number, it is the same as `--changes`.
- When it is any other, the page comes as by `read`, and is what counts as given
  from then on. A `note` says why:

```
note  text 3 is not what you were given last, which was text 5, so this is the page and not only what changed
```

It goes with `read` and with every command that takes `--changes`. In a `batch` use
`--changes` alone for a text that an earlier step gives, as its number is not known
yet.

**`--main`** gives the main content: the page's one `main`, or its one
`article` when there is none, with every dialog that is open. Menus in it are left
out, and side columns and footers in which there is nothing to fill in or press.
A `note` always says how much was left out. A page that does not tell what its
main content is comes whole, and the `note` says that. A long one has parts, and
`read --part 2` then reads on in it.

One of these three goes with a command, once, and neither `--part` nor
references with them. `--read` beside one of them adds nothing. `--find` and
`--changes` leave the parts of an earlier `read` as they are: `read --part 2`
goes on where that one was.

### See only what you need

A picture costs a program far more than text. Try these in this order, and stop
at the first that does:

1. `read --find`, for what you know the words of;
2. `read --changes`, after you did something on a page you read;
3. `read`;
4. `read --ocr`, for words that are only drawn;
5. `shot --changes`, `shot REF` or `shot --small`, for how it looks;
6. `shot`, for the finest detail.

When a large canvas or image without a description is in view, `read` ends with
a `note` that names it and the commands that show it. It never takes a picture
by itself.

```
note  e11, a canvas, takes much of the view and its words are not in this text; nyx web read --ocr e11 reads them, nyx web shot e11 FILE shows it
```

**`read --ocr`** recognises the words in the picture of what is in view, or of one
element. It is done on this Mac, and nothing leaves it.

```
$ nyx web read --ocr e11
ok  2 lines recognised in the picture of e11, which may be wrong; each after its point for click --at
137,106  Total revenue: $12,480.50
153,156  Doanh thu quý ba tăng mạnh ở Hà Nội
```

- It can be wrong: `0` and `O`, `1` and `l`, and accents in small text get mixed
  up. `(unsure)` stands after a line that was a guess. Do not copy a number or a
  code from it that matters without a look at the picture.
- It looks for the language the page says it is in, English, Vietnamese and
  Japanese. A `note` says which of them this Mac does not know.
- It takes about half a second, longer the first time, and 15 seconds at the
  most. What looks as before is not read again.
- What a password field holds is painted over first, also when the page shows it.
  In a frame of another site NyX cannot tell where such a field is.

**Smaller pictures.** `shot REF FILE` shows one element with a little room around
it, and only as far as it is in view; a `note` says when some of it is not.
`shot --small FILE` shows all that is in view with one dot to a px, and less for
a very large pane. The `note` says how a point of the picture becomes one for
`click --at`:

```
$ nyx web shot e9 button.png
ok  /Users/me/button.png, picture 2
note  78x64 px, a point X,Y of the picture is 752+X*0.5,539+Y*0.5 for click --at
```

The point 80,60 of this picture is `click --at 792,569`. `picture 2` is the number of
what the program was given of the page in pictures so far. It counts as that of a
text does, by itself. A picture of one element has none when what is in view was
never given.

**`shot --changes FILE`** shows only what looks different since the last picture
the program was given of the page. Several places are several files, each with its
own way back to the page:

```
$ nyx web shot --changes new.png
ok  2 pictures of what changed since picture 2, now picture 3
/Users/me/new.png  200x200 px, a point X,Y of the picture is 724+X,Y for click --at
/Users/me/new-2.png  200x200 px, a point X,Y of the picture is 652+X,220+Y for click --at
```

- It is compared with what was given, so nothing that changed in between is left
  out. A picture of one element counts for that element only.
- When nothing changed the reply is `ok  nothing changed since picture 3` and no file
  is written.
- What never rests, such as a spinner or a text cursor, is left out, and a `note`
  says where it is. NyX looks at it for some moments to tell, so the reply takes up
  to about three seconds longer then. Something else that changes beside or under it is
  shown; a very small change right under it may be missed.
- The whole view comes, reduced, and a `note` says why, when no picture of this
  page was given yet, when it was scrolled or shows in another size, or when most
  of it changed.
- `shot --changes=N FILE` says that the program has picture N. When that is not the
  last one it was given, the whole view comes, reduced, and a `note` says so.

`--marks` goes with each of them.

### Several commands in one

`nyx web batch` runs up to 20 commands one after the other. Each is one argument,
with the words it has after `nyx web`:

```
$ nyx web batch 'type e2 "Hà Nội"' 'type e3 "2 May"' 'click e6 --find "results"'
ok  “Hotels”, clicked e6 “Search”, 1 match for “results”
step 1  type e2 …: ok
step 2  type e3 …: ok
step 3  click e6 --find results: ok
3 results
```

Without arguments the steps are read from standard input, one a line. Quotes and
`\` work as in a shell; `$`, `*` and the like mean only themselves.

- All steps are checked first. If one cannot be right, or a file it names is not
  there, the reply is `error  step 2: …; nothing was run`.
- It stops at the first step that ends with anything but `ok`: a reference that
  left, an element that is covered, a page you took over, a time that is up. The
  steps after it say `not run`, and are never run later.
- The reply is that of the last step that ran, with a line for each step after
  its first line. A step before it that reads the page gives its text there; of
  the others only the first line and the notes are told. What is typed is not
  repeated.
- You are asked the same as for each command alone, one prompt at a time. The
  batch ends there with `needs-permission p2`. The rest has to be sent again, with
  the wait before it: `nyx web batch 'wait p2 --timeout 120' 'click e7'`. When the
  prompt is of an earlier step, the step that met it was not done either: it says
  `not run`, and the `note` names it with the rest to send again. If you
  refuse, that ends at its first step. In Chrome nothing is asked, so it runs
  through.
- `--timeout` for the batch is for all of it together, and in a step for that
  step. Without it each step has the time it has alone.
- There is no batch in a batch, and no flow.

### Workflows

A workflow, or flow, is a list of steps that worked once and can be run again in
one command, by any program in any project. `nyx web flow save` makes it of what
NyX saw the page's program do, not of what the program says it did:

```
$ nyx web flow save pay --done-text "Thank you"
ok  saved pay, 5 steps, email, password (secret)
run  nyx web flow run pay email=… password=… (a secret better on standard input, with - in its place)
$ nyx web flow run pay - < values.txt
ok  “Receipt”, clicked e14 “Pay”, 5 steps of pay done
step 1  open shop.example/login: ok
step 2  type {email} into field “Email”: ok
step 3  type {password} into field “Password”: ok
step 4  click button “Sign in”: ok
step 5  click button “Pay”, row “8842” (Order): ok
```

| Command | What it does |
| --- | --- |
| `flow save NAME` | Keeps the steps since the last `open`. `--last N`: the last N. `--done-text TEXT`: this text, up to 500 characters in one line, is there once all worked; it has to be there now. `--replace`: in place of the flow of that name. |
| `flow run NAME KEY=VALUE…` | Runs it. `-` reads `KEY=VALUE` lines from standard input. `--from STEP` begins there. `--wait PROMPT` waits for your answer first. `--read`, `--main` or `--find TEXT` gives the page at the end. `--timeout` is for all of it together. |
| `flow list` | The flows, with their parameters. The line of a flow that has such a step ends with `, with --accept-dialog`. |
| `flow show NAME` | Its steps, and the command that runs it. |
| `flow delete NAME` | Removes it. |

**What is kept.** For each step: the command, the site and path of its page, what it
waited for, whether and to which site it sent a form, and what tells its element
from others, and for what a click turns on or off (a check box, a switch, a fold)
which of the two it was then: its kind and name, the row or card it is in, the heading, form and
part of the page around it, the words before it, and its `id` and `name` unless
they look generated. References are not kept. Steps that failed, and those that
only look (`read`, `shot`, `status`), are left out. The words of the page that
tell an element, such as the order number of its row, are in the file: a flow
that pays order 8842 pays that one and no other. Of a drag both elements are kept.
One that began or ended at a bare point cannot be found again, so a flow with it is
not saved; `--by` is kept as it is.

What is on already, or off, as the step left it, is not pressed again in a run: a
`note` says so. Flows saved before NyX kept that press it as ever.

**What is not kept.** What was typed: each `type` becomes a parameter, named after
its field. So does each file, and each value in the query of an address that was
opened. Those of password fields are secrets, and so is what looks like a token.

A page can show what was typed, as in the heading `Hello Anna`. So `save` compares
the words it would keep with the last 300 texts the program typed in this pane,
also before the first step it saves, and also when they are shortened, spaced,
split in two, partly masked or in other capitals. A heading, form or other words
around the element are left out then, unless the element cannot be told from
others without them. If its name, its row or what a step waits for has such words,
or if they are a secret, nothing is saved, and the `error` names the step. Nothing
is saved either once more than 2 MB were typed in a pane. This is a comparison, not a proof: one
word of a longer text that is no secret, a text in three or more pieces, or one
that was typed in another pane or by you is not recognised. `flow show NAME` prints
what is kept.

In the replies of a run, secrets of 4 characters or more are blotted out where they
stand whole, in any capitals and spacing, and also as an address, JSON or HTML
writes them (`P%40ss` for `P@ss`); a part of one that the page shows is not.
A value on a command line can be read in the history of the shell, and by other
programs while it runs: give secrets on standard input.

**How an element is found again.** In this order, and nothing is weighed:

1. These must be the same: its kind, whether it is for a password or a file, and
   its name to the letter, however its accents are written (without a name: its `id`, else its `name`, else the
   words before it). Also the row or card, if one was kept, and whatever told it
   from others of its name when it was saved.
2. If several are left, these narrow them, one after the other, each only if it
   leaves any: the part of the page, the form, the heading, the `id`, the `name`,
   the words before it. All else may differ: order, layout, classes, ids.
3. One has to be left. With none or several the run stops. It never goes by
   the place in a list. If nothing told the element from its equals when it was
   saved, `save` says so, and a run always stops there.
4. Its form, or its link, has to go to the same site as before, and a form in
   the same way.

The page has to be the one the step was done on: the same site and path. Parts of
a path that look like a number or a key may differ. The element is looked for
for up to 3 seconds, as the page may still make it, and checked once more right
before the step.

**Rules.** Each step is held to what the same command alone is. In a WebKit page
you are asked the same questions, and the run ends at each; in Chrome it runs
through. A flow holds no permission and cannot choose the engine. A step that was
saved with [`--accept-dialog`](#answering-a-question-of-a-chrome-page) answers OK in
each run, and `flow list` says so.

**When it stops**, nothing goes on by itself. The first word is the result of the
last step, then come a line for each step, the elements that are nearest to the one
that is missing, and a `note` with the way on:

```
$ nyx web flow run shop note="Hello"
error  nothing was done: there is no button “Count”
step 1  open shop.example/new: ok
step 2  type {note} into text area “Note”: ok
step 3  click button “Count”: error
step 4: not run
nearest  e5 button “Count letters”, under “Shop”
note  do step 3 by hand, then nyx web flow run shop --from 4; nyx web flow save shop --replace after that keeps it as it is now
```

A step that met a prompt of before was not done, and the `note` starts there again
(`--wait p2 --from 4`); after a prompt of its own it starts at the next step.

When all steps are done, the text of `--done-text` has to be there, or without one
the page has to be the last one of before. Otherwise the result is not `ok`.

**Files.** Each flow is a file of JSON in `web-flows` in NyX's data folder
(`~/Library/Application Support/Nyx`), which only you can read. A name has up to 64
letters, digits, `-` and `_`; a flow has up to 50 steps and 256 KB, and a step waits
for 600 seconds at most. A file is
checked in full before anything runs. One that is damaged, of a newer NyX, or that
others can write is refused by name and left as it is.

`press` takes one of these keys: Return, Tab, Shift+Tab, Escape, Space,
Backspace, Delete, Up, Down, Left, Right, PageUp, PageDown, Home and End. With
a reference that element gets the focus and the key; without one the key goes
to what has the focus. In a field the first key acts at the end of the text,
the next where that one left off. A key does what it does when you press it, and
you are asked the same as for a click or for typing:

- Return in a field that sends its form asks about the form.
- Return on a link to a new site asks about the site.
- Any key in a password field asks about the field.

Some keys do something else than yours. Up and Down in a list choose the next
entry, as its menu is for you alone. Tab goes to the first element after the
last one, never out of the page. In WebKit a page can tell such a key from one of
yours, and may ignore it. When a key moves the focus, the reply names the element
that has it now. There are no shortcuts: keys with ⌘ are yours.

`--read` goes with `open`, `click`, `hover`, `drag`, `type`, `press`, `scroll`,
`back`, `forward` and `reload`. Once the command is done, the reply goes on with the
page as `read` gives it, its first part when it is long:

```
$ nyx web click e3 --read
ok  “Present modes”, clicked e3 “Present modes”, 1 table, text 1
# Present modes
…
```

Nothing is read when the command ends with anything but `ok`. After a prompt,
`wait` gives the result alone: `read` then. If the page cannot be read, the
reply still starts with the result of the command, and a `note` says why. In
`type e4 --read`, `--read` is the text: put it before the reference or after
the text.

`scroll` moves the page a screen down, less a little so that nothing is
skipped. `up`, `top` and `bottom` go elsewhere, a number says how many screens,
and a reference scrolls that element, or the nearest thing around it that
scrolls. Where the page itself stands still, what is in the middle of it is
scrolled. The command answers when it stands again and what the page loads
because it was scrolled is there, with `note  at the bottom` or `note  at the
top` when that is where it is then. A page that got more meanwhile is not said
to be at its bottom, also when it took away as much at its start: the next
`scroll` tells. If what it asked for is not there in time, the `note` says `not
settled`, and not that it is at the bottom: `scroll` again. A page that
asks only after a pause can still look as if it were at its end.
You are asked nothing.

`shot` says how large the page is and how far it is scrolled:

```
$ nyx web shot --marks page.png
ok  /Users/me/page.png, picture 1
note  1280x900 px, page scrolled to y=640; the picture has 2 dots to a px, so divide what you measure in it by 2 for click --at
```

With `--marks` each element with a reference that is in view has an outline
and a tag with the reference. They are drawn in the picture only, never on
your page. Elements that were not read yet get a reference first, which works
in the other commands.

`click --at X,Y` clicks what is at that point, for what has no reference, such
as a map or a drawing. The point is counted in the page's px from the top left
of what shows, whatever the screen: on a Retina screen the picture has two dots
to each px, as its `note` says. If something with a reference is there it is
that which is clicked, and you are asked the same as for its reference. The
reply names it: `ok  “Surface”, clicked e14 “Save”`, or `clicked <canvas> at
300,200`. The point can be in a frame of the page's own site, but not in one of
another site.

`point` shows you something on the page, such as where to sign in. Each element it
names has an outline, and beside the first is an arrow with the words, which begin
with `Agent:`. It does nothing in the page and asks you nothing:

```
$ nyx web point e4 "Sign in here"
ok  “Shop”, pointed at e4 “Email”
$ nyx web wait --gone "Sign in" --timeout 180
```

- Up to 20 references go in one command, and up to 200 characters. Without words
  it says `look here`. `--area X,Y,W,H` is a part of the page: its left, top, width
  and height, counted as for `click --at`.
- What is out of view is scrolled to first. After that the outline goes where the
  element goes. When the page is scrolled further, the arrow stays at the edge and
  shows the way.
- Clicks and keys go through it. The focus stays where it is.
- It stays while the agent goes on, and also when you take the page over. It goes
  with `point --off`, with the next `point`, when you click in what is outlined, when
  the first element has left the page or is another thing now, and when the page
  goes to another. The log under the page tells which it was, and `status` says
  what is pointed at.
- No text or picture the agent gets has it, and it is no change for `wait --changed`
  or `shot --changes`. It is out of sight for a moment while a picture is taken. What
  changes on the page just under it is told by `wait --changed` only once it has
  moved or gone.
- While you have the page, `point` is answered `paused`, as other commands are. What
  was shown before stays.
- `note  the person does not see it now` says that the page is in a tab or a pane that
  is hidden.

A workflow does not keep it.

`open` and `read` give the things on the page references such as `e14`, which
the other commands take. A command that needs your answer names its prompt,
such as `p2`, and returns at once; `nyx web wait p2` waits for the answer.

```
$ nyx web click e5
needs-permission p2  submit form
$ nyx web wait p2 --timeout 90
denied  the person chose Don’t allow
```

`nyx web wait` with no prompt returns as soon as the page needs you: with
`needs-permission` and the prompt's name when one is open or opens, and with
the text of a message or question the page puts up. While you have the page
it waits for you to hand it back.

With `--text`, `--gone`, `--quiet` or `--changed`, `wait` waits for the page, not for you.
It is for what you could not say with the command itself, by `--until-text` or
`--until-gone`: a page that took longer than you thought, or that does something
by itself.

- `wait --text TEXT` ends when TEXT is in the text of the page as `read` prints
  it, at once if it is there already. Small and capital letters are told apart;
  spaces and line breaks count as one space. TEXT is one argument: quote it.
- `wait --gone TEXT` ends when TEXT is not there, also at once if it never was.
- `wait --quiet` ends when nothing at all loads, pictures included, and nothing
  in the page has changed for 0.3 seconds. It is the slow choice, for a page of
  which you know nothing: one that always asks its server for news is never
  quiet, and `timed-out` then names what is open. A page that only waits for a
  timer does count as quiet.
- `wait --changed` ends when something in view looks different and has come to
  rest, and says where, with the references there or the nearest one. It is for
  what has no words, such as a chart. What never rests, such as a spinner, and a
  blinking caret do not count; a clock that ticks once a second does. If you were
  given a picture of the page as it stands, a change since then counts too.

```
$ nyx web wait --changed
ok  what is in view changed and is at rest, 1 place
704,320 128x32 px  near e9 “Corner”
```

```
$ nyx web click e7
ok  “Orders”, clicked e7 “Search”
$ nyx web wait --text "3 results"
ok  “3 results” is on the page
```

These wait 10 seconds, or as long as `--timeout` says, and then print
`timed-out` with the reason. If the page goes on to another meanwhile, they go
on in that one. They do nothing in the page and ask you nothing. When you take
over they end with `paused`; when a prompt opens, with `needs-permission`; when
the page puts up a message, with `error`. Other commands for the page stand in
line until the wait is over.

A download works the same way. Once you allow it, `wait` returns when the
file is there, with its path. The page can be used meanwhile, and a download
goes on when the `wait` for it runs out.

```
$ nyx web click e9
needs-permission p3  download “report.pdf” from files.nyx.test
$ nyx web wait p3 --timeout 300
ok  saved /Users/me/Downloads/report.pdf
```

A message or a question a page puts up (an alert) is for you to answer. Until
then the page answers nothing: `read`, `click`, `type`, `press` and `shot` end
with `error` and say so with the message's text, and so does `status`. Going to
another address closes it. That is so in a WebKit page. In a Chrome page NyX
answers at once, with Cancel unless
[the step says otherwise](#answering-a-question-of-a-chrome-page).

A click on a button that asks for a file ends with `error`, unless the files
come with it. `--file PATH`, once for each file, goes with `click REF` and
`click --at X,Y`. You are asked before the click is made, every time:

```
$ nyx web click e8 --file logo.png
needs-permission p4  give “logo.png” to docs.nyx.test
$ nyx web wait p4 --timeout 90
ok  “Surface”, clicked e8 “Upload”, gave “logo.png” to docs.nyx.test
```

A path counts from the directory the command runs in. When there is no such
file, or it is a folder or cannot be read, the reply is `error` and nothing is
clicked. The files are for that click alone: if the page asks for none before
the command is done, a `note` says that they were not given. A page that takes
one file gets none of several, and one that wants a folder gets nothing; both
end with `error`. If the click submits a form as well, that is asked next, with
a prompt of its own. A link to a new site has to be opened without `--file`.

The first word of the reply is the result, the rest of the line a short
detail; more lines may follow.

| Result | Meaning |
| --- | --- |
| `ok` | the command finished |
| `needs-permission` | you have to answer first; the action has not run |
| `denied` | you chose Don't allow |
| `timed-out` | the time given with `--timeout`, or the 30 seconds of a `wait` (10 with `--text`, `--gone`, `--quiet` or `--changed`) or of a command with `--until-text` or `--until-gone`, ended with no answer; a prompt stays |
| `paused` | you took over; nothing runs until you hand back |
| `resumed` | you handed back; lists the fields you edited and the page you opened, and nothing else you did |
| `stale-ref` | that reference has left the page or is another thing now, or the page changed between two parts; read it again |
| `loading` | the page was still loading when the command ended |
| `port-closed` | nothing answers at that port of this Mac |
| `host-not-found` | no site has that name |
| `offline` | this Mac has no network |
| `bad-certificate` | the site can't prove who it is, so NyX does not open it |
| `error` | anything else, with the reason |

A command waits up to 30 seconds for its result and then prints `loading`,
or `timed-out` for a `wait`, or a command with `--until-text` or `--until-gone`; a `wait` with `--text`, `--gone`, `--quiet` or `--changed` waits 10.
`--timeout SECONDS`, with any command, waits
that long instead, also for a slow page, and then prints `timed-out`. It can
stand anywhere but right after the reference of `type`, or after `--text` or
`--gone`, `--find` and the like: what comes there is the text. The exit status is 0 for every result, so read the first word; it
is 1 when NyX cannot be reached or the command cannot be sent (more than
64 KiB of text), and 2 when `--timeout` has no whole number after it or a word
is not UTF-8 text, with the reason on standard error. `nyx web` works only
in a shell NyX started, and never starts NyX. `nyx web help` lists the
commands.

### Answering a question of a Chrome page

`click`, `press` and `type` take these, also as a step of a `batch` or a flow:

| Option | What it does |
| --- | --- |
| `--accept-dialog` | Every alert, confirm and prompt that this step opens is answered OK. A prompt keeps its default text. |
| `--accept-dialog "TEXT"` | OK only if the message has TEXT in it. Any other is cancelled, and the reply is an `error` that quotes it. |
| `--dialog-answer "TEXT"` | Enters TEXT in a prompt and answers OK. Alone it is for prompts only: a confirm still needs `--accept-dialog`. |

```
$ nyx web click e5
ok  “Orders”, clicked e5 “Delete”
note  the page asked “Sure?”; cancelled
$ nyx web click e5 --accept-dialog "Sure?"
ok  “Orders”, clicked e5 “Delete”
note  the page asked “Sure?”; answered OK
$ nyx web click e5 --accept-dialog "Other"
error  the page asked “Sure?”, which does not have “Other” in it; cancelled
```

- They go after the element, and after the text of `type`. `--accept-dialog=TEXT`
  works too, and is needed for a TEXT that looks like an element (`e5`) or an
  option (`--x`).
- They hold for that one step. The next one is answered Cancel again.
- The reply always says what became of a message. For an alert it is
  `note  the page said “…”`. `ok` with `cancelled` means that the click was made and
  the page was told no.
- The question whether to leave a page (`beforeunload`) is not covered: an agent's
  page is left without it.
- In a WebKit page you answer, so there the reply is
  `error  --accept-dialog works in a Chrome page only: in WebKit the person answers what the page asks`.

### Hovering, dragging and other clicks

`hover` moves the mouse onto something and leaves it there. A menu that opens
under it stays open for the next command: `read` shows it, and a click on an
entry of it works.

```
$ nyx web hover e2 --changes
ok  “Shop”, hovered e2 “Products”, 1 change since text 1, now text 2
+ - [e14 Lamps]
$ nyx web click e14
ok  “Shop”, clicked e14 “Lamps”
```

In WebKit no real mouse reaches a page an agent drives. A menu that a script
opens works there, but one that opens by its style alone (`:hover`) does not,
and the `note` says to use `nyx web open --chrome`.

`drag` takes something and lets it go elsewhere: on another element, at a
point, or so many px to the right and down.

```
$ nyx web drag e5 --to e9
ok  “Board”, dragged e5 “Fix login” to e9 “Done”
$ nyx web drag e7 --by 40,0
ok  “Photo”, dragged e7 “Brightness” by 40,0
```

It works for pages that follow the mouse, such as sliders and lists that are
sorted, and for those that use the drag and drop of the browser. What the page
says can be dragged has a reference. A column to drop on often has none: name a
card in it, or a point from a picture, as in `--to 640,300`. Both ends are held
to what is said of a click: in view, not covered, and still what the agent was
told of. When they do not fit in the window together, NyX scrolls on the way. A
drag is never a click as well, wherever it ends. If the page takes nothing at
that place, the reply has
`note  the page takes nothing there, so it was let go without a drop`. A list
or a field for a date or a colour opens at a press, so it is not dragged; use
`type`. In WebKit nothing is dragged in a page inside the page.

`click --double` is a double click. What sends a form is clicked once all the
same, as you are asked about one, and so is a link that leads to another page;
the `note` says so, unless the page has gone by then. `click --right` tells the
page of a right click and never opens the menu of the browser or of NyX: if the
page shows none of its own, a `note` says so. `click --with shift` clicks with a
key held, as to choose a range; the keys are `shift`, `command`, `option` and
`control`, several with commas between. With a key held a browser opens a link in
another window, or saves it, so a link and what sends a form are not clicked with
one. `--file` goes with a plain click only.

You are asked the same as for a click. A form that a page would send because
something was dropped or hovered is not asked about, so in WebKit it is not
sent, and the reply says so. If you take over in the middle of a drag, it is
called off: nothing is dropped, what follows the mouse goes back to where it
began, and no button stays down.

### WebKit or Chrome

`nyx web open --chrome URL` shows the page in [Chrome](browser.md#chrome-pages),
`nyx web open --webkit URL` in WebKit. Without either, a new pane gets what
`agent_engine` in the [config](configuration.md) says, WebKit by default, and a
pane the terminal already has keeps its engine. Naming the other engine opens a
new pane; the page that was there is then yours.

The reply of `open`, and `status`, end with which one it is: `note  this page is
in WebKit`, or `note  this page is in Chrome: …`. In Chrome no command answers
`needs-permission`: agents act there without asking you. All else in this
section goes for both. When Chrome cannot be used the reply is an error, never
a WebKit page:

```
error  Chrome is not installed: install Google Chrome, or use a WebKit page (nyx web open --webkit URL)
error  another NyX uses the Chrome profile: close its Chrome pages, or use a WebKit page (nyx web open --webkit URL)
```

## Pilot

`nyx pilot` lets the agent that got a request from [NyX Pilot](pilot.md) (⇧⌘P) show
you which of the things you shared it talks about: text in a terminal, lines in NyX's
editor, lines of a diff in the Git panel or an element of a web page. Under each target
the request names a reference and says how to use it:

```sh
nyx pilot point p_4k9v0c2m7x1qhd3t "The function gives back an option"
nyx pilot clear p_4k9v0c2m7x1qhd3t      # take that mark away again
nyx pilot help
```

The target then has an outline in the agent's colour, with its pointer, its name
and the words in quotes beside it. The outline goes where the target goes, and is
hidden while that is out of view: nothing scrolls to it, and pointing there works
meanwhile. Clicks, the focus and the keys go on as if it were not there.

- The label is one line of at most 80 characters. Another `point` for the same
  target takes the place of the one before; `clear` takes away that mark only.
- The answer is `ok` or an error, and nothing else: the command reads nothing,
  presses nothing and moves no focus.
- A reference counts only for the request it came with, and only for a program
  that runs in the terminal pane that got it. `NYX_PANE` only finds the way: NyX asks
  the system which process sent the command.
- References begin to count when the request is put in the agent's prompt. What
  Copy gives has none.
- They end when you close Pilot (×) or begin another request, when the agent ends,
  its pane closes or it gets another request, and after 30 minutes. The marks go too,
  but after the 30 minutes they stay until you close Pilot.
- One also ends when its target is gone: its text is no longer in the terminal, its
  line was edited or the editor closed, the diff no longer has that line as it was, or
  the element left the page or the page was loaded again. The other one still counts.
- An agent can ask 8 times in a row, and then once a second. Everything it asks
  counts: also a `clear`, the same words once more, and a reference that is not known.

It ends with 0 and prints `ok`, or says on standard error what is wrong:

| Status | It says | Why |
| --- | --- | --- |
| 1 | `this reference is not known here, or it has ended` | It is unknown, over, or was given to another pane: which of them is not told |
| 1 | `too many labels in a row: nobody can read them; try again in a second` | See above |
| 1 | `NyX is busy` | It did not answer in time: try again |
| 1 | `run it in a NyX pane` | `NYX_PANE` or `NYX_SOCKET` is not set |
| 1 | `NyX is not running (…)` | Nothing listens there, or a sandbox does not let the command open the socket |
| 2 | What is wrong, and the usage | No such command, no reference or label, a label that is empty, longer than 80 characters or of more than one line |

## Phones

`nyx remote` is what the [Phone panel](remote.md#on-the-mac) (⇧⌘I) does, from a
terminal. NyX has to be running.

```sh
nyx remote                      # is it on, where, and which phones are paired
nyx remote pair                 # let a phone pair for two minutes
nyx remote remove "Pixel 9"     # unpair one, by its name or its id
nyx remote show cart.png        # show something on the phones
```

`nyx remote` prints a line for each thing it has to say, its parts separated by tabs:

```
remote	on
name	Studio
port	47600
address	studio.tail1234.ts.net
address	100.101.102.103
phone	3f0c…	Pixel 9	Connected
```

`remote	off` stands alone, or with the reason when it should be on. `remote	waiting` and
why means that there is no [way through Tailscale](remote.md#the-way-through-tailscale);
`nyx remote pair` ends with 1 then. A phone has its
id, its name, and `Connected` or when it was last here.

`nyx remote pair` turns the remote on if it is off, prints the code and the link that
the QR code has, which can be sent to the phone, and waits. When the code is used up by wrong tries it prints the next
one. It ends with 0 once a phone paired, and with 1 when none did in two minutes. When
you stop it, no phone can pair any more a few seconds later, unless the panel is open.

`nyx remote remove` takes the name, the id, or at least the first four digits of the id.
A name that two phones have is refused.

### Show something on the phones

`nyx remote show` sends the paired phones a [note](remote.md#notes): a picture, a few words, or
both.

```sh
nyx remote show --title "The cart" cart.png       # a PNG, JPEG, WebP or GIF of at most 20 MiB
nyx remote show --title "The cart" - < cart.png   # the same from standard input
nyx remote show --page --title "After the fix"    # the page beside this terminal, as it is now
nyx remote show --text "All tests pass"           # only words
nyx web shot e9 /tmp/button.png | nyx remote show -   # the picture that nyx web just saved
```

- `--title` can be left out: it is the name of the file then, or the first line of a `--text`
  that comes without a picture.
- In a pane of NyX the note says which one it is from. With `--pane` the command fails where that is
  not known.
- It prints nothing when a phone is there to see it. Otherwise it says on standard error that
  none is connected, or paired, and still ends with 0: NyX keeps the last 20 notes until it
  quits, and a phone that comes later shows them.
- It ends with 1 and says why when the remote is off, when the file is no such picture, when
  the page is private or the pane is [kept on the Mac](agents.md#what-leaves-the-mac), and with 2 when the command is wrong.

## Agents

`nyx agent <claude|codex> <event>` is run by the hooks that `nyx setup` adds, not by you. It
reads what the hook was given, tells NyX, and waits only when Claude Code asks for
permission and a phone may answer. It always ends with 0 and prints nothing but a
decision, or for an agent with a seat in a [Council](#councils) a sentence that there is news. `nyx agent claude StatusLine` is run by the status line of Claude Code, and tells how much of
the [limits](agents.md#how-much-of-the-limits-is-used) is used. See [Agents in a pane](agents.md#the-nyx-agent-command).

## Requests over the socket

The same requests go straight over `nyx.sock`, one per connection: write the
request, shut down the writing side, read the answer to the end.

| Request | Answer |
| --- | --- |
| `nyx 1 tabs\n` | `ok\n` then a line per tab, as `nyx tabs` prints them |
| `nyx 1 tab <window> <index>\n` | `ok\n` |
| `nyx 1 tab id <id>\n` | `ok\n` |
| `nyx 1 web <pane>\n` then the words after `nyx web` as a JSON array of strings | `ok\n` then the reply, `ok\npending <ticket>`, or for a session that waits for its turn `ok\nqueued <ticket>` |
| `nyx 1 review <pane>\n` then a JSON object, see [the messages of `nyx review`](review-agents.md#between-the-command-and-nyx) | `ok\n` then a JSON object |
| `nyx 1 council <pane or -> <way> length=<bytes>\n` then a JSON object of that many bytes, see [`src/instance/council.rs`](../src/instance/council.rs) | `ok\n` then a JSON object. The connection can stay open until there is something to say |
| `nyx 1 pilot <pane>\n` then the words after `nyx pilot` as a JSON array of strings | `ok\n` |
| `nyx 1 agent <pane> <claude\|codex> sent=<ms>\n` then the JSON object of a hook, or `{"result":"<ask>"}` | `ok\n`, then nothing, `pending <ask>`, `gone`, or `decision` and a line with the JSON for the hook |
| `nyx 1 remote sent=<ms>\n` then `["status"]`, `["pair"]`, `["wait","<ticket>"]` or `["remove","<phone>"]` | `ok\n` then what `nyx remote` prints; for `pair` and `wait` a line `asks` and ticket while Tailscale is asked, `open`, ticket, code and link, or `paired` and the name, or `over`, separated by tabs |

`batch` and `flow` are no requests: `nyx web` sends their steps one by one.

Nothing may follow the request line of the `tab` requests. For `web`,
`<pane>` is the shell's `NYX_PANE`, the words are sent as in
`["type","e4","two\nlines"]`, and a whole request is at most 64 KiB. After
`<pane>` may come ` sent=<ms>`, the time it was sent by the system's uptime
clock (`CLOCK_UPTIME_RAW`), so that a command is not carried out once you
were told that NyX is busy, ` timeout=<seconds>`, how long you wait, and
` session=<handle>`, the [session](browser-swarm.md) whose page it is for. After
`pending <ticket>` or `queued <ticket>`, ask again with the words `["result","<ticket>"]` until
the answer is something else, from the same pane and with the same session, or the
ticket is not known; `nyx web` does so after 5 ms at first and every
100 ms at the slowest. A pane of a NyX
that has quit gets `ok\n` and nothing more. `review` and `pilot` take `<pane>` and
` sent=<ms>` as `web` does, and no session. `pilot` and `agent` have to be sent by a process in
that pane, which keeps its end open until the answer comes. A request the app cannot carry out (an
unknown window or tab, a malformed line) is answered with `error <reason>\n`,
and so is one the app cannot answer within two seconds (`error NyX is
busy`). A NyX older than these requests answers them with `error unknown
request …`.

---

[Back to the README](../README.md)
