# pack `fold` (context folding): notes of the first build

Built on Opus by the chief's leave of Thu 3 Dec 02:25: the pack has no wire to a provider, no send of its own, no login,
no money guard of its own and offers no port that other packs fill.

## The three numbers (on the builders' machine, three runs of `tools/crate_seconds.sh`, the median given)
- Lines of Rust: 5,538 in the crate. This build added 1,463 of code (the declaration, the forms, the body) and 499 of
  tests; the pre-port before it holds 2,584 of code and 992 of tests (`PORTED.md`).
- `cargo check -p pack-context-folding` after a one-line edit: 0.44 s (runs 0.44, 0.41, 1.07 on a loaded machine).
- `cargo test -p pack-context-folding` after a one-line edit: 4.02 s (runs 2.32, 4.02, 10.93; 75 unit tests and 17
  through the base host, which run in 1.2 s).

## The gate, sentence by sentence (the brief's section 6)
The log's turns are notes of the notes pack, rows of the test set-up's kind: `talk` has published no names (every
sentence that reads a log waits for the pack talk). No epoch lands in this build (see "Not done": G4 with
H2D-AT-THE-TOP, MW-1), so every clause about an epoch is NOT PASSED.

| # | sentence | result | test |
|---|----------|--------|------|
| 1 | the window names the stubs, where the raw tail starts and the pressure; mode off: raw, no summary | PASSED | `fold_window_names_the_stubs_and_where_the_raw_tail_starts_with_the_pressure_and_with_fold_mode_off_answers_the_raw_window` |
| 1 | ... and the standing epoch by key and version | NOT PASSED: G4 (H2D-AT-THE-TOP), MW-1: no epoch lands | |
| 2 | a fold by kind puts a stub with its handle; an unfold appends the original, the earlier text unchanged, the copy can be marked again; no row of the log changed | PASSED | `a_fold_by_kind_puts_a_stub_with_its_handle_in_the_window_and_fold_unfold_appends_the_original_at_the_end_the_earlier_text_unchanged_and_the_appended_copy_can_be_marked_again_and_no_row_of_the_log_changed` |
| 3 | `fold.write` lands the epoch and its stubs in one batch; the board refuses the folded turn's frame after the owed call | NOT PASSED: G4 (H2D-AT-THE-TOP), MW-1; the board's fold from the pack's own act: G10 | |
| 3 | a turn changed while the writer runs: refused as stale, nothing lands, the log whole | PART: a turn ERASED before the work runs ends it `fold.source_gone` and nothing lands; a turn EDITED: the fixture has no edit verb (waits for the pack talk) | `a_turn_of_the_span_erased_before_the_work_runs_ends_it_with_fold_source_gone_and_nothing_lands` |
| 4 | after a close, a reopen and a tick the window names the same epoch, no second epoch | NOT PASSED (no epoch: G4, MW-1); the ledger's rows stand once after a reopen: `after_a_close_a_reopen_and_a_tick_the_mark_stands_once_and_an_overlapping_mark_is_refused` | |
| 4 | `fold.idle.rebuild` at its cadence wrote only return estimates | PASSED | `fold_idle_rebuild_at_its_cadence_writes_only_return_estimates` |
| 5 | a reader who may not read one turn gets no fold of the span; that reader's window holds the raw turns | PASSED on the stub | `a_reader_who_may_not_read_one_turn_of_the_span_gets_no_fold_of_it_and_that_readers_window_holds_the_raw_turns` |
| 5 | ... neither the epoch nor a hit on its words | NOT PASSED (no epoch: G4, MW-1) | |
| 6 | an erase of one covered turn removes the stub's text in that commit | PASSED | `an_erase_of_one_covered_turn_removes_the_stubs_text_in_that_commit` |
| 6 | ... and the epoch's words; the epoch's number and watermark remain | NOT PASSED: no epoch (G4, MW-1); and the whole stub row goes with the erase today, its number and span with it (a row with no content that keeps them is the next run's) | |
| 7 | money leaving: the writer's call is held on the run's line; after `fold.tries` failed summaries no further call, `fold.kept_raw` | NOT PASSED: MW-1 (paid writer), G4 (H2D-AT-THE-TOP), G83 | |
| 8 | a secret leaving: the span goes only by a route that admits every row | NOT PASSED: the route is model-routing's walk; no writer is called (MW-1, G35 on model-routing's side) | |
| 9 | at hard pressure the run parks until the work ends; full after the by-kind folds: one ask, nothing cut in silence | PART: the window answers `Hard` at `fold.pressure.hard` (asserted in the sentence-1 test); the parking is the loop's (waits for the pack agent-loop) and the work cannot write (G4) | |

Beside the gate:
- The four every pack owes: PASSED: `the_pack_is_installed_and_a_mark_is_put_listed_and_taken_back_with_no_step_by_hand`,
  `after_a_close_a_reopen_and_a_tick_the_mark_stands_once_and_an_overlapping_mark_is_refused`,
  `a_reader_without_the_power_and_a_member_of_another_place_neither_mark_nor_see_the_run`,
  `with_the_body_switched_off_an_erase_of_a_turn_takes_the_mark_and_its_note_from_every_stored_row`.
- The port `board.section` of the landed board: `a_frame_built_with_the_filler_fold_shows_the_readers_pending_marks_by_handle_and_no_note`
  (through `pack-context-board` itself), and its forms byte for byte: `the_board_forms_this_pack_spells_again_read_the_bytes_of_the_boards_own_crate`.
- One fold in flight for a run, the ask's note joined: `two_asks_to_fold_one_run_owe_one_work_whose_note_joins_both_and_with_no_writer_reachable_no_epoch_lands_and_the_raw_window_stays`.
- The packet: `a_packet_names_the_rows_it_was_read_from_and_an_erase_of_one_takes_its_words`.
- One deadline per parked run: `a_parked_run_has_one_deadline_lead_ms_before_its_cache_ends_a_second_park_moves_it_and_it_fires_once`,
  `a_run_that_comes_back_before_its_deadline_drops_it_and_no_idle_check_fires`.

## Old lines (old repository at fc850abbb26)
| piece | old lines | new |
|-------|-----------|-----|
| the pure modules (pre-port, `PORTED.md`) | about 3,800 of the PORT rows | 2,584 code |
| the ledger's verbs: `compaction/folds.rs` lines 254 to 433 (the answers of mark, compact, unfold, list, describe), `code_run/fold_api.rs` (21) | 201 | `body/ledger_rows.rs`, `body/owed_fold.rs` (compact) |
| the run's ledger storage: `code_run/storage/folds.rs` (252, named by the brief's section 8 as a case) | 252 | the rows `fold.pending` and `fold.stub` in `body/ledger_rows.rs` |
| its own due rows (DROP): `idle_fold/tables.rs` (39) | 39 | an armed job per wait row, `body/idle.rs` |
| the wait rows and the weekly pass's writes: `idle_fold/mod.rs` lines 136 to 224 | 89 | `body/idle.rs` |
| its own receipts and index (DROP): `compaction/tables.rs` (45) | 45 | none: receipts are the Gate's |
| the declaration (REWRITE, no old file) | 0 | `declaration.rs`, `lib.rs`, `forms.rs` |
The spine is 1,463 lines for about 626 old lines of storage and answers plus a declaration the old code did not have;
of `forms.rs` (465), 100 lines are the board's forms spelt again.

## What stays after an erase, and why
- An erase of a turn takes every row of this pack that names it: a pending mark, a stub, an ask to fold (each a row
  of a table with the reader rule ReadersOfSources, written with the turns as sources), a packet (an entity whose
  `written_from` names them). Proved by a scan of every stored row, with the body switched off for the mark.
- `fold.wait` rows stay: a run's id, the wait's class, session kind and times, and one row of return estimates
  (counts and lengths). No word of content. They go with nothing yet: the run is a row of `agent-loop`.
- The owed work's row (the core's `run.work`) holds the order: the run's id, the turns' keys and versions. No content.

## Not done, each with its reason
- `fold.write`'s writer and the epoch: the try reads every source again and ends `fold.writer_unreachable` where the
  writer's nested `model.generate` would be: a held call that a try of the work makes is not handed to the next try
  (the Gate's H2D-AT-THE-TOP, open after landing 46), and a paid writer is MW-1. So no epoch, no stub of a whole fold,
  no `board.frame.fold` (G10 besides), no `fold.tries` and no checks applied (the ported `summary_checks` waits).
  The turns' texts are not read at all yet: a turn is `talk`'s row (no names page) or `agent-loop`'s step.
- The reason of a failed fold on the pending marks and the ask (old `refuse_pending`): not written yet.
- `fold.output.read`: no verb stages a run's outputs as large bytes (the run's outputs are `agent-loop`'s; G3).
- `fold.idle.check`: answers Expire by the ported rule while no cache prices are read (model-routing's catalogue);
  Fold needs the prefix's size at the horizon and Keep a 1-token refresh (MW-1); the owner's clock offset at a park
  is not known here, so the bands are read at UTC. Its lapse is today's fixed 60000 ms: ARM-LAPSE-KEY (filed).
- The epoch's number and watermark after an erase: a content-free row that keeps them is the next run's.
- Hooks around a fold (old `compaction/hooks.rs`): not built (G111).
- A power bound to one's own runs (G82): any holder of a verb at the place can name any run id; the run id is the
  caller's word (G76).
- After an erase took the highest fold of a run, the next mark may be given that fold's number again (the number is
  the highest shown + 1).
- `fold.unmark` while a work is in flight: the work folds no mark yet, so `fold.already_started` is said only of a
  landed stub.

## Declared class and undo, where a reader may ask
- `fold.stub.put` names `fold.unfold` as its undo (the brief's): the unfold brings the original back into the window,
  which is what the stub took out of it; the stub row stays where the model saw it. `fold.unfold` names none.
- `fold.compact` names none (the brief named `fold.unmark`, which takes back a mark, not the ask).
- `fold.write` is the work's entry: `STANDING_GRANT_WORK`, `Unstated`, called by the core only (the guide, part 3).

## The names other packs lean on
Every verb, form, word and key, written out in full: `NAMES.md` of the builder's hand-in (published by the lead).
The port filled: `board.section` by `fold.section.fill` (each line's key is the first turn of its span). The call
made: `board.frame.fold` with `FoldArgs { reader, run, turns }` (not yet made: no epoch lands).
