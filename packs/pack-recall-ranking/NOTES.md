# pack-recall-ranking: notes

This first run ported the pure modules only. Each module, its old lines, its functions and what is left for the
spine are listed in `PORTED.md`. There is no declaration, body or gate yet, so there is no gate table.

- Lines of Rust: 2,494 of code and 1,061 of tests, standing for about 3,390 old lines.
- `cargo check -p pack-recall-ranking`: 0.64 s after a one-line edit, 5.0 s cold, on the builders' machine.
- `cargo test -p pack-recall-ranking --lib`: 57 tests, 1.3 s after a one-line edit, 0.22 s warm.
- Outside crates: none. `proptest` is a dev-dependency taken from the workspace.
- Names other packs lean on: none yet. The forms of `recall.ask` belong to the spine's first build.
