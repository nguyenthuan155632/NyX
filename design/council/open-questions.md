# Open questions

## For you to decide

Nothing at the moment. The four questions of the second design were answered on 2 January 2027:

| | Question | Decided | Defined in |
| --- | --- | --- | --- |
| 1 | May NyX wake an agent at rest? | Yes, by the official ways, with consent for each Council and limits | [Consent and limits](agent-integration.md#consent-and-limits) |
| 2 | Is typing into a terminal built? | No, neither text nor Return. It is out of the design | [No typing](agent-integration.md#no-typing) |
| 3 | May NyX commit for Codex? | Off by default. If it is turned on for a Council: only contents that were approved one by one | [A commit for a seat](implementation-workflow.md#a-commit-for-a-seat) |
| 4 | May agents outside a Council read the memory? | Only with a yes for the project and one for the company | [Who may read it](council-memory.md#who-may-read-it) |

Numbers that I chose, and that are easy to change: 20 wake-ups for a Council, 6 an hour for a seat. The rule of question 4 holds for agents **in** a Council as well, as the same old decisions would go to the same companies.

## Settled since the first design

| | Decision | From |
| --- | --- | --- |
| Folders | `~/.nyx/trees` | You |
| Shortcut | `⇧⌘U`. Checked again in `src/actions.rs` at `6f00d2c`: free. `⇧⌘C` is Copy | You |
| Phone lands on your branch | Not unless allowed on the Mac | You |
| Consent to share between companies | When a Council begins, and when a member brings a new one | You |
| Names | Hidden while judging alone and in blind comparison | You |
| Kept | 90 days of talk; approved decisions with the project | You |
| Light look | Follows NyX. There is none on the Mac yet; colours are ready | You |
| First view | Talk in Explore, Plan in Build | You |
| Policy | Checkpoints | You |

## To be found out

O1 to O6 are in [feasibility validation](feasibility-validation.md#still-open). Beyond them:

| | Question | When |
| --- | --- | --- |
| 5 | How often do the two maps differ? If nearly never, one is enough | Checkpoint 1 |
| 6 | Is a shared wording signed too easily? Put a wrong one in, on purpose | Checkpoint 1 |
| 7 | Is six turns right as the rest of an open talk? | Checkpoint 2 |
| 8 | Does anyone use branches more than one level deep? If not, the limit goes down | M7 |
| 9 | What does a Council cost against one agent, and is the result better? Ten tasks of this repository, judged blind | M7 |
| 10 | Can the scrollback of both clients be scrolled by NyX, for the walk? | M2 |
| 11 | What does `git stash create` miss in real trees? | M4 |
| 12 | How often does the search of the memory miss something that was there? | M7 |
| 13 | An accessibility tree for the whole window of NyX. Council gives its rows as data for it, and is read with `nyx council read` until then | A project of its own |

## Left out on purpose

Agents on different Macs or of different people; more than five seats; other programs than the two; Councils that begin by themselves.

---

[Back to the Council README](README.md)
