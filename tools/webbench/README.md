# webbench

Checks when `nyx web` answers. `server.py` serves small pages of which it is
known what they show once they are done, and delays its answers by a given time.
`run.py` drives one copy of NyX through them and judges each reply.

```sh
cargo build --bin nyx
clang -dynamiclib -fobjc-arc -framework Cocoa -framework WebKit -o /tmp/sight.dylib tools/webbench/sight.m
python3 tools/webbench/run.py --sight /tmp/sight.dylib              # all pages, at 0, 300 and 3000 ms
python3 tools/webbench/run.py --delays 300 button-fetch feed        # two of them, at one
python3 tools/webbench/server.py                                    # only the pages, to look at them
```

It needs macOS and Python 3, and nothing else. The copy is made from
`target/debug/nyx` (or `--nyx FILE`) in a temporary directory (or `--dir DIR`),
with a home of its own, and is closed at the end. A window that is covered runs
the timers of its page only once a second, and draws nothing: `--sight` keeps
WebKit from noticing that, so that you can go on with your work meanwhile.

## Verdicts

| Verdict | The reply |
| --- | --- |
| `right` | came once the page showed all it was going to because of the command |
| `early, said so` | came before that, with a line that says so |
| `WRONG` | came before that and did not say so; or a click landed where a person could not have clicked |
| `hung` | came only as time was up, or the end of a list was never told |
| `refused` | is an error where none was expected |

The seconds are for you to read; nothing is judged by them. A verdict that
changes with the delay is listed at the end: it means that something is decided
by a time that suits one server only.

## Known limits

The cases named `limit-…` are counted on their own. Nothing in these pages tells
what is to come, so no rule can be right about them without a word from outside,
such as `--until-text`:

- `limit-spinner`: a click shows “Loading…” and a timer replaces it, with
  nothing loaded meanwhile.
- `limit-feed`: a list asks for more only a while after it was scrolled to its
  end.
- `limit-abort`: a script gives up its own load while the page has another open.
  WebKit does not tell of the end of the first.

`abort-open`, a page that gives up a load as it opens and asks again, is
answered with all of its text, but late and with `note  not settled`: the load
that was given up is taken for one that is still open.
