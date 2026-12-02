# pack-outcome-attribution: notes of the first build (the spine, on the pure modules of the pre-port)

- Lines of Rust in the crate: 4,881, of them 1,310 tests (`tools/check_budget.py`). This run added about 1,370 lines of
  code (`lib.rs`, `forms.rs`, `declaration.rs`, `body/`) and about 580 lines of tests (`src/tests.rs`, two property
  tests in `body/`, `tests/attribution/`) on the 2,204 lines of code of the pre-port (`PORTED.md`).
- `cargo check -p pack-outcome-attribution` after a one-line edit: 0.45 s, 0.44 s, 0.46 s; its tests: 3.8 s, 4.8 s, 3.1 s
  (`tools/crate_seconds.sh`, three runs on the builders' machine under a load near 26). 58 tests: 50 unit, 8 through the
  base host (`tools/test_change.py`: 58 passed, 0 failed, 0 ignored; the name check: 58 new, none missing).
- Outside crates: `serde_json` (the old code's JSON reader; the `load` field of a `skills.load` record is JSON by the
  names page of `skills`), already in the workspace's lock. Dev-dependencies: `proofs-host`, the landed packs `tasks`
  (whose results it hears), `critic-review` and `task-types` (their forms compared byte for byte).

## What the spine does

- THE END OF A TRY IS HEARD (`d.hears = [tasks.result]`; the entry `attribution.heard`, core only, under the pack's own
  Grant). Each result is judged ONCE, in the commit that acknowledges it: a success is a win of what the try rode; a
  failure goes through the rule tier (`rule_tier::rule_answers`, then `split::split_from_answers` with the floor
  `attribution.unclear.under`). The facts the rule tier routes on for a failure (did the agent follow the skill, did
  the skill cover the step) are on the run's record (G15, G61): unsettled, so the tier abstains, and with no model tier
  (G9) the judgment is held UNCLEAR (`shares = [(Unclear, 1000)]`), which changes no number. An erase, delete or archive
  of a result that is told deletes its judgment.
- THE DOER: a failed result is written by the task's owner who failed it, not by the try's holder. `tasks.get` at the
  outcome row's place names the holder (or assignee); the judgment keeps `doer` (the executor its estimate is for)
  apart from `ended_by` (the result's writer), and NEITHER may judge, label or withdraw it (`attribution.doer_judges`;
  as actor or as the one the act is for). Its lineage (a child run it started) is G76.
- `attribution.judge` (Steward) judges by hand, once; `attribution.judge.withdraw` (Admin) deletes it, and every
  estimate is read again without it; `attribution.label` (Admin; the Owner) settles a judgment held unclear (or one a
  person labelled): the label is the whole outcome, the person's act writes it (the answerer is its source,
  `labelled_by`), a label the try's lane does not admit (a changed preference) is refused.
- `attribution.witness` (Steward) makes a run's load of a version (a `skills.load` record of the published form) a
  USE, written from the load; only a witnessed use puts a version among what a judged try rode (a load is not a use,
  a use is not a cause). `attribution.witness.retract` deletes it. A JUDGMENT KEEPS NO VERSION'S ID: the versions a
  try used are joined from the uses at each read, so the erase of a load (with its version) leaves no row of this
  pack that names the version (old FIX 8265's rule for an erased project, kept for a version).
- THE ESTIMATE IS NO ROW. `attribution.reliability` (critic-review's form), the filler of `skills.rank` and
  `attribution.retire.propose` fold, at each read, the judgments THIS reader is shown (`reliability_estimate`:
  the prior `attribution.prior.unvetted`, a win adds one, a failure adds the share that charges the executor (the
  agent) or the version (the skill)). So a judgment the reader may not read counts nothing for him, an erased or
  withdrawn one counts for no one, and no estimate row stays after an erase or is written again at a key an erase
  closed (landing 41). The brief's `attribution.reliability` kind and `attribution.project` are not declared: CHOICE
  `[attr-no-estimate-row]`.
- `attribution.retire.propose` (Admin): under the floor (`attribution.retire.under`, after `attribution.retire.after`
  outcomes, at least 1) ONE `tasks.ask` to the Owners (CHOICE attr-7: the core has no "propose", G64). The old floor's
  "none if one is open" is kept: a row of `attribution.retire`, written from the judgments the question rests on,
  stands for it; the same evidence asks once, new evidence or an erased judgment makes a new key. The pack holds no
  power to archive and archives nothing.
- `attribution.outcomes`: for `task-types`, the runs and their outcomes a caller may read, by type, or for the rows a
  proposal rests on (`not_runs` for any other row).

## The gate (the brief's section 6), sentence by sentence

| # | sentence | state | test (in `tests/attribution/`) |
|---|---|---|---|
| 1 | a correction record heard; one judgment whose shares sum to one; a changed preference changes no estimate | NOT PASSED for the correction lane: waits for correction-record's settlements (its record table is empty), and the core tells no hearer a kind read by the readers of its sources (ATTR-HEAR-DERIVED). PASSED for the lane of a try: the end of a try is heard, one judgment, shares sum to one, an unclear one changes no number; a changed preference is refused as a label of a try | `gate::installed_and_used_with_no_step_by_hand_a_failed_try_is_heard_and_one_judgment_holds_shares_that_sum_to_one`; `gate::after_a_close_and_a_reopen_...` (the refusal) |
| 2 | the doer's own run and a child run it started are refused at judge; the pack's job judges it | PART: the doer is refused at judge, label and withdraw, and the pack's own entry judged it: PASSED. A child run: NOT PASSED, G76 (and G31) | `gate::the_doers_own_run_is_refused_at_judge_and_at_label_and_the_packs_own_entry_judged_it` |
| 3 | after a judged defect, `skills.find` ranks the skill lower for that executor and type, through `skills.rank`; credit to the version used | NOT PASSED: waits for the pack skills (proved against a fixture of its published forms: lower for that executor, unchanged for another, by the version's id). The type of task: L1 (the request names a type by a name). A defect comes from a person's label until G9 and G15 | `skills::after_a_judged_defect_of_a_skill_the_rank_through_skills_rank_puts_that_version_lower_for_that_executor` |
| 4 | after a close and a reopen a tick judges no outcome twice; an unclear judgment has one question; its answer writes the label with the answerer as its source | PART: no outcome judged twice, and the label written by the answerer's act: PASSED. "One question": NOT PASSED, waits for a heard answer of `tasks` (`tasks.settlement` is not heard; READ-VERB line), and an ask from the entry that hears would ask the Owner at every stretch (guide part 9, item 13) | `gate::after_a_close_and_a_reopen_a_tick_judges_no_outcome_twice_and_a_persons_label_settles_the_unclear_judgment` |
| 5 | a reader who may not read an outcome's sources reads no judgment of it; an agent reads only its own lessons | PART: the first half PASSED (no power in the place: refused; the power in another place: nothing shown). Lessons: NOT PASSED, G99 and ATTR-LESSON-SUBJECT | `gate::a_reader_who_may_not_read_an_outcomes_row_reads_no_judgment_of_it` |
| 6 | an erase of a judged source seals the judgment and the estimate is rebuilt without it; a delete of the skill takes its estimate | PART: the erase of the task (the source the judgment is written from) takes the judgment with the body switched off, and the estimate is read again without it: PASSED (the judgment is TAKEN, not kept sealed: it holds ids only). An erase of a result alone, body off: ATTR-PLAIN-SOURCE. A delete of the skill takes its estimate: NOT PASSED, waits for the pack skills (G85); proved against its fixture for the erase of a version's load: the use goes with it (body off), no row of this pack holds the version's id after, and the rank reads it as unused | `gate::an_erase_of_the_judged_outcome_takes_its_judgment_with_the_body_switched_off_and_the_estimate_is_read_again_without_it`; `skills::an_erase_of_a_versions_load_takes_its_use_and_no_row_of_this_pack_names_the_version_after` |
| 7 | a lesson waits; the agent cannot accept it; after an Owner accepts it loads for that agent only | NOT PASSED: G99 and ATTR-LESSON-SUBJECT (`attribution.lesson.propose` and `attribution.lessons` refuse `attribution.not_built`) | none |
| 8 | three like corrections make a pattern: a candidate in `skills`, a proposed style in `persona` | NOT PASSED: waits for correction-record's settlements and for the pack skills; the miner is not built (`patterns`, `substitutions` are ported, pure) | none |
| 9 | money: the judge's question holds below the typed path; owner locked out: a high estimate widens no Grant, under the floor one question to the holders of `skills.archive`, nothing archived | PART: money NOT PASSED, G9 (no model call is made) and MW-1. Under the floor one question, once per evidence, nothing archived, the pack asks no archive power: PASSED against the fixture of skills (the question goes to the Owners: L2) | `skills::under_the_floor_one_question_goes_to_the_owners_and_nothing_is_archived` |

The four every pack owes: installed and used with no step by hand (sentence 1's test); close, reopen, tick, once
(sentence 4's); a second reader who must not see (sentence 5's); an erase with the body switched off (sentence 6's).
The forms neighbours read are compared with the landed packs in `src/tests.rs`
(`the_reliability_forms_are_the_bytes_the_critic_pack_writes_and_reads`, `the_axis_of_a_winner_is_the_bytes_of_the_task_types_axis`,
`the_rank_request_of_skills_decodes_as_the_published_form`).

## The old lines this run stands for

| piece | old (at fc850abbb26) | here |
|---|---|---|
| the declaration and the rows (REWRITE) | skill_attribution/tables.rs 90, mod.rs 203, codec.rs 403; skill_reliability/tables.rs 32, codec.rs 59; verb wire 179 + 43 | `lib.rs`, `forms.rs`, `declaration.rs` (about 630) |
| projection and the sweep (PORT, in part) | skill_attribution/projector.rs 469, sweep.rs 299, decision_receipts.rs 101 | `body/judge.rs` (the entry that hears judges at once; no sweep) |
| the unclear ledger (PORT, in part) | skill_attribution/unclear.rs 490 | `body/judge.rs` (`label`; the ask is not built) |
| reliability: read, floor (PORT, in part) | skill_reliability/read.rs 416, floor.rs (rest), the estimate cells | `body/read.rs`, `body/retire.rs` (estimates folded at the read) |
| the witness of a use (PORT, in part) | skill_attribution/trace.rs 269, callable.rs 197 | `body/witness.rs` (a witnessed load; the run's record is G15) |
| one door per caller (DROP) | verbs/skill_attribution.rs 796 | none: the Gate knows the caller |

## What stays after an erase

Nothing of content: a judgment holds ids (the try, the task, the doer, who ended it, the type), a state and per-mille
shares, never a word of the result and no version's id. A person's erase does not reach a judgment that names them as
doer (the core serves no row that names a person in its body, its c-memory-3 news item 9): it goes with the task. It is written from
the task's entity and goes with the task's erase (proved with the body off). A use is written from its load record and
goes with it; a retire row is written from its judgments and goes with any of them. The result rows themselves are
`tasks`'.

## What is NOT done, and why

- The correction lane (the amendment's split, `amendment`, `edit_cost_charges`, `persistent_failure`): waits for
  correction-record's settlements; when they land it is a job calling `correction.list` (the read verb) or a hearing
  (ATTR-HEAR-DERIVED). The two jobs (`attribution.sweep`, `attribution.mine`) and their keys are declared with that code.
- The model tier of the judge, the fitted floor (`floor_fit`), the judge's money: G9, MW-1.
- An agent's lessons (`attribution.lesson`, `attribution.lesson.propose`, `attribution.lessons`): G99, ATTR-LESSON-SUBJECT.
- The miner and `attribution.propose` (a candidate in `skills`, a style in `persona`): the corrections, and the pack skills.
- Late credit, lineage, contribution checks (`lineage_credit` is ported, pure) and the REWRITE row of
  `task_verb/contribution_pair.rs` (603): the pair's question settles through `tasks`, and no settled ask is heard
  (READ-VERB line); `reaction/outcomes.rs` (645): through `checkin.decide`, G9.
- The prior by a version's origin (`origin_of`): the origin is `skills.get`'s; every estimate starts at the unvetted
  prior until the pack skills lands (`attribution.prior.vetted`, `.human`, `.generated` are declared with that read).

## Names other packs lean on

`NAMES.md` of the job (published by the lead): `attribution.reliability` (critic-review), `attribution.outcomes`
(task-types), the entry `attribution.rank` filling `skills.rank` (skills), `attribution.lessons` (refuses until G99).
