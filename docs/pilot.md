# Pilot

Point at something in a pane, say what you want to know or have done about it,
and give both to the Claude Code or Codex that runs in one of your terminals.
What you point at can be text in a terminal, lines in NyX's
[editor](editor.md#pointing-at-lines), lines of a diff in the
[Git panel](git.md#pointing-at-lines-of-a-diff) or an element of a
[web page](browser.md#pointing-at-elements). You read all that goes before it
goes, you press Return in the agent's own prompt, and the agent can then point
back at the same places as it explains.

## Try it

Two minutes, with a made-up test. Start `claude` or `codex` in one pane, split
(⌘D), and paste this in the other:

```sh
printf '%s\n' 'running 2 tests' 'test one_day_later ... FAILED' '' 'one_day_later: expected 1 Feb, got 32 Jan' '' '1 passed; 1 failed'
```

1. Press ⇧⌘P. Pilot's strip takes the place of the status bar.
2. Click the line `one_day_later: expected 1 Feb, got 32 Jan` in the output. It
   gets an outline and is called A.
3. Type `Why does this test fail?` and press ↩. All that goes is shown:

   ```text
   Why does this test fail?

   Target A · terminal · one_day_later: expected … got 32 Jan
   > one_day_later: expected 1 Feb, got 32 Jan
   To highlight A while explaining, run nyx pilot point p_4k9v0c2m7x1qhd3t "short label"
   ```

   The letters after `p_` are other ones each time.
4. Press ↩ again. The text is in the agent's prompt, and nothing is sent yet. Go
   to that pane and press ↩ there.

If the agent does what the last line says, it runs something like

```sh
nyx pilot point p_4k9v0c2m7x1qhd3t "January has 31 days"
```

and the line gets an outline in the agent's colour, with its name and those
words. The × in the strip puts all of it away.

## Opening it

⇧⌘P, the **Pilot** ⇧⌘P chip in the title bar, or **Point and ask with Pilot** in
the menu opens Pilot in the window. The strip has the text field, and what you type
goes there. The finder, the history, the list of
[browser workers](browser-swarm.md#the-list-of-workers), a menu and the glass controls
close, as the panes are what you point at.

While it is open, a click in a pane picks what is under the pointer, which has an
outline, and does nothing else: the program there, the editor, git and the page
are told nothing of it. The wheel scrolls as ever, and you can change tabs and
pin something in each. A click in the sidebar or the Git panel gives that the
keys, and ⇧⌘P or a click in the strip's field takes them back.

⇧⌘P closes Pilot when its field has the keys, and Esc does when there is nothing else to
go back from. The draft is gone then. Once a draft is with an agent, ⇧⌘P begins another
one. While it is [on its way there](#giving-it-to-an-agent) closing only hides it: it is
back once it arrived, as the agent can point at what is in it, and else NyX says why it
did not arrive and ⇧⌘P has it again. The chip is lit while Pilot is open in the window,
and a click on it then always closes it. In a narrow window it is the first chip to go:
the keys and the menu are always there.

⇧⌘P is NyX's everywhere, also in a web page, unless that has the whole screen. An
app in a page that has a use of its own for it, as some editors do for their list of
commands, does not get it: use that app's menu or its other keys.

## Pointing

The first thing you click is A, the second is B. In the strip each has a chip
with its letter and what it is called.

- A third asks `Replace which?`: click A or B to put it in that place, or press
  Esc to drop it.
- The × on a chip takes that one out. The other keeps its letter.
- A chip under the pointer shows what is shared of it, word for word.
- A click on a chip opens that text, for you to take out or change what you
  like. Of something with no text to share, such as a field of a page, it opens the
  name. Esc or ⌘↩ closes it, and `As picked` brings back what was there. The outline
  stays where it was.

| Click on | What is taken | What it is called |
|---|---|---|
| Text in a terminal | The selection when the pointer is in it, else the line, whole when it wraps | Its first and last words |
| NyX's editor | The selection when the pointer is in it, else the line, saved or not | `src/login.rs:41-43 · unsaved` |
| A diff in the Git panel | The line, or the range you chose in a review, with the lines around it | `src/login.rs · new 41-43 · unstaged` |
| A web page | The element, or text you selected before when you click that | `button “Sign in” · https://app.example` |

The ± on the chip of a line in a terminal adds the lines around it, two before and
four after, and takes them off again.

What you picked is shared as it was then. The outline follows it as things scroll
and move, and is hidden while it is out of view. When it is really gone (the line
was edited, the diff changed, the page was loaded again, or it uses the element for
something else now) the chip says `gone`. The
text can still be shared. Nothing else is ever taken for it.

## A request to repair findings

In a [review by your agents](review.md#asking-an-agent), ⇧F or **Fix…** puts a
request to repair the finding, or the ones selected, into the draft. Pilot opens if
it was closed. The strip has a chip for it, **Fix**, before A and B:

- it takes no place from A and B, and what you typed stays;
- a click on it opens the text, for you to read and change. Esc or ⌘↩ closes it, and
  `As made` brings back what the review makes of the findings as they are now;
- the × takes it out;
- there is one at a time. Asking for other findings puts theirs in its place; asking
  for the same ones again keeps what you changed.

When a finding changes while you write, by its lines, its status or what is said of it,
the text is made again and you see it again before it goes. Once you changed the text it
is yours and stays as it is. A review that is removed, or that the Git panel does not
show, changes nothing in it. It goes to an agent as everything here does, when you
insert it and press Return there.

## Saying what you want

Type it, or [say it](voice.md#in-nyx-pilot): hold Fn, or turn hands-free voice on
with ⇧⌘M. With nothing pinned yet, holding Fn also picks what is under the
pointer, so you can point, hold Fn and ask. The instruction is one line of at most
2,000 characters; line breaks you paste become spaces.

You need not write anything: a target alone can go too, and so can words alone.

## What is shared

↩, or `Insert…`, shows the whole text over the panes, exactly as the agent will
get it, and nothing goes that is not in it:

```text
Make A look like B, and keep what it does.

Target A · web · button “Save draft” · https://app.example
> Save draft
Computed styles:
> size: 160px × 40px
> padding: 4px 8px
> border: 1px solid rgb(200, 0, 0)
> border-radius: 4px
> color: rgb(0, 0, 0)
> background: rgb(255, 255, 255)
> font-size: 14px
> font-weight: 400
To highlight A while explaining, run nyx pilot point p_4k9v0c2m7x1qhd3t "short label"

Target B · web · button “Publish” · https://app.example
> Publish
Computed styles:
> size: 180px × 44px
> padding: 8px 16px
> border: none
> border-radius: 12px
> color: rgb(255, 255, 255)
> background: rgb(20, 90, 200)
> font-size: 16px
> font-weight: 700
To highlight B while explaining, run nyx pilot point p_8w3n5r0z6bjf2csy "short label"
```

First what you wrote, then the request to repair findings if there is one, then
each target: its letter, the kind of place, what it is
called, its text after `> `, and how the agent can point at it. Styles come only
when both targets are elements of a page, to tell them apart. ↑ ↓ and ⇞ ⇟ scroll it.
Esc goes back to the draft, and after any change you see it again before it goes.

When you press ↩ while what you picked or said is still on its way, the text shows as
soon as all of it is there. Whatever you type or pick meanwhile takes that ↩ back.

## Giving it to an agent

The strip says which agent it is for: `→ Claude · api`, after the tab's name or the
folder it works in. NyX finds the `claude` and `codex` that run in the panes of all
your windows. One that is in another window says so, here and over the text you check
before it goes: `→ Claude · window 2 · api`. The window you are in is 1, and the others
follow from front to back, as `nyx tabs` lists them.

- An agent whose own output you point at is taken, or the one that drives the page. For
  the page of a [browser worker](browser-swarm.md#pointing-at-the-page-of-a-worker) that is
  the agent that planned its run. Otherwise the only one that runs is, and with several of
  them you are asked. A click on the name chooses another.
- ↩ or `Insert ↩` in the review puts the text in that agent's prompt as one paste,
  whichever pane has the focus. NyX never presses Return there: **you send it**, in
  the agent's own prompt, where you can still change it.
- `Copy`, or ⌘C in the review, puts it on the clipboard as plain text instead,
  for any other program. It has no references then, as nobody could use them.

Right before it is inserted NyX looks again. When the agent ended, another program
runs there now, it has an editor or a pager open, it is just starting a program that
could be one, it has not read yet what was typed there before, or it would take pasted
lines for typed ones, nothing is written, the review says why, and the draft is kept.
What is starting can be told a moment later: press ↩ again.

It goes on looking until the agent has read all of it, which takes a moment, and
nothing of the draft can be changed meanwhile. When the agent ends in the middle, or
turns pasted text off as it leaves, or an editor opens there, or nothing is read for two
seconds, at first or in the middle, NyX takes back what was not read: the shell behind it
does not get the rest as commands. The review says why, and the draft is kept. An agent
that has a part of it by then is told that the pasted text ends there as soon as it takes
such text again, so what you type next is not taken for more of it. The review says that
a part is in its prompt already: take that out there before you try again.

What you typed in the agent's pane after the draft, before NyX took it back, goes with it.
A ↩ among that would send the part that was read, or what was in the prompt before. Type
it again once you know what became of the draft.

## How the agent points back

Under each target the text names a reference and a command. The agent that got it
can run

```sh
nyx pilot point p_4k9v0c2m7x1qhd3t "The request was unauthorized"
nyx pilot clear p_4k9v0c2m7x1qhd3t
```

The first puts an outline around that target in the agent's colour, with its
pointer, its name and the words beside it; the second takes it away. They are only
drawn: your clicks and keys go through as if they were not there. With *Reduce
motion* on in macOS the pointer does not glide from one to the other.

**A reference lets the agent** put one line of at most 80 characters on that one
target, change it, and take it away.

**It does not let it** read anything, not even the text of the target; type, click,
scroll, open or run anything; move the focus; or do any of `nyx web`, which asks you
as before. It works for nobody else: NyX asks the system which process sent the
command, and only one that runs in the pane that got the request is answered.

**It ends**

- when you close Pilot, or begin another request;
- when the agent ends or its pane closes, or another request goes to it;
- when its target is gone;
- 30 minutes after it was given. Marks that are there by then stay to be read until
  you close Pilot; in all the other cases they go.

The command, its answers and its limits are in
[command-line.md](command-line.md#pilot).

## What stays private

- **Nothing goes by itself.** Pointing sends nothing. The text goes to the agent
  you see named, when you insert it, or to the clipboard when you copy it. From
  there it is the agent's, which sends it where it sends your prompts.
- **In memory only.** Drafts, targets and marks are not saved with the session and
  not written to a log. They are gone when you close Pilot or quit.
- **Never shared:** what is in a field of a page (a field has its name only), a
  password, a value that is hidden or drawn as dots, and all of a private page but
  that you pointed at a part of it. The text says `[not shared: a password field]`
  and the like in its place. Of a page's address only the site is named. Text that
  a terminal was told to conceal is `[hidden]`.
- **Nothing that you cannot see.** Of a page, text that is folded away, that has no size
  or no colour, or that is off an edge where nobody can scroll to, is left out. Text in
  the colour of what is behind it is not told from other text: you see it before it
  goes. Text can have characters between its letters that show nothing, and a page can
  write whole sentences to an agent with them. They are taken out, and the text says so:
  `[left out: 53 characters that show nothing]`. Those that a script or an emoji is
  written with stay where they do that, such as in Persian, in Hindi and in 👩‍💻.
- **No pictures** are taken of anything.
- **Bounds.** Of one target at most 6,000 characters and 60 lines go; a terminal
  gives at most 40 rows, a page the first 1,000 characters of an element. A range of
  a diff has at most 40 lines or 5,000 characters, and a request to repair findings
  32 KB. What was left out is said:
  `[part of a longer text]`, or how many more characters there are.
- **Only sound goes to the speech service** when you dictate: not the draft, and
  nothing you pinned.

What you point at can still have a secret in it that NyX knows nothing of, such as
a token in a log. The review is there for you to see it, and a click on the chip to
take it out. What you take out of the text of an element is not said in its name either.

## Limits

- An editor that was open before NyX was updated does not say which lines it shows:
  close the file and open it again. The same goes for `nyx edit` on another machine,
  over ssh.
- In other editors and programs that draw the whole screen you point at rows as they
  are on it, not at lines of a file.
- NyX sees an agent only as the program that runs in the pane itself: one inside tmux
  or over ssh is not found. `Copy` works for these.
- An agent that runs commands apart from its terminal (detached, or by a service), or
  in a sandbox that does not let it open a Unix socket, cannot point back.
- A page of another site inside a page, a canvas, a PDF and a part that a page keeps
  closed to scripts cannot be looked into. The preview of a file cannot be pointed at.
- While a click picks, the buttons inside a diff do nothing.
- An editor or a pager that the agent opened is known by its name: `vim`, `emacsclient`,
  `kak`, `less` and some sixty others, also as `nvim-0.10` or `vim.basic`. One of another
  name, or one inside tmux or a script, is not known, and could get the draft. Look at
  the pane first when the agent has something else open.
- A shell can be faster than NyX in the instant its agent ends. It can then get the
  beginning of one line of the draft, never a whole one, so it runs nothing of it: look
  at its command line before you press Return there.
- Whether an agent points back is up to it. NyX only tells it how.
- NyX's own tests go this whole way with real terminals, pages and repositories, but
  with a stand-in for the agent and without a window. How the shown versions of Claude
  Code and Codex take the text is not part of them.

---

[Back to the README](../README.md)
