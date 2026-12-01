# pack-tasks

`cargo check -p pack-tasks` after a one-line edit: 0.70 to 1.67 s. `cargo test -p pack-tasks`: 4.3 to 7.3 s (44 tests: 28
of the declaration and the pure parts, 16 through the base host). Lines of Rust: 4,349, of which 3,020 are code and
1,329 tests. Measured on the builders' machine with `tools/crate_seconds.sh pack-tasks`, six times, while many other
builds ran (load between 30 and 85).

The tasks pack: a piece of work kept as a promise. One row with a role (task, goal, milestone, habit, check-in,
ask), the facts of who owns it, who it is assigned to and who holds it, its results, and its questions to people. A
task's state is READ from its facts, its results and its reports; it is stored nowhere. First build; a second run
goes on from the list under "What is NOT done". Every declared verb runs.

## Its gate, sentence by sentence

| # | Sentence | State | Test (`tests/tasks/`) |
| --- | --- | --- | --- |
| 1 | Create, assign, accept by a person and finish: `tasks.get` reads done, the result names its try, and the try is closed in the commit of the result | PASSED on the pack's own rows. NOT PASSED for "a try of Run's": the core has no kind of work a person does (G4), so the try is the pack's Accepted fact and no try of Run's is claimed or closed | `gate::create_assign_accept_by_a_person_and_finish_get_reads_done_the_result_names_its_try_and_the_try_is_closed_with_the_result` |
| 2 | Two members take one open task: one holds it, the other is refused and told who holds it | PASSED | `gate::two_members_take_one_open_task_one_holds_it_and_the_other_is_refused_and_told_who_holds_it` |
| 3 | An ask to two people under "first" settles once at the first answer; a later word is kept and changes nothing; after a close, a reopen and a tick past "until" there is still one settlement | PASSED | `gate::an_ask_to_two_people_under_first_settles_once_at_the_first_answer_a_later_word_is_kept_and_changes_nothing_and_after_a_reopen_and_a_tick_past_until_there_is_still_one_settlement` |
| 4 | An ask nobody answers settles once by the asker's `default` at the first tick past "until", also when the vault was closed at that moment; a second tick writes nothing | PASSED: the settlement is written by the pack's own armed job with no ask. It is the pack's own act, not "the asker's own act": the mode such an act meets is G10. The set clock of the test set-up moves only with a tick, so "closed at that moment" is a close and a reopen before the first tick past "until" | `gate::an_ask_nobody_answers_settles_once_by_the_askers_default_at_the_first_tick_past_until_also_when_the_vault_was_closed_at_that_moment_and_a_second_tick_writes_nothing` |
| 5 | A reader with no Grant at the project sees neither the task nor its ask in `tasks.list`, `tasks.tree` or the rows given to `board.section` | PASSED. The board's rows are asked through the port by a fixture of the tests that offers `board.section` under the board pack's published names (`tests/tasks/board_caller.rs`), since that pack has not landed | `gate::a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree`, `gate::a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section` |
| 6 | Memory's delete of a task with "cascade" removes its children, facts, results, reports, answers and settlement; with "promote" the children stay under its parent | PART. PASSED for the task's facts, results and reports and an ask's answers and settlement. NOT PASSED for the children: the core's delete takes no pick for them (TASK-DEL) | `gate::memorys_delete_of_a_task_removes_its_facts_results_and_reports_and_of_an_ask_its_answers_and_settlement` |
| 7 | Two Assigned facts that name different people close the task, and the refusal names the task and both assignees | PASSED, both ways: two paired machines that had not met, and a second assignment refused before it commits on one machine | `gate::two_assigned_facts_that_name_different_people_close_the_task_and_the_refusal_names_the_task_and_both_assignees`, `gate::a_second_assignment_to_a_different_person_is_refused_and_the_refusal_names_the_task_and_both_assignees` |
| 8 | With the key at its default, `tasks.ask` whose text asks for a password is refused and names the key; a Member cannot switch the key, the Owner can, and the switch leaves a row in the list of changes | PASSED. The member is first given the power to set Settings and changes a normal key, so the refusal is the risky mark's (`setting.risky_needs_owner`), not a missing power | `gate::with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can` |
| 9 | A whole-vault archive and restore brings back a settled ask with its answers and its settlement | NOT PASSED, not walked: no helper of the one test set-up archives a vault and opens a fresh folder from the archive (TASK-RESTORE) | none |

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
| The brief (PORT) | `TV/brief.rs`, `brief_history.rs` | 680 | `forms::Brief`, `rows::Meta` | about 40 | PART: the six parts are kept in the task entity's small facts; revisions wait for TASK-DOC |
| The ask's rule (PORT) | `TV/ask_types.rs` and folder, `ask_settlement.rs` and folder, `ask_guard.rs` | 2,217 | `src/ask_rule.rs` | 228 | ported from the reducers; ask classes are not carried (below) |
| The guard on an ask's text (PORT) | `TV/ask_label_guard.rs` | 205 | `src/ask_label_guard.rs` | 87 | ported whole: the table of kinds, the function words, the matching |
| The consult's answer (PORT) | `TV/consult_result.rs`, `consult_payload.rs`, `setting_keys.rs` | 514 | `src/consult.rs` | 194 with its tests | ported by a second builder and merged; the recovery menu is read by no verb yet |
| The state as a read (PORT) | `TV/terminal_state.rs`, `scheduling.rs`, `route_receipts.rs` | 427 | `src/state.rs` | 159 | ported; second reading owed |
| The refusal dial (PORT) | `TV/refusal.rs`, `crates/oneiron/src/agent_def/refusal.rs` | 335 | `src/refusal.rs` | 151 with its tests | ported by a second builder and merged; the default by the kind of vault waits for TASK-VAULT-KIND |
| Open asks of a person (PORT) | `crates/oneiron/src/human_task/open_asks.rs` | 241 | `tasks.list` with `asked` | about 10 | compared with the old file: both families (the open asks that name the person, the open tasks assigned to them), read from the tasks, nothing stored; a row that does not read is counted (`TasksSeen::unreadable`). Not kept: "no cap on how many" (one read walks at most 4,096 tasks of a place and says `more`) |
| Watcher tasks (PORT) | `TV/watch_task.rs` | 154 | `moves.rs` (`watch`, the arming and the two refusals in `create`) | about 25 | compared with the old file: one armed job for the due time; a watcher with no due time or with an assignee is refused; a cancelled or ended watcher is left alone; its result names nothing |
| Habits, check-ins, the role tree (PORT) | `crates/oneiron/src/habit.rs`, `memory/structural/productivity.rs` | 469 | `src/tree.rs`, `moves.rs` (`checkin`) | 76 and about 25 | the nesting matrix and the streak's fold as the old code has them |
| The port `tasks.tracker` (new; the old mirror's files are the pack `linear`'s) | none | 0 | `src/body/tracker.rs` | 51 | the hearing job and the call of the one filler |
| The declaration, the row, the forms (REWRITE) | `TV/mod.rs`, `verb_kind.rs`, `consts.rs`, `wire_decode.rs`, `wire_encode.rs`, `create_spec.rs` | 2,159 | `src/lib.rs`, `declaration.rs`, `forms.rs` | 784 | done |
| Create, propose, re-hang (REWRITE) | `TV/create_*.rs`, `proposal_create.rs`, `subproject.rs` | 2,319 | `moves.rs` (`create`) | about 30 | create is built; a proposal is the core's rule; the hook `tasks.rehang` is NOT built |
| The ask as a child task (REWRITE) | `TV/ask_facade*`, `ask_record*`, `ask_effect.rs`, `ask_intent.rs`, `ask_policy.rs`, `ask_preflight.rs`, `project_ask.rs`, `attendee_answer.rs` | 5,072 | `src/body/ask.rs` | 150 | done: one answer row for each word, one settlement expecting none, the cutoff as one armed job |
| The consult as an ask between agents (REWRITE) | `TV/consult_ladder_facade*`, `consult_assignee_wait.rs`, `consult_fanout_facade.rs`, `context_board/consult_result.rs` | 1,538 | `ask.rs` (`consult`), `src/consult.rs` | about 10 | done: an ask with two options, an answer with evidence or "I cannot tell", "no answer came" at the cutoff |
| The TASKS section (REWRITE) | `TV/presence_*.rs`, `board_task.rs`, `room_thread.rs`, `context_board/tasks/`, `task_kind.rs` | 3,294 | `src/body/section.rs` | 180 | PART: typed rows, counts, the layout's filters; the cases of `presence_scan.rs` were not walked |
| In all | | 29,890 | the crate, tests apart | 3,020 | |

### The numbered fixes of the old move files (an inventory for the second reading)

The old files of the moves hold about sixty numbered fix comments. Sorted by what one line of each says; none was
walked as a case yet but the ones marked "kept":
- kept here: 22121 (a watcher queues no work and its result names nothing), 4749 (a due time), 5908 (the open asks
  of a person are read from the tasks), 7209 (an ask's rows take the cut its task takes: the place), 3694 (a try
  that failed leaves the same task standing).
- changed by the design: 3153 and 9001 (a redo was a NEW task copied from the old; now the same task with a new
  Assigned that names the result set aside), 9005, 8077 and 11106 (a brief's revisions and pins: TASK-DOC).
- the core's now (receipts, replay keys, leases, proposals, wakes): 9002, 3270, 3272, 5079, 12195, 6867, 4391, 9000,
  10179, 10180, 11618, 11806, 11807, 3273, 8946, 5080, 8192, 1140.
- another pack's or dropped by the brief: 5993 (commitments), 4706 (a world-privacy request: Check-in's), 7494 (the
  relay of an answer), 7208 and 7212 (the follow-up cursor: the Dreamer's).
- not sorted: 10183 (strict verified reuse of a done-means answer), 10184, 10185, 1877, 5349, 7083, 11921.

The REFUSALS of the old move files were listed and compared at the end of the first run. Kept: a task's line is not
blank; a due time and an ask's "until" are in the future; a failure names its cause and a give-back its reason; only
a milestone parents a task; a parent that is no stored task is refused; only the holder reports. Not kept, on
purpose: "completed at is later than the engine's clock" (the moment is the act's); the spend of a consult and a
delegation's peer (another pack's). Found there and not built: the old report carried a brief's revision and a title's
edit; no verb changes a task's line or brief here yet (a ruling is asked).

## What stays after an erase, and why

Nothing of a task's own: the Owner's erase of a task takes its entity (the line, the brief and, for an ask, its
form), and with it every row of the pack keyed by the task's id (`erased_with`): facts, results, reports, answers,
the settlement, the streak. The test scans every stored row for the line's, the brief's, a report's and a result's
words with the body switched off. What does stay:
- A CHILD of an erased task (an ask asked for it, a habit's check-ins, a milestone's tasks) is a task of its own and
  stays, with a parent that is gone; a tree shows it at the top. The pick "cascade or promote" is TASK-DEL.
- The core's own rows that hold the erased id (receipt lines, marks): ruled as intended, an id is a fingerprint.
- A write of this pack answers ids, counts and states, never text, so the answer the Gate keeps holds no word.

## What is NOT done, each with its reason

- The refusal dial's default "by the kind of vault" (the key's default word `by_vault_kind`) reads as a WORK vault's
  for a logistics task: voice. The kind of the vault and the domain of a task are no values a body can read
  (TASK-VAULT-KIND), so a personal vault's bond does not default to veto yet. A level the key holds is obeyed.
- A SECOND READING of the five modules the pack's first builder ported (`facts`, `state`, `tree`, `ask_rule`,
  `ask_label_guard`) against the old files. Not carried, on purpose or for want of a
  carrier: ask CLASSES (`TaskAskClass`: governance, allowed and required people, required sources, disclosure,
  fallback; with them the old rule that a governance ask cannot default to "proceed"); the sources of a word
  (human over companion over executor); an acknowledgement's "answered heads" (no verb writes an acknowledgement
  yet, the time rule is kept); the binding generations of a consult's parties are ported as a value and read by no
  code; "a decision beats a timeout at the same instant", which is now Replica's merge of the one settlement row.
- The old files of the moves (9,101 lines) were not compared line by line: the moves are built from the design's
  table. The cases of `TV/tests/cancel.rs`, `board_ack.rs` and `create_admission.rs` are not walked.
- The roster: "only someone on the project's roster is named or holds" is not checked at assign, accept and finish,
  only the task's owner manages it (not the project's lead), and no partner is written (TASK-ROSTER).
- A person's hold is not a try of Run's (G4), and the Accepted fact names no machine (TASK-MACHINE).
- `tasks.wait` records the block and parks no run (TASK-PARK). After a give-back of a TAKEN task the task reads as
  assigned to the one who took it, not as open (the take's own Assigned fact stands).
- The hook `tasks.rehang` is not built: it leans on Project's confirm, whose names are not published.
- Three declared keys are read by no code yet: `tasks.partner` (TASK-ROSTER), `tasks.ask.remind_after` (a notice
  that is no ask: G84), `tasks.consult.expiry_recovery` (what a lapsed consult offers its asker is a notice too).
  Two declared error words end no refusal yet: `tasks.not_on_roster` (TASK-ROSTER) and `tasks.not_built` (every verb
  is built now; the word stays because it is published). The fifteen receipt words of the brief are declared and
  named by no code: a receipt is the Gate's.
- A telling of the tracker's filler that is held or refused is not told again until the task changes again: the
  stretch is acknowledged all the same, so that one refusal does not have every stretch told again for ever.
- The audience of an ask: every reader of the place reads an ask's words through `tasks.get`; "shows to the asker"
  waits for a power over one's own rows (G82). `tasks.answer` is refused to all but those asked, and the owner's
  moves to all but the owner (`CHOICE[TASK-G5]`).
- The five group powers of the design are not declared: a power is a verb's own name.
- Sentence 9 and the children of sentence 6 (above).

## The names other packs lean on

Every verb acts at the call's place; its power is its own name; postcard, fields in the order of `src/forms.rs`.
- Verbs: `tasks.create` (`CreateArgs` to `Created`), `tasks.assign`, `tasks.reassign` (`AssignArgs` to `Moved`),
  `tasks.accept`, `tasks.take` (`TaskRef` to `Moved`), `tasks.decline`, `tasks.give_back`, `tasks.refuse`,
  `tasks.redo`, `tasks.fail`, `tasks.cancel` (`NoteArgs` to `Moved`), `tasks.report` (`ReportArgs` to `Moved`),
  `tasks.finish` (`FinishArgs` to `Moved`), `tasks.ask` (`AskArgs` to `Asked`), `tasks.consult` (`ConsultArgs` to
  `Asked`), `tasks.ask.withdraw` (`TaskRef` to `Moved`), `tasks.answer` (`AnswerArgs` to `Answered`), `tasks.wait`
  (`WaitArgs` to `Moved`), `tasks.checkin` (`CheckinArgs` to `CheckedIn`), `tasks.get` (`TaskRef` to `TaskSeen`),
  `tasks.list` (`ListArgs` to `TasksSeen`), `tasks.tree` (`TreeArgs` to `TasksSeen`).
- Kinds others hear: `tasks.task` (an Entity of Memory's; its key is the task's id), `tasks.fact` (`FactRow`) and
  `tasks.result` (`ResultRow`), plain tables keyed by the task's 33 stored bytes, `/`, the row's own 33 bytes, in the
  stored form by name. A hearer takes the task's id from the key and calls `tasks.get`.
- The port `tasks.tracker`, one operation `tasks.tracker.changed` (inside the vault; request `TrackerChanged`, answer
  `TrackerTold`), filled by the pack the RISKY key `tasks.tracker.filler` names and called by the pack's own hearing
  job `tasks.tracker.tell` at the vault's level, for each task that changed. A change from outside is a call of the
  verbs above. Proved with a fixture filler (`tests/tasks/tracker_filler.rs`,
  `owed::a_changed_task_is_told_to_the_one_pack_the_owners_risky_key_names_and_to_nobody_while_it_names_none`).
- The entry `tasks.board_section` fills `board.section` of the pack `board` with typed rows.
- The stand-in of the tests: none of an outside service (the pack makes no request outside). `board_caller` is a
  pack-shaped fixture for the board's port, spelt from that pack's published names.

## Points (`id | kind | weight | one line`)

tasks-1 | CONTRACT-GAP | medium | A body writes an entity's text document and cannot read it back (TASK-DOC): the brief sits in the entity's small facts.
tasks-2 | SILENT | medium | A put over a row that stands in a table with a reader rule is refused `memory.not_shown` unless the act's view gave the row by its key first: every draft of this pack reads its key first.
tasks-3 | CROSS-NOTION | medium | A pack that calls a filler narrows the filler's view by its own Grant: a board that holds no `memory.read` is answered an empty TASKS section.
tasks-4 | CONTRADICTION | medium | The brief says Record for facts, results, reports, answers and settlements; built as plain tables keyed by the task's id and named in its `erased_with`, because a record that names the task as a source goes with an erase only, and a delete must take them too.
tasks-5 | CONTRACT-GAP | light | A refusal carries a word and one sentence: "the task and both assignees as typed fields" are ids in the sentence.
tasks-7 | SILENT | medium | A filler's row about a task, keyed by the task's id, cannot be written again once the task is erased (the put is refused): told "gone", a filler deletes that row. The fixture does, and the names say so.
tasks-8 | CONTRADICTION | light | The key `tasks.tracker.filler` is not in the brief; it is marked risky because the pack it names is handed every changed task with its text.
tasks-6 | SILENT | light | The first `cargo test` of a fresh worktree took 2 min 47 s on the builders' machine: the warm build folder held no test build of the test set-up.
