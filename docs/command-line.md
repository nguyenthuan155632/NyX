# Command line

The `nyx` command opens directories in the app from any shell.

```sh
nyx setup path         # once: link `nyx` into ~/.local/bin
nyx                    # open the current directory
nyx ~/work/project     # open a directory
nyx --tab src          # as a tab in the front window instead
nyx edit FILE[:LINE]   # edit a file in this terminal
nyx preview FILE       # show a file as a preview in a new tab
```

Run as `/Applications/NyX.app/Contents/MacOS/nyx setup path` the first time.
`nyx [DIR]` opens a new window with the shell in DIR (the current directory
when none is given; relative paths are taken from where you run it) and
returns at once. If NyX is running, the window opens there; otherwise NyX
starts, restores the last session as usual and opens DIR on top of it. A
path that is not a directory is an error and opens nothing. Started from
Finder or the Dock, NyX behaves as before; `open -a NyX --args DIR` opens
DIR like `nyx DIR` (relative paths are taken from `/`).

`nyx edit FILE[:LINE]` opens FILE in NyX's built-in [editor](editor.md) in
this terminal, at LINE when given. `nyx edit +LINE[:COL] [--] FILE` does the
same with the place given apart, and takes FILE as it is, even when its
name ends in `:12`. `--wrap` or `--no-wrap` before FILE (with or without
`+LINE`) wraps long lines or not, over `[editor] wrap` in the
[config](configuration.md).

`nyx preview FILE` opens a Markdown, image, HTML or CSV file as a
[preview](preview.md) in a new tab of the front window, and returns at once
(NyX starts first if it is not running). When the file is open in a tab
already, that tab is selected and shows the preview. Other files are an
error. The pane under an image's preview runs `nyx view FILE`, which only
names the image and waits for q.

Only one NyX runs at a time, so two of them never restore and overwrite the
same session: the app holds `nyx.lock` in `~/Library/Application Support/Nyx`
and takes requests on `nyx.sock` next to it. A development build run while
the app is open (`cargo run`) still starts, but without restoring or saving
the session, as does a NyX that cannot take the lock for any other reason.

## Tabs

Other programs can list the running app's tabs and switch between them:

```sh
nyx tabs              # one line per tab
nyx tab 4521 2        # make the third tab of window 4521 the active one
nyx tab --id 17       # make the tab with id 17 the active one
```

`nyx tabs` prints a line per tab, windows from front to back and each
window's tabs in tab bar order (sessions, then files: see
[tab groups](shortcuts.md#tab-groups)), with six fields separated by tab
characters: the window's number (the `windowNumber` macOS gives it, which is
also its CGWindowID, so window lists and screen capture find the same
window), the tab's place in the tab bar from 0, `1` for the window's active
tab or `0`, and the title the tab bar shows (its name, the file being
edited or the directory, see [tab titles](shortcuts.md#tab-titles)), with
tabs, newlines and other control characters turned into spaces, and the
tab's group, `session` or `file`, and the tab's id. The group and the id
came last, after the first four, so scripts that read those keep working.
A window not on screen yet is not listed.

```
4521	0	0	nyx	session	3
4521	1	1	main.rs	file	12
88	0	1	~	session	7
```

`nyx tab WINDOW INDEX` selects a tab as a click on it in the tab bar does; it
does not bring the window to the front. A tab's place can change between
`nyx tabs` and `nyx tab` (a tab closed, or moved to the other group);
`nyx tab --id ID` selects by the id from the sixth field instead, which
stays with its tab until the tab closes and is never reused while NyX runs.
Neither command starts NyX; with no app running they fail.

The same requests go straight over `nyx.sock`, one per connection: write the
request, shut down the writing side, read the answer to the end.

| Request | Answer |
| --- | --- |
| `nyx 1 tabs\n` | `ok\n` then a line per tab, as `nyx tabs` prints them |
| `nyx 1 tab <window> <index>\n` | `ok\n` |
| `nyx 1 tab id <id>\n` | `ok\n` |

Nothing may follow the request line. A request the app cannot carry out (an
unknown window or tab, a malformed line) is answered with `error <reason>\n`,
and so is one the app cannot answer within two seconds (`error NyX is
busy`). A NyX older than these requests answers both with `error unknown
request …`.

---

[Back to the README](../README.md)
