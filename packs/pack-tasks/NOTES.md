# pack-tasks

`cargo check -p pack-tasks` after a one-line edit: 0.44 s, and its tests 7.12 s, by `tools/crate_seconds.sh` in the
seventh run at a load of about 12; `tools/test_change.py`: build 0.2 s and run 2.2 s (71 tests: 36 of the declaration
and the pure parts, 35 through the base host). Lines of Rust: 6,102, of which 3,707 are code and 2,395 tests (the
seventh run added 59 lines of code and 191 of tests: the fill at the task's place, the caller's key on
`tasks.create`, and a fixture hearer of `tasks.report`). Measured on the builders' machine with
`tools/crate_seconds.sh pack-tasks` and `tools/check_budget.py` (sixth run: 0.59 s and 4.48 s). The EIGHTH run, on
the landed pack, added 105 lines of code and 26 taken out (the caller's key on `tasks.ask`; the tracker's moves) and
113 lines of tests; `tools/test_change.py`: build 3.2 s and run 1.3 s at a load of about 16 (73 tests: 36 and 37);
`cargo check -p pack-tasks` after a one-line edit 4.1 s at that load. The NINTH run, on the landed pack (the second reading's 2 MED and 6 LOW: the tracker ends no task, its revise
names the edit it read, the keyed ask by pack and answered first), added 108 lines of code and took out 30, and 131
lines of tests; `tools/test_change.py`: build 1.6 s and run 1.5 s (75 tests: 36 and 39); `cargo check -p pack-tasks`
after a one-line edit 1.35 s, on the builders' machine at a load of about 16. The TENTH run, on the landed pack (the
forms byte for byte as landed, the tracker's edit number in the port's request, the tracker's line-only revise, no end
by the tracker, also by force), added 110 lines of code and took out 103, and 185 lines of tests (66 out);
`tools/test_change.py`: build 4.0 s and run 2.6 s (76 tests: 37 and 39); `cargo check -p pack-tasks` after a one-line
edit 0.95 s; the ten crates that name this one pass unchanged (573 tests), on the builders' machine at a load of
about 9 to 18. The ELEVENTH run, on the landed pack (the tracker's body reaches revise and the reads only; the
children's pick written down as waiting on the Gate), added 12 lines of code and took out 15, and 41 lines of tests
(6 out); `tools/test_change.py`: 76 tests (37 and 39) pass; `cargo check -p pack-tasks` after a one-line edit 3.98 s
while ten other crates built beside it; the ten crates that name this one pass unchanged (573 tests), on the
builders' machine. The TWELFTH run, on the landed pack after the core's pick passed through the Gate, declared the
parent field (1 line of code, 2 of comment) and walked the children of sentence 6 through the base host (67 lines of
tests, 4 out); `tools/test_change.py`: build 1.3 s and run 2.3 s (77 tests: 37 and 40), on the builders' machine.

The tasks pack: a piece of work kept as a promise. One row with a role (task, goal, milestone, habit, check-in,
ask), the facts of who owns it, who it is assigned to and who holds it, its results, and its questions to people. A
task's state is READ from its facts, its results and its reports; it is stored nowhere. Built in eight runs: the first build, then three mend runs, each after a second reader read
it (the readings' lines and what became of each are in those runs' hand-ins), a fifth that tests the board's
half of sentence 5 against the landed board pack, and a sixth that binds an ask to whom it is about and a task to
the rows it is made from, so that each goes with their erase, and a seventh, on the landed pack, for what other packs
asked of it: the tracker's fill at the task's place, a caller's key on `tasks.create`, and `tasks.report` as a kind
others hear, and an eighth, on the landed pack, for a caller's key on `tasks.ask` and the tracker's moves. Every
declared verb runs.

## Its gate, sentence by sentence

| # | Sentence | State | Test (`tests/tasks/`) |
| --- | --- | --- | --- |
| 1 | Create, assign, accept by a person and finish: `tasks.get` reads done, the result names its try, and the try is closed in the commit of the result | PASSED IN PART. Passed, on the STORED rows as well as on the read: one stored result that names the try, the one stored Accepted fact it names, no other row that closes it. NOT PASSED: "the try is closed in the commit of the result" as a try of the core's. The core's declared work is run by the core alone (its entry is `Callers::CoreOnly`, with tries and a back-off) and cannot carry a try a PERSON holds (G4), so the try is this pack's own fact and is closed BECAUSE a result names it: true by the pack's own rule, not counted | `gate::create_assign_accept_by_a_person_and_finish_get_reads_done_the_result_names_its_try_and_the_try_is_closed_with_the_result` |
| 2 | Two members take one open task: one holds it, the other is refused and told who holds it | PASSED on one machine. Two machines that have not met each let their member take: when the two takes meet they are a FORK that is said, as the old fold had it (sentence 7's rule): the state names both, nobody is picked by a stamp, the work one of them finished before they met is kept and shown, and the owner's `assign` or `reassign` resolves it. A take that is given back is spent: the task is open again for another taker | `gate::two_members_take_one_open_task_one_holds_it_and_the_other_is_refused_and_told_who_holds_it`, `gate::a_take_that_is_given_back_opens_the_task_again_and_another_member_takes_it`, `two_machines::two_takes_on_two_machines_that_have_not_met_are_a_fork_that_names_both_the_work_one_finished_before_they_met_is_kept_and_shown_and_the_owners_assign_resolves_it` |
| 3 | An ask to two people under "first" settles once at the first answer; a later word is kept and changes nothing; after a close, a reopen and a tick past "until" there is still one settlement | PASSED on one machine: the one settlement is its stored row, written once, and no read works it out again (the stored row is the same bytes after the later word, the reopen and the tick). On two machines, PASSED where the settlement one machine wrote reached the other (a word given there later changes nothing; its cutoff writes nothing) and where words only meet at the exchange (answered and not yet settled on both, until one act settles). NOT PASSED, need TASK-ONE-SETTLER: two machines that have NOT met and each settle the same ask each write the row, and one of the two readings then changes | `gate::an_ask_to_two_people_under_first_settles_once_at_the_first_answer_a_later_word_is_kept_and_changes_nothing_and_after_a_reopen_and_a_tick_past_until_there_is_still_one_settlement`, `two_machines::a_settlement_that_arrived_is_the_state_a_word_given_later_on_the_other_machine_changes_nothing_and_words_that_only_meet_leave_the_ask_answered_and_not_yet_settled_until_one_act_settles_it` |
| 4 | An ask nobody answers settles once by the asker's `default` at the first tick past "until", also when the vault was closed at that moment; a second tick writes nothing | PASSED: the settlement is written by the pack's own armed job with no ask. It is the pack's own act, not "the asker's own act": the mode such an act meets is G10. The set clock of the test set-up moves only with a tick, so "closed at that moment" is a close and a reopen before the first tick past "until" | `gate::an_ask_nobody_answers_settles_once_by_the_askers_default_at_the_first_tick_past_until_also_when_the_vault_was_closed_at_that_moment_and_a_second_tick_writes_nothing` |
| 5 | A reader with no Grant at the project sees neither the task nor its ask in `tasks.list`, `tasks.tree` or the rows given to `board.section` | PASSED. Passed for the list, the tree and `tasks.get`, and for the board against the board pack itself (a dev-dependency since the fifth run): its frame, with this pack named as the filler (`BuildArgs::filler`), built AT the project for a reader NAMED on both rows who holds the board's power to peek (GIVEN BY HAND) and no read at the project, holds no line, no count and no word of either; the control is the same reader once he is a member: both rows. His frame is a `board.frame.peek` (the build's assembly, nothing kept): a kept frame is a write the Gate holds for the Owner's word when its writer has no role at the place. The member who owns both rows is shown them by `board.frame.build` | `gate::a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree`, `gate::a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section` |
| 6 | Memory's delete of a task with "cascade" removes its children, facts, results, reports, answers and settlement; with "promote" the children stay under its parent | PASSED. The pack declares `parent_fields: [(tasks.task, "parent")]` (the parent's id in hex, `Meta::fields`), and through the base host the core's `memory.delete` and `memory.erase` take the person's pick (`memory.delete_picked`, `memory.erase_picked`): a leaf goes at once with no pick and no reason asked (a delete is one act; an erase asks only its own confirm), a parent asked with no pick is refused `memory.children_need_a_pick` and stands with its subtree, `promote` hands the children to the parent's parent (or the top), as `tasks.get` names them, and `cascade` takes the subtree and nothing beside it. A task's facts, results and reports, and an ask's answers and settlement go with it | `gate::a_leaf_task_goes_at_once_a_parent_needs_the_pick_promote_hands_its_children_up_and_cascade_takes_the_subtree`, `gate::memorys_delete_of_a_task_removes_its_facts_results_and_reports_and_of_an_ask_its_answers_and_settlement` |
| 7 | Two Assigned facts that name different people close the task, and the refusal names the task and both assignees | PASSED, both ways: two paired machines that had not met (the fork names both, no move but the owner's goes on, and the owner's `reassign` writes on the fork and resolves it), and a second assignment refused before it commits on one machine | `gate::two_assigned_facts_that_name_different_people_close_the_task_and_the_refusal_names_the_task_and_both_assignees`, `gate::a_second_assignment_to_a_different_person_is_refused_and_the_refusal_names_the_task_and_both_assignees` |
| 8 | With the key at its default, `tasks.ask` whose text asks for a password is refused and names the key; a Member cannot switch the key, the Owner can, and the switch leaves a row in the list of changes | PASSED. The member is first given the power to set Settings and changes a normal key, so the refusal is the risky mark's (`setting.risky_needs_owner`), not a missing power | `gate::with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can` |
| 9 | A whole-vault archive and restore brings back a settled ask with its answers and its settlement | PASSED, by what the pack's OWN READS answer on the restored vault: `tasks.get` and the ask's read give the state, the asker, the form, how it settled and both words with their writers and which counted, the same as before the archive; `tasks.list` gives it as settled. Read by members with their own keys on the device (the restored copy keeps no key of the Owner's) | `gate::a_whole_vault_archive_and_restore_brings_back_a_settled_ask_with_its_answers_and_its_settlement` |

The four every pack owes: installed and used with no step by hand (every test: open, the core's install, one tick);
close, reopen and tick with the same result once (`owed::after_a_close_a_reopen_and_a_tick_a_task_reads_the_same_state_and_holds_the_same_rows`,
and sentences 3 and 4); a second reader who must not see does not see (sentence 5: in the same place without the
power, and in another place with it); an erase reaches everything with the body switched off
(`owed::the_owners_erase_of_a_task_leaves_no_word_of_it_in_any_stored_row_with_the_packs_body_switched_off`, which
asserts first where the words sit). The rest of the table of moves is walked once by
`owed::the_moves_of_a_task_read_the_states_of_the_table_and_a_move_out_of_turn_is_refused`; the refusal dial by
`owed::the_holders_refusal_records_one_objection_at_voice_gives_the_task_back_at_veto_and_is_refused_at_none`; the
consult by `owed::a_consult_is_answered_with_evidence_or_i_cannot_tell_and_at_until_the_cutoff_writes_no_answer_came`.

## The old lines each piece stands for

Old paths are in the old repository; `TV/` is `crates/oneiron/src/task_verb/`. Lines are `wc -l`.

| Piece (mark) | Old files | Old lines | Here | Lines | State |
| --- | --- | --- | --- | --- | --- |
| The moves of a task (PORT) | `TV/highway*.rs` and folders, `lifecycle_facade.rs`, `cancel_settlement.rs`, `query_facade*`, `task_continuation.rs`, `external_attempt.rs` | 9,101 | `src/body/moves.rs`, `rows.rs`, `read.rs`, `mod.rs` | 862 | the table of moves is built; the old files were NOT compared line by line (see below) |
| The fold of the facts (PORT) | `task_authority/mod.rs`, `binding_generation.rs`, `consult_executor.rs` | 1,165 | `src/facts.rs` | 210 | ported; second reading owed |
| The brief (PORT) | `TV/brief.rs`, `brief_history.rs` | 680 | `src/revisions.rs`, `moves.rs` (`revise`, `brief`), `forms::Brief` | 61 and about 60 | done: the brief is the text document of the task's entity and sits nowhere else; `tasks.revise` appends a revision, `tasks.brief` reads one by its number; the pins of the old files are not carried (Memory's edits are the history). ONE brief revised on two machines that have not met: both stand, each whole. The later one reads on both machines, and the read's receipt names the task as a row with a version beside; `replica.versions_beside` at the project gives each brief's words, who wrote it, on which machine and when, and one `replica.settle_versions` keeps one of them (a third written with `tasks.revise` or `tasks.steer` is kept the same way). The revisions are counted from the document that reads, never from the number on the task's row |
| The ask's rule (PORT) | `TV/ask_types.rs` and folder, `ask_settlement.rs` and folder, `ask_guard.rs` | 2,217 | `src/ask_rule.rs` | 259 | ported from the reducers and compared with them line by line in the second run (one dropped rule found and mended: WHEN an ask settles); ask classes are not carried (below) |
| The guard on an ask's text (PORT) | `TV/ask_label_guard.rs` | 205 | `src/ask_label_guard.rs` | 87 | ported whole and compared word for word in the second run: the 12 kinds with their phrases and the 57 function words in the old order, the matching, the four texts checked |
| The consult's answer (PORT) | `TV/consult_result.rs`, `consult_payload.rs`, `setting_keys.rs` | 514 | `src/consult.rs` | 194 with its tests | ported by a second builder and merged; the recovery menu is read by no verb yet |
| The state as a read (PORT) | `TV/terminal_state.rs`, `scheduling.rs`, `route_receipts.rs` | 427 | `src/state.rs` | 159 | ported; second reading owed |
| The refusal dial (PORT) | `TV/refusal.rs`, `crates/oneiron/src/agent_def/refusal.rs` | 335 | `src/refusal.rs` | 151 with its tests | ported by a second builder and merged; the default by the kind of vault waits for TASK-VAULT-KIND |
| Open asks of a person (PORT) | `crates/oneiron/src/human_task/open_asks.rs` | 241 | `tasks.list` with `asked` | about 10 | compared with the old file: both families (the open asks that name the person, the open tasks assigned to them), read from the tasks, nothing stored; a row that does not read is counted (`TasksSeen::unreadable`). "No cap on how many" is kept since the second run: one call loads at most 4,096 tasks and answers where the next goes on (`TasksSeen::next`, `ListArgs::after`) |
| Watcher tasks (PORT) | `TV/watch_task.rs` | 154 | `moves.rs` (`watch`, the arming and the two refusals in `create`) | about 25 | compared with the old file: one armed job for the due time; a watcher with no due time or with an assignee is refused; a cancelled or ended watcher is left alone; its result names nothing |
| Habits, check-ins, the role tree (PORT) | `crates/oneiron/src/habit.rs`, `memory/structural/productivity.rs` | 469 | `src/tree.rs`, `moves.rs` (`checkin`) | 76 and about 25 | the nesting matrix and the streak's fold as the old code has them |
| The port `tasks.tracker` (new; the old mirror's files are the pack `linear`'s) | none | 0 | `src/body/tracker.rs` | 51 | the hearing job and the call of the one filler |
| The declaration, the row, the forms (REWRITE) | `TV/mod.rs`, `verb_kind.rs`, `consts.rs`, `wire_decode.rs`, `wire_encode.rs`, `create_spec.rs` | 2,159 | `src/lib.rs`, `declaration.rs`, `forms.rs` | 784 | done |
| Create, propose, re-hang (REWRITE) | `TV/create_*.rs`, `proposal_create.rs`, `subproject.rs` | 2,319 | `moves.rs` (`create`) | about 30 | create is built; a proposal is the core's rule; the hook `tasks.rehang` is NOT built |
| The ask as a child task (REWRITE) | `TV/ask_facade*`, `ask_record*`, `ask_effect.rs`, `ask_intent.rs`, `ask_policy.rs`, `ask_preflight.rs`, `project_ask.rs`, `attendee_answer.rs` | 5,072 | `src/body/ask.rs` | 150 | done: one answer row for each word, one settlement expecting none, the cutoff as one armed job |
| The consult as an ask between agents (REWRITE) | `TV/consult_ladder_facade*`, `consult_assignee_wait.rs`, `consult_fanout_facade.rs`, `context_board/consult_result.rs` | 1,538 | `ask.rs` (`consult`), `src/consult.rs` | about 10 | done: an ask with two options, an answer with evidence or "I cannot tell", "no answer came" at the cutoff |
| The TASKS section (REWRITE) | `TV/presence_*.rs`, `board_task.rs`, `room_thread.rs`, `context_board/tasks/`, `task_kind.rs` | 3,294 | `src/body/section.rs` | 180 | PART: typed rows, counts, the layout's filters; the cases of `presence_scan.rs` were not walked |
| In all | | 29,890 | the crate, tests apart | 3,409 | |

### The numbered fixes of the old move files (an inventory for the second reading)

The old files of the moves hold about sixty numbered fix comments. Sorted by what one line of each says; none was
walked as a case yet but the ones marked "kept":
- kept here: 22121 (a watcher queues no work and its result names nothing), 4749 (a due time), 5908 (the open asks
  of a person are read from the tasks), 7209 (an ask's rows take the cut its task takes: the place), 3694 (a try
  that failed leaves the same task standing).
- changed by the design: 3153 and 9001 (a redo was a NEW task copied from the old; now the same task with a new
  Assigned that names the result set aside), 9005, 8077 and 11106 (a brief's revisions and pins: the revisions are the entity's document now, the pins are not carried).
- the core's now (receipts, replay keys, leases, proposals, wakes): 9002, 3270, 3272, 5079, 12195, 6867, 4391, 9000,
  10179, 10180, 11618, 11806, 11807, 3273, 8946, 5080, 8192, 1140.
- another pack's or dropped by the brief: 5993 (commitments), 4706 (a world-privacy request: Check-in's), 7494 (the
  relay of an answer), 7208 and 7212 (the follow-up cursor: the Dreamer's).
- not sorted: 10183 (strict verified reuse of a done-means answer), 10184, 10185, 1877, 5349, 7083, 11921.

The REFUSALS of the old move files were listed and compared at the end of the first run. Kept: a task's line is not
blank; a due time and an ask's "until" are in the future; a failure names its cause and a give-back its reason; only
a milestone parents a task; a parent that is no stored task is refused; only the holder reports. Not kept, on
purpose: "completed at is later than the engine's clock" (the moment is the act's); the spend of a consult and a
delegation's peer (another pack's). Found there and built in the second run on the lead's ruling: the old report carried a
brief's revision and a title's edit; `tasks.revise` changes a task's line, brief and priority.

## What stays after an erase, and why

Nothing of a task's own: the Owner's erase of a task takes its entity (the line, the brief and, for an ask, its
form), and with it every row of the pack keyed by the task's id (`erased_with`): facts, results, reports, answers,
the settlement, the streak. The test scans every stored row for the line's, the brief's, a report's and a result's
words with the body switched off. What does stay:
- A task BOUND TO A ROW goes with that row's erase (the sixth run): an ask about a person or an agent
  (`AskSpec::about`) with that one's erase, and a task made from rows of Memory (`CreateArgs::written_from`) with the
  erase of any of them. The task's entity is written from that row, so the core's erase walks from the row to the
  entity and from the entity to every row of the pack keyed by it (`erased_with`): its facts, results, reports,
  answers, settlement and every revision of its brief (a `tasks.revise` names no source; Memory keeps the ones the
  entity was made from). The tests scan every stored row for its words, as written and as the hex of its fields,
  with the body switched off (`bound_to_a_row::an_ask_about_a_person_goes_with_that_persons_erase_with_the_body_switched_off_and_an_ask_about_no_one_stands`,
  `bound_to_a_row::a_task_made_from_a_row_goes_with_that_rows_erase_and_a_source_not_shown_or_over_the_ceiling_is_refused_with_nothing_written`).
  A delete of the row takes nothing (a delete keeps what was derived).
- A CHILD of a task (an ask asked for it, a habit's check-ins, a milestone's tasks): a delete or an erase OF the
  task takes the person's pick (sentence 6): `cascade`, the child goes with it; `promote`, it stands under the
  task's parent; no pick, the delete or erase is refused. A task that goes with ANOTHER row's erase (bound to it,
  made from it) is not asked a pick: its children stay as tasks of their own, with a parent that is gone, and a
  tree shows them at the top (not walked by a test). So an ask asked FOR a task bound to a row stays after that
  row's erase, unless it is bound to the row itself.
- The core's own rows that hold the erased id (receipt lines, marks): ruled as intended, an id is a fingerprint.
- A write of this pack answers ids, counts and states, never text, so the answer the Gate keeps holds no word.

## What is NOT done, each with its reason

- The refusal dial's default "by the kind of vault" (the key's default word `by_vault_kind`) reads as a WORK vault's
  for a logistics task: voice, on every vault. THE OLD RULE IT LEAVES OUT (`crates/oneiron/src/agent_def/refusal.rs`): in
  a personal vault and in a bond the default is veto, so an agent's refusal gives the task back. The kind of the
  vault and the domain of a task are no values a body can read (TASK-VAULT-KIND, filed). A level the key holds is
  obeyed: until the need lands the Owner of a personal vault sets `tasks.refusal` to `veto`.
- TWO MACHINES THAT HAVE NOT MET AND EACH SETTLE ONE ASK (open, need TASK-ONE-SETTLER). The old code let ONE machine
  settle an ask: the one that admitted it ("only the admission node settles the ask", `TV/ask_guard.rs`,
  `admit_word_in`; `ask_record::owns_revision`), and it refused a word given elsewhere. A body here cannot tell
  which machine it runs on, the core runs a piece of declared work on the machine that enqueued it, and no entry
  runs when rows arrive. So the settlement is written in the commit of the act that meets the rule (an answer, the
  cutoff), once, expecting none; on every machine that holds the row it IS the state and no read works it out
  again. Two machines that have not met can each write it: after their exchange one row stands, and the machine
  whose row did not stand reads another settlement than it showed. Also from this: words that only MEET at an
  exchange and together meet the rule settle nothing by themselves; the ask reads answered and not yet settled on
  both machines until the next act on it (an answer, its cutoff). An ask with no "until" then waits for a word.
- THE READING OF THE PORTS against the old files, after the third run. Compared to the end:
  `TV/ask_settlement/reducers.rs` (269 lines), `TV/ask_label_guard.rs` (205), `TV/ask_settlement.rs` (707),
  `TV/consult_result.rs` (256), `TV/consult_payload.rs` (143), `TV/refusal.rs` (247, to line 205),
  `agent_def/refusal.rs` (88: its table of defaults), `habit.rs` (180) with the streak's fold in the store's
  `write_envelope/task_body.rs` (lines 160 to 199), and by every comment and function, not every line:
  `TV/terminal_state.rs` (205) and `TV/scheduling.rs` (98). Read in part: `TV/ask_guard.rs` (517: its header,
  `admit_word_in` and `may_cut_in` whole; the seven kinds of ask and their routers, lines 160 to 261, and the two
  "approved act" reads, lines 355 to 467, by their comments only); `task_authority/mod.rs` (1,016: lines 44 to 87
  not read; the writing door, the strict decoder and the marks of a suppressed fact, lines 464 to 883, by their
  comments and refusals only); beside `src/tree.rs`, `memory/structural/productivity.rs` (289, to line 227) and
  the roles and the nesting matrix of `write_envelope/task_body.rs` (lines 1 to 160 by their comments: the three
  legal pairs and "a root of any role" are the same; an ask under any role is this pack's own). NOT REACHED: the
  last lines of those two files (how a tree's node and a task's body were decoded).
  MENDED IN THE THIRD RUN from that reading: the old read of a task's facts was STRICT (a row that claims to be a
  fact and is malformed, or names another task, failed the read closed): here a row under a task's prefix in the
  facts, the results, the reports, the answers or the settlement that does not read, or names another task, now
  FAILS the read of the task (`tasks.row_unreadable`; in a list it is counted as unreadable), and is never
  skipped. Two Assigned facts that name different people were a refusal of the old fold ("task assignment fork"):
  two TAKES that meet are that fork here too, said and resolved by the owner. Who may answer a consult is the party
  the asker's ConsultAssignee fact proves; the entity's own field is display (the old note on that fact).
  Also mended in the third run: a reference named twice in the context of a consult's question is refused (the
  old payload's `tasks.consult.duplicate_ref`; only the answer's evidence was checked); a refusal names its reason
  (the old door took a reason and none without one); and ONLY AN AGENT refuses through the dial ("only an agent's
  own refusal reaches the refusal dial", `TV/refusal.rs`, `land_task_refusal`; the pack's brief names the rule as
  kept): `tasks.refuse` by a person who holds a task is refused `tasks.refusal_not_allowed` and names
  `tasks.give_back` and `tasks.decline`. The class is the act's proved writer's.
  Found and mended in the second run: WHEN an ask settles (only "first" at the first word; every other rule when
  all asked have spoken, or at "until"), so a tie is a tie whichever word came first.
  FOUND IN THE THIRD RUN AND NOT CARRIED (lines for the lead): a STALE ask (`TV/ask_settlement.rs`, `is_stale`,
  lines 489 to 572): an ask whose task is gone or cancelled, or whose asker is no longer that task's owner or
  assignee, was cut as stale on its next word and decided nothing (hold); here a word on such an ask still settles
  it. Two of the old fold's eight kinds of fact have no fact here, because no verb of this pack writes them: the
  one for an assignment made through a person's own door (kind 4) and the one that says an interruption needs a
  person's verdict (kind 6; an act that waits for a person is the core's hold). The old self-refusal at veto or full settled
  the task as rejected with the reason (`TV/refusal.rs`, its header); here it gives the task back, as the pack's
  brief has it. The old terminal record of a task merged by the later finish time, a decision before an expiry on a
  tie, then the bytes (`TV/terminal_state.rs`, `merge_task_terminal_register`); here of several closing results the
  newest by the stamp and then the id stands, which is the same kind of rule and can change after an exchange.
  A second, different refusal of one task was refused in the old code ("this task already carries its one refusal",
  `TV/refusal.rs`, `land_task_refusal`); here it records nothing and answers the state. An abstention of a consult carried a reason there
  (`ConsultResultKind::Abstain { reason_ref }`); here "I cannot tell" may name none. The old tree counted the
  children withheld from its reader; here a task the reader is not shown is no task and is not counted. The old
  streak's fold stopped the write when a run of days overflowed; here the run saturates, which the ceiling of
  65,536 check-ins read keeps out of reach. A habit's stored streak is made again at each check-in only, not when a
  check-in child is deleted. The old tree of roles gave a habit's two counters with its node; here no read answers a
  habit's streak (only the answer of `tasks.checkin` does), for want of a place at an end of `TaskSeen`.
  Found and NOT carried, each for want of a place in the published form of an ask: the electorate `of` (a subset
  of those asked that a rule or a need counts); `on_disagree` (the branch and the surface a tie or a split "no"
  takes: here the settlement says `Conflict` or `No` and the asker's `default` is in the form); a confirmation's
  "reject" read as `No`. Not carried, on purpose or for want of a carrier, as the first run said: ask CLASSES
  (`TaskAskClass`: governance, allowed and required people, required sources, disclosure, fallback; with them the
  old rule that a governance ask cannot default to "proceed"); the sources of a word (human over companion over
  executor: here a word is its proved writer's); an acknowledgement's "answered heads" (no verb writes an
  acknowledgement yet, the time rule is kept). The binding generations of a consult's parties were dead code and
  are out until a verb reads them.
- NOT PROVED BY A TEST, mended in code only: the strict read of a task's rows and the consult's party read from
  the fold. No door of the Gate writes a row of this pack that does not read, or an entity whose field differs
  from its fact, so no test through the Gate can show either; the pack has no stand-in of a view to show them alone.
- A TRY THE FOLD CLOSED COMES BACK WITH ITS HOLDER: with no fork, the fold closes the open try of one who was
  assigned and stands no more (a taker an owner's assign stood over, an assignee a reassign replaced before it met
  the accept). If the owner later assigns that same person again, that open try is the open try again: the person
  holds the task through it with no new accept. A fact names no assignment, so the fold cannot tell that try from
  one made after the new assign.
- `tasks.redo` OF A TASK THAT CARRIES A CANCEL (found in the fourth run, not mended): a task that reads done because
  its result landed before a cancel takes a redo; the redo sets the result aside and answers `assigned`, and the
  task then reads `cancelled`, because a cancel is never taken back. Refuse the redo there, or answer the state.
- A ROOTED TREE ACROSS PARTS: a part gives each of its tasks under the root at its depth under the root; a task
  whose parent's key lies behind the part comes in an earlier part than its parent. Within one part each task
  comes after its parent. Each parent outside the part is read once, as far as the depth asked.
- THREE OR MORE TAKES THAT MEET: the fork names two of them (the first two by their ids); the others' tries count
  as well and the owner's word resolves all of them at once.
- The walk of a place's tasks asks Memory's filtered read, which takes no cursor (TASK-READ-AFTER): a walk that
  goes on after a cursor asks for the tasks of the place from the first (at most 1,048,576) and passes those before
  the cursor unloaded.
- The old files of the moves (9,101 lines) were not compared line by line: the moves are built from the design's
  table. The cases of `TV/tests/cancel.rs`, `board_ack.rs` and `create_admission.rs` are not walked.
- The roster: "only someone on the project's roster is named or holds" is not checked at assign, accept and finish,
  only the task's owner manages it (not the project's lead), and no partner is written (TASK-ROSTER).
- A person's hold is not a try of Run's (G4), and the Accepted fact names no machine (TASK-MACHINE).
- `tasks.wait` records the block and parks no run (TASK-PARK). 
- The hook `tasks.rehang` is not built: it leans on Project's confirm, whose names are not published.
- Three declared keys are read by no code yet: `tasks.partner` (TASK-ROSTER), `tasks.ask.remind_after` (a notice
  that is no ask: G84), `tasks.consult.expiry_recovery` (what a lapsed consult offers its asker is a notice too).
  Two declared error words end no refusal yet: `tasks.not_on_roster` (TASK-ROSTER) and `tasks.not_built` (every verb
  is built now; the word stays because it is published). Of the brief's fifteen receipt words fourteen are declared and
  SAID by the verbs since the second run (`Answer::ending_in`); `tasks.proposed` is not declared: a proposal is the
  core's and no code of this pack says it.
- A telling of the tracker's filler that is held or refused is not told again until the task changes again: the
  stretch is acknowledged all the same, so that one refusal does not have every stretch told again for ever.
- The audience of an ask: every reader of the place reads an ask's words through `tasks.get`; "shows to the asker"
  waits for a power over one's own rows (G82). `tasks.answer` is refused to all but those asked, and the owner's
  moves to all but the owner (`CHOICE[TASK-G5]`).
- The five group powers of the design are not declared: a power is a verb's own name.
- A `promote` hands each child to the parent's parent as the core writes it: the pack is not asked, so a milestone
  promoted out from under a goal leaves its tasks under the goal, a shape `tasks.create` refuses
  (`tree::may_be_child_of`); `tasks.get`, `tasks.list` and `tasks.tree` read it as it stands (TASK-PROMOTE-SHAPE).
- A person who holds only `memory.delete_own` is refused a delete of their own parent task with the word that
  names the picks, and the core has no picked form of that verb (TASK-DEL-OWN-PICK).
- `tasks.cancel` leaves the task's open asks open, with their cutoffs armed: the old moves left them too
  (`TV/query_facade/cancel_effect.rs` stops a task's live tries and writes the Cancelled fact, nothing else), and the
  lead ruled to leave what the old code left. Each such ask settles by its own rule or its asker's default.
- A task told to the tracker's filler as GONE (archived or erased) names no place: its fill runs at the vault's
  level. A filler's row at the task's place goes with the task's erase when its kind declares
  `goes_with(tasks.task)` and its key is the task's id, as the fixture's does.
- The walk's ceilings (4,096 tasks loaded by one `tasks.list`, 65,536 by a tree or a section, 1,048,576 rows
  passed) are not walked by a test: a door test of hundreds of calls is not written. The cursor itself is proved
  with the count's cut, which answers the same `next`.
- The losing take of two machines keeps its Accepted fact as a row. It counts for nothing while another holds the
  task; if its writer is assigned the task later by the owner, that old try counts again as an open try.

## The names other packs lean on

Every verb acts at the call's place; its power is its own name; postcard, fields in the order of `src/forms.rs`.
- Verbs: `tasks.create` (`CreateArgs` to `Created`), `tasks.assign`, `tasks.reassign` (`AssignArgs` to `Moved`),
  `tasks.accept`, `tasks.take` (`TaskRef` to `Moved`), `tasks.decline`, `tasks.give_back`, `tasks.refuse`,
  `tasks.redo`, `tasks.fail`, `tasks.cancel` (`NoteArgs` to `Moved`), `tasks.report` (`ReportArgs` to `Moved`),
  `tasks.finish` (`FinishArgs` to `Moved`), `tasks.ask` (`AskArgs` to `Asked`), `tasks.consult` (`ConsultArgs` to
  `Asked`), `tasks.ask.withdraw` (`TaskRef` to `Moved`), `tasks.answer` (`AnswerArgs` to `Answered`), `tasks.wait`
  (`WaitArgs` to `Moved`), `tasks.checkin` (`CheckinArgs` to `CheckedIn`), `tasks.get` (`TaskRef` to `TaskSeen`),
  `tasks.list` (`ListArgs` to `TasksSeen`), `tasks.tree` (`TreeArgs` to `TasksSeen`).
- `ListQuery`, the walked form of `tasks.list`, ends in `newest_first` (row context-read-and-code-as-the-viewer): the
  tasks asked for in the order they were made, the newest first, with `next` and `after` in that order
  (`src/body/newest.rs`). Written only when set, after the flags before it; without it the bytes, the order and the
  answer are those of before.
- Two fields added at the END of two forms in the sixth run (a caller's copy from before still calls: the first
  forms `CreateArgsFirst` and `AskArgsFirst` are read when today's does not read): `CreateArgs::written_from:
  Vec<RowKey>` (the rows of Memory the task is made from; at most 64; Memory refuses one the caller is not shown)
  and `AskSpec::about: Option<Id>` (the person or agent the ask is about). A read gives the ask's form as first
  published (`AskSeen::spec: AskSpecFirst`, the bytes of before), so a reader's copy from before reads every answer;
  a read does not give `about`. An ask about someone is READ WHERE THAT ONE'S ROW IS READ (the row it is written
  from sets its reach): ask those who are shown that person, as the Owners are (TASK-ABOUT-READ). `origin` (the
  thread a task was made from) stays an id that binds nothing: a caller that wants the task to go with its thread
  names the thread's row in `written_from` too.
- `tasks.by_origin` (`ByOriginArgs` to `ByOriginSeen`; power `tasks.list`; row
  a-room-lists-its-threads-with-their-state-and-counts) answers the tasks that name an `origin`, at the call's place and at
  each further one it names: ids and moments, no word of a task (open or not, since when it waits, who it is with, when
  it was done). The pack `room` reads the state of a room's threads from it.
- The parent field (since the twelfth run): `parent_fields: [(tasks.task, "parent")]`, the parent's id in hex.
  A caller's delete or erase of a task that has children names a pick: `memory.delete_picked` or
  `memory.erase_picked` with `(RowKey, Option<ChildPick>)` (`Cascade` or `Promote`); a pack's body calls
  `CoreCalls::delete_own_kind_picked`. With no pick, `memory.delete` and `memory.erase` of a parent are refused
  `memory.children_need_a_pick` (a leaf goes as before). The pick is judged over every child in the vault.
- Kinds others hear: `tasks.task` (an Entity of Memory's; its key is the task's id), `tasks.fact` (`FactRow`),
  `tasks.result` (`ResultRow`) and, since the seventh run, `tasks.report` (`ReportRow`: progress, a block and a
  GIVE-BACK of a try), plain tables keyed by the task's 33 stored bytes, `/`, the row's own 33 bytes, in the stored
  form by name. A hearer is told the key alone; it takes the task's id from the key and calls `tasks.get` at the
  heard row's place (`ActInput::place`), whose `TaskSeen::attempt` and `holder` name the live try (`None` once the
  try was given back). Proved with a fixture hearer (`tests/tasks/report_hearer.rs`,
  `owed::a_pack_that_hears_tasks_report_learns_of_a_give_back_and_reads_the_live_try_with_tasks_get`).
- The port `tasks.tracker`, one operation `tasks.tracker.changed` (inside the vault; request `TrackerChanged`, answer
  `TrackerTold`), filled by the pack the RISKY key `tasks.tracker.filler` names and called by the pack's own hearing
  job `tasks.tracker.tell` for each task that changed, AT THE TASK'S PLACE (`PortCall::at`, since the seventh run;
  a task told as gone at the vault's level). A change from outside is a call of the verbs above under the caller's
  own Grant, with ONE exception since the eighth run (TRACKER-MOVES, asked by the pack `linear`; the core's
  `calling_pack`): `tasks.revise` takes, beside the task's owner, the BODY of the one pack the risky key
  `tasks.tracker.filler` names, for THE LINE ONLY (since the tenth run): the old inbound edit
  (`TV/linear_store.rs` `apply_issue_fields`, "Preserve execution spec") set the task's label from the tracker's
  title and kept the tracker's description, priority and status as mirror fields in the tracker's own rows, so an
  objective, a priority or another part of the brief from the tracker's body is refused `tasks.not_owner` with a
  reason that names the mirror fields; `TV/mirror_edit.rs` is the owner's title edit at an expected revision. The
  tracker's revise MUST name `ReviseArgs::expected`, the task's edit number, which the port's request gives it
  (`TrackerChanged::edits`, since the tenth run; `Revised::edits` too; every revise that writes bumps it): without one, or when the task moved since (an owner's edit in between), it is refused
  `tasks.moved_since_read` naming both numbers, nothing written (the old `Conflict { expected_revision, found }`); for
  the owner `expected` is optional. SINCE THE NINTH RUN THE TRACKER ENDS NO TASK: the eighth run let its body cancel,
  and the old files never did (`TV/linear_store.rs`: inbound status "never authors Working or Terminal"; imported
  status "never a forged completion/result"; the old sync has no cancel path), so `tasks.cancel` takes the task's
  owner again (`tasks.cancel.force` its power's holder) and the tracker's body is refused `tasks.not_owner` on a
  task, a habit, a goal and an ask; SINCE THE TENTH RUN ALSO BY FORCE: the tracker's body is refused at
  `tasks.cancel.force` whatever its Grant holds, at `tasks.finish` of a task its actor holds, and at `tasks.fail`.
  SINCE THE ELEVENTH RUN ONE ALLOW-LIST at the top of the body's `entry`: the tracker's body reaches `tasks.revise`
  (the line, with `expected`) and the reads `tasks.get`, `tasks.list`, `tasks.tree` and `tasks.brief`, NOTHING ELSE:
  every other verb (`tasks.assign`, `tasks.reassign`, `tasks.redo`, `tasks.ask`, `tasks.consult`, `tasks.answer`,
  `tasks.ask.withdraw`, the ends, and every verb added later) is refused `tasks.not_owner`, whatever its actor owns or
  its Grant holds. The old tracker kept the assignee as a mirror field and never set the engine's holder from it
  (`TV/linear_store.rs`, "Preserve ... every engine field"). SET `tasks.tracker.filler` TO `linear` ONLY AFTER
  LINEAR'S RUN THAT SENDS `ReviseArgs.expected` FROM `TrackerChanged.edits` HAS LANDED: its landed body revises with
  no number and applies an assignee through `tasks.assign` and `tasks.reassign`, which are refused to it once the
  key names it; it keeps the assignee as a mirror field of its own.
  No other pack's body (the tests' calling pack asks to read, reaches the owner's check and hears `tasks.not_owner`), no third pack
  called inside the tracker's act (`calling_pack` is the pack whose body made the call), and nobody through the door;
  with the key not set no pack is taken. THIS HOLDS WHILE THE TRACKER'S ACTOR DOES NOT OWN THE TASK: a pack that
  relays for an actor who owns the task (a third pack inside the tracker's act included) passes the owner's check as
  that owner, because `calling_pack` names only the last body, not the chain of packs (a limit of the core). Proved:
  `owed::the_body_of_the_pack_the_filler_key_names_revises_the_line_at_the_number_the_port_told_and_ends_nothing`,
  `owed::while_the_key_names_the_tracker_another_packs_body_and_a_third_pack_inside_the_trackers_act_revise_nothing`.
  The record of a tracker's revise names the act's PROVED writer (Memory's `writer()`), not the tracker's pack: a
  pack cannot write another writer, and Memory has no writer class for a pack (NOT DONE: a need, TASK-WRITER-PACK).
  Any other change of the tracker's to a task it does not hold is refused, and the tracker keeps it as a clash for a
  person. Proved with a fixture filler (`tests/tasks/tracker_filler.rs`,
  `owed::a_changed_task_is_told_to_the_one_pack_the_owners_risky_key_names_and_to_nobody_while_it_names_none`).
- The entry `tasks.board_section` fills `board.section` of the pack `board` with typed rows. The three rules the
  board's names give a filler, and how each is kept: (1) a typed row's key is a row the board's own view gives: it is
  the key of the task's ENTITY, a row of Memory's, never a key of one of this pack's tables; (2) a cell's text is
  content of its own row only: the only `Text` cells are `role` and `line` (the entity's own small fact and label)
  and `state` (one of this pack's twelve fixed tokens, no word of any row); what comes from other rows is typed
  (`Person`, `Row`, `Flag`, `At`, `Int`), never text; (3) the entry asks `memory.read` for itself: `grant_asked` holds
  `tasks.board_section` and `memory.read`. A filter by class or by group is refused `tasks.not_built`.
- ADDED IN THE SECOND RUN, each at an end and published with a new NAMES line: the verbs `tasks.revise`
  (`ReviseArgs` to `Revised`), `tasks.brief` (`BriefRef` to `BriefSeen`, a read) and `tasks.cancel.force` (`NoteArgs`
  to `Moved`; in no role preset: the vault's Owner's); `ListArgs::after` and `TasksSeen::next` (the cursor);
  `CheckedIn::partial`; `TrackerChanged::place`; the fact `Fact::CheckedIn` (last variant); the error word
  `tasks.no_such_revision`. The task's kind now declares a text document. A try's fact is keyed by what it says.
- ADDED IN THE SEVENTH RUN, each at an end: `CreateArgs::caller_key: Option<Vec<u8>>` (at most 256 bytes; with it
  the task's id is made from the key, the place and the maker, and a create that finds that task standing writes
  nothing and answers it) and `Created::already_stood: bool` (true for that answer). `CreateArgs::written_from` is now
  always written so that the key after it reads in its place; a caller's copy that ends at `origin` or at
  `written_from` still calls (`CreateArgsFirst`, `CreateArgsSecond`), and a copy of `Created` that ends at `state`
  reads the answer.
- ADDED IN THE EIGHTH RUN, MOVED IN THE TENTH: a caller's key on `tasks.ask` (at most 256 bytes; the ask's id is
  made from the key, the place and the asker, and an ask that finds that ask standing writes nothing and answers it;
  asked by the pack `experiment-loop`). Since the tenth run `AskArgs` and `Asked` are again the landed forms (two
  fields each: other packs build them with struct literals, pack-self-heal's tests and pack-agent-health's body), and
  the key travels in `KeyedAskArgs { ask: AskArgs, caller_key: Option<Vec<u8>> }`: without a key it is `AskArgs`
  byte for byte; with one, `about` is written with its tag, then the key. The answer is `KeyedAsked { asked: Asked,
  already_stood: bool }`, whose head every copy of `Asked` reads. Proved: `bound_to_a_row::a_callers_key_makes_one_ask_from_two_acts_and_the_second_ask_writes_nothing_and_answers_the_standing_ask`.
- CHANGED IN THE NINTH RUN: the keyed ask's id is made from the key, the place, the asker AND the calling pack
  (`calling_pack`, none for a person through the door), so two packs acting for one person with one key do not meet
  each other's ask (`owed::two_packs_acting_for_one_person_with_one_key_do_not_meet_each_others_ask`). A create's
  keyed id is NOT changed (landed callers lean on it): a create's key is SHARED by every pack acting for one person
  at one place. A keyed ask said again is answered with the standing ask, read through the act's own view, BEFORE the
  checks only a new ask needs (its `until`, the guard, the parent, the sources shown): a late retry is answered, not
  refused. The standing ask is found by Memory's id rule (kind and origin, `EntityId::of`), as pack-agent-definitions
  reads it; since the tenth run the check after the put stands as a second guard, should that copied rule miss.
- SINCE THE TENTH RUN, A VALUE THAT USES NO NEW FIELD IS, BYTE FOR BYTE, THE FORM FROM BEFORE, AND THE REAL TYPE READS
  EVERY FORM FROM BEFORE BY PLAIN `postcard::from_bytes`: a field added at the end of a form reads through
  `forms::tail` (a caller's bytes that end before it read as its default; postcard gives none), and a new last
  optional field of a request is written only when set (`ReviseArgs::expected`, `CreateArgs::caller_key`). The
  body's decode chain is gone: every verb reads its real type. `CreateArgsFirst`/`Second`, `AskArgsFirst`,
  `ListArgsFirst` and `TreeArgsFirst` stay as published names (pack-code-verification reads `CreateArgsSecond`);
  the body uses none. Proved by `tests::the_landed_bytes_of_each_form_another_pack_spells_read_through_the_real_type_and_a_request_writes_them_back`
  (the landed bytes written out) and by the tests of every crate that names this one, run unchanged.
- WHERE THE FORMS STAND: a form another pack sends or reads is written once, in the crate `forms-tasks`; this pack is
  its publisher and names it by its own path (`forms::TaskRef`, `ask_rule::AskSpec`, `state::TaskState`, ...). A field
  or a case is added THERE, at the end, and stops the build of every pack that writes the form out until it is met; the
  bytes from before stay in `packs/forms-tasks/kept_bytes.tsv`, one line for one value of one form. The forms of the
  board's port are the crate `forms-board`'s. What names this pack's own words, rows or Settings stays here as a
  function (`ask_rule::spec_from_stored`).
- KNOWN LIMITS OF THE FORMS (written down in the eleventh run; nothing in the forms changed): (1) `forms::tail` takes
  EVERY decode error of a field added at the end as the end of the input, not only the end: a malformed tail that
  is not the last (`CreateArgs::written_from`, `KeyedAskArgs`'s `about`) reads as empty and the next field reads on
  from a moved cursor, so the task or ask is not written from the rows or the person it names (the removed decode
  chain fell back the same way; the real type's reader is not strict). (2) `tasks.ask` and `tasks.consult` answer
  `KeyedAsked` (3 fields) under the declared output `tasks.form.asked`, whose landed form had 2: every current reader
  reads its head; a strict reader of the landed form (the rest must be empty) would refuse it.
- ADDED IN THE NINTH RUN, each at an end: `ReviseArgs::expected: Option<u32>` (the task's edit number read; required
  of the tracker's body), `Revised::edits: u32` (the edit number after the revise), the word
  `tasks.moved_since_read`; a caller's copy of `ReviseArgs` that ends at `priority` reads as the real type. ADDED IN
  THE TENTH RUN, at the end: `TrackerChanged::edits: u32` (the task's edit number now, 0 when gone).
- ADDED FOR A REVIEWER (row a-task-names-who-accepts-its-result-and-it-waits-for-them), each at an end: `reviewer` and
  `accept_after_ms` of `tasks.create` (`ReviewedCreateArgs`; `CreateArgs` stays as its callers spell it out), what
  `tasks.get` says after its `TaskSeen` (`TaskReview`: the reviewer, the time, and the wait by its kind,
  `WaitSeen::Review`), `ListSeen::waits`, `TriesWire::accepted`, the report kinds `InReview`, `ReviewHandedOn` and
  `ReviewTimed`, and a report's `behind` and `judged`. A task with no reviewer keeps its bytes. A result that waits is
  a row of `tasks.report`, never of `tasks.result`: a pack that hears results takes accepted ones only. The reviewer's
  send-back is the owner's `tasks.redo`: the same fact, the same words, the same reads. The pack hears its own reports
  for the one wake of a reviewer (`dispatch.wake`, by its own Grant) and arms `tasks.watch` there for the time, about
  a line it writes beside the report (`ReviewTimed`): the finish cannot arm it from inside a holder's run, and an act
  at the vault's level arms about a row it puts. A wake that is held for a yes (of the holders of `dispatch.wake`
  first, then of the Owners), or refused, stops neither the hearing nor the time.
- The stand-in of the tests: none of an outside service (the pack makes no request outside). The board's half of
  sentence 5 runs the board pack itself; `tracker_filler` is a pack-shaped fixture of the tracker's port, `report_hearer` one that hears `tasks.report`.

- ADDED IN THE THIRD RUN, each at an end, with a new NAMES line: `TreeArgs.after` (the first form, which ends at
  `depth`, still reads: `TreeArgsFirst`), and `TasksSeen.next` is now also what `tasks.tree` answers with `more`.
  NO form changed for these two readings: A FORK reads `state: forked`, `fork: Some((one, other))`, `assignee: None`,
  `holder: None`, and `result` the newest result either of them wrote (kept and shown); a forked task is LIVE
  (`TaskState::is_end` is false for it; it is in a list with `live_only` and on the board of its owner and of both
  people), and `tasks.assign` or `tasks.reassign` by its owner resolves it. AN ASK THAT IS ANSWERED AND NOT YET
  SETTLED reads `state: asked` with `ask.settlement: None` and its words with `counted` as the open rule counts
  them; `settled` comes only with a stored settlement, which then never changes. After `tasks.give_back` of a TAKE
  the answer's state is `open`. The board's section says a walk cut at its ceiling as one more count, labelled
  `cut_after`, whose one row is the last task walked.
  CHANGED IN THE FOURTH RUN, with no form changed: A CANCELLED FORK reads `state: cancelled` with `fork` still naming
  both, or `done` or `failed` when a result landed before the cancel (a cancel undoes no such result); `tasks.cancel`
  answers that state, and `tasks.assign`, `tasks.reassign` and a second `tasks.cancel` are then refused
  `tasks.not_in_that_state`. AN OPEN TRY OF ONE WHO STANDS NO MORE is closed by the fold: the task reads `assigned`
  to the one who stands, with no holder, until that one accepts. `tasks.tree` WITH `root` AND `after` gives the
  part's tasks under the root, each at its depth under the root.
  `tasks.refuse` is an AGENT's move: called by a person it is refused `tasks.refusal_not_allowed`.

## Points (`id | kind | weight | one line`)

tasks-1 | CONTRACT-GAP | medium | ANSWERED by the core (`read_document`): the brief is the entity's document now. What stays: a body reads the document whole, so every revision is kept in the newest text (each of Memory's edits holds all earlier revisions again).
tasks-9 | CONTRACT-GAP | medium | A port call cannot name the place of its fill: a filler called from a job at the vault's level cannot write at the row's place (`gate.outside_the_place`). Need TASK-FILL-PLACE. MENDED in the seventh run: the fill names the task's place (`PortCall::at`).
tasks-10 | CONTRACT-GAP | light | A body cannot tell that its caller is the vault's Owner: the old rule "the vault owner may force a cancel" is a verb of its own that no role preset holds.
tasks-2 | SILENT | medium | A put over a row that stands in a table with a reader rule is refused `memory.not_shown` unless the act's view gave the row by its key first: every draft of this pack reads its key first.
tasks-3 | CROSS-NOTION | medium | A pack that calls a filler narrows the filler's view by its own Grant: a board that holds no `memory.read` is answered an empty TASKS section.
tasks-4 | CONTRADICTION | medium | The brief says Record for facts, results, reports, answers and settlements; built as plain tables keyed by the task's id and named in its `erased_with`, because a record that names the task as a source goes with an erase only, and a delete must take them too.
tasks-5 | CONTRACT-GAP | light | A refusal carries a word and one sentence: "the task and both assignees as typed fields" are ids in the sentence.
tasks-7 | SILENT | medium | A filler's row about a task, keyed by the task's id, cannot be written again once the task is erased (the put is refused): told "gone", a filler deletes that row. The fixture does, and the names say so.
tasks-8 | CONTRADICTION | light | The key `tasks.tracker.filler` is not in the brief; it is marked risky because the pack it names is handed every changed task with its text.
tasks-6 | SILENT | light | The first `cargo test` of a fresh worktree took 2 min 47 s on the builders' machine: the warm build folder held no test build of the test set-up.
tasks-9 | SILENT | medium | An ask about a person is written from that person's row, so it is read where that row is read: a member asked about another member who is not shown that member's row neither sees nor answers the ask. The Owners are shown it (call-volume asks them). An erase-only bind would lift this: TASK-ABOUT-READ.
tasks-10 | SILENT | light | `tasks.consult` does not share `AskSpec` (its form is `ConsultArgs`), so it has no `about`: unchanged, as the lead's line allows.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: tasks.tries shows a declined report's text only to the actor who wrote it. Guard: `tests/tasks/main.rs::owed::the_moves_of_a_task_read_the_states_of_the_table_and_a_move_out_of_turn_is_refused`. Break: in `src/body/read.rs`, `tries`, `.filter(|(seen, _)| seen.kind == ReportKind::Declined && seen.by == caller)` becomes `.filter(|(seen, _)| seen.kind == ReportKind::Declined)`.
