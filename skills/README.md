# Skills

Instructions that teach a coding agent to use NyX. Each folder holds a
`SKILL.md`, plain Markdown with a short header that says when to use it, and
beside it the files it names for what is seldom needed: an agent reads those
only when it comes to that. Link or copy the whole folder, not `SKILL.md` alone.

| Skill | What it teaches |
| --- | --- |
| [nyx-web](nyx-web/SKILL.md) | Driving the web page beside the terminal with `nyx web`, and [several at once](nyx-web/swarm.md) with a subagent for each |
| [nyx-web-learn](nyx-web-learn/SKILL.md) | Keeping a guide to a site in its own repo, with scripts for the slow steps, and correcting it after every run. Needs `nyx-web` |
| [nyx-review](nyx-review/SKILL.md) | Showing the findings of a code review in the Git panel with `nyx review`, and saying what became of them |
| [nyx-pilot](nyx-pilot/SKILL.md) | Answering a request that came through Pilot: what its references are, and pointing back at what the person showed with `nyx pilot point` |
| [nyx-council](nyx-council/SKILL.md) | Taking a seat in a Council with `nyx council`: thinking alone, comparing, debating, signing. An agent that is invited is told all it needs, so this one is for who wants it to know more |

## Installing

**Claude Code** reads skills from `~/.claude/skills` (for you) or
`.claude/skills` (for one project):

```sh
mkdir -p ~/.claude/skills
ln -s "$PWD/skills/nyx-web" ~/.claude/skills/nyx-web
ln -s "$PWD/skills/nyx-web-learn" ~/.claude/skills/nyx-web-learn
ln -s "$PWD/skills/nyx-review" ~/.claude/skills/nyx-review
ln -s "$PWD/skills/nyx-pilot" ~/.claude/skills/nyx-pilot
ln -s "$PWD/skills/nyx-council" ~/.claude/skills/nyx-council
```

**Codex** and **Cursor** read the same kind of folder, from `~/.codex/skills`
and `~/.cursor/skills`:

```sh
ln -s "$PWD/skills/nyx-web" ~/.codex/skills/nyx-web
ln -s "$PWD/skills/nyx-web" ~/.cursor/skills/nyx-web
ln -s "$PWD/skills/nyx-review" ~/.codex/skills/nyx-review
ln -s "$PWD/skills/nyx-pilot" ~/.codex/skills/nyx-pilot
ln -s "$PWD/skills/nyx-council" ~/.codex/skills/nyx-council
ln -s "$PWD/skills/nyx-review" ~/.cursor/skills/nyx-review
```

**Agents that read only `AGENTS.md`**: point at the file from the
project's `AGENTS.md`, or from `~/.codex/AGENTS.md` for every project:

```md
When you run inside NyX (NYX_PANE is set) and need a web page, follow
/path/to/nyx/skills/nyx-web/SKILL.md. When asked for a code review there, follow
/path/to/nyx/skills/nyx-review/SKILL.md.
```

**The client asks before each `nyx web`?** Let it run without a question:
`Bash(nyx web *)` in the `permissions.allow` of Claude Code's settings. Codex runs commands in a
sandbox that keeps them from NyX. Allow `nyx web` when it asks, or let its sandbox have the
network, which holds for all commands: `network_access = true` under
`[sandbox_workspace_write]` in `~/.codex/config.toml`.

Any other agent: give it the file's text as part of its instructions, and say
where the folder is, so that it can open the other files. One that cannot open
files needs their text too.
