# The correction pack (`pack-correction-record`): notes of its first build

- Lines of Rust: 1,776 code (of them about 615 the COPY of the old text diff), 609 tests; 2,385 in all. The old code
  it stands for: about 4,700 lines (the table below); the brief's estimate was 4,500.
- `cargo check -p pack-correction-record` after a one-line edit: 0.53 to 0.75 s; its tests: 2.8 to 6.1 s (25 tests);
  three runs of `tools/crate_seconds.sh` on the builders' machine under load (load 45 to 60).
- Files opened outside the crate: about 49 (the guide, the briefs, two example packs, the old files of the table, and
  the core and `proofs-host` files whose signatures the code calls), 20 of them only through a search.

## The gate (the brief, section 6)

`document-editing` is not built. The rows only it writes come from a small test pack in its place
(`tests/correction/documents_stand_in.rs`): a version is a record of Memory's, and `documents.read` reads it at the
caller's place. "PASSED (stand-in)" below means PASSED against that test pack, proved again when the real pack lands.

| # | Sentence | State | Test |
|---|---|---|---|
| 1 | changed work gets one record whose size comes from the recorded edits; a capture that hands in a size is refused | NOT PASSED, G28 (the recorded edits lane waits for `document-editing`'s form and a read at an earlier version). The refusal of a size and the pack's own measure (text lane): PASSED (stand-in) | `a_call_of_correction_capture_that_hands_in_a_size_is_refused` |
| 2 | let stand: untouched, no delta; rejected: no final version | PASSED (stand-in) | `work_let_stand_writes_untouched_with_no_delta_and_rejected_work_writes_rejected_with_no_final_version` |
| 3 | the stored record holds two refs and counts and no text | PASSED (stand-in) | `the_stored_record_holds_two_refs_and_counts_and_no_text_of_either_version` |
| 4 | a second capture writes no second record; a void is a later record and the first stays | PASSED (stand-in) | `a_second_capture_for_the_same_settlement_writes_no_second_record_and_a_void_writes_a_later_record_and_the_first_stays` |
| 5 | after a close and a reopen, one tick writes the capture owed for a settlement from before the close, once | NOT PASSED, G2 (the install refuses a heard kind no pack of the build declares, so the pack cannot hear `document-editing`'s accept). What holds: a record from before the close stands once | `after_a_close_and_a_reopen_and_a_tick_the_record_of_a_settlement_stands_once` |
| 6 | a reader who may not read both versions reads no record; tally: three counts, a mean size, no text | PASSED (stand-in) | `a_reader_who_may_not_read_both_versions_reads_no_record_of_them_and_tally_answers_three_counts_and_a_mean_size_and_no_text` |
| 7 | an erase of either version seals the record; twelve untouched read as twelve, eleven after one is erased | PASSED (stand-in); the core TAKES the record with the erased version (it names it as a source), which is more than a seal | `an_erase_of_either_version_seals_the_record_and_twelve_untouched_read_as_twelve_and_as_eleven_after_one_is_erased` |
| 8 | pairs: only bodies the reader may read; leaves out what the Owner's governed read withholds; nothing from talk off the record; no outside request | NOT PASSED, CORR-WITHHELD (a pair the view withholds is never seen, so it cannot be counted under its reason). PASSED (stand-in): bodies only as the reader may read them, a pair the reader cannot read left out and counted, no request declared | `correction_pairs_gives_a_reader_only_bodies_they_may_read_and_the_pack_makes_no_outside_request` |
| 9 | streak writes nothing and opens no ask | PASSED (stand-in) | `correction_streak_writes_nothing_and_opens_no_ask` |

Owed by every pack: installed and used with no step by hand (every test: `install`, then calls); close, reopen, tick
(sentence 5's test); a second reader (sentence 6's test: a member of the same place, with a control record they do read);
an erase reaches everything with the body switched off (`with_the_pack_switched_off_an_erase_of_a_version_takes_its_record`).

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
- CHOICE[corr-record-id]: a record's id comes from its settlement and the refs of its two ends (no content). While a
  record of the settlement stands unvoided, a capture writes nothing and answers it; after a void (a wrong pair of
  refs) the settlement takes a new record and the voided one stays. Two machines that capture one settlement with
  DIFFERENT ends before they exchange keep two records: the tally counts both (a case for a second reading).
- CHOICE[corr-void-undo]: `correction.void` names no undo (`Unstated`): a capture after a void meets the first record and
  writes nothing, so it undoes nothing. The brief named capture.
- CHOICE[corr-measure-constants]: the text diff's two constants (1,024 steps, 60 percent) stay constants of the measure's
  version. The moved weight is the Setting `correction.measure.moved` (200 per mille = the old `2 · MOVE_DISCOUNT`); each
  record names the weight and the measure's version, and the tally's mean takes only records of the weight in force.
- CHOICE[corr-withheld-key]: `correction.pairs.leave_out_withheld` (risky, on): on, a pair that cannot be read is left
  out and counted under the word its read ended in; off, such a pair refuses the read rather than answering short.
- The pack asks for itself `documents.read` and `memory.read`: it is a holder on the way of the nested read of a version.
- `NAMES[document-editing]` places: `body/write.rs` (`DOCUMENTS_READ`, `DocumentAt`, `DocumentText`: the read of a
  version, place from the input), `declaration.rs` (the Grant it asks), the test pack.

## Ceilings (rule 5: in code, set high, a refusal names them)

- `forms::NAME_BYTES` 128: a model pin, a type of task, a class of act (`correction.over_bound`).
- `forms::READ_BOUND` 100,000 records walked by one read (`correction.over_bound`, the whole read).
- `forms::TEXT_BYTES` 16 MiB of a version's text read back (a capture is refused `correction.over_bound`; in `pairs`
  the pair is left out and counted under that word).
- The text diff's own cap (1,024 steps): past it the counts are an upper bound and `approx` says so (the old rule).

## What stays after an erase

Nothing of the pack's: a record and its void name the settlement and both versions as sources, so an erase of any of
them takes both rows (sentence 7's test, and the owed test with the body switched off). A write answers ids, a state
and a flag, never words.

## What is NOT done

- The recorded edits lane and the field diff lane, and the chooser between the three (old `delta/lanes.rs`,
  `op_stream.rs`, `endpoint.rs`): they read `document-editing`'s recorded operations, whose form is not published (G28).
- The capture as owed work on a heard settlement (G2 for a kind of a pack not installed; G62 for a changed act linked
  to its ask).
- The TASK's own outcome beside the cost (old `routing/outcomes.rs`, FIX 7828, joined through receipts): the tally
  carries the three settlement counts beside the mean, not how the task ended.
- The old reservoir's single check of every pair before a byte is read: the records come from one view, but each end
  is a nested read judged on its own.
- Who drafted the work and its model are the caller's word until G15 and G61; the settlement row is not checked to be a
  settlement (G62).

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
Ports offered: none; ports filled: none; kinds heard: none.
