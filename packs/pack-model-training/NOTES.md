# pack-model-training: notes of the first build and its mend run

The three numbers (on the builders' machine, `tools/crate_seconds.sh pack-model-training`, after the mend run, while
other builders compiled): the check after a one-line edit 0.38 s, the tests 2.30 s, 3,154 lines of Rust in the crate
(budget count: 998 of tests). The mend run added about 260 lines of code and 230 of tests (net). Old lines this build
stands for: about 4,500 of the 8,196 the brief counts (the table below); the rest is not built yet.

## What it is
The pack `train`: a set cut from the vault's rows through the caller's view (`train.prepare`), a run on the owner's own
machines as an order of `gpu-jobs` (`train.start`) or at a service on the owner's key through the port `train.compute`
(`train.start.outside`, a send), the take of what comes back with every file checked against its pin (`train.take`),
the cancel and the discard, and the reads. `train.test`, `train.bind` and `train.unbind` are declared and refuse
`train.no_such_entry` in this build (see "Not done").

## The gate (the brief's section 6), sentence by sentence
| # | Sentence (short) | State | Test, or why not |
| --- | --- | --- | --- |
| 1 | twenty rows, twenty sources, no shared item or source, others left out while off | PASSED | `gate::a_set_cut_from_twenty_rows_names_twenty_sources_its_parts_share_no_item_and_no_source_and_a_source_of_others_is_left_out_while_off` (reads the stored parts' large bytes: each sampled line in one part, the member's words in none while off; one switched-on family lets in that source alone) |
| 2 | a run through an order of `gpu-jobs`: only the training hash handed; a wrong file hash or a flipped probe ends in `train.custody_failed` | NOT PASSED | waits for the pack `gpu-jobs` to land on `rebuild` (the take reads the order through `gpu.order.read` and `gpu.output.read` as published, untested) and TRAIN-N2 (the order's end wakes the take). The custody half is proved on the outside path: `take::a_returned_file_with_one_wrong_hash_ends_the_run_in_train_custody_failed_and_keeps_nothing`. The probe half (old `connector.rs` lines 126 to 173: both checkpoints, exact probe coverage) is NOT built: the producer's probe reads have no form yet; `pure::probes_matched` is the pure comparison |
| 3 | `train.test` writes `train.score`; an overlap is `train.overlap` and cannot be bound | NOT PASSED | `train.test` is not built (the scorer's order waits for `gpu-jobs`); the overlap rule is a property, `tests::an_overlap_is_never_bound` |
| 4 | an Owner's `train.bind` sets `model.roles` with no ask; a member is refused | NOT PASSED | TRAIN-N1 with PACK-TAP (nested signed acts: the pack tap, not landed) |
| 5 | closed between "binding" and the nested set; settled at the next read; unbind only while the seat names this result | NOT PASSED | TRAIN-N1 with PACK-TAP; the rules are pure and proved: `tests::a_bind_settles_from_the_seat_and_an_unbind_puts_back_only_while_the_seat_names_it` |
| 6 | a member who did not start a run reads no row of it | PASSED | `owed::a_member_with_the_read_power_who_did_not_start_the_run_does_not_see_it_and_its_starter_does`: the body shows a run and its score to its starter and an Owner (`body::sees`; `SubjectAndOwner` fits no kind yet, G95), and the parts of a set are written SEALED from the person's own act, so the core's `memory.read_row` gives another member of the place no row of them. The person's OWN read of her sealed parts is NOT PASSED with OWN-SEALED (the core's page 11, item 7): until it lands a member's own start is refused `train.part_gone` and her discard is refused, rather than leave her parts behind; the Owner's work goes |
| 7 | (as the owner's ruling of 30 Nov replaced it) an erase of a row: its words leave the set; the result, score and seat stay | NOT PASSED | the set half and the result half are proved by `owed::an_erase_of_a_cut_row_takes_its_words_and_its_part_of_the_set_and_leaves_the_run` and `take::a_returned_result_stays_after_an_erase_of_a_row_its_set_was_cut_from`; the score and the seat are not built |
| 8 | `train.start.outside` asks as a send and the nested paying verb holds; `train.start` reaches no verb that declares money | NOT PASSED | no connector pack of a service is designed, so no paying verb exists (and MW-1: a paid call is not carried). Proved halves: a member's `train.start.outside` asks as a send while the Owner's row lets reversible work go (`take::a_members_start_outside_asks_as_a_send_and_the_run_stays_prepared_until_the_owners_word`); `train.start` declares no money, no loss and no port (`tests::the_declaration_is_stable_and_marks_its_keys_and_classes_truly`) |
| 9 | a member's change of `train.sources.others` is refused; an Owner's is taken and leaves its row | PASSED | `gate::a_members_change_of_train_sources_others_is_refused_and_an_owners_is_taken_and_leaves_its_row_in_the_list_of_changes` (the member holds `setting.set` by the Owner's Grant through the core's verb; the stored `setting.change` row is decoded: the Owner's id, no Grant, from nothing to the list; the refused call leaves no entry) |

The four every pack owes: `owed::installed_by_the_cores_verb_and_a_tick_it_prepares_and_reads_a_run`,
`owed::after_a_close_a_reopen_and_ticks_the_run_reads_the_same_and_stands_once`,
`owed::a_reader_without_the_power_or_in_another_place_does_not_see_the_run`,
`owed::an_erase_of_a_cut_row_takes_its_words_and_its_part_of_the_set_and_leaves_the_run` (with the body present: the
erase with the body switched off is not tried yet).

## Old lines, piece by piece (old paths in the old repository)
| Piece | Mark | Old lines | New | State |
| --- | --- | --- | --- | --- |
| the cut: `training_pack/export.rs`, `detector_corpus.rs` | PORT | 636 | `pure::cut`, `held_out`, `line_of`; `body::prepare` (about 170) | DONE for rows of Memory; the detector corpus's own ingress is not carried (a question's rows come through the same cut) |
| the custody: `custody.rs`, `custody/stream.rs` | PORT | 478 | `pure::checkpoint_*`, `file_matches`; `body/take.rs` (about 190) | PART: files are fetched in stretches of 8 MiB, but staged whole (`stage_blob` takes the whole bytes) |
| the compute port and what a run trains: `connector.rs`, `target.rs`, `types.rs` | PORT | 801 | `forms.rs` (the port's forms, `Seat`) | DONE as forms; the paid admission is Line's and is not here |
| the held-out test and the rules before a bind: `promotion.rs`, `question_trials.rs`, `question_heads.rs` | PORT | 1,624 | `pure::score_counts`, `trial_wins`, `may_bind`, `settle_binding`, `unbind_value` (about 90) | PART: the rules are built and proved; the verbs `train.test`, `train.bind`, `train.unbind` are not |
| scoring: `role_evaluation.rs`, `question_evaluation.rs`, `question_trial.rs`, `parity.rs` | PORT | 1,310 | `pure::probes_matched`, `scoring.rs` (about 110) | PART: the probe comparison and a role's score from its margins (criterion, accuracy, calibration on the training side); a question's evaluation and the paired trial's reads are not built |
| the drafter's evaluation (`models/drafter_evaluator.rs` and two more) | PORT | 1,383 | `drafter.rs` (about 60) | PART: the fixed seed, the first divergence and the allowed tie; the evaluation's run of cases, its activation and the way back to the stock drafter wait for `local-inference` (it serves a drafter) |
| the fit of a temperature: `question_evaluation/calibration.rs` | COPY | 133 | `calibration.rs` (137) | DONE |
| the check of a run's timeline: `timeline.rs` with its record types | COPY | 194 | `timeline.rs` (about 130) | DONE: every rule kept, with its cases as tests; the port's `Ended` carries the timeline and `train.take` fails the custody on one that breaks a rule (`take::a_returned_timeline_whose_restart_names_no_reason_ends_the_run_in_train_custody_failed`) |
| the declaration and the life of a run: `mod.rs`, `tables.rs`, `authorize.rs`, `caller.rs` | REWRITE | 571 | `lib.rs`, `declaration.rs`, `body/mod.rs` | PART: prepare, start, start outside, take, cancel, discard, read, list |
| the job handed to the compute: `wire.rs`, `role_wire.rs` | REWRITE | 1,012 | the order's workload in `body::start`, `ComputeAsk` | PART: the scope form of the trainer and its outputs are not agreed with `gpu-jobs` |
| the training branch of an offer: `offer_training.rs`, `training_choice.rs`, `training_swap_ask.rs` and its folder | REWRITE | 1,270 | `pure::shown_for_binding` (about 25) | PART: which result is shown for binding and with what (eight measures at most); the start of one run from an approved offer is `train.prepare` then `train.start`, and binds nothing |
| the pilot's evidence on `experiment.target`: `offer_pilot.rs` | REWRITE | 599 | none | NOT STARTED: `experiment-loop` has published no names |
| workers started by the host, the pack's own erase, serving in the vault's process | DROP | 1,473 | none | the invariants: the compute is handed the training part's hash alone (`body::start`, `spec_of`); an erase is the core's (proved) |

## Whose words enter a set, and how the cut splits them (the mend run's ruling 2)
- A row's SOURCE FAMILY is its earliest source as `MemoryCalls::sources_of` gives it, walked up at most
  `pure::FAMILY_DEPTH_MAX` (64) steps; a row that names no source is its own family. One family sits on ONE side (the
  side is a hash of the family root), so near-duplicates from one source never sit on both sides (old
  `training_pack/export.rs` lines 66 to 95). A row with a source the caller's view does not give is left out
  (`train.left.unplaced`): its words cannot be placed.
- A sealed row, or a row of a sealed family, never enters (`train.left.sealed`). The old audit families have no
  counterpart among the rows this pack reads (a judge's audit is another pack's row, read by no cut).
- WHOSE WORDS: the pack tells a row holds the caller's OWN words only by Memory's record body: the writer id the Gate's
  door wrote is the caller and the source label is `UserStated` or `Generated` (the caller's statement, or their own
  agent's derivation), and the same holds of the family root. The row's stamp is never used. Every other row (another
  writer, an observed, peer-stated, imported, tool or inferred label, any plain table row, which says nothing of whose
  words it holds) is treated as another person's: it enters only when `train.sources.others` (RISKY) names ITS family by
  id (`pure::source_id`), so one allowed kind never lets in another source. What the pack cannot tell: a person's own
  note that quotes someone else holds their words under their own label.

## What stays after an erase, and why
- An erase of a row a set was cut from takes the record of the PART that holds it (`train.set`, `written_from` every row
  of the families on that side) and its large bytes (the lines): the erased row's words leave the set, and a later cut
  no longer finds the row. The other part stays. A start reads both parts in the same act (record and large bytes):
  after such an erase it is refused `train.part_gone` and nothing is sent
  (`take::a_start_after_an_erase_of_a_cut_row_is_refused_train_part_gone_and_nothing_is_sent`).
- The run's row stays: ids, hashes, states, and the ids of the source families of other people that were joined (ids,
  never a person's words). What holds no word of the erased row: the run (ids and hashes of the parts, counts), the
  result (file pins and the returned weights' bytes, which came from the service), the score; proved by the scan of
  every stored row (`vault.tables_holding`) in the two erase tests. The result (one row per returned file, with its large bytes: the weights) and the score stay:
  the owner's ruling of 30 Nov 2026 ("a model is not deleted for an erased row"). The pack does nothing by force; a new
  `train.prepare` cuts without the row.
- A discard deletes the run's row and, in the same batch, every row beside it (`<run>/result/<file>`, `<run>/score`),
  whose large bytes go with their last use; both parts' records go by Memory's own verb `memory.delete`, nested, at the
  discard's place. Proved by `owed::a_cancelled_run_is_discarded_with_both_parts_of_its_set` and
  `take::a_returned_run_discarded_leaves_no_result_row_and_no_large_bytes_of_its_files` (the scan of every stored row and
  of the stored large bytes after the discard). NOT done: the two nested deletes and the run's batch are three commits;
  a second refusal between them leaves a run whose part is gone (it can no longer start: `train.part_gone`).
- The parts of a set are written at `level::SEALED` from the person's own act (the lead's answer of 23:23 on the second
  reading): another member reads none of them; the Owner reads them; the person herself waits for OWN-SEALED.
- `train.set` stays on the machine that cut it (`KindDecl::stays_on_one_machine`): the brief does not say that it
  travels. Proved at the declaration (`tests::a_set_stays_on_the_machine_that_cut_it_and_the_outside_start_is_one_way`);
  a two-machine proof is not written.

## Declared otherwise than the brief, because the core refused the brief's form at the install
- The port is `train.compute` (the brief: `training.compute`): a port is under the pack's own name.
- `train.start.outside` declares no loss of money: a loss of money needs a quote and a payer line, which only the
  nested paying verb of the connector has (the brief also says the verb has "no money of its own").
- `train.sources.others` is a List of source family ids, a permit list (the brief: a Map): the rule "subset is
  stricter" takes a List. See "Whose words enter a set". The caller's own rows have no switch (`CHOICE[own-data]`).
- Every write reaches the unguarded effect `train.run_rows`: the core refuses a write that names no effect.
- `train.result` and `train.score` are rows of the pack's own table beside the run, not Memory's records: they hold no
  word of a person, and under the owner's ruling no erase of a source reaches them.
- The entry that hears `gpu.order_state` is not declared: an install refuses a heard kind nobody declares (TRAIN-N2).

## For a second reader
- The port has no operation to stop a run (the brief's port carries none), so `train.start.outside` is declared one-way
  and `train.cancel` of a run sent out is REFUSED `train.outside_not_stoppable` (it marks nothing while the service
  trains and bills on): `take::a_cancel_of_a_run_sent_out_is_refused_as_not_stoppable_and_the_run_stays_sent_out`.
- A local cancel writes `Cancelled` only when `gpu.order.cancel` answers the order cancelled; otherwise the run stays
  ordered and a later take reads the order's end (`Cancelled`, or `GivenUp` for an order given up or a service's
  `Failed`). Untested: `gpu-jobs` has not landed.
- The nested calls of `gpu-jobs` (`gpu.workload.pin`, `gpu.order.place`, `gpu.order.cancel`) are built against its
  published forms and carry the core's frame, but no test reaches them: `gpu-jobs` has not landed.
- An order is placed once: `train.start` acts only on a prepared run; the order's id is made by `gpu-jobs` from the
  placing act; the service's key is the run's id. A `DoneNotAtHand` of `gpu.order.place` still refuses the start (NOT
  DONE: the order's id is then not known to the pack; a look-up by the run needs `gpu.order.list` by `output_to`).
- "Ordered" is written only from `gpu.order.place`'s answer, "returned" only after every file matched its pin.
- "Sent out" is written only when the service answers `Running` or `Ended`; `Failed` refuses the act. `NotKnown`,
  `CannotTell`, an answer that does not decode and a filler's act done with its answer not at hand write
  `SentUnconfirmed` with the binding pinned (filler, spec, key): the filler's act commits with this act's batch and its
  outside request leaves after that commit, so the pin is committed before the service is contacted (old `connector.rs`
  lines 231 to 269 and 303). No start sends it again; `train.take` polls by the same key and writes `SentOut` or takes
  it: `take::a_service_that_cannot_tell_leaves_the_run_sent_unconfirmed_and_no_second_start_sends_it_again`.
- A start's base names its source as `<repository>@<revision>` with an immutable revision (`pure::source_immutable`, old
  `custody.rs` `SourcePin::validate`): a moving name (`main`, `master`, `latest`, `HEAD`) or a blank part is refused
  `train.input_unreadable` (`tests::a_base_with_a_moving_or_blank_revision_is_refused`). The old file kinds are not
  carried: a `.safetensors` name is a weight shard.
- Probes: `pure::probes_matched` asks EXACT coverage (no probe missed, none read twice, none the reference lacks) and
  indexes both sets once (`tests::a_flipped_or_missing_probe_does_not_match`). A role's score refuses finite margins
  whose sum overflows (`tests::scoring::finite_margins_whose_sum_overflows_are_not_scored`). The spec names the base
  by its digest (files sorted), so the caller's order of files changes no spec.
- Bounds of the take (rule 5): a pinned length above `take::FILE_BYTES_MAX` (256 MiB, while the core stages large bytes
  whole: GPU-N2) is refused before any fetch; a fetch that answers more than its stretch is refused naming
  `FETCH_STRETCH`; each file is checked and staged as it arrives and its bytes dropped, so one file at most is held:
  `take::a_pinned_length_past_the_ceiling_is_refused_before_any_fetch_by_the_ceilings_name`,
  `take::a_fetch_answering_more_than_its_stretch_is_refused_train_too_large`.
- `train.sources.others` stands before every row that ENTERS a set; the rows are read through the caller's view
  first (what the caller is shown anyway), and a row of another person whose source is off is counted, not kept.
- `train.take` and `train.test` are declared one-way (the brief): called from an entry the core starts they would hold;
  the next run that adds the entry that hears must look at it.

## Names other packs lean on
`NAMES.md` in the builder's folder: the verbs with their forms, the port `train.compute` with its three operations, the
kinds, the keys, the words.
