# pack-outcome-attribution: notes of the first build and its mends (the spine, on the pure modules of the pre-port)

## The follow-up run on landing 70 (the landed pack; need BIND-CALLER-VIEW answered)

- `tasks.ask` from `attribution.retire.propose` may be held; its request is made from the judgment rows in `evidence`
  and the `attribution.use` rows that select them. Landing 70 reads a row a body names in `ActInput::binds` through
  the CALLER's view and shows it on the ask (`OpenAskSeen::named`: the key and the version the caller was shown). The
  call now names, beside the question's row (absent at its ask): every `attribution.judgment` row of the evidence and
  every `attribution.use` row of the version asked about whose run is one of those judged tries (by the try's id or its
  task's, as `skills_of_run` selects them). A label or a withdraw of one of them between the ask and the yes: the yes
  runs no question. Nothing named in the frame is owed any more.
- NOT named, and why (no need filed; a reader may judge): a judgment written AFTER the ask (its key is not known at the
  ask; the question's own row, named absent, still holds one question); the `tasks` entity row of a judged try (an
  archive of the task between the ask and the yes takes the judgment out of the evidence; a row of the Memory's entity
  table, not of this pack); the Settings `attribution.retire.under` and `attribution.retire.after` (read at the ask).
- Doors, each run red before the mend: `skills::an_agents_held_propose_shows_its_judgments_and_their_uses_on_the_ask`,
  `skills::a_judgment_labelled_again_between_the_held_ask_and_the_yes_sends_no_question`,
  `skills::a_judgment_withdrawn_between_the_held_ask_and_the_yes_sends_no_question`. An agent's held re-ask after an
  answered ask still asks once with the evidence named
  (`skills::an_agents_held_re_ask_after_a_withdrawn_ask_is_asked_and_not_refused_for_its_named_row`, unchanged, green).
- `core.calling_pack()` (landing 70): these notes name no lack of the calling pack. THE FILLER'S VIEW (below) is a
  limit of whose view the filler of `skills.rank` reads with (the act's actor), which the calling pack does not answer;
  the hearing entry is told by the core, not called by a pack. Nothing built for it.

## The fourth mend (after the fourth reading: its HIGH and MED at retire.rs 86-91, and the LOW at retire.rs 63)

- The question's key holds the call's PLACE (skill, executor, type, place, the answered ask it follows). Its row and
  its ask stand at that place, so a question is found, read with `tasks.get` and asked for ITS place: one question for
  each place, each asked once. Why one per place and not one for all: the question's evidence is the judgments
  inside the call's place, and `tasks.get` gives an ask only at a place that holds the ask's; a facet's question
  counts the facet's tries and is read at the facet. Before, an Owner's propose at a facet inside home read home's
  standing ask (the view shows it to an Owner), was refused it by `tasks.get` at the facet, counted it as gone, and
  sent its question on a key that followed home's ask; home's next question was then held back by the facet's.
- A stored ask is GONE only when `tasks.get` refuses it with tasks' own word `tasks.no_such_task`, the call's place
  holds the place the row (and its ask) stands at, and the caller is an Owner through the door. Every other answer
  that is not settled or withdrawn reads as STANDING: a refusal with another word (tasks' `tasks.row_unreadable`, a
  word of the core), a held read, an answer not at hand, a form that does not decode. No new question on a guess.
- What a person sees while an ask stands unreadable: `attribution.retire.propose` answers `asked: false`, as it does
  while an ask waits, and no new question goes out for that version, executor, type and place. The stored ask itself
  is in `tasks` and is answered, withdrawn or archived there; once `tasks.get` reads it as settled or withdrawn (or
  refuses it `tasks.no_such_task` to an Owner at its place) the next propose asks again. If `tasks`' answer stops
  decoding as `TaskSeenHead`, no new question goes out until this pack reads that form again: one question at most,
  never one more at each propose.
- Tests, run red on the old rule and key first: `skills::the_owners_question_at_home_and_at_a_facet_inside_it_is_asked_once_for_each_place_and_follows_its_own_ask`
  (through the host: home's next question after its ask is withdrawn was not asked) and
  `body::retire::tests::a_stored_ask_is_gone_only_when_tasks_refuses_it_as_no_such_task_and_every_other_answer_stands`
  (the rule on each answer of `tasks.get`; a form that does not decode read as gone). No door of the base host makes
  the real `tasks.get` hold or answer an undecodable form, and a stand-in `tasks` would take the real pack's place in
  the tries, so that half is proved on the rule, not through the host. The archived and erased asks' tests pass
  unchanged at the ask's own place.

## The third mend (after the third reading: 1 HIGH, 1 MED, 3 LOW)

- An ask that is GONE is not one that stands. `tasks.get` gives an archived or erased ask to nobody; before, the
  stored ask it did not give counted as standing, so once the Owner tidied up an answered ask the floor's question
  never went out again. Now, when the caller is an Owner through the door (an answerer of every such ask:
  `core.owners()`, `cx.actor_is_owner`, not `called_by_a_body`) and `tasks.get` does not give the ask, it is gone
  and a new question goes out; for any other caller an ask it cannot read still stands (no second question on a
  guess).
- Each question's key holds the answered ask it follows (none for the first): skill, executor, type, and that ask's
  id. A propose walks from the first key along the answered asks to the key where a question stands or may go. So
  the question's row is ABSENT at every ask, the one form of a named row the Gate on this tree takes from a held
  `tasks.ask`: an agent's held re-ask after a settled or withdrawn ask is no longer refused
  `gate.named_row_not_seen`, and of two held proposes the second yes still runs nothing.
- Owed then, need BIND-CALLER-VIEW: the judgments and uses of the evidence in `ActInput::binds`. Named since the
  follow-up run on landing 70 (above).
- NOT DONE (the minutes): a propose that runs again after its `tasks.ask` was applied (`DoneNotAtHand`) writes
  `ask: None`, and that row stands for good. Since the key chain it is never written over a row that names an ask
  (the key written is absent in the run's view), but no new question goes out at that key after it. (The place of
  the key, named here before, is mended in the fourth mend, above: an Owner IS shown a row of another place.)

## The second mend (after the second reading of the first mend: 1 HIGH, 3 MED, 3 LOW)

- The question's row (`attribution.retire`) holds the ask's id only and is written from NO row; it is read by anyone
  in its place. Before, it was written from the judgments it rested on, so the erase of one judged try erased it and
  closed its key for good (`memory.row_erased`): the floor's question could never be asked again for that version,
  executor and type. The evidence goes into the request alone.
- One question while the stored ask waits; once `tasks.get` reads that ask as settled or withdrawn, a new question
  goes out and the row names the new ask. An ask the caller cannot read still stands.
- `tasks.ask` from `attribution.retire.propose` may be held (an agent's call): its frame names the question's row in
  `ActInput::binds` (absent at the ask), so of two proposes held at once the second yes runs nothing once the first
  one's question stands. (The judgments and uses the request is made from are named since landing 70, above.)
- `tasktype.of` reads its place from its input: its frame names the outcome row's place again, so a judgment carries
  its task's type (proved with the real pack task-types installed).
- The rank clause of sentence 5 left its proof (its assertion could not fail): PART.
- This pack calls no verb of the model hub (`model.generate`, `model.generate.unkept`): the fill turn of
  `model.fill` is not named anywhere, and FOLD-HUB-BOUND-ROW does not reach it.

## The first mend (after the second reading of the first build: 1 HIGH, 8 MED, 5 LOW)

- The reader rule by sources is proved: a member at home who holds `attribution.outcomes` and may not read the task
  (its entity written from a row at another place) is shown nothing of its try by `outcomes`, `reliability` or the
  rank. It held already: the view gives a derived row only to the readers of its sources.
- THE DOER UNKNOWN: a failed try's holder is read with `tasks.get` as the CALLER; when that read gives no answer,
  `attribution.judge`, `attribution.label` and `attribution.judge.withdraw` refuse `attribution.doer_unknown`. The
  fall-back to the result's writer stays only in the entry that hears (the core's alone, under the pack's own Grant).
  Found on the way: the nested frames of `tasks.get` and `tasktype.of` named a place, which the core refuses
  (`pack.input_frame`: a nested verb acts at the call's place), so before this mend no doer and no type was ever read.
- THE WITNESS OF A USE (the brief's PORT row, FIX 3611, 3103, 1877): `attribution.witness` and its retract refuse the
  holder and assignee of the run's task (read as judge reads them) and the writer of every result of the run
  (`attribution.doer_judges`), and `attribution.doer_unknown` when the caller cannot read the run's task.
- ONE RETIRE QUESTION: the row of `attribution.retire` is keyed by skill, executor and type (old
  `skill_reliability/floor.rs` 118-119: "Returns the EXISTING proposal while one is open"), so a second crossing
  while it stands is the same question even when the evidence grows. NOT BUILT: a new question once the stored ask is
  SETTLED (it needs the ask's state read; today the row goes only when a judgment it was written from is erased).
- AN ARCHIVE IS NOT AN ERASE: the entry that hears deletes a judgment only on `Erased`; on `Archived` it stands, and
  the reads (every judgment, and one by key) pass over a judgment whose task the view does not give. Proved with the
  Owner's `memory.archive` and `memory.restore` of a judged try's TASK: a person's label outlives the restore. A
  `tasks.result` row is archived only by its own pack's verbs (`gate.row_of_a_packs_kind`) and `tasks` has none, so the
  heard `Archived` of a result is not reached through the base host.
- THE HELD CALL: `tasks.ask` from `attribution.retire.propose` may be held (it declares a loss) and its request is made
  from the judgment rows in `evidence` (their count is in `what`, and the ask is decided from their estimate). The
  first build's hand-in said it carried no row's content: wrong. `ActInput::binds` does not stand in core-pack-api in
  this tree, so THIS CALL OWES `binds = evidence`; it is set on the frame when the field lands. (Set since landing 70.)
- A SPLIT BY HAND: `LabelArgs` gains `shares` at its END (the first form, ending at `label`, still calls): each label
  of the try's lane once, above zero, summing to 1,000 (`attribution.shares_not_one`). A split of a lapse (700) and a
  defect (300) moves the executor's estimate by 700 alone; a changed preference share folds into no estimate (a unit
  test on the estimate: no verb writes one in the lane of a try).
- SEALED, NOT TAKEN: sentence 6 says the erase of a judged source SEALS the judgment and the Owner opens it. A derived
  table row (`put_table_row`, a `Draft`) carries no level: the contract lets a body write a Record sealed
  (`put_record` at `level::SEALED`), not a derived row, and nothing keeps a row sealed through its source's erase.
  Today the judgment GOES with its task's erase. Need ATTR-SEAL-ON-ERASE.
- THE FILLER'S VIEW: `shared/names/skills.md` says the filler of `skills.rank` runs at the caller's place "with the
  filler's own view and Settings". The rank scores for the act's actor over the judgments that view gives; the order
  of versions may then reflect a judgment of the actor's own try whose task the actor may not read. A limit, written
  here; no rule is invented for it.
- DECLARED WHAT IS BUILT: `attribution.lesson.propose` and `attribution.lessons` left the declaration and the presets
  (they always refused `attribution.not_built`); they come with a claim held at birth about an agent (G99). Withdraw's
  undo is Unstated (a judge after a withdraw writes the rule tier's judgment, not the withdrawn label).
- UNWIRED PURE MODULES (named, not removed: the lanes that use them are not built): `amendment`, `edit_cost_charges`,
  `floor_fit`, `lineage_credit`, `patterns`, `persistent_failure`, `substitutions`, `lessons` (about 1,700 lines), and
  `DefaultBranch::Proceed` in `body/retire.rs`.
- The entry that hears reads the use table once per act; `attribution.judge` takes the state of the judgment it built.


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
  of a result that is told deletes its judgment; an archive keeps it (the first mend, above).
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
  stands for it, keyed by skill, executor and type: one question while it stands (the first mend, above). The pack holds no
  power to archive and archives nothing.
- `attribution.outcomes`: for `task-types`, the runs and their outcomes a caller may read, by type, or for the rows a
  proposal rests on (`not_runs` for any other row).

## The gate (the brief's section 6), sentence by sentence

| # | sentence | state | test (in `tests/attribution/`) |
|---|---|---|---|
| 1 | a correction record heard; one judgment whose shares sum to one; a changed preference changes no estimate | NOT PASSED for the correction lane: waits for correction-record's settlements, and the core tells no hearer a kind read by the readers of its sources (ATTR-HEAR-DERIVED). PART for the lane of a try: the end of a try is heard, one judgment (held unclear: the rule tier abstains, G15, G9); a split labelled by hand with two shares sums to one and moves the executor's estimate only by the share that charges him; a changed preference is refused in this lane, and a share of it folds into no estimate (a unit test on the estimate, not through the host: no verb writes one in this lane) | `gate::installed_and_used_with_no_step_by_hand_a_failed_try_is_heard_and_one_judgment_holds_shares_that_sum_to_one`; `gate::a_split_labelled_by_hand_moves_the_executors_estimate_only_by_the_share_that_charges_the_agent`; `body::read::tests::a_changed_preference_share_moves_no_estimate_and_a_lapse_share_moves_the_agents_alone` |
| 2 | the doer's own run and a child run it started are refused at judge; the pack's job judges it | PART: the doer is refused at judge, label and withdraw, the pack's own entry judged it, and a caller who cannot read a failed try's holder is refused `attribution.doer_unknown`: PASSED. A child run: NOT PASSED, G76 (and G31) | `gate::the_doers_own_run_is_refused_at_judge_and_at_label_and_the_packs_own_entry_judged_it`; `gate::a_judge_whose_caller_may_not_read_the_holder_of_a_failed_try_is_refused_as_the_doer_unknown`; `skills::the_doer_of_a_run_neither_witnesses_nor_retracts_a_use_of_it` |
| 3 | after a judged defect, `skills.find` ranks the skill lower for that executor and type, through `skills.rank`; credit to the version used | NOT PASSED through the real pack (it landed; moving this test to its `skills.find` is the next run's): proved against a fixture of its published forms: lower for that executor, unchanged for another, by the version's id). The type of task: L1 (the request names a type by a name). A defect comes from a person's label until G9 and G15 | `skills::after_a_judged_defect_of_a_skill_the_rank_through_skills_rank_puts_that_version_lower_for_that_executor` |
| 4 | after a close and a reopen a tick judges no outcome twice; an unclear judgment has one question; its answer writes the label with the answerer as its source | PART: no outcome judged twice, and the label written by the answerer's act: PASSED. "One question": NOT PASSED, waits for a heard answer of `tasks` (`tasks.settlement` is not heard; READ-VERB line), and an ask from the entry that hears would ask the Owner at every stretch (guide part 9, item 13) | `gate::after_a_close_and_a_reopen_a_tick_judges_no_outcome_twice_and_a_persons_label_settles_the_unclear_judgment` |
| 5 | a reader who may not read an outcome's sources reads no judgment of it; an agent reads only its own lessons | PART: the first half PASSED for `outcomes` and `reliability` (a member at home holding the read who may not read the task is shown nothing; no power in the place: refused; the power in another place: nothing). The rank clause: PART, not proved (the rank scores for its caller; it is to be called as the doer through the real `skills.find` with a view that does not give the task). Lessons: NOT PASSED, G99 and ATTR-LESSON-SUBJECT | `gate::a_home_member_who_holds_the_read_and_may_not_read_the_task_is_shown_nothing_of_its_try`; `gate::a_reader_who_may_not_read_an_outcomes_row_reads_no_judgment_of_it` |
| 6 | an erase of a judged source seals the judgment and the estimate is rebuilt without it; a delete of the skill takes its estimate | PART: the erase of the task takes the judgment with the body switched off and the estimate is read again without it; the judgment is TAKEN, not SEALED for the Owner to open: NOT PASSED on "seals", ATTR-SEAL-ON-ERASE. An erase of a result alone, body off: ATTR-PLAIN-SOURCE. The erase of a version's load takes its use (body off; against the fixture). A delete of the skill: G85. An archive of the task keeps the judgment and a person's label outlives the restore | `gate::an_erase_of_the_judged_outcome_takes_its_judgment_with_the_body_switched_off_and_the_estimate_is_read_again_without_it`; `gate::an_archive_of_a_judged_try_keeps_its_judgment_and_a_persons_label_outlives_the_restore`; `skills::an_erase_of_a_versions_load_takes_its_use_and_no_row_of_this_pack_names_the_version_after` |
| 7 | a lesson waits; the agent cannot accept it; after an Owner accepts it loads for that agent only | NOT PASSED: G99 and ATTR-LESSON-SUBJECT (the lesson's verbs are not declared until then) | none |
| 8 | three like corrections make a pattern: a candidate in `skills`, a proposed style in `persona` | NOT PASSED: waits for correction-record's settlements and for the pack skills; the miner is not built (`patterns`, `substitutions` are ported, pure) | none |
| 9 | money: the judge's question holds below the typed path; owner locked out: a high estimate widens no Grant, under the floor one question to the holders of `skills.archive`, nothing archived | PART: money NOT PASSED, G9 and MW-1. Under the floor ONE question through `tasks.ask` (one while it stands, even as the evidence grows; a new one once it is settled or withdrawn, for the Owner and for an agent's held re-ask; a new one for the Owner once the answered ask is archived or erased, and only on tasks' `tasks.no_such_task` at a place that holds the ask's: any other answer stands; one question for each place, each asked once; still askable after the erase of a judged try; of two held proposes one question), and the REAL version of the landed pack skills stays in use; the pack asks no archive power: PASSED. "To the holders of `skills.archive`": NOT PASSED, the question goes to the Owners (`core.owners()`): a body is told no holder of a power (G64). A judgment or use labelled again or withdrawn between a held ask and its yes runs no question, and the ask shows the rows it names: PASSED (landing 70) | `skills_real::under_the_floor_one_question_goes_out_and_the_real_version_stays_in_use`; `skills::under_the_floor_one_question_goes_to_the_owners_and_nothing_is_archived`; `skills::an_erase_of_one_judged_try_leaves_the_question_of_that_version_askable`; `skills::after_the_stored_ask_is_withdrawn_a_new_propose_asks_a_new_question`; `skills::of_two_held_proposes_the_second_yes_runs_nothing_once_the_first_ones_question_stands`; `skills::an_agents_held_propose_shows_its_judgments_and_their_uses_on_the_ask`; `skills::a_judgment_labelled_again_between_the_held_ask_and_the_yes_sends_no_question`; `skills::a_judgment_withdrawn_between_the_held_ask_and_the_yes_sends_no_question`; `skills::an_agents_held_re_ask_after_a_withdrawn_ask_is_asked_and_not_refused_for_its_named_row`; `skills::after_the_stored_ask_is_withdrawn_and_archived_the_owners_propose_asks_again`; `skills::after_the_stored_ask_is_withdrawn_and_erased_the_owners_propose_asks_again`; `skills::the_owners_question_at_home_and_at_a_facet_inside_it_is_asked_once_for_each_place_and_follows_its_own_ask`; `body::retire::tests::a_stored_ask_is_gone_only_when_tasks_refuses_it_as_no_such_task_and_every_other_answer_stands` |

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
goes with it. A question's row holds an ask's id only and is written from no row: it stays after an erase of a
judged try (so the question can be asked again), and names nothing of the evidence. Its key holds the id of the
answered ask it follows, and nothing else of a person. The result rows themselves are
`tasks`'.

## What is NOT done, and why

- The two LOW lines of the second reading: the doer of a try read as the holder of THAT try (judge.rs, `doers_read`
  reads the holder now); the witness's scan of `tasks.result` bound to the load's place (witness.rs). Also its LOW:
  a use witnessed while the try runs is refused `attribution.doer_unknown` until the try ends (fails closed).
- The binds of the judgments and uses of a held question: named since landing 70 (BIND-CALLER-VIEW answered).
- The third reading's LOWs: `DoneNotAtHand` writes `ask: None` (a row that stands for good); the second reading's LOWs
  at judge.rs 203 and witness.rs 50-56 (above). (The key's place is mended in the fourth mend.) The fourth reading's
  LOW at retire.rs 91 (no test that a caller who is not an Owner still sees an archived ask stand) was not in this run.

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
