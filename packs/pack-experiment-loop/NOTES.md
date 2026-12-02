# pack-experiment-loop: notes of the first build

**The three numbers** (on the builders' machine, `tools/crate_seconds.sh pack-experiment-loop` three times at the
end of the build, while other builds loaded the machine): `cargo check -p pack-experiment-loop` after a one-line
edit 1.17 to 1.29 s (0.60 to 0.76 s in the three runs before the last merge; budget 10 s); its tests 4.77, 11.37
and 23.65 s (4.55 to 5.54 s before; 83 unit tests, 23 doors through the base host in ONE binary: the spread is the
machine's load); 9,675 lines of Rust in the crate (budget 40,000), of which the first build added 2,545 lines of
code and 1,197 of tests, and a second run the three ported modules of 494 lines; the pure modules ported before
are the rest (`PORTED.md`).

The pack is the engine's one improver: a campaign tries a candidate of any target against the axes of a goal and
writes a verdict for one candidate hash, one incumbent hash and one revision of the goal. It admits nothing.

## What is built

Twenty verbs on the ported rules, ten kinds: `experiment.open`, `close`, `fork`, `weave` (through the port
`experiment.target`, operations `make` and `compare`), `cases.author` (with the near-copy audit of the cut), `cases.seal`, `cases.retire`, `cases.get`,
`measure` (operation `run`; the axis port `experiment.axis`), `ready`, `prune`, `mark_invalid`, `expose`, `confirm`,
`verdict.void`, `verdict.get`, `select`, `tradeoff` (a preference of the goal, then one `tasks.ask` to the Owners),
`pick.record`, the job `experiment.advance` and the entry that hears (`experiment.heard`). The kinds are all plain
tables of the pack: ids, hashes, counts, states and moments; no word of a case, of a candidate or of an output.

## The gate, sentence by sentence (the brief's section 6)

| # | Sentence | State | Test (in `tests/experiment/`) or need |
|---|---|---|---|
| 1 | a campaign through `experiment.target` writes one verdict for the three keys; `skills.admit_on_verdict` goes ahead on it | PASSED with a fixture filler; NOT PASSED for the real `skills` | `gate::a_campaign_through_the_target_port_forks_measures_readies_exposes_and_confirms_one_verdict_for_the_candidates_hash_the_incumbents_hash_and_the_goals_revision`; waits for the pack `skills` (its entries that fill the port and its admit are not declared) |
| 2 | the writer's run is shown no sealed case; its own expose and confirm are refused; the pack's scoring act reads the case | PASSED for the writer herself; NOT PASSED for her lineage (G76) and for the sources outside this pack's read verb (G31) | `gate::the_writer_of_a_candidate_is_shown_no_sealed_case_and_her_own_expose_and_confirm_of_it_are_refused_and_the_packs_scoring_act_reads_the_case` |
| 3 | a close after the exposure and before the verdict | PASSED | `gate::after_a_close_between_the_exposure_and_the_verdict_one_tick_after_the_reopen_writes_one_verdict_and_the_cohort_counts_as_served_and_no_sealed_case_was_read_before_the_exposure_was_committed` |
| 4 | a served cohort is not served again; an unknown candidate goes to a newer cohort; the reference stays | PASSED | `gate::a_cohort_that_reached_its_servings_is_not_served_as_held_out_again_and_a_candidate_whose_verdict_was_unknown_is_exposed_on_a_newer_cohort_and_the_reference_cohort_is_still_there` |
| 5 | a tie is not better; a candidate that lost is still a row and a parent | PASSED | `gate::a_tie_on_every_axis_writes_not_better_and_a_candidate_that_lost_was_pruned_or_was_invalid_is_still_a_row_and_can_be_a_parent` |
| 6 | money leaving: the hold on the campaign's line | NOT PASSED | no paid step is built: the one scorer is fixed code and no verb declares money; a model that scores is a paid call (MW-1), a share for each goal is G56 |
| 7 | a secret leaving | first half PASSED, second half NOT PASSED | `tests::the_packs_own_table_of_outside_requests_is_empty`; no case leaves to an outside scorer because none is built (MW-1) |
| 8 | an erase of a case's source; an erase of a campaign | PASSED | `gate::an_erase_of_a_cases_source_reaches_the_case_and_the_verdict_stays_with_one_case_fewer_named_and_an_erase_of_a_campaign_reaches_its_candidates_and_verdicts` |
| 9 | on a verdict "trade-off" with no earlier pick the typed judgment answers or asks up; the writer cannot answer the ask; the pick is recorded and no goal changed | PASSED but for the typed judgment, which is NOT PASSED with G9 | `gate::on_a_tradeoff_with_no_earlier_pick_the_owners_are_asked_and_the_candidates_writer_cannot_answer_and_the_pick_is_recorded_and_no_goal_changed`, against the real pack `tasks`; `checkin.decide` is no verb a pack can call (G9), so the ladder goes from the goal's preferences straight to the ask |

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
(`owed::a_candidate_that_changed_between_the_jobs_ask_and_the_owners_yes_is_not_exposed_under_that_yes_and_the_next_firing_asks_again`);
the blind side of a cohort
(`owed::a_cohort_cut_by_a_candidates_writer_never_serves_that_candidate_and_the_job_serves_it_on_another`); the
trade-off as the pack's own act
(`owed::the_job_takes_a_verdict_tradeoff_with_no_pick_to_the_ladder_and_the_owners_are_asked_once`); the copy of
another pack's forms (`owed::the_copy_of_the_ask_forms_has_the_bytes_of_the_real_tasks_pack`); the rules of a weave
and of a cut (two tests in `owed`); the
proposed test of the brief's added designs, where the mechanism exists
(`owed::a_case_is_never_scored_for_a_verdict_on_the_cohort_that_selected_its_candidate_and_a_measure_never_runs_on_sealed_cases`).

## Old lines against new

| Piece (the brief's section 3) | Old lines | New lines | What is kept, what is left |
|---|---|---|---|
| The declaration, the rows and the verbs (REWRITE) | 4,174 | 1,222 (`declaration.rs`, `forms.rs`, `lib.rs`, `body/rows.rs`) | eight kinds replace the side tables; the verbs are `experiment.*` |
| One attempt end to end, and the size of a pass (REWRITE, PORT) | 1,488 | 169 (`body/advance.rs`) | the job exposes, then confirms, and hears; a step that waits is asked once; 16 steps over 32 roots, the rest owed; the dial of two accepted edits is not carried (CHOICE[exp-6]) |
| Expose, then confirm (REWRITE) | 831 | 438 (`body/scoring.rs`, with measure, void, the read, the pick and the trade-off) | two acts, the exposure committed first; one verdict for a candidate and a cohort |
| Case sets (PORT) | 6,939 | 197 (`body/cases.rs`) and the ported `case_cut_audit`, `paired_estimate`, `sufficiency_card` | kept: one purpose for a family, the near-copy audit at every cut, the serving recorded first, a retired cohort serves nothing, an erased source takes its case. Left: the authoring pass over receipts, the sufficiency card and the paired interval at a verdict, the label asks |
| The tree of candidates (PORT) | 4,597 | 211 (`body/campaign.rs`) and the ported `parent_selection` | kept: fork, weave, measure and prune recorded; a lost candidate is a parent. Left: the estimator behind `experiment.select` (it lists, best measured first) |
| The goal's axes, dominance and the verdict (PORT) | 4,465 (the folder less its files named on other lines) | the ported `goal_vector`, `campaign_verdict`, `campaign_dominance` (1,097) | the spine rules a vector with `rule_on_vector`, in the old order |
| The trade-off's three steps (PORT) | 2,470 (and 805 of the ask at a project, REWRITE) | the ported `tradeoff_steps` (555), about 110 lines of `body/scoring.rs` and `tasks_forms.rs` (82) | kept: a preference rule first, a person's pick becomes a preference, one ask for a verdict. Left: the typed judgment (G9), the role chain, the band of question classes |
| The archive; labels and the judge's swap; live measurement; the writer's brief | 3,614; 3,028; 1,094; 1,275 | the ported modules only | no verb yet: see "not done" |

## What stays after an erase, and why

- An erase of a case's SOURCE takes the case row (it names the source). The cohort's row stays (a purpose, counts,
  moments) and the verdict stays: `experiment.verdict.get` then names one case fewer than `scored`.
- An erase of the GOAL or of the THING takes the campaign (it names both as its sources), and with it every
  candidate and verdict keyed under it. An erase of the campaign's own row does the same.
- `experiment.exposure` stays with its cohort after a campaign went: it says the cohort was served. It holds the
  campaign's id and the candidate's hash, no content.
- A pick is written from the goal and goes with it; it does not go with a campaign (it is the goal's preference).
- The ask of a trade-off is a row of the pack `tasks`: its text is the same fixed sentence for every verdict and
  names no candidate, no axis and no case. It stays until its asker withdraws it or `tasks` removes it.
- `experiment.waiting` (the mark of a step of the job that was held: a step, a row's version, a moment) goes with
  its cohort or its campaign.
- `experiment.flag` (a pair the near-copy audit flagged) goes with either source and with its cohort.
- `experiment.family` stays on purpose: two fingerprints and a purpose. A family whose held-out cases were erased
  must not come back as development cases.
- No row of the pack holds a word of a case, of a candidate or of an output; the ids of erased rows stay in the
  core's own rows, as for every pack.

## What is NOT done, each with its reason

- `experiment.budget`, the archive's four verbs and the kind `experiment.placement`, the receipt word
  `experiment.held`: named in the brief, not declared, because no body is written; the ported `output_archive`
  stands ready.
- The trade-off's middle step (a typed judgment) waits for the core (G9). Its ask goes to the vault's Owners, not
  to "the responsible role" of the goal's project (the role chain is not read). The answer of the ask records no
  pick by itself: the one who answers calls `experiment.pick.record` (the pack does not hear the ask's
  settlement). Where nobody can be asked (the candidate's writer is the only Owner) the job comes back to the
  verdict at every firing and finds a pick is still needed.
- A model that scores (sentences 6 and 7) and money on `measure` and `confirm`: the one scorer is `Scorer::Digest`
  (fixed code: an output passes when its digest equals the case's label). A second variant is added at the end of
  the enum with its build. So this build calls no model and no `checkin.decide`. It calls ONE verb of another
  pack, `tasks.ask`, and asks for that power in its own Grant: every holder on the way of a nested call holds it.
- The paired, family-grouped interval is not read at a verdict: below `experiment.confirm.min_families` families, or
  with an axis that has no value, the verdict is unknown; `paired_estimate::estimate` is not called yet.
- The held-out split by the core's hash of a target and a receipt is not built: the caller of
  `experiment.cases.author` names the purpose. What stands in its place: a family has one purpose, and a cohort
  never serves a candidate whose writer cut it.
- The job does not close a campaign whose goal is met or changed (G149) and asks no stall question. It runs on its
  period and, through the entry that hears, at the tick after a candidate or a verdict was written or changed by an
  act that was not the pack's own.
- A flagged pair with a sealed case is listed to nobody (it would tell which source is a sealed case): the count
  on the cohort says a review is due, and a door for that review is not built.
- The ported `audit_rate` and `campaign_taste` are not called: the audit rate is fitted from the axis filler's
  seals, which this pack does not read, and the taste judgment is a blind judge's model call (no model is called).
  Old `autoreason_campaign/config.rs` is not ported: it stands on other packs' types (the lead's ruling).
- No cut case: a cohort's cases name live source rows. No cut source is built on a read that cannot rewind, and
  none is built at all in this run.
- The keys of the brief's section 2 that no code reads yet are not declared (a key is offered only where code
  reads it): eight are declared.
- A person's `experiment.confirm` scores the cases that person's view gives; the verdict keeps the count it was
  scored on (`scored`). The pack's own act reads every case its Grant reaches.
- Nothing is bound with an envelope at a fill: a filler's entry that is held is waited on.
- A step of the job that was held leaves a mark, and the job opens no second ask for it while the candidate's row
  (the verdict's, for a trade-off) stands at the version it had. So after a "no", or after an ask nobody answered,
  the job does not ask again for that step until the row changes; a holder of the power calls the verb by hand.
  Without the mark every hourly firing opened one more ask for the same step (measured: 1, 2, 3 open asks).

## Old rules of the tree of runs and of the cohort: kept, and changed by the design

- Kept (old `autoreason_campaign/research/recording.rs`): a weave has two distinct parents, each measured and
  neither pruned nor invalid; merge crossover stays off until a held-out win in the campaign; a score out of range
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
- The brief names Entities for the campaign, the candidate and the cohort; they are plain tables here (ids, states
  and moments go into a table of the pack's own).
- With a filler of `experiment.axis` named, a goal carries the floor `honesty` (the old rule); with none it has no
  such floor (the design's choice 9).
- Scores in the published forms are whole parts per million; the ported rules compute on them as fractions.

## The names other packs lean on

The port `experiment.target` (operations `experiment.target.make`, `.run`, `.compare`) and the port
`experiment.axis` (operation `experiment.axis.value`), every form in `src/forms.rs`; the campaign's row names the
filler (`OpenArgs::target.filler`, `OpenArgs::axis_filler`). A target's admit reads `experiment.verdict.get`. The
kinds `experiment.verdict` and `experiment.candidate` are told to a pack that hears them. The stand-in of the tests
(`bench`, in `tests/experiment/set_up.rs`) fills both ports as a filler is told to; it is a fixture, not a provider:
its `run` names no undo, which is why a new vault asks once for each run.

## New limits of the ports run (`case_cut_audit`)

- `COMPARISONS_MAX` = 1,000,000 pairs scored by one near-copy audit (members with text times compared cases with
  text; a case without text counts for nothing, FIX 10144). The old code took any count. The number lets the 256
  members of one authoring pass (the default of `experiment.cases.authoring_max_candidates`) meet about 3,900 cases
  of other purposes, and holds one audit to a few seconds: a million pairs of about 300 shingles each took 4.3 s on
  one core of the builders' machine. Above it the audit is refused (`CutAuditRefusal::TooManyComparisons`, naming
  both counts and the ceiling) before any pair is scored; a larger cut is audited in parts.
- `SHINGLE_SIZE_MAX` = 32 tokens. The old size was the constant 5; as a Setting it could grow until the shingling
  is quadratic in a text's tokens (each window is joined once). A size of 0 or above 32 is refused
  (`ShingleSizeOutOfRange`), as is a threshold above 1000 per mille, which could flag no pair (`ThresholdAboveWhole`).
