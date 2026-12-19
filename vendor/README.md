# Vendored crates

## winit

`winit/` is winit 0.30.13 exactly as published on crates.io (upstream commit
e9809ef54b18499bb4f2cac945719ecc2a61061b), wired in with `[patch.crates-io]`
in the top-level `Cargo.toml`. Nyx's changes are kept in separate commits on
top of the import, so `git log -p -- vendor/winit` shows the whole patch.

To move to a newer winit, re-import the release over `winit/`, re-apply those
commits, and drop the patch once upstream handles the case itself.
