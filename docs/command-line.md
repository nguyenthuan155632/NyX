# Command line

The `nyx` command opens directories in the app from any shell.

```sh
nyx setup path         # once: link `nyx` into ~/.local/bin
nyx                    # open the current directory
nyx ~/work/project     # open a directory
nyx --tab src          # as a tab in the front window instead
```

Run as `/Applications/Nyx.app/Contents/MacOS/nyx setup path` the first time.
`nyx [DIR]` opens a new window with the shell in DIR (the current directory
when none is given; relative paths are taken from where you run it) and
returns at once. If Nyx is running, the window opens there; otherwise Nyx
starts, restores the last session as usual and opens DIR on top of it. A
path that is not a directory is an error and opens nothing. Started from
Finder or the Dock, Nyx behaves as before; `open -a Nyx --args DIR` opens
DIR like `nyx DIR` (relative paths are taken from `/`).

Only one Nyx runs at a time, so two of them never restore and overwrite the
same session: the app holds `nyx.lock` in `~/Library/Application Support/Nyx`
and takes requests on `nyx.sock` next to it. A development build run while
the app is open (`cargo run`) still starts, but without restoring or saving
the session, as does a Nyx that cannot take the lock for any other reason.

---

[Back to the README](../README.md)
