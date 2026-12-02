# pack `fold` (context folding): notes of the first build

Built on Opus by the chief's leave of Thu 3 Dec 02:25: the pack has no wire to a provider, no send of its own, no login,
no money guard of its own and offers no port that other packs fill.

## The three numbers (on the builders' machine, three runs of `tools/crate_seconds.sh`, the median given)
- Lines of Rust: 6,047 in the crate. This build added 1,721 of code (the declaration, the forms, the body, the copy of
  the hub's call forms) and 757 of tests; the pre-port before it holds 2,584 of code and 992 of tests (`PORTED.md`).
- `cargo check -p pack-context-folding` after a one-line edit: 0.52 s (runs 0.49, 0.52, 0.88 on a loaded machine).
- `cargo test -p pack-context-folding` after a one-line edit: 5.94 s (runs 3.46, 7.98, 5.94; 75 unit tests and 23
  through the base host, which run in about 1.2 to 2.6 s; the rest is the build and the load).

## The gate, sentence by sentence (the brief's section 6)
The log's turns are notes of the notes pack, rows of the test set-up's kind: `talk` has published no names (every
sentence that reads a log waits for the pack talk). The writer is the REAL hub `model` (pack `model-routing`) with
a stand-in filler of its port `model.slot` that answers as a writer does, bound to a FREE offer by the role
`compaction`; the vault holds the Owner's row "reversible work never asks" (`never_ask_for_reversible_work`).

| # | sentence | result | test |
|---|----------|--------|------|
| 1 | the window names the standing epoch by key and version, the stubs, where the raw tail starts, the pressure | PASSED | `fold_write_lands_the_epoch_and_its_stub_in_one_batch_and_the_window_names_the_epoch_by_key_and_version`, `fold_window_names_the_stubs_and_where_the_raw_tail_starts_with_the_pressure_and_with_fold_mode_off_answers_the_raw_window` |
| 1 | with `fold.mode` off: the raw window and no summary | PASSED | the second test above |
| 2 | a fold by kind puts a stub with its handle; an unfold appends the original, the earlier text unchanged, the copy can be marked again; no row of the log changed | PASSED | `a_fold_by_kind_puts_a_stub_with_its_handle_in_the_window_and_fold_unfold_appends_the_original_at_the_end_the_earlier_text_unchanged_and_the_appended_copy_can_be_marked_again_and_no_row_of_the_log_changed` |
| 3 | `fold.write` lands the epoch and its stubs in one batch | PASSED (one batch that expects every turn at the version read) | `fold_write_lands_the_epoch_and_its_stub_in_one_batch_and_the_window_names_the_epoch_by_key_and_version` |
| 3 | the board refuses the folded turn's frame after the owed call | PASSED under the Owner's row "reversible work never asks"; under the default policy the board's one-way fold from a pack's own work is held for the Owner: NOT PASSED, G10 | `after_the_owed_board_fold_the_board_refuses_the_folded_turns_frame_and_no_second_epoch_is_written` |
| 3 | a turn changed while the writer runs: refused as stale, nothing lands, the log whole | PART: a turn ERASED before the work runs ends it `fold.source_gone` and nothing lands; a turn EDITED: the fixture has no edit verb (waits for the pack talk); the landing's batch expects each turn's version, not proved by a test | `a_turn_of_the_span_erased_before_the_work_runs_ends_it_with_fold_source_gone_and_nothing_lands` |
| 4 | after a close, a reopen and a tick the window names the same epoch, no second epoch for the span | PASSED | `after_a_close_a_reopen_and_a_tick_fold_window_names_the_same_epoch_and_no_second_epoch_stands_for_the_span` |
| 4 | `fold.idle.rebuild` at its cadence wrote only return estimates | PASSED | `fold_idle_rebuild_at_its_cadence_writes_only_return_estimates` |
| 5 | a reader who may not read one turn gets neither the epoch nor a hit on its words; that reader's window holds the raw turns | PASSED (the core's own `memory.search` finds the epoch for the Owner and gives the reader no hit) | `a_reader_who_may_not_read_one_turn_of_the_span_gets_neither_the_epoch_nor_a_hit_on_its_words_and_reads_the_raw_turns`, `a_reader_who_may_not_read_one_turn_of_the_span_gets_no_fold_of_it_and_that_readers_window_holds_the_raw_turns` |
| 6 | an erase of one covered turn removes the epoch's words and the stub's text in that commit | PASSED | `fold_write_lands_the_epoch_...` (its last part), `an_erase_of_one_covered_turn_removes_the_stubs_text_in_that_commit` |
| 6 | ... the epoch's number and watermark remain | NOT PASSED: the erase takes the whole epoch and stub rows, the number and span with them; a row with no content that keeps them is the next run's | |
| 7 | after `fold.tries` failed summaries no further call is made, the raw window stays with `fold.kept_raw`, nothing dropped | PASSED with a free writer | `after_fold_tries_failed_summaries_no_further_call_is_made_the_raw_window_stays_with_fold_kept_raw_and_nothing_is_dropped` |
| 7 | money leaving: the writer's call is held on the folded run's line before it is made | NOT PASSED: MW-1 (the hub serves no paid offer), G83 (the line a run's work is paid on) | |
| 8 | a secret leaving: the span goes only by a route that admits every row it was served; on a refused route no epoch lands | NOT PASSED: the route is the hub's walk; the Gate attests no route of a fill yet (model-routing's G35) | |
| 9 | at hard pressure the run parks until the work ends; full after the by-kind folds: one ask, nothing cut in silence | PART: the window answers `Hard` at `fold.pressure.hard` (asserted in the sentence-1 test); the parking is the loop's (waits for the pack agent-loop) | |

Beside the gate:
- The four every pack owes: PASSED: `the_pack_is_installed_and_a_mark_is_put_listed_and_taken_back_with_no_step_by_hand`,
  `after_a_close_a_reopen_and_a_tick_the_mark_stands_once_and_an_overlapping_mark_is_refused`,
  `a_reader_without_the_power_and_a_member_of_another_place_neither_mark_nor_see_the_run`,
  `with_the_body_switched_off_an_erase_of_a_turn_takes_the_mark_and_its_note_from_every_stored_row`.
- The port `board.section` of the landed board: `a_frame_built_with_the_filler_fold_shows_the_readers_pending_marks_by_handle_and_no_note`;
  the copied forms byte for byte: `the_board_forms_this_pack_spells_again_read_the_bytes_of_the_boards_own_crate`,
  `the_hub_forms_this_pack_spells_again_read_the_bytes_of_the_hubs_own_crate`.
- One fold in flight for a run, the ask's note joined, no writer reachable: `two_asks_to_fold_one_run_owe_one_work_whose_note_joins_both_and_with_no_writer_reachable_no_epoch_lands_and_the_raw_window_stays`.
- The packet: `a_packet_names_the_rows_it_was_read_from_and_an_erase_of_one_takes_its_words`.
- One deadline per parked run: `a_parked_run_has_one_deadline_lead_ms_before_its_cache_ends_a_second_park_moves_it_and_it_fires_once`,
  `a_run_that_comes_back_before_its_deadline_drops_it_and_no_idle_check_fires`.
- Properties: a span's sources; a share of the window (it found an overflow, mended).

## How the writer is called (and what is not yet)
- `fold.compact` keeps the ask and owes the work `fold.write`, keyed by the run (one fold in flight for a run), over
  the turns past the standing epoch and before the hot tail (`fold.hot_steps`), with each turn's version as read and
  the reader the ask was for.
- A try reads every turn again at its version (gone: `fold.source_gone`; changed: `fold.stale_request`), calls
  `model.generate.unkept` bound by the role `compaction` (its answer is kept nowhere: an erase leaves no summary in a
  kept answer) with the agent's note of its asks, checks the reply with the ported `summary_checks` (one byte a token,
  ruling (e)), and lands the epoch and the stub of its span in one batch; the ask goes with it. The summary's one copy
  is the epoch's document: the stub renders from it through the reader's view. A failed reply is tried again, naming the check the
  try before failed and its own number (a try's inner call is named by the work and the request: a same request
  would find the earlier call), up to `fold.tries`; then `fold.kept_raw`. The next try makes the owed call of
  `board.frame.fold`; a try that finds its span's epoch landed writes no second one.
- A held writer: the try waits, ends `gate.work_entry_guarded` (declared taken again), and the next try is told the
  unkept answer is not at hand (the Gate's H2D-AT-THE-TOP): it ends `fold.writer_unreachable`. Under the Owner's row
  "reversible work never asks" the call is made in the first try. Under the default policy: NOT PASSED, H2D-AT-THE-TOP.
- The work's writer is the pack (class Outside): Memory lets it label content only as the answer of something outside
  (`ToolOutput`). "Generated, under the run's person" is need G101.
- Not read yet: the pins and the packets (the request carries neither), the writer's home and self-model
  (`writer_home` is ported and not called), `fold.writer` beyond `auto`, the margin law's measurements.

## Old lines (old repository at fc850abbb26)
| piece | old lines | new |
|-------|-----------|-----|
| the pure modules (pre-port, `PORTED.md`) | about 3,800 of the PORT rows | 2,584 code |
| the ledger's verbs: `compaction/folds.rs` lines 254 to 433, `code_run/fold_api.rs` (21) | 201 | `body/ledger_rows.rs` |
| the run's ledger storage: `code_run/storage/folds.rs` (252, a case named by the brief's section 8) | 252 | the rows of `fold.pending` and `fold.stub` |
| the driver's loop and request around the checks: `compaction/driver/mod.rs` lines 1 to 170, `driver/request.rs` (494, the parts not ported) | about 660 | `body/owed_fold.rs` (the work) |
| the epoch and its landing (REWRITE): `compaction/epoch.rs` (189), `stored_epoch.rs` (95), `driver/integration.rs` (345) | 629 | the landing in `body/owed_fold.rs` |
| its own due rows (DROP): `idle_fold/tables.rs` (39); the wait rows and the weekly pass's writes: `idle_fold/mod.rs` lines 136 to 224 | 128 | `body/idle.rs` |
| its own receipts and index (DROP): `compaction/tables.rs` (45) | 45 | none: receipts are the Gate's |
| the declaration (REWRITE, no old file) | 0 | `declaration.rs`, `lib.rs`, `forms.rs` |
The spine is 1,721 lines (of them 100 are the board's forms and 100 the hub's call forms spelt again) for about
1,915 old lines of storage, answers, driver and landing, plus a declaration the old code did not have.

## What stays after an erase, and why
- An erase of a turn takes every row of this pack that names it: a pending mark, a stub, an ask (rows of tables with
  the reader rule ReadersOfSources, written with the turns as sources), a packet and an epoch (entities whose
  `written_from` names them). Proved by a scan of every stored row (the summary, a note, a packet's text).
- `fold.wait` rows stay: a run's id, the wait's class, session kind and times, and one row of return estimates
  (counts and lengths). No word of content. They go with nothing yet: the run is a row of `agent-loop`.
- The owed work's row (the core's `run.work`) holds the order: the run's id, the turns' keys and versions, a reader's
  id. No content. The writer's call is `model.generate.unkept`: its answer is kept in no row.

## Not done, each with its reason
- The epoch's number and watermark after an erase (a content-free row that keeps them): the next run's. Care: such a
  row must not make a reader who is merely not SHOWN the epoch read the span as folded (sentence 5); the core does
  not yet tell an erased row from an unseen one for a reader outside its place (page 18 of the core).
- Folding the pending whole-turn marks at a breakpoint (old `applicable`); the reason of a failed fold written on the
  marks and the ask (old `refuse_pending`); `fold.unmark` while a work is in flight (`fold.already_started` is said
  only of a landed stub).
- `fold.output.read`: no verb stages a run's outputs as large bytes (the run's outputs are `agent-loop`'s; G3).
- `fold.idle.check`: answers Expire by the ported rule while no cache prices are read (model-routing's catalogue);
  Fold needs the prefix's size at the horizon and Keep a 1-token refresh (MW-1); the owner's clock offset at a park
  is not known here, so the bands are read at UTC. Its lapse is today's fixed 60000 ms: ARM-LAPSE-KEY (filed).
- Hooks around a fold (old `compaction/hooks.rs`): not built (G111).
- A power bound to one's own runs (G82): any holder of a verb at the place can name any run id; the run id is the
  caller's word (G76).
- After an erase took the highest fold of a run, the next mark may be given that fold's number again.
- A summary of a run's steps (`loop.steps`, the pack agent-loop) and of a talk's turns (`talk.read.thread`,
  `talk.read.turn`): the log is handed in as row keys; its texts are read as Memory records of the fixture.

## Declared class and undo, where a reader may ask
- `fold.stub.put` names `fold.unfold` as its undo (the brief's): the unfold brings the original back into the window,
  which is what the stub took out of it; the stub row stays where the model saw it. `fold.unfold` names none.
- `fold.compact` names none (the brief named `fold.unmark`, which takes back a mark, not the ask).
- `fold.write` is the work's entry: `STANDING_GRANT_WORK`, `Unstated`, called by the core only (the guide, part 3).
- The Grant the pack asks for itself names the hub's call and the inner verbs its walk calls in this pack's act
  (`model.generate.unkept`, `model.bind`, `model.attempt.free.unkept`), the board's `board.frame.fold`, its work, its
  jobs, its filler's entry and `memory.read` (a filler's entry and a job see no row of Memory's without it).

## The names other packs lean on
Every verb, form, word and key, written out in full: `NAMES.md` of the builder's hand-in (published by the lead).
The port filled: `board.section` by `fold.section.fill` (each line's key is the first turn of its span). The call
made: `board.frame.fold` with `FoldArgs { reader, run, turns }`, once per landed epoch, in the try after it.
