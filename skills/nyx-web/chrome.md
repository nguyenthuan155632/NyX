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
- An alert, confirm or prompt of the page is dismissed, which means Cancel. A
  `note` says what it said. When it needs a yes, ask the person to take over.
- Logins there are those of NyX's Chrome profile, and stay for the next time.
  When a site wants a login, ask the person to take over and sign in, then
  `nyx web wait`. Do not suggest accounts of value: that profile has no more
  protection than any file of theirs.
- `error  Chrome is not installed` or `another NyX uses the Chrome profile`: tell
  the person. Do not go on in WebKit by yourself: it has other logins.

Clicks, keys and typing are real ones in Chrome. When a page takes no notice of
them in WebKit, say so, and that it may work in Chrome.

All other commands and replies are the same in both.
