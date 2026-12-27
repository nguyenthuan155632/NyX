# Fonts

The sources of the fonts NyX makes itself. Both are built with Python:

```sh
python3 -m venv .venv && .venv/bin/pip install -r requirements.txt
```

## No Mark Left Behind

A monospace typeface for terminals, drawn from scratch in `no-mark-left-behind/`.
Its cell keeps room above the letters for Vietnamese marks, so stacked ones
(ấ ỗ Ự) are full size and never clipped, and it has the signs that agent
terminals print: `⏺ ⎿ ❯`, the spinner stars, boxes, blocks and braille.

```sh
cd no-mark-left-behind
../.venv/bin/python build.py            # writes dist/NoMarkLeftBehind-*.ttf
../.venv/bin/python specimen.py         # sheets in specimen/, then the checks
../.venv/bin/python specimen.py check   # only the checks
../.venv/bin/python symbols_preview.py  # sheets of the symbols
```

- `nomark/metrics.py`: the cell and the weights; `letters.py` and `marks.py`:
  letters, digits, punctuation and accented letters; `symbols.py`: everything
  else.
- The Android app carries Regular and Bold as
  `android/app/src/main/res/font/no_mark_left_behind*.ttf`. Copy them from
  `dist/` after a build.
- It is under the SIL Open Font License:
  `android/licenses/NoMarkLeftBehind-OFL.txt`.
- On a Mac, copy `dist/*.ttf` to `~/Library/Fonts` and set
  `font_family = "No Mark Left Behind"` in `~/.config/nyx/config.toml`.

## Figtree with Vietnamese

The Android app sets its text in Figtree, which lacks ơ ư and most Vietnamese
letters with tone marks. `figtree-vi/` adds them to the variable font, from
Figtree's own letters and marks plus a drawn horn and hook.

```sh
cd figtree-vi
../.venv/bin/python build.py ../../../android/app/src/main/res/font/figtree.ttf
../.venv/bin/python check.py
```

`figtree-original.ttf` is the font as it came, under the licence in
`android/licenses/Figtree-OFL.txt`.
