# pack-tasks

`cargo check -p pack-tasks` after a one-line edit: 0.59 to 0.68 s. `cargo test -p pack-tasks`: 4.4 to 5.7 s (58 tests: 34 of
the declaration and the pure parts, 24 through the base host). Lines of Rust: 5,174, of which 3,409 are code and 1,765
tests. Measured on the builders' machine with `tools/crate_seconds.sh pack-tasks` (twice) and `tools/check_budget.py`,
at the end of the second run, while many other builds ran (load about 45).

The tasks pack: a piece of work kept as a promise. One row with a role (task, goal, milestone, habit, check-in,
ask), the facts of who owns it, who it is assigned to and who holds it, its results, and its questions to people. A
task's state is READ from its facts, its results and its reports; it is stored nowhere. Built in two runs: the first build, then a mend run after a second reader read
it (its lines and what became of each are in that run's hand-in). Every declared verb runs.

## Its gate, sentence by sentence

| # | Sentence | State | Test (`tests/tasks/`) |
| --- | --- | --- | --- |
| 1 | Create, assign, accept by a person and finish: `tasks.get` reads done, the result names its try, and the try is closed in the commit of the result | PASSED IN PART. Passed, on the STORED rows as well as on the read: one stored result that names the try, the one stored Accepted fact it names, no other row that closes it. NOT PASSED: "the try is closed in the commit of the result" as a try of the core's. The core's declared work is run by the core alone (its entry is `Callers::CoreOnly`, with tries and a back-off) and cannot carry a try a PERSON holds (G4), so the try is this pack's own fact and is closed BECAUSE a result names it: true by the pack's own rule, not counted | `gate::create_assign_accept_by_a_person_and_finish_get_reads_done_the_result_names_its_try_and_the_try_is_closed_with_the_result` |
| 2 | Two members take one open task: one holds it, the other is refused and told who holds it | PASSED, on one machine and on two that have not met: when the two takes meet, the first by the Gate's stamp (then the fact's id) holds on both machines, the other reads "held by", nothing forks, and the owner's Assigned stands over a take | `gate::two_members_take_one_open_task_one_holds_it_and_the_other_is_refused_and_told_who_holds_it`, `two_machines::two_takes_on_two_machines_that_have_not_met_are_told_apart_by_the_stamp_one_holds_the_other_reads_held_by_and_the_owners_assigned_stands_over_a_take` |
| 3 | An ask to two people under "first" settles once at the first answer; a later word is kept and changes nothing; after a close, a reopen and a tick past "until" there is still one settlement | PASSED, on one machine and on two that settled the same ask apart (two answers; an answer here and the cutoff there): after the exchange both read the ONE settlement the stamped words give and each holds one settlement row, the same on both | `gate::an_ask_to_two_people_under_first_settles_once_at_the_first_answer_a_later_word_is_kept_and_changes_nothing_and_after_a_reopen_and_a_tick_past_until_there_is_still_one_settlement`, `two_machines::an_ask_settled_apart_on_two_machines_reads_one_settlement_of_one_body_on_both_once_they_have_exchanged` |
| 4 | An ask nobody answers settles once by the asker's `default` at the first tick past "until", also when the vault was closed at that moment; a second tick writes nothing | PASSED: the settlement is written by the pack's own armed job with no ask. It is the pack's own act, not "the asker's own act": the mode such an act meets is G10. The set clock of the test set-up moves only with a tick, so "closed at that moment" is a close and a reopen before the first tick past "until" | `gate::an_ask_nobody_answers_settles_once_by_the_askers_default_at_the_first_tick_past_until_also_when_the_vault_was_closed_at_that_moment_and_a_second_tick_writes_nothing` |
| 5 | A reader with no Grant at the project sees neither the task nor its ask in `tasks.list`, `tasks.tree` or the rows given to `board.section` | PASSED for the list, the tree and the rows this pack's entry answers through the port. The board's half is asked as the port is called, by a fixture of the tests that offers `board.section` with the board pack's published forms (`tests/tasks/board_caller.rs`), AT the project, for a reader NAMED on both rows who holds the fixture's one power (given by hand) and no read at the project: no row, no count. The control is the same reader once he is a member: both rows. RESERVE: the board pack itself has not landed; its own second read of each row's key is not walked | `gate::a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree`, `gate::a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section` |
| 6 | Memory's delete of a task with "cascade" removes its children, facts, results, reports, answers and settlement; with "promote" the children stay under its parent | PART. PASSED for the task's facts, results and reports and an ask's answers and settlement. NOT PASSED for the children: the core's delete takes no pick for them (TASK-DEL) | `gate::memorys_delete_of_a_task_removes_its_facts_results_and_reports_and_of_an_ask_its_answers_and_settlement` |
| 7 | Two Assigned facts that name different people close the task, and the refusal names the task and both assignees | PASSED, both ways: two paired machines that had not met, and a second assignment refused before it commits on one machine | `gate::two_assigned_facts_that_name_different_people_close_the_task_and_the_refusal_names_the_task_and_both_assignees`, `gate::a_second_assignment_to_a_different_person_is_refused_and_the_refusal_names_the_task_and_both_assignees` |
| 8 | With the key at its default, `tasks.ask` whose text asks for a password is refused and names the key; a Member cannot switch the key, the Owner can, and the switch leaves a row in the list of changes | PASSED. The member is first given the power to set Settings and changes a normal key, so the refusal is the risky mark's (`setting.risky_needs_owner`), not a missing power | `gate::with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can` |
| 9 | A whole-vault archive and restore brings back a settled ask with its answers and its settlement | PASSED: the Owner's archive is brought in on a new machine; the ask's entity, its facts, both answers and the one settlement come back byte for byte (read by the scan: the restored copy keeps no key of the Owner's) | `gate::a_whole_vault_archive_and_restore_brings_back_a_settled_ask_with_its_answers_and_its_settlement` |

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
| The brief (PORT) | `TV/brief.rs`, `brief_history.rs` | 680 | `src/revisions.rs`, `moves.rs` (`revise`, `brief`), `forms::Brief` | 61 and about 60 | done: the brief is the text document of the task's entity and sits nowhere else; `tasks.revise` appends a revision, `tasks.brief` reads one by its number; the pins of the old files are not carried (Memory's edits are the history) |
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
- A CHILD of an erased task (an ask asked for it, a habit's check-ins, a milestone's tasks) is a task of its own and
  stays, with a parent that is gone; a tree shows it at the top. The pick "cascade or promote" is TASK-DEL.
- The core's own rows that hold the erased id (receipt lines, marks): ruled as intended, an id is a fingerprint.
- A write of this pack answers ids, counts and states, never text, so the answer the Gate keeps holds no word.

## What is NOT done, each with its reason

- The refusal dial's default "by the kind of vault" (the key's default word `by_vault_kind`) reads as a WORK vault's
  for a logistics task: voice, on every vault. THE OLD RULE IT LEAVES OUT (`crates/oneiron/src/agent_def/refusal.rs`): in
  a personal vault and in a bond the default is veto, so an agent's refusal gives the task back. The kind of the
  vault and the domain of a task are no values a body can read (TASK-VAULT-KIND, filed). A level the key holds is
  obeyed: until the need lands the Owner of a personal vault sets `tasks.refusal` to `veto`.
- THE SECOND READING OF THE PORTS against the old files, as far as it came in the second run. Compared to the end:
  `TV/ask_settlement/reducers.rs` (269 lines) and `TV/ask_label_guard.rs` (205). Read in part: `TV/ask_settlement.rs`
  (lines 226 to 428 and 652 to 707 of 707: when a cut is made, what it records, and the check of a stored
  settlement, which the old code made by reducing its evidence AGAIN, as the fold here does at every read) and
  `task_authority/mod.rs` (the fold itself:
  lines 1 to 43, 196 to 300, 339 to 463 and 884 to 1,014 of 1,016) beside `src/facts.rs`. NOT REACHED: the rest of
  `ask_settlement.rs`, `TV/ask_guard.rs` (517; its header and its list of functions only), the rest of
  `task_authority/mod.rs` (the fact's stored form and its writing door, the suppressed and removed carriers), and
  `state`, `tree`. The next reader starts with those.
  FOUND IN THE OLD FOLD AND NOT MENDED (a ruling is asked, L35): the old read of a task's facts was STRICT: a row
  that claims to be a fact and is malformed, or whose body names another task, FAILED THE READ CLOSED, and a fact
  this vault never admitted was "not a fact never made". Here such a row is skipped ("a row that proves nothing
  moves nothing"): it gives nobody a power, but a Cancelled fact that does not read is not seen, and a build that
  does not know a later fact reads another state than one that does. Also different, by the lead's ruling: of two
  ACCEPTS the old fold let the latest stand; of two TAKES the first by the stamp holds here (within one assignee
  the latest try still stands).
  Found and mended: WHEN an ask settles (only "first" at the first word; every other rule when all asked have
  spoken, or at "until"), so a tie is a tie whichever word came first.
  Found and NOT carried, each for want of a place in the published form of an ask (a line for the lead, L28): the
  electorate `of` (a subset of those asked that a rule or a need counts); `on_disagree` (the branch and the surface
  a tie or a split "no" takes: here the settlement says `Conflict` or `No` and the asker's `default` is in the form);
  a confirmation's "reject" read as `No`; a STALE ask (its basis changed: it closed as hold). Not carried, on purpose
  or for want of a carrier, as the first run said: ask CLASSES (`TaskAskClass`: governance, allowed and required
  people, required sources, disclosure, fallback; with them the old rule that a governance ask cannot default to
  "proceed"); the sources of a word (human over companion over executor: here a word is its proved writer's); an
  acknowledgement's "answered heads" (no verb writes an acknowledgement yet, the time rule is kept).
  REPLACED BY THE LEAD'S RULING: the old code let ONE machine settle an ask ("one admission node closes a revision",
  `ask_record::owns_revision`); here every machine reads the settlement from the stamped words, so two machines
  that settled apart agree once they hold the same rows. A machine's reading can therefore CHANGE when a word with
  an earlier stamp arrives from another machine. The binding generations of a consult's parties were dead code
  and are out until a verb reads them.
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
  is built now; the word stays because it is published). Of the brief's fifteen receipt words fourteen are declared and
  SAID by the verbs since the second run (`Answer::ending_in`); `tasks.proposed` is not declared: a proposal is the
  core's and no code of this pack says it.
- A telling of the tracker's filler that is held or refused is not told again until the task changes again: the
  stretch is acknowledged all the same, so that one refusal does not have every stretch told again for ever.
- The audience of an ask: every reader of the place reads an ask's words through `tasks.get`; "shows to the asker"
  waits for a power over one's own rows (G82). `tasks.answer` is refused to all but those asked, and the owner's
  moves to all but the owner (`CHOICE[TASK-G5]`).
- The five group powers of the design are not declared: a power is a verb's own name.
- The children of sentence 6 (above).
- `tasks.cancel` leaves the task's open asks open, with their cutoffs armed: the old moves left them too
  (`TV/query_facade/cancel_effect.rs` stops a task's live tries and writes the Cancelled fact, nothing else), and the
  lead ruled to leave what the old code left. Each such ask settles by its own rule or its asker's default.
- A filler of `tasks.tracker` cannot write its own row AT THE TASK'S PLACE: its entry runs inside this pack's
  hearing job at the vault's level, and a put at the task's place is refused `gate.outside_the_place` (walked with
  the fixture). The request names the task's place (`TrackerChanged::place`); a port call that names the place of
  its fill is the need TASK-FILL-PLACE. Until then a filler's row sits at the vault's level and keeps the place.
- The walk's ceilings (4,096 tasks loaded by one `tasks.list`, 65,536 by a tree or a section, 1,048,576 rows
  passed) are not walked by a test: a door test of hundreds of calls is not written. The cursor itself is proved
  with the count's cut, which answers the same `next`.
- One person who revises ONE brief on two machines that have not met: both make the same revision number and
  Memory keeps one of the two edits (the core's open limit for a document edited apart). Not built around.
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
- Kinds others hear: `tasks.task` (an Entity of Memory's; its key is the task's id), `tasks.fact` (`FactRow`) and
  `tasks.result` (`ResultRow`), plain tables keyed by the task's 33 stored bytes, `/`, the row's own 33 bytes, in the
  stored form by name. A hearer takes the task's id from the key and calls `tasks.get`.
- The port `tasks.tracker`, one operation `tasks.tracker.changed` (inside the vault; request `TrackerChanged`, answer
  `TrackerTold`), filled by the pack the RISKY key `tasks.tracker.filler` names and called by the pack's own hearing
  job `tasks.tracker.tell` at the vault's level, for each task that changed. A change from outside is a call of the
  verbs above. Proved with a fixture filler (`tests/tasks/tracker_filler.rs`,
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
- The stand-in of the tests: none of an outside service (the pack makes no request outside). `board_caller` is a
  pack-shaped fixture for the board's port, spelt from that pack's published names.

## Points (`id | kind | weight | one line`)

tasks-1 | CONTRACT-GAP | medium | ANSWERED by the core (`read_document`): the brief is the entity's document now. What stays: a body reads the document whole, so every revision is kept in the newest text (each of Memory's edits holds all earlier revisions again).
tasks-9 | CONTRACT-GAP | medium | A port call cannot name the place of its fill: a filler called from a job at the vault's level cannot write at the row's place (`gate.outside_the_place`). Need TASK-FILL-PLACE.
tasks-10 | CONTRACT-GAP | light | A body cannot tell that its caller is the vault's Owner: the old rule "the vault owner may force a cancel" is a verb of its own that no role preset holds.
tasks-2 | SILENT | medium | A put over a row that stands in a table with a reader rule is refused `memory.not_shown` unless the act's view gave the row by its key first: every draft of this pack reads its key first.
tasks-3 | CROSS-NOTION | medium | A pack that calls a filler narrows the filler's view by its own Grant: a board that holds no `memory.read` is answered an empty TASKS section.
tasks-4 | CONTRADICTION | medium | The brief says Record for facts, results, reports, answers and settlements; built as plain tables keyed by the task's id and named in its `erased_with`, because a record that names the task as a source goes with an erase only, and a delete must take them too.
tasks-5 | CONTRACT-GAP | light | A refusal carries a word and one sentence: "the task and both assignees as typed fields" are ids in the sentence.
tasks-7 | SILENT | medium | A filler's row about a task, keyed by the task's id, cannot be written again once the task is erased (the put is refused): told "gone", a filler deletes that row. The fixture does, and the names say so.
tasks-8 | CONTRADICTION | light | The key `tasks.tracker.filler` is not in the brief; it is marked risky because the pack it names is handed every changed task with its text.
tasks-6 | SILENT | light | The first `cargo test` of a fresh worktree took 2 min 47 s on the builders' machine: the warm build folder held no test build of the test set-up.
