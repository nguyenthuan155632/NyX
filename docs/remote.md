# The remote

NyX for Android is a remote for the NyX on your Mac. It shows the windows, their
tabs and what each pane is doing, opens a tab, and answers an agent that waits
for you. It reaches the Mac over [Tailscale](https://tailscale.com) or the local
network, and nothing in between: there is no account and no server of ours.

Both ends are in `crates/nyx-remote`. NyX runs the `Server` and is its `Host`,
the part that knows the panes. The phone calls `pair` once, keeps what it gets,
and opens a `Session` with it from then on. The crate has threads and no async
runtime, and is the same code on macOS and Android.

- [The rules](#the-rules)
- [Pairing](#pairing)
- [Wire format](#wire-format)
- [Messages](#messages)
- [Limits and times](#limits-and-times)
- [Where the paired phones are stored](#where-the-paired-phones-are-stored)
- [Where to change what](#where-to-change-what)

## The rules

These hold whatever a phone, or something that says it is one, sends.

**Who gets in**

- Only peers from private addresses are heard: this Mac (`127.0.0.0/8`, `::1`),
  the local network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`,
  `169.254.0.0/16`, `fe80::/10`, `fc00::/7`) and Tailscale (`100.64.0.0/10`, and
  its IPv6 addresses, which are in `fc00::/7`). Any other is dropped before a
  byte of it is read.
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
- Of the workspace only the newest waits for a phone that is slow. One that does
  not take its replies loses the connection.
- Every length is checked before there is room made for it, and everything that
  is waited for has an end.

A phone that is paired can do all that the [messages](#messages) say, and typing
an answer into the pane of an agent is as good as sitting at the Mac. What these rules do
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

Then the connection is over. The Mac cuts the name to one line of 64 characters.

### In a session

The phone sends requests with an `id`, a whole number from 0 to 2⁶⁴ − 1 that it
picks, and gets exactly one reply to each:

```
{"t":"reply","id":7,"ok":true,"result":…}
{"t":"reply","id":7,"ok":false,"error":"there is no pane 9"}
```

`result` is left out when there is nothing to say.

| Request | What it does | `result` |
| --- | --- | --- |
| `{"t":"hello","id":1,"app":"1.0","proto":1}` | Has to be the first. `app` is the version of the app | `{"mac":"Studio","nyx":"0.1.0","proto":1}` |
| `{"t":"watch","id":2}` | Sends the workspace now and whenever it changes. Again, it sends it again | |
| `{"t":"new_tab","id":3,"window":1}` | Opens a tab in the window with this id | |
| `{"t":"answer","id":4,"pane":7,"text":"yes"}` | Types the text into the pane of an agent that waits, and presses Return | |
| `{"t":"ping","id":5}` | Keeps the connection open | `"pong"` |
| `{"t":"forget","id":6}` | Unpairs this phone. The Mac replies and closes the connection | |

A request that the Mac does not know, or that lacks something, gets a reply with
an error, and the connection stays. So a newer phone can ask an older Mac and
see what it does not do. Something without an `id` or a `t` is no request, and
ends the connection. So does a first request that is not `hello`, after an error.

What the Mac sends on its own has no `id`. A phone passes over a `t` that it does
not know. There is one so far, `{"t":"workspace","workspace":{…}}`.

### The workspace

| | Fields |
| --- | --- |
| Workspace | `windows`: a list of windows |
| Window | `id`, `number` (from 1, as you count them), `tabs` |
| Tab | `id`, `title`, `folder` or null, `branch` or null, `layout`, `panes` |
| Layout | `{"type":"pane","pane":<id>}`, or `{"type":"split","vertical":…,"ratio":…,"first":<layout>,"second":<layout>}`. `vertical` is true for left and right, false for above and below. `ratio` is the share of `first`, from 0 to 1 |
| Pane | `id`, `name`, `kind`, `state`, `detail` or null, `since` (seconds since 1970) or null, `question` or null |

`kind` is `Shell`, `Command`, `Agent`, `Web` or `Editor`. `state` is `Idle`,
`Running`, `Working`, `Waiting`, `Finished` or `Failed`; an agent that is
`Waiting` has its `question`.

The whole workspace is sent each time. A phone that has it already gets nothing,
and while it changes quickly, the phone gets only some of the states between, and
always the last.

## Limits and times

| | |
| --- | --- |
| Connections at once | 8 |
| of them not yet known | 4 |
| of them from one phone | 3; one more closes its oldest |
| Longest message | 4 MiB; 4 KiB before the phone is known |
| Replies that wait to be sent | 64 |
| From the connection to `hello`, or to the end of pairing | 10 seconds, however little comes at a time |
| Longest silence, either way | 45 seconds without a whole frame |
| `ping` of an idle phone | every 15 seconds |
| Looks at the workspace | at most 5 a second for all phones together, and none while no phone watches. A phone that begins to watch does not wait for its first |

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
file, no phone is paired.

The phone stores its own half: the id and the key of `Paired`, the name of the Mac
and where it answered.

## Where to change what

| Task | Start at | Rule | Test |
| --- | --- | --- | --- |
| Add a request | A variant of `Request` in [`src/wire.rs`](../crates/nyx-remote/src/wire.rs), and an arm in `answer` of [`src/server/dispatch.rs`](../crates/nyx-remote/src/server/dispatch.rs). What only the app can do is a method of `Host` | Exactly one reply, and an error is a reply too. An older Mac says that it does not know it, so the version stays | `requests_and_replies_are_written_as_the_document_says`, and one in `tests/session.rs` |
| Send something else on the Mac's own account | A variant of `FromMac` in `src/wire.rs`, an `Event` in [`src/client/events.rs`](../crates/nyx-remote/src/client/events.rs), and a place in [`src/outbox.rs`](../crates/nyx-remote/src/outbox.rs) | Whoever puts it in never waits. Say what happens when it comes faster than the phone takes it | `tests/watching.rs` |
| Change the workspace | [`src/model.rs`](../crates/nyx-remote/src/model.rs) | A field may be added, and none renamed or taken away: apps that are installed read them. A new `kind`, `state` or form of layout is not understood by them, and needs a new version | `the_workspace_is_written_as_the_phone_reads_it` |
| Change when a code is good | `Book` in [`src/server/book.rs`](../crates/nyx-remote/src/server/book.rs) | One code at a time. A try counts before it is answered | `tests/codes.rs` |
| Change how a phone is paired | [`src/server/pairing.rs`](../crates/nyx-remote/src/server/pairing.rs) and [`src/client/pairing.rs`](../crates/nyx-remote/src/client/pairing.rs), which mirror each other; the key is made in [`src/spake.rs`](../crates/nyx-remote/src/spake.rs) | The phone proves that it has the code before the Mac does. It needs a new version, and a new salt | `tests/pairing.rs` |
| Change the handshake or the frames | [`src/noise.rs`](../crates/nyx-remote/src/noise.rs), [`src/seal.rs`](../crates/nyx-remote/src/seal.rs), [`src/frame.rs`](../crates/nyx-remote/src/frame.rs) | It needs a new version (`PROTOCOL` in [`src/limits.rs`](../crates/nyx-remote/src/limits.rs)). The first five bytes of the preamble stay as they are in every version | `tests/channel.rs` |
| Change a limit or a time | [`src/limits.rs`](../crates/nyx-remote/src/limits.rs) and [`src/timing.rs`](../crates/nyx-remote/src/timing.rs) | The silence allowed is more than twice the time between pings | `tests/caps.rs`, `tests/silence.rs` |
| Ask the app something, or tell it | `Host` in [`src/server/mod.rs`](../crates/nyx-remote/src/server/mod.rs), from [`src/server/keeper.rs`](../crates/nyx-remote/src/server/keeper.rs) when no phone asked | Never on the thread that calls the server, and never with a lock held | `tests/stop.rs`, `tests/watching.rs` |

The tests run both ends against each other on 127.0.0.1, with a clock that is set
by hand: `cargo test -p nyx-remote`. They are in `src/tests`. The crate has to
compile for the phone too: `cargo check -p nyx-remote --target aarch64-linux-android`.
