# Nyx

Nyx is a light, GPU-rendered terminal emulator for macOS, with tabs, splits,
a translucent glass window and a command palette.

## Build and run

Requires macOS 13 or later and a Rust toolchain.

```sh
cargo run --release
```

## Bundle and install

```sh
scripts/bundle.sh            # builds target/Nyx.app (ad-hoc signed)
scripts/bundle.sh --install  # also copies it to /Applications/Nyx.app
```

## Configuration

Nyx reads its configuration from `~/.config/nyx/config.toml`. Every key is
optional:

```toml
font_family = "Menlo"
font_size = 13.0
padding = 14.0        # space around the text of each pane, in points
scrollback = 10000
option_as_alt = true
cols = 100            # initial window size, in cells
rows = 30
# shell = "/bin/zsh"  # defaults to your login shell

[glass]
fill = 0.55           # 0.20 - 1.0
blur = 36             # 0 - 60
dim_inactive = true
```

Fill and blur changed with the glass popover (⌘⇧O) or a palette preset are
written back to the `[glass]` table; the rest of the file is left as it is.

## Shortcuts

The command palette (⌘K) lists every command.

## Icon

The app icon is drawn by `scripts/make-icon.swift`. To regenerate
`assets/icon-1024.png`, `assets/Nyx.iconset` and `assets/Nyx.icns`, run from
the project root:

```sh
swift scripts/make-icon.swift
```
