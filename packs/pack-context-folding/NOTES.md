# pack `fold` (context folding): notes of the first build and of its mend and follow-up runs

The first mend run (after the second reading of the first build: 2 HIGH, 6 MED, 4 LOW) mended one fold in flight,
the epoch's proof by its sources, the asks' note in the order and the held call's `binds`, the board's fold in pieces,
the list of turns held to the standing epoch, the pins, the declared losses and undo, and two lows. What it changed
is marked "(mend)" below.

The second mend run (after the second reading: 1 HIGH, 3 MED, 3 LOW) mended the in-flight mark that outlived its
work, the note that outlived its ask's row, the ask owed next held to the epoch just landed (and its own asker), the
cut of a span before a pin that overflows the summary's budget, and the two weak tests. What it changed is marked
"(mend 2)" below.

The third mend run (after the third reading: 1 HIGH, 1 MED, 3 LOW) held the pins to the summary's budget of the whole
span read and never cuts to zero steps, ended a board step that finds no epoch, owed the rest of a cut span as the
next fold, and proved that one yes serves a held writer's call. What it changed is marked "(mend 3)" below.

The fourth run (narrow: the carried HIGH of owed_fold.rs 112 to 117 alone) found it is not a fault: the try's word
`gate.work_entry_guarded` is declared taken again, so the work stays queued and the core tries it again after its
back-off (a minute after the first try); the earlier red test ran 8 one-second ticks only. Its test now proves the
fold lands. What it wrote is marked "(run 4)" below; no code changed but a comment.

The fifth run (a follow-up run of the landed pack, after landing 70; built under the chief's leave of 02:25)
named the ask's own row in the writer's held call, proved what the ask shows and what one yes serves, and said what
another model call at the run's place does now. What it changed is marked "(run 5)" below.

The sixth run (a follow-up run of the landed pack; built under the chief's leave of 02:25) mended the HIGH every
run carried: the work's try no longer makes the writer's paid call. The pack's own act `fold.land` makes it, waits
on it when it is held and receives its unkept answer after the yes; the epoch lands in that act's batch. It also
proved a turn redacted between the ask and the yes, named every turn the request is shaped by, and said under which
policy each door holds. What it changed is marked "(run 6)" below.

The eighth run (a follow-up run of the landed pack, after the first outside reading of it: 10 HIGH, 21 MED, 5 LOW,
and the second reading of the seventh run: 2 MED, 4 LOW) took the note out of the travelling work, split the run's
flight state from the note, carried the old read plan into the window, knew a landed epoch by its ask, kept the
epoch's number after an erase, refused a run's writes from a caller the core does not prove holds the run (fail
closed, G82), honoured `fold.tries` 0, and turned the sentences whose tests proved less to IN PART. What it changed is
marked "(run 8)" below.

The level run (Sun 6 Dec, a short run on the landed pack; the owner's rule of that morning: a fold's text is derived
text and carries the HIGHEST level of the span it folds) mended the level of what a fold writes. What it changed is
marked "(level)" below and here:

- (level) A packet (`fold.packet.put`) and an epoch (`fold.write`, landed by `fold.land`) carry the highest band
  (`core_rows::scope::level`) of the rows they are written from: for a packet, the rows it names; for an epoch, every
  turn of the span read. A row the act is not shown, or whose band it cannot read (not one of Memory's records,
  entities, claims or edges; claims and edges since mend run 2), counts as `level::UNSTAMPED`, the core's floor. Before, both were stamped PRIVATE whatever they were written from, so a
  span with a SENSITIVE or RESTRICTED turn gave a summary stamped for a PRIVATE reader. One function does it,
  `band_of_rows` in `src/body/mod.rs`.
- (level) A SEALED row among those rows: a packet is refused `fold.span_sealed`, a fold ends `fold.span_sealed`, and
  nothing is written; never a text stamped SEALED-derived. (mend run 2) A note written from a SEALED turn is refused
  `fold.span_sealed` before the put, by `fold.compact` and by `fold.mark`; a note owed again under a new ask's key is
  not carried when a source of it is sealed since. A note joined from earlier asks is written from every list those
  asks were made on (`AskNote::sources`), so an erase of a turn only an earlier list named takes it too.
- (mend run 2) THE LEAD'S TWO RULES FOR WHAT A FOLD SENDS A MODEL (6 Dec 2026). (A) A row whose level is not known
  never leaves: the ask's note (its row carries no level of its own) is NEVER put in the writer's request, whatever
  the span's band; the span folds without it, as a note not shown always did. This drops the old rule of
  `driver/request.rs` that sent the agent's note to the writer; the request's `note` key is always null and the
  held call no longer names the note's row. (B) Every row whose words go to the writer is a source of the epoch: with
  (A) the only words sent are the cut span's turns, the epoch's `written_from`; no turn of the hot tail goes, so an
  erase of one leaves its words in no table
  (`a_hot_tail_turn_the_note_quotes_goes_to_no_writer_and_its_erase_leaves_its_words_in_no_table`,
  `a_note_over_an_all_public_span_never_reaches_the_writer_and_the_span_folds_into_a_public_epoch`, both run red
  on 7b9b222fb).
- (level) FAIL CLOSED BEFORE THE WRITER (need G109, as claim-extraction does): no route is PROVED allowed for a row's
  words yet (an offer's locality is the catalogue's word), so `fold.land` hands the writer only a span whose highest
  band is PUBLIC. Any other span is not handed to it: the work ends `fold.route_not_proved`, its ask is answered and
  the window keeps the span raw. The place is marked `NEEDS[R8-LEAVE-JUDGE]`: the one leave judge replaces it.
- THE COST, PLAINLY: a person's ordinary PRIVATE talk is not folded by a model until the one leave judge lands. The
  window keeps it raw. The pressure rule does not cut it either: it asks to fold again at its next crossing (one fold
  in flight), and each such fold ends `fold.route_not_proved`; no body of this version answers `fold.window_full` or
  drops a turn, so the cut of a full window is its caller's (the agent loop, not built). Only a log of PUBLIC rows
  folds today, as the tests' logs do.
- The version rises to 0.2.0 (minor): the band a stored packet or epoch carries now means the highest band of its
  sources. Rows of the landed form stay as written, at PRIVATE: AN OLD SUMMARY OF A HIGHER SPAN KEEPS ITS PRIVATE
  STAMP UNTIL IT IS FOLDED AGAIN (a known gap). No cheap re-stamp on read exists in this version: the window and the
  list render an epoch's document and do not rewrite its band; the epoch is written from its turns, so an erase of
  one still takes it, and the core's source rule still narrows it by those sources. The install of 0.2.0 over the
  landed 0.1.0 is NOT PASSED: CODEH-N4.
- NOT PASSED: "a reader cleared only for PRIVATE reads neither the packet nor the summary": no such reader can be
  made through the base host (the Gate gives every member a sight floor of RESTRICTED); the stored band is proved
  instead. And "a summary of a PUBLIC, PRIVATE and SENSITIVE span is SENSITIVE" is not reached through the host: such
  a span is not handed to the writer (above), so no summary of it is written; the epoch's stamp is the same
  `band_of_rows` as the packet's, proved on the packet.

Built under the chief's leave of Thu 3 Dec 02:25: the pack has no wire to a provider, no send of its own, no login,
no money guard of its own and offers no port that other packs fill.

## The three numbers after the eighth run (on the builders' machine, Thu 3 Dec)
- Rust lines this run: src +201 -68 (owed_fold.rs +118 -39, window.rs +35 -21, mod.rs +19, the rest small); tests
  +238 -54 (seven new doors, two doors made stronger, the retry door's ask count read from the Gate). No old file is ported anew: the window's plan is the pre-ported `log_coverage.rs`
  (old `compaction/conversation/log/read_plan.rs`), now reached.
- `cargo check -p pack-context-folding` after a warm one-line edit of `src/lib.rs`: 0.59 s (runs 0.59, 0.57, 0.61).
  `tools/test_change.py`: 134 passed, 0 failed in 6.2 s (the fold binary 6.0 s; load about 17).

## The three numbers after the seventh run (on the builders' machine, Thu 3 Dec)
- Rust lines this run: src +44 -25 (owed_fold.rs); tests +379 -236 (the default-policy doors moved to
  `tests/fold/default_policy.rs`, 318 lines; `writer.rs` 630). `tools/test_change.py`: 128 tests, 0 failed, 3.0 s
  (the fold binary 2.8 s). A warm one-line check was not measured cleanly in this run.

## The three numbers after the sixth run (on the builders' machine, Thu 3 Dec, load about 35)
- Lines of Rust: 6,937 in the crate (5,646 under `src/`; 1,291 under `tests/`). The run added 88 lines of code and
  took out 24 (the land act, its two forms, its declaration), and 99 lines of tests for 25 taken out. No old line is
  ported anew: the land act is the work's body moved, not new rules.
- `cargo check -p pack-context-folding` after a warm one-line edit: 0.5 s. Its tests (`tools/test_change.py`): build
  7.2 s, run 12.2 s; 124 passed in 19.4 s.
- Files opened outside the pack's folder: 9 (the core's body.rs and call.rs, the gate's memory body, proofs-host's
  vault.rs and an example pack, pages 19 and 24 of the core's news, the reading's files).

## The three numbers after the fifth run (on the builders' machine, Thu 3 Dec, load about 27)
- Lines of Rust: 6,799 in the crate (5,582 under `src/`, unit tests in it counted; 1,217 under `tests/`). The run
  added 7 and took 8 lines under `src/` (the binds and their comment) and added 91 and took 16 under `tests/` (75
  net: three doors and four helpers).
- `cargo check -p pack-context-folding` after a one-line edit of `src/lib.rs`: 0.48 s (runs 0.54, 0.46, 0.48).
- `cargo test -p pack-context-folding`: 5.95 s with the build; 78 unit tests and 45 through the base host (4.3 s).

## The three numbers after the second mend run (on the builders' machine, Thu 3 Dec, load about 20)
- Lines of Rust: 6,558 in the crate (5,538 under `src/`, unit tests in it counted; 1,020 under `tests/`). The run
  added 75 and took 14 lines under `src/` (61 net: the in-flight order owed again, the give-ups, the epoch's hold,
  the asker, the cut) and 86 and 8 under `tests/` (78 net).
- `cargo check -p pack-context-folding` after a one-line edit of `src/lib.rs`: 0.98 s (runs 1.76, 0.98, 0.91).
- `tools/test_change.py`: 113 passed (75 unit, 38 through the base host) in 5.0 s; the base-host binary 4.7 s.

## The three numbers after the mend run (on the builders' machine, Thu 3 Dec)
- Lines of Rust: 6,397 in the crate (5,474 under `src/`, unit tests in it counted; 923 under `tests/`). The mend run
  added 164 and took 48 lines under `src/` (116 net: the in-flight asks, the board's pieces, the epoch's check, the
  pins, the binds) and 248 and 16 under `tests/` (232 net).
- `cargo check -p pack-context-folding` after a one-line edit of `src/lib.rs`: 0.72 s (runs 0.97, 0.72, 0.69).
- `cargo test -p pack-context-folding`: 8.9 s with the build; 75 unit tests and 34 through the base host, which ran
  in 4.4 to 7.1 s on a loaded machine (load about 30); `tools/test_change.py`: 108 passed in 4.7 s.

## The three numbers of the first build (three runs of `tools/crate_seconds.sh`, the median given)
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
| 1 | `fold.window` BEFORE A MODEL CALL names the standing epoch by key and version, the stubs, where the raw tail starts, the pressure | IN PART (run 11; was reported PASSED): PROVED, through the base host: the window over a LANDED epoch names it by key and by the version the stored row has, the stubs, where the raw tail starts and the raw turns (`Window::raw`), with the pressure. NOT PROVED: "before a model call": no caller reads the window before its model call in a test; the loop's own call (the pack agent-loop) is the caller, and it is not built | `fold_write_lands_the_epoch_and_its_stub_in_one_batch_and_the_window_names_the_epoch_by_key_and_version`, `after_an_epoch_landed_the_window_names_its_stored_version_and_with_fold_mode_off_answers_the_raw_window_and_no_summary`, `fold_window_names_the_stubs_and_where_the_raw_tail_starts_with_the_pressure_and_with_fold_mode_off_answers_the_raw_window` |
| 1 | with `fold.mode` off: the raw window and no summary | IN PART (run 11; was reported PASSED): PROVED: switched off AFTER a known epoch landed, the window names no epoch, no stub, every turn raw (run 8). NOT PROVED: that the loop's model call is then made from that raw window: the loop's own call waits for the pack agent-loop | `after_an_epoch_landed_the_window_names_its_stored_version_and_with_fold_mode_off_answers_the_raw_window_and_no_summary` |
| 2 | a fold by kind puts a stub with its handle; an unfold appends the original, the earlier text unchanged, the copy can be marked again; no row of the log changed | IN PART (run 8; was reported PASSED): PROVED: the stub with its handle in the window, `fold.unfold` records the step after which the fold's raw turns come again (`Window::unfolded`), no row of the log changed, and a turn appended to the log can be marked. NOT PROVED: that the original is appended: no consumer renders the append (the loop's, waits for the pack agent-loop); the test writes the appended copy itself | `a_fold_by_kind_puts_a_stub_with_its_handle_in_the_window_and_fold_unfold_appends_the_original_at_the_end_the_earlier_text_unchanged_and_the_appended_copy_can_be_marked_again_and_no_row_of_the_log_changed` |
| 3 | `fold.write` lands the epoch and its stubs in one batch | IN PART (run 8; was reported PASSED): PROVED: the epoch and its stub land from the land act, under the default policy too, and no epoch lands without its stub. NOT PROVED by a test: that ONE commit wrote both: the base host hands back the try's receipt, whose changed keys are the core's rows (`gate.call`, `run.*`), and no receipt of the inner land act (tried in run 8); the code puts both in the land act's one batch (`owed_fold.rs`, `land`). (run 8) The landing batch also expects the run's count of epochs at the version read, so two orders for one run cannot both land | `fold_write_lands_the_epoch_and_its_stub_in_one_batch_and_the_window_names_the_epoch_by_key_and_version`, `under_the_default_policy_the_writers_paid_call_is_asked_once_heard_once_and_its_answer_lands_the_epoch` |
| 3 | the board refuses the folded turn's frame after the owed call | PASSED under the Owner's row "reversible work never asks", also for an epoch over 257 turns, sent in pieces of at most 256 (mend); under the default policy the board's one-way fold from a pack's own work is held for the Owner: NOT PASSED, G10 | `after_the_owed_board_fold_the_board_refuses_the_folded_turns_frame_and_no_second_epoch_is_written`, `an_epoch_over_257_turns_folds_the_kept_frame_of_every_folded_turn_in_pieces_of_at_most_256` |
| 3 | a turn changed while the writer runs: refused as stale, nothing lands, the log whole | IN PART: a turn ERASED before the work runs ends it `fold.source_gone`; a turn ERASED or REDACTED while the paid call waits: no request, no epoch, no flight row left, and (run 8) the Owner's NEXT ask owes the fold again and is asked (the ask's flight row is written from no row, so a redaction seals none of it; need FOLD-SEALED-ASK-DELETE withdrawn). NOT PROVED: a change after the writer answered and before the landing's commit (the batch's version expectations are in the code; no test reaches that moment); and (run 14) AFTER A REDACTION THE NEXT FOLD LANDS WITHOUT ITS SEALED NOTE: the next ask's note is written from the turns it was asked on, the redacted one too (its lineage row names it, read in the door), and Memory seals a row written from a redacted source for every reader (ME-13), so the fold's work is not shown the note and its request goes with `"note": null`, as a fold whose note is no longer shown goes (the pack cannot tell a redacted turn from a changed one: no call of core-pack-api says it). Runs 11 to 13 read the hub's `model.not_confirmed` (told `writer.unreadable`) at that request: that was the test's stand-in writer refusing a request with no note, not a fault of the pack or of the hub; the stand-in now answers one as a writer does. The door now proves one request heard (no note, no word of the redacted turn or of the sealed note), and epoch 1. FOLD-HUB-NEXT-FOLD-NOT-CONFIRMED is withdrawn. (run 11, run 12) After an ERASE, NO table of the vault holds the turn's words or the note (every table, the core's too): checked between the erase and the yes, while the paid call waits, and again after the yes | `a_turn_of_the_span_erased_before_the_work_runs_ends_it_with_fold_source_gone_and_nothing_lands`, `a_turn_of_the_span_redacted_between_the_ask_and_the_yes_sends_no_request_lands_nothing_and_the_next_fold_lands_without_its_sealed_note`, `a_turn_of_the_span_erased_while_the_paid_call_waits_leaves_no_row_of_the_fold_holding_it_and_no_flight` |
| 4 | after a close, a reopen and a tick the window names the same epoch, no second epoch for the span | PASSED (with drained work: a reopen with a try still owed is not exercised, the reading's MED 14) | `after_a_close_a_reopen_and_a_tick_fold_window_names_the_same_epoch_and_no_second_epoch_stands_for_the_span` |
| 4 | `fold.idle.rebuild` at its cadence wrote only return estimates | IN PART (run 8; was reported PASSED): PROVED: the rebuild's receipt changes no row of `fold.*` but the estimates' row, with one wait five seconds old. NOT PROVED: the FULL set of what the rebuild wrote (the test filters to `fold.*`), and old and open wait rows at the cadence; whether the old weekly pass pruned wait rows (old `idle_fold/mod.rs` 136 to 224) was not read in this run | `fold_idle_rebuild_at_its_cadence_writes_only_return_estimates` |
| 5 | a reader who may not read one turn gets neither the epoch nor a hit on its words; that reader's window holds the raw turns | PASSED (run 8 asserts the raw turns themselves, where the earlier runs asserted `raw_from` only): the reader at home with one turn of the span in another world is shown no epoch, finds no hit, and its window lists raw exactly the turns it is shown (t0, t2, t3, t4; not t1); the control reader of every turn is shown the epoch and reads the hot tail raw. With it (HIGH 3): two epochs, the earlier erased, the window lists the hole's surviving turns raw and names the later epoch (`Window::raw`, the old read plan; `fold.window` now reads `WindowArgs::turns`; run red: the hole's turns were in no list). Not exercised: a reader shown a later epoch and not shown an earlier one that still stands | `a_reader_at_home_who_may_not_read_one_turn_of_the_span_is_shown_no_epoch_and_no_hit_on_its_words`, `a_reader_who_may_not_read_one_turn_of_the_span_gets_no_fold_of_it_and_that_readers_window_holds_the_raw_turns`, `with_an_earlier_epoch_erased_and_a_later_one_standing_the_window_holds_the_holes_raw_turns_and_the_later_epoch` |
| 6 | an erase of one covered turn removes the epoch's words and the stub's text in that commit | PASSED for the stored words after the erase (`Vault::erase`); the erase's own receipt is not read (the reading's MED 14) | `fold_write_lands_the_epoch_...` (its last part), `an_erase_of_one_covered_turn_removes_the_stubs_text_in_that_commit` |
| 6 | ... the epoch's number and watermark remain | IN PART (run 8; was NOT PASSED): the run's count of epochs (`fold.run_state`, a row of no word written from no row) keeps the last number and the watermark; an erase does not reach it, and the span folded again after an erase is epoch 2, never a second epoch 1 (run red: it was epoch 1). The watermark is kept in that row and read by no verb yet | `after_an_erase_took_its_epoch_a_run_folds_its_span_again_at_the_next_ask` |
| 7 | after `fold.tries` failed summaries no further call is made, the raw window stays with `fold.kept_raw`, nothing dropped | PASSED with a free writer under the Owner's row "reversible work never asks"; (run 7, correcting run 6) under the DEFAULT policy: PASSED for the attempts asked: every try walks the attempts from the first (attempt k's request and its place among the try's calls are the same in every try, so a held or done attempt is found again), two asks an attempt, no ask while one waits through six hour-long back-offs, the paid requests heard are the attempts whose answers were received, and with `fold.tries` 3 three summaries are asked, nothing lands and no ask stays open (`under_the_default_policy_a_retry_after_a_failed_check_asks_twice_an_attempt_and_never_while_one_waits`, `under_the_default_policy_fold_tries_bounds_the_attempts_asked_and_no_ask_is_left_open`, both run red on run 6's code: 12 asks open); (run 7, the reading's LOW) the work ends on `fold.kept_raw`, the land act's word: a land act that gives up answers `GaveUp(word)` and leaves the asks to the work's try, which answers them with that word (before, its delete of the asks withheld every attempt's kept answer and the work ended `fold.writer_unreachable`; run red); (mend 2) a span whose failure line overflows the budget is cut before it and the steps before land | `after_fold_tries_failed_summaries_no_further_call_is_made_the_raw_window_stays_with_fold_kept_raw_and_nothing_is_dropped`, `a_step_whose_failure_line_overflows_the_summarys_budget_ends_the_span_before_it_and_the_next_fold_lands_it` (mend 3: the next fold lands it), `a_run_whose_first_turn_is_only_a_short_failure_line_folds`, `after_a_cut_lands_the_rest_of_the_asked_span_is_folded_next_with_no_second_ask_and_no_note` |
| 7 | money leaving: the writer's call is held on the folded run's line before it is made | NOT PASSED: MW-1 (the hub serves no paid offer), G83 (the line a run's work is paid on) | |
| 8 | a secret leaving: the span goes only by a route that admits every row it was served; on a refused route no epoch lands | NOT PASSED, the core's seam G35 (model-routing's): what leaves today: the text of every turn of the span, the pins and the asker's note, in the request of `model.generate.unkept`, to whatever filler of the port `model.slot` the hub's walk picks for the role `compaction`, local or not; on the Owner's yes to the held paid call under the default policy (two asks: the land act, then the paid call), or with no ask under his row "reversible work never asks". No route is checked against the rows the request is made from: the Gate gives the hub no route of a fill. No test claims this sentence; the refused-route door (a route that does not admit a row: zero requests heard, no epoch) waits for G35 | |
| 9 | at hard pressure the run parks until the work ends; full after the by-kind folds: one ask, nothing cut in silence | PART: the window answers `Hard` at `fold.pressure.hard` (asserted in the sentence-1 test); the parking is the loop's (waits for the pack agent-loop) | |

Beside the gate:
- The four every pack owes: PASSED: `the_pack_is_installed_and_a_mark_is_put_listed_and_taken_back_with_no_step_by_hand`,
  `after_a_close_a_reopen_and_a_tick_the_mark_stands_once_and_an_overlapping_mark_is_refused`,
  `a_reader_without_the_power_and_a_member_of_another_place_neither_mark_nor_see_the_run`,
  `with_the_body_switched_off_an_erase_of_a_turn_takes_the_mark_and_its_note_from_every_stored_row`.
- The port `board.section` of the landed board: `a_frame_built_with_the_filler_fold_shows_the_readers_pending_marks_by_handle_and_no_note`.
  The board's forms and the hub's are the types of the crates `forms-board` and `forms-model-call`, which keep their
  bytes (`kept_bytes.tsv`).
- One fold in flight, not one fold ever (mend; old `compaction/driver/mod.rs` 609 to 615):
  `one_run_folds_twice_one_fold_after_the_other_the_second_epoch_past_the_first`,
  `a_run_whose_fold_ended_kept_raw_folds_again_at_its_next_ask`,
  `an_ask_made_while_a_fold_is_in_flight_is_folded_next_and_no_note_goes_to_the_writer`,
  `after_an_erase_took_its_epoch_a_run_folds_its_span_again_at_the_next_ask` (the epoch's key names its fold's ask:
  a span folded again is never put at a key an erase shut),
  `a_second_ask_while_a_fold_is_in_flight_waits_and_is_owed_next_and_with_no_writer_reachable_no_epoch_lands`.
- The list of turns held to the standing epoch (mend): `an_ask_whose_turns_do_not_begin_with_the_standing_epochs_sources_or_name_none_is_refused`.
- The pins (mend): `a_failed_turns_line_is_a_pin_the_writer_is_asked_to_keep_and_a_summary_that_drops_it_does_not_land`.
- The held writer's `binds` (mend, run 5): `a_held_writers_call_is_asked_and_after_an_erase_before_the_yes_sends_no_request_and_answers_its_ask`,
  `a_held_writers_call_shows_every_row_it_names_and_is_served_under_one_yes_with_no_second_ask`,
  `a_held_writers_call_whose_asks_row_is_erased_before_the_yes_sends_no_request_and_lands_nothing`,
  `another_model_call_at_the_place_between_the_ask_and_the_yes_where_the_fill_turn_stands_leaves_one_yes_serving`,
  `a_held_writers_call_the_gate_ended_is_tried_again_after_the_back_off_and_the_fold_lands`.
- The declaration's losses and undo (mend): `the_writers_money_is_the_hubs_so_no_loss_is_declared_and_fold_write_stays_undo_unstated`;
  the role preset: `a_members_call_of_fold_output_read_is_refused_for_its_power_while_the_verb_is_not_built`.
- The packet: `a_packet_names_the_rows_it_was_read_from_and_an_erase_of_one_takes_its_words`.
- One deadline per parked run: `a_parked_run_has_one_deadline_lead_ms_before_its_cache_ends_a_second_park_moves_it_and_it_fires_once`,
  `a_run_that_comes_back_before_its_deadline_drops_it_and_no_idle_check_fires`.
- Properties: a span's sources; a share of the window (it found an overflow, mended).

## How the writer is called (and what is not yet)
- `fold.compact` keeps the ask and, when no fold of the run is in flight, owes the work `fold.write` over the turns
  past the standing epoch and before the hot tail (`fold.hot_steps`), with each turn's version as read, the reader
  the ask was for, the ask's row and the asks' note (mend). The work is keyed by the ask's own row, so a run folds
  again after a fold landed or was given up; the ask is marked in flight. An ask made while one is in flight waits
  (a second waiting ask joins its note, the old rule); the landing or the give-up deletes only the asks of its order
  and owes the waiting one next. The caller's list of turns must name, at each standing epoch's span, the turns that
  epoch was written from (`fold.stale_request`), and at least one turn (`fold.input_unreadable`) (mend, until G82).
- (mend 2) The in-flight mark never outlives the work it marks: each `fold.compact` that finds an ask in flight
  enqueues that ask's order again under its own key (the core makes nothing for queued or open work and asks again
  work its entry refused), and a try that knows its own failure gives up with the pack's word and answers its ask:
  a turn that does not read (`fold.input_unreadable`), an ask's row gone (`fold.source_gone`, before the writer's
  call, so the note never leaves without its row). At a landing the waiting ask is owed next only when its list
  names the landed span's sources (else it waits: old `compaction/driver/mod.rs` 609 to 615), with its own asker.
  A span is cut before the step whose pin overflows the summary's budget; the epoch is the cut span's.
- (mend 3) The cut as old `compaction_host/pending.rs` measured it: the pins are held to the budget the request
  carries, the share (`fold.summary.share`) of the WHOLE span read, not a share of the window up to the step. Never
  zero steps: a first step whose pin alone passes it is folded alone, the summary's budget raised BY its pins' lines
  (old code ended the pass "the next step's pinned lines do not fit a summary"; raised TO the pins' lines a summary
  could hold nothing but them). After a cut lands and no ask waits, the rest of the asked span is owed at once under
  the same ask, at a new row of `fold.pending` (the work in flight is open: its own key would make nothing). A board
  step that finds no epoch (an erase took it) ends the work and folds no frame.
- A try reads every turn again at its version (gone: `fold.source_gone`; changed: `fold.stale_request`), calls
  `model.generate.unkept` bound by the role `compaction` (its answer is kept nowhere: an erase leaves no summary in a
  kept answer) with the note the order holds and the pins (each failed turn's first console line, old `failure_pin`;
  a summary that drops one fails its check) (mend), checks the reply with the ported `summary_checks` (one byte a token,
  ruling (e)), and lands the epoch and the stub of its span in one batch; the ask goes with it. The summary's one copy
  is the epoch's document: the stub renders from it through the reader's view. A failed reply is tried again, naming the check the
  try before failed and its own number (a try's inner call is named by the work and the request: a same request
  would find the earlier call), up to `fold.tries`; then `fold.kept_raw`. The next tries make the owed call of
  `board.frame.fold`, one piece of at most 256 turns a try (the board's bound), the next piece's start left for the
  next try; a try after a held piece starts again at the first (the board passes over a folded frame) (mend). A try
  that finds its span's epoch landed writes no second one.
- (run 6) WHO MAKES THE PAID CALL: the work's try makes no call that may be held (a try cannot wait on a held act:
  core-pack-api's `NextMove`; an unkept answer is handed to no try: the Gate's H2D-AT-THE-TOP). It calls the pack's
  own act `fold.land` with the order (`LandOrder`: the order, and after a failed check that check and the try's
  number; a first attempt is number 1 whatever the try, so a try after a guarded one makes the same request). The
  core's own advice (the core's news, page 19: "let a verb that waits sit between the try and the unkept call").
  `fold.land` reads the span again, makes the writer's call, WAITS on it when it is held, runs again after the yes
  and receives the unkept answer, and lands the epoch and its stub in its own batch. Its answer (`Landing`), kept by
  the Gate, holds the landing's keys and word, never a word of the summary: the summary's one copy is the epoch's
  document, written from the turns, and goes with their erase. The try that called it ends `gate.work_entry_guarded`
  (declared taken again); the core's next try finds the same act and its kept answer, and goes on to the board.
  UNDER THE DEFAULT POLICY the Owner is asked TWICE for one fold: first for the land act (the pack's own reversible
  work asks; its ask names no row and no money), then for the writer's paid call. The yes to the first cannot cover
  the second: the core's one-yes cover takes only verbs of the held act's own pack or a port fill, and no more money
  than the ask named (page 19, point 1). After the second yes ONE request is heard and the epoch lands. Under the
  Owner's row "reversible work never asks" nobody is asked. One ask for one fold is a need: FOLD-ONE-ASK.
- The binds (the chief's rule of 03:45, landing 61; landing 70) (mend, run 5, run 6): the writer's call names in
  `ActInput::binds` EVERY row its request is shaped by: (run 6) every turn of the span READ, the turns past the cut
  too (the budget the request carries is the share of all of them; before run 6 only the cut span was named:
  `a_held_writers_call_names_the_turns_past_the_cut_its_budget_was_read_from`), THE
  ASK'S OWN ROW (`fold.pending`: the request carries its note from the order's bytes; the act checks the row is
  there, not its note: no path rewrites an ask in flight, so the two cannot differ), and the hub's fill turn at the
  place (`model.fill`, keyed by the place's postcard bytes, the hub's section 0a). The stubs the act reads to number
  the epoch shape no request and are not named. The Gate reads the turns and the ask's row through this body's view
  and the fill turn through the hub's (the hub marks `model.fill` nameable by its callers). Proved through the base
  host with the real hub: the writer's ask shows the span's turns and the ask's row at the versions this body was
  shown, and the fill turn through the hub, and its one yes serves the call; the ask's own row erased between the
  ask and the yes: the held call ends with it, no request leaves, nothing lands, no ask stays in flight; a turn of
  the span erased with the yes given before the erase is taken on: no request leaves, nothing lands, the ask is
  answered. (run 6, correcting run 5, which called it unprovable) a turn of the span CHANGED between the ask and the
  yes (the core's `memory.redact` changes a record in place): no request leaves, no epoch lands, the Owner's ask
  goes, and the core's later try sends nothing and asks nobody. `board.frame.fold` carries row keys only, taken from
  the work's own bytes: no row's content goes into it, so it names none (not a twin).
- (run 7) TRACED, NOT PASSED, need FOLD-SEALED-ASK-DELETE: after that redaction the run's `fold.pending` ask stays
  in flight. The ask is written from the turns it was asked on (`put_table_row` with `asked_on`), so the redaction
  seals it by its lineage, the Owner's alone (shared core page 13, line 17). The land act and the work are not shown
  it: their `answered_and_next` lists no ask and deletes nothing, and both end `fold.writer_unreachable`. The Owner's
  next `fold.compact` is shown it, finds a fold in flight and owes nothing new. A delete of it by key from the pack's
  own act (tried in this run) is refused `memory.not_shown` ("no row can be made at this key by this reader") and
  the work's give-up does not commit; that delete is not kept. The door pins the row (PENDING == 1, with the need's
  id), so it goes red when the core lets the pack's own act take its own sealed row.
- (run 7) The erase door (`an_erase_of_a_span_turn_before_the_yes_to_the_land_act_makes_no_writers_call_and_answers_its_ask`,
  PENDING == 0): not traced which took the row there; the ask is written from the erased turn, so the core's erase
  is the likely taker. The pack's own delete where the turns stay is proved by
  `a_held_writers_call_the_gate_ended_sends_no_request_and_the_next_ask_lands_under_the_owners_row` (no turn erased
  or changed; PENDING == 0 by the land act's give-up).
- A held writer (run 6): see "who makes the paid call" above. H2D-AT-THE-TOP stays filed (a try still receives no
  unkept answer); it no longer blocks a sentence of this pack.
- The work's writer is the pack (class Outside): Memory lets it label content only as the answer of something outside
  (`ToolOutput`). "Generated, under the run's person" is need G101.
- Not read yet: the agent profile's literal pins (no source in this pack) and the packets (the request carries
  neither), the writer's home and self-model (`writer_home` is ported and not called), `fold.writer` beyond `auto`,
  the margin law's measurements.

- (run 8) THE WORK'S ORDER CARRIES KEYS AND VERSIONS ONLY. `WriteOrder` holds no note; an ask gone ends the fold
  before the writer's call. (mend run 2) No note is sent at all (rule A above), so the held call names no note's row. With the pack switched off, an erase of an asked-on
  turn leaves the note in no stored row and in no queued work (`with_the_body_switched_off_an_erase_of_an_asked_on_turn_leaves_the_note_in_no_row_and_in_no_queued_work`,
  run red: `run.pack_work` held it).
- (run 8) THE FLIGHT STATE AND THE NOTE ARE TWO ROWS. The ask (run, the keys of the turns it was asked on, the flag
  "in flight", the asker) is a row of the new kind `fold.run_state`, written from no row: a redaction seals none of
  it, and the work's give-up takes it. The note is a row of `fold.pending` keyed `note/` + the ask's key, written from
  every turn the ask was made on (the note may quote any of them): an erase takes it, a redaction seals it for the
  Owner. After a redaction of a span turn while the paid call waits: no request, no epoch, no flight row, and the
  Owner's next `fold.compact` owes the fold again and is asked (run red: no ask opened, the sealed ask stayed in
  flight). FOLD-SEALED-ASK-DELETE is withdrawn (CORE-CHANGE-REQUESTS.md). (run 12) The pack's deletes (an unmark, a mark folded
  into a stub, an ask and its note) go by Memory's delete of the pack's own row (`MemoryCalls::delete_own_kind`), so a
  deleted row's lineage row goes with it (FOLD-OWN-ROW-DELETE answered; door
  `an_unmark_takes_the_marks_row_and_its_lineage_row_through_memorys_delete`, run red: the lineage row stayed).
- (run 8) A LANDED EPOCH IS KNOWN BY ITS ASK. The stub records the ask whose fold landed it (`StubRow::ask`, at the end
  of the stored form); a try finds its own landing by that ask and by its exact source prefix, never by a span alone.
  A land act finds another order's epoch over any turn of its span and gives up `fold.stale_request` before the
  writer's call; the landing batch puts the run's count of epochs again and expects it at the version read (or
  absent), so of two orders for one run racing to land, the second is stale. Not proved by a door with two orders:
  today every ask's flight row is shown to every reader of the place, so a second order is not made by the doors
  this host can drive.
- (run 8, run 11) A RUN'S WRITES TAKE A PROVED CALLER. `fold.mark`, `fold.unmark`, `fold.stub.put`, `fold.unfold`,
  `fold.compact` and (run 11) `fold.idle.note` and `fold.packet.put` are taken only from the Owner's own act (called by no body) or the pack's own act; every other
  caller, a member holding the verbs at a shared place too, hears `fold.not_your_run` and nothing is written. The core
  proves no binding of a caller to a run (G82) and no list of a run's turns (talk, loop.steps): fail closed until it
  does. An agent marks or folds its own run only when G82 lands. Door:
  `a_member_with_the_verbs_who_names_the_owners_run_is_refused_and_nothing_is_written_or_deleted` (run red: the
  member's unmark deleted the Owner's mark); (run 11)
  `a_member_who_names_the_owners_run_in_an_idle_note_or_a_packet_is_refused_and_the_owners_wait_row_is_unchanged`
  (run red: the member's note that the Owner's run came back was taken and wrote the wait row).
- (run 8) `fold.tries` 0 makes no attempt: no request, the work ends `fold.kept_raw`
  (`with_fold_tries_zero_no_writers_call_is_made_and_the_fold_ends_kept_raw`, run red).
- (run 8) `fold.pending`, `fold.stub`, `fold.wait` and `fold.run_state` stay on the run's machine (the brief's section 3).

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
The spine was 1,721 lines when they were counted (of them 100 the board's forms and 100 the hub's call forms, which
stand now in the crates `forms-board` and `forms-model-call`) for about 1,915 old lines of storage, answers, driver
and landing, plus a declaration the old code did not have.

## What stays after an erase, and why
- An erase of a turn takes every row of this pack that names it: a pending mark, a stub, an ask (rows of tables with
  the reader rule ReadersOfSources, written with the turns as sources), a packet and an epoch (entities whose
  `written_from` names them). Proved by a scan of every stored row (the summary, a note, a packet's text).
- `fold.wait` rows stay: a run's id, the wait's class, session kind and times, and one row of return estimates
  (counts and lengths). No word of content. They go with nothing yet: the run is a row of `agent-loop`.
- The owed work's row (the core's `run.work`) holds the order: the run's id, the turns' keys and versions, a reader's
  id. No content. The writer's call is `model.generate.unkept`: its answer is kept in no row.

## Not done, each with its reason
- (run 7) The doors for a NO to each of the two asks (the land act's, the paid call's): a no is
  `core_checkin::Reply::Deny` through `AnswerArgs`, which no dev-dependency of this pack re-exports; the next run adds
  `core-checkin` as a dev-dependency. Also the door "a yes to the land act, THEN an erase of a span turn before the
  paid call's yes".
- (run 7) After a redaction of a span turn while the paid call waits, the run's ask stays in flight: NOT PASSED,
  FOLD-SEALED-ASK-DELETE (traced under "How the writer is called").
- (mend, piece G) A turn past the writer's input room read in pieces: `turn_pieces` and `flight_window` stand
  unused, and THE PIECES RULE IS NOT RUNNING: the live fold (`fold.land`) never calls them, so a first turn past the
  writer's input room is sent whole, not read in pieces (old `compaction/conversation.rs` 288); they stay unused
  until the hub names the room; the room is the hub's (`context_tokens` of the model row; no name gives it to a caller) and each piece
  needs a writer's pass of its own. The five modules no verb reaches are named in `PORTED.md` as the next run's work
  and their lines are not counted as ported.
- (mend 2) The old cut is ported (`summary_checks::steps_that_pin`; old `compaction_host/pending.rs`, `step_pins`):
  the span ends before the step whose pin overflows the summary's budget, and the steps before it land. (mend 3)
  The "Left" of mend 2 is mended (never zero steps, the whole span's budget). Left: a step whose pin is nearly all of
  it cannot be summarised smaller than itself (the size check), so such a step alone ends `fold.kept_raw`. The agent
  profile's literal pins: no source in this pack.
- (mend 3) NOT DONE: the ask-again path through a try the Gate or the Store refused (third reading, the HALF line of
  owed_fold.rs 112, and the LOW of owed_fold.rs 116: a compact's caller who cannot see a turn of the in-flight ask's
  list owes nothing again, silently). Measured, not committed (a red test): a held writer's call ended
  `gate.envelope_changed` (a first walk at the place put the fill turn it named) leaves its work's try ended
  `gate.work_entry_guarded`; a later `fold.compact` makes no new try, no epoch lands and the ask stays in flight.
  The in-flight mark outlives its work on this path; not mended.
  (run 4) NOT A FAULT: the try's word is declared taken again (declaration.rs), so `work_not_asked_again` rightly
  answers None (the work is queued) and the core makes the next try after its back-off, a minute after the first.
  The red test ticked 8 seconds only. (run 6, correcting run 4 and run 5) That test switched the policy by hand to
  the Owner's row "reversible work never asks" before the retry, and its doc did not say so: the fold landed ONLY
  under that row. Under the default policy (before run 6) the retry opened a second ask whose yes paid for nothing.
  Since run 6 the door is `a_held_writers_call_the_gate_ended_sends_no_request_and_the_next_ask_lands_under_the_owners_row`:
  under the DEFAULT policy the call the Gate ended sends nothing, the land act gives the fold up
  `fold.writer_unreachable` and answers its ask, nothing lands; the agent's next ask lands the fold with no ask
  under the Owner's row (switched in the test with the Owner's own verb, and said so in its doc).
- (run 5, correcting run 4) ANOTHER MODEL CALL AT THE RUN'S PLACE between the ask and the yes, on the core of
  landing 70 and the hub's marked kind: (a) where a walk ran at the place before the ask (the fill turn stands), a
  later walk puts no turn again: the named rows stand as shown and the one yes serves the writer's call, no second
  ask (`another_model_call_at_the_place_between_the_ask_and_the_yes_where_the_fill_turn_stands_leaves_one_yes_serving`);
  (b) where no walk ran there before the ask, the first walk puts the fill turn, which the held call named as not
  there: the Gate ends the held call `gate.envelope_changed` and no request leaves. (run 6) Under the DEFAULT policy
  the land act then gives the fold up `fold.writer_unreachable` and answers its ask: the Owner's two yeses served
  nothing (no money left) and the fold lands only at the agent's next ask, which by the same path asks the Owner
  twice again (not proved by a door); under the Owner's row it lands at that ask with no ask
  (`a_held_writers_call_the_gate_ended_sends_no_request_and_the_next_ask_lands_under_the_owners_row`). THIS IS AN
  OWNER-VISIBLE SECOND ASK THE PACK CANNOT AVOID ALONE: not naming the fill turn makes the hub's fill ask again, and a
  body cannot put the hub's row. Asked of the hub (lead 1's pack model-routing): the fill turn of a run's place stands
  before its first held caller (NEED-NOW, LEAD.md). Also, by the hub's section 0a (not proved by a door of this pack): a change of the
  catalogue made on this machine puts every standing turn again and ends the held call the same way; a change made
  on another machine of the vault ends nothing (the hub's need MR-10).
- (mend 2) Work the core CANCELS (a Grant taken back ends a running fold): the core asks no cancelled work again, so
  the ask stays in flight and the run does not fold again (measured: Grant taken back, given again, a compact, an
  hour: one epoch, two asks wait). FOLD-WORK-CANCELLED, filed; NOT in landing 70: it stays filed (run 5). Meanwhile a person sees `fold.compact` answer with no
  work owed, `fold.list` with no new epoch, and `fold.window`'s raw tail and pressure grow until the run parks.
  (run 4) Corrected: work the core REFUSED after the body answered was said to be asked again at the next
  `fold.compact` (the in-flight ask's order enqueued again under its own key). That holds for work refused for
  good; a try ended `gate.work_entry_guarded` stays queued and the core tries it again after its back-off.
- (mend 2) The next fold's asker (`CompactAsk::asker`, the board frames of the one who asked it) is built and not
  proved: in the test set-up the board keeps no frame for a member (measured: `none: true`, no sections).
- (mend) A refusal of a list of turns not in key order: a turn's key is a record id made by hashing, so key order is
  not log order and such a check would refuse every real log. The log's order is G82's.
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

### The outside reading's lines not reached in the eighth run, each with its reason
- MED 28 (the hub's `partial` dropped): the pack reads the hub's whole answer now (`CallAnswered` of the crate
  `forms-model-call`), `partial` with it, and does not look at it yet: a partial answer that passes the checks may land.
- MED 31 (a cancelled work key enqueued again makes nothing): FOLD-WORK-CANCELLED stays filed; with the flight row
  now content-free, the Owner's next ask after a cancel still finds the ask in flight. Not reached.
- MED 29 (unmark's declared undo `fold.mark` makes a new handle): (run 11) MENDED: `fold.unmark` declares `Unstated`
  (`fold_unmark_declares_no_undo_since_a_new_mark_is_a_new_fold`).
- MED 20, 19, 22, 23, 24, 21, 18 (old rules not carried: the marks a landing takes, the watermark checked against the
  span and tokens, whole-turn sizing to the writer's room, the writer's own voice, the idle rule's prices, the output
  tiers, the pressure's observations): not reached; each is a port of an old rule, larger than the run's minutes.
  The watermark is now KEPT (the run's count of epochs) and not yet checked.
- MED 25 (quadratic scans of a kind stub's outputs): not reached.
- MED 11, 12, 14, 15, 16, 17 (tests that prove less): 12 is answered in part (the redaction door now makes the
  Owner's next compact); 14's erase receipt, 11's frame refusal under the default policy, 15's unchanged bytes,
  16's loop door and 17 are not reached.
- The second reading's LOWs of the seventh run: `asked` is now counted from the Gate (the open asks read after every
  tick, run 8); a door that reaches the body's caller guard and the doors for a NO to each ask: not reached.
- The outside reading's LOWs: 36 (person-shaped fixture names) mended in run 8; 32, 34, 35 not reached.

## Declared class and undo, where a reader may ask
- `fold.stub.put` names `fold.unfold` as its undo (the brief's): the unfold brings the original back into the window,
  which is what the stub took out of it; the stub row stays where the model saw it. `fold.unfold` names none.
- `fold.compact` names none (the brief named `fold.unmark`, which takes back a mark, not the ask).
- `fold.write` is the work's entry: `STANDING_GRANT_WORK`, `Unstated`, called by the core only (the guide, part 3).
  The brief gives it OneWay: tried in the mend run, a work entry declared one-way is never tried with no ask (every
  try ended `gate.work_entry_guarded`), so it stays `Unstated` (a line in the hand-in).
- `fold.write` and `fold.compact` declare no loss. The brief gives both "money leaving" (the writer's nested call):
  tried in the mend run, the validator refuses a money loss with no quote and no payer (`pack.money_without_quote`),
  and the nested call's money is the hub's (the chief, 02:28). Both are pinned by a test with these reasons.
- (run 6) `fold.land`: `REVERSIBLE_WORK`, `Unstated`, callers the holders of its power, which is in no role preset
  and only in the Grant the pack asks for itself; its body refuses an act that is not the pack's own
  (`is_own_act_of`). Declared `STANDING_GRANT_WORK` it is refused at install (`pack.hearing_entry`: that class is an
  entry only the core calls). It declares no loss, like `fold.write` (the money is the hub's).
- `fold.output.read` is left out of the member's role preset until it is built (mend).
- The Grant the pack asks for itself names `fold.land` (run 6), the hub's call and the inner verbs its walk calls in this pack's act
  (`model.generate.unkept`, `model.bind`, `model.attempt.free.unkept`), the board's `board.frame.fold`, its work, its
  jobs, its filler's entry and `memory.read` (a filler's entry and a job see no row of Memory's without it).

## The names other packs lean on
Every verb, form, word and key, written out in full: `NAMES.md` of the builder's hand-in (published beside the pack's names).
The port filled: `board.section` by `fold.section.fill` (each line's key is the first turn of its span). The call
made: `board.frame.fold` with `FoldArgs { reader, run, turns }`, once per landed epoch, in the try after it.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A sealed row is folded by no one and nothing is written from it. Guard: `tests/fold/main.rs::levels::a_packet_written_from_a_sealed_row_is_refused_and_nothing_is_written`. Break: in `src/body/seat_sources.rs`, `band_of_rows`, `if band == level::SEALED {` becomes `if false && band == level::SEALED {`.
