---
name: nyx-review
description: Show the findings of a code review in NyX's Git panel with the `nyx review` command - publish each one as you find it, tied to its lines, let several reviewers add to one review, and say what became of it after a repair. Use when running inside NyX (the NYX_PANE environment variable is set) and the person asks for a review - of a branch, the working tree, a commit or a pull request - "what needs improvement", or to repair findings of such a review, instead of only writing the findings in the terminal. Use it also when browser tests of `nyx web swarm` failed and the failures are to be followed until they are repaired: `nyx review import --from swarm` makes a finding of each, and `verify --build` says whether a repair holds.
---

# Reviewing code in NyX

NyX is a terminal with a Git panel. What you publish with `nyx review` shows there
at once, over the lines it is about. The person goes through it with the keys while
you go on, and decides what is done about it.

Use it only when `NYX_PANE` is set. Outside NyX the command ends with exit status 3;
then write your findings in your answer.

`nyx review help` has every field and limit.

## How to work

1. Start, in the repository. Say what is compared:

   ```sh
   nyx review start --base main --title "Checkout" --agent YOUR-NAME   # prints r_1
   ```

   `--base REF` is what this branch changed since it left REF, a branch or a tag that
   is followed, or a commit such as `HEAD~1` that stays. Nothing at all is the working
   tree, `--staged` what is staged, `--commit REV` one commit, `--pr NUMBER`
   a pull request whose commits are fetched.
2. Read that same diff, and the code around it. Look for what is wrong or could be
   better; run what you can to be sure.
3. Publish a finding **as soon as you have it**, one at a time. Do not collect them:

   ```sh
   nyx review add r_1 --json - <<'JSON'
   {
     "version": 1,
     "id": "duplicate-submit",
     "sequence": 1,
     "severity": "high",
     "category": "correctness",
     "confidence": "reproduced",
     "title": "A second click submits the same order twice",
     "impact": "One checkout creates two orders.",
     "evidence": "The fixture recorded two POST requests before the first reply.",
     "reproduce": ["Delay the first response", "Click Place order twice"],
     "expected": "One order",
     "actual": "Two orders",
     "locations": [
       {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 41, "end": 45},
       {"kind": "file", "path": "src/order.ts", "start": 18, "end": 21}
     ],
     "suggestion": "Prevent a second submission while the first is pending."
   }
   JSON
   ```

4. `nyx review finish r_1` when nothing more comes. Then tell the person in a sentence
   or two what matters most, and that the rest is in the Git panel (⇧⌘G, then `g r`).

## A good finding

- One issue each. The title says what goes wrong, not what to do.
- `severity` (critical, high, medium, low) is how bad it is when it happens;
  `confidence` is how sure you are: `reproduced` only when you made it happen,
  `likely` when the code shows it, `possible` when you suspect it. Do not raise one
  for the other.
- `category`: correctness, performance, reliability, maintainability, or improvement
  when nothing is wrong.
- `evidence` is what you saw: output, the lines that lead there. Leave out passwords,
  keys and personal data: it is shown, and goes along when the person exports it.
- `locations`: few lines, the ones to change first. `diff` for lines of the diff, `new`
  for added and unchanged ones, `old` for removed ones; `file` for any other line of
  the repository. Count lines in the file, not in the output of `git diff`.
- `reproduce`, `expected`, `actual`, `locations` and `suggestion` may be left out. Any
  field that is not above is an error.

A `warning` on standard error says that a place is not there: send the finding again
with the right lines, the same `id` and a higher `sequence`. That is also how to change
or correct one.

## Several reviewers

When other agents review with you, let each one in under a name of its own, and give
it only its token:

```sh
nyx review contributor r_1 --name speed --role "What is slow"   # prints a token
nyx review add r_1 --as TOKEN --json -                          # from any pane
```

Each has its own ids. Publish what you found even if another one has it too: NyX
shows both together, with what each says. Do not write a token to a file of the
repository.

## Repairing

Repair nothing before the person asks for it. Publishing a finding is no such request,
and neither is a finding that is open: when the review is done, say so and stop. The
person asks in your prompt, or sends you a text with the heading "# Repair", for
the findings they chose. `nyx review request r_1` prints the same for all that are left, each
with its lines and when it is done. Change only what is asked for. When a finding is wrong, say so instead of changing the code.
Then, for each:

```sh
nyx review status r_1 duplicate-submit resolved --note "The button waits for the reply"
nyx review verify r_1 duplicate-submit --result passed --note "Two clicks, one POST"
```

Say `verify` only after you looked again, and with `--result failed` when it still
happens. A finding of a contributor is `NAME/ID`, as `nyx review list r_1` prints it.
Only the person dismisses or acknowledges one; do not work around what they decided.
One that they acknowledged or assigned can be resolved, and when you `open` it again,
it is what they said.

## What a run of browser tests found

`nyx review import --from swarm results.json` makes a finding of each assertion that failed in
a run of `nyx web swarm`; the skill nyx-web has the whole way in `swarm.md`. Such a finding is
called `TASK.ASSERTION`, and is of a page, not of a line:

- `nyx review locate r_1 checkout.single-order src/checkout.ts:41-45 --cause "TEXT"` once you
  know where in the code it may come from. It is shown as a guess, and is one.
- Check a repair with `nyx review verify r_1 checkout.single-order --build BUILD`, after the
  scenario was tried again on that build and its results were imported again. It goes by the
  attempts. Status 4 means that they do not show it: say that, and do not verify by word.
  Give each repair a build name of its own: one that failed under a name proves nothing by
  holding under it later.
- When an import says `no longer verified`, new attempts took the ground from a check, as when
  it failed in another engine too. Have the scenario tried there on the new build, and verify
  again.
- An attempt can fail without a finding, when NyX did not take the report of what failed. The
  import says so: read why, and have the scenario tried again. It is no pass.
- `nyx review report r_1` says what passed, failed, never ran and is repaired. Finish the review
  after that, not before: a finished one takes no more attempts.

## Exit status

| | |
|---|---|
| 0 | done; read the warnings |
| 1 | Git or a file could not be read, or `gh` could not say what the pull request is |
| 2 | the command or the JSON is wrong: mend what it says and send it again |
| 3 | no NyX here: write your findings in your answer. When it says that NyX is busy, nothing was done: run the command again |
| 4 | refused, with the reason: a review of another pane, one that is finished, a finding of somebody else, a lower sequence, attempts that do not show that a finding is gone |

Nothing of this goes to GitHub. To comment on a pull request there is another matter;
do that only when the person asks.
