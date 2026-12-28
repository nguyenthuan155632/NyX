---
name: nyx-web-learn
description: Drive a web page with NyX (everything nyx-web does) and keep a guide to the site in its repo, `.claude/skills/drive-<repo>/` - how to use the editor, how to order, how to search - with scripts for the slow steps, and correct that guide after every run. Use instead of nyx-web when testing or walking through a site that belongs to one of the user's repos (QA, local dev), when asked to "learn", "save" or "speed up" a browser flow, or when a drive-* skill needs an update. Needs NYX_PANE.
---

# Drive a site, and keep its guide right

Load the `nyx-web` skill first, and its `chrome.md`. Its rules on safety and
replies hold here; this skill adds what to do before and after.

**Always Chrome** (`nyx web open --chrome`): nothing stops for a prompt, so a flow
runs through in one call. That puts the care on you: before a step that buys, sends,
publishes or deletes, ask the user, unless it is what they told you to do. The same holds
for `--accept-dialog`, also in a script: give it the words of the question. Use WebKit
only when the user asks for it, by hand with `nyx-web`: a bug of Safari does not show
in Chrome, so say so when a pass in Chrome proves nothing about it.

## 1. Before: what is known?

1. Find the **repo that owns the site** - not always the current directory. A PR
   link, the host name or `grep -r <host> ~/workspaces/*/README.md` tells.
2. Read `<repo>/.claude/skills/drive-*/SKILL.md`, then only the guide for this task.
   It is not listed as a skill when the session started in another repo.
3. Follow the guide and its scripts. Explore by hand only what it does not cover or
   where it stops.
4. No skill yet: `new.sh` (below), then explore. The repo's own end-to-end tests
   often name every step and label already: read them before clicking around.

## 2. During: do the task, and note what the guide lacks

- the **address** that leads there directly, so the next run skips the menus;
- the **label** of what was clicked, never its `e14`: references change each time;
- the **text that proves** a step worked, and the text of each failure;
- what **got in the way**: a notice, a tour, another layout in a narrow pane, a
  button without a reference, a slow step and how long it took.

## 3. After: correct the guide - every run, before you report

This is part of the task, also when all went well and when the task failed.
Compare the run with the guide:

| What happened | What to do |
| --- | --- |
| A label, address or text was different | Correct it in the guide and the script |
| A script stopped, or you went round it | Fix the script, run it again |
| You had to search for something | Add where it is |
| The guide said something you did not need, or that is wrong | Remove it |
| A part of the site not in there yet | Add it to the guide it belongs to, or a new one |
| A step in the guide marked "from the tests, not walked" was walked | Drop the mark, or correct it |
| Nothing of this | Change nothing |

Correct the sentence that is there: no dated notes, no list of runs at the end. Then
tell the user in a line what changed in the guide, or that nothing had to.

A script that was changed is run once more from a fresh page. If it could not be,
say so.

## What a guide is

**How to use a part of the site**, for whatever is tested next: `editor.md`,
`order.md`, `search.md`. Not a test case: no ticket, PR or bug, no fixed test files,
no expected result of one test. "How to add an image, and what says that it was
taken or refused" belongs in it; "PSD from Safari is accepted" does not.

```
drive-<repo>/
  SKILL.md       index: which guide for what, the addresses, what holds everywhere
  editor.md      one guide per part of the site, under about 80 lines
  order.md
  scripts/       lib.sh, and a script for steps that are slow by hand
```

A guide has: how to get there, the steps with their labels, how to know that each
worked, how to undo it, what gets in the way. A script takes what varies (text, file,
address) as an argument, and stops before a step that cannot be undone.

What was not walked but read in the code or the tests is marked so.

What does not go in: passwords, tokens, cookies, personal data, order numbers;
production hosts, unless the user named production.

## Tools

```sh
~/.claude/skills/nyx-web-learn/new.sh <repo-dir> <short-name>   # makes drive-<short-name>
```

On a skill that exists it only renews `scripts/lib.sh`. A better `lib.sh` goes into
`templates/scripts/` here first, then `new.sh` on each repo that has one.

`lib.sh`: `nw_open URL TEXT` · `nw_ref LABEL` · `nw_has TEXT` ·
`nw_click LABEL [option...]` · `nw_go LABEL...` (one after the other) ·
`nw_dismiss LABEL...` (those that are there) · `nw_point TEXT` (for `click --at`, by
the words in the picture) · `nw_until REGEX SECONDS` · `up_give FILE` and
`nw_upload_main` (uploads). Exit status: 0 done, 1 a step failed (the reply is
printed), 2 wrong use.

`extras/bad-files.py DIR` makes files that an upload should refuse. Copy it to a repo
that needs it.

Leave the files uncommitted unless asked.
