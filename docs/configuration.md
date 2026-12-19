# Configuration

Nyx reads `~/.config/nyx/config.toml`. Every key is optional:

```toml
font_family = "Menlo"
font_size = 13.0      # 6 - 72
ligatures = true      # the font's coding ligatures (->, !=, >=), if it has any
padding = 14.0        # space around the text of each pane, in points
scrollback = 10000
option_as_alt = true
cols = 100            # initial window size, in cells
rows = 30
# shell = "/bin/zsh"  # defaults to your login shell; quoted like a shell line
#                     # ("zsh -c 'tmux new -A -s main'") or as words (["fish", "-l"])
image_memory = 320    # MiB of decoded inline images kept per terminal
# terminal_name = "nyx 0.1.0"  # XTVERSION reply; defaults to "nyx <version>"
restore_session = true  # reopen the last session's windows, tabs and splits

# [env]                # extra environment variables for every shell
# EDITOR = "nvim"

[glass]
fill = 0.55           # 0.20 - 1.0
blur = 36             # 0 - 60
dim_inactive = true

# [colors]
# foreground = "#DDE3F0"
# background = "#0A0E1C"
# cursor     = "#6FE3B6"
# selection  = "#26324F"
# palette    = ["#1C2233", "..."]   # 16 ANSI colours: 8 normal, then 8 bright
```

Fill and blur changed with the glass controls or a palette preset are written
back to the `[glass]` table; the rest of the file is left as it is.

A setting Nyx does not know, or a value of the wrong type, is skipped and the
rest of the file still applies; what was skipped is shown in the first pane
when Nyx starts. Only a file that is not valid TOML at all is ignored as a
whole.

`shell` names a program on `PATH` or in the usual places (`/etc/paths`,
`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, ...), since Nyx started
from the Dock has only the system's directories on its own `PATH`. Shells get
`LANG` for the system's language and region (as in Terminal) when Nyx's own
environment sets no locale, and none of the variables of the terminal, editor
or coding agent Nyx was started from (`CLAUDECODE`, `GIT_EDITOR`, `VSCODE_*`,
`NVIM`, `SHLVL`, ...). Variables in `[env]` are always set as written.

Ligatures come from the font: Menlo has none, while fonts such as
JetBrains Mono or Fira Code join `->`, `!=`, `>=` and the like. They are
drawn over the same cells as the characters they replace, so the grid,
selection and copy are unchanged. Cells of different colours or styles, and
the block cursor, are never joined. Set `ligatures = false` to draw each
character on its own.

`terminal_name` is what Nyx answers when a program asks for the terminal's
name and version (XTVERSION, `CSI > q`). Some programs choose features, such
as inline images, by that name; set it only if you know what the program
expects. It must be 1 to 64 printable ASCII characters, otherwise the default
is used.

`restore_session` brings back the windows, their size and position, tabs,
splits and each pane's working directory when Nyx starts; a new shell starts
in each pane. The session is kept in
`~/Library/Application Support/Nyx/session.toml`, saved shortly after each
change and when Nyx quits. Closing every window yourself ends the session, so
the next start opens a single fresh window. A directory that no longer exists
falls back to your home, and a window that was on a screen that is gone opens
where macOS puts new windows.

---

[Back to the README](../README.md)
