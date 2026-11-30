# core-gate-read: notes of the cut (builder bgc-gate-cut, wave 0, Tue 1 Dec 2026)

Three numbers: `cargo check -p core-gate-read` after a warm one-line edit **0.24 s** | `cargo test -p core-gate-read` **2.02 s** after an edit (1.56 s with nothing to build) | **4,141** lines of Rust (2,846 without tests).
Measured by hand (`tools/crate_seconds.sh` is not there yet): nelly, 8 jobs, load 12 to 22 from other builders, median of 3, a private const appended to `src/judge.rs` before each run (the edit `price_cut.py` makes). `cargo check --workspace` after the same edit: 1.05 s (this crate, then `core-gate-bodies` and `core-gate`). The uncut Gate, same machine, same way, same hour: check 0.99 to 1.04 s, `cargo check --workspace` 0.96 s, `cargo test -p core-gate` 8.84 to 10.22 s (6.5 s with nothing to build).

What this crate is: the Gate's read side, cut out of the trial's `core-gate` with no line of behaviour changed. Files as they were: `types.rs`, `verbs.rs`, `view.rs`, `judge.rs`, `fold.rs`, `folded.rs`, `words.rs`; new: `lib.rs`, `jobs.rs`. It names neither `core-gate-bodies` nor `core-gate`. Tests: 30 pass, 1 ignored (the 15 of `fold`, 11 of `judge`, 5 of `view`, names kept).

Where a meter would hang (not built): a judgement at `judge::judge_call` and its steps (`prove_actor` to `money`); a fold at `fold::fold_one` and `fold::fold_run`; a read at `view::NarrowedView` (the rows it served); a decode at `judge::args`; the table of verbs at `verbs::build_verb_table`.

bgc-r1 | CONTRACT-GAP | medium | `Folded::with_owners` is a public test builder (CHOICE[bgc-2]): the fixture of `core-gate`'s effect tests set `folded.values.owners` by hand; `values` stays private, no other use of it exists above this crate.
bgc-r2 | TYPE-GAP | medium | `Judged`, `Power`, `Audience`, `WaitFacts`, `ProvedActor`, `Waits`, `Money` are `pub` with the `pub` fields the trial gave them (only the types were `pub(crate)`); Astra's step 5 asked for read accessors on `Judged`; `core-gate` builds a `Judged` itself (`call.rs`, from the steps) and reads its fields on 42 lines, so accessors would not have closed the fields and were not written.
bgc-r3 | CROSS-NOTION | medium | `types.rs` still holds `CommitPlan`, `CommitDone`, `ActHeader`, `Receipt`, `ReceiptEnd`, which only `core-gate` uses; the cut did not force them out, so they stayed (Astra keeps "receipt values" here).
bgc-r4 | TABLE-GAP | light | `judge::words::INPUT_UNREADABLE` (`gate.verb_input_unreadable`) is defined here and declared by the bodies' list (`core_body::part_b::words::ALL`), not by `judge::words::words()`: the order of the core's words is unchanged.
bgc-r5 | CROSS-NOTION | light | `jobs.rs` holds three job names the Gate declares for People (2) and Memory (1); `core-gate/src/tick/people_jobs.rs` defines the same two People names a second time (it did before the cut).
bgc-r6 | SILENT | light | `verbs.rs` has no test in this crate: all six of its tests build the table from `core-gate`'s `tables::tests` and run there (`core-gate/src/verbs/tests.rs`).
bgc-r7 | DOCS-DIFFER | light | The heads of the moved files still speak of "the builders of `call`, `tick`" and of `pub(crate)` seams; left as moved.
bgc-r8 | ORDER | light | 31 items became `pub` for `core-gate` and `core-gate-bodies` (28 in `judge.rs`, 3 in `fold.rs`); `judge_call`, `fold_one`, `refold`, `fold_log` stayed `pub(crate)`: nothing above calls them.

## The joins with Setting and Scope (builder bj2-joins-bodies-1, core wave)

bj2-r1 | CONTRACT-GAP | medium | `TRIAL[join-setting-default]` (`folded.rs`): Setting's reader of a fitted default (`row::read_default`) is not public; the role table's stored default is fitted here through `core_setting::value_fits`, the same condition.
bj2-r2 | TYPE-GAP | medium | `view::Reader` has a third reader, `EveryWorld`: a holder who is no Owner with the read power over the whole vault. Its value is made per row, as the Owner's, by Scope's `reader_scope` and stays below the sealed band; `Everything` is a proved Owner's alone.
bj2-r3 | SILENT | medium | A sealed row shows only through a pack's body: a core body's view is not narrowed, and Memory's core verbs read under the stand-in scope of band 3 (card T13), so through them the Owner does not get a sealed row either.
