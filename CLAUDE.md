# Working in this repo

Before a change to panes, web pages, saved data or Git status, read
[Where to change what](docs/architecture.md#where-to-change-what): where to
start, who changes the state, the rule to keep and the test to run.

## Builds

- Stay at 4 threads (`CARGO_BUILD_JOBS=4`, and `RUST_TEST_THREADS=4` for
  tests), and use `cargo check` while editing.
- Run only the tests related to the change: the crate that changed
  (`cargo test -p nyx-git`) or the touched modules of the app
  (`cargo test --bin nyx -- remote`). Do not run the whole suite
  (`cargo test --workspace`) unless asked to, and tell whoever the work is
  handed to the same.
- Avoid clean builds: clear `target` only when the disk space is needed.

## Installing

- After every merge or push to `main`, always build that commit and install it
  to `/Applications`, without asking:
  `CARGO_BUILD_JOBS=4 scripts/bundle.sh --install`. A change to documents only
  needs no new build.
- Install only finished work whose related tests pass. Try anything else in
  `target/NyX.app` (`scripts/bundle.sh` without `--install`).
- Check that the installed app is the new build. Do not quit a running NyX: it
  keeps the old build until it is restarted, so say that a restart with ⌘Q is
  needed.
