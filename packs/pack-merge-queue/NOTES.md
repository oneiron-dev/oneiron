# The merge queue (`pack-merge-queue`, pack name `queue`): notes of its first build and of the mend run after it

- Lines of Rust: about 3,440 code and about 2,140 tests (1,110 beside the code, 1,030 through the base host); 5,554
  in all by `tools/check_budget.py`. The old code it stands for: 12,565 lines of the brief's row, and about 2,700 more that the brief
  hands to this pack (the contract oracle, the reconciliation task, the symbol lease): the table below.
- `cargo check -p pack-merge-queue` after a one-line edit: 0.49 to 0.56 s (three runs of `tools/crate_seconds.sh`
  on the builders' machine, under load). Its tests: 4.3 to 11.8 s with the build at 45 tests; 66 tests at the tip, 1.7 to 4.2 s of running.
  The first check with the outside crate `similar` 2.7.0: 1.8 s; the first build of the tests with it: 9.7 s.
  `serde_json` is the workspace's own dependency; the build of the tests after it was named: 13.6 s.
- Files opened outside the crate: about 75 (the guide and the rules, the brief and four other briefs, three
  published names files, the core's news pages, two landed packs and the example packs, the files of
  `core-pack-api`, `core-rows`, `core-decls` and `proofs-host` whose signatures the code calls, and about 25 old
  files of the table below), about 30 of them only through a search.

## The second run: mends after a second reading (this section is newer than the rest; where they differ, it holds)

A second reader read the first build line by line (2 heavy lines, 10 middle, 4 light). This run merged the core's
newer base, checked each line in the code, mended it with a test and looked for its twins. Numbers at this tip:
6,089 lines by `tools/check_budget.py` (this run: +380 -159 of code, +318 -42 of tests); the check after a one-line
edit 0.50 to 0.77 s; 75 tests (45 beside the code, 30 through the base host) in about 6 s under load.

What changed in the rules:
- A BATCH WHOSE BASE MOVED NEEDS A NEW BASE (the old driver's hold of that name). When the head does not name the
  commit a landing expects, the batch ENDS and its changes wait for a person with the reason `needs_new_base`;
  nothing is rebased, and the next step goes on with the line. Before, the batch stayed staged, was picked again at
  every step and stopped the repository's queue for good. A person's landing of an unchecked change that no row
  holds yet keeps the older answer (the change waits and says `base_moved`).
- NOTHING IS FORMED BESIDE A BATCH THAT WAITS. A new batch takes its base from the head the line reached, so no
  batch is formed while one is queued, staged, ready, or quarantined with its survivors undecided. A change that
  enters meanwhile stays queued; if green moved past the commit it was made on, it waits with `base_moved`, and its
  writer withdraws it and enters it again on the new commit (the entry takes the new arguments now).
- A ROLL-BACK ENDS THE BATCHES THAT WAIT IN LINE, in its own commit, and queues their changes again: they were
  formed on a head that is no longer the head.
- A LANDING SAYS HOW FAR THE HEAD GOT. The head moves through one prefix at a time, each by a nested act that is
  applied apart. `BatchRow::landed_through` counts the changes the head carries. A move that is held or refused at
  prefix k writes that the head stands at k-1 (`landed`, `landed_through`, the carried changes as landed) and why
  the rest wait (`landing_held`, `landing_refused`); the next step starts at prefix k. A pointer that moved after a
  prefix landed ends the batch as landed with what the head carries; the rest need a new base.
- GREEN'S POINTER THAT MOVED HOLDS GREEN, NOT THE STEP (a twin of the first line, found here): the refusal of the
  green advance, or of the roll-back after a failed slow check, ended every later step of the repository.
- THE MEMBER'S PRESET is the entry and the read. Every other verb is the Owner's or a Grant's.
- `queue.hold.clear` releases a hold whoever declared it (in no preset). `queue.hold.release` stays the declarer's
  alone. A hold of a try whose change a batch already took keeps nobody waiting. The old lease's clock (a hold that
  expires) is NOT carried: the design gives the hold no clock and ends it with its try (need G89).
- `queue.review` = `review` needs the critics' verdict before a landing: a standing verdict on the batch's full
  path whose accepting votes reach `queue.review.critics`; else the change waits with `review_held`.
- A RECORDED CHECK IS DATA: the row says "fence not proved" whatever the caller says, so `queue.check.reuse`
  answers "none" until a fence is proved by the runner's own answer; a verdict's id holds its caller, so nobody
  writes over a peer's row by naming the peer's try.
- A CHECK'S NAMED OUTPUTS ARE KEPT (rows of `queue.contract`, the bytes as large bytes) and read by
  `queue.contract.output`, cut to the caller's view. The queue holds an output only for a tree one of its own
  checks answered for: none for a tree it never checked (a repository's first commit).
- A CHECK'S LOG IS A RECORD OF MEMORY'S (kind `queue.verdict_log`, in Memory's own record table, not indexed,
  source "tool output", written from the repository's row); the verdict's row keeps the record's id and the log's
  length. Only the readers of the repository are given it, read through the core's own `memory.read_row`: the
  Owner and a member of the project for a repository they may read, nobody but the Owner for a sealed one, nobody
  in another place. An erase of the repository takes its words with the body switched off: a scan of every stored
  row finds the log's words in Memory's tables before and nowhere after. A verdict put again gets a record of its
  own (a record's words are not replaced); a log that is not UTF-8 is kept as text with the unreadable bytes
  replaced. No verb of the queue answers a log.
- Done acts end in their receipt words (the base has `Answer::ending_in` now).
- The step reads the verdicts it owes by their keys, and works out the order of commits over a map.

The gate after this run, where it differs from the table below:
- 1: the receipts' half is PASSED on the queue's side (`queue.staged`, `queue.landed`, `queue.green`, in order, in
  the first sentence's test). Still NOT PASSED as a whole: waits for the pack of commits and trees; G10.
- 4, second clause: PASSED more strongly: the member holds the landing and the commit's power; the commit is
  recorded and the refusal names `code.pointer.advance`.
- 5: the held half is still NOT PASSED (MQ-N4): a held move that a person approves later moves the head without
  the queue; the rows are true up to the held move.
  `a_landing_refused_at_the_second_prefix_says_how_far_the_head_got_and_the_next_step_lands_the_rest_once`.
- 6: PASSED with a batch stored and a head named when the outsider reads; the outsider holds the power in another
  place. A reader INSIDE the project who holds the power and is not shown the repository (it is sealed) is given
  no row either: `a_member_of_the_project_who_is_not_shown_the_repository_gets_no_row_of_its_queue_from_queue_status`.
- 7: also proved for the verdicts of the queue's own checks and the rows of `queue.contract`
  (`an_erase_of_the_repository_takes_the_verdicts_of_its_checks_and_their_named_outputs_with_the_body_switched_off`).
  The LOGS are proved now: the same test scans every stored row for the log's words, before and after.
  Still NOT PASSED: MQ-N2, and MQ-N5 for a named output's bytes (no test can scan stored large bytes).
- 9: NOT PASSED, and less is claimed than before: no reuse happens at all until a try (MQ-N1) and a fence (the
  runner, G23) are proved.
  `a_recorded_check_keeps_names_and_one_digest_is_bound_to_its_caller_and_is_reused_for_no_other_try_while_no_fence_is_proved`.
- New doors: `a_head_that_moved_under_a_staged_batch_ends_the_batch_its_change_says_it_needs_a_new_base_and_the_line_moves_on`,
  `no_batch_is_formed_beside_a_batch_that_waits_and_the_later_change_is_staged_on_the_head_the_first_reached`,
  `a_green_pointer_that_moved_under_a_landed_batch_holds_green_and_the_line_still_lands_the_next_change`,
  `under_review_a_passed_change_lands_only_when_its_verdict_counts_as_many_accepting_critics_as_the_setting_asks`,
  `a_checks_named_output_is_kept_for_its_tree_and_read_back_only_by_a_caller_who_is_shown_the_repository`,
  `a_checks_log_is_a_record_of_memorys_that_only_the_readers_of_its_repository_are_given`.

NOT done in this run, each with its reason:
- A NAMED OUTPUT AS A RECORD OF MEMORY'S. A check's log is a record now (above); a named output is still large
  bytes of its row of `queue.contract`. That row is written from the repository's row: the view gives it to the
  repository's readers and an erase of the repository takes it with its bytes (the guide, part 3, rows), but no
  test can scan stored large bytes (need MQ-N5). An output is bytes with a status, not text: a record would keep
  it changed. Left for a ruling.
- BOUNDED READS, the rest: a step and `queue.status` still scan every batch and proposal of the repository (the
  verdicts are read by key now). Leaving ended rows behind a key that a prefix scan skips means moving a row to
  another key, that is a delete, and a deleted row comes back from a second machine today. The other way is one
  row for the line (the ids of the batches that wait and of those landed and not green): a list kept by the body.
- A queue that cannot read a pointer cannot tell "another holder moved it" from "my own held move was approved
  later": it ends the batch (head) or holds green. It needs the commit pack's read of a pointer.
- Receipt words `queue.held` and `queue.no_check` end the step that holds a change or finds no check named;
  `queue.reused` ends a reuse, which cannot happen today. The keys `queue.blame.after` and
  `queue.contract.fails_on` are declared and read by no code yet (the blame count and the contract comparison wait
  for the commit pack).

## What the pack is, as built

A change enters with `queue.enter`. The queue's own work (`queue.step`, declared work with its tries; one piece for
each act that owes a step) takes one step of the repository at a time: it forms a batch from the queued proposals in
the order the holds give, stages every path of the batch (`code.commit.record`), asks the filler of each item of
`queue.checks.fast` for a verdict through the port `queue.check`, reads the agreement of every path, lands
(`code.pointer.advance` of the head, one landed prefix at a time, each expecting the commit before), asks the slow
checks on the landed tree and lets green follow. A red batch is halved over its staged paths until the bad change is
found; that change goes back to its writer with the failing verdict and the survivors are queued again. The step
runs no command, writes no pointer row and approves nothing.

The modules of rules over values (no row, no view, no clock, no Setting inside): `staging`, `composition`,
`batch_split`, `diagnosis`, `survivors` (ported by a second builder, merged), `check_inputs`, `checks` (ported here),
`plan`, `contract_review`, `contract_oracle` (ported by another second builder, merged). The last three are not
called by the step yet: the plan and a tree's files are read through `code.read`, which is not built.

## The gate (the brief, section 6)

`code-history`, `code-workspace` and `sandbox-runner` are not built. The rows and the two verbs of `code-history`
come from a small test pack in its place (`tests/queue/code_stand_in.rs`): a repository is an Entity of Memory's, a
pointer a row that `code.pointer.advance` moves only from the expected value (`code.pointer_moved` otherwise), a
commit an id made from its parent and its changes. Its argument forms are read from that pack's brief, one line
each, not from published forms, and no tree is folded. So every sentence that needs a real commit is NOT PASSED
("waits for the pack code-history") even where the queue's own side is proved below. The Owner's row "reversible
work never asks" stands in the tests where the queue's own step moves a pointer: on the default an act of a pack
that calls another pack's verb is held for a person (need G10).

| # | Sentence | State | Test |
|---|---|---|---|
| 1 | two changes that touch different files: one batch, the head advances twice in order, green follows the slow checks; the receipts say `landed` and `green` | NOT PASSED: waits for the pack `code-history`; G10 on the default; the receipts' words wait for the merge of the Gate's chain (the answer's ending word is not in this branch's base). The queue's side PASSED against the stand-in under the Owner's row | `two_changes_that_touch_different_files_enter_one_batch_the_head_advances_twice_in_order_and_green_follows_the_slow_check` |
| 2 | a batch of four with one bad change: three land, one is returned with its failing verdict, no check ran more often than the halving needs | NOT PASSED: waits for the pack `code-history`. The queue's side PASSED against the stand-ins: ten checks, each once (three red paths of the halving, the seven paths of the survivors) | `a_batch_of_four_with_one_bad_change_three_land_one_is_returned_with_its_failing_verdict_and_no_check_ran_twice` |
| 3 | two tries hold overlapping symbols: the second proposal is ordered behind the first, neither refused; when the first try ends its hold is gone and the order is worked out again | first half PASSED; second half NOT PASSED, G89 (a hold ends by its verb today, and the order is then worked out again) | `two_tries_hold_symbols_that_overlap_the_second_proposal_is_staged_behind_the_first_and_neither_is_refused`, `a_hold_on_symbols_is_declared_replaced_and_released_and_a_change_that_names_a_held_symbol_is_not_refused`, and the order's properties (unit) |
| 4 | the queue lands under its own Grant with no ask; a member with `queue.enter` and no power to advance the head cannot move it; `queue.land_reviewed` on a failed verdict answers `queue.red` | first clause NOT PASSED, G10 and MQ-N4 (PASSED under the Owner's row); second and third PASSED | `a_member_with_queue_enter_and_no_power_to_advance_the_pointer_cannot_move_the_head`, `queue_land_reviewed_on_a_change_with_a_failed_verdict_answers_queue_red` |
| 5 | close the vault while a check runs: the verdict is unknown, the head has not moved, the check is taken again once; a stop between the commit and the advance lands once | NOT PASSED: a repository's own command running behind the fence across a close needs G23 and the runner; no door stops the process between the commit and the advance (the body takes a nested act done before as done). The queue's side PASSED with a filler that has not decided when the vault closes: after the reopen the verdict is still "no verdict", the head has not moved, the check is asked again with no step by hand, and the batch lands once. Also PASSED: a close and a reopen between the verdict and the landing, and between the intake, the landing and green; only a ready batch whose every path passed lands, expecting the head | `closed_while_a_check_is_undecided_after_a_reopen_the_verdict_is_unknown_the_head_has_not_moved_and_the_batch_lands_once`, `only_a_ready_batch_whose_every_path_passed_lands_expecting_the_head_with_a_close_and_a_reopen_between_the_verdict_and_the_landing`, `closed_and_reopened_between_the_intake_the_landing_and_green_each_pointer_moves_once` |
| 6 | a reader who may not read the repository's project gets no proposal, verdict, log or hold from `queue.status` | PASSED for proposals, batches, verdicts and holds. No verb answers a verdict's log to anyone yet | `a_reader_who_may_not_read_the_repositorys_project_gets_no_proposal_no_verdict_and_no_hold_from_queue_status` |
| 7 | erase the repository: its proposals, batches, verdicts with their logs, holds and contracts are gone in the erase's own commit | PASSED for proposals, batches, verdicts and holds, with the body switched off, by a scan of every stored row. NOT PASSED: MQ-N2 (see "What stays"); no contract row is written yet; a log's large bytes go with their row by the core's rule and are not scanned | `an_erase_of_the_repository_takes_its_proposals_batches_verdicts_and_holds_with_the_body_switched_off` |
| 8 | a repository's command gets no connection under `queue.check.network` = `none` and the verdict names the fence; with no fence the verdict is could not run and nothing lands as a pass; after a roll-back to green every commit and returned change is readable | first part NOT PASSED: waits for the pack `sandbox-runner` (G23). "Nothing lands as a pass" and the roll-back PASSED on the queue's side | `a_check_that_could_not_run_is_no_pass_and_no_failure_and_nothing_lands`, `a_landing_is_undone_by_a_roll_back_to_green_and_every_commit_and_change_is_still_readable` |
| 9 | a run records a check: names of the environment and one digest, no value; a second run of the project reuses it and names the source try; void when the tree changed; another project gets none | PASSED on what a body can prove. NOT PASSED: MQ-N1 (that the asking try is the caller's own live try is the caller's word; a reused verdict lands nothing) | `a_run_records_a_check_and_a_second_run_of_the_same_project_reuses_it_and_names_the_source_try` |

The four every pack owes: installed and used with no step by hand
(`with_no_check_named_a_change_waits_then_the_owner_lands_it_expecting_the_head_and_green_follows_under_the_owners_row`);
close, reopen and tick (sentence 5's two tests); a second reader (sentence 6's test: the same place without the
power, another place with it); an erase with the body switched off (sentence 7's test).

Other doors: `a_change_is_entered_once_withdrawn_by_its_writer_alone_and_queued_again_by_entering_it_again`,
`a_speculation_width_of_40_is_refused_with_the_word_that_names_the_ceiling_and_nothing_is_staged`,
`a_batch_whose_commit_is_refused_is_not_staged_and_its_changes_wait_for_a_person_with_the_reason`,
`a_passed_check_that_names_a_removed_public_name_holds_the_change_for_a_person_while_the_setting_is_on`,
`a_check_that_gives_no_verdict_lands_nothing_returns_nothing_and_is_asked_again_until_its_filler_decides`,
`a_failed_slow_check_never_moves_green_rolls_the_landed_head_back_and_returns_the_change_with_its_verdict` (the two
pointers: green is not the landed head).

The split of a line longer than a mask is wide is proved on values (`batch_split`'s tests) and the order of commits
`queue.status` answers head and green by in a unit test (`commit_order`). A door through the base host needs
sixty-four changes and about two hundred acts: it ran once in this build, passed in 7 to 25 s under load, found a
fault in the status read (mended, and held by that unit test), and is not kept, because it costs more than every
other door together.

## The old lines (paths of the old repository, `wc -l`; `MQ/` is `crates/oneiron/src/merge_queue/`)

| Piece | Mark | Old | Here |
|---|---|---|---|
| staging in windows: `MQ/staging.rs`, `MQ/composition.rs`, `MQ/batch_split.rs` | PORT | 1,033 | `staging.rs` 232, `composition.rs` 193, `batch_split.rs` 94 |
| finding the bad change: `MQ/diagnosis.rs`, `MQ/survivors.rs` | PORT | 358 | `diagnosis.rs` 133, `survivors.rs` 100 |
| landing and the two pointers: `MQ/landing.rs`, `MQ/tested.rs`, `MQ/mirror_green.rs` | PORT (PART) | 1,110 | in `body/step.rs`: `land`, `green_follows`, `roll_back_the_suffix`, `land_reviewed`, about 190 lines. NOT DONE: the seal at green and the mirror's read of a green batch's evidence |
| a verdict bound to its tree and inputs: `MQ/check_inputs.rs`, `MQ/check_execute.rs`, `MQ/checks.rs`, `MQ/plan.rs` | PORT (PART) | 1,140 | `check_inputs.rs` 73, `checks.rs` 82, `plan.rs` about 190 with the old plan file's reader, `body/verdicts.rs` 134. The step does not read a plan yet |
| the contract check: `MQ/contract_review.rs`, `crates/oneiron/src/store/contract_oracle/` | PORT (PART) | 2,158 | `contract_review.rs` about 35, `contract_oracle.rs` about 250: the capture of schemas and outputs, the comparison, what fails. NOT DONE: the two readers of source (about 1,690 old lines), which fail closed |
| a real overlap becomes a task: `MQ/driver_resolution.rs`, `crates/oneiron/src/task_verb/reconciliation.rs` and its folder | PORT | 917 | NOT STARTED |
| the declaration, the five kinds, the life of a proposal: `MQ/types.rs`, `MQ/mod.rs`, `MQ/driver_types.rs`, `MQ/source_types.rs`, `MQ/tested_types.rs` | REWRITE | 402 | `declaration.rs` 144, `forms.rs` 470, `lib.rs` 173, `body/rows.rs` 95 |
| the driver as work of the pack's own: `MQ/driver.rs`, `MQ/driver_store.rs`, `MQ/run.rs`, `MQ/initialize.rs` | REWRITE (PART) | 1,606 | in `body/step.rs`: the step, `form`, `stage`, `queue_survivors`, the work's entry, about 250 lines. NOT DONE: a queue that starts only on a base whose checks all pass |
| a check as work, through the port: `MQ/check_store.rs`, `MQ/check_requests.rs`, `MQ/check_exhaust.rs` | REWRITE (PART) | 1,354 | in `body/step.rs`: `check`, `ask`, about 110 lines; the verdict's row and its log as large bytes |
| how a change enters: `MQ/candidate_intake.rs`, `MQ/received_enqueue.rs`, `MQ/file_metadata.rs`, `MQ/tested_received.rs` | REWRITE | 559 | `body/intake.rs`: `enter`, `withdraw`, about 60 lines |
| a hold on symbols: `crates/oneiron/src/task_verb/symbol_lease.rs`, its folder and its tests | REWRITE | 678 | `body/intake.rs` (the two hold verbs, about 25 lines), `body/order.rs` 46 |
| the review policy as Settings: `MQ/review_policy.rs`, `MQ/reviewed.rs`, `MQ/setting_keys.rs` | REWRITE | 308 | three keys in `declaration.rs`; the reasons a batch waits for, in `body/step.rs` |
| the queue's own tables and receipts; git on disk for a check; the checker's tick and executor; the sealed admission | DROP | 4,176 | none: rows are the Store's, tries are Run's, receipts the Gate's |

Old cases kept, read from the old files' fix comments: only a batch whose every path agrees lands, and a person's
landing reads the agreement again; the head is expected at every move; a head that moved resets and rebases
nothing; slow results are consumed in the order of commits, a later success waits, and a failed one rolls the whole
suffix that green does not carry back to green; a missing verdict holds by name and is no red verdict; could not
run and no verdict are no pass; a release or a replaced hold works the order out again; a long declaration is kept
whole; a change is entered once and nothing is approved, rebased or landed at the intake.

One finding in the old code, kept as a case: the line diff library can report an insertion at a stale place in the
old lines after it moves the insertion over equal lines; the old call then held runs that did not render the
proposal's own file and refused the next proposal on that path whole. The port places an insertion where the
operations before it ended (`composition.rs`; the case is in `proptest-regressions/`).

## Choices

- CHOICE[MQ-1]: a hold has no clock of its own. It ends by `queue.hold.release`; that it ends with its try is G89.
- CHOICE[MQ-4]: "the head is the queue's" is a Grant: the pack asks for the power of `code.pointer.advance` and
  writes no pointer row.
- CHOICE[MQ-5]: with no fast check named a change waits (`no_check`) and a person lands it with
  `queue.land_reviewed`; once checks are named it is queued again.
- CHOICE[MQ-8]: a roll-back to green is a pointer move by the queue; `queue.drive` with `roll_back_to_green` is the
  declared undo of a landing, proved through the base host.
- CHOICE[MQ-9]: `queue.review` and its two numbers are carried. `held` (and a value that does not read) leaves a
  batch whose every path passed ready for a person.
- CHOICE[MQ-11]: a check a run recorded in its own work area is evidence for a reuse by another run, not for a
  landing: the step counts the queue's own verdicts only.
- The five kinds are tables of the pack's own with the reader rule "the readers of its sources", each row written
  from the repository's row, not records of Memory's as the brief's declaration says: a record is not replaced, and
  these rows hold ids and states that change. The view narrows them and an erase of the repository takes them.
- The drive is declared WORK of the pack's own, not a job at the vault's level: a job reads the Settings of its one
  act at the vault, and the lists of checks sit at the repository's project. `queue.drive` is the step by hand.
- The two checks the queue answers itself (`contract`, `command`) are named in the lists like any filler and are
  answered inside the body: one pack fills one operation once. Both answer "could not run" in this build.
- A batch's id names the act that formed it, so a batch formed again after a roll-back is a row of its own.
- A check whose filler answers "no verdict" is asked again at each step of the queue until the filler decides
  (the old driver asked a held check again on each tick); one that could not run waits for `queue.recheck`. A
  check that takes longer than one act is answered this way.
- A hold is bound to the one who declared it (the old lease's rule): only that caller replaces or releases it. The
  stored row's own stamp says who wrote it; the form carries no second copy.
- The digest of a check's inputs binds the tree, the base, the item and the phase, not the batch and the mask the
  old digest also named: a verdict on the same tree and inputs stands for a survivors' batch too, which is why the
  halving of a batch of four needs ten checks and not twenty-two.
- `queue.drive`'s declared undo (itself, with `roll_back_to_green`) is true of a landing and of every step before
  green. A green advance has no undo in this pack: green is what a mirror may push.
- A person's landing reads the queue's own verdicts only: a verdict a run recorded on its caller's word ends
  nothing (the core's second rule).

## What stays after an erase of a repository, and why

- No row of the pack's five tables, and no row of Memory's that names them (the scan in sentence 7's test).
- Run's row of the queue's ended work (`run.pack_work`) keeps the work's bytes, which are the repository's id: an
  id, no content. Need MQ-N2.
- The core's own rows that name an erased id (receipts, kept calls, the erase's mark and its carry), as for every
  pack.
- A write's kept answer holds ids, states and counts. The filler's answer carries a log: a filler whose entry is a
  write declares that its answer is not kept (the names file says so).

## What is NOT done, each with its reason

- The overlap's task (`code.conflict.record`, `tasks.create`): NOT STARTED. `code-history` is not built, and a build
  refuses a Grant that names a power nobody in it declares, so `tasks.create` can be asked for only in a build that
  holds `tasks`. Until then a batch one of whose paths `code-history` refuses to commit is not staged: the whole
  batch ends and its changes wait for a person with the reason `commit_refused`
  (`a_batch_whose_commit_is_refused_is_not_staged_and_its_changes_wait_for_a_person_with_the_reason`).
- The two readers of source of the contract check (the public names of a Rust crate and of a JavaScript module)
  are NOT DONE: the old code read source with a syntax tree library and two grammars that are not in this
  workspace, and which pack brings them is not ruled. They fail closed: a contract that declares a crate or a
  module makes the capture refuse, which is a check that could not run, never a pass. The half of the contract
  sentence that needs public names read from source is NOT PASSED ("waits for the readers of source"); the old
  cases FIX 9767 (a re-export carries its type's members), FIX 9768 (the walk's two bounds) and the glob rules go
  with it.
- The old plan file's command form (`CodeBuildSpec`) holds `argv`, `env_allowlist`, `platform`, `declared_outputs`,
  `secret_taint_refs` and `class`. This pack's `CheckCommand` carries the first five (`env`, `platform`, `secrets`
  by their names here) and drops `class`: it chose the old checker's limits and its cache, which are the fence's
  and the build cache's here. An old plan file still decodes (an unknown field is refused at every level), and a
  change of `class` still changes the frozen plan's digest, which every check's inputs carry.
- The contract check and a repository's own command: both answer "could not run" in the step (`code.read` and the
  runner are not built), though the contract's rules over values are ported.
  The key `queue.contract.fails_on` is declared and not read by the step yet (`contract_oracle::fails` takes it). `queue.person_sees.removed_public_name` is read:
  a reason `removed_public_name:<name>` in a filler's answer holds the change for a person while the key is on
  (`a_passed_check_that_names_a_removed_public_name_holds_the_change_for_a_person_while_the_setting_is_on`).
- `queue.blame.after`: declared, no code reads it.
- The named outputs of a filler's answer (`CheckAnswer::outputs`): the form has the field and the step keeps
  nothing of it. Comparing a tree's output with the same name's output at green (ported on values in
  `contract_oracle`) is not wired in; no row of `queue.contract` is written. A filler that compares two trees judges
  the difference itself and says it with its outcome and its reasons for a person.
- The plan of checks read from the base commit: the digest of a check's inputs carries an empty plan digest and no
  commands until `code.read` is there (`body/verdicts.rs`, `inputs_of`).
- The seal at green (the verdicts a green tree stands on, handed to `code-history` as evidence): the commit is
  recorded at staging, before a verdict exists, with no evidence.
- `queue.status` answers `green` from the state of the queue's batches; it does not verify a green batch's verdicts
  again at the read, and it cannot read where a pointer stands (no read verb of `code-history` is published).
- A read of a verdict's log: no verb.
- The receipts' words (`queue.landed`, `queue.green` and the others): declared, no act ends in one yet.
- Under the default mode (G10) a nested advance is held; the step ends "waiting", and a move a person approves later
  is not seen by the queue's rows (need MQ-N4).
- A proposal a live batch lists is not withdrawn; a batch whose predecessor ended, or whose survivors need a new
  base, leaves its changes waiting for a person.
- A queue that starts only on a base whose checks all pass (the old `initialize.rs`): not built.
- The landed prefix of a batch one of whose changes was erased (the old landing's case of an erased stack): not
  carried; such a batch does not land.
- The order of queued proposals is quadratic in their number; no ceiling is set on a repository's queue.

## The needs of the core

Known by the brief's ids: G10 (sentences 1, 4), G23 (5, 8), G89 (3). Filed in `CORE-CHANGE-REQUESTS.md`: MQ-N1
(sentence 9), MQ-N2 (7), MQ-N4 (4, 5). Built on what the core has since the brief: declared work with its tries
(G4), a port between packs with one filler named for each call (G1), large bytes in a body's hands (G3).

## The names others lean on

The port `queue.check` (one operation, `queue.check.run`; the request and answer forms `CheckRequest` and
`CheckAnswer` in `src/forms.rs`; an item `<filler>` or `<filler>:<check>` of `queue.checks.fast` and
`queue.checks.slow` names the pack that fills it); the verbs `queue.enter`, `queue.withdraw`, `queue.status` and the
others with their forms; the error words, among them `queue.red` and `queue.width_over_ceiling`. This pack leans on
`code.commit.record` and `code.pointer.advance`, with the forms of `src/body/leaned.rs`, to be replaced by
`code-history`'s published forms.
