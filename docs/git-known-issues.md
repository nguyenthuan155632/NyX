# Git panel: known issues

What is known to be wrong, missing or unchecked in the [Git panel](git.md),
as of 2026-12-21. Each entry says
how it shows and where to look. Nothing listed here loses work or acts on
GitHub without asking.

Severity: **medium** gets in the way of normal use; **low** is cosmetic or
rare. No high issue is known to be open.

## Medium, open

| Issue | Where |
|---|---|
| The Overview and the pull request list open with no row chosen (Branches and Commits open on the current one). Choosing row 0 changes what the first `j` does (about 20 tests to adjust), and makes a short list ask for its second page as soon as it opens. | `src/gitpanel.rs` (`ensure_selection`), `Screen::first_row` |
| A file's diff from the Overview or a commit has no split view; only the review has one. | `src/gitpanel/diffpane.rs`, `src/ui/git/diff.rs` |
| A commit's card shows a cut title and never the commit's body. | `src/gitpanel/commits.rs`, `src/ui/git/commits.rs` |
| Labels, assignees and the milestone cannot be changed from the panel. | `src/gitpanel/pull.rs` |
| A pull request from a fork to its parent cannot be made from the panel. | `src/gitpanel/create.rs` |
| Switching branches does not warn about unsaved files in the editor. | `src/gitpanel/branches.rs` |
| More than 100 review threads: the rest are not read, and nothing says so. | `crates/nyx-git/src/github/detail.rs` |

## Low, open

- The review's file tree shows no bar or mark that more files lie below
  what fits (the wheel and n / p reach them).
- A check's row cuts its name before it drops the duration.
- A side lane in the commit graph is not the colour of its branch's chip.
- The filter chips are missing while the pull request list is first read,
  so the rows move about 28 pt when they arrive.
- The draft merge box has more room above its first line than other boxes.
- The same author can show different initials on commits made under two
  git identities.
- After `cd`, the panel can show the old folder for about a second.
- The local "is gone" hint after merging with the branch deleted needs a
  fetch; the panel does not fetch by itself.
- Input methods are off while the sidebar's tree has the keys, so
  type-ahead there takes no composed letters.
- In a window under 1000 pt the panel lies over the panes and covers the
  end of long terminal lines. This is how the overlay is meant to work; it
  reads as a fault.

## Terminal prompt on a width change

- Prompts finished before the build that tracks them stay as they were
  laid out.
- The gap in a prompt's first line must be plain spaces on the default
  background; a fill character or a coloured fill is not re-laid out.
- After the current prompt was drawn in a very narrow pane and the pane
  grows, one blank row can be left under it.

## Not yet checked in the running app

These pass their tests but have not been tried by hand, or not against
GitHub. Faults are most likely here.

- **Actions on GitHub:** requesting, re-requesting and removing a
  reviewer; re-running a check; turning auto-merge on and off; submitting
  a review as Approve or Request changes in the current build; merging
  with merge commit or rebase (squash was tried).
- **What is kept on disk, tests only:** a pull request's page, a review's
  files and diff, the status, the branches and the log shown from disk at
  start; a diff kept under a head GitHub moved past while it was read
  (it would show only if the head came back to that commit).
- **Latest round, tests only:** a notice clearing by itself in a window
  without focus; a comment shown as "Sending…" before GitHub answers and
  put back when refused; the strip pinned over a long page; the filter
  chips' counts at the 520 pt panel.
- **Screens:** the new pull request form's base menu and scrolling after
  its rewrite; the review's submit dialogs; the Mine, Review requested and
  Draft filters with real data; the check log page; an empty commit.
- **Bodies:** tables, alerts, suggestion blocks, images, headings below
  h2, and reviews from bots other than Copilot.
- **Conditions:** offline, signed out, `gh` missing, a repository not on
  GitHub, a very large repository, a pull request with hundreds of
  comments, GitHub Enterprise hosts.
- **Input:** pointer hover states and wheel scrolling were not driven by
  the test tool; a right click; held keys; the "⋯" overflow of a narrow
  action bar; split view at exactly 1180 pt.
- **Timing:** the 3 s / 16 s re-reads and the 14 s window that keeps a
  write from being undone by a late answer are guesses at GitHub's lag.

## Tests that fail now and then

- `finder::tests::finder_streams_and_narrows` and
  `instance::tests::nothing_running` each failed once in a full run under
  load and pass alone. Neither is part of the Git panel.
