# Implementation workflow

From the approved plan to commits on the person's branch.

```mermaid
flowchart TD
    A[Plan approved] --> B[Tasks and owners]
    B --> C[Contracts signed]
    C --> D1[Claude Code builds in its worktree]
    C --> D2[Codex builds in its worktree]
    D1 -- contract has to change --> E{Reopen that decision}
    D2 -- contract has to change --> E
    E -- both sign --> C
    E -- no agreement --> P1[Person decides]
    P1 --> C
    D1 --> F[Join in a third worktree]
    D2 --> F
    F -- conflict or red checks --> G[Owner of the later change repairs]
    G --> F
    F --> H1[Codex reviews Claude Code's part]
    F --> H2[Claude Code reviews Codex's part]
    H1 -- changes --> D1
    H2 -- changes --> D2
    H1 --> I[Final checks]
    H2 --> I
    I --> J[Person looks and lands]
```

![Building](prototype/shots/19-building.png)

## Tasks

```rust
pub struct Task {
    pub id: TaskId,
    pub title: String,
    pub owner: Option<SeatId>,
    pub carries_out: Vec<DecisionId>,
    pub needs: Vec<TaskId>,
    pub area: Vec<Area>,          // paths it may change
    pub contracts: Vec<DecisionId>,
    pub done_when: Vec<Check>,    // what shows that it is done
    pub state: TaskState,         // Open, Ready, Running, Done, Joined, Dropped. Held is worked out, not stored
}
```

- **Who does what.** Each agent proposes a split on its own, sealed. Where both give a
  task to the same seat, that is settled. Where both want it or neither does, they talk
  for one turn each; then the person decides, with one key. Each says why in terms of what
  it has read already, since that is the real advantage.
- **Areas.** A task reserves paths. Two tasks that reserve the same path are seen before
  the build: one is made to wait, the file is split, or the order of the join is set.
- **Progress** is what the hooks tell (what it edits, which test it ran) and what the agent
  says with `task progress`. There are no percentages.

### An area is a promise, and NyX looks

NyX compares the changed files of a worktree with the area of the task each time a turn
ends (`Repo::status`, then only). A file outside it gives a line in the surface and a
notice to the agent: "`src/remote/host.rs` is not in your task. Ask for it with
`nyx council task area`, or take it back." Nothing is undone by NyX.

A task starts only if [its part of the plan is approved](approval-revisions.md#before-anything-outside-is-touched). It is **held** when that ends, or when anything below it is open: a decision it carries out, one that this [rests on, at any depth](approval-revisions.md#what-rests-on-what), or a task it needs. Tasks without a way to the change go on. One that is done already is "done, for the old plan", and is not joined before it was approved and checked again.

## Worktrees

New in `crates/nyx-git`, as `worktree.rs`:

```rust
impl Repo {
    pub fn worktrees(&self) -> Result<Vec<Worktree>>;
    pub fn add_worktree(&self, at: &Path, branch: &str, from: &str) -> Result<Worktree>;
    pub fn remove_worktree(&self, at: &Path) -> Result<Removed>;   // never forces
    pub fn snapshot(&self) -> Result<Option<String>>;              // see below
}
```

| | Choice | Why |
| --- | --- | --- |
| Where | `~/.nyx/trees/<repository>-<short id>/<seat>` | Outside the repository, so the sidebar, search and watchers do not see each file three times. No space in the path: `Application Support` breaks build scripts |
| Branches | `council/<name>/claude`, `council/<name>/codex`, `council/<name>/joined` | They are seen in the Git panel like any other |
| From | The commit that `HEAD` is at | |
| Ignored files such as `.env` | Not copied. If the repository has a `.worktreeinclude`, as Claude Code reads it, NyX shows the list and asks once | Secrets move only when the person says so |
| Submodules, LFS | Found before the start; the person is told what is missing in a fresh worktree | |
| Build folder | One per worktree. The start says how large that of the repository is, and that each agent makes its own | A shared one would make builds wait for each other |
| Disk | Under 5 GB free, no worktree is made | |

Agents that run already stay in their folder. Two agents in one folder can discuss, but for
Build one of them has to move: NyX offers a new session in a worktree, since an agent cannot
be moved from outside.

## The person's own changes

The working tree of the person is never touched: no stash, no reset, no switch of branch.

| The tree is dirty at the start | What happens |
| --- | --- |
| "From the last commit" | Worktrees start at `HEAD`. The changes stay where they are, and the surface names the files in which the agents may meet them later |
| "With my changes" | `git stash create` makes a commit of the changed tracked files *without* changing the tree or the list of stashes. Worktrees start from it. New files are not in it; NyX lists them and asks |

The snapshot is in the history of the worktrees only. Before landing it is taken out: the
commits of the agents are placed on the real base with `git rebase --onto`, in the joined
worktree, and checked again. If that does not go cleanly the person is told and nothing
is landed.

## Commits

- **Claude Code** commits in its own worktree, with `git commit`, as it does today. So the name and
  address of the person are used as configured, hooks run, and signing works or asks.
- **Codex** cannot in its usual sandbox: the Git folder is read only there, also in a worktree
  ([tried](feasibility-validation.md#what-nobody-had-asked)). So **the person commits it**: when a task is done the surface lists its files and opens
  the Git panel of NyX with them chosen. One commit for each task, and nothing is joined before.
- **NyX may do it instead, if that was turned on in the start of this Council.** It is off, and no setting turns it on for all.

- NyX adds no trailer. Whether an agent adds one is its own setting, and the rules of the
  repository (`CLAUDE.md`, `AGENTS.md`) hold in a worktree as in the repository.
- A hook that refuses a commit is shown with its words, as the Git panel does
  (`Repo::try_commit`, `CommitRefusal`).
- Nobody pushes. A Council has no command for it. An agent that pushes by itself needs the
  permission it needs today.

### A commit for a seat

Only if it was turned on. Each commit needs an approval of its own, which names contents and not "the work of t3":

```rust
pub struct CommitApproval {
    pub task: TaskId,
    pub parent: Commit,                       // the branch of the seat, as it was shown
    pub files: BTreeMap<PathBuf, Option<(Mode, Blob)>>,   // None: removed. A rename is both
    pub message: String,
    pub by: Person, pub op: OpId,
}
```

![What is in the commit, and what is not](prototype/shots/live-commit.png)

1. `task done` names the files. NyX keeps their contents as blobs **at this moment** and shows the diff. Files outside the area are shown apart and not chosen. The person may leave out files, or parts of one.
2. The person approves. What changes in the folder after that is not in the commit.
3. NyX builds the tree in **an index file of its own** (`GIT_INDEX_FILE`), from the approved parent and the approved blobs. It never uses `git add`, `commit -a`, `stash`, `reset` or `checkout`.
4. The hooks of the repository run on this index (`git hook run`). If the tree is another one afterwards, nothing is committed, and the person sees what the hook did and may approve that.
5. `git commit-tree`, with the identity and the signing of the person. Then the branch is moved, only if it is still at the approved parent.
6. In the real index only the committed paths are brought up to date, and of these only the ones that were as before or as approved. So **what was staged stays staged, what was not stays so, and no file of the folder is written.**

| | |
| --- | --- |
| The parent moved meanwhile | Refused, `parent_moved`. Shown again |
| A file has lines of the task and others | Only the approved lines are in the commit, the rest stays as a change |
| Something else is staged in the same file | It stays staged. The surface says so |
| A hook that lies in the repository (`core.hooksPath`, `.husky`), or a filter in `.gitattributes`, differs from the base commit | Not run and not committed. It would run outside the sandbox, and Codex may have changed it |
| A merge or rebase is under way in that worktree | Refused |
| NyX is ended in the middle | The branch was moved or not, nothing in between. `commit_began` and `commit_ended` are in the log, with the tree |

The steps were [tried with real Git](feasibility-validation.md#the-commit-for-a-seat), in a repository made for it, with other things staged and not staged.

## Contracts

A contract is a decision with files and a **shape**: a type, a schema, a list of messages.

```text
 C1  Offline queue messages                         agreed · r2
     Owner of the file: Claude Code
     crates/nyx-remote/src/findings.rs   FindingOp, OpReply
     android/.../findings/Sync.kt        mirrors it
     Check: cargo test -p nyx-remote ops_wire
```

![Contract renegotiation](prototype/shots/20-contract.png)

When it has to change during the build:

1. The agent says `contract change C1`, with the new shape, why, and what it breaks.
2. The decision is reopened. Tasks that use it are **held**: they do not stop in the middle
   of a turn, and are told at the next boundary which part is open. All else goes on.
3. The other seat answers: sign, sign with a concern, or object with another shape. This
   is a topic of at most two turns each.
4. Signed, and [approved again](approval-revisions.md#when-it-ends) as the policy asks: tasks go on, and the check of the contract becomes due again on both
   sides.
5. Who may sign without the person is in the [policy](collaboration-lifecycle.md#who-may-talk-when).

If a file of a contract changes *without* this, NyX sees it at the end of the turn, and says
so to both: "C1 was changed by Claude Code without a word." That is the most common way in
which such work goes wrong.

## Joining

In the worktree `joined`, which starts at the tip of the branch to land on:

1. Before: both branches are committed, contracts are signed, [each part is approved as it is now](approval-revisions.md#before-anything-outside-is-touched), and it was looked [whether the target moved](approval-revisions.md#when-git-moves).
2. The order is by dependency: who provides a contract comes first.
3. `git merge --no-ff` of each branch, in a thread of its own. The commits of the agents
   stay as they are.
4. **A conflict**: NyX gives up this merge (`git merge --abort`), keeps the list of files
   and lines, and asks the owner of the *later* change to merge the other branch into its
   own. In files with two owners, both propose and the other one signs. NyX never solves a
   conflict itself.
5. Checks: the commands that the person approved with the plan. An agent runs them in the
   joined worktree, with its own permissions.
6. Red: the one in whose area the failing test or file is gets it. If that is not clear,
   both look, sealed, and say whose it is.

Twice without success, and the person is asked.

### When it is interrupted

Every step is written to the log before it begins and after it ends. After a restart NyX
looks at what Git says, not at what it meant to do:

| Found | Then |
| --- | --- |
| `MERGE_HEAD` in the joined worktree | The merge was broken off. It is aborted and offered again |
| The worktree is there, and no line says that it was made | It is taken over if its branch is ours |
| The line is there, and the worktree is not | "The folder is gone. The branch is still there." Make it again |
| A lock file of Git | Shown, with its age. Never deleted |
| Commits nobody told of | Counted in; the agent is asked about them |

## Cross-review

![Cross-review](prototype/shots/21-cross-review.png)

It uses `nyx review` as it is. The coordinator starts one review per part, in the joined
worktree, and gives each seat a token of `nyx review` for the part of the **other**:

```mermaid
sequenceDiagram
    participant N as NyX
    participant R as nyx-review
    participant A as Claude Code
    participant B as Codex
    N->>R: start(range: base..codex, origin: council task t4)
    N->>A: review t4, with decisions and kept concerns as questions
    N->>R: start(range: base..claude, origin: council task t2)
    N->>B: review t2
    par sealed
        A->>R: add finding, line 214
        B->>R: add finding, line 88
    end
    A->>R: done
    B->>R: done
    N->>N: both done: reveal
    N-->>B: findings on t4
    B->>N: accept f1, dispute f2
    N->>N: f2 becomes a topic
    B->>R: repair f1, new commit
    N->>A: check f1 again
    A->>R: verify f1 passed
```

- The review is **sealed** like a proposal: neither knows what the other found until both
  are done, so nobody pays back.
- Each answer to a kept concern and each overruled objection is a **question the review has
  to answer**, yes or no with a line.
- A finding is accepted, disputed or "not ours". A disputed one is a topic with a limit of
  two turns; then the person.
- Who wrote the code cannot mark a finding as checked. Who found it checks it.
- A finding that says "this does not do what decision 3 says" carries the decision. It
  either is repaired or reopens it.
- Two rounds by default. What is open then is in the result.

## The result

![Final result](prototype/shots/22-final.png)

One page, in this order, since this is the order in which it is asked:

1. Does it work? The checks, with time and commit.
2. What needs me? Open concerns, overruled objections, disputed findings.
3. What was changed? By task, with its owner, files and lines.
4. Why like this? The decisions, each with its turning points.
5. What did it take? Time, turns, cost where known.

**Landing**: merge, put the commits on top (`rebase`), or leave the branch. NyX shows the
commands it will run. If the branch to land on has moved since it was joined, it is joined and checked again
first, and if that was in files of the plan these are [approved again](approval-revisions.md#when-git-moves). The branch is moved only if it is still at the tip that was approved. If the tree is dirty in a file that would change, NyX refuses and names the file.

### From a changed line back to the first idea

`g w` ("why") on a line in a diff, in the Git panel:

```text
 findings.rs:214   let digest = review.digest();
   ← commit 4be1  Answer every operation with a digest       Claude Code
   ← task   t2    The Mac answers operations
   ← decision 3   What is sent                                approved by you
   ← turning point  E2: 3 edits lost when two phones were offline
   ← claims c3 (Claude Code) and d4 (Codex), round 1
```

The link from a commit to a task is made when the commit appears in the worktree of its
seat while the task runs. It is kept in the log, by the patch id of the commit (`git
patch-id`), so it survives a rebase. Nothing is written into commits.

## Blind comparison

![Blind comparison](prototype/shots/29-blind-comparison.png)

- Two worktrees, the whole objective in each, no contact.
- **Checks the person agrees on before**: tests, a benchmark, a scenario for the browser.
- **The same clicks in both.** With a page per build, what the person clicks in X is done in
  Y as well: found by its role and name, as `nyx web` finds elements. When Y has no such
  element, the two stop being in step, and NyX says where. WebKit and Chromium pages can be
  driven so today; the new part is to send one act to two pages.
- **Side by side, over each other, difference**: pictures of both, compared as
  `nyx-sight` compares frames (`crates/nyx-sight/src/diff.rs`).
- Benchmarks are run by turns, X Y X Y, on the same machine, never at once.
- After the judgement: names, model, time, cost.
- **Parts of both**: the person marks files or hunks in the other diff. They become tasks
  for the winner's author, who works them in, and the other reviews. Hunks are not pasted
  together by NyX.

---

[Back to the Council README](README.md)
