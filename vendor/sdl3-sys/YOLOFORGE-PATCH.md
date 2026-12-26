# SDL3 Wayland file-drop correction

This is sdl3-sys 0.6.8+SDL-3.4.14, vendored from crates.io (original VCS commit
`42857dd9f189db290039460a8887f4fcaa43041f`). Upstream license notices are retained.
The Rust binding API and ABI are unchanged; their source layout is partitioned
as described below. The functional SDL fix is confined to build.rs and
build-common.rs.

The SDL3 Wayland receiver first accepts `text/uri-list`, but then overwrites
the chosen MIME with `text/plain` if both are offered. It keeps `has_mime_file`
and parses the plain text as URIs, losing file-manager drops on release.

The build now copies the registry-pinned SDL 3.4.14 sources to its private
OUT_DIR and applies one guarded fix: skip plain-text negotiation when a file
MIME was already selected. Cargo's shared registry cache is never modified.
No extra Git checkout, external patch command or system SDL install is needed.
The normal text clipboard remains unchanged. The patch fails closed if its
expected source fragment does not match exactly once during a future upgrade.

`scripts/smoke-gui-wayland.py` reproduces the regression using a real GTK drag
offering both file URIs and plain text; `--uri-only` checks the baseline and
`--thunar` uses an isolated real file-manager instance. No Factory services run.
Remove this override once the pinned SDL release contains the upstream fix.

## Rust source layout

The large generated binding modules are partitioned at complete Rust-item
boundaries. `include!` retains their original public module paths, C ABI,
attributes and type identities. Large keycode/scancode metadata value lists use
constant groups without changing value order or metadata.

When updating the vendored bindings, retain these source partitions. Verify with:

```sh
python3 scripts/loc-histogram.py --languages Rust --check-limit
cargo rustc --locked -p sdl3-sys --lib -- --cfg 'feature="metadata"' --cfg 'feature="debug-impls"'
```
