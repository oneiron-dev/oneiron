# pack-span-summary: notes of the first build

The three numbers (on the builders' machine, `tools/crate_seconds.sh pack-span-summary`, run three times while other
builds ran, load about 35 on 30 threads; each run's check is the median of three): `cargo check -p pack-span-summary`
after a one-line edit 0.43, 0.84 and 0.69 s; its tests 2.67, 5.80 and 5.41 s (then 20 tests; now 23: 7 of the pure parts and
the declaration, 16 doors through the base host, one binary); 2,083 lines of Rust by the tool's count: 1,403 of code
(12 of them a property beside the hex reader) and 680 of tests.

## The gate (brief, section 6), sentence by sentence

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | covers are exactly the turns read, a turn with no text is not a cover | PASSED against a test pack in the place of talk | `summary_request_for_one_session_with_a_purpose_and_no_text_lands_a_summary_whose_covers_are_exactly_the_turns_the_body_read` |
| 1 | a caller who passes text is refused | PASSED | `a_caller_who_passes_text_with_a_request_is_refused` |
| 2 | unchanged span and covers: `summary.unchanged`, no model call | PASSED against a test pack in the place of talk | `a_second_request_with_the_span_and_its_covers_unchanged_answers_summary_unchanged_with_the_standing_summary_and_makes_no_model_call` |
| 3 | a turn edited while the writer runs: the batch is refused, nothing lands, the work reads again | NOT PASSED, need SUM-TRY-HOLD (and G4's limit): the work cannot run its try; nested, no edit can be made while the writer runs | none |
| 3 | no writer: `summary.no_writer`, no text made up | PASSED (nested request; the stand-in writer answers `model.no_offer` as model-routing does) | `with_no_writer_the_request_ends_with_summary_no_writer_and_no_text_is_made_up` |
| 4 | after a close, a reopen and a tick, work in flight is found again and one summary stands | PART: one summary stands after a close, reopen and tick (`after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span`); work in flight: NOT PASSED, need SUM-TRY-HOLD | |
| 4 | a cover edited after the landing marks the summary stale | PASSED against a test pack in the place of notes (a turn is written once) | `a_cover_edited_after_the_landing_marks_the_summary_stale` |
| 5 | a reader who may not read one cover gets neither the summary nor a hit on its words; `summary.covers` shows only covers the reader may read | NOT PROVED in this run (no core need): the body reads covers only at the act's place (rule 4), and no set-up was found where a reader holding the power at that place is not shown one of its turns: a member reads the Owner's PRIVATE and RESTRICTED turns there, and a SEALED turn is read by no request, the Owner's included. A first try with a turn in another world showed the summary refused to the member, and also found by no search and read by no one (line SUM-CROSS-WORLD). The view gives the rule (the summary is written with its covers as its lineage, its cover list with `ReadersOfSources`) | none |
| 6 | an erase of one covered turn removes the summary's words in that commit | PASSED (the scan of every stored row; the erase runs at the tick after the Owner's confirm, and the turn's and the summary's words are gone at the same point) | `an_erase_of_one_covered_turn_removes_the_summarys_words_in_that_commit` |
| 7 | an arc reads session summaries and not its own earlier text, and does not land in part | PASSED | `an_arc_reads_session_summaries_and_not_its_own_earlier_text_and_does_not_land_in_part` |
| 8 | a person's edit is a version stamped as that person; a later composing does not replace it; its text waits beside it as a proposal | PASSED against a test pack in the place of notes | `a_persons_edit_is_a_version_stamped_as_that_person_and_a_later_composing_does_not_replace_it_and_its_text_waits_beside_the_edit_as_a_proposal` |
| 9 | money leaving: the writer's call is held before it is made; a refused landing takes a new hold for its retry | NOT PASSED: the stand-in writer declares no money of its own (in model-routing the hold is its nested `model.attempt.paid`); the retry is owed work's, need SUM-TRY-HOLD | |
| 9 | a secret leaving: the records go to the writer only by a route that admits each | NOT PASSED: the route is model-routing's walk; no stand-in here checks it | |
| 9 | data with no copy: a withdraw archives the summary and changes no source row | PASSED | `data_with_no_copy_a_withdraw_archives_the_summary_and_changes_no_source_row` |

The four every pack owes: installed and used with no step by hand
(`a_member_with_the_preset_asks_for_the_summary_of_a_session_and_it_lands_with_one_call_of_the_writer`); close, reopen
and tick (`after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span`); a second reader who must not see, in
the same place without the power and in another place with it (`a_member_with_the_power_in_another_place_is_not_given_a_summary_of_this_place_by_its_id`);
an erase reaches everything with the body switched off
(`with_the_pack_switched_off_the_core_finds_a_summary_and_an_erase_of_a_cover_reaches_every_row_of_it`).

## The old lines each piece stands for

| Piece | Old lines | New lines |
| --- | --- | --- |
| PORT resolving a span and binding its covers (`request.rs`, `request/`, `word_sources.rs`, `derivation.rs`, `purpose.rs`) | 2,404 | `body/records.rs` 154, `body/request.rs` 69 |
| PORT an arc (`arc*.rs`) | 923 | inside `body/records.rs` (session_summaries 25, a period's arcs 18) |
| PORT a session, notes, a self-model | 469 | inside `body/records.rs` (turns, notes); the self-model NOT DONE |
| PORT the status (`status.rs`, `status/arc_status.rs`) | 216 | `body/reads.rs` 65 (with read and covers) |
| PORT the composing (`scope_summary_attempt.rs` and its 22 files) | 5,837 | `compose.rs` 127, `body/compose_work.rs` 127, `model_forms.rs` 181 |
| REWRITE the declaration and verbs (`doors.rs`, `public.rs`, `public_types.rs`, `mod.rs`) | 1,856 | `lib.rs` 122, `declaration.rs` 110, `forms.rs` 181, `body/mod.rs` 237 |
| DROP the signed writer, when an arc is due | 1,182 | 0 |
| Total | 12,887 (the row's 7,657 less its tests file of 607, and the composing's 5,837) | 1,403 |

## Choices and what is NOT done
- `CHOICE[SUM-G1]`: the request composes nested in its own act (`At::composed` in `body/compose_work.rs`), and may
  answer `Answer::waiting_on` for the writer's held call. It BECOMES DECLARED WORK when a try can wait: the work
  `summary.compose` was declared and its entry built and run in this build first, and the core answered
  `gate.work_entry_guarded` (need SUM-TRY-HOLD); on the lead's word the declaration and the entry were taken out again
  (nothing is declared that no code ends in). Then the request answers `.enqueuing(..)` and `Requested::Owed`.
- G101, met: nested in a person's request, the composed text is stamped with that person's id as an Agent writer,
  source Generated; the pack's own holder as the writer is refused by the Gate (`gate.writer_mismatch`, tried).
- The writer is called as `model.generate.unkept`: the answer of `model.generate` is kept by the Gate, and the summary's
  words stayed in a row of `gate.call` after an erase of a cover (found by the scan of sentence 6).
- The brief's loss "money leaving" on `summary.request` and `summary.compose` is not declared: the core refuses a money
  loss with no quote and no payer at the install (`pack.money_without_quote`). Money leaves only in model-routing's verb.
- A period reads the standing arcs of its purpose last written in it (`a_period_reads_the_standing_arcs_written_in_it_and_nothing_else`).
- A branch is read through `talk.read.span` (`BranchAsked { conversation, head }` -> the turn keys up to the head; a
  form of this build's, marked `NAMES[talk]`): `a_branch_is_read_up_to_its_head_turn_and_no_further`.
- NOT DONE: the
  self-model summary; a span larger than one call read in pages and merged with no model (`summary.page_share` is
  declared and not read: the writer's window is model-routing's row and no verb of it gives it); the per-line
  citations are checked and not stored; the writer's own keep line is read and not stored; the vector index.
- The test writer is this crate's own spelling of model-routing's forms; the byte-for-byte check against that pack (guide
  9.15) waits until it lands.

## What stays after an erase, and why
An erase of a cover takes the summary (its entity, document edits, cover list, lineage) and any proposal through
Memory's lineage. No row of this pack's own stays: the cover list is keyed `<summary id>/covers` and erased with the
summary and with any cover. A proposal names the covers alone as its sources (a row written from a changed cover and
from the summary made before that change is read by no one: core news 01, item 2), so an erase of the SUMMARY alone
leaves its proposal, a record of its own that the Owner erases by its key.

## The names others lean on
In `src/lib.rs` and `src/forms.rs`: `summary.request` (`RequestAsked` -> `Requested`), `summary.read`, `summary.status`,
`summary.covers`, `summary.keep`, `summary.edit`, `summary.withdraw`; the kinds `summary.span`, `summary.cover_list`,
`summary.proposal`. `Requested` gained the variant `Landed { summary }` (numbered 2) after the names commit.
