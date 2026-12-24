# Skills

Instructions that teach a coding agent to use NyX. Each folder holds a
`SKILL.md`, plain Markdown with a short header that says when to use it, and
beside it the files it names for what is seldom needed: an agent reads those
only when it comes to that. Link or copy the whole folder, not `SKILL.md` alone.

| Skill | What it teaches |
| --- | --- |
| [nyx-web](nyx-web/SKILL.md) | Driving the web page beside the terminal with `nyx web` |
| [nyx-web-learn](nyx-web-learn/SKILL.md) | Keeping a guide to a site in its own repo, with scripts for the slow steps, and correcting it after every run. Needs `nyx-web` |

## Installing

**Claude Code** reads skills from `~/.claude/skills` (for you) or
`.claude/skills` (for one project):

```sh
mkdir -p ~/.claude/skills
ln -s "$PWD/skills/nyx-web" ~/.claude/skills/nyx-web
ln -s "$PWD/skills/nyx-web-learn" ~/.claude/skills/nyx-web-learn
```

**Codex** and **Cursor** read the same kind of folder, from `~/.codex/skills`
and `~/.cursor/skills`:

```sh
ln -s "$PWD/skills/nyx-web" ~/.codex/skills/nyx-web
ln -s "$PWD/skills/nyx-web" ~/.cursor/skills/nyx-web
```

**Agents that read only `AGENTS.md`**: point at the file from the
project's `AGENTS.md`, or from `~/.codex/AGENTS.md` for every project:

```md
When you run inside NyX (NYX_PANE is set) and need a web page, follow
/path/to/nyx/skills/nyx-web/SKILL.md.
```

Any other agent: give it the file's text as part of its instructions, and say
where the folder is, so that it can open the other files. One that cannot open
files needs their text too.
