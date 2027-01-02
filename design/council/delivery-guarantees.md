# Delivery guarantees

How a message gets to an agent, what can be known about it, and what happens when something is lost or done twice. **Source of truth for the inbox, receipts, operations and the meaning of `ok`.**

## Four states

```mermaid
stateDiagram-v2
    [*] --> Available: the event is written
    Available --> Delivered: NyX wrote the page to the client, whole
    Delivered --> Available: not acknowledged, and the seat asks again, or someone new sits there
    Delivered --> Acknowledged: a later call carries the page's ack
    Acknowledged --> Completed: an answer that fits, for items that need one
    Available --> Cancelled: replaced, closed, or no longer needed
    Delivered --> Cancelled
    Acknowledged --> Cancelled
    Completed --> [*]
    Cancelled --> [*]
```

| State | What NyX has really seen | What it does **not** mean |
| --- | --- | --- |
| Available | The line in the log | |
| Delivered | All bytes were taken by the command or the tool server | That the client gave them to the model |
| Acknowledged | The agent sent back `ack` of that page. So it was in its context | That it understood |
| Completed | For `sign`: a stance to that revision. For `answer`: a turn or sealed answer with `re`. For `do`: the state of the task | That it is a good answer |

Nobody ever reads "read by Claude Code" in the surface. It says "has it" from *acknowledged* on.

## Pages

```json
// nyx council inbox
{"ok":true,"page":"pg_58a","items":[
   {"id":"i31","need":"answer","about":"d3@2#7be2","from":"other","kind":"counter","text":"…"},
   {"id":"i32","need":"read","about":"d5@4#01cc","what":"settled","covers":["i27","i29"]}],
 "more":18,"still":["i12","i19"],"due":5}

// the next call, whatever it is
{"verb":"say","ack":"pg_58a","op":"01JH…","decision":"d3","re":"i31", "text":"…"}
```

- **A page has what this seat has not seen yet**: at most 12 items or 16,000 characters. First what is due, oldest first. A quarter of the places is for what only has to be read, as long as there is any, so neither keeps the other away.
- **What was seen and still waits for an answer takes no place in a page.** It stands beside it: `still` has the ids of the 12 oldest, `due` counts all. Each can be read again with `read i12`. So 30 open questions never keep the 31st item away.
- `ack` may come with any verb, also with `inbox` itself, which then gives the next page. When there is nothing new, `items` is empty and `still` may not be.
- `inbox` without `ack` gives the **same page again**, with the same id. So nothing is lost if an answer of the command was. The third time it begins with `"say":"Send ack pg_58a to go on"`.
- **There is no "mark as read" by asking.** That was the fault of the first design.
- An item that is larger than a page alone is cut; it is never skipped and never holds up the others.
- A page belongs to one binding. Who is known [by its own word only](participant-identity.md#what-it-may-read) gets pages of its own, without private items, and cannot acknowledge the page of the known seat.

The second design had every open item in every page. With 12 of them nothing new came any more.

| Case | What happens |
| --- | --- |
| 30 items, 12 delivered, the agent crashes | Nothing acknowledged. Resumed: the same 12 again. Replaced: the brief, and what is due |
| The output of the command was lost | The same page again |
| Delivered, then the client compacts | `SessionStart` with `compact` leads to the brief. What is due is in it |
| Three new wordings of `d5` | One item with the last; `covers` names the others. Each can be read with `read d5@2`. A `sign` is never merged into a `read` |
| A text longer than 4,000 characters | The first 1,000, `"cut":true` and `"full":"read m88"`. Something that has to be **signed** is never cut |
| A participant is replaced | Its pages are void. Due items move to the seat; `read` items are in the brief |
| An older session of the same seat comes back | It is not bound any more: `not_member` |
| 12 or more wait for an answer | New items come all the same. The agent is told to settle some first when 20 are open, and the person sees it |
| Something due is not answered | One reminder at the next boundary, then the person sees "Codex has not answered for 20 min". The item stays |

Cancelling is an event with a reason: `superseded`, `decided`, `closed`, `branch_archived`. The agent sees it once.

## Operations

Every act that changes something has an id, `op`, 26 characters, made by whoever acts **for one intent**.

| Who | When it is made | When it is used again |
| --- | --- | --- |
| The phone | With the tap. Kept until an answer came | After a lost connection, a restart of the app |
| `nyx council` | For each start of the command | When it tries again by itself |
| The tool server | `callId` of Codex, with the `threadId` | When Codex repeats a call |
| An agent | It may give its own | If it is not sure that it worked |

The first design took a hash of seat, command and words. Two messages with the same words are then one, and "yes" can be said only once. So: **never by content.** If an agent sends the very text it sent before in this topic, it gets
`same_text` with the place, and may say it again with `"again":true`.

### How long

The id is in the event, and the log is kept as long as the Council. So:

- **All ids are known for the whole life of a Council**, also after a restart: they come out of the log with the state. 10,000 of them take about 0.5 MB in memory for an *open* Council.
- Only the full answers are limited: the last 500. An older operation is answered from its event: `{"ok":true,"again":true,"seq":812,"result":"recorded"}`.

| A repeated operation | Answer |
| --- | --- |
| Known, answer kept | The same answer, `"again":true` |
| Known, answer gone | That it was done, and where |
| Known, was refused | The same refusal. A new intent needs a new id |
| Not known, and names a revision that is in force | Done now, the first time. It never was |
| Not known, and names an old revision | `stale`, with what changed. **Never done** |
| From a phone, made more than 24 h ago | `old`: "You tapped this yesterday. Do you still want it?" |
| For a Council that was deleted, or whose log is damaged after that point | `unknown`. Not done. The person looks |
| The same id with other content | `op_conflict`. Not done |

Approvals, rulings, landing and importing always name a revision ([approvals](approval-revisions.md)). So even a repetition that is *not* recognised cannot approve something else.

## What `ok` means

One meaning, for every act:

> **`ok`: it is on the disk, and survives a crash and a loss of power.**

- The line is written and `sync_all` is done before the answer. On macOS Rust asks the drive itself to write (`F_FULLFSYNC`), which NyX uses for its files today.
- Several events that come within 10 ms share one sync. Nobody is answered before it.
- The first design let some answers go up to 200 ms before the sync and said they could be relied on. Both cannot be true. A Council has a few events a minute, so the cheaper promise saves nothing.

| Answer | Means | The sender |
| --- | --- | --- |
| `ok` | Done and kept | Goes on |
| `pending` | Taken, not on the disk within 1.5 s | Asks again with the same `op` |
| `refused` | Not done, will not be | Reads why |
| `busy`, no answer, a broken line | Not known | Asks again with the same `op` |

Receipts (*delivered*, *acknowledged*) are written within 5 s and never answered with `ok`. If they are lost, a page comes twice, which does no harm.

How events, files and outside effects are ordered is in [persistence](persistence-recovery.md#order-of-writing).

## Waking is not delivery

A bell ([agent integration](agent-integration.md#waking)) changes no state here. If every bell is lost, all items are still available, and come with the next call.

---

[Back to the Council README](README.md)
