# The work-planning pack (`plan`): notes of its first build and its three mends

## The three numbers (on the builders' machine, while other builds ran)
After the third mend (load 5 to 24):
- `cargo check -p pack-work-planning` after a one-line edit, three runs: 0.46, 0.45, 0.45 s.
- `cargo test -p pack-work-planning` (build and run): 3.9 and 4.1 s after a one-line edit of a pure module, 8.5 s
  after an edit of the body; the 37 doors through the base host run in 2.4 to 3.2 s, the 72 tests of the pure
  parts in under 0.05 s.
- Lines of Rust: 8,528 in the crate. The third mend added 50 and took out 30 lines of code and added 127 and took
  out 34 lines of tests.

After the second mend (load 56 to 104):
- `cargo check -p pack-work-planning` after a one-line edit, three runs: 1.39, 1.03, 0.91 s.
- `cargo test -p pack-work-planning` after a one-line edit (build and run), two runs: 16.5, 15.1 s at a load
  near 100; the 35 doors through the base host run in 3.4 to 12.1 s as the load moves, the 72 tests of the pure
  parts in under 0.05 s (`tools/test_change.py`: 107 passed, 0 failed, 0 ignored; run 5.6 s, 5.9 s in all at a
  load of 39).
- Lines of Rust: 8,415 in the crate. The second mend added 124 and took out 67 lines of code (the body, the
  forms, the declaration, the names) and added 262 and took out 91 lines of tests.

After the first mend (load 22 to 42): check 0.81 to 6.76 s; tests 6.23 to 7.79 s; 8,187 lines (the mend added 553
and took out 198 lines of code, 622 and 115 of tests; the second ports run brought 657).
At the first build (load 6 to 28): check 0.43 to 0.55 s; tests 2.73 to 3.23 s; 6,668 lines, 1,856 of them tests.
About 2,060 lines of the code are the pure modules ported before the build (`PORTED.md`), about 360 the two
modules of the first ports run (`src/compose.rs`, most of `src/market.rs`).

## The gate, sentence by sentence (the brief's section 6)

PASSED stands only where a test through the base host proves the sentence as it is worded.

| # | Sentence | State | Test, or the need |
|---|---|---|---|
| 1 | A cut of a goal into five tasks is applied through `tasks.create`, each waiting on what the plan says; a ring or a missing key is refused and writes nothing | PASSED | `gate::a_cut_of_a_goal_into_five_tasks_is_applied_through_tasks_create_each_waiting_on_what_the_plan_says_and_a_ring_or_a_missing_key_is_refused_and_writes_nothing` (the real tasks pack; across the two refused cuts every stored row but the Gate's own record of the calls is compared key for key and byte for byte) |
| 2 | The process is stopped in the middle of an apply and after the first spawn of a launch; after a close, a reopen and a tick the acts sent again make the rest | PART | A STOP INSIDE ONE ACT: `gate::an_apply_and_a_launch_closed_while_the_one_act_is_half_done_go_on_after_a_reopen_and_a_tick_and_make_only_the_rest` (an agent's apply waits for the Owner at each task and its launch at each child; the vault is closed with two of three tasks made, and again with one of two children started; after the reopen and a tick each act goes on and makes only the rest, and the same acts sent again make nothing). Beside it `gate::an_apply_whose_first_two_tasks_stand_and_a_launch_stopped_after_its_first_spawn_make_only_the_rest_when_sent_again_after_a_close_a_reopen_and_a_tick` (a launch refused at its second spawn). Missing: the real `dispatch.spawn` (a fixture: the pack `agent-dispatch` is not in the tree) |
| 3 | A launch of three children on a line with room for two is refused whole by the hold, with the numbers; after the cap is raised it goes; the children draw from the one hold and the rest comes back | NOT PASSED | G55, BOTH halves. A launch takes no hold: a nested paid call's money is the callee's, and a hold of the launch's own is settled as spent when the launch lands, beside every child's own charge. The pack has NO cap of its own: its forecast is a quote and stops no launch (`reading::a_launch_whose_forecast_is_above_what_the_cut_asked_for_the_plan_is_not_refused_by_the_pack_and_starts_every_child`). What it proves beside that: no charge at the launch (`reading::a_launch_of_two_children_takes_no_hold_and_charges_nothing_and_leaves_the_lines_whole_room_to_calls_paid_after_it`) |
| 4 | Children that spend past the forecast take a further hold; at the cap the tries park and wake | NOT PASSED | G55 |
| 5a | A launch above `plan.wide_above` under full access meets the model's check: "sure" lets it go, "unsure" asks | NOT PASSED | G90 (a check-in class of the pack's own). The launch is MARKED wide (its row, its answer, the forecast; the key counts runs) and nothing more; "lets it go with no person" also needs PLAN-N1 |
| 5b | A Member's write of `plan.wide_above` is refused and the Owner's lands | PASSED | `gate::a_members_write_of_plan_wide_above_is_refused_and_the_owners_lands_and_a_launch_above_it_is_marked_wide` |
| 6 | A vote by three members gives three ballots, one count and one pick; the losers' results are archived and still read | PASSED | `gate::a_vote_by_three_members_gives_three_ballots_one_count_and_one_pick_and_the_losers_submissions_are_archived_and_still_read` (each result's words stand in its one submission record and in no other table; the pick is the task's result, which names the submission) |
| 7 | A market's referee is fixed before any member is spawned; a score that does not come from that referee's own run does not count; an override is logged beside it and the award does not move; a member whose share is spent is refused and nothing is written | PART | `gate::a_markets_referee_is_fixed_at_the_start_a_score_no_sealed_run_of_that_referee_proves_does_not_count_and_an_override_is_logged_and_moves_no_award`. Proved: the referee is fixed in the team's row at its start by the proved caller and is not changed after; a verdict under another digest, on another member's candidate, or with numbers no sealed run proves does not count and writes nothing; an override is logged and moves no award. Missing: "before any member is spawned" as an order (the spawn is `agent-dispatch`'s); a verdict that COUNTS (nothing hands a body what the referee's sealed run proved: PLAN-N4, G76), so "a member whose share is spent is refused" cannot be shown: the share's limit is the ported fold `spend_share`, proved in the pure tests only |
| 8 | A second reader with no Grant at the project gets no plan, launch, team or ballot from any read of the pack | PASSED | `gate::a_second_reader_with_no_grant_at_the_project_gets_no_plan_launch_team_or_ballot_from_any_read_of_the_pack` (two sibling projects in one world; where the reader holds the read every read answers "no such"; at the project and at the world around both the Gate answers `grant.missing_power`; a member of the project reads them all). The launch's children are a fixture's |
| 9 | Erasing the goal's task or project erases the plan and its launch rows; erasing a task erases its team with its ballots. The declaration has no verb that leaves the Store, and the pack mints no project and gives no Grant | PASSED | `gate::erasing_the_goals_task_erases_the_plan_and_its_launch_rows_and_erasing_a_task_erases_its_team_with_its_ballots`; the project's half, with the launch's rows standing at the real project before its erase, in `owed::a_plan_cut_at_a_project_is_read_from_the_world_around_it_applied_only_at_its_own_place_and_erased_with_the_project_with_its_launch_rows`; the last clause, read from the declaration, in `tests::the_declaration_has_no_verb_that_leaves_the_store_and_calls_nothing_that_mints_a_project_or_gives_a_grant` |

Beside the gate: `owed::an_agents_plan_is_stored_only_after_the_owners_yes_and_its_apply_and_launch_make_each_task_and_child_once_and_every_ask_below_them_names_the_rows_it_is_made_from`
(plan mode; a held `tasks.create` names the plan's row, a held `dispatch.spawn` the plan's and the task's),
`owed::after_a_close_a_reopen_and_a_tick_a_plan_reads_the_same_and_holds_the_same_rows`,
`owed::the_owners_erase_of_a_plan_leaves_no_word_of_it_in_any_stored_row_with_the_packs_body_switched_off`,
the forms sent to other packs byte for byte, the saved workflow, the shapes, the withdraw and the keys' bounds; and
`reading::*`, one test for each line of the two readings that was mended (below).

## The third mend: what the reading of the second mend changed

- NO FORECAST OF THE PACK STOPS A LAUNCH. The second mend refused a launch whose forecast was above what the cut
  asked (`plan.forecast_over_cap`). That was a second cap, against the brief's section 3 (the forecast "is a quote
  and not a second cap"; "nothing but the cap of its line stops a launch"), and it bounded how many children a
  plan had, not what they spend (the forecast is a fixed prior for each run). The refusal and its word are gone.
  `CutArgs::budget_ask` stays a field of the cut, read back with the plan, and stops nothing. The line's cap is
  the core's, a hold the children draw from: G55, so the gate's sentence 3 stays NOT PASSED in both halves.
  `reading::a_launch_whose_forecast_is_above_what_the_cut_asked_for_the_plan_is_not_refused_by_the_pack_and_starts_every_child`
  (run red before the change: the launch was refused).
- A TEAM'S PICK NEVER DISAGREES WITH ITS TASK'S RESULT. A nested `tasks.finish` lands by itself, before the rows
  of the record that nests it. The record finished the task first and drafted its own rows after: when those
  were refused (a loser's submission the Owner had erased refused its archive), the task stood done with a result
  that named one submission, and no pick; a second record that named another member found the task done, skipped
  the finish and wrote a pick against the result. The same split followed a task its lead had finished in other
  words. Three changes: (1) the record reads the task's result first, and a task that is done takes only the pick
  whose submission its result names, else `plan.pick_not_the_tasks_result` and nothing is written (a task
  finished in other words names no submission and takes no pick); (2) the record's own rows are drafted BEFORE
  the finish it nests, so what Memory refuses of them is refused before the task is finished; what is left of
  the window is the commit of the record's own batch, which (1) covers; (3) a loser's record that is not shown
  any more (erased, archived before) is left as it is, where it refused every record of that team before. The
  result's words are one function, `result_of_a_pick`, and the head read of `tasks.get` reaches the result's
  words. Doors, both run red before the change:
  `reading::a_record_whose_pick_the_done_tasks_result_does_not_name_is_refused_and_writes_nothing_and_the_pick_the_result_names_is_written`
  and `reading::a_record_made_after_a_losers_submission_was_erased_writes_the_pick_the_tasks_result_names_and_no_later_record_moves_it`
  (before: the first record was refused after its finish had landed, and the second wrote the other member's
  pick). After change (2) no door can refuse a record's batch after its nested finish, so the first door reaches
  the same state by the lead's own `tasks.finish`.
- WHY `plan.launch` AND `plan.workflow.run` DECLARE NO MONEY, against the brief's section 2 (both list money
  leaving, a quote and a payer). The core settles a quote's hold as spent when the act that carries it lands,
  and refuses a loss that names no quote. A launch reaches only its own rows: a declared launch was charged its
  whole quote at its own commit, and each child's paid call was charged again. So the declaration is a GAP
  against section 2, forced by the core as it stands, until one hold for a root of work that the children draw
  from (G55); the order for every pack is that a nested paid call's money is the callee's. The unit test
  `tests::the_declaration_has_no_verb_that_leaves_the_store_and_calls_nothing_that_mints_a_project_or_gives_a_grant`
  records the gap in its comment and is no promise that a launch stays free of a declaration.
- ONE OVERRIDER'S LOG HAS A CEILING: `ceilings::OVERRIDES` (1,024 overrides of one overrider on one market;
  the next is refused, the ceiling named). No door proves it: it takes over a thousand calls through the base host.
- The door of a stop inside one act asserts that each act sent again is DONE (at once, or applied after the
  Owner's yes with nothing refused on the way): a refused act left every count unchanged too. The test of a
  launch that takes no hold is named for what it proves
  (`reading::a_launch_of_two_children_takes_no_hold_and_charges_nothing_and_leaves_the_lines_whole_room_to_calls_paid_after_it`):
  the two paid calls after the launch are the test's own.
- NOT DONE, the reading's line on a launch whose opener can no longer act (an Owner may continue it): a child's
  id is made from its asker, and a spawn lands by itself before the launch's row that names it. An Owner who
  continues a launch in that window would start the same task's child a second time under his own id, and the
  children spend. It needs the child's id made from the plan alone on the side of `agent-dispatch` (or a read of
  the children a plan's opener started), not a few lines here.
- Still as the second mend left them: a market's close writes no task result; `dispatch.spawn` is a fixture.

## The second mend: what the reading of the first mend changed

- A LAUNCH DECLARES NO MONEY (the reading's first new line, and the order's ruling for every pack: a nested paid
  call's money is the callee's). The first mend declared a loss, a quote and a payer on `plan.launch`. The launch
  reaches only its own rows, so the Gate settled that hold as spent in the launch's own commit, and each child's
  paid call was charged again, at every re-launch. Now `plan.launch` and `plan.workflow.run` declare no loss, no
  quote and no payer; a frame that carries an amount or a payer is refused by the core; `WorkflowRunArgs` lost
  `payer` and `quote`. Each child's paid call carries its own quote and line and is judged where it is made.
  Proved: `reading::a_launch_of_two_children_takes_no_hold_and_charges_nothing_and_leaves_the_lines_whole_room_to_calls_paid_after_it`
  (a line with room for exactly two paid calls: both go after the launch; the launch and the launch sent again
  charge nothing). The paid calls in that test are a paid verb of the tests' fixture, called by the test: the
  real ones are model calls below a child's run, which is the pack `agent-dispatch`'s.
- (The second mend also made what the cut asked a cap of the pack's own, `plan.forecast_over_cap`: the third mend
  took it out, above.)
- `plan.launch.open` IS REFUSED OUTSIDE A LAUNCH (the reading's third new line; chosen: refuse, not fold, so
  that the launch's own row still lands before any child). The body asks the core which pack's body called
  (`calling_pack`): only `plan.launch` calls the verb, with its own plan. Called through the door by a holder of
  its power it answers `plan.not_inside_a_launch` and writes nothing
  (`reading::the_launchs_own_row_is_written_only_inside_a_launch_and_its_verb_called_by_itself_is_refused_and_writes_nothing`).
- WHO LAUNCHES OR WITHDRAWS A PLAN is the Gate's to judge (the verb's power at the plan's place), no longer the
  cut's author by a comparison of actor ids. The apply stays the author's (`plan.not_the_planner`: a task's id is
  made from its maker). A launch stays with the one who opened it (`plan.not_the_launcher`: a child's id is made
  from its asker). `reading::another_lead_launches_and_withdraws_a_plan_and_the_launch_stays_with_the_one_who_opened_it_and_the_apply_with_the_one_who_cut_it`.
  Still open (G76): two agents on one seat holder read as one actor.
- A TEAM'S PICK IS ITS TASK'S RESULT, through the tasks pack's own `tasks.finish`, nested by the lead's record:
  the tasks pack's holder rule judges the lead, so a lead who does not hold the task's try is refused
  (`tasks.not_holder`) and no pick is written. The result NAMES the picked submission (its ballot and its member)
  and copies none of its words: `tasks.finish` takes no source, so a copy would stay after an erase of the
  submission alone. A task that already reads as done keeps its result, and takes only the pick that result
  names (the third mend, above); a picked member who handed in nothing leaves no result to name. A market's close writes no result (not built).
  `reading::a_leads_pick_is_written_as_the_tasks_result_naming_the_picked_submission_and_a_lead_who_does_not_hold_the_task_is_refused_and_writes_no_pick`.
- EVERY OVERRIDE of a market is kept: its row is keyed by its act, so a lead's second override stands beside the
  first (`reading::a_leads_second_override_of_a_market_is_logged_beside_the_first`).
- THE FROZEN CUT at a launch: another need, a cut that froze none, models and a team's shape are refused
  (`plan.launch_not_as_reviewed`, one door for each case); the budget the cut asked stops nothing (the third mend, above).
  Since 24 Dec 2026 that is so of models and a shape chosen for the plan as a whole: what a cut chose for one task is
  started ("How it is built", below).

## The first mend: what a second reader's 39 lines changed

- WHO MAY. The role presets give an admin and a member the reads and nothing else. The cut, the launch and the
  team are a project's lead's; no role of the core's names a project's lead, so the Owner's Grant names those verbs
  (need PLAN-N3). A lead's powers stand on the Grant that carries the role of a member (until 22 Dec 2026 a Grant
  with powers and no role was held at every write; now its reversible work goes with no ask as well).
- A TEAM is bound to its lead's slot: its id is made from the task and the proved lead. The same start again
  answers the team that stands; other terms are refused (`plan.team_terms_changed`); a lead's run named by the
  caller is refused (`plan.lead_run_not_proved`), because no act proves the run it belongs to (G76); a start
  from a place around the task's is refused (`plan.not_at_the_tasks_place`).
- A MARKET. Every submission is a candidate of its own (the old market kept each one). A verdict names its exact
  candidate and the referee's sealed run; its score and its charge are read from what that run proved, and since
  nothing hands a body that proof, every verdict is refused (`plan.verdict_not_proved`) and the caller's numbers
  are never taken. A submission that states a harness or a model is refused (`plan.provenance_not_proved`: the old
  fix 10660 reads them from the seat's own rows). The market CLOSES: the lead's record that names nobody writes
  one settled row; after it a submission, a verdict and an override are refused; only the close ends in the word
  `plan.finished` (a verdict in `plan.verdict_recorded`, an override in `plan.override_logged`).
- THE LAUNCH writes its own row before a child starts (`plan.launch.open`, an act of its own that the launch
  nests), has one id for a plan, and starts a child only when its task waits on nothing without a result (the
  tasks pack's own `ready`); sent again it starts what became ready and writes a row only for children it
  started. A child whose answer the Gate keeps back is neither told nor written. The launch starts what the cut
  froze: the cut's need; a cut that chose models or a team's shape is refused
  (`plan.launch_not_as_reviewed`; since 24 Dec 2026 only one that chose them for the plan as a whole). (Its money
  declaration of the first mend was taken out by the second.)
- A WORKFLOW'S RUN nests a cut, its apply and its launch, each naming the workflow's row; for an agent's run the
  Gate asks at the run and at the acts below it:
  `reading::an_agents_run_of_a_workflow_waits_for_the_owner_takes_no_hold_and_its_nested_asks_name_the_workflow`.
- THE APPLY adopts a task that stands under the plan's key only when it reads with the cut's fields and names the
  plan among its sources (`plan.task_not_the_plans` otherwise). A cut's line and brief have no size until an Owner
  sets `plan.cut.*` (23 Dec 2026); the tasks pack's own ceilings on them are gone too, so no apply stops half-way.
- THE WORKFLOW. An edit is called at the workflow's own place (`plan.not_at_the_workflows_place`); a run names
  its revision (0 is refused) and starts its first step alone.
- UNDO. `plan.team.vote` and `plan.workflow.save` name no undo.

## How it is built
- A PLAN is one record of Memory's (`plan.plan`), written once at the call's place from the goal's task, the
  project's own row (when it is cut at a project) and the rows the cut names. Its id is made from who cut it and by which act, never from its words. Where it stands is read
  from rows written from it: a mark (`plan.mark`: applied with the tasks' ids, withdrawn) and a launch row for each
  launch (`plan.launch_row`). The rows meet as a set: launched says more than applied, applied more than withdrawn.
- AN APPLY makes the tasks through nested `tasks.create`, blockers first and the smaller key first (the old wave's
  order), each under `caller_key` = the plan's stored id, `/`, the local key: the tasks pack makes the task's id
  from that key, the place and the maker, so an apply sent again meets every task that stands. Each task is written
  from the plan (it goes with the plan's erase) and hangs under the goal with the role the cut names.
- ONLY THE ONE WHO CUT A PLAN applies it, at the plan's own place (`plan.not_the_planner`,
  `plan.not_at_the_plans_place`). The reason: the task's id holds its maker, so a second maker would make every
  task a second time. A launch and a withdraw are for whoever holds the verb's power at the plan's place; a launch
  once opened stays with its opener (`plan.not_the_launcher`). KNOWN LIMIT (G76): for an agent on a seat the proved
  actor is the dispatch pack's own holder, the same for every agent, so two agents cannot be told apart.
- A LAUNCH is the plan's one launch (`Id::of("plan.launch", plan)`). Its rows meet as a set: the row that opens it
  (who, when, the forecast, wide or not), written by the nested `plan.launch.open` (refused outside a launch) before any child starts, and one
  row for each act that started children, listing them. A child is started through nested `dispatch.spawn` under
  `id` = `Id::of("plan.child", plan, local key)`, with `prompt` = the task's row and the need the cut froze, only
  when its task waits on nothing without a result. A child that stands is answered, not started again.
  `narrowing: None` is sent: a child's places, depth and "propose only" wait for G31. A child of a task that the cut
  chose nothing more for is started with `version: None`, byte for byte as before the cut could choose.
- WHAT A CUT CHOSE FOR A TASK (`CutInput::chosen`, `Choices` stays the plan's as a whole) is made ready by
  `plan.launch.open`, before any child starts: each definition is read once and names the chosen model (this is the
  one place that checks it: `dispatch.spawn` takes any model a start names, and a seat other than `loop` runs the
  first of the definition's list whatever the start says, so there only the first can be chosen), each member of a team has a resident
  admitted from that version, and the rows of the teams go into the act that writes the launch's own row, by the body
  of `plan.team.start`. That verb is not called (the pack's own Grant does not name it), so the power to launch covers
  the teams a cut chose, for a lead and for its workers alike, and each member's own calls are judged as any child's.
  The launch's own row keeps the versions, and every child of a chosen model or team starts from them,
  whatever is saved before a later step is ready. A model goes as a change of a named start (`SpawnInput::Fork`,
  `one_shot`, pinned to that version), and so does the one line that tells a member its team's id: its prompt is the
  task's row, which names no team. A member's child has its definition in its id too. The team's lead is the
  launcher, so its pick comes back as the task's result by `plan.team.record`, as any team's.
- WHAT A LAUNCH STARTED is kept in its rows and answered (`Started`: task, definition, version, model, shape, team).
  The version of a plain child is read after all the starts, by a read that may be refused: a launcher who is not
  shown the definition is told none. A row from before this was kept answers its task and its child alone.
- A TEAM is a row written from its task at the task's own place; its id is made from the task and its proved
  lead. A ballot is a row written from the task: a vote for each voter, a submission (its words are a record,
  `plan.submission`; in a team that is no market an earlier one of the same member is archived when a later one
  stands; in a market each is a candidate of its own), one pick; in a market one verdict for each candidate and
  sealed run, an override for each act of an overrider, and one settled row at the close. The count and the award are read
  from the rows.
- NO ROW OF ANOTHER PACK IS READ FOR ITS CONTENT: a goal and a team's task are asked of the tasks pack through
  `tasks.get` (the head of its answer is read: whether a task is ready, and the fields an adopted task was made
  with), a workflow's step of the agent-definitions pack through `agentdef.get` (the answer is not read), and what a
  launch starts through `agentdef.get` (the version and the models) and `agentdef.made_from` (who was admitted as a
  member's version). Of a
  task's own row the body reads two facts through Memory: the place it stands at (a team's start) and the keys of
  its sources (an adopted task names the plan).
- EVERY NESTED WRITE names in `ActInput::binds` the rows its request is made from: the plan for a create and for
  the launch's own row, with the task of each team that this one starts; the plan and the task for a spawn; the workflow for the three nested verbs of a run; the
  task and the picked submission's record for the pick's `tasks.finish`.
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
- From `tasks`, by the lead's ruling: `task_verb/compose.rs` (460): its three bounds are keys that are not set by
  default (`plan.cut.line_bytes_max`, 2,000 there; `plan.cut.brief_bytes_max`, 8,000; `plan.cut.read_first_max`, 16). LEFT: the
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
- One hold for a root of work: the refusal of a launch by that hold, the children's draw from it, its rest coming
  back, the park at the cap (sentence 3 in both halves, sentence 4): G55. A launch takes no hold today.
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
- The harness and the model of a submission (pull request 10660) are NOT taken from the member: a stated one is
  refused, and none is stored, until the seat's own rows are handed to a body (PLAN-N4, G76).
- A market's verdict that counts: its score and the units charged to the member's share are read from what the
  referee's sealed run proved (pull request 10666: machine-signed units), and nothing hands a body that proof
  (PLAN-N4, G76; no hold counts a run's spend for this pack: G55). Until then every verdict is refused. The
  share's limit (`spend_share`) and the award's fold (`close_market`) are called behind that proof and proved in
  the pure tests only.
- A PLANNED market (pull request 10651: the referee's terms carried in the plan's ask, frozen with it and
  recorded at the launch after the lead and before the members): not built. A cut names no referee, so a launch
  refuses a market chosen for a task (`plan.launch_not_as_reviewed`) and its lead starts it with `plan.team.start`.
  A shape, a width and models chosen for the plan as a whole (`Choices`) name no task and no member: refused too.
- A cooperative stop of a workflow's run (pull request 8193): the pack hears no kind. A step with no result
  starts nothing after it, and the results of finished steps stay (they are the tasks pack's rows).
- The six pattern skill files, the team lead's definition and the skill `project-proposal`: the old `skills/`
  folder was not at hand, so no file is shipped; the table that binds the five patterns is (`src/patterns.rs`).
- The keys `plan.result_in_shared_room` and `plan.pattern.line_bytes_max` of the brief: no code of this pack posts
  a result or reads a pattern file's line from a skill row, so neither is declared.
- No test with a second machine.
- A definition's VERSION is not frozen in the cut: a spawn sends `version: None` (the newest the reader is shown),
  or the version its launch was opened with where the cut chose a model or a team.
- A definition that names no seat is not started by a launch beside the real dispatch pack: its spawn asks
  `agentdef.seat_of`, a power that this pack's Grant does not name.
- A market's close writes no result on the task (only the pick of a team that is no market does).
- A workflow's next step started BY ITSELF at a step's end (the first reading's line 7): NOT BUILT, G76. The
  declaration could hear the tasks pack's result rows, but the entry that hears is the pack's OWN act: its spawn's
  asker would be the pack and not the launcher (a child's id and its authority are its asker's), and an agent's
  spawn that waits for the Owner today would start with no ask. `plan.launch` sent again by the launcher starts
  the step that became ready; it holds and charges nothing.
- Two agents on one seat holder are one actor to the apply's and the launch's check (the first reading's line
  31, its last clause): G76.
- A stop of the PROCESS inside an act that is not held (a crash between two inner acts of the Owner's own apply):
  no test can make one without a test door; the door above stops the vault while a held act is half done.
- Not reached in any mend, each a line of the first reading: the planner's ladder fed with admitted seats and
  line terms (22), the shapes read from the admitted skill (23), the learned shapes' real outcomes (24), the
  forecast from settled spend and in the unit of the line that pays (25; `ForecastSeen::unpriced` still counts
  every part), the seed files (33), a solo run's outcome
  (35), the planner's own paid call at `plan.cut` (36), the ported modules no verb calls yet, which stay exported
  (38).

## The names other packs lean on
None leans on this pack. Its verbs, forms, kinds, keys and words are in `src/lib.rs` and `src/forms.rs`.
What it leans on: `tasks.create`, `tasks.get` and `tasks.finish` (the real pack in the doors; their forms stand in
`forms-tasks`), `agentdef.get` with `agentdef.made_from` under its power (the real pack; their forms stand in
`forms-agentdef`) and `dispatch.spawn` (its forms stand in `forms-dispatch`; the real pack in
`tests/plan/launch_as_the_cut_chose.rs`, a fixture in the other tests, marked `NAMES[agent-dispatch]`). Its own Grant names these five
powers and its own `plan.cut`, `plan.apply`, `plan.launch` and `plan.launch.open`, which a workflow's run and a launch
nest. A caller's Grant
needs the nested powers too: a lead who launches holds `dispatch.spawn`, a lead who records a pick `tasks.finish`. A build that holds this pack holds packs
that declare those verbs.

## Points for the lead (the full lines are in the builder's hand-in)
- Two reads were added that the brief does not name (`plan.get`, `plan.team.get`), one kind (`plan.submission`, so
  that a loser's result is archived and still read through this pack) and one (`plan.mark`).
- The brief's group powers are not declared: a power is a verb's own name. A sixteenth verb, `plan.launch.open`,
  is the first half of a launch (its own row), which `plan.launch` nests so that the row lands before a child.
- The tally of a vote waits for every member, and the lead's vote counts when it is cast; the old tally also
  waited for the leader's ballot.
