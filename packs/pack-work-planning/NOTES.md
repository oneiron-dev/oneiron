# The work-planning pack (`plan`): notes of its first build

## The three numbers (on the builders' machine, while other builds ran: load 6 to 28)
- `cargo check -p pack-work-planning` after a one-line edit, three sets of three runs: 0.43, 0.45, 0.51 s; 1.30,
  0.46, 0.52 s; after the merge of the ported modules 1.65, 0.55, 0.55 s.
- `cargo test -p pack-work-planning` after a one-line edit (build and run): 2.73, 2.78, 2.81 s (an earlier set:
  3.07, 3.16, 3.23 s); the 15 doors through the base host run in 1.2 to 2.4 s, the 58 tests of the pure parts in
  under 0.01 s (`tools/test_change.py`: 73 passed, 0 failed, 0 ignored in 2.1 s).
- Lines of Rust: 6,668, of them 1,856 tests (`tools/check_budget.py`): 4,812 of code. About 2,060 of the code are
  the pure modules ported before this build (`PORTED.md`), about 360 the two modules of the ports run that worked
  beside it (`src/compose.rs`, most of `src/market.rs`), and about 2,390 this build's (the body 1,120, the forms
  660, the declaration and the names 395, its pure modules 215), with about 1,070 lines of its tests.

## The gate, sentence by sentence (the brief's section 6)

| # | Sentence | State | Test, or the need |
|---|---|---|---|
| 1 | A cut of a goal into five tasks is applied through `tasks.create`, each waiting on what the plan says; a ring or a missing key is refused and writes nothing | PASSED | `gate::a_cut_of_a_goal_into_five_tasks_is_applied_through_tasks_create_each_waiting_on_what_the_plan_says_and_a_ring_or_a_missing_key_is_refused_and_writes_nothing` (the real tasks pack; the stored task rows are counted) |
| 2 | The process is stopped in the middle of an apply and after the first spawn of a launch; after a close, a reopen and a tick the acts sent again make the rest | PASSED IN PART | `gate::an_apply_whose_first_two_tasks_stand_and_a_launch_stopped_after_its_first_spawn_make_only_the_rest_when_sent_again_after_a_close_a_reopen_and_a_tick`. The stop is made as far as a test can: for the apply, the tasks of two keys stand under the plan's caller keys (what the landed inner acts of a stopped apply leave); for the launch, the second spawn is refused after the first landed. A process stopped INSIDE one act cannot be made from a test without a test door. The launch half runs against a fixture of `dispatch.spawn`: it waits for the pack `agent-dispatch` |
| 3 | A launch of three children on a line with room for two is refused whole by the hold; after the cap is raised it goes; the children draw from the one hold and the rest comes back | NOT PASSED | G55 (one hold for a root of work). `plan.launch` takes no hold and declares no money: a hold nothing draws from would only lock the line. The numbers of the forecast: PLAN-N2 |
| 4 | Children that spend past the forecast take a further hold; at the cap the tries park and wake | NOT PASSED | G55 |
| 5a | A launch above `plan.wide_above` under full access meets the model's check: "sure" lets it go, "unsure" asks | NOT PASSED | G90 (a check-in class of the pack's own). The launch is MARKED wide (the row, the answer, the forecast) and nothing more; "lets it go with no person" also needs PLAN-N1 |
| 5b | A Member's write of `plan.wide_above` is refused and the Owner's lands | PASSED | `gate::a_members_write_of_plan_wide_above_is_refused_and_the_owners_lands_and_a_launch_above_it_is_marked_wide` |
| 6 | A vote by three members gives three ballots, one count and one pick; the losers' results are archived and still read | PASSED | `gate::a_vote_by_three_members_gives_three_ballots_one_count_and_one_pick_and_the_losers_submissions_are_archived_and_still_read` |
| 7 | A market's referee is fixed before any member is spawned; a score that does not come from that referee's own run does not count; an override is logged beside it and the award does not move; a member whose share is spent is refused and nothing is written | PASSED IN PART | `gate::a_markets_referee_is_fixed_at_the_start_a_score_from_anyone_else_does_not_count_an_override_is_logged_beside_it_and_moves_no_award_and_a_member_whose_share_is_spent_is_refused_and_nothing_is_written`. Not proved: "before any member is spawned" as an order (the spawn is `agent-dispatch`'s: waits for that pack), and "the referee's own RUN": the referee is the proved caller's identity and the digest fixed at the start; which run an act belongs to waits for G76 |
| 8 | A second reader with no Grant at the project gets no plan, launch, team or ballot from any read of the pack | PASSED | `gate::a_second_reader_with_no_grant_at_the_project_gets_no_plan_launch_team_or_ballot_from_any_read_of_the_pack` (with the power in another place: "not there"; at the project without it: refused by the Gate) |
| 9 | Erasing the goal's task or project erases the plan and its launch rows; erasing a task erases its team with its ballots. The declaration has no verb that leaves the Store, and the pack mints no project and gives no Grant | PASSED | `gate::erasing_the_goals_task_erases_the_plan_and_its_launch_rows_and_erasing_a_task_erases_its_team_with_its_ballots`; the project's half in `owed::a_plan_cut_at_a_project_is_read_from_the_world_around_it_applied_only_at_its_own_place_and_erased_with_the_project` (a plan cut at a project names the project's own row as a source: without that line the plan stays, tried); the last clause in `tests::the_declaration_has_no_verb_that_leaves_the_store_and_calls_nothing_that_mints_a_project_or_gives_a_grant` |

Beside the gate: `owed::an_agents_plan_is_stored_only_after_the_owners_yes_and_its_apply_makes_each_task_once_and_every_ask_below_it_names_the_plans_row`
(plan mode; it also proves through the base host that a nested call that is held names in `ActInput::binds` the row
its request is made from), `owed::after_a_close_a_reopen_and_a_tick_a_plan_reads_the_same_and_holds_the_same_rows`,
`owed::the_owners_erase_of_a_plan_leaves_no_word_of_it_in_any_stored_row_with_the_packs_body_switched_off`,
`owed::the_request_and_the_answer_of_tasks_create_are_byte_for_byte_those_of_the_tasks_pack`, the saved workflow,
the shapes, the withdraw and the keys' bounds.

## How it is built
- A PLAN is one record of Memory's (`plan.plan`), written once at the call's place from the goal's task, the
  project's own row (when it is cut at a project) and the rows the cut names. Its id is made from who cut it and by which act, never from its words. Where it stands is read
  from rows written from it: a mark (`plan.mark`: applied with the tasks' ids, withdrawn) and a launch row for each
  launch (`plan.launch_row`). The rows meet as a set: launched says more than applied, applied more than withdrawn.
- AN APPLY makes the tasks through nested `tasks.create`, blockers first and the smaller key first (the old wave's
  order), each under `caller_key` = the plan's stored id, `/`, the local key: the tasks pack makes the task's id
  from that key, the place and the maker, so an apply sent again meets every task that stands. Each task is written
  from the plan (it goes with the plan's erase) and hangs under the goal with the role the cut names.
- ONLY THE ONE WHO CUT A PLAN applies, launches or withdraws it, at the plan's own place (`plan.not_the_planner`,
  `plan.not_at_the_plans_place`). The reason: the task's id holds its maker, so a second maker would make every
  task a second time. KNOWN LIMIT (G76): for an agent on a seat the proved actor is the dispatch pack's own holder,
  the same for every agent, so "the one who cut it" cannot tell two agents apart.
- A LAUNCH starts one child for each task that names a definition, through nested `dispatch.spawn` under
  `id` = `Id::of("plan.child", plan, local key)`, with `prompt` = the task's row. A child that stands is answered,
  not started again. `narrowing: None` is sent: a child's places, depth and "propose only" wait for G31.
- A TEAM is a row written from its task; its id is made from its terms (the lead, the shape, the members, the
  referee), so a start on the same terms keeps the first record and other terms name another team. A ballot is a
  row written from the task: a vote for each voter, a submission for each member (its words are a record,
  `plan.submission`; an earlier one of the same member is archived when a later one stands), one pick; in a market one verdict for each act of the referee and an override for each
  overrider. The count and the award are read from the rows.
- NO ROW OF ANOTHER PACK IS READ DIRECTLY: a goal and a team's task are asked of the tasks pack through `tasks.get`,
  a workflow's step of the agent-definitions pack through `agentdef.get`, each under the caller's audience (the
  answer is not read); a task's row is named as a source by its key.
- EVERY NESTED CALL names in `ActInput::binds` the rows its request is made from: the plan for a create; the plan
  and the task for a spawn; the workflow for the three nested verbs of a run.
- No row is written with `put_table_row_in_batch` or `put_record_in_batch`: every source of a row stands when the
  row is written (a submission's ballot is written from the task, beside its record, in one batch).
- The pack calls no model: nothing is bound to the hub's fill turn, and need FOLD-HUB-BOUND-ROW does not touch it.

## Old lines (paths in the old repository; AD is `crates/oneiron/src/agent_dispatch/`, TM `crates/oneiron/src/team/`)

| New (lines of code) | Stands for (old lines) | Kept |
|---|---|---|
| `src/cut.rs` (96) | `crates/oneiron/src/wave_orchestration.rs` 398-446, 578-645 of 653 | every check in its order (a task list that is not empty; keys not blank and each once; task by task in key order: itself, unknown, repeated; no ring); Kahn's order with the frontier in key order. New: two ceilings (4,096 tasks, 256 keys waited on), no policy |
| `src/body/plan.rs` (257) | `wave_orchestration.rs` (the apply, 653), `task_verb/wave_port.rs` (1,241), `task_verb/fanout_batch.rs` (381), plan mode: `note/plan_doc.rs` (682), `note/plan_doc/settlement.rs` (129), `note/plan_markup.rs` (222) | nothing is written before the cut is whole; an apply sent again makes no duplicate task; a changed text is another plan. NOT carried: the review row, the verdict's own decision, a span's anchor in the plan's text (comments are another pack's threads) |
| `src/body/launch.rs` (89), with `src/forecast.rs`, `src/spend.rs` | AD `planner_live/intent.rs` (791), `intent/` (915), `team_launch.rs` (508), `team_launch/` (111), `launch.rs` (620), `team_stamp.rs` (64); TM `spawn_intent.rs` (329), `doors/` (260), `run_binding.rs` (285); as cases `task_verb/consult_fanout_admission.rs` (799), `consult_fanout_types.rs` (125), `fanout_check.rs` (54) | the counts and the expected spend are stated before anything is made; the threshold only marks; the same launch sent again starts nothing twice. The reserved intent and the table of held launches go: the Gate holds the act |
| `src/body/team.rs` (365), `src/market.rs` (225, most of it by the ports run) | TM `run.rs` (374), `ballot.rs` (104), `receipt.rs` (721), `owner_outcome.rs` (294), `market.rs` (509) | a start names a shape of a team and members each once; a referee only for a market, fixed at the start; a vote in a vote team from a member or the lead, the voter proved; the tally is complete or unknown; shares are equal parts of the pool beside the bounty, the bounty keeps the remainders, both cut once at the start (a later change of the bounty key moves nothing); the share is the limit of a charge; only the fixed digest scores; ties go to the earlier submission. The charge to a share (`spend_share`) and the award (`close_market`, the best refereed submission) are the folds the ports run brought, called by the body. Ported and not called yet: `referee_scores` (a list of verdicts, all or nothing), `halving_round`, the bounty's close. NOT carried: the islands and the peek price; the receipt of a team's run and an owner's anchored outcome (another pack records outcomes) |
| `src/body/workflow.rs` (160) | AD `workflow.rs` (503), `workflow_record.rs` (637), `crates/oneiron/src/agent_def/workflow.rs` (168), `crates/oneiron-store/src/workflow_definition.rs` (98), `crates/oneiron/src/store/workflow_definition.rs` (61) | a name and at least one step; an edit of exactly the revision read; fork lineage set once; a fork starts as its source; steps run in order. every step is an agent definition that stands (asked of the real pack `agent-definitions` through `agentdef.get`). NOT carried: only the vault's Owner saves (the brief gives the power to the verb) |
| `src/body/shape.rs` (47), `src/patterns.rs` (46) | TM `planner_card_door.rs` (295), `crates/oneiron/src/skill_hub/bootstrap.rs` 100-136 | more models than the bound are refused; a shipped pattern's line is its prior on the types it names |
| `src/estimate_rank.rs` (55) | `crates/oneiron-base/src/learning_ranking.rs` (33), the Beta arm of `learning_estimate.rs`, TM `choice_learning.rs` 157-204 | mean plus bonus over the set's own runs, ties by key. Ported and tested; no verb calls it yet |
| `src/declaration.rs` (144), `src/lib.rs` (247), `src/forms.rs` (646) | TM `tables.rs` (29), `mod.rs` (81), the old wire forms | seven kinds that travel as declared instead of six private side tables |
| the eleven modules of `PORTED.md` (about 2,060) | AD `planner.rs` (928) and `planner/` (279), `spend_calibration.rs` (413), `fanout_statement.rs` (312), `planner_live/learning.rs` (253), `planner_live/width_outcomes.rs` (120); TM `team_shape.rs` (132), `stack.rs` (81), `payoff.rs` (341), `observations.rs` (202), `spawn_need.rs` (252), `pattern.rs` (331) | see `PORTED.md`. Called by this build: `planner` (`top_shapes`, `planned_rung`), `spawn_need`, `learned_rates`, `pattern_binding`, `team_shape`, `team_observations` (`tally_choices`), `forecast` (`state_forecast`), `spend`. Not called yet: `payoff`, `width_outcomes`, `stack`, the planner's `plan_spawn` |

The brief counts 27,012 old lines for this pack, 13,490 of them dropped by design (the spend, the workflow's pump,
the held launches).

The modules ported before this build were not read by anyone. Where this build calls one, its rule was compared
with the old file: `team_shape` (whole), `tally_choices` (the old `observed_tally`), `shortfall` (the old
`launch.rs` 588-619), `planner_rung_for` and `planned_rung`, `ranked_quotes` with its order, `SpawnNeed::validate`
(the old order of refusals; the new ceiling on the need's text stands before the type's check), and
`works_well_for_prior`: each matches. NOT compared in this build: `state_forecast`'s dollar parts, the folds of
`spend`, `payoff`, `width_outcomes`, `stack`, `learned_rates`' donor rule, `plan_spawn` and the budget's narrowing.

## The old files handed over by other packs
- From `agent-definitions`: `agent_def/workflow.rs` (168): taken, the saved workflow above.
- From `tasks`, by the lead's ruling: `task_verb/compose.rs` (460): its three bounds are keys with today's values
  (`plan.cut.line_bytes_max` 2,000, `plan.cut.brief_bytes_max` 8,000, `plan.cut.read_first_max` 16). LEFT: the
  model's call. The draft's pure parts (`draft_schema`, `draft_input`, `brief_from_draft`, `kept_lines`, `cut`)
  are ported in `src/compose.rs` by the ports run and wait for that call.
- The list "taken by work-planning" in the brief of `tasks`: TAKEN AS CASES: `task_verb/wave_port.rs` (a cut becomes
  tasks through the tasks pack's own verb), `fanout_batch.rs` (the children of one cut are admitted in one fixed
  order), `fanout_check.rs` (the threshold marks the check: `plan.wide_above`), `consult_fanout_admission.rs` and
  `consult_fanout_types.rs` (the statement before a fan-out: the forecast). LEFT, dropped by design:
  `fanout_launch.rs`, `fanout_launch/`, `consult_fanout_resume.rs`, `consult_fanout_store.rs`,
  `crates/oneiron/src/context_board/fanout.rs`: a table of held launches with their approvals is a private list of
  asks; the Gate holds the act and replays it by its id.

## What stays after an erase, and why
Nothing of the pack's. A plan's words sit in its record and in the tasks made from it; a submission's words in its
record; a workflow's name in its entity and its revisions in the entity's document. Every plain row (a mark, a
launch, a team, a ballot) is written from a row of Memory and goes with that row's erase; a team's row holds a
referee's rule and digest (references of at most 256 bytes), a ballot the harness and the model: they go the same
way. Proved by a scan of every stored row, with the body switched off. What stays is the core's own: the ids in
the Gate's receipt rows, and the answers the Gate keeps of the pack's writes, which hold ids, counts and states.
AN ERASE OF A PLAN TAKES THE TASKS MADE FROM IT (they are written from it), with what hangs on them.

## What is NOT done, each with its reason
- The hold of a launch, the children's draw, the park at the cap (sentences 3 and 4): G55.
- The check of a wide launch (sentence 5a) and the class `plan.wide_launch`: G90. The typed check of
  `typed-judgments` is not called.
- One yes for an approved plan: an agent's apply of n tasks asks n+1 times today (measured: 4 asks for 3 tasks):
  PLAN-N1.
- The job `plan.fit` and the keys `plan.fit_every`, `plan.shape.explore`: not declared. The fit needs what finished
  launches showed (a success or a failure), which another pack records, and a write of a Setting from a body's own
  act. Nothing is declared that no code reads.
- What the vault learned of a shape (`payoff`, `width_outcomes`, `learned_rates`' donor, `estimate_rank`): the
  modules are ported and tested; `plan.shape` ranks the solo seats and the five shipped shapes at their priors and
  gives no candidate runs of its own, because no outcome of a team is read yet.
- The planner's own model run: the ladder's pick among the top quotes (AD `planner.rs` 772-928) and the brief
  written from one line. The composer's pure parts are in `src/compose.rs` (the ports run: the instruction, the
  schema, the model's input, the brief a draft describes); no verb calls them: the call of a model through the hub
  is not built (a paid call is MW-1; a free one waits for a next run), and the reply is JSON, which this crate
  has no reader for yet (the ports run's line for the lead).
- The live evidence of the planner (AD `planner_live.rs`, `root_plan.rs`, `leader_planner.rs`, `leader_starter.rs`,
  `skill_default.rs`): reads of `skills`, `agent-definitions` and of settled spend, which are names pages or the
  core's. A seat's model list comes from the caller of `plan.shape`.
- The forecast reads no receipt of like work: every run is stated at the labelled prior (8,000 units). The fold of
  a calibration is ported (`spend`) and not fed. The line's cap and what is left come from the caller: PLAN-N2.
- A market's other modes: the halving round and the bounty's close are ported as folds (`src/market.rs`, by the
  ports run) and not wired into a verb (a round needs a row that says it was run, a verdict a "passed" mark, and
  the terms a mode); the islands and the peek are not ported.
- The harness and the model of a submission are the member's own statement: the intent of pull request 10660 (read
  them from the seat's own receipt) waits for G76.
- The units a verdict charges to a member's share are the referee's own statement (the proved referee, the fixed
  digest): a measure signed by the machine that ran the referee (pull request 10666) is not read, because no act
  names the run it belongs to (G76) and no hold counts a run's spend for this pack (G55).
- A PLANNED market (pull request 10651: the referee's terms carried in the plan's ask, frozen with it and recorded
  at the launch after the lead and before the members) is not built: a plan's choices name a shape, a width and
  models, and a team is started by its lead with `plan.team.start`, where the referee is fixed.
- A cooperative stop of a workflow's run (pull request 8193): the run is the pack `agent-dispatch`'s.
- The six pattern skill files, the team lead's definition and the skill `project-proposal`: the old `skills/`
  folder was not at hand, so no file is shipped; the table that binds the five patterns is (`src/patterns.rs`).
- The keys `plan.result_in_shared_room` and `plan.pattern.line_bytes_max` of the brief: no code of this pack posts
  a result or reads a pattern file's line from a skill row, so neither is declared.
- No test with a second machine.

## The names other packs lean on
None leans on this pack. Its verbs, forms, kinds, keys and words are in `src/lib.rs` and `src/forms.rs`.
What it leans on: `tasks.create` and `tasks.get` (the real pack; the request and the answer are compared byte for
byte in a test), `agentdef.get` (the real pack; its input compared the same way) and `dispatch.spawn` (the names
page of `agent-dispatch`; a fixture in the tests, marked `NAMES[agent-dispatch]`). Its own Grant names these four
powers and its own `plan.cut`, `plan.apply` and `plan.launch`, which a workflow's run nests. A build that holds this pack holds packs that declare those verbs.

## Points for the lead (the full lines are in the builder's hand-in)
- Two reads were added that the brief does not name (`plan.get`, `plan.team.get`), one kind (`plan.submission`, so
  that a loser's result is archived and still read through this pack) and one (`plan.mark`).
- The brief's group powers are not declared: a power is a verb's own name.
- The tally of a vote waits for every member, and the lead's vote counts when it is cast; the old tally also
  waited for the leader's ballot.
