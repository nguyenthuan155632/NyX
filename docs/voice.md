# Voice typing

Hold Fn (the 🌐 key), speak, and let go: what you said is typed into the
terminal pane that has the keys, as a paste would be. It works at a shell
prompt and in programs such as Claude Code and Codex.

| Keys | Action |
|---|---|
| Fn held alone | Talk while you hold it; the words are typed as you say them |
| ⇧⌘M | Hands-free: turn voice on, and again to turn it off |

Voice starts once Fn has been down alone for a quarter of a second, so wait
for `● Listening` before the first word. Fn with another key (an arrow, ⌫, an
F-key) does what it always did: if voice had started, it stops and types
nothing. While voice is on with ⇧⌘M, Fn does nothing special.
**Turn voice typing on** in the menu is the same as ⇧⌘M.

**Set the 🌐 key to "Do Nothing".** macOS has an action of its own for this key
pressed alone: it changes the input source, shows Emoji & Symbols or starts
dictation. NyX cannot hold that back, so it may happen too when you let go.
Turn it off in System Settings > Keyboard > "Press 🌐 key to", or use ⇧⌘M. On a
keyboard without an Fn key, use ⇧⌘M.

NyX looks at Fn only while it is the app in front. If its window loses the
keys while you hold Fn, that counts as letting go.

After you let go, the words take a moment to come; after ⇧⌘M it is about a
second, or up to three when you had said nothing more. You need not wait for
them: hold Fn or press ⇧⌘M again, and voice listens at once. Words are typed
in the order you said them; only when the ones before take longer than five
seconds do the next ones stop waiting.

Voice is always off when NyX starts, and closing the last window or quitting
turns it off.

## What the status bar shows

- `Voice…` while it starts, and while the last words are on their way.
- `● Listening` while it hears you. In a terminal the bar shows no more: the
  words are typed at the prompt as you say them. They can still change, so
  NyX deletes and types again what the service hears otherwise, until you let
  go of Fn or, after ⇧⌘M, pause for a moment. A spoken command is typed like
  any word, and taken away again before it acts.
- When the words go into a field of NyX (the finder, a search, a tab's name),
  the bar shows them after `● Listening`, and they are typed when the piece
  ends.
- When voice stops by itself, the reason, for six seconds: no key, no access
  to the microphone, no connection, an error of the service, or nothing said
  for a while.

## Spoken commands

Say one of these alone: in one hold of Fn, or with a pause before and after
it:

| Say | What it does |
|---|---|
| "gửi", "gửi đi", "gởi", "gởi đi", "send", "enter" | Presses Return |
| "xoá", "xoá hết", "clear" | Clears the line (Ctrl-U) |
| "tắt mic", "tắt micro", "stop listening" | Turns voice off |

In a longer sentence these words are typed like any others. Voice never
presses Return by itself: read what it typed, then say "send" or press ↩.

"Send" and "clear" are for the pane you said them to: the one that had the
keys as you let go of Fn, or, after ⇧⌘M, as you began to say it. When another
one has them by then, or it or the words before it took longer than five
seconds or were lost, NyX drops the command and the status bar says so.

A question of NyX's, such as before it closes a pane where something runs,
turns voice off.

## Language

The button at the right end of the status bar, such as `Voice VI`, shows the
language voice expects. Click it to choose: Auto (found out from what you
say), Tiếng Việt, English, 日本語, 中文, 한국어, Français, Deutsch, Español,
Português or Русский. Naming the language you speak helps with short phrases.

The choice counts from the next time voice starts. Voice that is on with ⇧⌘M
starts again with it at once, and the words from before are still typed. It
is saved as `language` in the config, which takes other codes too.

## Where the words go

They go to what has the keys when they arrive, not to where you turned voice
on:

- A terminal pane, also with an editor in it: typed as a paste, with a space
  after each piece.
- A text field of NyX (the finder, the command history, the search field, a
  tab's name, a name in the sidebar, a field of the Git panel): added to its
  text. Of the spoken commands only the one that turns voice off works there.
- A web page or its address, a preview, or a list: nowhere. The words are
  dropped, and the status bar says that voice types into a terminal. The same
  happens while another app is in front. If you hold Fn there, NyX does
  not listen, and says so when you let go.
- The draft of [NyX Pilot](pilot.md), while Pilot is open and has the keys: see below.

A word that an input method is still composing in the terminal is typed first.

## In NyX Pilot

While [Pilot](pilot.md) (⇧⌘P) is open and its field has the keys, what you say goes into
its draft, where the caret is, and nowhere else. No terminal, page or other
field gets any of it.

What you said before Pilot took the keys was not for the draft. Its last words
still go where they were going: to the terminal you said them to, or to the
field of the Git panel or the search field if that had the keys. They are
dropped when that is not there any more, and once a draft went in the prompt of
that same terminal, so that nothing is added to it or sends it.

- **Fn.** Hold it, or hold the `Hold Fn` button in the strip, speak, and let
  go. When nothing is pinned yet and the pointer is over something that a click
  would pick (text, a line of a file or a diff, an element of a page), that becomes
  target A as voice starts, without a click. What is pinned already stays as it is.
  Over anything else, NyX only listens.
- **⇧⌘M** turns voice on for the draft, hands-free, and off again. It pins
  nothing. If hands-free voice was on for a terminal as Pilot opened, it goes
  on for the draft: the terminal still gets the end of what you were saying
  until then, and no more.
- **What you see.** The strip shows `● Listening`, or `Voice…` while voice
  starts or the last words are on their way. The words show in the field,
  underlined for as long as they can still change. You can type meanwhile:
  words that come late go where the caret was as you said them, before what you
  typed since.
- **Cancel.** Esc, or the × beside `● Listening`, turns the microphone off and
  drops what is being said, also what of it would come later. The draft stays,
  with the words that were final. The next Esc does what it does without voice:
  it drops a third pick that waits, or closes Pilot.
- **Spoken commands** are words like any others here: "gửi", "send", "enter"
  and "clear" are written into the draft, and neither send nor clear anything.
  Only "tắt mic" and "stop listening" still act: they turn voice off.
- **↩** while you speak turns the microphone off and waits for the last words.
  Then it shows all of the draft, as it does without voice. Only another ↩, or
  a click, inserts it.

The microphone goes off when the window loses the focus, when a menu or
something else gets the keys, when Pilot closes or its draft goes to an agent,
and when a pane it is about closes. While something else in the window has the
keys, and once the draft is with an agent, voice works as it does without
Pilot.

Only the sound goes to ElevenLabs. The draft and the text you pinned are not
sent there. Without a microphone, a key or a connection the strip says so once,
and you can go on typing.

## The key

Speech becomes text at [ElevenLabs](https://elevenlabs.io), with your own
key. Put it in your shell's startup file:

```sh
export ELEVENLABS_API_KEY="..."
```

The key needs the **Speech to Text** permission. An app opened from the Dock
does not get what your shell exports, so NyX asks your login shell for the
variable the first time you turn voice on. That can take a moment.

## Sound, privacy and cost

While voice is on, the sound of your microphone goes to ElevenLabs, and
nowhere else. While it is off, NyX does not listen. NyX writes neither the
key nor what you said to a log or a file. What is typed into a shell is in
that shell's history once you run it, as with anything you type.

ElevenLabs bills by the second, silence included. That is why voice turns
itself off after 60 seconds without words.

## Settings

In `~/.config/nyx/config.toml`:

```toml
[voice]
language = "vi"            # unset or "": found out from what you say
model = "scribe_v3_live"   # or "scribe_v2_realtime"
pause = 0.8                # seconds of silence that end a piece, 0.3 - 3.0
idle = 60                  # seconds without words until voice turns off, 5 - 3600
```

`pause` counts for ⇧⌘M only; with Fn, letting go ends the piece. A longer one
lets you think in the middle of a sentence; a shorter one
types sooner. See [Configuration](configuration.md).

## Limits

- It needs a network connection.
- The first time you hold Fn, the question about the microphone takes the keys,
  and that ends the hold. Allow it, then hold Fn again.
- macOS asks for access to the microphone the first time, and again after a
  new build of NyX is installed. If you said no, turn it on in System
  Settings > Privacy & Security > Microphone.

---

[Back to the README](../README.md)
