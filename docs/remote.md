# The remote

NyX for Android is a remote for the NyX on your Mac. It shows the windows, their
tabs and what each pane is doing, opens a tab, and answers an agent that waits
for you. It reaches the Mac through [Tailscale](https://tailscale.com), which has to be
on at both ends, at home too, with MagicDNS. There is no account and no server of ours.

Both ends are in `crates/nyx-remote`. NyX runs the `Server` and is its `Host`,
the part that knows the panes. The phone calls `pair` once, keeps what it gets,
and opens a `Session` with it from then on. The crate has threads and no async
runtime, and is the same code on macOS and Android.

- [On the Mac](#on-the-mac)
- [The way through Tailscale](#the-way-through-tailscale)
- [The rules](#the-rules)
- [Pairing](#pairing)
- [Wire format](#wire-format)
- [Messages](#messages)
- [The terminals](#the-terminals)
- [The conversations of the agents](#the-conversations-of-the-agents)
- [Pictures and files from a phone](#pictures-and-files-from-a-phone)
- [The repositories](#the-repositories)
- [The reviews](#the-reviews)
- [Looking at the Mac](#looking-at-the-mac)
- [Limits and times](#limits-and-times)
- [Where the paired phones are stored](#where-the-paired-phones-are-stored)
- [How NyX uses it](#how-nyx-uses-it)
- [Where to change what](#where-to-change-what)

## On the Mac

**Phone** in the title bar (⇧⌘I, also in the menu) opens the panel that pairs a
phone. It shows the code in large letters with the time it is still good for, and
a QR code that says the same and where this Mac is. Turn on Tailscale on the phone,
and type or scan it there.
A phone can pair only while the panel is open in one of the windows, or while
`nyx remote pair` waits.

The first time you open it turns the remote on, and NyX remembers that: until then
nothing listens. **Turn off** in the panel closes the port and every connection,
and stays that way until you turn it on again.

Under the code is the address of this Mac, for a phone that cannot scan, and **Copy link**
(⌘C): the link of the QR code, to send to the phone with any messenger. It pairs a phone for
as long as the code is good.

Below are the phones that are paired: a green dot for one that is
connected, else when it was last here. **Remove** asks once, in the row, and then
cuts the phone off at once; it has to pair again. ↑ ↓ go through the phones, ⌘⌫ asks
to remove the lit one, ↩ removes it and Esc keeps it. Esc closes the panel.
"Has not connected yet" is one that was given its key and did not come with it. It may never have
got it: after ten minutes it is not paired any more.

After too many wrong codes the panel says for how long pairing is paused, and shows no code
until then. `nyx remote pair` ends with the same words.

At the bottom is the agent in the pane with the focus, if there is one. **Keep on the Mac**
keeps that pane from the phones, with its terminal and all that the agent says and asks, and
**Let phones see it** undoes that: see
[what leaves the Mac](agents.md#what-leaves-the-mac).

Under it are two switches for what a phone may [look at](#looking-at-the-mac):

- **Let phones see NyX's pages and windows** is on until you turn it off.
- **Let phones see the whole screen** is off until you turn it on, as a screen can have anything
  on it. macOS has to allow it too: the first time a phone asks, NyX has macOS ask you, and never
  again. Later you allow it in System Settings › Privacy & Security › Screen & System Audio
  Recording. A NyX that you built and installed anew may have to be allowed again there.

The last switch, **Let phones send pictures and files**, is on until you turn it off. It is for what a phone
[sends to an agent or a terminal](#pictures-and-files-from-a-phone). When one came, the panel and the status bar say so,
as in "Pixel 9 sent a picture to claude · 2.0 MB", the panel for ten minutes.

A phone that looks at something comes first in the list and says so, as in
"Is looking at a window of NyX", also for a few seconds after it took one picture.
A low window leaves the switches out. They are in the config too.

When the remote cannot be on, the panel says why:

- The port is taken. NyX does not take another by itself, as your phones would not
  find it: set `port` under `[remote]`, or quit the other program: NyX tries again every
  half a minute.
- The file with the paired phones cannot be read. NyX leaves it as it is, and looks
  again every half a minute.
- Another NyX runs. Only the one that has the session has the phones.
- Tailscale is not there, or not on. NyX sees by itself when it is: within half a minute, or
  a few seconds while the panel is open.
- Tailscale passes the port on to something else already. NyX leaves that as it is: set
  another `port`.

```toml
[remote]
enabled = true    # written when you open the panel first, or turn it on or off there
port = 47600
show_pages = true      # the switches
show_screen = false
take_pictures = true   # and files
```

`nyx remote` does the same from a terminal: see
[the command line](command-line.md#phones).

### What a phone is told

The windows are in the order of their numbers, which stay the same while they are
open. Of a tab it is the title, the folder and the branch of the pane that has
the focus, and how the panes share its room. Of a pane:

| What is in it | Name | State |
| --- | --- | --- |
| A shell at its prompt | `shell` | Idle |
| A command | The program that has the terminal, such as `cargo` | Running |
| A command that ended | The same, or `shell` for one that was too short to be seen | Finished with how long it took, or Failed with its exit code |
| Claude Code or Codex | `claude` or `codex` | Working while it has the terminal |
| A file in an editor | The name of the file | Idle |
| A web page | Its title | Idle |
| A private web page | `Private`, and nothing else of it leaves NyX | Idle |
| A pane that is [kept on the Mac](agents.md#what-leaves-the-mac) | `claude` or `codex`, else `shell` or `command`, with "Kept on the Mac" | As it is |

How a command ended is told until the next one starts there or you go to the pane:
it gets the focus, or its window does. One that ends in the pane you are in is told
too, as you may have left the Mac. NyX knows how a command ended when the shell says
so, which [`nyx setup zsh`](status-bar.md) has it do. Without that a pane goes from
Running to Idle.

With the hooks of [`nyx setup`](agents.md#setting-it-up) an agent is Working, Waiting with
what it asks, Finished or Idle, and the phone reads its
[conversation](#the-conversations-of-the-agents). Without them NyX sees less of it, and no
question.

### What a phone can do

- **Open a tab** in one of the windows, in the folder of its active tab.
- **Start a session** in a new tab: a shell, Claude Code or Codex, in a folder that is open in a pane
  or has the repository of one, or in one of its [folders with projects](#folders-with-projects), with a model, an effort, a mode and a first prompt if the person wants them.
  It chooses from what the Mac offers: see [A new session](#a-new-session).
- **See how much of their limits** Claude Code and Codex have used, and when they begin anew: see [Usage](#usage).
- **Name the folders with your projects**, such as `~/workspaces`, and take out again those that a phone named.
- **Name a tab**, or have it make its title again, and **close a tab** with all its panes.
- **Answer.** The text is typed in the pane, and then Return is pressed. For Claude
  Code and Codex it goes the way a draft of [Pilot](pilot.md) does: as one pasted text,
  to that program and no other, and Return only once it was read. When the agent has
  ended, has an editor open or does not take pasted text, nothing is typed and the phone
  is told why. For a shell, or another program that runs in it, text and Return go in one piece.
  Control characters and those that nobody sees are taken out before anything is looked at.
- **Answer what an agent asks.** Allow, deny, choose, or say something else. Claude Code gets
  that through its hook, Codex as a key; see [Agents in a pane](agents.md#in-nyx). What is not
  asked any more is refused.
- A web page, a preview, an editor and a pane whose program has ended take no answer.
- **Use a terminal.** The phone shows the screen of a pane as it is on the Mac, wherever
  you have scrolled to there, with the pictures in it, and reads the lines above it. It types, pastes and presses
  keys: Alt is Option with `option_as_alt` on. An editor takes those too. A web page and a
  preview have no terminal to show.
- The pane keeps the size it has on the Mac: a phone that asks for another one is told so.
- **Read a repository and commit.** The repositories are those of the folders of your tabs.
  The phone shows what is staged and what is not, with the lines, stages files, takes them
  back and commits, with the hooks and as the Git user of this Mac. When git or a hook does
  not commit, it shows all that they printed.
- **Have an agent write the commit message, or mend a commit** that was refused. That is an
  agent in a pane whose folder is in the repository, and that has nothing to do. It gets a
  request with Return, as an answer does. The message is what it answers, and goes into the field
  on the phone: nothing is committed. NyX reads it from the
  [conversation](#the-conversations-of-the-agents), so without the hooks of `nyx setup` the agent is
  asked and you read its answer in the pane. An agent that is kept on the Mac is not asked.
- **Go through the reviews** that agents publish with [`nyx review`](review.md): the
  findings with their lines, as they are now and as they were reviewed. It acknowledges,
  dismisses and reopens one, as you do in the Git panel, and sends the request to repair
  some to an agent that runs in a pane. That goes as an answer does, with Return: the tap on the phone
  is the word to begin. An agent that waits for an answer gets none.
- **Ask for a review**, have a finding looked at again, or have a review that stopped
  go on. An agent that has nothing to do is told to do that and to publish what it finds with
  `nyx review`. The last two go to the agent that started the review. When its pane
  is closed they go to another one in that repository, which starts a new review of the same.
- An agent that is at work or waits for an answer gets none of these requests, and a shell
  never does: the phone is told why.
- **Look** at the web pages, at the windows of NyX and at the screens, and tap, scroll, type and
  go back in a page: see [Looking at the Mac](#looking-at-the-mac).
- NyX starts an agent only in a tab that a phone asks for, never by itself for a repair, a review or a
  commit message: those go to one that runs. It keeps no diff of what a repair changed. A phone that
  asks for one of these is told so.
- **Split a pane.** The new one gets the focus in its window, but the window does not come
  to the front.
- **Close a pane.** When something runs in it, or an editor has unsaved changes, the phone is
  told what, and has to confirm. Nothing is asked on the Mac. The last pane of NyX
  stays: NyX would quit with it, and nobody would be there to start it again. The same goes for a
  tab: the phone is told all that runs in it at once, and the last tab stays.

A pane whose program failed soon after it began stays on the Mac and says why. The phone
is sent that screen, and hears then that the pane is over.

## The way through Tailscale

NyX listens on `127.0.0.1` alone. It never opens a port on a network: nobody on the local
network reaches it, and macOS has no reason to ask about the firewall. The phones come
through [Tailscale Serve](https://tailscale.com/kb/1312/serve), for which NyX runs

```sh
tailscale serve --bg --tcp=47600 tcp://127.0.0.1:47600
```

with the port of the config. From then on port 47600 of this Mac's address in Tailscale
leads to NyX, for the devices of your Tailscale network that its rules let through. What gets
there still has to pair.

- NyX first asks `tailscale status --json` whether Tailscale is on and how this Mac is called
  there, and `tailscale serve status --json` who has the port. When it leads to NyX already
  nothing is done. When it leads anywhere else, or Funnel opens it to the internet, NyX
  changes nothing and says so. It never touches another route.
- It looks again every 5 minutes while a phone is connected, every minute while none is and a moment after
  the last one left, after the Mac slept, and when the panel opens; every 30 seconds while there is no way.
  A route that somebody took away is made again then. When that fails the panel says why.
- When you turn the remote off or quit NyX, it runs `tailscale serve --tcp=47600 off`, which takes
  away that route alone. After a crash the route stays, and leads nowhere. The next
  NyX goes on with it, or takes it away when the remote is off by then.

To see the route, and to take it away by hand:

```sh
tailscale serve status
tailscale serve --tcp=47600 off
```

`tailscale` is in `/Applications/Tailscale.app/Contents/MacOS/Tailscale` when your shell
does not know it.

## The rules

These hold whatever a phone, or something that says it is one, sends.

**Who gets in**

- Only peers from private addresses are heard: this Mac (`127.0.0.0/8`, `::1`),
  the local network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`,
  `169.254.0.0/16`, `fe80::/10`, `fc00::/7`) and Tailscale (`100.64.0.0/10`, and
  its IPv6 addresses, which are in `fc00::/7`). Any other is dropped before a
  byte of it is read.
- NyX starts the server with `Server::start_on_loopback`, so all of its peers are this Mac:
  Tailscale has the connection of the phone and passes on what it says.
- A phone gets in with a pairing code once, and with the key it got for it from
  then on. There is no other way.
- A phone is paired only while pairing is open on the Mac.
- A phone counts as connected only after it said something with keys that are new
  for this connection. Whoever sends a recording of a phone again gets no
  further than the handshake.

**The code**

- A code has six characters of `ABCDEFGHJKMNPQRSTUVWXYZ23456789`, which leaves
  out what is easily misread: 887 million codes. Small letters, spaces and
  dashes make no difference.
- A code is good until its two minutes are up, one phone was paired with it, it
  was tried wrong three times, or pairing is closed, whichever comes first.
  While pairing is open there is another one then.
- Twelve wrong tries in ten minutes are all there are, whatever codes they were for and also
  when pairing was closed in between. After that nobody pairs until the first of them is ten
  minutes ago, and a phone is told that there is no room. At 72 tries an hour, a guess gets in
  about once in 1,400 years.
- What counts is the code there is when the phone proves that it has it. One that
  went while the phone was at it is wrong.
- Whoever listens to a pairing learns nothing to try codes on. Whoever takes part
  tries one code with each connection, and the Mac counts that try before it
  answers.

**The key**

- Each phone has a key of its own, 32 random bytes from the Mac. It is sent once,
  as the phone is paired, inside the channel that the code made.
- Every connection has new keys. Whoever gets hold of a phone's key later cannot
  read what was recorded before.
- A phone that is removed is cut off at once, on all of its connections, and
  cannot come back without being paired again. It can also ask to be forgotten.

**What one phone can do to the rest**

- No phone holds up NyX or another phone. Each connection has threads and a queue
  of its own, and what the app is told or asked is on a thread of the server.
- Of the workspace only the newest waits for a phone that is slow, and of each
  pane only its newest screen and the newest of its conversation. The same goes for
  whatever else it watches. One that does not take its replies loses the
  connection.
- For a pane that no phone has open, nothing is done at all, however much it
  prints.
- Every length is checked before there is room made for it, and everything that
  is waited for has an end.

**What a phone can name**

- Panes, tabs, folders, repositories and files are looked up among those that the Mac has or offers. No
  text of a phone is used as a path.
- There is one exception: a paired phone may name a [folder with projects](#folders-with-projects). Its path
  has to be that of a folder that is there, in your home folder or on a disk under `/Volumes`, also once links
  are followed. Nothing is made, and nothing in it is read but the names of its folders.
- A session still starts only in a folder that the Mac offered by its id.

A phone that is paired can do all that the [messages](#messages) say, and typing
into a pane is as good as sitting at the Mac. What these rules do
not keep out: somebody on your network can hold the places for phones that have
not proved who they are, or use up codes while pairing is open. Then no phone
gets in while they do it, but they do not get in either.

## Pairing

The Mac shows the code, and a QR code with this link:

```
nyx://pair?h=<host>,<host>&p=<port>&c=<code>&n=<name>
```

`h` has the names or addresses of the Mac, the likeliest first, and `n` its name.
Hosts and name are percent-encoded UTF-8; the colons of an IPv6 address stay, and
it has no brackets. A part that a reader does not know is passed over.

The phone tries the hosts in their order, each for its share of the time that is
left, and stays with the first that answers. What can go wrong is told apart: no
answer, pairing is not open, a wrong code, another version, no room.

## Wire format

TCP. All numbers are big-endian. A connection is for one thing, pairing or a
session, and begins the same way:

| | From | Bytes |
| --- | --- | --- |
| Preamble | phone | `NYXR`, the version `01`, then `01` to pair, or `02` and the 16 bytes of the device id for a session |
| Status | Mac | One byte: see below |

| Status | Meaning |
| --- | --- |
| `0` | Go on with the handshake |
| `1` | Pairing is not open |
| `2` | No device has this id: the phone was unpaired |
| `3` | Busy: there are too many connections. It may come before the preamble was sent |
| `4` | The Mac does not have this version. It looks at the first five bytes only |

After any status but `0` the Mac closes the connection. What does not begin with
`NYXR` gets no answer.

Everything after the status is in frames: `u16` length, then that many bytes.

### The handshake

It is `Noise_NNpsk0_25519_ChaChaPoly_SHA256`. The phone begins, both messages have no payload
and are 48 bytes long, and the prologue is the preamble, byte for byte. When the
first message does not open, the Mac answers with an empty frame (`00 00`) and
closes: the phone has the wrong key.

- **In a session** the pre-shared key is the key of the device.
- **To pair**, two frames come before it: the phone's message of SPAKE2, then the
  Mac's, 33 bytes each. SPAKE2 is on Ed25519 as the crate `spake2` has it, with
  the code in capitals as the password, `nyx-remote phone` as A and
  `nyx-remote mac` as B. The pre-shared key is 32 bytes of HKDF-SHA256 of what
  comes out, with the salt `nyx-remote pairing 1` and the info `noise psk`. So the
  wrong key means a wrong code here.

### Encrypted messages

A message is a JSON object in UTF-8. It is sent as `u32` length and that many
bytes, cut into as many Noise messages of at most 65,519 bytes as it needs
(65,535 when sealed), each in a frame. A message begins with a Noise message of
its own, and none is empty. The nonces count from 0 in each direction.

## Messages

Each has a `t` that says what it is. Fields that a reader does not know are passed
over.

### To pair

| From | Message |
| --- | --- |
| phone | `{"t":"pair","name":"Pixel 9"}` |
| Mac | `{"t":"paired","device":"<32 hex digits>","key":"<64 hex digits>","mac":"Studio"}`, or `{"t":"refused","error":"…"}` when it could not save the phone |

Then the connection is over. The Mac cuts the name to one line of 64 characters. The phone comes
with its key within ten minutes, or it is not paired any more: the Mac cannot know whether the key
arrived.

### In a session

The phone sends requests with an `id`, a whole number from 0 to 2⁶⁴ − 1 that it
picks, and gets exactly one reply to each:

```
{"t":"reply","id":7,"ok":true,"result":…}
{"t":"reply","id":7,"ok":false,"error":"there is no pane 9"}
```

The replies come in the order of the requests, but for those to what may take long:
`git_refresh`, `git_commit`, `git_discard`, `git_undo_discard`, `git_write_message`,
`findings_refresh`, `agent_commands`, `agent_like`, `session_options`, `new_session`, `workspaces`,
`workspace_add`, `workspace_remove`, `usage`, `agent_picture`,
`term_picture`, `look_shot` and `note_picture` are done beside the others, and their replies come when they are
done. There can be 4 of them under way. One more is refused, so a phone that shows many
pictures asks for them a few at a time. `agent_like`, `session_options`, `new_session` and the three of `workspaces` are counted apart
from the rest, 4 and 16 of their own, so no picture stands in the way of a session. What a phone began goes on when its connection ends, but
for the wait for a commit message, and counts among the 16 that all phones have together.

`result` is left out when there is nothing to say.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"hello","id":1,"app":"1.0","proto":1,"knows":["agent_notes"]}` | Has to be the first. `app` is the version of the app. [`knows`](#what-a-phone-knows) may be left out | `{"mac":"Studio","nyx":"0.1.0","proto":1,"features":["term"],"run":"5f0c9a7be21d4408"}`, and [`limits`](#what-may-be-sent) with the feature `upload`. [`run`](#the-run-of-nyx) is another one after each start of NyX |
| `{"t":"watch","id":2}` | Sends the workspace now and whenever it changes. Again, it sends it again | |
| `{"t":"new_tab","id":3,"window":1}` | Opens a tab in the window with this id | |
| `{"t":"session_options","id":7}` | Reads what a [new session](#a-new-session) can be made of | The [options](#a-new-session) |
| `{"t":"new_session","id":8,"window":1,"folder":"9f3c…","program":"claude"}`, with `model`, `effort`, `mode` and `prompt` where they are wanted | Opens a tab with it in the window with this id | `{"pane":12}` |
| `{"t":"workspaces","id":11}` | Reads the [folders with projects](#folders-with-projects) | [All of them](#folders-with-projects) |
| `{"t":"workspace_add","id":12,"path":"~/workspaces"}` | Adds the one at this path | The same, with it |
| `{"t":"workspace_remove","id":13,"workspace":"5d1f…"}` | Takes out the one with this id, which a phone added | The same, without it |
| `{"t":"usage","id":14}`, with `"fresh":true` when the person wants to see it anew | Reads [how much of their limits](#usage) the agents have used | [That of each](#usage) |
| `{"t":"rename_tab","id":9,"tab":5,"name":"Shop"}` | Names [a tab](#a-tab). With an empty `name` it makes its title again | |
| `{"t":"close_tab","id":10,"tab":5,"force":false}`, with [`listed`](#what-was-listed) beside `force` | Closes [a tab](#a-tab) with all its panes. Without `force`, not when something runs in one | `{"type":"closed"}`, or `{"type":"running","commands":["pnpm dev"],"others":1,"listed":"5f0c9a7be21d4408"}` |
| `{"t":"answer","id":4,"pane":7,"text":"yes"}` | Types the text into the pane of an agent that waits, and presses Return | |
| `{"t":"ping","id":5}` | Keeps the connection open | `"pong"` |
| `{"t":"forget","id":6}` | Unpairs this phone. The Mac replies and closes the connection | |

`features` names the families of requests that this Mac has beyond these:

| Name | What it has |
| --- | --- |
| `term` | [The terminals](#the-terminals) |
| `term_pictures` | [The pictures in them](#the-pictures-in-a-terminal) |
| `agent` | [The conversations of the agents](#the-conversations-of-the-agents) |
| `agent_like` | [Another agent like one that is there](#another-agent-like-it) |
| `new_session` | [A new session](#a-new-session): `session_options` and `new_session` |
| `workspaces` | [Folders with projects](#folders-with-projects): `workspaces`, `workspace_add` and `workspace_remove` |
| `usage` | [Usage](#usage): `usage` |
| `tab_menu` | [A tab](#a-tab): `rename_tab` and `close_tab`, and `named` in the workspace |
| `agent_notes` | [What the agent thinks, and what its terminal says](#the-notes). Only for a phone that `knows` it |
| `git` | [The repositories](#the-repositories) |
| `git_discard` | [Discarding changes](#discarding-changes) there |
| `findings` | [The reviews](#the-reviews) |
| `council` | [The Councils](#the-councils): every request that begins with `council_`. Only for a phone that `knows` it |
| `look` | [Looking at the Mac](#looking-at-the-mac) |
| `upload` | [Pictures and files from a phone](#pictures-and-files-from-a-phone): the pictures |
| `upload_files` | The same for any other file |

It is the app that lists what it really does, in `Host::features`. A Mac that leaves
`features` out has none of them, and a phone passes over a name that it does not know.
All of them are in `crates/nyx-remote`. NyX does what all of these names stand for.

#### What a phone knows

`features` is what the Mac can do. `knows` in `hello` is the other way round: the features of which
the phone understands what the Mac sends unasked. It is for what the apps that were installed earlier
cannot read, such as a new type of item.

- A Mac sends nothing of such a feature to a phone that did not name it. That phone sees what it
  always saw.
- Left out it is empty. A Mac from before there was `knows` passes over it, and has no such feature.
- A name that the Mac does not know is passed over, so a phone names all that it knows each time.
- So far there are two: `agent_notes` and `council`.

#### The run of NyX

`run` is a random word that NyX makes as it starts and keeps until it quits, also while its remote
is off and on again. The ids of windows, tabs and panes are those of one run: NyX counts from the
start again after a restart, so pane 7 is another pane then. A phone that keeps something for a pane,
such as a draft or a picture that waits, keeps `run` with it and lets go of it, or asks, when the next
`hello` says another one. A Mac from before there was one leaves it out.

A request that the Mac does not know, or that lacks something, gets a reply with
an error, and the connection stays. So a newer phone can ask an older Mac and
see what it does not do. Something without an `id` or a `t` is no request, and
ends the connection. So does a first request that is not `hello`, after an error.

What the Mac sends on its own has no `id`: `{"t":"workspace","workspace":{…}}`,
`term` and `term_status` of a pane that is open, `agent` of a conversation that is,
and `git_repos`, `git_status`, `findings`, `look`, `look_failed` and `note` when they are watched. A phone passes over a `t` that it
does not know.

### The workspace

| | Fields |
| --- | --- |
| Workspace | `windows`: a list of windows |
| Window | `id`, `number` (from 1, as you count them), `tabs` |
| Tab | `id`, `title`, `folder` or null, `branch` or null, `layout`, `panes`, and `"named":true` when it has a name of its own instead of the title that it makes itself. That is left out otherwise, and by a Mac without `tab_menu` |
| Layout | `{"type":"pane","pane":<id>}`, or `{"type":"split","vertical":…,"ratio":…,"first":<layout>,"second":<layout>}`. `vertical` is true for left and right, false for above and below. `ratio` is the share of `first`, from 0 to 1 |
| Pane | `id`, `name`, `kind`, `state`, `detail` or null, `since` (seconds since 1970) or null, `question` or null, and `ask` when what can be answered is known: an [ask](#the-conversation), as in the conversation. Of an agent also `info` with its `model` and `context_pct`, when they are known: `{"model":"Opus 5.6","context_pct":14}` |

`kind` is `Shell`, `Command`, `Agent`, `Web` or `Editor`. `state` is `Idle`,
`Running`, `Working`, `Waiting`, `Finished` or `Failed`; an agent that is
`Waiting` has its `question`.

The whole workspace is sent each time. A phone that has it already gets nothing,
and while it changes quickly, the phone gets only some of the states between, and
always the last.

### A new session

With the feature `new_session` a phone can open a tab with what it wants in it. `session_options`
says what there is:

```json
{"folders":[
  {"id":"9f3c52d01ab7e604","label":"~/work/shop/web","open":true},
  {"id":"11d0a3c97be2f58a","label":"~/work/shop","open":true,"used":1800000000},
  {"id":"77d2f4c09b315a1e","label":"~/workspaces/blog"}],
 "programs":[
  {"program":"shell"},
  {"program":"claude","models":[{"id":"opus","name":"Opus (latest)"},{"id":"claude-opus-5-6[1m]","name":"Opus 5.6 (1M context)"}],
   "efforts":["low","medium","high","xhigh","max"],
   "modes":["default","accept edits","plan","auto","don't ask","bypass permissions"]},
  {"program":"codex","models":[{"id":"gpt-6.2-sol","name":"GPT-6.2-Sol"}],"efforts":["low","medium","high","xhigh","max"],
   "modes":["on-request, read-only","on-request, workspace-write","on-request, danger-full-access","auto-review, workspace-write","never, read-only","never, workspace-write","bypass permissions"]}]}
```

- **A folder is an id**, which the Mac made. `label` is only to be shown, and no path of a phone is
  used as one. They are the folders of the panes, tab for tab, each with the top of its repository
  after it. That of a pane that is [kept on the Mac](agents.md#in-nyx) is not among them, unless another
  pane is there too. Then come the folders in the [folders with projects](#folders-with-projects), whatever panes are
  open. Each is there once, and there are 500 at most. When there is none, `new_tab` is what is left.
- Links are followed: the id is that of where a folder really is, and a session begins there. So a project has the same id
  when it is named through a link, in the config file or by a pane, and after a session began in it.
- A folder that does not answer within 2 seconds is left out, one that is open too, as on a server that is gone.
- **`open`** says that a pane is open there, or in the repository of which it is the top. **`used`** is when a phone
  began a session there last, in seconds since 1970. Each is left out where it is not so.
- **The programs** are always these three. NyX does not know which are installed: where one is
  not, the shell says so in the tab.
- **`models`** are, each once and in this order:
  1. those of `models` in the [config file](configuration.md), under `[remote]`;
  2. for Claude Code `opus`, `sonnet`, `haiku` and `fable`, which are the newest of their kind, and `opusplan`. It
     takes these whatever it ran with before. Your account may not have all of them: then it says so in its pane;
  3. for Codex the `model` of its `config.toml`, those of the profiles there, and those that it lists itself in
     `models_cache.json`, 20 together. Codex is not run for it, and the files of its sessions are not looked at: they do
     not say which of them ran in a pane that is kept on the Mac;
  4. those that agents ran with, the newest first, 20 at most for each program. After them come those that only a
     transcript says, as of an agent without hooks. NyX keeps them over a restart, but for those that no
     agent ran with for 90 days. One that is found in a transcript when a phone asks counts as one that an agent runs with.
- What was offered once can be chosen also when its agent is gone. `efforts` and `modes` are the
  words of [`info`](#what-it-runs-with). A list that is empty is left out.

```json
{"t":"new_session","id":8,"window":1,"folder":"9f3c52d01ab7e604","program":"claude","model":"claude-opus-5-6[1m]","effort":"high","mode":"plan","prompt":"Look at the failing test"}
```

- `window`, `folder` and `program` have to be there. What else is left out is as the program has it
  by itself.
- As for [another agent](#another-agent-like-it), NyX types the command into the shell of the new tab, where
  it stands to be read: `claude --model 'claude-opus-5-6[1m]' --permission-mode plan --effort high`. The
  prompt is not in it. The reply comes once the tab is open, and the pane is a `shell` until the agent
  has started.
- **Everything is looked up again** among the options of that moment, and nothing is opened when
  something is not there:

  | Refused with | When |
  | --- | --- |
  | `this window is closed` | There is no such window |
  | `this folder is not offered any more: choose another one` | The id is none of a folder that is offered now: ask for the options again |
  | `this folder does not answer: see whether the Mac shows a question about it, then try again` | The same, but a folder that is open, or one with projects, did not answer within 2 seconds: it may be in that one |
  | `NyX does not start this program: choose one that it offers` | |
  | `NyX does not offer this model for a new session`, and the same with `effort` and `mode` | It is not among those of this program |
  | `a shell takes no model, no effort and no mode` | The program is `shell` |
  | `a shell takes no prompt: it would run it` | The same |
  | `the agent would run what begins with ! in a shell: say it in words, or type it in the conversation` | The first thing in the prompt is a `!` |
  | `NyX is busy` | The tab could not be opened within 6 seconds, for which a transcript may have to be read. It is not opened later: the phone can ask again |
  | `no tab could be opened: …`, `no shell could be started in the new tab` | It went wrong on the Mac |

- **The first prompt is for the agent alone.** It is typed as a reply is, with Return once it was read, but only
  when the agent that was started has the terminal, is known to have a session, and has rested for a second.
  Before it has one Claude Code may ask whether the folder is to be trusted, and a Return would be an answer to
  that. So that question waits for the person, who can press the keys from the phone.
- **It is dropped, and never typed into a shell,** when the agent ends, also when another one runs in the pane
  by then, when it is told something else first, or is not ready two minutes after its command was typed, and when
  the pane is closed or kept on the Mac.
  What a person types, pastes or says into the pane, at the Mac or from a phone, is something else: it stands in
  the prompt of the agent, and Return would send both. So is what was typed while the agent started, which it
  reads once it is there, but not an answer to what it asks before it has a session: `y`, `no`, the number of an
  option. A key that puts nothing into the prompt, such as Esc, an arrow or Return alone, is not counted, nor is
  what is typed while the agent waits for an answer.
  A command that runs another program first, such as `claude --version`, may do so: the prompt is for the first
  process that has a session.
- When the remote is turned off it is dropped too, and an agent whose command was not typed yet is not
  started.
  The status bar says so. The phone is not told: it keeps the text until it stands in the conversation as a prompt.
- That an agent has a session is said by its hooks, or, for Claude Code without them, seen while a phone is
  connected. Codex says it before its first prompt only in the status line of [`nyx setup`](agents.md#in-nyx):
  without that the first prompt is always dropped.
- A part of the name of a command, such as `/comp`, is refused before the tab is opened, as in a
  reply. Control characters and those that nobody sees are taken out before that, and a prompt with nothing
  left is none.

### Folders with projects

With the feature `workspaces` a session can begin in a project that is not open. A folder with projects has one
folder for each of them, as `~/workspaces` may have. They are named in the [config file](configuration.md), by
`workspaces` under `[remote]`, or on a phone. All three requests are replied to with the whole list:

```json
{"parents":[
  {"id":"5d1f0c9a7be21d44","label":"~/workspaces","from":"config","folders":31},
  {"id":"08c3ab7e604d9f52","label":"/Volumes/Work","from":"phone","error":"there is no such folder on the Mac, and NyX does not make one"}]}
```

- `label` is only to be shown, and `id` is for `workspace_remove`. `from` is `config` or `phone`.
- `folders` is how many of its folders are offered. It is left out when the folder could not be looked at,
  and `error` says why. With both, some are not offered: there are more than 500 in all.
- **What is offered** are the folders directly in it, sorted by name. Not those whose name begins with a dot, those
  that the Finder hides, files, and links: a link could lead anywhere. They are read when a phone asks, and nothing
  is looked at further in.
- **What a phone adds** NyX keeps in `remote-choices.json` in its data folder, `~/Library/Application Support/Nyx`,
  and never in the config file. There can be 16, beside 16 of the config file. One that the config file has as well when NyX
  starts is not counted, and is one of the config file alone from then on.
- **The path** is what the person typed, from `~/` or from `/`. Control characters and those that nobody sees are
  taken out, and `..` is worked out, before the disk is asked. Then links are followed, and it has to be in the home
  folder, or on a disk under `/Volumes`, still. What is kept is where they lead. That is looked at again each time
  the folders are read. A path in the config file can be anywhere.
- A folder that does not answer within 2 seconds is passed over, as one on a server that is gone, or while
  macOS asks on the Mac whether NyX may look into it. Nobody asks it a second time meanwhile. The folders that are open
  are looked at in the same 2 seconds, as what is offered of them is not offered again. `workspace_add` looks once before the
  folder is added, and once after it.

| Refused with | When |
| --- | --- |
| `write the path of a folder, such as ~/workspaces` | Nothing is left of the path |
| `write the whole path: it begins with ~/ or with /` | It begins with something else |
| `choose your home folder, a folder in it, or one on a disk under /Volumes: NyX takes no other` | It is, or leads, somewhere else |
| `there is no such folder on the Mac, and NyX does not make one` | |
| `this is not a folder` | It is a file, or goes through one |
| `NyX may not look into this folder: the settings of macOS or of the folder do not let it` | |
| `this folder does not answer: see whether the Mac shows a question about it, then try again` | See above |
| `NyX still waits for other folders that do not answer: try again later` | 8 that phones wanted to add have not answered yet |
| `NyX cannot read this folder` | The disk says something else |
| `this folder is in the list already` | Also by another path |
| `there are 16 folders from phones already: remove one first` | |
| `the path is too long: 1025 bytes, and 1024 at most` | |
| `NyX could not save the list: …` | The list stays as it was |
| `this folder is in the config file of NyX: take it out there, on the Mac` | Of `workspace_remove` |
| `this folder is not in the list any more` | The same: another phone took it out |

### Usage

With the feature `usage` a phone can show how much of the limits of their subscription the agents have used. A
limit is for a window of time, such as 5 hours or a week, and begins anew when that is over.

```json
{"now":1798860060,"programs":[
  {"program":"claude","from":"account","seen_at":1798860000,"plan":"max",
   "windows":[{"minutes":300,"used_pct":12,"resets_at":1798866000},
              {"minutes":10080,"used_pct":41,"resets_at":1799280000},
              {"minutes":10080,"used_pct":66,"resets_at":1799280000,"label":"Opus"}]},
  {"program":"codex","error":"Codex is not signed in on the Mac with a ChatGPT account: run codex login there"}]}
```

| Field | What it is |
| --- | --- |
| `now` | What the clock of the Mac said when it answered, in seconds since 1970. Reckon the other times from it, and not from the clock of the phone, which may be wrong. Left out by an older NyX |
| `program` | `claude` or `codex`. Both are always there, in this order, whether they are installed or not |
| `windows` | The limits: those for all models first, the shorter ones first, then those with a `label`. Left out when none is known |
| `minutes` | How long the window is: 300 is 5 hours, and 10080 a week. There can be others |
| `used_pct` | A whole number from 0 to 100, rounded down |
| `resets_at` | When the window is over, in seconds since 1970. Left out when nobody said, as of one that has not begun |
| `label` | The name of the model that the limit is for, as the vendor writes it. Left out when it is for all of them |
| `from` | Who said the newest of `windows`: `account`, the vendor was asked, or `status`, an agent on the Mac said it in its status line. Left out without `windows` |
| `seen_at` | When that was heard, in seconds since 1970. That an agent says the same again does not make it newer. Left out without `windows`. A window has a `seen_at` of its own when it was said before that, as the one of a model, which no status line has |
| `plan` | What the vendor calls the subscription: one word, such as `max` or `plus`. Left out until the vendor has answered once |
| `error` | Why there are no `windows`, or why they are not newer, in words for the person. **It can stand beside `windows`**: show both |

- **A limit may be missing.** Claude Code has no window of 5 hours until something is used in one, and a subscription
  may have only some of them. A phone shows those that are there.
- **A window that is over is not sent.** One that is over while the phone shows it has begun anew, and nobody knows yet how
  much of the next one is used: ask again, without `fresh`.
- **It is a long request.** The Mac may have to ask both vendors, which have 10 seconds each, at the same time, and macOS may ask the person at the
  Mac first, for which there are 30 seconds. So the reply can take up to 45 seconds. Most often it takes one or two, and
  none when the Mac asked shortly before. Phones that ask meanwhile wait for the same answer.
- **When the connection ends nobody is asked any more.** The Mac stops asking, also the person, unless another phone waits for the same. That
  counts as not asked: the next request begins anew, at once.
- **`fresh` is for the button of the person**, not for opening the page. The Mac asks a vendor at most once in 5
  minutes, and with `fresh` at most once in 30 seconds, for all phones together. In between the reply has what is known
  already, and the same `seen_at`. It is no error. A vendor that wants to be asked less is left alone for as long as it says,
  from 5 minutes to an hour, also with `fresh`.
- The whole request is refused only when NyX quits, or has too much under way for the phone. What went wrong with one
  agent is in its `error`:

| `error` | When |
| --- | --- |
| `Claude Code is not signed in on the Mac with a subscription: run claude there, and /login in it` | It has no login in the keychain, or only an API key |
| `Codex is not signed in on the Mac with a ChatGPT account: run codex login there` | The same. Also when Codex keeps its login in the keychain, where NyX does not look for it |
| `macOS did not let NyX read the login of Claude Code: refresh, and allow it on the Mac` | The person said no, or nobody answered within 30 seconds. NyX tries it again only with `fresh`, or after it was started anew |
| `NyX cannot read the login of Codex on the Mac` | Its file is not as it should be, as while it is written. NyX tries it again as often as it asks a vendor |
| `the login of Claude Code on the Mac is over: use Claude Code there once, which renews it` | NyX renews no login |
| `Anthropic does not take the login of Claude Code on the Mac: use Claude Code there once, which renews it`, and the same of OpenAI and Codex | |
| `the Mac could not reach Anthropic`, or OpenAI | |
| `Anthropic wants to be asked less often: try again later`, or OpenAI | |
| `NyX does not understand what Anthropic answered`, or OpenAI | It said something else than the limits |
| `Anthropic names no limit that counts now for the login of Claude Code on the Mac`, and the same of OpenAI and Codex | It answered, and no status line said anything that still counts |
| `no Claude Code on the Mac has told NyX of its limits lately: use it in a pane, with the status line of nyx setup`, or Codex | [`ask_usage`](configuration.md) is off, and no status line said anything that still counts |

Where the numbers come from is in [Agents in a pane](agents.md#how-much-of-the-limits-is-used), and what leaves the Mac for it
[below](#what-leaves-the-mac).

### A tab

With the feature `tab_menu`:

- `rename_tab` does what the field in the tab does on the Mac. The name is its first line, without control
  characters and spaces around it, and at most 64 characters. Nothing left of it is no name: the tab then makes
  its title again. What is being typed in that field on the Mac is given up.
- `close_tab` closes all panes of the tab, by the rules of `pane_close`. With `running` nothing was closed:
  `commands` is what runs, pane for pane, or `the editor, with unsaved changes in a.rs`. `others` is how many
  more there are whose name is not told, as of a pane that is kept on the Mac, and left out when there are none.
  The person confirms once, and the phone sends it again with `force` and `listed`.
- Both are refused with `this tab is closed`, and `close_tab` with `this is the last tab: closing it would quit
  NyX on the Mac`. The pages of a [swarm](browser-swarm.md) that an agent in the tab started close with it, so they
  do not count as another tab.

#### What was listed

A `running` of `close_tab` and of `pane_close` has a `listed`, which stands for all that it lists. The
phone sends it back as it is:

```json
{"t":"close_tab","id":10,"tab":5,"force":true,"listed":"5f0c9a7be21d4408"}
{"t":"pane_close","id":10,"pane":7,"force":true,"listed":"5f0c9a7be21d4408"}
```

- **It closes only what the person was told of.** When something else would be lost by then, such as an
  editor that was opened since, nothing is closed: a new `running` comes, with a new `listed`, to be
  confirmed again. When nothing would be lost any more, it is closed.
- **One line of a shell is one thing,** whatever it runs by then: `while :; do curl …; sleep 1; done` is
  confirmed once. The next line is another thing. Where the shell does not say when a command begins, it is the
  program in front that counts. Unsaved changes in an editor are always a thing of their own.
- `force` without `listed` closes whatever runs, as it did before there was one. A Mac from before then
  sends none, and passes over one that it gets.

## The terminals

The Mac has the terminal, and the phone draws what it shows: rows of characters
with their colours, not what the program printed. A Mac with the feature `term`
has these requests.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"term_open","id":2,"pane":7}` | Sends the screen of the pane now and whenever it changes. Again, it sends all of it again. After an error the pane is not open | The [screen](#the-screen) |
| `{"t":"term_close","id":3,"pane":7}` | Sends it no more. The end of the connection does the same for all | |
| `{"t":"term_history","id":4,"pane":7,"before":1200,"count":100}` | Reads the up to `count` lines just above line number `before` | `{"first":1100,"lines":[…]}`: the number of the first one, and the lines, the oldest first |
| `{"t":"term_picture","id":12,"pane":7,"picture":"9f3c…","max":800}` | Reads a [picture in the terminal](#the-pictures-in-a-terminal). Only with the feature `term_pictures` | `{"mime":"image/png","data":"<base64>","width":800,"height":500}` |
| `{"t":"term_type","id":5,"pane":7,"text":"ls"}` | Types the text | |
| `{"t":"term_key","id":6,"pane":7,"key":"c","ctrl":true,"alt":false,"shift":false}` | Presses a key. `ctrl`, `alt` and `shift` may be left out | |
| `{"t":"term_paste","id":7,"pane":7,"text":"…"}` | Pastes the text | |
| `{"t":"term_paste_file","id":11,"pane":7,"file":"9f3c…"}` | Pastes the path of a [picture or file that the phone sent](#pictures-and-files-from-a-phone), as a shell takes it and without Return. Only with the feature `upload` | |
| `{"t":"term_resize","id":8,"pane":7,"cols":50,"rows":20}` | Gives the terminal another size | |
| `{"t":"pane_split","id":9,"pane":7,"right":true}` | Opens a pane to the right, or below. It is in the next workspace | |
| `{"t":"pane_close","id":10,"pane":7,"force":false}`, with [`listed`](#what-was-listed) beside `force` | Closes the pane. Without `force`, not when something runs in it | `{"type":"closed"}`, or `{"type":"running","command":"vim","listed":"5f0c9a7be21d4408"}`, where `command` may be null |

`key` is `Enter`, `Tab`, `Esc`, `Backspace`, `Delete`, `Insert`, `Up`, `Down`,
`Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown`, `F1` to `F12`, or a single
character as it is typed without Ctrl or Alt.

While a text or pictures are on their way to the agent in a pane, what is typed or pasted there
is refused, and so is another text for it: it would be sent with them. `Esc` and what is pressed
with Ctrl still get there.

Of the history there may be fewer lines than were asked for: where it ends, when
more than 500 were asked for, or when they are too long for one message. Those
that are missing are the oldest, and `first` says where to go on.

### The screen

| | Fields |
| --- | --- |
| Screen | `cols`, `rows`, `top`, `lines`, `cursor`, `historySize`, `revision`, and `pictures` with `picturesLeftOut` when [there are any](#the-pictures-in-a-terminal) |
| Line | `runs`, and `wrapped` when it goes on in the next one |
| Run | `text`, and what is not as usual: `fg` and `bg`, `bold`, `italic`, `underline`, `dim`, `inverse`, `strike`, `wide` |
| Colour | `{"type":"default"}`, `{"type":"ansi","index":<0 to 15>}` or `{"type":"rgb","value":<0xRRGGBB, as a number>}` |
| Cursor | `row` and `col`, from 0, `shape` (`Block`, `Bar` or `Underline`), `blinking`, `visible` |

- Every line that a pane prints has a number, and keeps it as it leaves the
  screen. `top` is the number of the first line on the screen, and `historySize`
  how many are still kept above it.
- `lines` begins at the top. What is below the last one is blank.
- A field of a line or a run that is left out is false, and a colour the default
  one. Each character of a `wide` run takes two cells.
- A later screen has a higher `revision`. The numbers are the Mac's: they may leave
  some out, and begin again when NyX or its server starts again, so they mean
  nothing on another connection.

### What changed

While a pane is open, the Mac sends its screen when it looks different. That is
all of it, or what changed since the last one it sent of this pane on this
connection:

```
{"t":"term","pane":7,"screen":{…}}
{"t":"term","pane":7,"delta":{"base":41,"revision":42,"cols":80,"rows":24,"top":1203,"historySize":1000,
  "cursor":{…},"scroll":3,"lines":[{"row":23,"line":{"runs":[{"text":"done"}]}}]}}
```

A `delta` is for the screen with the revision `base` and no other. The rows move
up by `scroll`, which is left out when it is 0, and blank ones come in below. Then
each of `lines` is put in its `row`, from 0. The other fields are as they are now.
A phone that has another screen than `base` sends `term_open` again.

All of the screen is sent when the size is another, when `top` moved by a whole
screen or back, and when every row changed.

What changed is found out as it is sent, from the screen that was sent last to
the newest. So for a phone that falls behind no deltas wait and none is ever left
out: it skips the screens between, and what it gets next follows what it has.

`{"t":"term_status","pane":7,"status":…}` says that a pane is not open any more:
`{"type":"closed"}` when it does not exist any more, or
`{"type":"failed","message":"…"}`. The last screen comes before it.

The client in `crates/nyx-remote` does all of this. It gives the app whole screens
only, and of each pane only the newest that the app has not taken.

### The pictures in a terminal

What a program draws among its text, such as the previews of an agent that read pictures. A
Mac with the feature `term_pictures` says where each of them is, in a screen and in a reply
with history, and the phone asks for the picture itself:

```
"pictures":[
  {"id":"9f3c5b…","row":11,"col":3,"rows":8,"cols":24,"width":320,"height":200},
  {"id":"07aa41….0.0.64.64","row":-2,"col":30,"rows":4,"cols":8,"width":64,"height":64,"z":-1,"fill":true,
   "clip":{"row":0,"col":30,"rows":2,"cols":6}}],
"picturesLeftOut":{"count":104,"row":12,"col":40}
```

| | Fields |
| --- | --- |
| Picture | `id`, the box of cells that it has: `row`, `col`, `rows`, `cols`, and its size in pixels: `width`, `height`. When it is not as usual: `z`, `fill`, `clip` |
| Clip | `row`, `col`, `rows`, `cols` |
| Left out | `count`, `row`, `col` |

- `row` and `col` are counted as the lines are that come with it: from `top` in a screen, from
  `first` in the history. So line number `top + row`, or `first + row`, is the one it begins
  in, and that number stays. `row` is below 0 when the box begins above these lines, and the box
  can end below them, or to the right of the last column. The whole box is told always, never the
  part of it that is in the lines.
- The picture is drawn as large as fits into its box without changing its shape, and in the
  middle of it. With `fill` it is pulled to fill the box.
- It shows only in the cells of `clip`, or else in all of its box that is in the lines: the
  program wrote over the others. One picture can be there several times with the same box and
  another `clip`.
- They come in the order in which they are drawn. Below 0, `z` is under the text, and else over
  it. The cells under a picture are blank in `lines`, or have what the program wrote there.
- `id` stands for these pixels: the same picture has the same one wherever and whenever it is
  drawn, and no other ever gets it. So a phone can keep what it read for as long as it likes. It
  is at most 128 bytes, and what is in it means nothing.
- At most 100 are told of in one screen or reply: the first ones as one reads. `picturesLeftOut`
  says how many more there are, and the cell where the first of them shows.
- A picture that is still being read by the Mac comes with a later screen.

In a `delta` the pictures move up by `scroll` with the rows, and those that are above the
screen then are gone. When that is not all, `pictures` has all that there are now, also when
there are none (`[]`), with `picturesLeftOut` beside it. Without `pictures` nothing else
changed.

`term_picture` takes long, as [`agent_picture`](#pictures-in-it) does. `max` is the longest side
that the phone has use for, in pixels, from 1 to 8,192; a picture is never made larger. It is a
PNG when one can see through it, and else a PNG or a JPEG, whichever is smaller. One that can be
seen through and is too large for that is a JPEG on the background of the terminal. Of one that
moves it is the first frame, as on the Mac. A picture is there for as long as its line is kept, on the screen, in the
history or on the other screen of the terminal, and one that is placed in cells of its own until the
program deletes or replaces it. After that, and in a pane that is kept on the
Mac, the reply is an error.

NyX draws what comes in the protocol of kitty (PNG, RGB and RGBA; in the text, from a file or
from memory; placed at the cursor or in cells of their own) and in that of iTerm2 (PNG, JPEG and
GIF). It draws no Sixel.

## The conversations of the agents

A Mac with the feature `agent` shows what an agent said and did, not as its terminal
has it but part by part, and takes answers for it. The names are those of
`AgentConversation.kt` in the app, which reads all of it as it is.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"agent_open","id":2,"pane":7}` | Sends the conversation now and whenever it changes. Again, it sends all of it again. After an error it is not open | `{"status":…,"items":[…],"ask":…,"info":…}`: see [below](#the-conversation) |
| `{"t":"agent_close","id":3,"pane":7}` | Sends it no more. The end of the connection does the same for all | |
| `{"t":"agent_older","id":4,"pane":7,"before":"i9","count":50}` | Reads the up to `count` items just before the one with the id `before` | `{"items":[…],"more":true}`: the oldest first, and whether there are others before them |
| `{"t":"agent_detail","id":5,"pane":7,"item":"i9"}` | Reads what a step did | `{"type":"diff","lines":[…]}` or `{"type":"output","text":"…"}` |
| `{"t":"agent_picture","id":11,"pane":7,"item":"i9","picture":"i9:0","max":1200}` | Reads a [picture](#pictures-in-it) of an item, with at most `max` pixels on its longest side, from 1 to 8,192 | `{"mime":"image/jpeg","data":"<base64>","width":1200,"height":800}` |
| `{"t":"agent_sub","id":12,"pane":7,"item":"t1"}` | Sends the conversation of the [subagent](#subagents) that the step `item` started, now and whenever it changes | As `agent_open` |
| `{"t":"agent_sub_close","id":13,"pane":7,"item":"t1"}` | Sends it no more | |
| `{"t":"agent_reply","id":6,"pane":7,"text":"Go on"}` | Gives the agent the text, with Return. With the feature `upload` there may be `files` beside it: [pictures and files that the phone sent](#pictures-and-files-from-a-phone) | |
| `{"t":"agent_commands","id":14,"pane":7}` | Reads what can be typed after a `/` or a `$` to the agent | `{"commands":[…]}`: see [Commands](#commands) |
| `{"t":"agent_approve","id":7,"pane":7,"ask":"a1"}` | Lets it do what it asks for | |
| `{"t":"agent_deny","id":8,"pane":7,"ask":"a1"}` | Does not let it | |
| `{"t":"agent_choose","id":9,"pane":7,"ask":"a1","index":1}` | Takes an option, counted from 0 | |
| `{"t":"agent_restart","id":10,"pane":7}` | Starts an agent that has stopped again | |
| `{"t":"agent_like","id":15,"pane":7}` | With the feature `agent_like`: starts [another agent like it](#another-agent-like-it) in a new tab | `{"pane":12}`: the pane it starts in |

The answers name the ask that they are for. When the agent does not ask that any more,
as somebody answered at the Mac, nothing is done and the reply is an error. It is the
app on the Mac that knows and has to see to this; the crate only passes it on.

### The conversation

| | Fields |
| --- | --- |
| Status | `{"type":"loading"}`, `ready`, `waiting`, `finished`, `unavailable`, `working` with an `activity`, or `stopped` with a `reason`; both may be left out |
| Item | `{"type":"prompt","id":…,"text":…}` with `queued`, [`pictures`](#pictures-in-it) and [`files`](#what-nyx-does-with-another-file) where there are any, `{"type":"message","id":…,"markdown":…}` or a step; and for a phone that knows [the notes](#the-notes) a thought or a notice |
| Step | `{"type":"step","id":…,"kind":…,"title":…}`, where `kind` is `Read`, `Edit`, `Run`, `Search` or `Other`, and what there is of `note`, `added`, `removed`, `result`, `failed`, `pending`, `excerpt`, `pictures`, [`agent`](#subagents) |
| Thought | `{"type":"thought","id":…}`, and what there is of `text` and `seconds` |
| Notice | `{"type":"notice","id":…,"kind":…}`, and what there is of `title` and `text` |
| Info | What the agent runs with: what is known of `model`, `effort`, `context_pct`, `cost`, `mode`, `cwd`, `branch`. See [below](#what-it-runs-with) |
| Agents running | `agents_running`: how many [subagents](#subagents) work now. Left out when none does |
| Line of a diff | `kind` (`Same`, `Added`, `Removed` or `Gap`), `text`, and `number` if it has one |
| Ask | `{"type":"permission","id":…,"question":…,"tool":…}` and what there is of `command`, `folder`, `branch`, `risky`, `since`, [`agent`](#subagents); or `{"type":"choice","id":…,"question":…,"options":[{"label":…,"note":…}],"since":…,"agent":…}` |

- `items` are the newest, the oldest of them first: at most 200, and fewer when they are
  long. An item keeps its id when it changes.
- `ask` is null when the agent asks nothing. A field that is false or null is left out
  elsewhere.
- `queued` is true for a prompt that was sent while the agent works, and that it has not read yet:
  `{"type":"prompt","id":"queued:48211","text":"Also run the linter","queued":true}`. It stands
  where it was sent. Once the agent has read it the same item comes again without `queued`, with
  its `pictures` if it has any; until then its text has only their labels, `[Image #1]`. When it
  is taken back at the Mac, the conversation comes [anew](#what-changed-in-it) without it. An app
  that does not know `queued` shows a prompt like any other.
- `pending` is true for a step that was called and is not over: it runs, or waits for a word of the
  person. The item comes again without it once it is, also when the agent ended before: then it is
  `failed`, with `stopped` for its result. A Mac from before there was `pending` never
  says it, so there it cannot be told from a step that is done.
- A step comes without its `detail`, which only `agent_detail` reads. The app puts it
  into the step, and keeps it when the step changes.
- What is too long is cut and ends with `…`, also the command of an ask. Of an output the
  end is sent, after a line with `…`. A diff that is too long ends with a `Gap`. There is
  no other sign that something is missing, and no `truncated`, as the app has no place for it.

### The notes

With the feature `agent_notes` a conversation also has what the agent thought and what its
terminal says beside the conversation. They are items like the others, each in its place:

```
{"type":"thought","id":"a1","text":"The **unit** is wrong.","seconds":4}
{"type":"thought","id":"a2"}
{"type":"notice","id":"b1","kind":"worked","title":"Worked for 51s"}
{"type":"notice","id":"b2","kind":"recap","text":"The login is fixed. Next is the timeout."}
{"type":"notice","id":"b3","kind":"task","title":"Agent \"Read the cart\" finished","text":"It has **three** lines."}
```

| `kind` | What it says | Has |
| --- | --- | --- |
| `interrupted` | The person stopped the agent | `title` |
| `compacted` | The conversation was compacted here | `title` |
| `summary` | The summary that the agent goes on from. It is long | `text` |
| `recap` | What was done, for a person who was away | `text` |
| `info` | Something else | `title`, and `text` when that has more |
| `task` | What came of something in the background | `title`, and `text` when it reported something |
| `agent` | Another agent speaks to this one | `title`, its name, and `text` |
| `worked` | The turn is over, and how long it took | `title` |
| `scheduled` | A prompt that was planned for now | `title`, and `text` when that has more |
| `error` | The agent could not go on, such as at a limit. It stands in the place of an answer | `title`, and `text` when that has more |

- `title` is plain text on one line, and `text` is Markdown, at most 32 KiB. What there is none of
  is left out. `text` of a thought is most often left out: the agent does not write it down.
- `seconds` is a whole number from 1, and left out when nothing says it.
- A `kind` that a phone does not know is shown as `info` is.
- They have no detail and no pictures, and count among the 200 items of a conversation and the
  `count` of `agent_older`.
- **A phone without `agent_notes` in its [`knows`](#what-a-phone-knows)** gets none of them: not
  in `agent_open`, `agent_older` and `agent_sub`, nor in what changes. Only an `error` it gets as a `message`, with
  the same id. It has 200 of the other items. A page often has fewer than `count`, and may have more, but one
  at least when there is one: `more` says whether to go on. Where very many notes come one after another it can
  have none, with `more`.
- A thought between two files that were read follows the one step that both are.

### What it runs with

`info` stands beside `ask` in the conversation, and is left out when nothing is known:

```
"info":{"model":"Opus 5.6","effort":"high","context_pct":14,"cost":"$0.32",
  "mode":"bypass permissions","cwd":"~/work/shop","branch":"fix/login"}
```

- All of it is to be shown as it is. `effort` is the word of the agent (`low`, `medium`, `high`,
  `xhigh`, `max`), `mode` is `default`, `plan`, `accept edits`, `bypass permissions`, `auto` or
  `don't ask`, of Codex also as `on-request, read-only`, and either can be a word that is not among these.
- `context_pct` is a number from 0 to 100. The rest are strings.
- What is not known is left out, not guessed: Codex says no `cost`, and Claude Code says how
  full its context is and what it cost only [in its status line](agents.md#what-it-runs-with).
- When something in it changes, all of it is sent again, at most once a second. `null` means
  that nothing of it is known any more, or may be seen: the pane is kept on the Mac.
- The pane in the workspace has only `model` and `context_pct`.

### Subagents

An agent can start others that work for it. The step that started one says how it is:

```
{"type":"step","id":"t1","kind":"Other","title":"Agent: Read the cart",
  "agent":{"id":"a11","name":"Read the cart","type":"Explore","model":"Sonnet 5.6",
    "state":"done","steps":12,"started":1790000000,"ended":1790000120,"report":true}}
```

- `kind` stays `Other`, as an app from before knows no other: it is `agent` that makes it one.
- `state` is `running`, `done` or `failed`. `name` and `state` are always there. `steps` is how
  many tools it used, and `started` and `ended` are in seconds since 1970.
- With `"report":true` it said in the end what it found: `agent_detail` of the step reads that.
- One that works in the background goes on after the turn of its agent. One that is asked to go
  on later is `running` again, in the same step and without `ended`.
- An ask of a subagent has `"agent":{"name":"Read the cart","type":"Explore","item":"t1"}`, with
  the step as `item` when that is known. It is answered as every other, with the pane.
- `agents_running` stands beside `items`, and counts also those that another subagent started,
  and those whose step lies before the items. In a change it is `0` when the last is done.

`agent_sub` opens what one of them says and does. That is a conversation as any other, with
`status`, `items`, `info`, `agents_running` and, when it is this one that asks, `ask`. Its first
prompt is what it was started with. What is new comes with the step beside the pane, by [the same
rules](#what-changed-in-it):

```
{"t":"agent_sub","pane":7,"item":"t1","status":{"type":"finished"},
  "items":[{"type":"message","id":"m9","markdown":"The cart has **three** lines."}]}
```

- `agent_older`, `agent_detail` and `agent_picture` take `"sub":"t1"` beside the `item` or
  `before`, which is then one of that conversation.
- One that a subagent started itself is a step there, and is opened by that step in the same way.
- It can be open without the conversation of its agent, and is closed on its own.
- `agent_sub` is refused with "nothing is known of what this subagent does" when it left no
  transcript, as one that did not start, and with "only 8 subagents can be open at once".
- Nothing can be said to a subagent: `agent_reply` is for the agent of the pane.
- Codex has none.

### Another agent like it

`agent_like` opens a tab in the window of the pane, in the folder where its agent works, and starts
the same program there with the same settings. It is a new conversation: nothing of the other one
goes with it, and that one is left as it is.

- NyX types the command into the shell of the new tab, so it stands there to be read:

  ```
  claude --model 'claude-opus-5-6[1m]' --permission-mode bypassPermissions --effort xhigh
  codex -m gpt-6.2-sol -a on-request -s read-only -c approvals_reviewer=user -c model_reasoning_effort=high
  codex -m gpt-6.2-sol --dangerously-bypass-approvals-and-sandbox -c model_reasoning_effort=max
  ```

- **What is not known is left out**, and is then as the program has it by itself. The model is given
  by its id, which the hooks and the transcript say; when only its name is known, as after a change of
  the model until the agent goes on, it is left out. So is a mode or an effort that is not among
  those of [`info`](#what-it-runs-with).
- **Of Codex** the approval policy, the sandbox and the effort come from [its rollout](agents.md#what-it-runs-with).
  An approval policy that `-a` does not take any more, as `untrusted`, is left out, and `danger-full-access` with it. Who is
  asked is said too: with `-a on-request -s workspace-write` alone Codex 0.180.0 reviews by itself. That and the effort have
  no option of their own, so they go with `-c`, for which Codex shows a warning that it is deprecated. Folders
  that were added, network access within the sandbox, and a profile are not taken over.
- **The reply comes once the tab is open**, before the agent runs. The pane is a `shell` in the
  workspace until the agent has started, most often after a second or two, and `agent_open` is refused for as
  long. Text for it is refused until the command was typed. Whether the agent then started
  is seen by its pane becoming an `agent`.
- **It is refused** when the pane is closed ("this pane is closed"), has no agent that runs ("there is
  no agent in this pane"), or is kept on the Mac, when the tab could not be opened within 6 seconds, for which
  the transcript may have to be read ("NyX is busy"), when the folder is not known or is gone, and when no
  tab could be opened ("no tab could be opened: …").

### Commands

What a person at the Mac gets from the menu of the agent when they type a `/`, and from that of Codex for a `$`, a
phone can ask for, and offer in the box for a reply:

```json
{"commands":[
  {"name":"/team:hello","about":"Greet the team","args":"[name]","source":"project"},
  {"name":"/compact","about":"Free up context by summarizing the conversation so far","args":"[instructions]","source":"builtin"},
  {"name":"/usage","aliases":["/cost","/stats"],"about":"Show cost, plan limits and activity","source":"builtin","opens":"menu"}
]}
```

- `name` is always there, and is what to send. It begins with `/`, or with `$` when it is a skill of Codex
  (`{"name":"$tidy-up","about":"Put the files of a folder in order","source":"skill"}`): a phone offers those with the
  sign that was typed. `about`, `args` and `aliases` are left out when there is nothing to say.
- `source` is `builtin`, `user` (the person has it for all projects), `project`, `plugin` or `skill`.
- `opens` is `menu` when the command, with nothing after it, opens something that is answered with keys in
  the terminal: show the terminal after sending it. It says nothing in the conversation.
- Those of the person come first, then those that are built in, each by name. There are at most 500, and no
  text is longer than 200 characters.
- **It is sent with `agent_reply`**, as any text: the name, whole, and after a space what goes with it. Pictures
  and files may go with it. `/cl` is refused when there is no such command: with Return the agent would run what its
  menu has lit for that, such as `/clear`. A name that nothing is like is sent, and the agent says that it does not know it.
  A `/` alone is refused too: the agent would run the first of its menu.
- **The same goes for the skills of Codex**: a `$` alone is refused there, and `$tid` when a skill such as `$tidy-up` is
  meant, as a part of a name calls none. With more after it, it is a text, and so are `$5`, `$HOME` and a `$` that
  is not the first character. In another agent a `$` is only a character.
- An agent that waits for an answer takes no command: the text is the answer.
- A text that begins with `!` is a command of the shell for the agent, as when it is typed at the Mac. A reply
  may be one. The first prompt of a [new session](#a-new-session) may not.
- Nothing of what a command tells the agent is ever sent, only what its file says of itself. It is refused for a
  pane that is kept on the Mac, and where no agent is.
- A Mac of before answers that it does not know the request.

How NyX finds them is in [Agents in a pane](agents.md#commands).

### Pictures in it

A prompt and a step say which pictures they have, when they have any:

```
{"type":"step","id":"i9","kind":"Read","title":"Read login.png",
  "pictures":[{"id":"i9:0","title":"login.png","source":"Read","width":1600,"height":1200}]}
```

- `source` is `Prompt` (the person put it there), `Read` (the agent read a file), `Tool` (a
  tool gave it back) or `Screenshot` (the same, and it is of a screen or a page). `title`,
  `width` and `height` are left out when they are not known.
- The picture itself is never sent with the conversation, only when a phone asks for it with
  `agent_picture`. `mime` is `image/jpeg`, `image/png`, `image/webp` or `image/gif`.
- The app on the Mac makes it as small as the phone wants it. The crate changes no picture: one
  of more than 2,359,296 bytes, which are 3 MiB of base64, is refused with an error that says so.
- Of a picture whose file was deleted the error is `this picture is not there any more`. Then the
  app for Android says that it is gone, and does not offer to try again.
- An app that does not know `pictures` passes over it. A prompt that is only a picture has an
  empty `text`.

### What changed in it

While a conversation is open, the Mac sends what is different from what it sent last:

```
{"t":"agent","pane":7,"status":{"type":"working","activity":"Running make"},"ask":null,
  "drop":1,"items":[{"type":"step","id":"i9","kind":"Run","title":"Ran make","result":"done"}]}
```

Each field is left out when there is nothing to say of it; `ask` is null when nothing is
asked any more, and [`info`](#what-it-runs-with) when nothing is known any more. These are the steps, in this order:

1. With `"reset":true` none of the items from before are left. The pane has another
   conversation, or so much is new that nothing of what the phone has is among it, or
   a prompt that waited was taken back.
2. The first `drop` items go. They made room, and are still a part of the conversation.
3. Each of `items` takes the place of the one with its id, or comes after all others.

As with the screens, this is found out as it is sent, from what was sent last to the
newest. A phone that falls behind misses nothing of what is there in the end.

The client in `crates/nyx-remote` gives the app the whole each time, and only the newest that
it has not taken: `{"t":"agent","pane":7,"view":{"status":…,"items":[…],"ask":…},"reset":true}`.
`reset` is there after `agent_open` too, and says that older items the app has read do not
belong before these. Without it they do, and so do those that went by `drop`. Of a subagent it is
`{"t":"agent_sub","pane":7,"item":"t1","view":{…},"reset":true}`.

## Pictures and files from a phone

A Mac with the feature `upload` takes pictures from a phone: a photo or a screenshot for the agent
in a pane, or for whatever takes a path in a terminal. One with `upload_files` takes any other file
too, such as a PDF or a Word document. The phone sends it first, gets a word for it, and then says
what becomes of it.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"upload_begin","id":2,"kind":"image","name":"Login.png","mime":"image/png","size":183204,"sha256":"<64 hex digits>"}` | Says what comes. `size` is in bytes, `sha256` is of all of them, and `name` is only to be shown and may be left out | `{"upload":"u1"}` |
| `{"t":"upload_begin","id":2,"kind":"file","name":"Plan Q3.pdf","mime":"application/pdf","size":48211,"sha256":"<64 hex digits>"}` | The same for a file. It has to have a `name`. `mime` is what the phone takes it for: nobody goes by it, and it may be left out | `{"upload":"u1"}` |
| `{"t":"upload_chunk","id":3,"upload":"u1","seq":0,"data":"<base64>"}` | The next bytes. `seq` is 0 for the first part and one more for each after it | |
| `{"t":"upload_end","id":4,"upload":"u1"}` | That was all of it | `{"file":"9f3c…","width":1080,"height":2400}`, or of a file `{"file":"9f3c…","name":"Plan Q3.pdf","size":48211,"kind":"file"}` with the name as it is shown |
| `{"t":"upload_cancel","id":5,"upload":"u1"}` | Forgets what came of it. It is `ok` also when there is no such upload | |
| `{"t":"agent_reply","id":6,"pane":7,"text":"The button is cut off","files":["9f3c…"]}` | Gives the agent the pictures, the files and the text, with Return. The text may be empty, and there are up to 4 of both together | |
| `{"t":"term_paste_file","id":7,"pane":7,"file":"9f3c…"}` | Pastes the path into the terminal, without Return | |

- With the `kind` `image`, `mime` is `image/png`, `image/jpeg`, `image/webp` or
  `image/gif`. A phone turns a HEIC into one of these. What the first bytes say has to be the same.
- With the `kind` `file` it can be anything, a picture too: it stays a file then. Only its size and
  its SHA-256 are looked at.
- A picture has at most 12 MiB and a file 32 MiB, neither is empty, and a part has at most 512 KiB before it is base64. Everything else
  that the phone asks for waits behind a part, so smaller ones are better: the client in the crate
  sends 256 KiB at a time, three of them ahead of the replies.
- A part that comes out of turn, is too long, or is more than was said ends the upload, and so does an
  `upload_end` when bytes are missing or the SHA-256 is another. The error says which. The phone
  begins again then.
- One connection has 2 uploads under way at most, and all together have 4. One of which nothing comes for 30
  seconds is let go, and so are those of a connection that ends. The bytes are in memory until
  all of them are here, 128 MiB at the very most, and take only the room of what came. Where all 4 are under way, the oldest
  that the same phone began on an earlier connection makes room: that one is most likely dead.
- `upload` is a word of this connection. `file` is one of the app, good on every
  connection for as long as the app keeps the picture or the file. Nobody can guess it, and it says nothing of where the
  file is. No request has a path in it, and the `name` of a picture is cut to one line of 64 characters and never
  used as one.
- Of the `name` of a file only the last part of a path is kept, without what turns the direction of a
  text or cannot be seen, so that `a<U+202E>gnp.exe` does not pass for a picture. It is cut to 80
  characters and keeps its ending. When nothing is left, the file is refused.
- The app can refuse at `upload_begin`, before anything is sent, and again when the picture is used.

### What may be sent

`hello` says it, so that a phone can refuse what is too large before it sends any of it:

```json
{"mac":"Studio","nyx":"0.1.0","proto":1,"features":["agent","upload","upload_files"],
  "limits":{"picture":12582912,"file":33554432,"reply_files":4,"uploads":2}}
```

`picture` and `file` are in bytes, `reply_files` is how many go with one text, and `uploads` how many are
under way at once. A Mac without `upload_files` has no `file` there, and refuses the kind `file`. One from
before there were files has no `limits` at all: it takes pictures of 12 MiB. An app that knows neither
passes over both, and its pictures go as they always did.

### What NyX does with a picture

- It writes the picture to `~/Library/Caches/Nyx/phone-uploads/<random>/<name>.<ext>`, which only your user
  can read. The name has letters, digits and `-` alone, made of what the phone called it (a Latin letter loses its accents), and the ending is
  that of what the picture is. NyX deletes one after 7 days, as it starts and when the next one comes, and the oldest
  before that when all of them have more than 200 MiB.
- `file` is good until NyX quits. After that, or once the picture was deleted, the phone is told to send it again.
- **An agent** gets the path of each picture as a paste of its own, then the text as another, then Return.
  Claude Code takes such a path for the picture and has `[Image #1]` in its prompt, and so does Codex by its source, which was not
  tried. NyX goes on when that shows, or after 1.5 seconds without it: the path is in the prompt
  then, for the agent to read. All of it has 15 seconds, so a phone waits for 20.
- It is refused where a text would be: with no agent in the pane, or when it is kept on the Mac. An agent that works
  takes it, and has it wait as it does with text. One that asks something does not, as an answer has no room for a
  picture. When something goes wrong after the first paste, the error says that the picture may be
  in the prompt.
- **A terminal** gets the path, in quotes where a shell needs them, and no Return.
- With **Let phones send pictures and files** off, all of this is refused, also for a picture that is there already. The
  error names the switch.
- What the agent made of a picture is in its [conversation](#the-conversations-of-the-agents), with the picture. The agent
  keeps a copy of its own there, which NyX does not delete.

### What NyX does with another file

All of that holds, but for this:

- **NyX never looks into it**, and never opens, shows or runs it. No kind is refused: a script is a text to
  an agent.
- **It has its own name, in a plain form.** `Plan Q3.PDF` is `~/Library/Caches/Nyx/phone-uploads/<random>/Plan_Q3.pdf`,
  so an agent that gets several can tell the invoice from the contract. The name has ASCII letters, digits,
  `-`, `_` and `.` alone. A Latin letter loses its accents, so `Thư gửi.docx` is `Thu_gui.docx`, and each run of anything else is one `_`. It begins with no dot or dash and has at most 60 characters
  before the ending. The ending stays, in small letters, when it is 1 to 10 letters and digits: programs go by
  it. Without such an ending the dots become `_` too. Where no letter or digit is left, as of `請求書.pdf`, it is
  `phone_file.pdf`. What the phone called the file is written beside it as an extended attribute, to be shown.
- **It is in quarantine**, as a download of a browser is (`com.apple.quarantine`), and has the mode 0600. So a
  double-click in the Finder has macOS warn or check first. To read it, as an agent does, is as ever.
- **An agent** gets the pictures first, each by itself, then the files with the text, as one paste and one
  prompt. Each file is a line of its own before the text, `@` and the path:

  ```
  @/Users/sam/Library/Caches/Nyx/phone-uploads/4be1…/Plan_Q3.pdf
  Sum this up
  ```

  Claude Code reads a text file that is mentioned like this by itself. A path without `@` it has to
  ask for first, as the file is not in the folder it works in. For a PDF or a Word document it asks in both
  forms, unless its mode lets it read. The line always ends: right after a mention Claude Code offers files, and
  Return would take one of those instead of sending the prompt. Codex gets the same, which was not tried.
- **The conversation** has the files beside the text, and the text without those lines:
  `{"type":"prompt","id":"p1","text":"Sum this up","files":[{"name":"Plan Q3.pdf","size":48211,"kind":"file"}]}`.
  `size` is missing once the file was deleted, and `name` is the plain one then, `Plan_Q3.pdf`. An app that does not know
  `files` passes over it. A file cannot be read back from the Mac.

## The repositories

A Mac with the feature `git` has the repositories of its open tabs, as its Git panel shows
them. `repo` is the `id` of one. The names are those of `Git.kt` in the app.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"git_repos","id":2}` | Reads which there are | `[{"id":"r1","name":"shop","folder":"~/shop","branch":"main","agent":"claude"}]`. `branch` is null on a detached HEAD, and `agent` left out without one |
| `{"t":"git_status","id":3,"repo":"r1"}` | Reads what changed | `{"files":[…]}` |
| `{"t":"git_refresh","id":4,"repo":"r1"}` | Has the Mac read it again, and replies when it has | |
| `{"t":"git_diff","id":5,"repo":"r1","path":"src/a.rs","staged":false}` | Reads what changed in a file: what is staged of it, or what is not | `{"path":"src/a.rs","hunks":[…]}`, and `truncated` or `binary` when it is so |
| `{"t":"git_stage","id":6,"repo":"r1","paths":["src/a.rs"]}` | Stages these files, from 1 to 5,000 | |
| `{"t":"git_unstage","id":7,"repo":"r1","paths":["src/a.rs"]}` | Takes them back | |
| `{"t":"git_discard","id":13,"repo":"r1","paths":["src/a.rs","new.txt"]}` | [Discards](#discarding-changes) what is not staged of these files, from 1 to 1,000 | `{"discarded":2,"undo":"1800000000-1a2b3c4d","kept_until":1801209600}` |
| `{"t":"git_undo_discard","id":14,"repo":"r1","undo":"1800000000-1a2b3c4d"}` | Takes that back | |
| `{"t":"git_commit","id":8,"repo":"r1","message":"Fix it"}` | Commits what is staged | `{"type":"done","id":"4f2a91c","summary":"Fix it","files":2}`, or `{"type":"refused","what":"A hook refused.","words":"lint: 1 error"}` |
| `{"t":"git_write_message","id":9,"repo":"r1"}` | Has the agent there write a message for what is staged | The message, a string |
| `{"t":"git_ask_to_mend","id":10,"repo":"r1","refusal":{"what":"…","words":"…"}}` | Hands what git said to the agent there | |
| `{"t":"git_watch","id":11,"repo":"r1"}` | Sends the status now and whenever it changes. Without `repo`, the list of repositories. Again, it sends it again. After an error it is not watched | |
| `{"t":"git_unwatch","id":12,"repo":"r1"}` | Sends it no more. Without `repo`, the list, and only that | |

That git or a hook does not commit is a result, not an error: `what` says it in a sentence,
and `words` are what they printed. An error means that it was not even tried.

| | Fields |
| --- | --- |
| File | `path`, `kind` (`Modified`, `Added`, `Deleted`, `Renamed`, `Untracked` or `Conflicted`), `staged`, `added`, `removed`, `from` for one that was renamed, and `discard` (`restore` or `remove`) for one that [can be discarded](#discarding-changes) |
| Hunk | `oldStart`, `newStart`, `section` if git names one, `lines` |
| Line | `kind` (`Context`, `Added` or `Removed`), `old`, `new`, `text`. `old` is null for one that was added, `new` for one that was removed |

### Discarding changes

A Mac with the feature `git_discard` discards a change that is not staged. A phone asks the person
first, and `discard` of the file says what to tell them:

| `discard` | What becomes of the file |
| --- | --- |
| `restore` | It goes back to what is staged of it, or else to the last commit. One that was deleted is there again |
| `remove` | It is new to Git, and is removed |
| not there | NyX does not discard it: it is staged, has conflicts, was renamed, or is a submodule or a repository of its own |

- What is staged is never touched. Of a file that is staged in part, `git_status` has two entries:
  only the one with `staged` false has a `discard`.
- All of the `paths` are discarded, or none. Each has to be one that `git_status` lists, as it is
  written there.
- What is lost is kept on the Mac for 14 days: `kept_until` says when these are over, in seconds since
  1970. It goes sooner when what is discarded later needs its room, as 200 MB are kept in all.
- `git_undo_discard` puts all of it back, or nothing. It works once, and only while the files are as
  the discard left them.
- The status is sent again after both to who watches it.

An error is a sentence for the person. These are all of them, where `src/a.rs` stands for the file:

| `error` of `git_discard` | |
| --- | --- |
| `src/a.rs is staged: unstage it first` | Nothing of it is unstaged |
| `src/a.rs has no changes to discard` | It is not in the status any more, or was never |
| `src/a.rs is ignored by Git, and NyX does not discard it` | |
| `src/a.rs has conflicts: resolve them first` | |
| `src/a.rs is a submodule: discard its changes in its own folder` | |
| `src/ is a repository of its own: NyX does not remove it` | |
| `src/a.rs is in src, a repository of its own: discard it there` | |
| `src/a.rs was renamed, which NyX does not discard: stage it, or rename it back` | Of `git add --intent-to-add` |
| `src/a.rs is new to Git and has nothing to go back to: stage it, or unstage it first` | The same |
| `There is a folder where src/a.rs was: move it away first` | |
| `src is not a folder any more, so src/a.rs has no place: move it away first` | |
| `src/a.rs is behind src, a link that NyX does not follow` | |
| `src/a.rs is neither a file nor a link, and NyX cannot keep it` | |
| `These files have 73 MB, and NyX keeps at most 50 MB of one discard: choose fewer` | |
| `A commit is being made in this repository: try again when it is done` | One that NyX makes, with its hooks |
| `Git is at work in this repository (it has an index.lock): try again when it is done` | Any other |
| `src/a.rs changed just now, so nothing was discarded` | |
| `…. Nothing was discarded` | Git failed, and said this |

| `error` of `git_undo_discard` | |
| --- | --- |
| `src/a.rs changed after it was discarded, so nothing was put back. What was discarded is kept in ~/Library/Caches/Nyx/discarded/…` | |
| `What was discarded is not kept any more: it was put back, is older than 14 days, or made room for newer` | Also for an `undo` of another repository |

A disk that is full or cannot be read has its own words in both. How the Mac does it is in
[Git panel](git.md#discarding-changes).

### Watching them

What is watched comes as a whole each time, right after the reply and then when it is
different:

```
{"t":"git_repos","repos":[…]}
{"t":"git_status","repo":"r1","status":{"type":"ready","value":{"files":[…]},"readAt":1800000000}}
{"t":"git_status","repo":"r1","status":{"type":"failed","message":"the disk is gone"}}
```

- `status` is a `Loaded` of the app. The Mac never says `loading` or `stale`: those are for
  the app to say. After `failed` it can go on showing what it had, as `stale`.
- `readAt` is when the Mac read it. A status that is the same is not sent again, so the
  reply to `git_refresh` is what says that it still holds.
- When the list of repositories cannot be read, nothing is sent and it is read again.
- `added` of an untracked file is how many lines it has. A binary file, and a new one of more than
  2 MiB, has 0 of both, as the app has no way to be told that it is not known.
- A diff that is cut has `truncated`, also when only one of its lines was. A status has no
  place for that in the app: files after the first 5,000, or after 2 MiB, are not in it, and
  nothing says so.

## The reviews

A Mac with the feature `findings` has its reviews and what they found. The names are those
of `Findings.kt` in the app. `finding` and `review` are ids, and no two findings have the
same, of whichever review.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"findings_reviews","id":2}` | Reads the reviews | A list of them, the newest first |
| `{"t":"findings_refresh","id":3}` | Has the Mac read them again, and replies when it has | |
| `{"t":"findings_lines","id":4,"finding":"f1"}` | Reads the lines it is about, as they were reviewed when it is stale | `{"hunk":{…},"stale":true}`, with a [hunk](#the-repositories) as in a diff. `stale` is left out when it is not |
| `{"t":"findings_lines_now","id":5,"finding":"f1"}` | Reads what is in the place of a stale one now | The same |
| `{"t":"findings_repair_diff","id":6,"finding":"f1"}` | Reads what a repair changed | A diff, as of `git_diff` |
| `{"t":"findings_acknowledge","id":7,"finding":"f1"}` | Says that it is so, and stays | |
| `{"t":"findings_dismiss","id":8,"finding":"f1"}` | Says that it does not matter | |
| `{"t":"findings_reopen","id":9,"finding":"f1"}` | Opens it again | |
| `{"t":"findings_agents","id":10}` | Reads who can take a request, the best choice first | `[{"pane":11,"name":"claude","note":"In shop"},{"pane":null,"name":"New agent","note":"Opens a tab"}]` |
| `{"t":"findings_repair_text","id":11,"findings":["f1","f2"]}` | Reads the request to repair these, from 1 to 500, as an agent would get it | A string |
| `{"t":"findings_ask_repair","id":12,"findings":["f1"],"pane":11,"note":"Gently"}` | Sends that request to the agent in the pane, or to a new one when `pane` is null or left out. `note` may be, too | |
| `{"t":"findings_ask_review","id":13,"pane":null,"note":null}` | Asks for a review of the changes in the same way | |
| `{"t":"findings_review_again","id":14,"finding":"f1"}` | Has the reviewer look at a stale one again | |
| `{"t":"findings_continue_review","id":15,"review":"r1"}` | Goes on with a review that stopped early | |
| `{"t":"findings_watch","id":16}` | Sends the reviews now and whenever they change. Again, it sends them again. After an error they are not watched | |
| `{"t":"findings_unwatch","id":17}` | Sends them no more | |

| | Fields |
| --- | --- |
| Review | `id`, `title`, `subject`, `repo` (the id of a repository) if that is open, `reviewers`, `state` (`Running`, `Finished` or `Stopped`), `at` (seconds since 1970), `filesRead`, `files`, `findings` |
| Finding | `id`, `reviewer`, `severity` (`Critical`, `High`, `Medium` or `Low`), `title`, `text`, `path`, `start`, `end`, `side` (`Old` or `New`), `status` (`Open`, `Acknowledged`, `Assigned`, `Dismissed` or `Resolved`), `assignee`, `stale`, `repair` (`by`, `at`, `note`), `check` (`passed`, `by`, `note`) |

What is as usual is left out: the `state` when it is `Finished`, the `side` when it is `New`,
the `status` when it is `Open`, `stale` when it is not, a list of `findings` with nothing in
it, and what would be null. Only the `pane` of a new agent is written as null.

```
{"t":"findings","reviews":{"type":"ready","value":[…],"readAt":1800000000},"agents":[…]}
```

`reviews` is a `Loaded`, as the status of a repository is. `agents` is what `findings_agents`
gives: the app shows them without waiting, so it has to have them before it is asked. They
are empty when they could not be read.

When the reviews are more than may be sent, the oldest are left out, and the last findings of
the oldest one that is there. The app has no place to say so, and nothing does.

## The Councils

A Mac with the feature `council` has its Councils, in which agents settle something together
and the person decides what they cannot. Both ends have to name it: a phone without `council`
in its [`knows`](#what-a-phone-knows) is refused each of these and is sent nothing, and an app
asks nothing of a Mac that does not have the name.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"council_watch","id":2}` | Sends the list of Councils now and whenever it changes | |
| `{"t":"council_watch","id":3,"council":"cn_7k2m9p4x","branch":"f1"}` | Sends that one in the same way, as the branch has it. Left out it is `main` | |
| `{"t":"council_unwatch","id":4,"council":"cn_7k2m9p4x"}` | Sends it no more, or the list when `council` is left out | |
| `{"t":"council_turns","id":5,"council":"cn_7k2m9p4x","decision":"d3","before":88,"count":20}` | Reads the turns about a point just before the one with that `seq`, or the newest without `before`. An empty `decision` is the open talk | `{"decision":"d3","turns":[…],"more":true}` |
| `{"t":"council_thing","id":6,"council":"cn_7k2m9p4x","thing":"e1","from":0,"max":65536}` | Reads one thing in full, such as `d3`, `e1`, `t1` or `plan`, piece by piece | `{"id":"e1","from":0,"bytes":1204,"part":"…"}`. All parts together are JSON |
| `{"t":"council_act","id":7,"council":"cn_7k2m9p4x","op":"op_…","made":1790000000123,"do":"pause"}` | Does something for the person. `op` names this one intent, and `made` is when it was tapped, in milliseconds since 1970. `branch` is as above | [An answer](#an-act), also when it is refused |

```
{"t":"councils","councils":{"type":"ready","value":[{"id":"cn_7k2m9p4x","seq":88,"title":"…","phase":"discussion","need":{"is":"decide","on":"d3","waits":6,"of":1}}],"readAt":1800000000}}
{"t":"council","council":"cn_7k2m9p4x","view":{"type":"ready","value":{…},"readAt":1800000000}}
```

Both have a `Loaded`, as the status of a repository is, and only the newest of each is sent. What is in it is made by
`nyx-council`, in [`src/wire/phone.rs`](../crates/nyx-council/src/wire/phone.rs): the crate of the
remote knows none of the rules and passes it on. It puts the Council for which most waits first. In
the list what is usual is left out: `need` when nothing is asked, and `paused` and `closed` when they are not so.

A Council with a pane that is kept on the Mac is in no list, and every request for it is refused as
if there was none.

### An act

`do` is what the rules call it, such as `"pause"` or
`{"rule":{"decision":"d3","revision":{"n":2,"hash":"9f2c41…"},"yes":true}}`. What binds names the wording or the
plan that the person had in front of them, by its whole hash.

```
{"ok":true,"seq":89}
{"ok":false,"error":"stale","say":"The plan is another one now, so nothing was approved. Look at what changed.","now":{"plan":"7be2…","n":3,"changed":["d3"]}}
```

`again` is there when it was done before under the same `op`, `revision` when the act made a wording, and
`retry` when the same may be sent once more. A reply that is not `ok` means that the act never came to the rules.

### When no answer comes

A tap just before the link goes may have arrived or not. `CouncilTaps` keeps each until there is an
answer, and the app keeps that over its own end:

1. Before it is sent, it is kept with its `op`.
2. Without an answer it is *lost*. Nothing sends it again by itself.
3. The link is back, and the state of the Council comes first. What was done after all goes now. What names
   something that is in force no more is *stale*, and cannot be sent again.
4. For the rest the person is asked. Sent again it has the same `op`, so it is done once.
5. After a day the Mac takes it no more: `old`. If the person still wants it, it is a new act with an `op` of its own.

## Looking at the Mac

A Mac with the feature `look` sends pictures of a pane, of a window of NyX or of a whole
screen, takes clicks and text for a web page, and passes on [notes](#notes) with a picture that
something on the Mac sends.

- **A page** is shown as large as it is in its pane, also when its tab is behind another one. What
  the person does in it from the phone is done as with the hand: an agent that drives the page
  goes on, and its references stay as they were. A tap at a field gives it the
  keys, and text goes to the field that has them. Back, forward and reload take the page from
  the agent for that moment and give it back.
- **A window** is what NyX draws, with the pages in their places. macOS is not
  asked for that, so it needs no permission. It is seen also when something covers it.
- **A screen** needs macOS 14, the switch and the permission of macOS.

### What leaves the Mac

A picture has in it whatever is there to see. That of a screen has every app on it, with
notifications and what other people wrote to you. It goes to a paired phone only, over the
encrypted channel, only when that phone asks for it or while it watches, and no copy is kept
once it is sent. These are the rules for the app on the Mac, as the crate cannot know:

- **A private web page is never offered**, and never shot: the id comes from the phone, and may
  be that of one that is private or became so. A picture of a window or a screen that would
  show one is refused, or has nothing in its place. NyX refuses the window as long as a
  private tab is open in it, as its title and address may show, and the screens as long as one is
  open anywhere.
- **A pane that is kept on the Mac** is dealt with in the same way: no picture of its window, nor of
  a screen while it is open.
- **A code that pairs a phone** is in no picture: while the Phone panel shows one, its window is refused and
  so is every screen. While `nyx remote pair` waits, all windows and screens are, as it prints one in some
  terminal. Whoever has one phone would have as many as they like.
- All of that is asked again once the picture is there, as it can take seconds.
- Windows and screens are only to look at. What is done to one is refused, with words that
  say so. So is what is done to a private page.
- The error of a refusal reaches the phone as it is, for the person to read. It says what to do:
  `NyX needs Screen Recording permission on this Mac`.
- The app scales the picture to what the phone asked for. The crate changes none.

**For [`usage`](#usage)** two things leave the Mac, and each only when a phone asks for it:

- **To the phone** go, for each agent, how much of each limit is used in percent, how long its window is and when it is over, the name of the
  model that it is for, what the vendor calls the subscription, and when and from where NyX knows it. No name, email, account or
  organisation goes there, no number of tokens, no amount of money, and nothing of a login. What a status line says in a pane that is
  [kept on the Mac](agents.md#what-leaves-the-mac) is not taken.
- **To the vendor** goes the login that its own agent keeps on this Mac, as that agent sends it itself: that of Claude Code to
  `api.anthropic.com`, and that of Codex, with the id of its account, to `chatgpt.com`. It goes nowhere else, and over TLS only; no redirect is followed. NyX
  reads it for that one question, and has it in memory only. It is in no file, no log and no error, and NyX never renews
  or changes it. The vendor is told that NyX asks, and its version. It is about the account and not about a pane, so keeping a
  pane on the Mac changes nothing of it. `ask_usage = false` in the [config file](configuration.md) turns it off: then no login is read and no
  vendor asked.

### What a phone asks

`target` is `{"type":"pane","id":7}`, `{"type":"window","id":1}` or `{"type":"screen","id":2}`.
`max` is the longest side of the picture that the phone wants, from 1 to 8,192 pixels.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"look_targets","id":2}` | Reads what can be looked at now | `[{"type":"pane","id":7,"title":"Shop","kind":"web","url":"https://shop.test/cart"},{"type":"window","id":1,"title":"shop"},{"type":"screen","id":2,"name":"Built-in","width":3024,"height":1964}]` |
| `{"t":"look_shot","id":3,"target":{…},"max":1600}` | Takes one picture | A [shot](#a-shot) |
| `{"t":"look_watch","id":4,"target":{…},"max":1200,"every":2000}` | Sends a picture now, and another when it looks different, at most one in `every` milliseconds. Without `every` that is 2,000; less than 500 is 500. Again, it sends it again, as is asked for now. After an error it is not watched | |
| `{"t":"look_unwatch","id":5,"target":{…}}` | Sends it no more. The end of the connection does the same for all | |
| `{"t":"look_tap","id":6,"target":{…},"x":0.5,"y":0.25}` | Clicks at this place of the picture: `x` from the left and `y` from the top, each from 0 to 1 | |
| `{"t":"look_scroll","id":7,"target":{…},"dx":0,"dy":0.5}` | Scrolls on, here by half the height of the picture. Less than 0 is back; each is from −10 to 10 | |
| `{"t":"look_text","id":8,"target":{…},"text":"sam"}` | Types into what has the focus on the page | |
| `{"t":"look_key","id":9,"target":{…},"key":"Enter"}` | Presses `Enter`, `Backspace`, `Tab`, `Esc`, `Up`, `Down`, `Left` or `Right` | |
| `{"t":"look_nav","id":10,"target":{…},"do":"back"}` | Goes `back` or `forward`, or does a `reload` | |

`kind` is `web` for a page, which is the only one that can be tapped, `terminal`, or a word
that a phone may not know. `url` is where a page is: the scheme and the host, and the path only of one on the Mac itself or in
a private network (`localhost`, names without a dot or that end with `.local`, `.internal` or `.test`, private
addresses and those of Tailscale), as the path of a link to choose a new password is as good as one. The query
and the fragment are never sent, nor a name and password. It is left out for
what is not of the web, while phones may not see the pages, and by an older NyX. A page that is
private or kept on the Mac is not in the list.

### A shot

```
{"mime":"image/jpeg","data":"<base64>","width":1200,"height":780,
  "taken":1800000000123,"of":{"width":2880,"height":1872}}
```

`mime` is `image/jpeg`, `image/png` or `image/webp`. `width` and `height` are those of this
picture, and `of` is how large that is which it shows. `taken` is in milliseconds since 1970.

What is watched comes like this:

```
{"t":"look","target":{"type":"pane","id":7},"shot":{…}}
{"t":"look_failed","target":{"type":"pane","id":7},"error":"NyX needs Screen Recording permission on this Mac"}
```

- `look_failed` says that no picture can be taken now, once for each reason. The Mac goes on
  trying, and a `look` comes when there is one again. So `look_watch` itself is `ok` also when
  the first picture fails.
- A picture that shows the same as the last one is not sent, whenever it was taken.
- Of each target only the newest picture waits for a phone that is slow.
- The app is asked for pictures on a thread that does nothing else, and only while a phone
  watches. Phones that watch the same in the same size share them.
- When the app says that something looks different (`Server::look_changed`), the next picture
  is taken at once, but not within 500 milliseconds after the last. NyX says so when a page
  came or finished loading, and when it did what the phone asked for.
- `Server::looks` says which phone looks at what, for the person at the Mac. A phone that gets only errors is not in it.

### Notes

Anything on the Mac can show the phones something: an agent how far it is, a script what came
out. [`nyx remote show`](command-line.md#show-something-on-the-phones) hands it to NyX and that to
`Server::show`, and the phones that watch the notes get it at once.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"notes_watch","id":11}` | Sends the notes there are, the newest last, and those that come. Again, it sends them again | |
| `{"t":"note_picture","id":12,"note":1800000000123,"max":1600}` | Reads the picture of a note | A [shot](#a-shot), where `taken` is when the note was sent, and `of` how large the picture was. Its `mime` can be `image/gif` too |
| `{"t":"notes_clear","id":13}` | Has the Mac forget all notes, for every phone. What another phone shows already stays there | |

```
{"t":"note","note":{"id":1800000000123,"title":"Login page","text":"The button is blue now",
  "pane":7,"at":1800000000,"picture":{"width":1280,"height":800}}}
```

- `text`, `pane` and `picture` are null when there is none. `at` is in seconds since 1970. A
  later note has a higher `id`, also after NyX was started again, so one that a phone has already
  is known by it.
- The Mac keeps the last 20 in memory, and fewer when their pictures have more than 64 MiB
  together. They are gone when the remote is turned off or NyX quits. The picture of a note that
  is not kept is refused.
- NyX takes none from a pane that is [kept on the Mac](agents.md#what-leaves-the-mac), and forgets
  those it has when a pane becomes one (`Server::forget_notes`).
- A picture is a PNG, JPEG, WebP or GIF of at most 20 MiB. Anything else is refused as it is
  handed in, so no other file gets to a phone by mistake.
- A phone that is slow misses the notes that were dropped before it could take them.
- The app scales the picture (`Host::scale`). When it has no way to do that, the picture is sent
  as it is, whatever `max` says, if it is small enough to be sent.

## Limits and times

| | |
| --- | --- |
| Connections at once | 8 |
| of them not yet known | 4 |
| of them from one phone | 3; one more closes its oldest |
| Wrong codes in ten minutes | 12, then nobody pairs |
| Longest message | 4 MiB; 4 KiB before the phone is known |
| Replies that wait to be sent | 64, and 32 MiB together, or a single longer one |
| Panes that one connection has open | 8 |
| Conversations that one connection has open | 32 |
| Conversations of subagents that one connection has open | 8, beside those |
| Items of a conversation, open or in one reply | 200, and 1 MiB together |
| What was said at once, a command, an excerpt | 32 KiB, then it is cut |
| A title, a note, an option, a line of a diff | 4 KiB, then it is cut |
| Options of a choice | 32 |
| Pictures of one item | 32 |
| A picture, as it is sent | 2,359,296 bytes, which are 3 MiB of base64 |
| The longest side that a phone can ask for | 8,192 pixels |
| Pictures that are told of in a screen, or in a reply with history | 100 |
| The id of one | 128 bytes, or it is not told of |
| Pixels of the pictures that are read | 200 million, and so many at the same time for all phones together |
| What a command printed | the last 512 KiB |
| Lines of a diff | 5,000, and 1 MiB together |
| Things that one connection watches, such as a status | 32 |
| Things that one connection watches with `look_watch` | 2 |
| of them for all connections together | 4; what several watch counts once |
| Things that are offered to be looked at | 200 |
| Notes that are kept | 20, and 64 MiB of pictures together |
| The picture of a note, as it is handed in | 20 MiB |
| Repositories | 200 |
| Files in a status, or named at once | 5,000 |
| A status, or another list | 2 MiB |
| A path, the id of a repository | 4 KiB |
| What git or a hook printed | the last 64 KiB |
| Message of a commit, a note with a request | 64 KiB |
| Reviews | 50, and 2 MiB together |
| Findings of a review, or named at once | 500 |
| Agents that can be asked, reviewers of a review | 100 |
| Councils in the list | 50, those for which most waits |
| A whole Council | 64 KiB, or it is not shown; those of NyX have less than 40,000 bytes |
| Turns of a discussion in one reply | 20, and 1 MiB together |
| A piece of a long text of a Council | 64 KiB |
| An act in one | 64 KiB, and 80 bytes for a name in it |
| Acts that a phone keeps without an answer | 32 |
| Text of a request to repair | 512 KiB, then it is cut |
| Requests that take long, under way for one connection | 4, and 4 that start a session |
| of them for all together, with those whose connection is gone | 16, and 16 that start a session |
| Text for an agent, also the first prompt of a session | 64 KiB |
| Name of a tab | 64 characters; more than 4 KiB are refused |
| Models of a program that are offered | 64 |
| of them, that agents ran with; of the config file; of the files of Codex | 20 each |
| Folders that a session can begin in | 500 |
| Limits that are told of one agent | 32 |
| Questions to a vendor about them | one in 5 minutes, or in 30 seconds when the person wants to see it anew, for all phones together |
| Wait for its answer, and for the person to let NyX read the login | 10 seconds, and 30 |
| Folders with projects | 16 of the config file, and 16 from phones |
| Path of one, as a phone sends it | 1 KiB |
| Wait for what is in them, and for the folders that are open | 2 seconds for all together |
| Folders that are looked at at once | 64 with projects, 64 that are open, and 8 that phones want to add |
| Wait for an agent to take its first prompt | 2 minutes |
| Id that a phone sends | 1 KiB |
| Text to type | 4 KiB |
| A picture from a phone | 12 MiB, in parts of at most 512 KiB |
| Another file from a phone | 32 MiB, in such parts |
| Name of one, as it is shown | 80 characters, of a picture 64 |
| Pictures and files under way | 2 for one connection, 4 for all together |
| Pictures and files with one text for an agent | 4 |
| Text to paste | 256 KiB |
| Lines of history in one reply | 500 |
| Columns and rows that a phone can give a terminal | 1 to 1,000 |
| From the connection to `hello`, or to the end of pairing | 10 seconds, however little comes at a time |
| Longest silence, either way | 45 seconds without a whole frame |
| Longest wait for the next part of a picture or file | 30 seconds, then the upload is let go |
| From pairing to the first connection of a phone | 10 minutes, then it is not paired |
| `ping` of an idle phone | every 15 seconds |
| Looks at the workspace | at most 5 a second for all phones together, and none while no phone watches. A phone that begins to watch does not wait for its first |
| Looks at a repository, at the reviews, or at a Council | at most 5 a second for each, for all phones together, and none while no phone watches it |
| Pictures of what a phone watches | one in 500 milliseconds at most, in 2 seconds when it does not say. None while no phone watches |
| Looks at the screen of a pane | at most 30 a second for all phones together, and always one after the last change. None while no phone has it open |

## Where the paired phones are stored

In one JSON file, at the path that the app gives as `Options::store`:

```json
{
  "version": 1,
  "devices": [
    { "id": "<32 hex digits>", "name": "Pixel 9", "key": "<64 hex digits>", "paired_at": 1800000000, "last_seen": 1800003600 }
  ]
}
```

The keys are in it as they are, so only you can read it (mode `0600`). It is
written beside itself and then put in place, so it is never there in part. A phone
is told its key only once the file has it.

When the file is there and cannot be understood, the server does not start and
does not touch it: to go on without it would unpair every phone. Without the
file, no phone is paired. A device that did not come with its key yet has `"awaited": true`.

The phone stores its own half: the id and the key of `Paired`, the name of the Mac
and where it answered.

## How NyX uses it

`Remote` in [`src/app/remote.rs`](../src/app/remote.rs) has the server while the
remote is on. What needs no window is in [`src/remote/`](../src/remote), where it is tested.

- **Threads.** The server calls its `Host` on threads of its own. That is `Link` in
  [`src/remote/host.rs`](../src/remote/host.rs): it sends an event to the thread of
  the windows and waits for the answer, 2 seconds, 6 for an answer to an agent and for a
  picture of what is looked at, or 15 for an answer with pictures or files.
  The thread of the windows never waits for the server while that waits for
  it: before the server is stopped, `Link::end` has all of them give up. What was asked
  too long ago is not done any more, as the phone was told that it failed.
- **The route** in Tailscale is made and taken away by one thread
  ([`src/remote/route.rs`](../src/remote/route.rs)), which runs `tailscale` with 5 seconds for each
  answer. NyX waits for it only as it quits, for at most 2 seconds. The port is written into
  `remote-route`, beside the paired phones, while there is a route. So the one of a NyX that
  crashed is taken away at the next start when the remote is off then, and one that you
  made yourself never is.
- **The workspace** is made when the server asks for it
  ([`src/app/remote/snapshot.rs`](../src/app/remote/snapshot.rs)), from what NyX knows
  already. `App::remote_changed` tells the server that something may be different. It is
  called where a tab, a title, a folder, a branch, a page or the focus changes and
  where a command starts or ends, not for output. The server asks at most five times a
  second, and only while a phone watches.
- **The terminals** are read on the threads of the server, from the panes that
  `App::keep_screens` ([`src/app/remote/terminals.rs`](../src/app/remote/terminals.rs)) lists for
  them. [`src/remote/screen.rs`](../src/remote/screen.rs) makes runs of the rows, with the
  terminal locked for that long only, and waits up to 200 ms for a program that draws its
  screen in one go. `App::screen_changed` is called for all output. A key becomes the bytes that
  it sends on the Mac in [`src/remote/keys.rs`](../src/remote/keys.rs).
- **The pictures in them** ([`src/remote/inlaid.rs`](../src/remote/inlaid.rs)) come from where the
  renderer has them. With the terminal locked only their places are read. The pixels are shared,
  not copied: a thread of the server hashes them once for as long as NyX has the picture, which
  is its name, and makes them small when a phone asks
  ([`src/picture/pixels.rs`](../src/picture/pixels.rs)). Nothing is kept for a phone. A large
  picture is decoded beside the terminal, so `App::screen_changed` is called when it is done, too.
- **What runs in the panes** is looked at every 2 seconds and a quarter of a second
  after a command started or ended, on a thread of its own, while a phone is
  connected ([`src/app/remote/watch.rs`](../src/app/remote/watch.rs)). With none connected
  nothing is looked at.
- **How an agent is** comes from its hooks, as an `AgentNote`
  ([`src/remote/facts.rs`](../src/remote/facts.rs)). It goes before what is seen from
  outside. `App::agent_changed` ([`src/app/agents.rs`](../src/app/agents.rs)) is called for
  every change; the rest is in [Agents in a pane](agents.md#in-nyx).

- **Another agent** ([`src/app/remote/like.rs`](../src/app/remote/like.rs)) is a tab as any other. Its
  command waits until the shell reads a line, which that says by asking for pasted text to be marked, or
  for 5 seconds where it never does. While the files of the shell run another program nothing is
  typed, and after 30 seconds it is given up, which the status bar says.
- **A new session** is the same with what a phone chose. [`src/remote/sessions.rs`](../src/remote/sessions.rs)
  makes the options and looks up the choice, on a thread of the server and apart from the other requests of the
  phone; the windows say only which folders are open and which models were seen. Transcripts and two files of Codex
  ([`src/remote/codex.rs`](../src/remote/codex.rs)) are read for the
  options, and for a session only when its model is not known. What is offered of them is put together in
  [`src/remote/models.rs`](../src/remote/models.rs). Its first prompt waits in [`src/app/remote/sessions.rs`](../src/app/remote/sessions.rs),
  which looks every 200 ms; when it is typed or dropped is in [`src/remote/first.rs`](../src/remote/first.rs).
  It is for the process that was the first with a session (`Job::is_replaced_by`). `Pane::type_in` notes what a
  person typed, of which [`src/remote/typed.rs`](../src/remote/typed.rs) keeps only whether it is text, an answer or neither.
- **The folders with projects** are in [`src/remote/workspaces.rs`](../src/remote/workspaces.rs), with the checks of a path.
  They are read in [`src/remote/workspaces/looking.rs`](../src/remote/workspaces/looking.rs), as are the folders that are
  open. Each is on a thread of its own, for which [`src/remote/workspaces/looks.rs`](../src/remote/workspaces/looks.rs) waits no longer than it may.
  What is kept over a restart, with the models and the folders of the last sessions, is one file:
  [`src/remote/choices.rs`](../src/remote/choices.rs). Only the thread of the windows changes it.
- **How much of the limits is used** is kept in [`src/remote/usage.rs`](../src/remote/usage.rs), one for the app, also
  while the remote is off. `App::agent_request` puts in what a status line says. The threads of the server ask the vendors in
  [`src/remote/usage/account.rs`](../src/remote/usage/account.rs), and nothing of it is written to the disk.
- **What a phone says to an agent** is made clean in [`src/remote/saying.rs`](../src/remote/saying.rs), where it
  comes in, and is refused there when it is a part of the name of a command.
- **The repositories** ([`src/remote/repos.rs`](../src/remote/repos.rs)) are read with git on
  the threads of the server, which ask the windows only for the folders of the tabs. The id of one
  is made of its top folder, and is looked for among the open ones each time: no id leads
  anywhere else. Nothing is watched for a phone. `App::pane_worked`
  ([`src/app/remote/repos.rs`](../src/app/remote/repos.rs)) is called when git was asked for the
  status bar, when a command ends, when an agent runs a hook and when the Git panel sees a
  change. What another program changes while none of that happens is sent when the phone
  reads it again. What a phone discards goes the way of the Git panel (`Repo::discard`), with the
  same copies.
- **The reviews** ([`src/remote/reviews.rs`](../src/remote/reviews.rs)) are those of the
  Git panel. Whether the lines of a finding are still there takes git, so it is kept until
  files change, and then looked for after ten times as long as the last look took, but after 20 seconds at most. Of a pull
  request it is told by the commits that it had when the review began. A review has no
  time in it: NyX tells when it saw the last thing come in. One that is not finished counts
  as stopped once its pane is closed. An agent that can take a request is one that is seen in a pane
  and does not wait.
- **What an agent is asked for** is in [`src/remote/prompts.rs`](../src/remote/prompts.rs), and who
  gets it in [`src/remote/asking.rs`](../src/remote/asking.rs). `git_write_message` waits on a
  thread of the server for the answer, for almost the ten minutes that the phone waits. The
  answer is the last fenced block of the last thing that the agent said. When the phone goes,
  nobody waits any more.
- **What a phone looks at** goes in two steps. The thread of the windows says what the picture is
  made of ([`src/app/remote/look.rs`](../src/app/remote/look.rs)): it asks the
  page for its picture, or has the window drawn once more into memory. A thread of the server waits
  for these, puts them together and makes a JPEG
  ([`src/remote/look.rs`](../src/remote/look.rs), [`src/picture/canvas.rs`](../src/picture/canvas.rs)).
  Whether a page is private is looked at again when its picture comes, and for a screen once more
  after it was taken.
- **What is done in a page** is [`assets/phone.js`](../assets/phone.js), which uses the steps of
  `nyx web` without the numbers that these give to elements.

`tests/remote_live.rs` runs a phone against a NyX that runs; how is said at its top.

## Where to change what

In NyX:

| Task | Start at | Rule | Test |
| --- | --- | --- | --- |
| Tell more of a pane | `Facts` and `told` in [`src/remote/facts.rs`](../src/remote/facts.rs), filled by `App::facts` in [`src/app/remote/snapshot.rs`](../src/app/remote/snapshot.rs) | Of a private page only `Private`, and of a pane that is kept only how it is. The snapshot does not wait for the system or the disk | `cargo test --locked -p nyx --bin nyx remote::` |
| Change what a phone sees of a terminal | [`src/remote/screen.rs`](../src/remote/screen.rs) | It only reads: the renderer has to find what changed as it was. A pane is off the list, or kept, before the server hears that it is gone | `cargo test -p nyx --bin nyx remote::screen` |
| Change what a phone sees of the pictures in a terminal | [`src/remote/inlaid.rs`](../src/remote/inlaid.rs), and `placed` in [`crates/nyx-images`](../crates/nyx-images/src/engine/placed.rs) for where they are | No pixel is read under the lock of the terminal, nor on the thread of the windows. A name stands for the same pixels for ever | `cargo test -p nyx --bin nyx inlaid`, and [`tests/remote_live/inlaid.rs`](../tests/remote_live/inlaid.rs) by hand |
| Change what a phone can do in a terminal | [`src/app/remote/terminals.rs`](../src/app/remote/terminals.rs) | Nothing opens a sheet on the Mac: what would be lost is the answer | `tests/remote_live.rs` |
| Do something for a phone | An `Event` in [`src/remote/host.rs`](../src/remote/host.rs), done in [`src/app/remote/requests.rs`](../src/app/remote/requests.rs) | `too_late` first, and nothing in a pane that is kept (`Agents::takes`). What goes to an agent goes through `deliver` | The same, and `tests/remote_live.rs` |
| Start another agent like one that is there | [`src/start.rs`](../crates/nyx-agents/src/start.rs) of `nyx-agents` for the command, [`src/remote/starting.rs`](../src/remote/starting.rs) for when it is refused or typed, [`src/app/remote/like.rs`](../src/app/remote/like.rs) for the tab | What is not known is left out, never guessed | `cargo test -p nyx-agents start`, and `cargo test --bin nyx -- remote::starting` |
| Change what a new session can be made of | [`src/offer.rs`](../crates/nyx-agents/src/offer.rs) of `nyx-agents` for the words, [`src/remote/models.rs`](../src/remote/models.rs) for the models, [`src/remote/sessions.rs`](../src/remote/sessions.rs) for the folders and the choice | No text of a phone for a session is a path or a part of a command: it is looked up among what is offered | `cargo test -p nyx-agents offer`, and `cargo test --bin nyx -- remote::sessions remote::models remote::codex` |
| Change which folders with projects there are | [`src/remote/workspaces.rs`](../src/remote/workspaces.rs), and [`src/app/remote/workspaces.rs`](../src/app/remote/workspaces.rs) for what is kept | `asked` before the disk is, and `allowed` again after links were followed. Never on the thread of the windows, and only names are read | `cargo test --bin nyx -- remote::workspaces remote::choices` |
| Change what is told of the limits | [`src/remote/usage.rs`](../src/remote/usage.rs) for what counts and when a vendor is asked, [`src/remote/usage/account.rs`](../src/remote/usage/account.rs) for how, [`src/remote/usage/answers.rs`](../src/remote/usage/answers.rs) for what it answers | The rules at the top of `account.rs`: a login goes only to its own vendor, and is in nothing that is kept, logged or told. Nobody is asked but for a phone | `cargo test --bin nyx -- remote::usage`, and with `-- --ignored the_vendors_answer` by hand, which asks them |
| Change when its first prompt is typed | [`src/remote/first.rs`](../src/remote/first.rs) | Never into a shell, not before the agent has a session, and not behind what a person typed | `cargo test --bin nyx -- remote::first remote::typed` |
| Change what a phone does with a tab | [`src/app/remote/tab_menu.rs`](../src/app/remote/tab_menu.rs), and [`src/remote/losses.rs`](../src/remote/losses.rs) for what it has to confirm | Nothing opens a sheet on the Mac, and NyX keeps its last pane. What came up since the phone was told is not closed | `cargo test --bin nyx -- remote::tab_menu remote::losses` |
| Change what a phone does with a repository | [`src/remote/repos.rs`](../src/remote/repos.rs), called from [`src/remote/host.rs`](../src/remote/host.rs) | Never on the thread of the windows. A path of a phone has to be one that changed | `cargo test --locked -p nyx --bin nyx remote::repos`, and [`tests/remote_live/repos.rs`](../tests/remote_live/repos.rs) by hand |
| Change what a phone does with a review | [`src/remote/reviews.rs`](../src/remote/reviews.rs) for what it reads, [`src/app/remote/findings.rs`](../src/app/remote/findings.rs) for what it says | Only what the person can say in the Git panel. A request goes to an agent through `deliver`, never to a shell | `cargo test --locked -p nyx --bin nyx remote::reviews`, and the same by hand |
| Change what a phone can look at | [`src/app/remote/look.rs`](../src/app/remote/look.rs) for what there is and who may, [`src/remote/look.rs`](../src/remote/look.rs) for the picture | `page_of` and `all_seen` first: nothing private, and no pane that is kept. The thread of the windows waits for no picture, and a refusal names the switch | `cargo test --locked -p nyx --bin nyx look`, and [`tests/remote_live/look.rs`](../tests/remote_live/look.rs) by hand |
| Change what a tap or a key does in a page | [`assets/phone.js`](../assets/phone.js), asked by [`src/pagescript/phone.rs`](../src/pagescript/phone.rs) | The same in both engines, and no agent notices more of it than of the person's hand | `cargo test -p nyx --test webkit -- --ignored phone-` and `cargo test -p nyx --bin nyx phone_page_ -- --ignored` |
| Change what an agent is asked for | [`src/remote/prompts.rs`](../src/remote/prompts.rs) | What others wrote is quoted or fenced. Only an agent with nothing to do is asked | `cargo test --locked -p nyx --bin nyx remote::`, and [`tests/remote_live/asks.rs`](../tests/remote_live/asks.rs) by hand |
| Change what `nyx remote show` sends | [`src/cli/remote/show.rs`](../src/cli/remote/show.rs) and [`src/app/remote/notes.rs`](../src/app/remote/notes.rs) | The picture goes by a file of its own, which is gone afterwards. No private page, and nothing from a pane that is kept | `cargo test --locked -p nyx --bin nyx remote::` |
| Change the panel | `Panel` and `Shown` in [`src/remote/panel.rs`](../src/remote/panel.rs), drawn by [`src/ui/phone.rs`](../src/ui/phone.rs), gathered and carried out in [`src/app/remote/shown.rs`](../src/app/remote/shown.rs) | It asks before it removes. The squares of the QR code are whole pixels | `cargo test --locked -p nyx --bin nyx phone` |
| Change when phones can pair | `App::sync_pairing` in [`src/app/remote.rs`](../src/app/remote.rs) | Only while a panel is open or `nyx remote pair` asks | `a_command_that_stops_asking_ends_its_pairing` |
| Change what is done with Tailscale | `make` and `remove` in [`src/remote/route.rs`](../src/remote/route.rs); what Tailscale says is read in [`src/remote/tailscale.rs`](../src/remote/tailscale.rs) | Only the route of NyX is made or taken away. What is not understood changes nothing | `cargo test --locked -p nyx --bin nyx remote::` |

In the crate:

| Task | Start at | Rule | Test |
| --- | --- | --- | --- |
| Add a request | A variant of `Request` in [`src/request.rs`](../crates/nyx-remote/src/request.rs), and an arm in `answer` of [`src/server/dispatch.rs`](../crates/nyx-remote/src/server/dispatch.rs). What only the app can do is a method of `Host` | Exactly one reply, and an error is a reply too. An older Mac says that it does not know it, so the version stays | `requests_and_replies_are_written_as_the_document_says`, and one in `tests/session.rs` |
| Send something else on the Mac's own account | A variant of `FromMac` in `src/wire.rs`, an `Event` in [`src/client/events.rs`](../crates/nyx-remote/src/client/events.rs), and a place in [`src/outbox.rs`](../crates/nyx-remote/src/outbox.rs) | Whoever puts it in never waits. Say what happens when it comes faster than the phone takes it | `tests/watching.rs` |
| Change how the conversations of subagents are sent | [`src/whose.rs`](../crates/nyx-remote/src/whose.rs) names them, and all that follows a conversation goes by that name | They take no place of the agents, and `kind` gets no new value | `tests/agent_subs.rs` |
| Change the workspace | [`src/model.rs`](../crates/nyx-remote/src/model.rs) | A field may be added, and none renamed or taken away: apps that are installed read them. A new `kind`, `state` or form of layout is not understood by them, and needs a new version | `the_workspace_is_written_as_the_phone_reads_it` |
| Add a family of requests | A name in `feature` of `src/wire.rs`, which `Host::features` gives. The methods of `Host` have a body that refuses | A host without it still compiles, and a phone asks only a Mac that has the name | `an_app_without_terminals_says_that_it_has_none` |
| Change what a screen has | [`src/term.rs`](../crates/nyx-remote/src/term.rs), and `Delta` in [`src/delta.rs`](../crates/nyx-remote/src/delta.rs) when it is not in the lines | As for the workspace. `news` and `apply` take the same steps, and `looks_like` has every field that shows | `tests/term_wire.rs`, `the_phone_always_shows_what_the_mac_does` |
| Change what is told of the pictures in a terminal | [`src/term_picture.rs`](../crates/nyx-remote/src/term_picture.rs) | Both ends move them with the rows in the same way, and leave out what does not show | `tests/term_pictures.rs`, `the_phone_always_shows_what_the_mac_does` |
| Change when a terminal is looked at, and by whom | [`src/server/terms.rs`](../crates/nyx-remote/src/server/terms.rs) and [`src/server/pump.rs`](../crates/nyx-remote/src/server/pump.rs); what each phone still has to be sent is in [`src/views.rs`](../crates/nyx-remote/src/views.rs) | `term_changed` never waits for the host or a phone. A pane counts as unchanged before the host is asked, not after | `tests/term_flow.rs` |
| Change what a conversation has | [`src/agent.rs`](../crates/nyx-remote/src/agent.rs), and how long it may be in [`src/agent_tidy.rs`](../crates/nyx-remote/src/agent_tidy.rs) | As for the workspace, and `AgentConversation.kt` has to have it too. What has a length is cut | `tests/agent_wire.rs`, `what_is_too_much_for_a_phone_is_cut` |
| Send something that the installed apps cannot read | A name in `feature` that the phone gives in `knows`, kept by [`src/outbox.rs`](../crates/nyx-remote/src/outbox.rs) for its connection. [`src/agent_notes.rs`](../crates/nyx-remote/src/agent_notes.rs) does so for the notes | It is taken out in one place, and a phone that does not know it sees what it always saw, pages too | `tests/agent_notes.rs` |
| Change what is said of a picture, or how one is sent | `AgentPicture` in [`src/agent.rs`](../crates/nyx-remote/src/agent.rs), and [`src/picture.rs`](../crates/nyx-remote/src/picture.rs) | Its bytes are never in a conversation. The host scales, the crate only refuses | `tests/pictures.rs` |
| Change how a conversation is followed | [`src/agent_news.rs`](../crates/nyx-remote/src/agent_news.rs) and [`src/latest.rs`](../crates/nyx-remote/src/latest.rs); who has one open is in [`src/server/agents.rs`](../crates/nyx-remote/src/server/agents.rs) | `news` and `apply` take the same steps. What changes while the host reads one is kept until it has | `tests/agent_flow.rs` |
| Change what a phone has of git | [`src/git.rs`](../crates/nyx-remote/src/git.rs), and [`src/server/git.rs`](../crates/nyx-remote/src/server/git.rs) for what is checked first | As for the workspace, and `Git.kt` has to have it too. What the app gives no default is written also when it is null | `tests/git_wire.rs`, `tests/git.rs` |
| Change what a phone has of the reviews | [`src/findings.rs`](../crates/nyx-remote/src/findings.rs), and [`src/server/findings.rs`](../crates/nyx-remote/src/server/findings.rs) for what is checked first | As for git, with `Findings.kt` | `tests/findings_wire.rs`, `tests/findings.rs` |
| Let a phone watch something else as a whole | A `Topic` in [`src/topic.rs`](../crates/nyx-remote/src/topic.rs), and how it is read in [`src/server/looks.rs`](../crates/nyx-remote/src/server/looks.rs). When it is, and for whom, is in [`src/server/watches.rs`](../crates/nyx-remote/src/server/watches.rs) | What was asked for earlier never takes the place of what was asked for later | `a_status_that_is_watched_comes_now_and_when_it_changes` |
| Change what a phone has of a Council, or does there | [`src/server/council.rs`](../crates/nyx-remote/src/server/council.rs) for what is checked first, and `nyx-council` for all that is in it | This crate has none of the rules. Nothing for a phone that does not know the feature | `cargo test -p nyx-remote council` |
| Change what becomes of a tap without an answer | [`src/council_taps.rs`](../crates/nyx-remote/src/council_taps.rs) | Nothing is sent again by itself, and never before the Council was seen | `tests/council_taps.rs` |
| Change what can be looked at, or what is done to a page | [`src/look.rs`](../crates/nyx-remote/src/look.rs), and [`src/server/look.rs`](../crates/nyx-remote/src/server/look.rs) for what is checked first | The words of the host reach the phone as they are. What is private is for the host to keep | `tests/look_wire.rs`, `tests/look.rs` |
| Change when a picture is taken, and for whom | [`src/server/plan.rs`](../crates/nyx-remote/src/server/plan.rs), which has no clock, and its thread in [`src/server/gaze.rs`](../crates/nyx-remote/src/server/gaze.rs) | Nobody asks the host while nobody watches | `tests/look_plan.rs`, `tests/look_flow.rs` |
| Change what a note has, or how many are kept | [`src/note.rs`](../crates/nyx-remote/src/note.rs) and [`src/server/notes.rs`](../crates/nyx-remote/src/server/notes.rs) | Whoever sends one waits for no phone. Only what is a picture is taken for one | `tests/notes.rs` |
| Change what a phone can upload, or how | [`src/upload.rs`](../crates/nyx-remote/src/upload.rs), and [`src/server/uploads.rs`](../crates/nyx-remote/src/server/uploads.rs) for the rules | The host gets a picture or a file only once it is whole and is what was said. However an upload ends, its bytes go. A phone that is installed knows some refusals by their words: see its `RustUploadLink.kt` | `tests/upload_wire.rs`, `tests/upload.rs`, `tests/upload_file.rs` |
| Change what is told of the limits of the agents | [`src/usage.rs`](../crates/nyx-remote/src/usage.rs) | Numbers, and no word of whose they are | `cargo test -p nyx-remote usage` |
| Change what is told of a command | [`src/agent_command.rs`](../crates/nyx-remote/src/agent_command.rs) | A name that is not what it looks like is left out, not mended | `cargo test -p nyx-remote agent_command` |
| Add a request that takes long | `is_long` in [`src/server/errands.rs`](../crates/nyx-remote/src/server/errands.rs) | The others of the phone go on meanwhile, so their order means nothing | `what_takes_long_holds_up_nothing_else` |
| Change when a code is good | `Book` in [`src/server/book.rs`](../crates/nyx-remote/src/server/book.rs) | One code at a time. A try counts before it is answered | `tests/codes.rs` |
| Change how a phone is paired | [`src/server/pairing.rs`](../crates/nyx-remote/src/server/pairing.rs) and [`src/client/pairing.rs`](../crates/nyx-remote/src/client/pairing.rs), which mirror each other; the key is made in [`src/spake.rs`](../crates/nyx-remote/src/spake.rs) | The phone proves that it has the code before the Mac does. It needs a new version, and a new salt | `tests/pairing.rs` |
| Change the handshake or the frames | [`src/noise.rs`](../crates/nyx-remote/src/noise.rs), [`src/seal.rs`](../crates/nyx-remote/src/seal.rs), [`src/frame.rs`](../crates/nyx-remote/src/frame.rs) | It needs a new version (`PROTOCOL` in [`src/limits.rs`](../crates/nyx-remote/src/limits.rs)). The first five bytes of the preamble stay as they are in every version | `tests/channel.rs` |
| Change a limit or a time | [`src/limits.rs`](../crates/nyx-remote/src/limits.rs) and [`src/timing.rs`](../crates/nyx-remote/src/timing.rs) | The silence allowed is more than twice the time between pings | `tests/caps.rs`, `tests/silence.rs` |
| Ask the app something, or tell it | `Host` in [`src/server/host.rs`](../crates/nyx-remote/src/server/host.rs), from [`src/server/keeper.rs`](../crates/nyx-remote/src/server/keeper.rs) when no phone asked | Never on the thread that calls the server, and never with a lock held. Of the terminals, `src/server/pump.rs` asks, and for pictures `src/server/gaze.rs` | `tests/stop.rs`, `tests/watching.rs` |

The tests run both ends against each other on 127.0.0.1, with a clock that is set
by hand: `cargo test -p nyx-remote`. They are in `src/tests`. The crate has to
compile for the phone too: `cargo check -p nyx-remote --target aarch64-linux-android`.
