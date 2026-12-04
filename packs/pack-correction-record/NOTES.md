# The correction pack (`pack-correction-record`): notes of its first build and its mend run

- Lines of Rust after the mend run: 1,918 code (of them about 615 the COPY of the old text diff), 621 tests; 2,539 in
  all (the first build: 1,776 and 609). The old code it stands for: about 4,700 lines (the table below).
- `cargo check -p pack-correction-record` after a one-line edit: 0.9 s; its tests: 3.4 to 7.2 s with the build
  (22 tests, 0.7 s of running); `tools/test_change.py` on the builders' machine under load (load 38 to 48).
- Files opened outside the crate: about 49 (the guide, the briefs, two example packs, the old files of the table, and
  the core and `proofs-host` files whose signatures the code calls), 20 of them only through a search.

## The gate (the brief, section 6), after the mend run

A capture proves the outcome from the settlement's row (the core's second rule: what arrives is data, not proof). The
one settlement the core has is a settled ask of Check-in (kind `checkin.ask`; `checkin.answer_given` is an answer on
its way to the deciding machine, deleted when judged, and settles nothing). Its stored form, `core_checkin::AskRow`
with its `Settlement`, is not reachable from `core_pack_api`, so the capture refuses it (`correction.settlement_not_readable`)
and NO record can be written through a door until need CORR-SETTLED-ASK lands. Every sentence that needs a record is
NOT PASSED for that need; what the rows alone prove is proved by unit tests over a view of rows (`src/tests.rs`).

| # | Sentence | State | Test |
|---|---|---|---|
| 1 | changed work gets one record whose size comes from the recorded edits; a capture that hands in a size is refused | NOT PASSED, G28 and CORR-SETTLED-ASK. The refusal of a size: PASSED | `a_call_of_correction_capture_that_hands_in_a_size_is_refused` |
| 2 | let stand: untouched, no delta; rejected: no final version | NOT PASSED, CORR-SETTLED-ASK. On the rows: the ends must fit the outcome the settlement proves | `the_ends_must_fit_the_outcome_the_settlement_proves` (unit) |
| 3 | the stored record holds two refs and counts and no text | NOT PASSED, CORR-SETTLED-ASK (the form holds none: `forms::RecordRow`) | none |
| 4 | a second capture writes no second record; a void is a later record and the first stays | NOT PASSED through a door, CORR-SETTLED-ASK. On the rows: the id comes from the settlement alone, one standing record, the first stays after a void, the capture after a void takes the next record | `a_record_id_comes_from_the_settlement_alone_and_after_a_void_from_the_settlement_and_the_voided_record`, `a_settlement_has_one_standing_record_and_a_capture_after_a_void_takes_the_next_record` (unit) |
| 5 | after a close and a reopen, one tick writes the capture owed for a settlement from before the close, once | NOT PASSED, CORR-SETTLED-ASK: no `hears` and no hearing job are declared, because the entry could prove nothing from a heard ask; `document-editing`'s kind is a `NAMES[document-editing]` place | none |
| 6 | a reader who may not read both versions reads no record; tally: three counts, a mean size, no text | first half NOT PASSED, CORR-SETTLED-ASK. "No text": PASSED (the answer has no text field; the carried model is an id) | `the_tally_counts_outcomes_beside_the_mean_and_carries_a_weak_prior_from_the_latest_other_model` (unit), `with_no_record_the_tally_answers_three_counts_and_no_mean_and_the_streak_writes_nothing_and_opens_no_ask` |
| 7 | an erase of either version seals the record; twelve untouched read as twelve, eleven after one is erased | NOT PASSED, CORR-SETTLED-ASK. The record goes with the erase; the brief said sealed (the guide's ruled line wins: an erase leaves no content, no row and no mark of the pack's; the record names the settlement and both versions as its sources). Both ends (a proposed version; the final version of changed work) wait for a record through a door | none |
| 8 | pairs: only bodies the reader may read; leaves out what the Owner's governed read withholds; nothing from talk off the record; no outside request | NOT PASSED: CORR-SETTLED-ASK (bodies, with a member who holds `documents.read`), CORR-WITHHELD (a pair the view withholds is never seen, so it is not counted), CORR-OFF-RECORD (nothing a body or its view sees marks talk off the record). No outside request: PASSED | `with_no_record_the_tally_answers_three_counts_and_no_mean_and_the_streak_writes_nothing_and_opens_no_ask` |
| 9 | streak writes nothing and opens no ask | PASSED on a vault with no record; with records NOT PASSED, CORR-SETTLED-ASK | `with_no_record_the_tally_answers_three_counts_and_no_mean_and_the_streak_writes_nothing_and_opens_no_ask` |

The rule the mend run adds a door test for: a capture of a row that is no settlement, or of no row, is refused with
one word and writes no record (`a_capture_of_a_row_that_is_no_settlement_or_of_no_row_is_refused_with_one_word_and_writes_no_record`);
and a capture that names a real ask of Check-in is refused and writes no record
(`a_capture_that_names_an_ask_of_check_in_is_refused_and_writes_no_record_while_the_pack_cannot_read_its_settlement`).
In that test the act's view gives the body no row of `checkin.ask` at all (the refusal is the word of a missing row):
need CORR-SETTLED-ASK is both the row in the view and its readable form.

Owed by every pack: installed and used with no step by hand (every test: `install`, then calls). Close, reopen and
tick; a second reader with a control record; an erase with the body switched off: each needs a record, NOT PASSED for
CORR-SETTLED-ASK (the first build proved them on a caller's word, which the second reading refused).

## The old lines (paths of the old repository, `wc -l`)

| Piece | Mark | Old | Here |
|---|---|---|---|
| the text diff, `edit_distance/myers.rs` | COPY | 642 | `measure/text_diff.rs` 630 (lengths added to its answer; a dead helper left out) |
| the delta's schema and `d_norm`, `delta/schema.rs`; the guard, `graduation/posterior.rs` | PORT | 140 + 51 | `measure/mod.rs` 92 |
| the tally and the carried prior, `routing/` (less `ladder.rs`, `version.rs`) with `prior.rs` | PORT (PART) | 1,807 | `tally.rs` 99, `body/read.rs` (tally) |
| the declaration, the row, the capture: `tables.rs`, `delta/store.rs`, `delta/mod.rs`, `oneiron-records` and `oneiron-verb-wire` `edit_distance/` | REWRITE | 964 | `declaration.rs` 90, `forms.rs` 265, `body/write.rs` 159, `body/mod.rs` 194 |
| pairs, `reservoir.rs` and `reservoir/eligibility.rs` | PORT (PART) | 1,320 | `body/read.rs` (pairs) |
| the three lanes' chooser, recorded edits, field diff: `delta/lanes.rs`, `delta/op_stream.rs`, `delta/endpoint.rs` | PORT | 922 | NOT DONE (the text lane only) |
| text by reference, `text_ref.rs` | PORT (PART) | 871 | refs as `VersionRef`, ends read through `documents.read` |

## Choices

- CHOICE[corr-record-table]: the record is a row of the pack's own table (`Shape::Table`, `ReaderRule::ReadersOfSources`)
  written with its settlement and both versions as sources, not a record of Memory's: it holds ids, refs and counts and
  no content; the reader rule gives it only to whoever may read every source, and an erase of a source takes it.
- CHOICE[corr-record-id]: a record's id comes from the key of its settlement alone (the brief, section 2), so two
  machines that capture one settlement write the same row whatever ends they name, and a capture is reads by key.
  A void is a row at `<record id>/void`. The record a settlement takes after a void has the id made from the
  settlement and the voided record (a row, never a count or an order of arrival) and names it in `after_void`; a
  capture walks first record, void, next record by key, under a ceiling in code.
- CHOICE[corr-void-undo]: `correction.void` names `correction.capture` as its undo: a capture of the same settlement
  after a void writes the new standing record (proved on the rows; through a door it waits for CORR-SETTLED-ASK).
- CHOICE[corr-measure-constants]: the text diff's two constants (1,024 steps, 60 percent) stay constants of the measure's
  version. The moved weight is the Setting `correction.measure.moved` (200 per mille = the old `2 · MOVE_DISCOUNT`); each
  record names the weight and the measure's version, and the tally's mean takes only records of the weight in force.
- `correction.pairs.leave_out_withheld` is taken out: it guarded nothing the view does not already hold (a pair that
  cannot be read is always left out and counted). The brief's ruling (a) comes back with need CORR-WITHHELD.
- The four receipt words of the brief (`correction.untouched`, `.changed`, `.rejected`, `.voided`) are NOT declared:
  a done act cannot name its receipt's word yet (filed as a need by another pack), and the pack declares nothing no
  code ends in.
- `settled_at` and `settled_by` of a record come from the settlement's row and are stored in the record; the row's own
  stamp says who captured it and when. "Newest first" and the streak's "in a row" follow the settlement's moment.
- The model pin and the type of task of a capture are labels of the caller (needs G15, G61): they sort a record into
  a tally and prove nothing about the outcome.
- The pack asks for itself `documents.read` and `memory.read`: it is a holder on the way of the nested read of a version.
- `NAMES[document-editing]` places: `body/write.rs` (`DOCUMENTS_READ`, `DocumentAt`, `DocumentText`: the read of a
  version, place from the input), `declaration.rs` (the Grant it asks), the test pack.

## Ceilings (rule 5: in code, set high, a refusal names them) and the one new key

- `forms::NAME_BYTES` 128: a model pin, a type of task (`correction.over_bound`).
- `forms::PAGE_ROWS` 1,024: the rows one step of a read takes from the table; a read walks every page and is never
  refused for the table's size.
- `forms::LIST_CEILING` 4,096 records in one `correction.list` (a larger count: `correction.over_bound`).
- `forms::VOID_CHAIN_CEILING` 4,096 voided records of one settlement walked by a capture (`correction.over_bound`).
- `forms::TEXT_BYTES` 16 MiB of a version's text read back (a capture is refused `correction.over_bound`; in `pairs`
  the pair is left out and counted under that word); `forms::PAIRS_ANSWER_BYTES` 32 MiB of bodies in one page of pairs.
- The Setting `correction.pairs.page` (normal, default 100, at most `forms::PAIRS_PAGE_CEILING` 4,096): the pairs of
  one page; the next page is asked with the cursor. The old reservoir exported whole and had no page number.
- The text diff's own cap (1,024 steps): past it the counts are an upper bound and `approx` says so (the old rule).

## What stays after an erase

Nothing of the pack's: a record and its void name the settlement and both versions as sources, so an erase of any of
them takes both rows (as the core does it for a row written from sources; the proof through a door waits for
CORR-SETTLED-ASK). A write answers ids, a state and a flag, never words.

## What is NOT done

- The recorded edits lane and the field diff lane, and the chooser between the three (old `delta/lanes.rs`,
  `op_stream.rs`, `endpoint.rs`): they read `document-editing`'s recorded operations, whose form is not published (G28).
- Any record through a door: the capture refuses a settled ask it cannot read (CORR-SETTLED-ASK).
- The capture as owed work on a heard settlement: no `hears`, no hearing job (CORR-SETTLED-ASK for the core's ask;
  `document-editing`'s kind when that pack is in the build; G62 for a changed act linked to its ask).
- The walk of a read trusts that a view's `scan_range` gives a page's rows in key order and an empty page only at the
  table's end.
- The TASK's own outcome beside the cost (old `routing/outcomes.rs`, FIX 7828, joined through receipts): the tally
  carries the three settlement counts beside the mean, not how the task ended.
- The old reservoir's single check of every pair before a byte is read: the records come from one view, but each end
  is a nested read judged on its own.
- The model pin stays the caller's label (`CaptureArgs.model_pin`), so the tally by model keeps counting new drafts.
  It goes, and the pin is read from the receipt of the act that wrote the proposed version (need N4, landed at 116),
  in the run after the core lands CORR-MADE-WITH; the core wave's run R5 dropped the label too early and its mend run
  put it back. The type of task stays the caller's label until G15.
- The two old cases of the text lane below (they stay NOT DONE until the lanes are ported).

## Two old cases not brought with the COPY

The old `delta/tests.rs` cases `appended_text_charges_only_what_was_added` (expects kept 4 and 7/15 for "abc" to
"abcdefghij") and `a_rewrapped_move_keeps_its_discount` (expects 6 moved and 0.05) disagree with the copied text diff
(kept 3, moved 7). The old reconstructed lane passes the diff through unchanged, and the old file's weights count
separators between words only, so these expectations look older than the code at that commit. They were not reshaped
to fit; a second reading should run them in the old tree. The five other old cases of the lane pass.

## Names other packs lean on

`correction.capture`, `correction.void`, `correction.read`, `correction.list`, `correction.tally`, `correction.streak`,
`correction.pairs`, the kind `correction.record` and their forms: `src/forms.rs` (`CaptureArgs`, `Captured`, `VoidArgs`,
`Voided`, `RecordSeen`, `ListArgs`, `TallyArgs`, `Tally`, `CarriedPrior`, `StreakArgs`, `Streak`, `PairsArgs`, `Pairs`).
Changed by the mend run (a new `NAMES` line): `CaptureArgs` (no outcome, agent or class), `Tally` (`mean_size_per_mille`
optional, `left_out_of_mean`), `CarriedPrior.from_model` (an id), `PairsArgs.after` and `Pairs.next`, `Lane` (one
variant), the key `correction.pairs.page`, the words `correction.no_such_settlement` and
`correction.settlement_not_readable`. Ports offered: none; ports filled: none; kinds heard: none.
The core wave's run R5 dropped `CaptureArgs.model_pin`; its mend run put it back as it was (a new `NAMES` line): the
form is again `{ settlement, proposed, final_version, model_pin, task_type }`. `DraftedBy.model_pin` and
`TallyArgs.model_pin` stand as they did.
