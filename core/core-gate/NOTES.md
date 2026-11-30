# core-gate: notes of the cut in three (builder bgc-gate-cut, wave 0, Tue 1 Dec 2026)

Three numbers: `cargo check -p core-gate` after a warm one-line edit **0.66 s** | `cargo test -p core-gate` **9.73 s** after an edit (6.83 s with nothing to build) | **21,430** lines of Rust (10,566 without tests; the walk is 3,553 of the test lines).
Measured by hand (`tools/crate_seconds.sh` is not there yet): nelly, 8 jobs, load 27 to 41 from other builders, median of 3, a private const appended to `src/call.rs` before each run. `cargo check --workspace` after the same edit: 0.70 s.

What this crate is now: the four entries (`open`, `call`, `tick`, `receive`), the one writer (`commit`), the ports, the signing, the tables of declarations and the walk. Every `impl Gate` is here. `core-gate-read` and `core-gate-bodies` were cut out of it with no line of behaviour changed. The trial's `NOTES-*.md` beside this file are as they were and name files by the paths of the one crate. Tests: 237 pass, 12 ignored, 1 doc test, names kept.

Where a meter would hang (not built): a commit at `commit::commit_at` and its four siblings (`commit`, `commit_call`, `commit_call_at`, `commit_acts_at` in `commit.rs`); a call at `Gate::call` (`call.rs`) and a body's run at `call::run_body`; a tick at `Gate::tick`; an arrival at `Gate::receive`; an open at `Gate::open` (the fold of the whole log is `Folded::at_open`).

bgc-g1 | CROSS-NOTION | medium | `lib.rs` keeps the module paths of the one crate by re-export (CHOICE[bgc-1]): `fold`, `folded`, `judge`, `view`, `words` plainly; `types` adds `host.rs`; `verbs` adds the six tests; `core_body::part_b::replica` adds the steps that need the Gate. No other file of this crate changed for a path. Rewriting the paths and dropping the re-exports is mechanical once the lead's script has run.
bgc-g2 | CONTRACT-GAP | medium | `host.rs` holds `Ports`, `Clock` and `CallAnswer`. Astra's step 5 names `Ports`; `CallAnswer` had to stay too, because the walk adds `is_done` and `is_refused` to it by an inherent `impl` (`walk/bench.rs`); `Clock` went with the ports by choice (the read side reads no clock).
bgc-g3 | CROSS-NOTION | medium | `src/core_body/part_b/replica.rs` holds `hand_over_step`, `Gate::mark_full_copy`, `machine_key_here` and `fullness_here`, under the path the walk names. `fullness_here` has no caller (it had none before).
bgc-g4 | SILENT | medium | The cut shortens the check, not the tests, of an edit below: an edit in `core-gate-read` or `core-gate-bodies` still reaches this crate's 237 tests (6 of the 8 seconds the 343 tests run).
bgc-g5 | TABLE-GAP | light | `tick/people_jobs.rs` defines `people.invitation_end` and `people.way_back_landing` a second time, beside `core_gate_read::jobs` (it did before the cut, beside `tables::jobs`).
bgc-g6 | ORDER | light | `tables::jobs` is now `pub use core_gate_read::jobs`: the bodies arm and disarm a due row by these names and cannot name this crate.
