# Working in this repo

## Builds

- Stay at 4 threads (`CARGO_BUILD_JOBS=4`, and `RUST_TEST_THREADS=4` for
  tests), and use `cargo check` while editing.
- Test only the crate that changed (`cargo test -p nyx-git`), then run the full
  suite once at the end (`cargo test --workspace --no-fail-fast`).
- Avoid clean builds: clear `target` only when the disk space is needed.
