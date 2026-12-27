# Shortcuts

There is no need to know these by heart. The **menu** button at the right end
of the title bar (three lines) lists the commands in groups, Web, Tabs and
panes, Search, Git and View, each with its keys, and a click runs one.
↑ ↓ and ↩ work too, letters keep only the commands with them in their names, ⌫
takes a letter back, and Esc or a click outside closes the menu; so does another
pane that gets the focus. A command that cannot act now is dim. The menu does
what it says whatever has the focus:
**New web page** opens one also from a web pane, where ⌘L edits the address.
Scrolling, going to a tab by its number, moving the focus, stepping through
matches, and copy and paste are not in it.

Rest the pointer on a button of the title bar or of a page's address row, or
on the status bar's language button, for half a second and a small tip says what it does, and its keys.

| Keys | Action |
|---|---|
| ⌘P | Find a file and open it in a new tab ([finder](finder.md)) |
| ⇧⌘P | Open [Pilot](pilot.md): click something in a pane to point at it and write what to ask Claude Code or Codex about it. Again closes it (see [below](#in-pilot)) |
| ⌘B | Show or hide the [sidebar](sidebar.md) |
| ⌘⇧E | Keys to the sidebar and back (arrows, ↩, letters; Esc returns them) |
| Right-click in the sidebar | The file or folder's menu ([sidebar](sidebar.md#right-click)) |
| ⌘⇧F | Search the text of the files under the current directory ([finder](finder.md#search-in-files)) |
| ⇧⌘H | Pick a past command from the shell's [history](history.md) and put it at the prompt |
| ⇧⌘G | Show or hide the [Git panel](git.md), which takes the keys when shown. From the panel it always hides it. It is the previous match instead in a pane's search field (⌘F), in a web pane whose page is being searched, and in NyX's editor: with the keys in the editor's pane, or in the sidebar, finder, history palette or a tab's name over it |
| ⇧⌘\ | The Git panel over the whole window, and back |
| ⌘T / ⌘N | New tab / new window (with the sidebar's keys on a folder: a terminal tab there / a new file in it, see below) |
| ⌘W | Close pane, then tab, then window; asks first if a program is running in the pane |
| ⌘Q | Quit; asks first if a program is running in any pane (so do Quit in the menu and the Dock, and the window's close button for its own panes) |
| ⌘D / ⌘⇧D | Split right / split down |
| ⌘⌥ + arrows | Move focus between panes |
| ⌘1 – ⌘8, ⌘9 | Go to tab / last tab |
| ⌘⇧[ / ⌘⇧] | Previous / next tab |
| ⌘⇧R | Rename the tab (also a double-click on it) |
| ⌘⇧O | Glass controls |
| ⌘⇧K | Clear scrollback |
| ⌘C / ⌘V | Copy / paste |
| ⌘⇧V | Show a Markdown, HTML or CSV file as a [preview](preview.md), and back to its source |
| Fn held alone | Speak, and let go: the words are [typed](voice.md) into the terminal |
| ⇧⌘M | Turn [voice typing](voice.md) on or off, hands-free |
| ⌘L | A new [web page](browser.md) (in a web pane: edit its address; in NyX's editor: the editor's) |
| ⇧⌘L | Hide the web pages beside the tab's terminals, and show them again; with none there, open an empty [web page](browser.md) to the right of the focused pane |
| ⌥⌘L | A new web page in [Chrome](browser.md#chrome-pages) |
| ⌥⌘E | Switch the pages agents open between WebKit and [Chrome](browser.md#chrome-pages) |
| ⌥⌘N | A new [private](browser.md#private-tabs) web page |
| ⌘Y / ⇧⌘B | The [history](browser.md#history) of web pages / your [bookmarks](browser.md#bookmarks), in the tab's web pane or a new one; again closes the list |
| ⇧⌘J | The [downloads](browser.md#downloads), in the same way |
| ⇧⌘S | The [browser workers](browser-swarm.md#the-list-of-workers) of this window's terminals: what each is at, and what you can do about it |
| ⇧⌘I | [Pair a phone](remote.md#on-the-mac), and see and remove those that are paired |
| ⌃⌥⌘. | Stop the phones that [control this Mac](remote.md#controlling-the-mac), in whichever app you are |
| ⌘. / ⇧⌘. | Take a web page over from the agent that drives it / hand it back |
| ⌥⌘. | Go to the web page that waits for your answer |
| ⌘A | Select all: the focused pane's scrollback and screen |
| ⌘F | Search the focused pane's scrollback |
| ⌘G / ⌘⇧G | Next match up / down while the search field is open (also ↩ / ⇧↩ in it); ⌘⇧G otherwise shows the Git panel |
| ⌘= / ⌘− / ⌘0 | Font size: larger / smaller / reset |
| ⌃⌘F | Full screen |
| ⌘↑ / ⌘↓ | Previous / next shell prompt (needs OSC 133 marks) |
| ⌘PageUp / ⌘PageDown / ⌘Home / ⌘End | Scroll a page / to the top / to the bottom |
| ⇧PageUp / ⇧PageDown / ⇧Home / ⇧End | The same |
| ⇧↩ or ⌘↩ | A new line without submitting in Claude Code and similar tools (sends LF, like ⌃J); Enter as usual in shells |
| ⌥← / ⌥→ | Back / forward a word |
| ⌥⌫ / ⌥⌦ | Delete the word before / after |
| ⌘← / ⌘→ | Start / end of the line |
| ⌘⌫ / ⌘⌦ | Delete to the start / end of the line |
| ⇧-click | Extend the selection to the click |
| ⌘-click | Open the link, or the file or directory path, under the pointer (see below) |

The search field (⌘F) sits at the top right of the pane it searches. It
matches text ignoring case, across soft-wrapped lines, in the screen and
the scrollback; every match is highlighted and the current one is brighter.
↩, ⌘G or ↑ go to the next match up (older output), ⇧↩, ⌘⇧G or ↓ to the
next one down; the count shows which match is current, counted from the
newest. ⌥⌫ deletes a word and ⌘⌫ the whole query. Esc closes the field and
clears the highlights; so does moving the focus to another pane.

⌘↑ and ⌘↓ show the previous or next prompt at the top of the view. They
use the shell's OSC 133 marks: prompt starts (`A`) when the shell sends
them, otherwise the command ends (`D`) that `nyx setup zsh` (see [Status bar](status-bar.md#setup)) sends before
each prompt.

## In the Git panel

While the [Git panel](git.md#keys) has the keys, single letters move and
switch sections, and none reach the pane: `g` then `o`, `p`, `c`, `b` or `r`
goes to Overview, Pull requests, Commits, Branches or Review; `j` / `k` move; `g g`
and ⇧G go to the first and last row; ↩ opens; Esc goes back, then gives the
keys to the pane (an expanded panel narrows, and one lying over the panes
of a narrow window closes, so the pane is in sight); `/` filters; `?` lists
the keys; `r` reads the repository again. While one of its fields has the
keys, letters type. ⌘ shortcuts keep their meaning; with NyX's editor in
the focused pane, ⌘S, ⌘W, ⌘F and ⌘G go to the editor.

In the Overview, `s` and `u` stage and unstage the selected file, ⇧S
stages all, `c` opens the commit message field (where ↩ is a new line and
⌘↩ commits), `p` pushes, ⇧P pulls, `f` fetches and ↩ shows the file's
diff. A force push asks first and runs only with ⌥⌘P.

In Commits, ↩ gives the selected commit's diff the keys (`j` / `k` scroll
it, Esc goes back to the list), `y` copies its SHA, `b` and `t` make a
branch or a tag at it, and `a` switches between all branches and the
current one.

In Branches, ↩ checks out the selected branch, `n` makes a new one from it
and checks it out, `r` renames it, ⌫ deletes it after asking (with ⌘⌫), `p`
pushes it, ⇧P pulls it and `f` fetches. ⌥⌘P force pushes after asking.

In Pull requests, `1` to `5` pick Open, Mine, Review requested, Draft or
Merged, ↩ opens the pull request, `c` checks out its branch, `o` opens it
on GitHub, `y` copies its link and `r` reads GitHub again. On a pull
request, `j` / `k` scroll and stop on checks, threads, commits and files,
`[` and `]` change tabs, ↩ opens a check's page, reviews a file or replies
in a thread, ⇧R opens the review, `r` writes a comment or a reply (⌘↩
sends it, Esc keeps the draft), `x` resolves a thread, and `m` goes to the
merge box (← / → choose how). ⌘↩ merges after asking, and the question
takes ⌘↩ too; a plain ↩ never merges.

In a [review](git.md#reviewing), which spreads the panel over the window:

| Keys | Action |
|---|---|
| `n` / `p` | Next / previous file |
| `]` / `[` | Next / previous change |
| `j` / `k` | Next / previous line |
| ← / → | The old or the new side of a split diff |
| `v` | Mark the file viewed, or not viewed |
| `c` | Comment on the line (⌘↩ adds it to your pending review) |
| `r` / `x` | Reply to / resolve the line's thread |
| `d` | Unified / split |
| `t` | Filter files |
| ↩ | Fold or unfold the selected directory |
| `o` | Open the file on GitHub |
| ⌘↩ | Approve (asks first) |
| ⇧⌘↩ | Request changes (asks first) |
| ⌥↩ | Comment (asks first) |
| ⌘⌫ | Discard the pending review (asks first) |
| Esc | Close the review |

A plain ↩ never submits or discards a review.

In [Review](review.md#keys), what your agents found:

| Keys | Action |
|---|---|
| `n` / `p` | Next / previous finding |
| ↩ | Show the finding; over one: open its lines in the editor (also `o`) |
| ⌘[ | From NyX's editor, back to the finding its lines were opened from |
| `]` / `[` | Next / previous place of a finding |
| ← / → | What the previous / next reviewer says of it |
| `b` | Not the same issue as the other reviewer's, or maybe it is |
| `s` | A menu of everything that can be said of a finding |
| `a` / `t` / `v` / `x` | Acknowledged / assigned / resolved / dismissed (again: open) |
| `y` | Verified (again: not checked) |
| Space | Select the row, or not; the keys are then about all selected |
| ⇧F | Ask an agent to fix it, with a draft of [Pilot](pilot.md#a-request-to-repair-findings) |
| `c` | Copy a request to repair it |
| `u` | Use the lines offered for those that moved |
| `d` / `e` | Unified or split / all of its words or the diff |
| ⇧X | Remove the whole review (asks first) |

## In the sidebar

While the [sidebar](sidebar.md#keys-without-the-menu) has the keys and a
row is selected, these act on that row; elsewhere the keys keep their
meaning above.

| Keys | Action |
|---|---|
| F2 | Rename |
| ⌘⌫ | Move to the Trash (asks first) |
| ⌥⌘R | Reveal in the Finder |
| ⌥⌘C / ⇧⌥⌘C | Copy the path / the path from the sidebar's root |
| ⌘N / ⇧⌘N | New file / new folder in the selected folder, or beside the selected file |
| ⌘T | On a folder: a terminal tab there (on a file, a new tab as usual) |

With the menu open, ↩ runs the highlighted item and the keys an item
shows run it.

## Tab groups

The title bar keeps three groups of tabs, each in its own tray, with a
divider between them: terminal **sessions** on the left (a prompt icon and
their count), then **files** (a page icon), then **web pages** (a globe).
The files' tray shows only while the window has a file open, and the web
pages' only while it has a web page tab. Each tray has its own +: a new
terminal tab (as ⌘T) for sessions, the finder (as ⌘P) for files, an empty
page for web pages. The tray holding the active tab has a mint outline.

- A **file** tab is one NyX opened on a file in its editor: from the
  finder, the sidebar, a ⌘-click, or a session restored with a file open.
  It shows the file's type (RB, MD, RS…) and its name. Its first pane
  decides: a shell split beside the editor keeps it a file tab, and once
  the editor's pane is closed it becomes a session.
- A **web page** tab is one whose first pane is a [web pane](browser.md). A
  page opened beside a terminal stays in the terminal's tab. A tab with a
  page an agent drives, of any group, says so after its title: the
  program's name, **Needs you** when it waits for your answer, **You** when
  you took over. A tab with a private page says **Private**.
- Every other tab is a **session**, `nyx edit` typed in a shell included
  (after a restart it comes back as its shell, see
  [editor](editor.md#after-a-restart)).
  Its dot is mint, or orange when the last command in its focused pane
  failed (exit status other than 0); a new command, or one that succeeds,
  turns it mint again.
- A grey dot on a file tab, where its ✕ goes, means unsaved changes in
  NyX's editor. Point at it to close the tab instead.

Sessions always come first, then files, then web pages, in the tab bar and everywhere tabs are
counted: ⌘1–⌘9, ⌘⇧[ and ⌘⇧], `nyx tabs` and `nyx tab`, and the saved
session. A new tab goes after the others of its group. A session saved by an older NyX, its tabs mixed, reopens sorted.

When the trays do not all fit, those without the active tab fold into
chips: a group's icon and count and its last active tab's title. Click it (or a
tray's icon and count) to go back to that group's last tab. If the active
group's tabs still do not fit, they get narrower, then the tray shows the
tabs around the active one and "+N" for the others; click "+N" to go to the
next one left out, or scroll over the tabs (a scroll can take the active
tab out of view; switching tabs, renaming or resizing the window brings it
back). An orange dot on a chip or on "+N" means a tab it hides needs your
answer. The chips lose their titles, and the trays their + and header, as soon
as that shows one more tab; widening the window never shows fewer tabs.
In a very narrow window only the active tab shows, with "+N" for all the
rest; it loses its ✕, then a file's type tag or a page's globe. The buttons on the right go
only after that, from ⌘P on, when even the active tab and "+N" do not fit.

Chips beside those buttons name the keys to remember: **Files** ⌘P opens the
finder, **History** ⇧⌘H the [command history](history.md), **Git** ⇧⌘G the
[Git panel](git.md), **Web** ⇧⌘L hides or shows the tab's
[web pages](browser.md) and **Pilot** ⇧⌘P opens or closes [Pilot](pilot.md); a
click does the same. Each is lit while what it shows
is there; **Web** is dim in a tab with web pages only, where there is nothing to
hide them for. In a narrower window the words go first, down to their first letter,
and the keys stay. Then the chips go where the tabs leave no room for them, Pilot
first, then Web, then Git, then ⇧⌘H: they never make a tab narrower or fold a group.
⌘P stays as long as the buttons, at last without its letter. While the repository
has a [review](review.md) by your agents, a **Review** chip is left of the others;
where there is no room for both, the last of them goes for it. While findings are
open that can be ⌘P too: the chip is then there as long as any of these would be, at
last as **R** alone. The menu button is the last of all to go.

While a program in the window has a run of [browser workers](browser-swarm.md#the-list-of-workers)
open, a **Swarm** chip is there too, beside the buttons. It is the last of the chips to go.
Its dots count: orange those that wait for you, mint those that run, grey those that wait
for their turn, red those that failed. Two bars mean a queue is paused.

Closing the active tab moves to the next tab of its group, or the one
before it when it was the group's last; only a group's last tab moves you
to another group.

## Tab titles

A tab is named after its focused pane: a file tab after its file; a web
page after the page's title, or its site when it has none;
the file being edited in `nyx edit` (with a ● while there are unsaved
changes); otherwise the shell's current directory, its last part only (`~`
for your home, `/` for the root). It follows a `cd` at the next prompt.
While a program the shell runs sets a title (vim, an ssh session), the tab
shows that title until the program ends. With no directory known, the tab
shows any title a program set, or "NyX". The window's own title (Mission
Control, the Window menu) is the active tab's.

To give a tab a name of your own, double-click it or press ⌘⇧R: the title
turns into a field with the text selected. Type the name (up to 64
characters as seen: an emoji or a flag counts as one, and ←/→ and ⌫ move
over it whole), then ↩ to keep it or Esc to leave the tab as it was; clicking
elsewhere, switching tabs or another shortcut (⌘T, ⌘D, ⌘1–⌘9, ⌘W, ⌘Q…,
and over NyX's editor its ⌘S, ⌘W, ⌘F and ⌘G) keeps it too, and the
shortcut runs. ←/→, ⌘←/⌘→ (or Home/End), ⌘A, ⌘⌫ and ⌘V work as in any
text field; ⌘V takes the first line of the clipboard that is not blank. Keep the field empty and press ↩ to go
back to the automatic title. Names are kept with the session.

## Over a preview

While the focused pane shows a [preview](preview.md), ↑ ↓, PageUp PageDown,
Space ⇧Space, Home End and ⌘↑ ⌘↓ scroll it, ⌘C ⌘A copy and select in it,
⌘= ⌘− ⌘0 zoom it instead of changing the font, ⌘R loads the file again,
and Esc or ⌘⇧V go back to the source. No key reaches the editor under it:
⌘F, ⌘V, ⌘S, ⌘Z and typing do nothing. The window and tab shortcuts work as
usual.

## In a web pane

While a [web pane](browser.md) has the focus:

| Keys | Action |
|---|---|
| ⌘L | Edit the address (↩ goes there, Esc leaves it as it was, ⌘C copies it) |
| ⌘R | Load the page again |
| ⌘[ / ⌘] | Back / forward |
| ⌥⌘O | Open the page in your default browser |
| ⌘F | [Search the page](browser.md#find-in-page) |
| ⌘G / ⇧⌘G | Next / previous match, while the search is open (also ↩ / ⇧↩ in its field; Esc closes it) |
| ⌥⌘B | Bookmark the page, or take the bookmark away |
| ⌥⌘U / ⌥⌘I | The page's source / WebKit's inspector |
| ⌥⌘P | [Print](browser.md#printing) the page |
| ⇧⌘↩ | The pane over its whole tab, and back (also Esc); while a prompt is open it answers the prompt, see below |
| ⌘= / ⌘− / ⌘0 | Zoom the page in / out / back to 100% |
| ⌘↩ | Allow once, while a prompt is open |
| ⇧⌘↩ | Always allow this site, while a prompt asks about one |
| ⌘⌫ | Don't allow, while a prompt is open |
| ↩ / Esc | OK / Cancel, while the page shows a [message or question](browser.md#messages-of-a-page); Leave / Stay, when it asks before it is left |

In the lists of history, bookmarks and downloads, ↑ ↓ PageUp PageDown choose, ↩ opens,
⌘⌫ removes and Esc closes; letters filter. While the address is edited, ↑ ↓
choose a suggestion.

Other keys go to the page. The window and tab shortcuts work as usual.

## In the editor

In a pane running `nyx edit` ([editor](editor.md)), ⌘S ⌘Z ⌘⇧Z ⌘C ⌘X ⌘A ⌘F
⌘G ⌘⇧G ⌘L ⌘/ ⌘W, ⌘ and ⌥ with the arrows, ⌘⌫ ⌘⌦ and ⌥⌫ ⌥⌦ go to the editor
instead of NyX, as do ⇧-click and ⇧-drag. ⇧⌘L and ⇧⌘S stay NyX's, and ⌘V still pastes, and the other
shortcuts above keep working.

While a field over the editor has the keys (the search field, the finder,
the history, a tab's name) or the sidebar does, only ⌘S, ⌘W, ⌘F and ⌘G close it and go on
to the editor. ⌘A selects in the field where it can, and ⌘C, ⌘X and ⌘Z do
nothing: they never cut, undo or select in the document behind it.

## In Pilot

While [Pilot](pilot.md) is open and its field has the keys, nothing typed reaches the
pane under it:

| Keys | Action |
|---|---|
| ↩ or ⌘↩ | Show all that is shared; and, once it shows, put it in the agent's prompt. While you speak it waits for the last words first. Pressed again within half a second it does nothing, so a double press inserts nothing unread and sends nothing |
| Esc | The first of these that there is: drop what is being said; close what lies over the panes (all that is shared, or the text of a target); drop the third pick that waits; close Pilot |
| ⇧⌘P | Close Pilot. When something else has the keys: take them back. When the draft is with an agent: begin another |
| Fn held alone | [Speak](voice.md#in-nyx-pilot) into the draft, and with nothing pinned yet point at what is under the pointer first |
| ⇧⌘M | Voice for the draft on or off, hands-free |
| ↑ ↓ / PageUp PageDown | Scroll what is shown of the draft by a line / by 12 |
| ← →, Home End, ⌘← ⌘→, ⌃A ⌃E | Move in the field |
| ⌫ / ⌦ / ⌘⌫ or ⌃U | Delete before / after the caret / to the start |
| ⌘A / ⌘V | Select all of the field / paste into it, as one line |
| ⌘C | Copy what is selected in the field; all of the text, while it shows |

Tab and ⇧↩ do nothing. The other shortcuts work as usual: one that opens a pane, a
search or a page gives that the keys, and in NyX's editor ⌘S, ⌘W, ⌘F and ⌘G go on to
the editor.

A click on A or B opens its text. There ↩ makes a new line, the arrows, ⌘ with them, ⌫,
⌥⌫ and ⌘⌫ do what they do in any text, ⌘A and ⌘V select and paste, and Esc or ⌘↩ closes it.

Once the draft is with an agent, the keys are the pane's again, and Esc with them: the
× in the strip puts the marks away.

## ⌘-click

Hold ⌘ and links under the pointer are underlined, with a pointing hand;
click to open. Web and mail links (OSC 8 hyperlinks first, then URLs in
the text) open in your browser or mail app, or web links in a
[web pane](browser.md) with `links = "nyx"` in the config. Otherwise a path to a file or
directory that exists opens in a new tab: a file in NyX's editor (or the
`[finder] editor`), at its line and column when the text gives them, a
directory as a shell there. A file an editor in a tab of the window has
open already selects that tab instead (the editor does not move to the
line). Recognised:

- `path`, `./x`, `../x`, `~/x`, `/abs/x`, and bare names like `Makefile`
  that exist in the pane's directory
- `path:LINE`, `path:LINE:COL`, with or without a `:` and a message after
  (compilers, rustc's `--> src/main.rs:12:5`), also with the text glued
  to it (`grep -n` and `rg -n`'s `src/a.rs:12:let x`, Ruby's
  `from a.rb:12:in 'm'`): only the path and line are underlined
- `path:text` with no line number (`grep -r`, `git grep` and `rg` without
  `-n`: `src/main.rs:fn main()`) and pytest's `tests/a.py::test_one`: the
  name before the colon, when the whole word is no file
- `path(LINE)` and `path(LINE,COL)` (MSVC, TypeScript), when nothing but
  a `:`, a space or the end follows; `foo(1).txt` is a name
- `File "path", line LINE` (Python tracebacks), `at f (path:LINE:COL)`
  (Node stack frames), `path line LINE` and `path: line LINE` (Perl,
  ShellCheck, bash), `path: (LINE, COL)` (Kotlin), `./path LINE:COL`
  (webpack)
- `file://` URLs (`file:///Users/me/p/Main.kt:12:5`, from Kotlin, Gradle
  and Vitest), as the path they name
- `a/path` and `b/path` of `git diff` headers, without the prefix when
  the path is not there with it. Those, and the names on the lines of a
  diff or of `--stat`, are looked for in the root of their git repository
  too, as git names them from there; other names only in the directory,
  so a `git status` or `rm -v` in a subdirectory never opens a file of the
  same name at the root. A repository at the home directory or above (a
  dotfiles repository in `~`) does not count
- paths in quotes, brackets or backticks, with spaces when quoted or
  escaped (`my\ file.txt`); a trailing `.`, `,`, `:` or `;` is left out

Relative paths are found from the directory the command that printed
them ran in (with the shell integration of `nyx setup`, which marks where
each command's output starts), so a `cargo build` error still opens the
right file after a `cd`; a path typed at a prompt, and any without those
marks, from the pane's current directory. A path the terminal wrapped
onto the next row counts whole, and combining accents (`é` written as `e`
and `´`) are part of it.

Paths are not links while a program that runs things on another machine
or in a container is in the foreground, nor in the output of a command
during which one was: those paths are not on this disk. URLs still are.
Those programs are `ssh` (also run by a script, or through `sshpass`,
`autossh`, `sudo` or `env`), `mosh`, `et`, `telnet`, `nsenter`, `tsh ssh`,
`gcloud compute ssh`, `aws ssm start-session`, `vagrant ssh`, `colima ssh`,
`multipass shell`, `limactl shell`, `lima`, `orb` and `orbctl shell`, and
docker, podman, kubectl, `oc`, `lxc` and `incus` only to run something
inside: `exec`, `attach`, `logs`, `rsh`, a `run` with `-i` or `-t` (and
the same under `compose`). `docker build` or `kubectl apply -f x.yaml`
name local files, which stay links. With the shell integration on the
other machine too, the commands run there are remote as well, until `ssh`
ends.

Whether a path exists is looked up off the main thread, only while ⌘ is
held, and once per line while the pointer stays on it, so a slow network
volume never holds up the window. Paths on volumes that are not local
are not looked up at all, also through a symbolic link (`~/nas` linking
to `/Volumes/share`), and a volume where a lookup has not answered for 3
seconds is left alone until it does; on the system's own volume, where
your files are, only the path that hung is. A ⌘-click before the answer
is in opens the path if the answer comes within 0.3 s, on the row clicked
even when output scrolls the text meanwhile; a ⌘ double-click opens it
once. Without ⌘ nothing changes: dragging selects and programs
that use the mouse get it, as before; ⌘-click works in them too, and they
never get the ⌘-click itself.

---

[Back to the README](../README.md)
