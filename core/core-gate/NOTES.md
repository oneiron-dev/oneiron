# core-gate: notes of the cut in three (builder bgc-gate-cut, wave 0, Tue 1 Dec 2026)

Three numbers: `cargo check -p core-gate` after a warm one-line edit **0.48 s** | `cargo test -p core-gate` **7.79 s** after an edit (5.93 s with nothing to build) | **21,435** lines of Rust (10,571 without tests; the walk is 3,553 of the test lines).
Measured by hand (`tools/crate_seconds.sh` is not there yet): nelly, 8 jobs, load 12 to 22 from other builders, median of 3, a private const appended to `src/call.rs` before each run (the edit `price_cut.py` makes). `cargo check --workspace` after the same edit: 0.47 s. The uncut Gate, same machine, same way, same hour: check 0.99 to 1.04 s, `cargo check --workspace` 0.96 s, `cargo test -p core-gate` 8.84 to 10.22 s (6.5 s with nothing to build).

What this crate is now: the four entries (`open`, `call`, `tick`, `receive`), the one writer (`commit`), the ports, the signing, the tables of declarations and the walk. Every `impl Gate` is here. `core-gate-read` and `core-gate-bodies` were cut out of it with no line of behaviour changed. The trial's `NOTES-*.md` beside this file are as they were and name files by the paths of the one crate. Tests: 237 pass, 12 ignored, 1 doc test, names kept.

Where a meter would hang (not built): a commit at `commit::commit_at` and its four siblings (`commit`, `commit_call`, `commit_call_at`, `commit_acts_at` in `commit.rs`); a call at `Gate::call` (`call.rs`) and a body's run at `call::run_body`; a tick at `Gate::tick`; an arrival at `Gate::receive`; an open at `Gate::open` (the fold of the whole log is `Folded::at_open`).

bgc-g1 | CROSS-NOTION | medium | `lib.rs` keeps the module paths of the one crate by re-export (CHOICE[bgc-1]): `fold`, `folded`, `judge`, `view`, `words` plainly; `types` adds `host.rs`; `verbs` adds the six tests; `core_body::part_b::replica` adds the steps that need the Gate. No other file of this crate changed for a path. Rewriting the paths and dropping the re-exports is mechanical once the lead's script has run.
bgc-g2 | CONTRACT-GAP | medium | `host.rs` holds `Ports`, `Clock` and `CallAnswer`. Astra's step 5 names `Ports`; `CallAnswer` had to stay too, because the walk adds `is_done` and `is_refused` to it by an inherent `impl` (`walk/bench.rs`); `Clock` went with the ports by choice (the read side reads no clock).
bgc-g3 | CROSS-NOTION | medium | `src/core_body/part_b/replica.rs` holds `hand_over_step`, `Gate::mark_full_copy`, `machine_key_here` and `fullness_here`, under the path the walk names. `fullness_here` has no caller (it had none before).
bgc-g4 | SILENT | medium | The cut shortens the check, not the tests, of an edit below: an edit in `core-gate-read` or `core-gate-bodies` still reaches this crate's 237 tests (6 of the 8 seconds the 343 tests run), and its `cargo check --workspace` is 0.1 to 0.2 s slower than in the one crate (1.05 and 1.18 s against 0.96 s). An edit of an entry checks in half the time (0.47 s against 0.96 s).
bgc-g5 | TABLE-GAP | light | `tick/people_jobs.rs` defines `people.invitation_end` and `people.way_back_landing` a second time, beside `core_gate_read::jobs` (it did before the cut, beside `tables::jobs`).
bgc-g6 | ORDER | light | `tables::jobs` is now `pub use core_gate_read::jobs`: the bodies arm and disarm a due row by these names and cannot name this crate.

## The joins with Setting and Scope, second run (builder bj2-joins-bodies-2, core wave)

bj2-g1 | CONTRACT-GAP | medium | The rooting signs the marks the vault holds as rows as the Owner's moves (`core_setting::rooting_mark_moves`), before the batch of values, so the batch's writes of a risky key are judged against the mark they were made under and the rooting changes no mark (`open/rooting.rs`).
bj2-g2 | SILENT | medium | The Grant that let a risky change through is named in the list of changes, not on the receipt: a core body's answer has no field for a Grant it relied on, and the call door builds the receipt's `under` from the verb's judgement alone.
bj2-g3 | ORDER | light | The joins' tests through the Gate are `src/tables/joins_bodies.rs` (six tests, a bench of their own: the walk's bench is private to the walk).
