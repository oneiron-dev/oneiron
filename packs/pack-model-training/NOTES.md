# pack-model-training: notes of the first build, its three mend runs and six follow-up runs on the landed pack

The three numbers (on the builders' machine, `tools/crate_seconds.sh pack-model-training`, after the second mend run,
while other builders compiled): SEE `HAND-IN.md` of the run for the seconds; about 3,800 lines of Rust in the crate.
The second mend run added about 284 lines of code and 312 of tests (net); the third about 290 and 600 (net; the
run's `HAND-IN.md` has the counts). Old lines this build
stands for: about 4,500 of the 8,196 the brief counts (the table below); the rest is not built yet.

## What it is
The pack `train`: a set cut from the vault's rows through the caller's view (`train.prepare`), a run on the owner's own
machines as an order of `gpu-jobs` (`train.start`) or at a service on the owner's key through the port `train.compute`
(`train.start.outside`, a send), the take of what comes back with every file checked against its pin (`train.take`),
the paired test of a result on its held-out part (`train.test`), the bind of a result to its seat and the way back
(`train.bind`, `train.unbind`: see "The bind"), the cancel and the discard, and the reads.

## The gate (the brief's section 6), sentence by sentence
| # | Sentence (short) | State | Test, or why not |
| --- | --- | --- | --- |
| 1 | twenty rows, twenty sources, no shared item or source (its last words, "others left out while off", are withdrawn: `train.sources.others` is gone) | PASSED | a source stays on one side and a line stands once on it (`tests::a_source_stays_on_one_side_and_a_line_once_per_side`); the rows one lineage connects are one source (`body::sources::tests::families_are_the_connected_lineages_and_nothing_sealed_enters`; through the Gate, `train_ordered_rows`: a row written from a row of each of two agents sits with both in the one part their family's side names); another writer's rows enter and the run names their sources (`train_ordered_rows`) |
| 2 | a run through an order of `gpu-jobs`: only the training hash handed; a wrong file hash or a flipped probe ends in `train.custody_failed` | NOT PASSED | a real base is kept now, in parts of 64 MiB (the sixth follow-up run, the owner's ruling S71); a RETURNED file is too, by its declared kind and from the attempt that succeeded (`train_file_custody`); the pack's own replay of the pinned probes is `train.test`'s (`hosts/home/tests/train_paired_result.rs`); waits for the entry that hears the order's end (not declared; TRAIN-N2 is withdrawn). Against the real `gpu-jobs` (landed): one order under the run's key, the same arguments answered that order, a stopped start placed later from the stored workload, every form byte for byte with the crate (`gpu::*`); the workload names the recipe's files as its outputs, and they come home kept through a full serve on a stand-in of the trainer's scope (`gpu::a_local_order_of_an_adapter_recipe_names_the_adapters_files_as_its_outputs_not_the_bases`, `gpu::an_adapter_recipes_order_served_to_its_end_comes_home_with_the_adapters_files_kept`); the base is kept by the pack and checked before a dispatch (`base::*`); the report covers exactly the pack's pinned probes (`take::a_probe_report_with_a_probe_the_pack_did_not_pin_fails_the_custody_and_keeps_nothing`); only the recipe's load files are admitted (`take::a_returned_file_the_recipe_does_not_write_fails_the_custody_and_keeps_nothing`). Proved in part, on the outside path: a wrong file hash, a flipped probe and an end for another spec end in `train.custody_failed` (`take::a_returned_file_with_one_wrong_hash_ends_the_run_in_train_custody_failed_and_keeps_nothing`, `take::a_flipped_probe_or_an_end_for_another_spec_fails_the_custody_and_keeps_nothing`); the trainer's workload names its outputs and the base and never the held-out part (`tests::the_trainers_workload_names_its_outputs_and_the_base_and_never_the_held_out_part`). A custody that holds ends `KeptUnproved`, never `Returned` |
| 3 | `train.test` writes `train.score`; an overlap is `train.overlap` and cannot be bound | PASSED | `train_paired_result` (Home's tests) scores a taken result in pairs at the supervised evaluator and reads it back; its rules are in `assessment::tests`; an overlap ends in the state `Overlap`, and the rule is a property, `tests::an_overlap_is_never_bound` |
| 4 | an Owner's `train.bind` sets `model.roles` with no ask; a member is refused | PASSED | `train_winning_seat` (Home's tests): the Owner's bind changes the seat in one call; an agent with the powers binds too, for no Owner's yes stands beside the power. The power is in no role preset (`tests::the_declaration_is_stable_and_marks_its_keys_and_classes_truly`), so a member who was not given it is refused by the core |
| 5 | closed between "binding" and the nested set; settled at the next read; unbind only while the seat names this result | PASSED IN PART | `train_winning_seat`: an agent's bind stands at `Binding` until the change they sign is made, and their next call settles it from the route; the rules are pure and proved (`tests::a_bind_settles_from_the_seat_and_an_unbind_puts_back_only_while_the_seat_names_it`, `tests::an_undo_gives_back_what_the_seat_held_and_only_while_it_names_the_result`). A real stop between the two commits is not tried: no door makes the core stop there |
| 6 | a member who did not start a run reads no row of it | PASSED IN PART | `owed::a_member_with_the_read_power_who_did_not_start_the_run_does_not_see_it_and_its_starter_does`: the body shows a run to its starter and an Owner (`body::sees`; G95); the parts of a set are written SEALED from the person's own act; a member who did not start the Owner's run, and a SECOND member who did not start a member's run, are told there is no such run and are given neither of its two parts by the core's `memory.read_row`. A score and a test are beside the run and shown with it alone; what a version answered in a test is sealed like the parts. The starter's OWN read of her sealed parts is NOT PASSED with OWN-SEALED: probed in this run, the core's `memory.read_row` gives her no row of them today |
| 7 | (as the owner's ruling of 30 Nov replaced it) an erase of a row: its words leave the set; the result, score and seat stay | NOT PASSED | the set half and the result half are proved by `owed::an_erase_of_a_cut_row_takes_its_words_and_its_part_of_the_set_and_leaves_the_run` and `take::a_returned_result_stays_after_an_erase_of_a_row_its_set_was_cut_from`; no erase reaches the score (a row beside the run) or the seat (a Setting), and no test tries it |
| 8 | `train.start.outside` asks as a send and the nested paying verb holds; `train.start` reaches no verb that declares money | NOT PASSED | no connector pack of a service is designed, so no paying verb exists. MW-1 is NOT a blanket lack of holds (see "What the core gives today"). Proved halves: a member's `train.start.outside` asks as a send while the Owner's row lets reversible work go (`take::a_members_start_outside_asks_as_a_send_and_the_run_stays_prepared_until_the_owners_word`); `train.start` declares no money, no loss and no port (`tests::the_declaration_is_stable_and_marks_its_keys_and_classes_truly`) |
| 9 | a member's change of `train.sources.others` is refused; an Owner's is taken and leaves its row | WITHDRAWN | the setting is gone: a row the caller can read needs no switch. Beside the keys that open its verbs, the pack's one risky key is `train.data_rights_confirmed` (`tests::the_declaration_is_stable_and_marks_its_keys_and_classes_truly`) |

The four every pack owes: `owed::installed_by_the_cores_verb_and_a_tick_it_prepares_and_reads_a_run`,
`owed::after_a_close_a_reopen_and_ticks_the_run_reads_the_same_and_stands_once`,
`owed::a_reader_without_the_power_or_in_another_place_does_not_see_the_run`,
`owed::an_erase_of_a_cut_row_takes_its_words_and_its_part_of_the_set_and_leaves_the_run` (with the body present: the
erase with the body switched off is not tried yet).

## Old lines, piece by piece (old paths in the old repository)
| Piece | Mark | Old lines | New | State |
| --- | --- | --- | --- | --- |
| the cut: `training_pack/export.rs`, `detector_corpus.rs` | PORT | 636 | `pure::cut`, `held_out`, `line_of`; `body::prepare` (about 170) | DONE for rows of Memory; the detector corpus's own ingress is not carried (a question's rows come through the same cut) |
| the custody: `custody.rs`, `custody/stream.rs` | PORT | 478 | `formats.rs`, `pure::checkpoint_*`, `file_matches`; `body/returned.rs`, `body/take.rs` | PART: a returned file is read in stretches and staged in parts of 64 MiB as it arrives; the base is kept file by file, one act each (`body/base.rs`, about 70), and checked before a dispatch |
| the compute port and what a run trains: `connector.rs`, `target.rs`, `types.rs` | PORT | 801 | `forms.rs` (the port's forms, `Seat`) | DONE as forms; the paid admission is Line's and is not here |
| the held-out test and the rules before a bind: `promotion.rs`, `question_trials.rs`, `question_heads.rs` | PORT | 1,624 | `pure::score_counts`, `trial_wins`, `may_bind`, `settle_binding`, `unbind_value` (about 90) | PART: the rules are built and proved, and `train.test`, `train.bind`, `train.unbind`; a question's head is not bound |
| scoring: `role_evaluation.rs`, `question_evaluation.rs`, `question_trial.rs`, `parity.rs` | PORT | 1,310 | `pure::probes_matched`, `scoring.rs` (65) | PART: the probe comparison and a role's score from its margins (criterion, accuracy, calibration on the training side); a question's evaluation and the paired trial's reads are not built |
| the drafter's evaluation (`models/drafter_evaluator.rs` and two more) | PORT | 1,383 | `drafter.rs` (8) | PART: the fixed seed alone; the first divergence, the allowed tie, the evaluation's run of cases, its activation and the way back to the stock drafter wait for `local-inference` (it serves a drafter) |
| the fit of a temperature: `question_evaluation/calibration.rs` | COPY | 133 | `calibration.rs` (137) | DONE |
| the check of a run's timeline: `timeline.rs` with its record types | COPY | 194 | `timeline.rs` (about 130) | DONE: every rule kept, with its cases as tests; the port's `Ended` carries the timeline and `train.take` fails the custody on one that breaks a rule (`take::a_returned_timeline_whose_restart_names_no_reason_ends_the_run_in_train_custody_failed`) |
| the declaration and the life of a run: `mod.rs`, `tables.rs`, `authorize.rs`, `caller.rs` | REWRITE | 571 | `lib.rs`, `declaration.rs`, `body/mod.rs` | PART: prepare, start, start outside, take, cancel, discard, read, list |
| the job handed to the compute: `wire.rs`, `role_wire.rs` | REWRITE | 1,012 | the order's workload in `body::start`, `ComputeAsk` | PART: the scope form of the trainer and its outputs are not agreed with `gpu-jobs` |
| the training branch of an offer: `offer_training.rs`, `training_choice.rs`, `training_swap_ask.rs` and its folder | REWRITE | 1,270 | `pure::shown_for_binding` (about 25) | PART: which result is shown for binding and with what (eight measures at most); the start of one run from an approved offer is `train.prepare` then `train.start`, and binds nothing |
| the pilot's evidence on `experiment.target`: `offer_pilot.rs` | REWRITE | 599 | none | NOT STARTED: `experiment-loop` has published no names |
| workers started by the host, the pack's own erase, serving in the vault's process | DROP | 1,473 | none | the invariants: the compute is handed the training part's hash alone (`body::start`, `spec_of`); an erase is the core's (proved) |

## Whose words enter a set, and how the cut splits them (the mend run's ruling 2)
- EVERY REQUESTED ROW THE CALLER CAN READ enters when it holds words, whoever wrote it: a record by its text, an
  entity by its label, a claim by its value, an edge by its relation, a turn and a message by their text. A
  conversation and a session hold none, and a set part of this pack is not cut again: `train.left.kind_not_taken`. No
  body is copied raw (`lineage::a_row_that_is_not_a_record_is_left_out_by_its_word_and_no_raw_body_is_copied`). An
  entity's document is not taken: Memory does not tell a body what an edit of one was written from, so a sealed source
  behind it could not be kept out. A plain table's row is not given by Memory's read at all (`train.left.not_shown`).
- THE CALLER CHOOSES HOW THE ROWS ARE LAID (`PrepareChoices`: in JSON fields beside the arguments, in the bytes after
  them; a call with none is cut as before). `content`: the words alone, or one JSON object of the words and every field,
  which gives each value back byte for byte. `order`: by content, or as the request lists the rows. `repeats`: left out
  and counted, or kept. `holdout`: by source family, the places of the request that are named, or none; named places may
  part a family, and the overlaps between the sides are counted as in every cut. A cut with no held-out part has one set
  record, and its run starts with that alone (`train_ordered_rows`).
- EACH LINE OF A PART IS PINNED (`OccurrencePin`): the place of the request it was asked for at, its row and the version
  that was read, its family and its side. The part's record names the large bytes that hold its pins (`occurrences`)
  and the media type of its lines (`media_type`).
- The bytes a cut collects are bounded while they are collected: `pure::SET_BYTES_MAX` (64 MiB, the core's default
  bound on one staging; the old export named none), each line counted escaped with its line end, refused by name
  before any part is built (`tests::the_bytes_a_cut_collects_are_counted_escaped_and_refused_past_the_ceiling_by_its_name`).
- A row's SOURCE FAMILY is its lineage as `MemoryCalls::sources_of` gives it, walked up at most
  `pure::FAMILY_DEPTH_MAX` (64) steps; a row that names no source is its own family. A row of MORE THAN ONE PARENT
  connects its roots: every root that the rows of a cut connect is ONE family, named by the smallest of them, so shared
  ancestry never splits (`body::sources::tests::families_are_the_connected_lineages_and_nothing_sealed_enters`). The
  sealed check and the own-words check run over EVERY row of the lineage, not only the row and its root. In the
  automatic split one family sits on ONE side (the side is a hash of the family root), so near-duplicates from one
  source never sit on both sides (old `training_pack/export.rs` lines 66 to 95). A row with a source the caller's view
  does not give is left out (`train.left.unplaced`): that source may be sealed.
- A sealed row, or a row of a sealed family, never enters (`train.left.sealed`). The old audit families have no
  counterpart among the rows this pack reads (a judge's audit is another pack's row, read by no cut).
- WHOSE WORDS: the pack tells a row holds the caller's OWN words only by Memory's record body: the writer id the Gate's
  door wrote is the caller and the source label is `UserStated` or `Generated` (the caller's statement, or their own
  agent's derivation), and the same holds of every row of its lineage. An edge and a turn name their writer alone; an
  entity and a message keep none in their body, so whoever wrote the row last stands for it. Every other row (another
  writer, an observed, peer-stated, imported, tool or inferred label, any plain table row, which says nothing of whose
  words it holds) is treated as another person's. It enters as the caller's own do, and the run names each root its
  words came by in `others_joined` (`pure::source_id`). What the pack cannot tell: a person's own note that quotes
  someone else holds their words under their own label.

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
  discard's place. The discard is ONE plan: the pack's own nested verb `train.mark_discarding` commits `Discarding`
  before the first delete; every part that still stands in the store, shown OR ARCHIVED (an archived record is hidden
  from a read and keeps its bytes), is deleted; the run's row goes last. A discard stopped half-way leaves the run
  `Discarding`, and only a discard goes on from it. Proved by `owed::a_cancelled_run_is_discarded_with_both_parts_of_its_set`,
  `take::a_returned_run_discarded_leaves_no_result_row_and_no_large_bytes_of_its_files` and
  `take::a_discard_takes_a_part_the_owner_archived_and_leaves_no_byte_of_it`. NOT proved: a resumption after a real
  stop between two inner commits (no door makes the core stop there in a test).
- A run that a stop left `Testing` is discarded as one whose test has ended is: `train.test` evaluates inside its own
  act, so nothing runs behind that state. No other verb ends it while the test is refused `train.part_gone`: for good
  once an erase took a part of its set, else for as long as the row of a held-out case is not shown. After an erase:
  `testing_run_with_erased_part_can_exit_and_discard` (Home's tests, `train_paired_result.rs`).
- The parts of a set are written at `level::SEALED` from the person's own act (the lead's answer of 23:23 on the second
  reading): another member reads none of them; the Owner reads them; the person herself waits for OWN-SEALED.
- `train.set` stays on the machine that cut it (`KindDecl::stays_on_one_machine`): the brief does not say that it
  travels. Proved at the declaration (`tests::a_set_stays_on_the_machine_that_cut_it_and_the_outside_start_is_one_way`);
  a two-machine proof is not written.

## Declared otherwise than the brief, because the core refused the brief's form at the install
- The port is `train.compute` (the brief: `training.compute`): a port is under the pack's own name.
- `train.start.outside` declares no loss of money: a loss of money needs a quote and a payer line, which only the
  nested paying verb of the connector has (the brief also says the verb has "no money of its own").
- The brief's `train.sources.others` is not declared: a row the caller can read needs no switch. See "Whose words enter
  a set".
- Every write reaches the unguarded effect `train.run_rows`: the core refuses a write that names no effect.
- `train.result` and `train.score` are rows of the pack's own table beside the run, not Memory's records: they hold no
  word of a person, and under the owner's ruling no erase of a source reaches them.
- The entry that hears `gpu.order_state` is not declared yet (TRAIN-N2 is withdrawn: the core lets such a hearing wait).

## For a second reader
- The port has no operation to stop a run (the brief's port carries none), so `train.start.outside` is declared one-way
  and `train.cancel` of a run sent out is REFUSED `train.outside_not_stoppable` (it marks nothing while the service
  trains and bills on): `take::a_cancel_of_a_run_sent_out_is_refused_as_not_stoppable_and_the_run_stays_sent_out`.
- A local cancel writes `Cancelled` only when `gpu.order.cancel` answers the order cancelled; otherwise the run stays
  ordered and a later take reads the order's end (`Cancelled`, or `GivenUp` for an order given up or a service's
  `Failed`). Untested: `gpu-jobs` has not landed.
- The nested calls of `gpu-jobs` (`gpu.workload.pin`, `gpu.order.place`, `gpu.order.cancel`) are built against its
  published forms and carry the core's frame, but no test reaches them: `gpu-jobs` has not landed.
- NOTHING IS SENT OR PLACED TWICE: a start first commits its binding (where it runs, the base, the recipe, the spec,
  the run's id as the key) as `Dispatching`, through the pack's own nested verb `train.pin_dispatch`, BEFORE the filler
  is asked or the order placed (the filler's act and an order commit before the start's own batch). A later start of a
  run dispatching outside asks THAT filler about THAT key first (`poll`) and sends again, under the same key, only when
  the service does not know it; `train.take` settles it too. A service's `Failed` keeps the pin and ends `GivenUp`.
  Here, the order is placed with the run's id as gpu-jobs' CALLER'S KEY (`(PlaceArgs, key)`), so a retry after a stop
  or a `DoneNotAtHand`, and a cancel of a run still dispatching, find the run's one order. Proved outside:
  `dispatch::a_service_that_failed_the_train_call_keeps_the_runs_pin_and_no_second_start_sends_it_again`,
  `dispatch::a_start_stopped_after_the_service_took_the_run_leaves_it_dispatching_and_a_later_start_settles_it_without_a_second_send`,
  `take::a_service_that_cannot_tell_leaves_the_run_sent_unconfirmed_and_no_second_start_sends_it_again`. The local
  half is untested (gpu-jobs has not landed). A caller of `train.start` or `train.start.outside` must also hold
  `train.pin_dispatch`, and a caller of `train.discard` `train.mark_discarding` and `memory.delete`: the core asks every
  holder on the way of a nested call for its power.
- "Ordered" is written only from `gpu.order.place`'s answer; "kept, unproved" (`KeptUnproved`) only after the end
  echoed this run's key and spec, the trainer's probe report held (each probe once, every difference finite and not
  below zero, no argmax flipped: old `connector.rs` lines 126 to 173) and every file matched its pin. `Returned` is
  not written: the pack's own replay of the pinned probes is a part of `train.test`, whose states follow.
- The run's row lives in a table no erase reaches, so it holds no caller's free text: a seat's role or question and a
  recipe are names of the core's shape; a base and each file name are pins of a fixed shape (ASCII letters, digits and
  `._-/@`); no refusal repeats the caller's text, since a refusal is kept in its receipt
  (`dispatch::a_seat_a_recipe_or_a_base_of_free_text_is_refused_and_no_run_row_holds_it`). A file of a base
  or of a result is kept under the kind it was declared with (`formats.rs`), so only a checkpoint's load files are; a
  text the compute tells beside them enters the receipt as a pin or as its hash (`pure::as_pinned`).
- A start's base names its source as `<repository>@<revision>` with an immutable revision (`pure::source_immutable`, old
  `custody.rs` `SourcePin::validate`): a moving name (`main`, `master`, `latest`, `HEAD`) or a blank part is refused
  `train.input_unreadable` (`tests::a_base_with_a_moving_or_blank_revision_is_refused`). A file declared as
  weights is named `.safetensors` or `.gguf` (`formats::WEIGHTS`).
- Probes: `pure::probes_matched` asks EXACT coverage (no probe missed, none read twice, none the reference lacks) and
  indexes both sets once (`tests::a_flipped_or_missing_probe_does_not_match`). A role's score refuses finite margins
  whose sum overflows (`tests::scoring::finite_margins_whose_sum_overflows_are_not_scored`). The spec names the base
  by its digest (files sorted), so the caller's order of files changes no spec.
- The outside take validates the end's manifest (plain names of a fixed shape, each once, a weight shard) BEFORE the
  first fetch (old `custody/stream.rs` lines 100 to 122): `take::a_manifest_naming_a_file_twice_fails_the_custody_before_any_fetch`.
  A stretch is answered whole; a short one is the file's end (old `custody/stream.rs` lines 49 to 87), so a service
  that answers short before the pinned length fails the custody and is never read on byte by byte
  (`take::a_fetch_answering_short_before_the_files_end_fails_the_custody`; the local read keeps the same rule).
- Bounds of the take (rule 5): a pinned length above `returned::FILE_BYTES_MAX` (256 MiB; it dates from when a file was
  staged whole) is refused before any fetch; a fetch that answers more than its stretch is refused; a file is staged in
  parts as it arrives and is never held whole, but the Gate keeps every staged part until the act's commit, up to the
  core's bound on an act's staged sum (`gate.large_bytes_act_max_bytes`), and sums them again at each staging (TRAIN-N3):
  `take::a_pinned_length_past_the_ceiling_is_refused_before_any_fetch_by_the_ceilings_name`,
  `take::a_fetch_answering_more_than_its_stretch_is_refused_train_too_large`.
- The rows of a cut are read through the caller's view: a row it does not give is counted, not kept.
- `train.take` and `train.test` are declared one-way (the brief): called from an entry the core starts they would hold;
  the next run that adds the entry that hears must look at it.

## What the core gives today (the reading's MED lines on NOTES.md:25 and body/mod.rs:142)
- MW-1 is not a blanket lack of holds: the Gate holds and journals a paid asynchronous effect; what it lacks is the
  payer and the amount in an Inside filler's frame (the filler frame drops them). A connector's paying verb must be a
  separately framed child; none is designed, so sentence 8's paying half stays NOT PASSED with no connector.
- OWN-SEALED: the pack's body view already reads through the narrowed one-reader view; probed in this run, a member's
  own direct `memory.read_row` of her sealed part answers no row, and her discard needs `train.mark_discarding` and
  `memory.delete` in her Grant. With them, her own start and discard are not tried in a test in this run.
- TRAIN-N2 is WITHDRAWN: the core's install already lets a hearing of a kind of a pack not in the build wait
  (`core-pack` `check_references`). The entry that hears `gpu.order_state` is still NOT declared: it would be untested
  until gpu-jobs lands, and it must run as a core-only entry (the body's `sees` refuses the pack's own actor).

## Old rules not ported (NOT DONE; none is reached by code today)
- The spec's complete pins (old `training_pack/export.rs` lines 193 to 221: plan, compute, both parts, cohort,
  left-outs; `detector_corpus.rs` lines 216 to 268) and the seat's question pins (old `target.rs` lines 84 to 99).
- The byte identity of #8773 (old `training_pack/mod.rs` lines 75 to 78, `custody.rs` lines 226 to 243): the new spec
  is a different tuple; no golden vector is kept: a version break.
- The question heads' recheck and the override's reason (old `question_heads.rs` lines 228 to 254): a question's seat is
  not bound, and a bind against the score keeps no reason.
- The promotion's verifier logs (old `promotion.rs` lines 247 to 294) as a form of their own: `train.test` keeps the
  evaluator's frames. Its held-out exposure is the standing of a test (`forms::Standing`), its calibration in the score.
- The trial's typed, unique held-out ids and failed reads as unknown (old `ai_host/training_pack/question_trial.rs`
  lines 69 to 93): no scorer is wired.
- The drafter's evaluation record, activation and roll-back (old `models/drafter_evaluator.rs` lines 1040 to 1105).
- A file's own source pin (old `CheckpointFilePin.source`): a kept base names ONE source pin, its `model`, for every
  file.

## The third mend run (the lead's seven points)
- `train.cancel` of a run still dispatching here never places: it reads the order under the run's key with
  `gpu.order.by_key` (gpu-jobs' page, twelfth issue; landed since, and in the asked Grant: see the follow-up run). A key's order is kept for the one the act is for, so a start or a
  cancel of a dispatching run by another than its starter is refused by the same word.
- `train.give_up` (in no preset; one-way; loss `DataWithNoCopy`: the copy at the service, or an order that may stand
  at gpu-jobs): a run dispatching or sent outside that cannot be settled ends `GivenUp`; the discard follows.
- `train.base.keep_file` and `train.base.keep`: the pack keeps a starting checkpoint (the lead's ruling BASE-KEEPER).
  A start's base pin must be a kept manifest, file for file, or nothing starts (`train.base_not_kept`).
- `StartArgs.writes` and `StartOutsideArgs.writes`: the files the recipe writes, by load file's kind. A local order's
  outputs are these names; the take admits exactly these.
- `StartOutsideArgs.probes`: the pack's `ProbePlan`, pinned with the run and in its spec, sent in `ComputeAsk`.
- `RunRow.probes` and `RunRow.writes` are written always (`#[serde(default)]`, no skip): `train.read` answers the row
  inside `RunSeen` by position, where a skipped field would shift `score`.
- A person given `train.start` needs `train.pin_dispatch` as well: the nested pin is judged on the actor's powers.

## The follow-up run on the landed pack (gpu-jobs' verbs by the caller's key; landing 61)
- `train.give_up` of a run still dispatching HERE reads `gpu.order.by_key` under the run's key, for the run's starter
  alone (gpu-jobs keeps a key's order for the one the act is for, so the Owner's read of another's key finds nothing
  and could not tell): an order standing open is cancelled BY THAT KEY (`CancelArgs.key`, gpu-jobs' twelfth issue) and
  the run is given up once the cancel answers it cancelled. This carries `train.cancel`'s rule (gpu-jobs may only
  record a stop while an attempt is open: the run stays as it is until the order is closed, and a later give-up
  ends it). No order under the key (or `gpu.no_order_under_key` at the cancel), or a closed one: given up at once,
  nothing placed and nothing cancelled. The Owner's cancel of a run ANOTHER person left dispatching is refused
  `train.dispatch_not_settled`; the Owner's give-up of it finds its order otherwise (the second follow-up run) (`gpu::a_give_up_while_the_runs_order_stands_at_gpu_jobs_cancels_that_order_once_by_the_runs_key`,
  `gpu::a_give_up_with_no_order_under_the_runs_key_places_nothing_and_cancels_nothing_and_the_discard_follows`,
  `gpu::a_cancel_of_a_run_still_dispatching_places_no_order_and_only_the_starters_cancel_settles_it`).
- The Grant the pack asks names `gpu.order.by_key` (the landed crate declares it). A person who gives up or cancels
  a run of theirs that is dispatching holds `gpu.order.by_key` and `gpu.order.cancel` as well (the nested calls are
  judged on the actor's powers, as `train.pin_dispatch` is).
- Landing 61 (`ActInput::binds`). The calls that may be held: `gpu.workload.pin` (the run's training hash goes in),
  `gpu.order.place` with its money (the run's workload, its id as `output_to` and as the caller's key) and
  `gpu.order.cancel` (the run's id as the key). Each would name the run's row `train.run/<run>`. The Gate refuses it
  at the ask, `gate.named_row_not_seen` (the needs BIND-CALLER-VIEW and FOLD-BINDS-ASK): a start whose place waits on
  a yes is then refused whole. So no row is named (what the core takes today), and THE RUN'S ROW IS OWED on those
  three calls. Measured on the base host with the binds left out: a start held at its place, the run given up by its
  starter before the yes, and the yes still places one order behind the given-up run (the start's resume is then
  refused `train.wrong_state`). The second follow-up run cancels that order in the start's resume (below); the bind
  itself stays owed until those needs land.
- (Gone in the sixth follow-up run: `train.base.keep_file` is no longer bounded by the take's ceiling; it stages a
  file in parts of 64 MiB.) The old rule
  (`custody/stream.rs` lines 49 to 95) read each file through a reader bounded by its pinned length and held none
  whole, with no maximum; stretches across acts wait for the core's staging in parts (GPU-N2).

## The second follow-up run on the landed pack (the second reading of the follow-up)
- THE RUN'S OWN PLACE. gpu-jobs keeps a keyed order at the place of the act that placed it, and a nested call runs at
  the act's place. `for_the_starter` (shared by `train.start`, `train.cancel` and `train.give_up` of a run that runs
  here) also refuses `train.dispatch_not_settled` unless the act is at the run's own place, so the place, the read by
  key and the cancel by key are the run's (`gpu::a_give_up_from_a_place_that_holds_the_runs_place_is_refused_and_at_the_runs_own_place_cancels_its_order_once`).
- THE YES THAT COMES AFTER A GIVE-UP (Landing 61). A start whose place waits on a yes leaves no order; the starter's
  give-up finds none and ends the run; the yes places the order under the run's key and resumes the start. The
  start's resume now finds the run given up (or cancelled), reads `gpu.order.by_key` and cancels an open order BY THE
  KEY before it refuses `train.wrong_state`: no order stands behind the ended run
  (since the fifth follow-up run the place names the run's row and its yes places nothing:
  `gpu::a_held_place_whose_run_is_given_up_before_the_yes_places_no_order`; this cancel stays as the second line).
- NO RUN IS LEFT WITH NO WAY OUT. The Owner's own `train.give_up` of a run another started (the starter has left, or
  holds no `train.give_up`) finds the run's order by gpu-jobs' published reads: `gpu.order.list`, then
  `gpu.order.read` of each order not closed, the one whose `output_to` is the run; it cancels it BY ITS ID
  (`gpu::the_owners_give_up_of_a_run_another_started_finds_its_order_by_gpu_jobs_list_and_cancels_it_by_its_id`).
  gpu-jobs that cannot answer the list, a read or the cancel: the run is given up under the state's word
  `train.given_up.order_may_stand` (a receipt word), the loss the verb declares (`DataWithNoCopy`). No test reaches
  that branch yet: on the base host gpu-jobs answers whenever a run can be dispatching here. The Grant the pack asks
  names `gpu.order.list`.
- A DONE ORDER IS NOT THROWN AWAY. A give-up (the starter's or the Owner's) that finds the run's order done writes the
  run `Ordered` by it: a finished, paid result stands at gpu-jobs, and `train.take` settles it
  (`gpu::a_give_up_that_finds_the_runs_order_done_makes_the_run_ordered_and_the_take_brings_the_result_home`).
- THE RULE OF AN OPEN ATTEMPT, now with a test of its own: while an attempt of the run's order is open, gpu-jobs only
  records the stop; the run stays dispatching with one CANCEL row; after the attempt has ended a later give-up ends
  the run (`gpu::a_give_up_while_an_attempt_of_the_runs_order_is_open_records_the_stop_and_a_later_give_up_ends_the_run`).
- (Superseded by the sixth follow-up run: the ceiling of a base file is gone.) THE CEILING OF A BASE FILE STAYS. `train.base.keep_file` refuses a file above 256 MiB (`train.too_large`): one act
  cannot take gigabytes. A real base weights file is about 1 GB for a 0.5B model in bf16, and shards are 2 to 5 GB.
  So `train.base.keep_file`, and with it `train.start` on ANY real base, waits for the core's staging of large bytes
  in parts (GPU-N2), and the gate's sentence 2 cannot pass on a real model until then.

## The third follow-up run on the landed pack (the third reading: one HIGH, two MED)
- NO MONEY BEHIND A DISCARDED RUN. A start held on the yes of `gpu.order.place`, its run given up or cancelled and
  then discarded before the yes: the yes places the order under the run's key and resumes the start, which finds no
  row. It now cancels that order BY THE KEY before it refuses `train.no_such_run` (gpu-jobs makes a keyed order's id
  from the place, the caller and the key: only an order this caller placed here under this run's id is touched); a
  run left `Discarding` is treated as one that has ended. The resume's refusal says what stands behind: "cancelled"
  only when no order stands, and a cancel gpu-jobs refused is named in the text with "an order may stand"
  (now `gpu::a_held_place_whose_run_is_given_up_or_cancelled_and_discarded_before_the_yes_places_no_order`, the fifth follow-up run;
  red before).
- THE OWNER'S PATH (superseded by the fourth follow-up run below): it read gpu-jobs' list and trusted `output_to`
  and the workload; it now reads the run's keyed order by its exact id.
- THE OWNER WHO STARTED THE RUN HAS THE SAME EXIT: when the read or the cancel by the key does not answer, an Owner,
  also the run's starter, falls back to the read by the exact id and, where gpu-jobs cannot answer it, gives up under
  `train.given_up.order_may_stand`. That branch has no door: the base host offers no way to make an installed pack
  refuse (TRAIN-N4).

## The fourth follow-up run on the landed pack (the third reading's MED: the Owner's list path)
- THE RUN'S ORDER IS THE ONE UNDER THE STARTER'S KEY. gpu-jobs builds a keyed order's id from the place of the call,
  the one the act is for and the key (purpose `gpu.order_by_key`); `forms::gpu::order_id_by_key` spells it, and
  `gpu::the_id_this_pack_spells_for_the_order_under_a_runs_key_is_the_one_gpu_jobs_gives_it` compares it with the id
  gpu-jobs gives a start's order. The Owner's give-up reads THAT id (`gpu.order.read`; `gpu.no_such_order` is "none
  stands") and cancels it by that id: no list, no trust in `output_to` or in a workload, which any member writes.
  Door: `gpu::the_owners_give_up_of_a_held_run_takes_and_cancels_no_members_order_of_its_workload_and_the_yes_leaves_none_open`
  (a member's DONE order of the run's own workload naming the run, and a member's open copy, with the run's place
  held: the give-up takes and cancels neither; since the fifth follow-up run the yes places no order of the run's at
  all: `gpu.order.read` of its keyed id answers `gpu.no_such_order`; red before).
- A resumed start that meets a run `Ordered` by an order that is not the keyed one (a row an earlier Owner's give-up
  wrote from the list) cancels the order under the run's key before it refuses `train.wrong_state`; `train.take`
  refuses such a row. By reading: no path of this code writes such a row any more, so neither has a door.
- `body/mod.rs` (851 lines) is cut: the gpu-jobs half (`order_of_run`, `for_the_starter`, `order_under_key`,
  `cancel_under_key`, `cancelled`, `owners_cancel`, `ended_start`, `Behind`) is `body/gpu_order.rs`; no test name
  changed.
- NOT DONE: AN UPGRADED VAULT whose run was dispatching under the earlier landed code from a place that holds the
  run's place keeps its order at that wider place: the exact id is built from the run's own place, so neither give-up
  finds it; the Owner cancels it at gpu-jobs by its id.
- The reading's LOW on a start of an id with no run: the door
  `gpu::a_start_of_an_id_with_no_run_cancels_no_order_under_its_bytes_that_names_no_run` passed before any change (the
  refused start's nested cancel does not land, also after the Owner's yes): not mended.

## The fifth follow-up run on the landed pack (LANDING 70: a held call's named rows, the pack tap)
- THE HELD CALLS NAME THE RUN'S ROW (need BIND-CALLER-VIEW, answered: a held call's named rows are read through the
  CALLER's view). `body::nested_bound` names rows in `ActInput::binds`. `gpu.workload.pin` names the run's row, the
  training part's record and the kept base's manifest (`TrainBody::workload_made_from`): the request is made from these.
  `gpu.order.place` (with its money) names the run's row, and so does every `gpu.order.cancel` (the starter's by the
  key, the Owner's by the id, `train.cancel`'s). A start held at its place, then the run given up, cancelled or
  discarded before the yes: the named row changed, so the yes asks again or ends and NO ORDER IS PLACED
  (`gpu::a_held_place_whose_run_is_given_up_before_the_yes_places_no_order`,
  `gpu::a_held_place_whose_run_is_given_up_or_cancelled_and_discarded_before_the_yes_places_no_order`; red before: one
  order placed behind the ended run). The resumed start's cancel by the run's key stays as the second line of
  defence; on the base host no door reaches it now (the yes never places).
- THE PACK TAP AND TRAIN-N1. The forms of `setting.set` and `setting.read` are in `core_pack_api::decls` (LANDING 31).
  The tap (LANDING 70) lets a body admit the AGENTS its declaration brings (`d.agents`, `pack.admit_agent`); it signs no
  other nested act. A body's nested `setting.set` is signed with no key (core-gate `call/sign.rs`: a pack's or a
  carried actor's act gets no acting key), so a set of `model.roles`, which model-routing declares with the default
  sync (the vault: it travels), ends `gate.no_key_here`. TRAIN-N1 is answered since (see "The bind").
  No part of the tap serves this pack: it brings no agent. What of LANDING 70 serves it is the binds above.
- `core.act_random()` and `core.calling_pack()`: the notes name no lack either answers; neither is used. (A line for
  the lead: `train.pin_dispatch` and `train.mark_discarding` are reached "from train.start / train.discard alone" and
  check `called_by_a_body()`, which any pack's body answers true; `calling_pack() == Some(PACK)` would narrow them.)

## The sixth follow-up run on the landed pack (the owner's ruling S71: staging in parts)
- THE CEILING OF A BASE FILE IS GONE. `train.base.keep_file` checks the whole file against its pin, then stages it in
  parts of at most `PART_BYTES` (64 MiB, the core's default bound on one staging), one staging call each, all used by
  the file's own row; the row keeps the parts' hashes in order (`(kind, pin, parts)`; a row kept before holds
  `(kind, pin)` and stands as one part under the pin's hash). The commit binds the parts as they lie. A disk that
  cannot take a part is the core's `store.staging_not_written`, passed on; the pack adds no word and no ceiling.
  Before a start every part of every file of the base stands under its row (`base::file_stands`).
  `base::a_base_file_above_256_mib_is_kept_whole_in_parts_and_a_start_on_it_runs` (seen red before: `train.too_large`):
  a base file of 256 MiB and one byte, made of a repeated stretch in the test, is kept, its manifest is kept and
  `train.start` on it runs to `Ordered`. The file travels through the base host whole as the act's input (the base
  host has no input in parts), so the test holds it in working memory; it takes about 53 seconds on the builders'
  machine, most of it reading each part back whole to see that it stands.
- TRAIN-N3 is answered by the core (S71): each staging is sealed to the disk at once and the act keeps only hashes.
- DONE SINCE, the twin in the take: a RETURNED file is hashed and staged in parts as it arrives, and its row uses each
  part (`body/returned.rs`, `train_file_custody`). The ceiling of 256 MiB on one returned file stands
  (`returned::FILE_BYTES_MAX`): its old reason is gone, and raising it is the owner's choice.
- The money path is untouched: nothing in how a run is paid, placed or bound changed.

## Data by pin and checkpoints (Objective 58, row 2, first half)
- WHAT HOLDS. A start by a skill may name, beside its plan, files of the machine's own disk as the training part and
  the names of the checkpoints its program writes (`forms::OnDisk`, the start's form `DiskStart`, read under the one
  form of `train.start` by its trailing field). They are pinned beside the plan: the spec is made of the plan and of
  them (`pure::spec_of_pinned`, which is `spec_of_plan` when there are none), the pin's act writes them in the row
  `<run>/on_disk` (kind `train.on_disk`, erased and discarded with the run), and the trainer's workload carries them
  (`TrainerSpec.on_disk`, a trailing field after the plan). `train.inputs` hands the files out apart from the manifest
  (`InputsSeen.data`, trailing). Every one of these trailing fields is left out of the bytes when it is empty, so a
  start that names nothing on the disk pins, sends and answers the bytes it did before; `PinnedPlan` itself is
  unchanged, and `a_decision_runs_pinned_plan_keeps_its_bytes` compares a decision run's plan with bytes written down
  from the head.
- WHY BESIDE AND NOT IN THE PLAN. `PinnedPlan`, `Evidence`, `RunRow`, `RunSeen` and `StartPlan` are built field by
  field in landed tests of this pack and of `skills` (`pack-skills/src/body/training/tests.rs`): a field added to one
  of them would not build those tests. So what the disk adds lives in forms of its own and in trailing fields of forms
  no landed test builds (`TrainerSpec`, `PinDispatchArgs`, `InputsSeen`).
- THE FILES. The local scope's `training::lay_out_on_disk` links each file into the run's folder in the mirror, never
  copies it, after it read its length and hash; `train-stage` calls it, and any unit's stage may: one place where "a
  unit is shown these pinned files, read only" is decided. The link stands on the data's own filesystem, so the data
  must stand on the mirror's. At each launch the scope reads every file again (`on_disk_holds`): one with another
  length or hash refuses the launch with `gpu.invalid_binding`, and its text names the file with `train.data_changed`.
  The unit is shown them as every pinned input is (read only, by the unit's own spec); nothing in `host-job-unit` and no
  device line changed.
- FETCH. A file list with a public place opens the network `train.fetch`: the workload names it, a plain
  `gpu.order.place` refuses it (`gpu.needs_place_open`) and the pack places the same order by
  `gpu.order.place_open`, which asks the Owner first. A ticket's order opens no network, so such a run is `Here` alone.
  NOT DONE: no scope of this tree fetches or opens a network; such an order waits for a machine that does.
- CHECKPOINTS. The scope keeps each whole checkpoint of an attempt by its hash in its state folder (`train-kept/`): at
  each look-up of a running attempt, and at its end. Whole is what stands under the checkpoint's name: the program writes
  beside and renames. A file under another name is never looked at, and one that changes while it is read is looked at
  again at the next look. A new attempt of the same order is shown, read only in its own folder, the last whole one kept
  of its order under each name. The keeping is the order's and the end's cause is not read: an end in `retry_on` with
  tries in `gpu.retry` and a lost machine with `gpu.lost` tries both start a new attempt of the same order, which is all
  gpu-jobs answers today; this machine's scope tells a lost unit as unconfirmed, which the Owner writes off, so on it
  the second kind does not come. The cancel that goes on later is not built and nothing here blocks it: the workload
  stays not `resumable`, so a stop asks no program for a checkpoint.
- WHAT `train.read` SHOWS. Every attempt, as before: its start, the time its machine was taken, its end's cause and
  exit, and `checkpoint`, which the scope now fills with the hash of the latest whole checkpoint the attempt left (or
  was shown, when it left none). The checkpoint an attempt was shown is the one the attempt before it left. The list of
  every checkpoint an attempt kept is the scope's (`train-kept/attempts/<key>`); no landed form has room for it.
- THE COST. Keeping is a link and a read of the file in the scope's process, beside the program; the program waits for
  nothing. `keeping_checkpoints_costs_the_timed_span_at_most_one_per_cent` measures the program's own span with and
  without (two lines; the bar is asserted in a release build).
- NOT DONE. Kept checkpoints stay in the scope's state folder after the run: nothing removes them yet.

## Judged by named numbers and seeds (Objective 58, row 2, second half)
- WHAT HOLDS. A start by a skill may name how its run is judged (`forms::Judging`: a seed, the program's record, the
  recipe's evaluation, a checkpoint to go on from), in the start's form `JudgedStart`, read under the one form of
  `train.start` by its bytes (a `BuildStart`'s, then the judging) or by its field `judging`; it names files on the disk
  and build steps as any start by a skill may. It is pinned with the binding: `train.pin_dispatch` takes a `PinInput`,
  a `Pinning`'s bytes as before (the plain pin, or the pin with its build steps) or a `JudgedPin` (the build steps,
  none or some, first, then the pin's fields, then the judging), each read only as the form its bytes are whole as: a
  `JudgedPin` begins with a list of steps, never an id, and read as a pin with steps it leaves the judging over. The
  pin's act writes the row `<run>/judging` (kind `train.judging`) beside `<run>/build`. The run's spec is made of the
  plan, the pinned steps and the judging (`pure::spec_of_judged`, which is `spec_of_built` without a judging); a run
  that names none keeps the spec, the bytes and the workload it had. A judged run's workload is the trainer's unit by
  another scope form (`train.scope.judged`, `JudgedSpec`, its steps in it), runs its built steps first, and names its
  record as one more output; no step's output takes the record's name.
- WHY NEW FORMS. `TrainerSpec`, `PinDispatchArgs`, `RunSeen`, `OnDisk`, `DiskStart` and the gpu forms are built field
  by field in landed tests, so nothing was added to them: the judging, the records and the evaluation live in forms and
  rows of their own, read by `train.records`.
- THE SECOND UNIT. `train.evaluate` pins an evaluation's workload (`train.scope.evaluation`, `EvaluationSpec`): the
  program by its version and hash, the command, and the files it is shown, the held-out part (its record's blob, under
  the start's name) and the result's files, each by its pin. `train.inputs` with `evaluation` hands out exactly those
  and the program's files; `train-stage --evaluation` lays them out under the evaluation's spec, and the local scope's
  `training::unit` checks every file against the pin as for a trainer, the program by its content hash. The unit's file
  wall is the one every unit has (only pinned inputs, read only); nothing was opened in it for this. The training
  unit's inputs are what they were: no held-out part.
- RECORDS. The take reads the program's record whole through `gpu.output.read` before any file comes home, so a record
  that is missing or unfit (`pure::record_of`) keeps nothing (`train.record_unfit`); the record is taken out of the
  outputs, so the result's files are the declared ones as before. The host's record is `gpu-jobs`' count of the time
  each attempt took a machine (summed), the machine's word on the card, and the checkpoint the run went on from. Both
  records are kept for every run here, whether or not its start named a record (the program's is then empty), so the
  first half's speed test measures with both on.
- THE CARD. The local scope looks, at each look-up of a running training attempt and once a second at most by its
  clock, whether the attempt holds its card alone (`peaks::CardWatch`: the processes in the attempt's slice and the
  cards' tool), and notes it in its state folder (`train-cards/<attempt>`). It fills the port `train.cards` (host
  filled, called by `train.take`): `false` once a look saw another process on a card the attempt was on, `true` when
  every attempt was looked at and found alone, none otherwise (a CPU run is on no card, so its time does not count). A
  port's fields are named one by one in an older test of the scope, so the watch a laboratory stands in with is found by
  the scope's state folder (`local_scope::install_watching`); any other scope watches by this machine's tree and tool.
- SEEDS AND THE VERDICT. `verdict.rs` is pure: the number's differences seed by seed, oriented so that a gain is
  better; the mean, the worst seed of each version, or the mean under a one-sided paired t-test at the goal's
  significance (two seeds or more); margins as the paired result's. Law home: proptest
  (`tests.rs`, `verdict_law`): a number judged with the sides swapped is found the other way round by every statistic
  and margin, and a number nobody can judge is unknown and never better. The type says the rest: `Found::Unknown` and
  `Verdict::Unknown` are values, and a time is read only through `card_alone == Some(true)`.
- GOING ON. A plan's `from` names a checkpoint among its checkpoints and its hash; the start looks for a run the caller
  sees whose attempt ended naming that hash before it pins a workload (`TrainBody::kept_by_a_run`). The scope shows the
  kept file under its name before the first attempt, until the new order keeps one of its own; a file not kept on that
  machine starts nothing. A cancel is not reopened: the new run has its own ticket and order.
- NOT DONE. An evaluation of a run sent to a service, and records of such a run: the service has no second unit and
  no card here. Kept checkpoints and card notes stay in the scope's state folder after the run.

## Build steps (Objective 58, row 7)
- WHAT HOLDS. A start by a skill may name build steps beside its plan (`forms::BuildStep`: the build cache's `Step` as
  it stands, and `build_again`; the start's form `BuildStart`, read under the one form of `train.start` by its trailing
  field `build_steps`). Before anything is pinned or placed, `body/build.rs` keys each step and looks it up at the run's
  place: a result that ended with 0 and made exactly the declared outputs is SERVED, and anything else is BUILT
  (`forms::PinnedStep`, `StepMade`). The run's spec is made of the plan and of the pinned steps (`pure::spec_of_built`,
  which is `spec_of_pinned` when there are none). The pin's act writes them in the row `<run>/build` (kind
  `train.build`, erased and discarded with the run); the take writes it again with what became of each step that ran
  (`StepRan`). `train.read` answers it after the run (`RunRead`, the trailing `build` of its tails).
- WHY BESIDE. `RunReceipt` and `RunDetails` are built field by field in landed tests (`pack-skills`
  `src/body/training/tests.rs:318`, this pack's `tests/train_receipt_tails.rs:357`), and so are the forms the row of
  the disk names: a field added to one would not build them. So the steps stand in forms of their own. A start with
  steps is the start before it with the steps after it. The pin (`Pinning`, the form of `train.pin_dispatch`) and the
  trainer's spec (`BuiltSpec`, the workload's `spec`) of a start with steps are the steps FIRST, then each field of the
  form before them, read whole: a form of before begins with an id, whose first byte no list of 1 to 16 steps has, so no
  cut of one is read as a form of before. A start with none pins, sends and answers the bytes it did before.
- THE CACHE'S FORMS. No crate of published forms holds them, and this row changes none of them: `src/buildcache_forms.rs`
  copies them field for field (`packs/GUIDE.md`, item 15), and the fence a result names is `forms-code-verification`'s
  own. A file of the program is an input by its path and its REAPI digest (SHA-256 and length, `sha2` at the cache's
  version), checked against the version's bytes at the start; the platform's pairs are free, so the class of device and
  the toolchain's version go there as they are, and the key holds them. A pair `tool.<name>` names a tool, which the
  request of the one order names as well when the step is built there (`forms::request_of`, followed by the ticket).
- THE UNIT. The local scope reads the steps from the trainer's spec. A served step's outputs are pinned files of the run
  (`train.inputs` lists them; their bytes come from `buildcache.lookup`, which must still serve the pinned result, else
  `train.build_not_served`). A built one runs in the unit before the program: `training::unit_command` puts the
  program's command behind the build phase (`local_scope/build_phase.sh`, run by `/bin/sh -c`), which runs each step
  with `env -i` and its own pairs, its log and its exit as outputs of the order, and ends the unit with the exit of the
  first step that fails. The phase prints its own time on a line before the program's.
- THE STORE. The take reads each built step's exit and log from the attempt the run's files are of (the last one when
  the order was given up), and stores each step that ended with 0 and left every declared output whole, also when the
  program failed: as the lead's own call, with the attempt as the run and the run as the run tree. A step that failed is
  never stored, so `differs` cannot come from this pack. A store the cache refuses is told in `StepRan.refused` and the
  run is taken all the same; a held one makes the take wait.
- POWERS. `buildcache.key` and `buildcache.lookup` are in the cache's MEMBER preset; `buildcache.store` is given by name.
  The pack asks all three (`grant_asked`), which an install gives only when the Owner holds them: the cache is installed
  first. `gpu.order.authorize` is closed to a program (`pack-gpu-jobs/src/body/orders.rs:797`): it is not asked and not
  opened, and a missed step runs in the ticket's one order instead of an order of its own.
- NOT DONE. The machine's local scope launches no unit whose request names a tool (`local_scope.rs:2174`): a built step
  with a `tool.` pair waits for a machine whose scope offers that tool. What a unit compiles at its first use is not
  kept.

## Names other packs lean on
`NAMES.md` in the builder's folder: the verbs with their forms, the port `train.compute` with its three operations, the
kinds, the keys, the words.

## The bind (`body/seat.rs`)
- TWO COMMITS. The core signs one change of a seat for a body, by the caller's own key (`setting.seat_slot`), and reads
  one slot with its signed heads (`setting.read_slot`). A bind first writes what the slot held and its heads
  (`forms::Binding`, the row `<run>/binding`) with the state `Binding`, in an act of its own (`train.pin_seat`). Then it
  asks for the change against those heads, reads the role's route (`model.offers`) and writes `Bound`. A change that is
  refused, or a route that does not begin with the result, is undone, and the run says what its last test said of it.
- NO KEY HERE. The host keeps the Owner's key and no agent's. An agent's bind stands at `Binding`, and its unbind at the
  state before: the answer says what to sign, the agent's own call of `setting.seat_slot` makes the change, and the same
  verb asked again settles it. `train-seat` (`hosts/home/src/seat_choice.rs`) does the three steps.
- POWERS. No Owner's yes stands beside `train.bind`. `train.pin_seat` asks the power `train.unbind`: who commits a way
  back can take it. The core asks `setting.set` for the whole vault of every signer but the Owner.
- THE CATALOGUE. `train.heard` hears `train.score` and puts the model's and the offer's row at the run's place as the
  pack's own act: a bind under the caller's powers would need those of the catalogue. Every put there ends the fills that
  wait for a yes, so nothing else puts them again but the next test of the run. A result that was scored before the pack
  heard is listed by its next test.
- PLACES. The core lets that act name the place of the row it heard and no wider one. A slot of `model.roles` is a
  project's or the vault's, so a run inside a facet or a relationship is not bound (`train.seat_unfit`): callers outside
  it would find the role pointed at an offer that is not in their catalogue.
- NOT DONE. No local server in this tree takes a kept result yet: `train_winning_seat` serves it from the laboratory's
  (`proofs-host`, `models::decision_server`). Until one does, a bind is refused `train.not_served`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A dispatching outside run whose service cannot tell whether it holds the run is settled with nothing sent again under its key. Guard: `tests/model_training/main.rs::dispatch::a_start_where_the_service_cannot_tell_whether_it_holds_the_run_settles_with_nothing_sent_again_under_its_key`. Break: in `src/body/mod.rs`, `start_outside`, `Some(ComputeState::CannotTell) | None => { return done( &RunOutcome { run, state: body.state, }, Batch::new(), ); }` becomes `Some(ComputeState::CannotTell) | None => {}`.
