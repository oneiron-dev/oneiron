# pack-model-training: notes of the first build

The three numbers (on the builders' machine, `tools/crate_seconds.sh pack-model-training`, the median of three runs
while other builders compiled): the check after a one-line edit 0.72 s, the tests 6.00 s, 2,647 lines of Rust in the
crate (1,916 of code, 740 of tests). Old lines this
build stands for: about 4,500 of the 8,196 the brief counts (the table below); the rest is not built yet.

## What it is
The pack `train`: a set cut from the vault's rows through the caller's view (`train.prepare`), a run on the owner's own
machines as an order of `gpu-jobs` (`train.start`) or at a service on the owner's key through the port `train.compute`
(`train.start.outside`, a send), the take of what comes back with every file checked against its pin (`train.take`),
the cancel and the discard, and the reads. `train.test`, `train.bind` and `train.unbind` are declared and refuse
`train.no_such_entry` in this build (see "Not done").

## The gate (the brief's section 6), sentence by sentence
| # | Sentence (short) | State | Test, or why not |
| --- | --- | --- | --- |
| 1 | twenty rows, twenty sources, no shared item or source, others left out while off | PASSED | `gate::a_set_cut_from_twenty_rows_names_twenty_sources_its_parts_share_no_item_and_no_source_and_a_source_of_others_is_left_out_while_off` |
| 2 | a run through an order of `gpu-jobs`: only the training hash handed; a wrong file hash or a flipped probe ends in `train.custody_failed` | NOT PASSED | waits for the pack `gpu-jobs` to land (the order) and TRAIN-N2 (the order's end wakes the take). The custody half is proved on the outside path: `take::a_returned_file_with_one_wrong_hash_ends_the_run_in_train_custody_failed_and_keeps_nothing`. The probe half is not built (the producer's probe reads have no form yet) |
| 3 | `train.test` writes `train.score`; an overlap is `train.overlap` and cannot be bound | NOT PASSED | `train.test` is not built (the scorer's order waits for `gpu-jobs`); the overlap rule is a property, `tests::an_overlap_is_never_bound` |
| 4 | an Owner's `train.bind` sets `model.roles` with no ask; a member is refused | NOT PASSED | TRAIN-N1, and waits for `model-routing` (the key `model.roles` is declared by nobody in this build) |
| 5 | closed between "binding" and the nested set; settled at the next read; unbind only while the seat names this result | NOT PASSED | TRAIN-N1; the rules are pure and proved: `tests::a_bind_settles_from_the_seat_and_an_unbind_puts_back_only_while_the_seat_names_it` |
| 6 | a member who did not start a run reads no row of it | NOT PASSED | G95 (who reads which row of a plain table): a member with `train.read` at the run's place reads every run there |
| 7 | (as the owner's ruling of 30 Nov replaced it) an erase of a row: its words leave the set; the result, score and seat stay | NOT PASSED | the set half and the result half are proved by `owed::an_erase_of_a_cut_row_takes_its_words_and_its_part_of_the_set_and_leaves_the_run` and `take::a_returned_result_stays_after_an_erase_of_a_row_its_set_was_cut_from`; the score and the seat are not built |
| 8 | `train.start.outside` asks as a send and the nested paying verb holds; `train.start` reaches no verb that declares money | NOT PASSED | no connector pack of a service is designed, so no paying verb exists. Proved halves: a member's `train.start.outside` asks as a send while the Owner's row lets reversible work go (`take::a_members_start_outside_asks_as_a_send_and_the_run_stays_prepared_until_the_owners_word`); `train.start` declares no money, no loss and no port (`tests::the_declaration_is_stable_and_marks_its_keys_and_classes_truly`) |
| 9 | a member's change of `train.sources.others` is refused; an Owner's is taken and leaves its row | PASSED | `gate::a_members_change_of_train_sources_others_is_refused_and_an_owners_is_taken_and_leaves_its_row_in_the_list_of_changes` |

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

## What stays after an erase, and why
- An erase of a row a set was cut from takes the record of the PART that holds it (`train.set`, `written_from` the rows
  kept in it) and its large bytes (the lines): the erased row's words leave the set, and a later cut no longer finds the
  row. The other part stays.
- The run's row stays: ids, hashes, states, and the names of the sources of other people that were joined (kind names,
  never a person's words). The result (one row per returned file, with its large bytes: the weights) and the score stay:
  the owner's ruling of 30 Nov 2026 ("a model is not deleted for an erased row"). The pack does nothing by force; a new
  `train.prepare` cuts without the row.
- A discard deletes the run's row, and with it the result and score rows and their large bytes; both parts' records
  go by Memory's own verb `memory.delete`, nested, at the discard's place (a body may not delete a record itself:
  `gate.not_your_table`). Proved by `owed::a_cancelled_run_is_discarded_with_both_parts_of_its_set`.

## Declared otherwise than the brief, because the core refused the brief's form at the install
- The port is `train.compute` (the brief: `training.compute`): a port is under the pack's own name.
- `train.start.outside` declares no loss of money: a loss of money needs a quote and a payer line, which only the
  nested paying verb of the connector has (the brief also says the verb has "no money of its own").
- `train.sources.others` is a List of source names, a permit list (the brief: a Map): the rule "subset is stricter"
  takes a List. A source is a row's kind (`notes.note`); a row is another person's when its stamp's writer is not the
  caller. The caller's own rows have no switch (`CHOICE[own-data]`).
- Every write reaches the unguarded effect `train.run_rows`: the core refuses a write that names no effect.
- `train.result` and `train.score` are rows of the pack's own table beside the run, not Memory's records: they hold no
  word of a person, and under the owner's ruling no erase of a source reaches them.
- The entry that hears `gpu.order_state` is not declared: an install refuses a heard kind nobody declares (TRAIN-N2).

## For a second reader
- `train.cancel` of a run sent out marks it cancelled and tells the service nothing: the port has no operation to stop
  a run (the brief's port carries none). The undo `train.start.outside` names (`train.cancel`) does not stop what the
  service already does; a next run adds `train.compute.stop` or declares the undo one-way (a line for the lead).
- The nested calls of `gpu-jobs` (`gpu.workload.pin`, `gpu.order.place`, `gpu.order.cancel`) are built against its
  published forms and carry the core's frame, but no test reaches them: `gpu-jobs` has not landed.
- An order is placed once: `train.start` acts only on a prepared run; the order's id is made by `gpu-jobs` from the
  placing act; the service's key is the run's id.
- "Ordered" is written only from `gpu.order.place`'s answer, "returned" only after every file matched its pin.
- "Sent out" is written only when the service answers `Running` or `Ended`; `NotKnown`, `CannotTell` and `Failed`
  refuse the act, and nothing is written.
- `train.sources.others` stands before every row that ENTERS a set; the rows are read through the caller's view
  first (what the caller is shown anyway), and a row of another person whose source is off is counted, not kept.
- `train.take` and `train.test` are declared one-way (the brief): called from an entry the core starts they would hold;
  the next run that adds the entry that hears must look at it.

## Names other packs lean on
`NAMES.md` in the builder's folder: the verbs with their forms, the port `train.compute` with its three operations, the
kinds, the keys, the words.
