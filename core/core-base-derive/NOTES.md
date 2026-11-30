# core-base-derive: notes of builder b01 (wave 0)

Three numbers (the builders' host, 8 jobs, load average 29, median of 3, measured by hand because `tools/crate_seconds.sh`
is not there yet):

- `cargo check -p core-base-derive` after a warm one-line edit: **0.19 s** (then 0.57 s more for `core-base`, which sees a changed derive)
- `cargo test -p core-base-derive`: **0.10 s**. It has no test of its own: a proc macro is tested where it is used, in `core-base` (`tests/words_derive.rs`, 5 tests; 6 cases that must not compile, on the trait).
- lines of Rust: **371** (`src/words.rs` 347, copied from `crates/oneiron-derive/src/register.rs`, 346 lines; `src/lib.rs` 24, ported from 129).

## Why this crate exists

A proc macro cannot live in a library crate, so `#[derive(Words)]` is one crate more than the plan counted (24, not 23).
No crate but `core-base` names it, and `core-base` re-exports the derive at `core_base::register::Words`. It names no
crate of the core. Its outside crates, `syn` 2, `quote` and `proc-macro2`, were already built for
`curve25519-dalek-derive`, at the versions of the old lock file, so it adds no outside crate to the workspace.

## Points (id | kind | weight | one line)

B01-D1 | CONTRACT-GAP | medium | The derive admits any row spelling without white space; `core_base::register::Name` admits one alphabet (CF-14). See B01-5 in `core/core-base/NOTES.md`.
B01-D2 | DOCS-DIFFER | light | `lib.rs` is a port, not a copy: the old crate also held `SideKey` (not in brief 01) and ran its examples against the trait's crate through a dev-dependency. The examples are on the trait in `core-base`, so this crate names nothing above it.
B01-D3 | DOCS-DIFFER | light | The messages of the derive still say "Register" (`a Register row is a bare name`). They are the copied text and true in ARCH-0094's words; the trait is `Words` because the trial's `Register<T>` keeps its name.

## Marks

`CHOICE[derive-examples-on-the-trait]` in `src/lib.rs`.
