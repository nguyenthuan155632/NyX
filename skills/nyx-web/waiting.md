# When the page needs a moment, scrolling, examples

Read [SKILL.md](SKILL.md) first: the rules there hold here too.

## When the page needs a moment

A command answers when what it started is done: the loads a click began and
what they led to, or the page it opened. It does not wait until the whole page
is silent. `--read` reads only then, so most steps need no wait after them.
`ok` for a click means it was clicked, not that its result is there. Read the
`note` lines, which say when there is more to it:

- `note  not settled after 5.0 s: 1 load this click started is open (GET
  /api/search…)`: the result is on its way. Wait for it as below.
- `note  nothing on the page changed yet, and this click started no load`: the
  page does it after a pause, or the click did nothing. `read` before you click
  again.
- `note  nothing else on the page changed yet`, after `type` with `--read`: no
  suggestions came so far. Use `--until-text` before the reference if you expect some.
- `note  the step itself was done`, after `timed-out`: do not do it again.

When you know what should appear or go, put it in the command with
`--until-text` or `--until-gone`. Use `wait` only when you could not say it
before:

- you know it now: `nyx web wait --text "3 results"`;
- the page shows a spinner's text or "Loading…": `nyx web wait --gone "Loading…"`;
- you do not know: `nyx web wait --quiet` waits for all of the page. It is slow,
  and a page with a clock, or one that always asks for news, never is quiet:
  prefer the other two when you can.

`read` again after that. Never `sleep` in the shell instead: these end as soon as it
is so. TEXT is matched as `read` prints it, capitals included; keep it short,
and leave out references such as `[e14 …]`. On `timed-out`, `read` and decide
from what is there: do not just wait again. Text that was there before the
action ends the wait at once, so take something new.

A click, a key or typing waits up to 2 seconds until its element can be used.
`error  e14 is covered by e30 “Accept”` means that nothing was done: deal with
what is in the way, such as a banner, then try again. The same for `is disabled`,
`is hidden now`, `keeps moving` and `something came over e14 when the mouse did`: a
menu that opens under the mouse, for one. `read` shows what is there now.

## Going down a page

- To go down a page, use `scroll`, not PageDown again and again:
  `nyx web scroll 3 --read`. `note  at the bottom` says there is no more so
  far. `note  not settled` says more may be on its way: `scroll` again, in a call
  of its own. Some feeds ask for more only after a pause: before
  you take the bottom for the end, `scroll` once more too.
  For a list or a box that scrolls by itself, name anything in it: `scroll 2 e30`.
  `read` gives the whole page, also what is out of view: scroll only for pages
  that load more as you go, or before a `shot`.

## A pane with the person's own page

If you are given a pane that already shows the person's own page, you see
nothing of it until a page you opened has loaded. `back` stops at the first
page you opened.

## Examples

Read documentation:

```sh
nyx web open docs.rs/wgpu
nyx web click e23
nyx web read
```

Check a local app and send a form:

```sh
nyx web open localhost:3000/login
nyx web type e4 "test@example.com"
nyx web type e5 "the seed password"   # needs-permission p1: wait for it
nyx web wait p1 --timeout 120
nyx web click e6                      # needs-permission p2: submit form
nyx web wait p2 --timeout 120
nyx web read
```

Press a button that shows its result only after a pause, on the same page:

```sh
nyx web click e7 --until-text "Loaded result" --read
```

Search with a field that has no button:

```sh
nyx web type e2 "present modes"
nyx web press Return e2               # needs-permission p1: submit form
nyx web wait p1 --timeout 120
```
