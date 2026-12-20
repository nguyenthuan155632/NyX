# Prompt

NyX does not draw your shell's prompt: the shell does. This page sets up a
prompt in the colours of the [status bar](status-bar.md), using
[Starship](https://starship.rs) and the config in
[`assets/starship.toml`](../assets/starship.toml).

It has two lines. The first holds chips: the NyX mark, the current folder,
the git branch and, after a command that failed, its exit code; the time
sits at the right edge. The second is the prompt character `❯`, mint, or
orange after a failure.

## What you need

- [Starship](https://starship.rs/guide/#step-1-install-starship) 1.x, e.g.
  `brew install starship`;
- a [Nerd Font](https://www.nerdfonts.com) as the terminal font, for the
  chips' round ends and the branch and clock icons. In
  `~/.config/nyx/config.toml`:

  ```toml
  font_family = "JetBrainsMono Nerd Font"
  ```

## Set it up

1. Copy the config. If you already have a Starship config, keep it first:

   ```sh
   [ -e ~/.config/starship.toml ] && cp ~/.config/starship.toml ~/.config/starship.toml.backup
   cp assets/starship.toml ~/.config/starship.toml
   ```

2. Start Starship from your shell, if it does not already. For zsh, at the
   end of `~/.zshrc`:

   ```zsh
   eval "$(starship init zsh)"
   ```

   Other shells: see [Starship's guide](https://starship.rs/guide/#step-2-set-up-your-shell-to-use-starship).

3. Open a new tab.

To use this prompt in NyX only and keep another one elsewhere, leave your
own config where it is, put this one beside it and point Starship at it
from `~/.zshrc`, before the `eval` line (NyX sets `TERM_PROGRAM` to `nyx`
in its shells):

```zsh
[[ $TERM_PROGRAM == nyx ]] && export STARSHIP_CONFIG=~/.config/starship-nyx.toml
```

## What it shows

| Chip | Shown | Module |
|---|---|---|
| `NyX` | in NyX's shells only (where `NYX_PANE` is set) | `env_var.NYX_PANE` |
| folder, e.g. `…/nyx` | always; the last folder of the path | `directory` |
| branch | in a git repository | `git_branch` |
| `✘ 1` | after a command that failed, with its exit code | `status` |
| time | always, at the right edge | `time` |

The `NyX` chip needs `NYX_PANE`, which the app in the bundle sets and a
development build run beside another NyX does not (see
[Status bar](status-bar.md)).

## Change it

It is an ordinary Starship config; [its documentation](https://starship.rs/config/)
describes every module. The things most likely to be changed:

- **More of the path**: `truncation_length` under `[directory]` is the
  number of folders shown (1 here).
- **Colours**: each chip's `style` holds its text and background colours,
  and the two `[…](fg:#…)` pieces around it are its round ends, which take
  the same background colour.
- **No Nerd Font**: remove those two pieces around each chip, and replace
  the `symbol` of `[git_branch]` and the clock in `[time]` with plain text.
- **Order, or fewer chips**: edit the `format` at the top; each `$name` is
  one module.

The cursor keeps the colour of your terminal theme; a prompt cannot change
it after a failure.

---

[Back to the README](../README.md)
