# pack-recall-ranking: notes

This first run ported the pure modules only. Each module, its old lines, its functions and what is left for the
spine are listed in `PORTED.md`. There is no declaration, body or gate yet, so there is no gate table.

- Lines of Rust: 2,865 of code and 1,210 of tests, standing for about 4,170 old lines.
- `cargo check -p pack-recall-ranking`: 0.48 s after a one-line edit, 5.0 s cold, on the builders' machine.
- `cargo test -p pack-recall-ranking --lib`: 67 tests, 0.57 s after a one-line edit, 0.14 s warm.
- Outside crates: none. `proptest` is a dev-dependency taken from the workspace.
- Names other packs lean on: none yet. The forms of `recall.ask` belong to the spine's first build.
