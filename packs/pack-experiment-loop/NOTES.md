# pack-experiment-loop: notes (the first build, and the three mend runs after its second, third and fourth readings)

**The three numbers** (on the builders' machine, at the end of the second mend run, load about 30):
`cargo check -p pack-experiment-loop` after a one-line edit 1.00 and 0.79 s (budget 10 s); its tests 17.7 s for the
whole command at that load (the binary of the doors ran 3.1 to 6.3 s over the run's five full runs) (86 unit tests,
48 doors through the base host in ONE binary); 11,577 lines of Rust in the crate (budget 40,000). The first build
added 2,545 lines of code and 1,197 of tests, and a second run the three ported modules of 494 lines; the first
mend run added 1,092 lines of code and took 270 away (822 more), and added 772 lines of tests and took 49 away
(723 more); the second mend run added 228 lines of code and took 78 away (150 more), and added 222 lines of tests
and took 15 away (207 more); the third mend run added 114 lines of code and took 122 away (8 FEWER), and added 200
lines of tests and took 66 away (134 more): 11,703 lines in the crate, 86 unit tests and 51 doors; at its end the
check after a one-line edit took 1.06 s (load 20) and the tests 42.1 s for the whole command at a load of 178 (the
doors' binary 5.7 to 6.0 s in the run's own loop, 32.3 s at that load);
the pure modules ported before are the rest (`PORTED.md`).

The pack is the engine's one improver: a campaign tries a candidate of any target against the axes of a goal and
writes a verdict for one candidate hash, one incumbent hash and one revision of the goal. It admits nothing.

## What is built

Twenty verbs on the ported rules, ten kinds: `experiment.open`, `close`, `fork`, `weave` (through the port
`experiment.target`, operations `make` and `compare`), `cases.author` (with the near-copy audit of the cut), `cases.seal`, `cases.retire`, `cases.get`,
`measure` (operation `run`; the axis port `experiment.axis`), `ready`, `prune`, `mark_invalid`, `expose`, `confirm`,
`verdict.void`, `verdict.get`, `select`, `tradeoff` (a preference of the goal, then one `tasks.ask` to the Owners),
`pick.record`, the job `experiment.advance` and the entry that hears (`experiment.heard`). The mend run added two
read verbs: `cases.audit` (the assessor's read of a cut's audit) and `output.digest` (the scoring's own nested read of
a run's output). Twelve kinds are plain tables of the pack: ids, hashes, counts, states and moments; no word of a
case, of a candidate or of an output, and no name of an axis. One kind is a record of Memory's: `experiment.goal_axes`,
the names of a goal's axes as a campaign pins them.

## What the mend run changed (the second reading of the first build found 18 heavy faults)

- THE WALL. What a caller wrote goes to Memory: the names of a goal's axes are ONE record, written from the
  campaign's row in the batch that opens it; every row of the pack's own keeps an axis by the fingerprint of its
  name. A cohort is derived from its target: `cases.author` reads the thing through the caller's view, and the
  cohort's row, each family's row and each source's row are written from it and go with its erase.
- THE SEAL. A cohort that reached its servings takes no new one and stays sealed until the verdict that settles its
  last outstanding scoring retires it. A source keeps one family for a thing and inherits it from the row it was
  written from; a family is cut once, whole. What a cut's audit computed across the seal is the assessor's read.
- THE SCORE. A case passes by the fingerprint of the output's own row, read by a nested act of the pack's own; an
  axis the runs report is scored on matched pairs; the honesty floor comes from the axis filler alone; a new verdict
  is for a candidate that is still ready.
- THE TRADE-OFF. A pick is the settlement of the verdict's ask, read from the pack `tasks`: the branch and who
  settled it come from there. The ask is made once: the ask that stands for a verdict is found by a read first.
- THE PIN. A campaign pins the version of the goal's own row; a measure, an exposure, a new verdict and a pick are
  refused once the goal moved, and an open on the moved goal is another campaign.
- THE JOB. The mark of a step holds every row the step bound; a step that waits spends nothing; a refused step is
  tried again after the fresh ones; trade-offs count as roots; a whole pass starts after the last one's stop; an
  unknown verdict is tried again only on a later cohort.
- A fill that may be held is bound to the row its request is made from (a make to the campaign, a run to its case).
- A parent of a weave is unpruned in its whole lineage (old `research.rs`, `pruned_lineage`).

## What the second mend run changed (the third reading: one heavy fault and six of middle weight)

Each mended line has a door through the base host that was run red before its mend, in
`tests/experiment/third_reading.rs`.

- THE HEAVY ONE, the ask of a trade-off made twice and its answer lost: MENDED BY HALF here, and ended by the
  third mend run below, which REMOVED this lookup. As it stood then: the ask of a verdict is looked up
  IN EVERY STATE (open, settled, ended) by the question that names the verdict, put to people who are all among
  those the pack would ask today; the list of those asked is no longer compared whole, so an Owner added since
  leaves it the verdict's ask (`tasks_forms::is_the_ask_of`). Found again, its id is recorded on the verdict's row,
  and a settlement it already has becomes the pick in the same batch. The same lookup runs when the nested
  `tasks.ask` answers that it is done and its answer is not at hand. Doors:
  `third_reading::an_ask_settled_before_the_pack_finds_it_again_becomes_the_pick_and_no_second_ask_is_made` (run
  red), and the unit proof
  `tests::the_ask_of_a_verdict_is_known_by_its_question_when_an_owner_was_added_since_and_never_when_it_reached_someone_the_pack_would_not_ask`.
  WHAT IS NOT PROVED THROUGH THE BASE HOST: (1) the answer "done, not at hand" itself: no door makes the core give
  it, so that branch is read and not run; (2) an Owner added between the ask and the next pass: a second Owner made
  with the core's own verb in the test's vault was not among those the core told the body (one person asked, not
  two), so the door could not be built as ordered and the rule is proved on the pure function only. WHY NOT
  `AskSpec.about`: it takes a person or an agent, whose erase the ask then goes with, and no read gives it back; a
  verdict's id there would be read as a person. WHY NOT a caller's key: the pack `tasks` on this branch has no
  `AskArgs.caller_key` (its names page describes one; the code merged here does not hold it).
- A settled trade-off waits for no caller: MENDED. The job's pass takes a trade-off that has an ask and no pick,
  after every fresh step, reads the settlement (`tasks.get`; no new ask) and records the pick. Door:
  `third_reading::one_tick_after_the_ask_of_a_tradeoff_was_settled_the_pick_stands_with_no_callers_hand` (run red).
- The stranded exposure: MENDED. An exposure with no verdict counts as an outstanding scoring only while it can
  still get one (its campaign's pin stands; its candidate is neither pruned nor marked invalid). Once the cohort
  has retired, `experiment.confirm` says no verdict on it (`experiment.cohort_not_in_state`) and the job passes the
  old exposure over. No void verdict is written. The old cohort file retires on a named author's decision and has
  no rule for an exposure without a verdict. Door:
  `third_reading::a_cohort_that_had_its_servings_retires_once_the_candidate_of_its_open_exposure_was_pruned_and_no_verdict_is_said_on_it_afterwards`
  (run red). NOT PROVED: the half for a goal that moved (the same function; no door).
- The stale ask: MENDED. An exposure binds the campaign's and the candidate's rows and no longer the cohort's,
  which every serving to a sibling writes; the body judges the cohort when the yes runs it. A body is still not
  told whether an act it left held waits (EXP-N2): the mark compares rows. Door:
  `third_reading::three_candidates_waiting_on_one_cohort_are_exposed_under_three_asks_and_no_ask_is_opened_again`
  (run red: one exposure of three). The door of the first mend run on a cohort sealed again between the ask and
  the yes now says the new rule: the one yes exposes the candidate on the cohort as it stands.
- The binds of a held fill: IN PART, and nothing was mended. For a RUN the reading's line does not hold as the
  code stands:
  `third_reading::a_candidate_marked_invalid_while_a_run_of_the_filler_is_held_is_not_run_under_the_yes` passed
  before any change, and also with the candidate's row left out of the rows the confirm names. Why it passes was
  not traced in the core: the likely reason is that the confirm runs again under the yes and refuses a candidate
  that is no longer ready before it asks the filler. NOT DONE: the door for a make held while a parent of a weave
  is pruned; a fill's envelope still carries ONE row (the campaign's for a make, the case's for a run, none for an
  axis value): the need EXP-N5.
- A PAID RUN ASKED TWICE: MENDED. Each run is made by a nested act of the pack's own, `experiment.run.keep`, which
  commits one row of the new kind `experiment.run` for (campaign, cohort, version, case): the row the output stands
  in and each measure by its axis's fingerprint, no word of the output. The row is keyed under the campaign and
  written from the case's source, so it goes with either's erase. A kept run is answered as it stands and the
  filler is asked for nothing. The scoring act makes the nested call EVERY time, also for a run it is shown as
  kept: an act that runs again must make the same calls in the same order (a first cut that read the kept row
  first was refused by the core with `gate.call_id_reused`). When the nested answer is "done, not at hand" the
  kept row is read if the act is shown it; if not, the act is refused and, said again, reads it (that branch is
  read and not run: no door makes the core give that answer). WHAT CHANGES FOR A CALLER: a measure said again for
  the same candidate and cohort asks the filler for no run it already made; one more act for each run. Door:
  `third_reading::a_confirm_cut_after_two_of_its_four_runs_is_finished_by_the_next_act_with_two_more_runs_counted_at_the_filler`
  (run red: two runs counted twice at the filler). Two doors follow the new rule: sentence 8's door counts the
  candidate's kept runs before the campaign's erase and none after; the door on an axis named twice shows it on a
  fresh cohort. A kept run after its OUTPUT's row was erased refused the scoring for good then; the third mend
  run keeps the output's fingerprint with the run (below).
- Sentence 3 is proved FOR THE FILLER'S READS ONLY (see the table): the test set-up offers no record of the reads
  another path makes, so no assertion was added.

## What the third mend run changed (the fourth reading: the heavy fault half mended, four new of middle weight, three half)

Each mended line has a door through the base host that was run red before its mend, in
`tests/experiment/fourth_reading.rs`. The merge of the core's branch before it left the doors' binary not compiling
(a revise of the pack `tasks` in one door lacked the form's new last field `expected`): mended with the first commit.

- THE HEAVY ONE, ENDED AT ITS ROOT: the ask of a trade-off is made ONCE BY THE PACK'S OWN KEY. The ask is sent as
  the keyed form of `tasks.ask` (`KeyedAskArgs` of `forms-tasks`), under a key made from the campaign's id and the
  verdict's id and from nothing a caller chooses (`tasks_forms::tradeoff_ask_key`). The pack `tasks` makes one ask
  for one key and answers the ask that stands, before the checks only a new ask needs, when it is asked again
  (`KeyedAsked::already_stood`): whoever the Owners are today, the FIRST ask stands with its settlement, its id is
  recorded on the verdict's row, and a settlement it has becomes the pick in the same batch. THE LOOKUP IS GONE:
  `tasks_forms::is_the_ask_of`, the walk of `tasks.list`, the ceiling `ASKS_READ_MAX` and the power `tasks.list` in
  the pack's Grant. No ask is known by its question. When the nested ask is done and its handle is not at hand,
  nothing is recorded and nothing is looked up: the next act asks under the same key and is answered the standing
  ask. Doors (run red):
  `fourth_reading::the_pass_run_again_before_the_settlement_makes_one_ask_and_the_pack_holds_no_power_to_list_asks`,
  `fourth_reading::an_ask_another_caller_opened_first_with_the_verdicts_question_is_not_adopted_and_only_the_packs_own_asks_answer_is_the_pick`;
  the bytes of the keyed request and of the whole answer are kept beside the forms, in the crate `tasks` publishes
  them in (`packs/forms-tasks/kept_bytes.tsv`: `KeyedAskArgs`, `KeyedAsked`); the key:
  `tests::the_key_of_a_verdicts_ask_is_made_from_the_campaign_and_the_verdict_and_nothing_a_caller_chooses`.
  NOT PROVED THROUGH THE BASE HOST, and why: the state "the ask's commit landed, the trade-off's own commit was
  lost" (with or without an Owner removed since). The two doors of the runs before made it with an ask opened by
  hand through the door; such an ask is no longer the pack's (that is the rule the second door proves), and the
  base host gives a test no way to lose one commit of two. That a second ask under one key writes nothing and
  answers the standing ask, before the checks of a new ask, is proved by the pack `tasks` in its own door
  (`bound_to_a_row::a_callers_key_makes_one_ask_from_two_acts_and_the_second_ask_writes_nothing_and_answers_the_standing_ask`).
  The same holds for the two branches "done, and the answer not at hand" (the kept run's and the ask's): the core
  gives that answer for an inner act whose answer is not kept or is withheld by the view's rule today, and neither
  `experiment.run.keep` nor `tasks.ask` is such a verb in the base host; both branches are read, not run.
  A LIMIT, written down: `tasks` makes the keyed ask's id from the key, the place, THE ASKER and the calling pack.
  The job asks as itself at every pass, so its ask is one. If the ask's commit landed and the trade-off's was lost,
  and the NEXT caller of `experiment.tradeoff` is another actor (a person by hand, before the job's next pass), that
  caller's ask is a second ask and the verdict names it. And with no Owner left to ask but the candidate's writer,
  nothing is asked, so a standing ask that the verdict's row does not name is not met then.
- No ask is adopted by its question (the reading's line on `tasks_forms.rs`): MENDED by the same change; the second
  door above.
- The ceiling that grew with ended asks: MENDED by the same change: no list of asks is read; `ASKS_READ_MAX` is
  removed. The first door above.
- A kept run whose output was erased: MENDED. `RunRow` keeps the fingerprint of the output's own row
  (`RunRow::digest`, a fact at the END of the stored row, left out when there is none), read by a nested act of
  the pack's own when the run is kept (never the filler's word). A labelled case is graded from it; a row kept
  before the fact, or whose output was not shown then, is graded by a read of the output's row as before. Door:
  `fourth_reading::a_kept_run_whose_output_was_erased_is_graded_from_the_fingerprint_kept_with_it_and_the_confirm_finishes`
  (run red: `experiment.output_not_shown`).
- A closed or erased campaign's exposure: MENDED. An exposure counts as an outstanding scoring only while its
  campaign stands and is RUNNING; `experiment.exposure` is in `campaign.erased_with`. A campaign that is not there
  counts for nothing: a caller who is not shown another campaign's row may so retire a shared cohort early; that
  costs the other campaign a serving on a fresh cohort and never a verdict on shown cases (`experiment.confirm`
  refuses a retired cohort). Door:
  `fourth_reading::a_campaign_closed_with_an_unconfirmed_exposure_does_not_keep_the_cohort_it_shares_sealed_and_the_other_campaigns_verdict_retires_it`
  (run red: the cohort stayed sealed).
- The rows a held confirm names: MENDED. A confirm names its campaign, its candidate and its cohort's cases, and
  no longer the cohort's row, which every sibling's serving writes. Door:
  `fourth_reading::a_confirm_that_waits_for_a_yes_is_not_asked_for_again_when_a_sibling_is_served_the_same_cohort`
  (run red: a second ask for the confirm that waited). The fill of an AXIS VALUE is bound to the campaign's row.
  NOT DONE: the MAKE still binds the campaign's row only. A fill is bound to ONE row
  (`BoundEnvelope::of_row`), and the make's fill is called from the body of `experiment.fork` and
  `experiment.weave`, whose caller names the rows (`ActInput::binds`); to bind the parents' rows too the make
  must move into a nested verb of the pack's own, as the run did (`experiment.run.keep`). Not built in this run.

## What the grow run for a model seat changed (the need PERSONA-N5-RUN-GRANT of the continuity plan's run R6)

- THE NEED. A filler of `experiment.target` whose run calls another pack (a seat's probe asks `model.offers` and
  `model.attempt.free.unkept`) was refused `grant.missing_power` inside a campaign: the run is a nested call under
  `experiment.measure` or `experiment.confirm` (through `experiment.run.keep`), the loop's own Grant is a holder on
  its way, and it named no verb of the pack `model`.
- THE DOOR. The loop's declaration asks for those two powers and no more (`model::RUN_POWERS` in `src/lib.rs`, spelt
  again from the published names of the pack `model`; no crate of another pack is named): the read of the offers and
  the free attempt whose answer the Gate does not keep. That attempt SENDS the run's request (the case) to the
  model's filler, outside the vault when the filler is a provider's (see sentence 7 and G6). It asks for no paid
  attempt, no kept answer and no call that walks (`model.generate` and its twins): a run that needs one is refused
  by the power the loop does not hold.
  PACK.md says so with the reason. 22 lines of code, 2 taken away.
- THE DOORS through the base host (`tests/experiment/model_seat.rs`), with a stand-in of the pack `model` with the
  real pack's names, classes, undo, effects and money for those verbs (a read; writes that are one-way, unkept, the
  paid one with money leaving and quoted from the input; it does not declare the real `.calling(model.slot, serve)`
  and keeps each request it is handed) and a filler `seat` whose own Grant names all three attempts and hands the
  run's case to the attempt:
  `a_campaign_whose_targets_run_asks_the_model_offers_and_a_free_unkept_attempt_passes_the_loops_grant_and_measures`,
  `a_campaign_whose_targets_run_asks_a_paid_attempt_is_refused_by_the_power_the_loops_grant_does_not_name_and_passes_once_the_loop_holds_it`
  (its green twin: given the paid verb's power, the loop's holder passes the Grant and the money's judge answers
  next, `gate.no_line_of_place`), the promise of the declaration
  `the_loops_grant_asks_of_the_model_pack_its_read_and_its_free_unkept_attempt_and_no_paid_attempt_kept_answer_or_walk`
  (it pins the loop's two names against `pack_model_routing::verbs`, a dev-dependency), and the pin of today owed to
  the core (G6) `pinned_today_owed_to_the_core_g6_with_the_route_closed_no_case_leaves_no_route_is_checked_so_a_confirms_run_hands_the_sealed_case_to_the_free_attempt`.
- A CAMPAIGN OVER A MODEL SEAT MAY WAIT ON A CONFIRM FOR EACH ONE-WAY ATTEMPT: the attempts are one-way, and a one-way
  verb under the pack's own job (and under a person's measure or confirm, by the asking policy) asks a person. The
  doors give the Owner's yes for each; a campaign over a seat "through the real loop with no step by hand" (the
  persona's need N5) waits on those yeses until a row of the Owner's says otherwise.
  Run red: with the two powers taken out of the declaration, the free run is refused `grant.missing_power` on
  `model.offers`, the refusal the need saw in a real vault.
- NOT DONE: the real pack `model-routing` is not installed in the doors (its walk needs an offer and a filler of
  `model.slot`); the stand-in carries its names and the classes of those verbs. A seat whose probe walks with
  `model.generate.unkept` needs that power too: not asked, as the need names the attempt verb only.

## The gate, sentence by sentence (the brief's section 6)

| # | Sentence | State | Test (in `tests/experiment/`) or need |
|---|---|---|---|
| 1 | a campaign through `experiment.target` writes one verdict for the three keys; `skills.admit_on_verdict` goes ahead on it | PASSED with a fixture filler, and with the real `skills` over a skill a model is trained by; the admit NOT PASSED | `gate::a_campaign_through_the_target_port_forks_measures_readies_exposes_and_confirms_one_verdict_for_the_candidates_hash_the_incumbents_hash_and_the_goals_revision`; `hosts/home/tests/train_recipe_campaign.rs`; waits for the pack `skills` (`skills.admit_on_verdict` is not declared) |
| 2 | the writer's run is shown no sealed case; its own expose and confirm are refused; the pack's scoring act reads the case | PASSED for the writer as a person AND for a writer-capable bound agent run, its descendants, and sealed/pre-seal/reference source rows across `experiment` and actual source holders (Gate-private `case_sources` negative filter at `NarrowedView` and Gate-proved actor lineage check via `CoreCalls::actor_in_lineage_of`; does not claim all of G76 beyond stored writer + Gate-proved run ancestry, nor G6) | `gate::the_writer_of_a_candidate_is_shown_no_sealed_case_and_her_own_expose_and_confirm_of_it_are_refused_and_the_packs_scoring_act_reads_the_case`; `pack-agent-dispatch --test runs -- writer::sealed_sources_are_absent` |
| 3 | a close after the exposure and before the verdict | IN PART: one verdict after the reopen and the cohort counted as served are PASSED; "no sealed case was read before the exposure" is proved for the FILLER'S reads only (the fixture filler counts each of its own reads of a case's source); a read by another path (a reader's `experiment.cases.get`, a filler's own read through the Gate) is not counted, and the test set-up offers no record of reads to assert on | `gate::after_a_close_between_the_exposure_and_the_verdict_one_tick_after_the_reopen_writes_one_verdict_and_the_cohort_counts_as_served_and_no_sealed_case_was_read_before_the_exposure_was_committed` |
| 4 | a served cohort is not served again; an unknown candidate goes to a newer cohort; the reference stays | PASSED; "newer" with an older cohort at hand: `second_reading::a_candidate_whose_verdict_was_unknown_is_not_served_on_an_older_cohort_and_is_served_on_a_newer_one`; and | `gate::a_cohort_that_reached_its_servings_is_not_served_as_held_out_again_and_a_candidate_whose_verdict_was_unknown_is_exposed_on_a_newer_cohort_and_the_reference_cohort_is_still_there` |
| 5 | a tie is not better; a candidate that lost is still a row and a parent | PASSED | `gate::a_tie_on_every_axis_writes_not_better_and_a_candidate_that_lost_was_pruned_or_was_invalid_is_still_a_row_and_can_be_a_parent` |
| 6 | money leaving: the hold on the campaign's line | NOT PASSED | no paid step is built: the one scorer is fixed code and no verb declares money; a model that scores is a paid call (MW-1), a share for each goal is G56 |
| 7 | a secret leaving | first half PASSED, second half NOT PASSED (G6) | `tests::the_packs_own_table_of_outside_requests_is_empty`; no outside scorer is built (MW-1), but a case CAN leave another way: the loop's Grant names `model.attempt.free.unkept`, and a confirm's run on a sealed held-out case (`body/scoring.rs` binds the case's key; `run.keep` fills `target.run` with it) may hand the case to that attempt, which sends it to the model's filler (a provider's, outside the vault). The core checks no route at the model verb (the Gate binds the audience with no route, TRIAL[gate-g6-2]: G6), so "with the route closed no case leaves" cannot be proved. Pinned as TODAY'S, owed to the core (EXPLOOP-ROUTE-G6): `model_seat::pinned_today_owed_to_the_core_g6_with_the_route_closed_no_case_leaves_no_route_is_checked_so_a_confirms_run_hands_the_sealed_case_to_the_free_attempt` |
| 8 | an erase of a case's source; an erase of a campaign | PASSED | `gate::an_erase_of_a_cases_source_reaches_the_case_and_the_verdict_stays_with_one_case_fewer_named_and_an_erase_of_a_campaign_reaches_its_candidates_and_verdicts` |
| 9 | on a verdict "trade-off" with no earlier pick the typed judgment answers or asks up; the writer cannot answer the ask; the pick is recorded and no goal changed | PASSED but for the typed judgment (NOT PASSED with G9) and for "the responsible role" (the Owners are asked; the role chain of the goal's project is not read): the pick is taken from the ask's settlement (`second_reading::a_pick_is_taken_from_the_settlement_of_the_verdicts_ask_and_no_caller_names_a_choice_of_their_own`) and the goal's own stored row is compared before and after | `gate::on_a_tradeoff_with_no_earlier_pick_the_owners_are_asked_and_the_candidates_writer_cannot_answer_and_the_pick_is_recorded_and_no_goal_changed`, against the real pack `tasks`; `checkin.decide` is no verb a pack can call (G9), so the ladder goes from the goal's preferences straight to the ask |

The four every pack owes: installed and used with no step by hand (every test: install, call, tick); close, reopen
and tick (sentence 3); the second reader
(`owed::a_reader_without_the_power_is_refused_in_the_same_place_and_one_with_it_in_another_place_is_shown_no_campaign_no_cohort_and_no_verdict`);
the erase with the body switched off (sentence 8 and
`owed::with_the_body_switched_off_an_erase_of_the_goal_takes_the_campaign_its_candidates_and_its_verdicts`).

Also proved: the job fires sooner on what it hears
(`owed::a_candidate_heard_ready_is_served_at_the_next_tick_without_waiting_for_the_jobs_period`); a step of the job
that waits is asked once, whatever fires
(`owed::under_the_default_asking_policy_later_firings_open_no_second_ask_for_a_step_that_waits`); the asking policy
a new vault starts with
(`owed::under_the_default_asking_policy_the_jobs_exposure_and_each_run_of_a_filler_that_names_no_undo_wait_for_the_owners_yes_and_the_verdict_follows_the_last`);
a held call names its rows
(`owed::a_candidate_that_changed_between_the_jobs_ask_and_the_owners_yes_is_not_exposed_under_that_yes_and_the_pack_asks_again`);
the blind side of a cohort
(`owed::a_cohort_cut_by_a_candidates_writer_never_serves_that_candidate_and_the_job_serves_it_on_another`); the
trade-off as the pack's own act
(`owed::the_job_takes_a_verdict_tradeoff_with_no_pick_to_the_ladder_and_the_owners_are_asked_once`); an answer in
the Owner's own words, which ends the ask and picks neither side
(`third_reading::a_tradeoff_answered_in_own_words_needs_a_pick`); the rules of a weave
and of a cut (two tests in `owed`); the
proposed test of the brief's added designs, where the mechanism exists
(`owed::a_case_is_never_scored_for_a_verdict_on_the_cohort_that_selected_its_candidate_and_a_measure_never_runs_on_sealed_cases`).

The mend run's doors are in `tests/experiment/second_reading.rs`, one for each fault, each named as the rule it
keeps; every one but the two noted in its commit was run red before its mend.

## Old lines against new

| Piece (the brief's section 3) | Old lines | New lines | What is kept, what is left |
|---|---|---|---|
| The declaration, the rows and the verbs (REWRITE) | 4,174 | 1,222 (`declaration.rs`, `forms.rs`, `lib.rs`, `body/rows.rs`) | eight kinds replace the side tables; the verbs are `experiment.*` |
| One attempt end to end, and the size of a pass (REWRITE, PORT) | 1,488 | 169 (`body/advance.rs`) | the job exposes, then confirms, and hears; a step that waits is asked once; 16 steps over 32 roots, the rest owed; the dial of two accepted edits is not carried (CHOICE[exp-6]) |
| Expose, then confirm (REWRITE) | 831 | 438 (`body/scoring.rs`, with measure, void, the read, the pick and the trade-off) | two acts, the exposure committed first; one verdict for a candidate and a cohort |
| Case sets (PORT) | 6,939 | 197 (`body/cases.rs`) and the ported `case_cut_audit`, `paired_estimate`, `sufficiency_card` | kept: one purpose for a family, the near-copy audit at every cut, the serving recorded first, a retired cohort serves nothing, an erased source takes its case. Left: the authoring pass over receipts, the sufficiency card and the paired interval at a verdict, the label asks |
| The tree of candidates (PORT) | 4,597 | 211 (`body/campaign.rs`) and the ported `parent_selection` | kept: fork, weave, measure and prune recorded; a lost candidate is a parent. Left: the estimator behind `experiment.select` (it lists, best measured first) |
| The goal's axes, dominance and the verdict (PORT) | 4,465 (the folder less its files named on other lines) | the ported `goal_vector`, `campaign_verdict`, `campaign_dominance` (1,097) | the spine rules a vector with `rule_on_vector`, in the old order |
| The trade-off's three steps (PORT) | 2,470 (and 805 of the ask at a project, REWRITE) | the ported `tradeoff_steps` (555), about 110 lines of `body/scoring.rs` and `tasks_forms.rs` (46) | kept: a preference rule first, a person's pick becomes a preference, one ask for a verdict. Left: the typed judgment (G9), the role chain, the band of question classes |
| The archive; labels and the judge's swap; live measurement; the writer's brief | 3,614; 3,028; 1,094; 1,275 | the ported modules only | no verb yet: see "not done" |

## What stays after an erase, and why

- An erase of a case's SOURCE takes the case row (it names the source). The cohort's row stays (a purpose, counts,
  moments) and the verdict stays: `experiment.verdict.get` then names one case fewer than `scored`.
- An erase of the GOAL or of the THING takes the campaign (it names both as its sources), and with it every
  candidate and verdict keyed under it, and the record of the goal's axes (written from the campaign's row). An
  erase of the campaign's own row does the same.
- An erase of the THING also takes every cohort cut for it (written from it), with the cases, exposures, flags and
  marks keyed under them, every family's row and every source's row of it.
- `experiment.exposure` goes with its campaign's erase (since the third mend run) and with its cohort's. The
  cohort's count of servings stays: it says the cohort was served.
- A kept run keeps the fingerprint of its output's row (`RunRow::digest`): a hash, no word of the output. After an
  erase of the OUTPUT the fingerprint stays in the run's row until the campaign's erase or the erase of the case's
  source takes the row.
- A pick is written from the goal and goes with it; it does not go with a campaign (it is the goal's preference).
- The ask of a trade-off is a row of the pack `tasks`: its text is a fixed sentence and the verdict's id, and
  names no candidate, no axis and no case. It stays until its asker withdraws it or `tasks` removes it.
- A name of an axis that a RUN reports stands in the filler's kept answers of its runs (the port's form `Ran` names
  each measure's axis), which the goal's erase does not reach: the port's form, said to the lead.
- `experiment.waiting` (the mark of a step of the job that was held or refused: a step, the fingerprint of the
  versions of the rows it bound, a moment, the held act's id) goes with its cohort or its campaign. One more row of
  that table, at a key of its own, says where the last pass stopped: an id.
- `experiment.flag` (a pair the near-copy audit flagged) goes with either source and with its cohort.
- `experiment.family` stays after its cases went, on purpose: ids and a purpose. A family whose held-out cases were
  erased must not come back as development cases. It goes with the thing. `experiment.source` (the family of one
  source) goes with the source or the thing.
- No row of the pack holds a word of a case, of a candidate or of an output; the ids of erased rows stay in the
  core's own rows, as for every pack.

## What is NOT done, each with its reason

- From the third reading, not reached in the second mend run, each as the reading found it: the door for a held
  make of a weave; the authored and the project rules of a goal still not fed
  to the trade-off's ladder (`TradeoffInputs` gets none); the axes of the runs still scored as raw averages over
  matched pairs, with no paired estimate; `experiment.select` does not use the estimator of `parent_selection`;
  no pinned digest of a cohort's members; the archive's lines of `output_archive`, the judge's statistics, the
  change handed to a make and the form at `forms.rs` 211 not read again; sentence 1 on the fixture filler;
  no hold, no line and no `experiment.held`; sentence 7 on the declaration alone; no overlap floor and no pin of a
  crossover for a weave; no live passes and no stall rule; the four recipes not shipped.

- `experiment.budget`, the archive's four verbs and the kind `experiment.placement`, the receipt word
  `experiment.held`: named in the brief, not declared, because no body is written; the ported `output_archive`
  stands ready.
- The trade-off's middle step (a typed judgment) waits for the core (G9). Its ask goes to the vault's Owners, not
  to "the responsible role" of the goal's project (the role chain is not read), and no authored or project rule of
  the goal is fed to the ladder (they stand in the goal's typed form, G149). The pack does not HEAR the ask's
  settlement: the pick is recorded when `experiment.tradeoff` or `experiment.pick.record` is next called for the
  verdict and reads the settlement. Where nobody can be asked (the candidate's writer is the only Owner) the job
  comes back to the verdict and finds a pick is still needed.
- A model that scores (sentences 6 and 7) and money on `measure` and `confirm`: the one scorer is `Scorer::Digest`
  (fixed code: an output passes when its digest equals the case's label). A second variant is added at the end of
  the enum with its build. So this build calls no model and no `checkin.decide`. It calls two verbs of another
  pack (`tasks.ask`, `tasks.get`) and asks for those powers in its own Grant: every holder on the way
  of a nested call holds them.
- The paired, family-grouped interval is not read at a verdict: below `experiment.confirm.min_families` families, or
  with an axis that has no value, the verdict is unknown; `paired_estimate::estimate` is not called yet.
- The held-out split by the core's hash of a target and a receipt is not built: the caller of
  `experiment.cases.author` names the purpose. What stands in its place: a family has one purpose, and a cohort
  never serves a candidate whose writer cut it.
- The job does not close a campaign whose goal is met or changed (G149) and asks no stall question; a campaign whose
  goal's row moved is served nothing and stays open until a holder closes it. The goal's axes are those the caller
  of `experiment.open` names: reading them from the goal needs its typed form (G149). It runs on its
  period and, through the entry that hears, at the tick after a candidate or a verdict was written or changed by an
  act that was not the pack's own.
- A flagged pair with a sealed case is listed to no reader of the cohort; the assessor's read
  (`experiment.cases.audit`) lists it. A cohort's members are not pinned by a digest: case rows are written at the cut
  alone and go only with their source's erase.
- The writer of sentence 2 as a RUN of an agent, the four recipes of the brief's files, a real `skills` filler for
  sentence 1 (built since, for a skill a model is trained by), the paired estimate at a verdict, the estimator behind
  `experiment.select`, the overlap floor of a weave: not reached in the mend run (each is a line of the second reading,
  said one by one in the hand-in).
- The ported `audit_rate` and `campaign_taste` are not called: the audit rate is fitted from the axis filler's
  seals, which this pack does not read, and the taste judgment is a blind judge's model call (no model is called).
  Old `autoreason_campaign/config.rs` is not ported: it stands on other packs' types (the lead's ruling).
- No cut case: a cohort's cases name live source rows. No cut source is built on a read that cannot rewind, and
  none is built at all in this run.
- The keys of the brief's section 2 that no code reads yet are not declared (a key is offered only where code
  reads it): eight are declared.
- A person's `experiment.confirm` scores the cases that person's view gives; the verdict keeps the count it was
  scored on (`scored`). The pack's own act reads every case its Grant reaches.
- A step of the job that was held leaves a mark, and the job opens no second ask for it while EVERY row the step
  bound stands at the version it had. So after a "no", or after an ask nobody answered, the job does not ask again
  for that step until one of those rows changes; a holder of the power calls the verb by hand. A body is told no
  state of an act it left held: the mark keeps the held act's id and is ended by a change of a bound row.
  Without the mark every hourly firing opened one more ask for the same step (measured: 1, 2, 3 open asks).

## Old rules of the tree of runs and of the cohort: kept, and changed by the design

- Kept (old `autoreason_campaign/research/recording.rs`): a weave has two distinct parents, each measured, not
  invalid and unpruned in its whole lineage; merge crossover stays off until a held-out win in the campaign; a score out of range
  is refused. Kept (old `skill_optimize/eval_set/cohort.rs`): a thing keeps one reference cohort, which is never
  retired; a retired cohort serves nothing; a cohort that served nothing is not retired.
- Changed by the design, so not kept: "a pruned branch takes no new experiments" and the debug child of a buggy
  node (sentence 5: a candidate that lost, was pruned or was invalid can be a parent of a fork); "the node is
  already measured" (a later measure stands in place of an earlier one); one held-out for each node (CHOICE[exp-4]);
  the campaign's knob that requests merge crossover (the power `experiment.weave` and the held-out win decide).
- Not carried, and not decided by the design: the overlap floor of a weave's parents (the rows keep no per-case
  result); the cut's window (the caller names the cases).
- The near-copy audit (old `eval_set/cut_audit.rs`, through the ported `case_cut_audit`): each case a cut takes
  against every case of another purpose for the same thing, retired cohorts too; a flag is for review and changes
  no membership; a case whose text cannot be read (a source that is neither a record nor an entity with a
  document) is a gap, never read as clean. A flag is a row written from both sources; the cohort keeps counts and
  the method; no text and no shingle is kept. Not kept from the old audit's row: the author of the cut, the
  inventory and membership digests, the list of members (the case rows are that list).

## Choices

- CHOICE[exp-3]: the scoring on held-out cases is the pack's own act under its own Grant (the job's nested calls);
  a holder of the powers may also call the two verbs. CHOICE[exp-4]: no count of held-out tries; a served cohort
  retires. CHOICE[exp-6]: no cap on accepted edits. CHOICE[exp-7]: trials run live; no dry-run stage.
- The brief names Entities for the campaign, the candidate and the cohort and Records for the exposure, the verdict
  and the pick; here their ids, states, counts and moments are rows of plain tables of the pack's own, each written
  from the rows it is derived from, and the one piece of content a caller writes (the names of the axes) is a
  Record of Memory's. The grid of a cohort's cases is one row for each case.
- CHOICE[exp-unknown-axis]: an axis with no value leaves a verdict unknown whatever its kind (the old ruling
  deferred on an unknown primary axis).
- An output is graded by the pack's fingerprint of its TEXT as the row of Memory's that holds it gives it; the
  filler's own word for a digest is not read.
- With a filler of `experiment.axis` named, a goal carries the floor `honesty` (the old rule); with none it has no
  such floor (the design's choice 9).
- Scores in the published forms are whole parts per million; the ported rules compute on them as fractions.

## The names other packs lean on

The port `experiment.target` (operations `experiment.target.make`, `.run`, `.compare`) and the port
`experiment.axis` (operation `experiment.axis.value`), every form in `src/forms.rs`; the campaign's row names the
filler (`OpenArgs::target.filler`, `OpenArgs::axis_filler`). No form of a port changed in the mend run; what
changed for a filler is what the loop READS: the output's own row (`Ran::output`, a row of Memory's the scoring act
is given), not `Ran::digest`. A target's admit reads `experiment.verdict.get`. The
kinds `experiment.verdict` and `experiment.candidate` are told to a pack that hears them. The stand-in of the tests
(`bench`, in `tests/experiment/set_up.rs`) fills both ports as a filler is told to; it is a fixture, not a provider:
its `run` names no undo, which is why a new vault asks once for each run.

CHANGED FOR A CALLER IN THE SECOND MEND RUN, no form of a port or of a verb among it: `experiment.measure` and
`experiment.confirm` ask a filler for each run ONCE (a kept run is not made again; a filler's `run` for one
version on one case is taken as one answer); `experiment.confirm` refuses `experiment.cohort_not_in_state` on a
cohort that retired since the exposure; `experiment.cases.retire` is no longer refused for an exposure whose
candidate was pruned or marked invalid or whose goal moved; `experiment.tradeoff` takes up the verdict's ask in
whatever state it stands, and the job records the pick of a settled ask by itself; a caller that names rows for a
held `experiment.expose` names the campaign's and the candidate's. NEW: the verb `experiment.run.keep` (it answers
the pack's own body only; in the steward's and the admin's presets, as `experiment.output.digest` is, because every
holder on the way of a nested call holds the verb's power) and the kind `experiment.run` (told to nobody).

CHANGED FOR A CALLER IN THE THIRD MEND RUN, no form of a port or of a verb among it: `experiment.tradeoff` makes
its ask as the keyed form of `tasks.ask` under a key of the campaign's id and the verdict's id, and adopts no ask by
its question (an ask anyone else opens with the same words picks nothing); the pack asks for `tasks.ask` and
`tasks.get` and no longer for `tasks.list`; a kept run keeps the fingerprint of its output's row (`RunRow::digest`,
at the end of the stored row), so an output erased or changed after its run no longer changes that run's grading;
`experiment.exposure` goes with its campaign's erase, and `experiment.cases.retire` is no longer refused for an
exposure of a closed campaign; the job's held confirm names no cohort row.

CHANGED FOR A CALLER IN THE GROW RUN FOR A MODEL SEAT, no form of a port or of a verb, no new kind, verb, Setting or
port: the loop's Grant asks for `model.offers` and `model.attempt.free.unkept`, so a filler's run may call those
two inside a campaign. A run that calls any other verb of the pack `model` is refused `grant.missing_power`.

CHANGED FOR A CALLER IN THE GROW RUN FOR A TRAINED SKILL (the row `train-recipe-as-experiment-target`), no form of a
port or of a verb, no new kind, verb, Setting or port. (1) The loop's Grant asks for `train.list` and `train.read`
(`train::RUN_POWERS` in `src/lib.rs`), so a filler's run may find what the test of a trained version measured. (2)
`experiment.open` keeps the names of the axes under the label of who wrote them, an agent's as a model's output:
Memory takes no person's words from an agent, so an agent's open was refused. (3) An output at the sealed band is
graded. No act with a pack on its way is given one, so the nested read of it is refused as before; then the scoring act
reads it through its own view, which gives it to a person who may open it in the act that person calls: its writer or
the Owner. The pack's own job is given none, so its confirm of such a candidate stays owed until a person confirms by
hand. (4) `experiment.run.keep` answers the place of a kept run's digest where there is none too: an answer is read by
position, and one without it (an output the nested act is not shown) ended every measure
`experiment.filler_answer_unreadable`. A stored row reads as it did. Doors:
`trained_target::an_agent_opens_a_campaign_and_its_axes_are_read_back` for (2),
`trained_target::a_sealed_output_is_graded_for_the_person_who_wrote_it_and_for_no_other_member` for (3) and (4).

CHANGED FOR A CALLER FOR A SEARCH PLAN (the row `two-plans-answer-and-the-better-is-kept`), no form of a port or of a
verb, no new kind, verb, Setting or port: the loop's Grant asks for `codemode.view`, the read a program runs through,
so a filler's run may run the programs of a saved plan of the pack `recall` inside a campaign. They only read. Its axes
come from the runs (`AxisFrom::Run`). In a vault from before, the wider Grant waits for the Owner's yes to the upgrade.

## No cap until somebody sets one

`experiment.pass.max_steps`, `experiment.pass.max_roots` and `experiment.cases.authoring_max_candidates` are not set:
one firing of the job takes every step it finds and one call every case it is handed. A number somebody sets is the
most, and it is enforced. The near-copy audit has no ceiling on its pairs either (it had 1,000,000): it finds the
compared cases a member shares a shingle with by an index, so a cut of any size is audited whole.

## The new range of the ports run (`case_cut_audit`)

- `SHINGLE_SIZE_MAX` = 32 tokens. The old size was the constant 5; as a Setting it could grow until the shingling
  is quadratic in a text's tokens (each window is joined once). A size of 0 or above 32 is refused
  (`ShingleSizeOutOfRange`), as is a threshold above 1000 per mille, which could flag no pair (`ThresholdAboveWhole`).

## Campaign selection and paired confirmation

The following supersedes the earlier build notes on selection and paired estimates. `experiment.select`
and the job rank the eligible Pareto frontier by an upper confidence bound on each branch's chance of a win.
Only development measurements stop early: after the live pass limit, even winning every remaining point
must leave the candidate dominated. The mark is `Pruned` with reason `Lost`. Undo restores the prior state,
not a qualification based on the incomplete run.

Confirmation always runs the whole visible cohort. The published averages stay case-weighted. A gain on
matched cases or run measures also needs support across equally weighted families. An interval spanning zero
leaves the verdict unknown. Without a bootstrap interval due to constant deltas or a small cohort, the pinned
family minimum still applies: require unanimous family gains or a Wilson upper bound below half for non-wins.
The blind audit samples pairs of kept runs, not the cohort used to estimate the interval.

## Five-Loss Guard List

- **secret leaves**: Once the live pass limit and strict dominance establish a loss, the target gets no more development case sources for that measurement. Guard: `tests/experiment/main.rs::selection::experiment_campaign_uses_parent_selection_and_live_give_up`. Break: in `src/body/campaign.rs`, `dominated_run`, `live_give_up::INCONCLUSIVE_GIVE_UP_PASSES` becomes `u32::MAX`.
- **read/write beyond grant**: The loop writes no better verdict for a target to admit on a point gain whose paired interval spans zero. Guard: `tests/experiment/main.rs::selection::experiment_scoring_verdict_uses_paired_estimate_intervals`. Break: in `src/body/scoring.rs`, `supported`, `campaign::sufficient_gain(interval)` becomes `interval.1 > 0.0`.
