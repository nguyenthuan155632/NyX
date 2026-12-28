# WebKit or Chrome

Read [SKILL.md](SKILL.md) first: the rules there hold here too.

```sh
nyx web open --chrome URL   # the same in Chrome; --webkit for WebKit
```

The page is shown by WebKit or by Chrome; `open` and `status` say which in a
`note`. A plain `open` stays in the pane you have, or takes the engine the
person has set. After a restart of NyX you have no pane: `open` takes the page that
is there only if it is of that engine, and else makes a new pane. Name the engine only when they ask for it, or when the page
needs it: `open` with the other one makes a new pane.

In Chrome the person is asked nothing, so you never get `needs-permission`:

- Before what cannot be undone or matters to others (buying, deleting,
  sending, publishing), ask them yourself, unless it is what they told you
  to do. Type only passwords they gave you for that site.
- A download or a request for a file counts only when your own command caused
  it. What the page starts by itself is refused, with a `note`.
- An alert, confirm or prompt of the page is answered Cancel, unless the step
  itself says otherwise: see below.
- Logins there are those of NyX's Chrome profile, and stay for the next time.
  When a site wants a login, ask the person to take over and sign in, then
  `nyx web wait`. Do not suggest accounts of value: that profile has no more
  protection than any file of theirs.
- `error  Chrome is not installed` or `another NyX uses the Chrome profile`: tell
  the person. Do not go on in WebKit by yourself: it has other logins.

## When the page asks “Are you sure?”

```sh
nyx web click e5 --accept-dialog "Delete order 4"  # OK, if the message has these words
nyx web click e5 --accept-dialog                   # OK to whatever this step opens
nyx web click e5 --dialog-answer "Anna"            # enter this in a prompt, and OK
```

They go with `click`, `press` and `type`, also in a `batch` or a flow, after the
element (and after the text of `type`), and hold for that one step.

- Use `--accept-dialog` only when the person told you to do that action. Before
  buying, deleting, sending or publishing ask them first, as ever.
- Give the words, so that a question you did not expect is not accepted. Any other
  is cancelled: `error  the page asked “Sure?”, which does not have “Other” in it; cancelled`.
- `--dialog-answer` alone answers prompts only; a confirm still needs
  `--accept-dialog`. That one alone leaves a prompt its default text.
- The reply says what became of it: `note  the page asked “…”; answered OK` or
  `…; cancelled`, and `note  the page said “…”` for an alert.
- `ok` with `cancelled` in the `note`: the click was made, but what the page asked
  about was not done. Say so. Do it again with the option only if the person asked for
  that action.
- “Leave this page?” is not covered.
- In WebKit the person answers, and `--accept-dialog` ends with `error`.

Clicks, keys and typing are real ones in Chrome. When a page takes no notice of
them in WebKit, say so, and that it may work in Chrome.

All other commands and replies are the same in both.
