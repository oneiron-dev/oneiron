# pack-experiment-loop: notes of the first build

**The three numbers** (on the builders' machine, one run of `tools/crate_seconds.sh pack-experiment-loop` while other
builds ran): `cargo check -p pack-experiment-loop` after a one-line edit 0.51 s (budget 10 s); its tests 2.70 s
(70 unit tests, 17 doors through the base host in ONE binary); 8,416 lines of Rust in the crate (budget 40,000), of
which this build added 1,985 lines of code and 996 of tests; the pure modules ported before it are the rest
(`PORTED.md`).

The pack is the engine's one improver: a campaign tries a candidate of any target against the axes of a goal and
writes a verdict for one candidate hash, one incumbent hash and one revision of the goal. It admits nothing.

## What is built

Twenty verbs' worth of spine on the ported rules: `experiment.open`, `close`, `fork`, `weave` (through the port
`experiment.target`, operations `make` and `compare`), `cases.author`, `cases.seal`, `cases.retire`, `cases.get`,
`measure` (operation `run`; the axis port `experiment.axis`), `ready`, `prune`, `mark_invalid`, `expose`, `confirm`,
`verdict.void`, `verdict.get`, `select`, `pick.record`, and the job `experiment.advance`. Eight kinds, all plain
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
| 9 | on a verdict "trade-off" the typed judgment answers or asks up; the pick is recorded and no goal changed | NOT PASSED; its last clause PASSED | `experiment.tradeoff` is not built (a preference rule, `checkin.decide`, `tasks.ask`); `gate::a_gain_against_a_loss_is_a_tradeoff_whose_pick_is_recorded_and_changes_no_goal_and_a_floor_is_not_traded_and_an_unmeasured_axis_is_unknown` |

The four every pack owes: installed and used with no step by hand (every test: install, call, tick); close, reopen
and tick (sentence 3); the second reader
(`owed::a_reader_without_the_power_is_refused_in_the_same_place_and_one_with_it_in_another_place_is_shown_no_campaign_no_cohort_and_no_verdict`);
the erase with the body switched off (sentence 8 and
`owed::with_the_body_switched_off_an_erase_of_the_goal_takes_the_campaign_its_candidates_and_its_verdicts`).

Also proved: the asking policy a new vault starts with
(`owed::under_the_default_asking_policy_the_jobs_exposure_and_each_run_of_a_filler_that_names_no_undo_wait_for_the_owners_yes_and_the_verdict_follows_the_last`);
a held call names its rows
(`owed::a_candidate_that_changed_between_the_jobs_ask_and_the_owners_yes_is_not_exposed_under_that_yes_and_the_next_firing_asks_again`);
the blind side of a cohort
(`owed::a_cohort_cut_by_a_candidates_writer_never_serves_that_candidate_and_the_job_serves_it_on_another`); the
proposed test of the brief's added designs, where the mechanism exists
(`owed::a_case_is_never_scored_for_a_verdict_on_the_cohort_that_selected_its_candidate_and_a_measure_never_runs_on_sealed_cases`).

## Old lines against new

| Piece (the brief's section 3) | Old lines | New lines | What is kept, what is left |
|---|---|---|---|
| The declaration, the rows and the verbs (REWRITE) | 4,174 | 1,135 (`declaration.rs`, `forms.rs`, `lib.rs`, `body/rows.rs`) | eight kinds replace the side tables; the verbs are `experiment.*` |
| One attempt end to end, and the size of a pass (REWRITE, PORT) | 1,488 | 121 (`body/advance.rs`) | the job exposes, then confirms; 16 steps over 32 roots, the rest owed; the dial of two accepted edits is not carried (CHOICE[exp-6]) |
| Expose, then confirm (REWRITE) | 831 | 292 (`body/scoring.rs`, with measure, void, the read and the pick) | two acts, the exposure committed first; one verdict for a candidate and a cohort |
| Case sets (PORT) | 6,939 | 99 (`body/cases.rs`) and the ported `paired_estimate`, `sufficiency_card` | kept: one purpose for a family, the serving recorded first, a retired cohort serves nothing, an erased source takes its case. Left: the authoring pass over receipts, the near-copy audit, the sufficiency card and the paired interval at a verdict, the label asks |
| The tree of candidates (PORT) | 4,597 | 184 (`body/campaign.rs`) and the ported `parent_selection` | kept: fork, weave, measure and prune recorded; a lost candidate is a parent. Left: the estimator behind `experiment.select` (it lists, best measured first) |
| The goal's axes, dominance and the verdict (PORT) | 4,465 (the folder less its files named on other lines) | the ported `goal_vector`, `campaign_verdict`, `campaign_dominance` (1,097) | the spine rules a vector with `rule_on_vector`, in the old order |
| The trade-off's steps; the archive; labels and the judge's swap; live measurement; the writer's brief | 2,470; 3,614; 3,028; 1,094; 1,275 | the ported modules only | no verb yet: see "not done" |

## What stays after an erase, and why

- An erase of a case's SOURCE takes the case row (it names the source). The cohort's row stays (a purpose, counts,
  moments) and the verdict stays: `experiment.verdict.get` then names one case fewer than `scored`.
- An erase of the GOAL or of the THING takes the campaign (it names both as its sources), and with it every
  candidate, verdict and pick keyed under it. An erase of the campaign's own row does the same.
- `experiment.exposure` stays with its cohort after a campaign went: it says the cohort was served. It holds the
  campaign's id and the candidate's hash, no content.
- `experiment.family` stays on purpose: two fingerprints and a purpose. A family whose held-out cases were erased
  must not come back as development cases.
- No row of the pack holds a word of a case, of a candidate or of an output; the ids of erased rows stay in the
  core's own rows, as for every pack.

## What is NOT done, each with its reason

- `experiment.tradeoff` (sentence 9), `experiment.budget`, the archive's four verbs and the kind
  `experiment.placement`, the receipt word `experiment.held`: named in the brief, not declared, because no body is
  written; the ported modules behind them stand ready (`tradeoff_steps`, `output_archive`).
- A model that scores (sentences 6 and 7) and money on `measure` and `confirm`: the one scorer is `Scorer::Digest`
  (fixed code: an output passes when its digest equals the case's label). A second variant is added at the end of
  the enum with its build. So this build calls no model, no `checkin.decide` and no `tasks.ask`, and asks for none
  of their powers.
- The paired, family-grouped interval is not read at a verdict: below `experiment.confirm.min_families` families, or
  with an axis that has no value, the verdict is unknown; `paired_estimate::estimate` is not called yet.
- The held-out split by the core's hash of a target and a receipt is not built: the caller of
  `experiment.cases.author` names the purpose. What stands in its place: a family has one purpose, and a cohort
  never serves a candidate whose writer cut it.
- The job does not close a campaign whose goal is met or changed (G149), asks no stall question, and does not fire
  sooner on a heard candidate (G2): it runs on its period.
- No cut case: a cohort's cases name live source rows. No cut source is built on a read that cannot rewind, and
  none is built at all in this run.
- The keys of the brief's section 2 that no code reads yet are not declared (a key is offered only where code
  reads it): six are declared.
- A person's `experiment.confirm` scores the cases that person's view gives; the verdict keeps the count it was
  scored on (`scored`). The pack's own act reads every case its Grant reaches.
- Nothing is bound with an envelope at a fill: a filler's entry that is held is waited on.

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
