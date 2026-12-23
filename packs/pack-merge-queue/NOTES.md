# The merge queue (`pack-merge-queue`, pack name `queue`): notes of its first build and of the mend run after it

- AT THE TIP OF THE LAST RUN (the newest section has its own numbers): about 3,800 lines of code and about 2,590 of
  tests; 103 tests. Before that run:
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

## The fifth mend run: a landing fix and one heavy line (THE NEWEST SECTION; where it differs from the rest, it holds)

- A LANDING FIX. The pack `tasks` adds `caller_key: Option<Vec<u8>>` at the end of `CreateArgs` (left out when
  none; `written_from` is now always written) and `already_stood: bool` at the end of `Created`. The core's strict
  reader refused the real answer through this pack's copy (`queue.input_unreadable` in the two overlap tests), and
  the tests named every field of the real `CreateArgs`. The copy in `overlap.rs` gains both ends (forms only, no
  behaviour); the tests build the real form with `..CreateArgs::line(..)`, so a later end does not break them.
- REVIEW VOTES FROM ONE FILLER (the reading's heavy line on `body/step.rs`, the review branch). The old vault's review
  policy (old `merge_queue/review_policy.rs`, 53 lines: a catalog of lenses and two thresholds, set by its Setting
  row) names what inherited queue work must pass. Its smallest form here is the key `queue.review.filler` (normal
  mark, no default): the one filler of `queue.check` whose verdicts are review votes, matched against the part of a
  verdict's item before its first `:`. Unset, empty or unreadable, no count is a vote: under `review` the change waits
  for a person's `queue.land_reviewed`, held with `review_held` and `review_held:queue.review.filler_unset`. Proved
  through the base host: `under_review_only_the_filler_the_vaults_policy_names_gives_review_votes_and_with_none_named_the_change_waits_for_a_person`
  (red before the mend: the change went Green with no filler named).
- Numbers: 22 lines of code added and 2 removed (13 for the key, its declaration and the review branch; 9 for the
  copy's two ends), 39 lines of tests added and 13 removed. 104 tests by `tools/test_change.py` at the tip.
  `cargo check -p pack-merge-queue` after a one-line edit 0.39 s, its tests 9.6 s (`tools/crate_seconds.sh` on the
  builders' machine).

NOT DONE IN THIS RUN:
- The proposal's own review catalog beside the vault's key (the old rule's `QueueReviewPolicy.catalog`, kept per
  proposal): one optional field at the end of `EnterArgs`, pinned on the proposal, named in the review's check
  request, and a vote counted only when its request named it. Tried and taken out for the minutes: postcard gives no
  default at a form's end, so `queue.enter` needs a reader of the form before it, and the port's request and the rows
  inside `queue.status`'s answer each need one too (a field left out at a row's end inside a list does not read).
- The overlap's one task per conflict by a caller's key (`caller_key` of `tasks.create`) is owed: the queue sends
  no key yet, so two acts that meet the same overlap can still make two tasks.

## The run after the reading of that tip: the fourth mend run (older than the section above)

An outside reader read the tip of the run below (13 heavy lines, 27 middle, 4 light). This run merged the core's
newer base (one yes of the Gate: the money summed, a row put again) and mended the heavy lines in the lead's
order. Every mend has a test through the base host that was run on the code before the mend and failed there.
Numbers at this tip: this run +438 -79 lines of code and +468 -21 of tests; `body/step.rs` stands at 1,213 lines
and `tests/queue/step.rs` at 1,173 (over the guide's 800: not cut, no restructuring was ordered); 103 tests (47
beside the code, 56 through the base host), run in 33 s by `tools/test_change.py` on the builders' machine under
load (7 s when it is quiet; ten of those seconds, under load, are the one door that enters 64 changes). Files
opened outside the crate in this run: about 27 (the rules and the core's news pages, the names page of `tasks`,
two files of `pack-tasks`, one test of another pack for the form of a refused ask, the test set-up's `vault.rs`,
five files of the core for the tick's order and the naming of a try's inner calls, three old files).

What changed in the rules:
- THE PACE (`body/step.rs`, `owing_a_step`, `step_due`). `queue.drive.every` is in effect again. An act that owes
  a step arms the job `queue.step.due` for the queue's own row of the repository (the new kind `queue.pace`) at
  its moment plus the key's value; the firing enqueues the one step. While that row names a moment still to come
  nothing more is armed: several acts inside one wait make one step, and a check answered "no verdict" is asked
  again at that pace. The core's need MQ-N8 (enqueued work that names a moment) stays filed: the armed job
  carries the wait meanwhile.
- EACH GUARDED MOVE OF A POINTER IS A PIECE OF WORK OF ITS OWN (`MoveWork`, the kind `queue.move`, `move_try`).
  The head's move to a batch's next prefix, green's move and the roll-back, when the queue's own work owes them,
  are each enqueued under a key that stays the same at every try: the repository, the batch, the pointer and the
  commit it moves to. The entry makes that one move as its FIRST inner call, because the Gate names a try's inner
  call by the work, the request and the number of the call in the body. Held for a person: the try waits on it,
  fails with `gate.work_entry_guarded`, and the kind is taken again on that word, so the next try finds the held
  act and the person's answer: one ask, whatever landed before, also for a second prefix after the first landed.
  Done (now, or by the yes): the rows are settled and the next step is owed, with no new intake. Refused (a no,
  or an ask that ended): the changes wait for a person with the reason and the refusal's word (`landing_refused`
  with the batch `Ready`; `green_refused`, `roll_back_refused` on the landed changes), the work is done, and the
  queue's own work asks no second time and takes nothing further in that line until a person's own
  `queue.drive` or `queue.land_reviewed`. `BatchRow::asked` is gone: no bit stands for an ask. A person's own
  step and landing make their moves inside their own act, as before.
  WHAT IT COSTS: a batch of n changes lands in n moves with one step between two of them (the step reads the
  verdicts again before each prefix), so n waits of `queue.drive.every`; and after a yes the move lands at the
  work's next try, which the core takes one minute after the first failed try, then two, four, at most an hour.
- A RECHECK WHILE A MOVE WAITS (`body/verdicts.rs`). The step writes the move's intent on the batch's row with
  the enqueue (`BatchRow::moving`, the commit the pointer moves to); the try that ends the move clears it. While
  it stands, `queue.recheck` of a check the move was judged on is refused `queue.move_waits`: a pack cannot end
  its own held act, so it fails closed. The binding of a held act to the rows it was judged on is the Gate's
  (MQ-N9).
- THE VERIFIED CHAIN (`form`, `land_reviewed`). Once the queue's rows name a landed commit, a batch is formed
  only on the head those rows know. On a head that was moved from outside nothing is formed and nothing is
  rebased: the changes wait and say `base_moved`; a person's landing with no check named is refused there.
  Before the first landing any head is taken (the reading's middle line on a checked baseline is not this run's).
- A ROLL-BACK IS SETTLED FROM THE LIVE POINTERS (`roll_back_the_suffix`, `green_follows`). The commit a roll-back
  goes to is checked against the live green pointer; where the live head already names it while the rows still
  call the suffix landed, the suffix is settled once and no move is asked for. The queue's own step turns nothing
  of such a suffix green.
- GREEN'S SLOW CHECK IS PARKED (`one_step`). A slow check that green asked for in a step no longer ends the
  step: its rows are kept beside the rest, and check-or-land, the survivors, stage and form go on for later
  changes. The next step is owed either way.
- THE SURVIVORS TAKE THEIR SOURCE'S PLACE IN THE LINE (`queue_survivors`): their batch carries the moment the
  source was formed at, so the group that follows the source in a split request is staged after them, on the
  head they reached.
- A TRY GIVEN BACK ENDS ITS HOLD, AND AN ENDED TRY'S HOLD IS GONE (`body/intake.rs`). The pack hears
  `tasks.report` beside `tasks.result`, reads the live try through `tasks.get`, and ends the hold of a try that
  is no longer open; a report of progress ends nothing. Such a hold's row is deleted. A hold that ended by its
  own moment while its try is open keeps its symbols with `held: false`, as the old expiry left it.
- THE STATUS PROVES SIGHT FIRST (`status`): nothing is read, a pointer included, unless the caller's own view
  gives the repository's row at the act's place.
- A FILLER'S CLAIMED FENCE IS NOT PROVED (`check`): the row of a scheduled check keeps the fence's name and says
  "not proved", as a recorded check's row does.
- A VERDICT STANDS FOR ITS REQUEST (`owed_checks`, `check_inputs::CheckInputs::asked_for`). The inputs a
  scheduled check is bound to name the batch of its request, as the old inputs named their candidate's batch; a
  batch of survivors shares it with the quarantined batch it came from. The halving and the survivors still ask
  for no tree twice (sentence 2), and a verdict another request asked for on the same tree is found again for no
  landing: a change that is rolled back and formed again is checked again.

- THE REVIEW OF A REMOVED PUBLIC NAME COMES BEFORE THE DIAGNOSIS (`check_or_land`, `removed_names_to_review`; old
  `merge_queue/contract_review.rs`, fix 4365). The queue's own work finds no bad change of a red batch while a
  standing verdict of one of its paths names a removed public name: the changes of those paths wait for a person
  and say which name. A person's own `queue.drive` is the decision that lets the diagnosis run, in that act and
  on those verdicts; it turns no verdict (the batch stays red, the bad change goes back with its failing verdict
  and the name; `queue.land_reviewed` lands nothing of it). CHOICE: the old code kept review requests and their
  decisions in a store of their own, which this pack has not; a person's own step is the narrowest carrier of
  that decision among the verbs the pack has.

THE GATE AS IT STANDS AFTER THIS RUN (the table further down is older; these lines hold):
1. NOT PASSED: waits for the pack `code-history`; G10 on the default asking policy. The queue's side passes
   against the stand-in under the Owner's row.
2. NOT PASSED: waits for `code-history`. The queue's side passes against the stand-ins.
3. IN PART: the repository is the stand-in for code. Both halves pass against it with the real pack `tasks`:
   `two_tries_hold_symbols_that_overlap_the_second_proposal_is_staged_behind_the_first_and_neither_is_refused`,
   `the_hold_of_a_try_that_ended_at_the_pack_tasks_ends_when_the_queue_hears_the_result_and_the_change_behind_it_lands`
   (the hold's row is gone), and
   `the_hold_of_a_try_given_back_at_the_pack_tasks_ends_at_the_give_back_not_at_its_clock_and_the_change_behind_it_lands`.
4. First clause NOT PASSED: G10 (on the default every nested call of the queue's work asks, the commit and the
   check too). What this run adds: a held move of a pointer is asked once and resolved from the Gate's answer
   (the three tests of `tests/queue/held_moves.rs`). Second and third clause PASSED.
5. NOT PASSED: G23 and the runner; MQ-N9 for a held move's binding to its evidence. The queue's side: a recheck
   is refused while a move waits; a roll-back and a landing are settled from the live pointers.
6. IN PART: against the stand-in for code. `queue_status_gives_a_member_who_is_not_shown_a_sealed_repository_neither_its_pointers_nor_its_batch_though_he_may_read_a_pointer`
   and the two older tests of the sentence.
7. As before: NOT PASSED with MQ-N2 and MQ-N7 for "in the erase's own commit"; the rows and bytes are gone one
   tick after the erase with the body switched off. The new kind `queue.pace` is written from the repository's
   row and goes with it (the erase test scans its table too). MQ-N2 now also names the bytes of the work kind
   `queue.move`: ids of the repository, the batch and two commits, no content.
8. NOT PASSED: G23 (the runner). 9. NOT PASSED: MQ-N1.

NOT DONE IN THIS RUN, of the reading's heavy lines: review votes counted only from the review filler a
proposal's catalog names (`body/step.rs`, the review branch; old `merge_queue/review_policy.rs`: the old rule
hangs on a catalog the proposal carries, and `queue.enter` carries none: a new field of a published form);
of the fence line, what needs the runner: a verdict bound to the plan and to the runner's own evidence (G23,
MQ-N1). Also not done: a held `code.commit.record` or a held fill
of `queue.check` on the default asking policy still ends the step's work (G10); the reading's middle and light
lines, which wait for the run the pack owes when `code-history`, `code-workspace` and `sandbox-runner` land.

## The run before it: the third mend run, after an outside reading (older than the section above)

An outside reader read the pack against the old code and the gate (13 heavy lines, 27 middle, 5 light). This run
merged the core's newer base and mended in the lead's order. The run was cut once (its machine lost its network)
and finished by a short second run, which merged the base again, ran every test and check again and mended one
twin (green's pointer, below). Numbers at this tip: this run +433 -99 lines of code and +391 -54 of tests;
`body/step.rs` stands at 926 lines (over the guide's 800: not cut, no restructuring was ordered); the check after
a one-line edit under 1 s; 90 tests (47 beside the code, 43 through the base host), run in 2 to 4 s by
`tools/test_change.py` on the builders' machine under load. Files opened outside the crate: about 25, and about
10 more in the second run (the rules, the core's news pages, the names page of `tasks`, one file of `pack-tasks`).

What changed in the rules:
- WHO HOLDS, PROVED (`body/intake.rs`, `body/leaned.rs`). The old lease (`task_verb/symbol_lease/run.rs`) named the
  run a declaration was made under: its try and that try's owner. A hold now names a task of the pack `tasks` and
  its open try; `queue.hold.declare` reads the task (`tasks.get`, at the act's place) and takes the hold only when
  the act's proved caller holds that open try, else `queue.try_not_held`. A try named in an input proves nothing.
  `EnterArgs::made_by_try` the same: kept on the proposal only when `made_by_task` proves it, else the proposal
  names no try and no hold counts it as its own try's change (it is not refused).
- A HOLD'S TIME IS HANDED BY ITS CALLER, as the old lease's was: none, or zero, is refused
  `queue.hold_names_no_end`. There is no default, and the key `queue.hold.lasts` is gone (14 keys).
- A TRY THAT ENDED HOLDS NOTHING (sentence 3, second half). The pack hears `tasks.result` (the entry
  `queue.try.ends`), reads the task at the heard row's place and, where a hold's try is no longer the task's open
  try, writes this moment as the hold's end at the hold's own place and arms `queue.hold.ends` for now: that job
  fires at the hold's place, ends the hold and owes the repository's step there. A task that cannot be read ends
  nothing. NOT HEARD: a give-back (`tasks.give_back` writes a report, which that pack does not let others hear):
  such a hold ends at the moment its declarer named.
- WHAT A BATCH OWES IS PINNED WHEN IT IS STAGED (`BatchRow::owes`: the fast list, the slow list, the width; the
  old plan was frozen with the base, `merge_queue/plan.rs` and `check_execute.rs`). The checks, the review, the
  diagnosis and green read them from the batch's row. A batch staged while no fast check is named pins an empty
  list and the width 1 (the prefixes the head moves through, no other path): it owes nothing and lands. In a batch
  that owes checks a staged path that owes none is never a pass, and a batch that pins nothing (width 0) neither
  lands nor turns green. The review's two numbers are read live (not pinned).
- THE POINTER FIRST (`land` in `body/step.rs`). The batch's row holds the exact intent of every move since its
  staging: the base and each prefix's commit, under the batch's key. Before it asks for a move, the step reads the
  real head (`code.pointer.read`) and settles the prefixes the head already carries, so a stop between the nested
  move and the step's rows, or a person's yes to a held move, lands nothing twice and ends no batch. A move that
  is HELD is written on the batch (`asked`) with what landed before it; the pack's own work asks for no second
  move while it is open (a person's own `queue.drive` or `queue.land_reviewed` may ask again). A new batch's base
  and `queue.status` read the real pointers; the roll-back still expects the head the queue's rows name, which is
  what a move that expects the old value is for.
- GREEN'S POINTER THE SAME (`green_follows`; the twin of the line above, found in the run's last look). Green's
  move is a nested act applied apart from the rows too. Before, after a stop between the two or a person's yes to
  a held move, every later step asked for the move again, was refused `code.pointer_moved`, and the batch stayed
  landed for good with every later batch behind it. Now the step reads the real green first and, once every slow
  check of the tree passed, settles the batch from the pointer and asks for no second move. The pointer's word
  alone turns nothing green: the read sits after the slow checks
  (`a_green_pointer_that_already_names_the_landed_commit_is_settled_from_the_pointer_and_green_moves_no_second_time`).
- ONE STEP IS ONE PIECE OF WORK (`work_try`; mended after the base brought the Gate's held acts in depth). The
  Gate now names the inner calls and fills of a try by the work and the request: a later try of the same work
  finds its earlier act and runs nothing twice. The queue chained every step of a repository as tries of ONE
  piece of work, so after that merge a check asked again with the same request was answered from its first ask
  and never reached its filler (four tests went red: an undecided check was kept as could-not-run for good).
  A step that owes another one now enqueues new work and ends. The same fault would have taken a move of a
  pointer asked again after a roll-back as done. THE KEY `queue.drive.every` IS READ BY NO CODE NOW (it was the
  wait between two tries): the next step is taken at the next tick. THE PACE IS NOT PASSED (the lead's ruling:
  the key stays, and the next step of a repository is taken not before its value has passed; need MQ-N8). Work
  that an answer enqueues names no moment it is not taken before. The way inside the pack, NOT BUILT: the step
  ends its try with the wait, and the next try does nothing but enqueue the new work (one more act for each
  step; the tests' tick counts are counted again, and one test counts the filler's calls inside and after one
  wait).
- THE DOORS. Every write, enqueue and nested call first checks that the repository is a `code.repository` row AT
  the act's place (`Act::repository_here`), else `queue.no_such_row`; the queue's own work for a repository it is
  not shown ends idle. `tasks.create` and `tasks.get` are framed with no place. A review threshold that does not
  fit a count refuses the step with `queue.setting_out_of_range` and names the key. `queue.land_reviewed` is a
  person's own act (not a pack's, a machine's or a nested call). `queue.recheck` refuses a verdict no batch still
  owes. `queue.withdraw` declares `Undo::Unstated`.
- THE OVERLAP'S TASK HOLDS NO COPIED FACT: fixed sentences, and the keys of the queue's rows; whoever takes it
  reads the overlap with `queue.status`. The task is made FROM the repository's row (`CreateArgs::written_from`,
  after a second merge of the base in this run): an erase of the repository takes the task, its entity and its
  facts (`a_persons_own_queue_drive_hands_a_real_overlap_off_as_one_task_of_the_real_pack_tasks`).
- A removed public name goes back with a RED change too (old `contract_review.rs`, fix 4365); the survivors hold
  while a move waits for a person and compare the live head (old `survivors.rs`); a review's count is bound (proved through the base host by an answer of 65 votes where 64 were asked for); a
  filler's applied act with no answer at hand is could-not-run and waits for a recheck; two outputs under one name
  make an answer could-not-run, and a check that did not decide writes over no named output.
- The Member's preset: `queue.enter`, `queue.withdraw`, `queue.status`, `queue.contract.output`. The pack's own
  Grant names `queue.contract.output` (a filler's read inside the queue's own check), `tasks.get` and
  `code.pointer.read`.

THE GATE AS IT STANDS (the brief's section 6):

| # | state | the test, or what it waits for |
|---|---|---|
| 1 | NOT PASSED: waits for the pack `code-history`; G10 on the default asking policy | queue's side PASSED against the stand-in: `two_changes_that_touch_different_files_enter_one_batch_the_head_advances_twice_in_order_and_green_follows_the_slow_check` |
| 2 | NOT PASSED: waits for the pack `code-history` | queue's side PASSED: `a_batch_of_four_with_one_bad_change_three_land_one_is_returned_with_its_failing_verdict_and_no_check_ran_twice` |
| 3 | PASSED, both halves, with real tries of the real pack `tasks` | IN PART (the repository is the stand-in for code; the newest section says what passes). Before: `two_tries_hold_symbols_that_overlap_the_second_proposal_is_staged_behind_the_first_and_neither_is_refused`; `the_hold_of_a_try_that_ended_at_the_pack_tasks_ends_when_the_queue_hears_the_result_and_the_change_behind_it_lands`. Not covered: a give-back (not heard, above) |
| 4 | first clause NOT PASSED: G10, and no proof of a held move yet (the Gate's held acts in depth came with the base at the end of this run and are not used: the next run's first piece). Second and third PASSED | `a_member_with_queue_enter_and_no_power_to_advance_the_pointer_cannot_move_the_head`, `queue_land_reviewed_on_a_change_with_a_failed_verdict_answers_queue_red` |
| 5 | NOT PASSED: G23 and the runner (a check that runs across a close); the held half is not proved yet (as sentence 4). "A stop between the move and the rows lands once": the queue's side PASSED from the pointer, for the head and for green | `a_head_that_already_carries_a_prefix_the_rows_do_not_know_is_settled_from_the_pointer_and_the_rest_lands_once`, `a_green_pointer_that_already_names_the_landed_commit_is_settled_from_the_pointer_and_green_moves_no_second_time`, `closed_while_a_check_is_undecided_after_a_reopen_the_verdict_is_unknown_the_head_has_not_moved_and_the_batch_lands_once` |
| 6 | PASSED | IN PART (against the stand-in for code; the newest section says what passes). Before: the two `queue.status` tests and `a_checks_log_is_a_record_of_memorys_that_only_the_readers_of_its_repository_are_given` |
| 7 | PASSED AS FAR AS THIS: before any tick after the Owner's confirm every row stands; after the FIRST tick the proposals, batches, verdicts, holds, named outputs, the log's words and the outputs' large bytes are gone. NOT PASSED: "in the erase's own commit" (MQ-N7: the test set-up cannot look inside a tick) and MQ-N2 (Run's row of ended work keeps the repository's id) | `an_erase_of_the_repository_takes_the_verdicts_of_its_checks_and_their_named_outputs_with_the_body_switched_off`, `an_erase_of_the_repository_takes_its_proposals_batches_verdicts_and_holds_with_the_body_switched_off` |
| 8 | first part NOT PASSED: waits for the pack `sandbox-runner` (G23). The rest PASSED on the queue's side | `a_check_that_could_not_run_is_no_pass_and_no_failure_and_nothing_lands`, `a_landing_is_undone_by_a_roll_back_to_green_and_every_commit_and_change_is_still_readable` |
| 9 | NOT PASSED: MQ-N1 and the runner's proof of a fence (G23) | what a body can prove: `a_recorded_check_keeps_names_and_one_digest_is_bound_to_its_caller_and_is_reused_for_no_other_try_while_no_fence_is_proved` |

NOT DONE in this run, each with its reason:
- The overlap's task under a key of the conflict (a stop between `tasks.create` and the queue's rows can make a
  second task): `tasks.create` takes no key of its caller, and an applied inner act hands no answer back (MQ-N6).
- A held move resumed by the queue itself when the person answers: the Gate's held acts in depth are in the
  base now (a later try of the same work finds its held act and, after the yes, its answer) and are not used
  yet; no door test of a held move. Only the
  HEAD's held move is written on the batch (`asked`): while a held move of green or of a roll-back is open, a
  later step of the queue's own work asks for it once more. Each such move expects the old value, so no pointer
  moves twice, and a yes that came meanwhile is settled from the pointer.
- The old rules that wait for `code-history` and `sandbox-runner`: staging's exact preimages and fix 4360 (the
  production path hands change ids to `code.commit.record`), the green evidence before the mirrors, the baseline
  checked before the first batch, a check bound to its environment and frozen commands, a conflict complete only
  when a green successor covers it, real commits behind sentences 1, 2, 5 and 8.
- `queue.drive`'s declared undo (by `queue.drive`) is true for a landing that is not green and not after green:
  left as built for the lead to rule. The kinds the brief declares as Records are still tables. The walks over
  every batch at each step are as they were. The three modules no door reaches are still compiled.

## The third run: a short mend run after the second reading (older than the section above)

The second reader read the second run (no heavy line; 4 middle, 6 light; 4 earlier lines half mended). This run
merged the core's newer base, which brought the pack `tasks`, and mended line by line. Numbers at this tip: 6,632
lines by `tools/check_budget.py` (this run: +317 -48 of code, +213 -22 of tests); the check after a one-line edit
0.68 to 0.95 s (three runs on the builders' machine, under load); 79 tests (47 beside the code, 32 through the
base host), built in 6.4 s and run in 3.1 s by `tools/test_change.py`. Files opened outside the crate in this run:
about 20 (the rules and the core's news pages, the names pages of `tasks` and `code-verification`, the files of
`pack-tasks`, `core-pack-api`, `core-rows` and `proofs-host` whose signatures the code calls).

What changed in the rules:
- A REAL OVERLAP BECOMES ONE TASK (the brief's PORT row; `src/overlap.rs`, `refused_path` in `body/step.rs`). When
  `code-history` refuses to commit a path of a queued batch, the batch ends, and the changes of the refused path
  that name one file (the queue's own rows say which files a change names) are the overlap: they wait for a person
  with the reason `overlap` and a second token `overlap_task:<the task's id in hex>`. The task is made by
  `tasks.create`, a nested call in the act that met the refusal, at the repository's project: ONE task for one
  overlap, handed off once (the batch ends in the same commit, so no later step meets the refusal again; an act
  that runs again is given the Gate's first answer and the token then names no id; under the default asking
  policy the nested `tasks.create` is held for a person, the rows are written without waiting for the answer,
  and the token names no id either: this last case has no test, the default policy holds the queue's commit
  before it, need G10). Its request carries handles
  (`code.repository:<hex>`, `queue.proposal:<hex>`), no content of a change. Every change of the batch that is
  not part of the overlap is queued again and formed into a batch without it. A refused path with no overlap (a
  change that is not there) holds the changes of that path `commit_refused` and queues the others again: before,
  one refused path held every change of the batch.
  `// CHOICE[MQ-10]`: the queue makes the task as itself and assigns it to the one who entered the later of the
  overlapping changes; that the task is made at its real creator's own ceiling waits for the need of the brief's
  section 5 (a nested call judged under another actor's Grant).
  The pack's Grant asks `tasks.create`: a build that holds this pack holds `tasks`.
- A CHECK'S LOG IS PUT ONCE. "No verdict" (the filler has not decided; the check is asked again at every step)
  puts no record of Memory's, like an answer with no log. An answer that decides and carries a log puts one, and
  the verdict's row names it. A later log of the same check (asked again after `queue.recheck`, recorded again)
  is a record of its own that names the earlier log as a source beside the repository; the row names the last.
  Before, every ask of an undecided check put a record of up to 16 MiB, one a second.
- A HOLD ENDS (the lead's ruling; the old `expire_symbol_leases`). `queue.hold.declare` takes `until`, the moment
  the hold ends; with none it ends `queue.hold.lasts` (a new normal key, one hour by default: the number is this
  build's own) after the declaration. The job `queue.hold.ends`, armed for the hold's one row and that moment,
  clears `held` and keeps the declared symbols; an ended hold orders nobody; declared again it holds again and
  is armed again. `queue.hold.release` (the declarer) and `queue.hold.clear` (the Owner's way out) stay.
- `queue.contract.output` IS JUDGED AT THE ACT'S PLACE AND REFUSES A REPOSITORY THAT IS NOT THAT PLACE'S: a
  repository outside the act's place, one the act's view does not give, or none at all is refused
  `queue.no_such_row` before a row of the queue is read. Before, such a read answered `None`. Inside its
  repository an output the queue does not hold still reads `None`.
- WHAT LANDED BEFORE A HELD MOVE IS WRITTEN under `queue.drive` and `queue.land_reviewed` too (before, only the
  work's entry wrote it): the act ends done with the rows, and the held move stays for the person. And
  `queue.land_reviewed` answers `landed` only for a change the head carries: a landing that stopped before the
  asked change leaves it `held_for_person`, whatever landed before it.
- A WITHDRAWN CHANGE IS ENTERED AGAIN ONLY BY THE ONE WHO ENTERED IT (`queue.not_ready` for anyone else).
- The symbols of a change and of a hold are compared by one walk over two sorted lists (`share_one`), and which
  holds a proposal is behind is worked out once for a step: no step is quadratic in the number of symbols.
- The erase test scans the stored large bytes for a named output's bytes (the helper of the test set-up that
  answered the need MQ-N5): stored before the erase, gone at the first open after it.

What a next run does first:
1. THE END OF A TRY, HEARD FROM `tasks` (sentence 3, second half): NOT STARTED. The queue would hear
   `tasks.result` (the names page of `tasks`, section 4), read the task at the heard row's place (the core's news
   page 15: a hearer names the heard row's place in its inner call) and end the hold whose `held_by_try` is the
   try the result closed. Open for the lead: whether a hold's `held_by_try` IS the id of a try of `tasks`
   (`TaskSeen::attempt`); nothing in this pack says so today.
2. `code.conflict.record` beside the task, and the old rule "the queue completes the task when the conflict's
   green successor supersedes its sources" (FIX 6868, 8830): both wait for the forms of `code-history`.
3. The rows that will be written with `put_table_row_in_batch` once the Gate's door opens (the core's news page
   14): NONE of this pack's rows needs it today. Every row of the queue is written from the repository's row,
   which exists before the act; a later log names an earlier log that an earlier act put. (A verdict's row and
   its log are put in one batch, and the row names the record by id, not as a source.)

## The second run: mends after a second reading (older than the section above; where they differ, the newer holds)

A second reader read the first build line by line (2 heavy lines, 10 middle, 4 light). This run merged the core's
newer base, checked each line in the code, mended it with a test and looked for its twins. Numbers at this tip:
6,180 lines by `tools/check_budget.py` (this run: +428 -171 of code, +384 -44 of tests); the check after a one-line
edit 0.50 to 0.77 s; 75 tests (45 beside the code, 30 through the base host) in 4 to 6 s under load.

What changed in the rules:
- A BATCH WHOSE BASE MOVED NEEDS A NEW BASE (the old driver's hold of that name). When the head does not name the
  commit a landing expects, the batch ENDS and its changes wait for a person with the reason `needs_new_base`;
  nothing is rebased, and the next step goes on with the line. Before, the batch stayed staged, was picked again at
  every step and stopped the repository's queue for good. A person's landing of an unchecked change that no row
  holds yet keeps the older answer (the change waits and says `base_moved`).
- NOTHING IS FORMED BESIDE A BATCH THAT WAITS. A new batch takes its base from the head the line reached, so no
  batch is formed while one is queued, staged or ready. A change that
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
  alone. A hold of a try whose change a batch already took keeps nobody waiting. (The third run carries the old
  lease's clock: see the section above.)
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
- The receipt word `queue.held` ends the step that holds a change; `queue.no_check` ends no step any more (a change
  with no check named lands); `queue.reused` ends a reuse, which cannot happen today. The keys `queue.blame.after` and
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
`plan`, `contract_oracle` (ported by another second builder, merged). The last two are not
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
| 3 | two tries hold overlapping symbols: the second proposal is ordered behind the first, neither refused; when the first try ends its hold is gone and the order is worked out again | IN PART (the repository is the stand-in for code; the newest section says what passes). Before: first half PASSED; second half NOT PASSED: the queue is not told that a try ended (G89; the hearing of a try's end from `tasks` is NOT STARTED). A hold ends by its verb or at its moment, and the order is then worked out again: PASSED on the queue's side | `two_tries_hold_symbols_that_overlap_the_second_proposal_is_staged_behind_the_first_and_neither_is_refused`, `a_hold_ends_at_the_moment_its_declarer_names_keeps_its_symbols_and_the_change_behind_it_lands`, `a_hold_on_symbols_is_declared_replaced_and_released_and_a_change_that_names_a_held_symbol_is_not_refused`, and the order's properties (unit) |
| 4 | the queue lands under its own Grant with no ask; a member with `queue.enter` and no power to advance the head cannot move it; `queue.land_reviewed` on a failed verdict answers `queue.red` | first clause NOT PASSED, G10 and MQ-N4 (PASSED under the Owner's row); second and third PASSED | `a_member_with_queue_enter_and_no_power_to_advance_the_pointer_cannot_move_the_head`, `queue_land_reviewed_on_a_change_with_a_failed_verdict_answers_queue_red` |
| 5 | close the vault while a check runs: the verdict is unknown, the head has not moved, the check is taken again once; a stop between the commit and the advance lands once | NOT PASSED: a repository's own command running behind the fence across a close needs G23 and the runner; no door stops the process between the commit and the advance (the body takes a nested act done before as done). The queue's side PASSED with a filler that has not decided when the vault closes: after the reopen the verdict is still "no verdict", the head has not moved, the check is asked again with no step by hand, and the batch lands once. Also PASSED: a close and a reopen between the verdict and the landing, and between the intake, the landing and green; only a ready batch whose every path passed lands, expecting the head | `closed_while_a_check_is_undecided_after_a_reopen_the_verdict_is_unknown_the_head_has_not_moved_and_the_batch_lands_once`, `only_a_ready_batch_whose_every_path_passed_lands_expecting_the_head_with_a_close_and_a_reopen_between_the_verdict_and_the_landing`, `closed_and_reopened_between_the_intake_the_landing_and_green_each_pointer_moves_once` |
| 6 | a reader who may not read the repository's project gets no proposal, verdict, log or hold from `queue.status` | IN PART (against the stand-in for code; the newest section says what passes). Before: PASSED for proposals, batches, verdicts and holds. No verb answers a verdict's log to anyone yet | `a_reader_who_may_not_read_the_repositorys_project_gets_no_proposal_no_verdict_and_no_hold_from_queue_status` |
| 7 | erase the repository: its proposals, batches, verdicts with their logs, holds and contracts are gone in the erase's own commit | PASSED for proposals, batches, verdicts and holds, with the body switched off, by a scan of every stored row. NOT PASSED: MQ-N2 (see "What stays"). A log is a record of Memory's and its words are scanned; a named output's large bytes are scanned too (`an_erase_of_the_repository_takes_the_verdicts_of_its_checks_and_their_named_outputs_with_the_body_switched_off`) | `an_erase_of_the_repository_takes_its_proposals_batches_verdicts_and_holds_with_the_body_switched_off` |
| 8 | a repository's command gets no connection under `queue.check.network` = `none` and the verdict names the fence; with no fence the verdict is could not run and nothing lands as a pass; after a roll-back to green every commit and returned change is readable | first part NOT PASSED: waits for the pack `sandbox-runner` (G23). "Nothing lands as a pass" and the roll-back PASSED on the queue's side | `a_check_that_could_not_run_is_no_pass_and_no_failure_and_nothing_lands`, `a_landing_is_undone_by_a_roll_back_to_green_and_every_commit_and_change_is_still_readable` |
| 9 | a run records a check: names of the environment and one digest, no value; a second run of the project reuses it and names the source try; void when the tree changed; another project gets none | PASSED on what a body can prove. NOT PASSED: MQ-N1 (that the asking try is the caller's own live try is the caller's word; a reused verdict lands nothing) | `a_run_records_a_check_and_a_second_run_of_the_same_project_reuses_it_and_names_the_source_try` |

The four every pack owes: installed and used with no step by hand
(`with_no_check_named_every_entered_change_lands_and_green_follows_with_no_person`);
close, reopen and tick (sentence 5's two tests); a second reader (sentence 6's test: the same place without the
power, another place with it); an erase with the body switched off (sentence 7's test).

Other doors: `a_change_is_entered_once_withdrawn_by_its_writer_alone_and_queued_again_by_entering_it_again`,
`a_window_is_as_wide_as_the_owner_asks`,
`a_width_over_the_window_max_the_owner_set_is_refused_by_name_and_nothing_is_staged`,
`a_review_collects_every_vote_until_the_owner_sets_how_many`,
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
| staging in windows: `MQ/staging.rs`, `MQ/composition.rs`, `MQ/batch_split.rs` | PORT | 1,033 | `staging.rs` 31 (which paths a batch stages), `composition.rs` 193, `batch_split.rs` 78 |
| finding the bad change: `MQ/diagnosis.rs`, `MQ/survivors.rs` | PORT | 358 | `diagnosis.rs` 133, `survivors.rs` 100 |
| landing and the two pointers: `MQ/landing.rs`, `MQ/tested.rs`, `MQ/mirror_green.rs` | PORT (PART) | 1,110 | in `body/step.rs`: `land`, `green_follows`, `roll_back_the_suffix`, `land_reviewed`, about 190 lines. NOT DONE: the seal at green and the mirror's read of a green batch's evidence |
| a verdict bound to its tree and inputs: `MQ/check_inputs.rs`, `MQ/check_execute.rs`, `MQ/checks.rs`, `MQ/plan.rs` | PORT (PART) | 1,140 | `check_inputs.rs` 73, `checks.rs` 82, `plan.rs` about 190 with the old plan file's reader, `body/verdicts.rs` 134. The step does not read a plan yet |
| the contract check: `MQ/contract_review.rs`, `crates/oneiron/src/store/contract_oracle/` | PORT (PART) | 2,158 | `contract_oracle.rs` about 225: the capture of schemas and outputs, the comparison, what fails; the removed names to review are read in `body/step.rs`. NOT DONE: the two readers of source (about 1,690 old lines), which fail closed |
| a real overlap becomes a task: `MQ/driver_resolution.rs`, `crates/oneiron/src/task_verb/reconciliation.rs` and its folder | PORT (PART) | 917 | `overlap.rs` 122 (55 of them the forms of `tasks.create`), `refused_path` in `body/step.rs` about 35. NOT DONE: `code.conflict.record`; the task completed by the queue when the conflict's green successor lands; the creator's own ceiling |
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

- CHOICE[MQ-1], as the lead ruled it in the third run: a hold ends by `queue.hold.release`, or at the moment its
  row names (`queue.hold.ends`); that it ends with its try is G89 and the hearing of `tasks` (not started).
- CHOICE[MQ-4]: "the head is the queue's" is a Grant: the pack asks for the power of `code.pointer.advance` and
  writes no pointer row.
- CHOICE[MQ-5]: a check is there when somebody names it. With no fast check named a change waits for nobody: it is
  staged and lands. A row that was held `no_check` before that rule is landed by a person with
  `queue.land_reviewed`, or queued again by it once checks are named.
- No number in code stands above `queue.speculation.width` (6, a pace: a change past the window waits in the next
  one). `queue.speculation.window_max` is not set; once somebody names one, a wider window refuses its step,
  `queue.width_over_ceiling`. So does a batch whose paths this machine has no memory for.
  `queue.review.votes` is not set: a review collects any number of votes until somebody names one.
- CHOICE[MQ-8]: a roll-back to green is a pointer move by the queue; `queue.drive` with `roll_back_to_green` is the
  declared undo of a landing, proved through the base host.
- CHOICE[MQ-9]: `queue.review` and its two numbers are carried. `held` (and a value that does not read) leaves a
  batch whose every path passed ready for a person. Under `review` only the filler `queue.review.filler` names gives
  votes; with none named, none does (the fifth mend run).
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

- A batch's base is read from the queue's own rows (`head_by_rows`), so a head moved outside the queue is never
  seen: once a batch has landed and anyone but the queue moves the head (or a held advance of the queue's own is
  approved later), every later batch is refused `code.pointer_moved` and ends. AN OUTSIDE MOVE STOPS THE QUEUE
  UNTIL THE HEAD IS PUT BACK. This waits for the read verb of `code-history` (the commit a named pointer names);
  no guess of the pointer is built. The half of a sentence that needs it is NOT PASSED "waits for the read verb
  of code-history".
- The overlap's task: PART (the third run's section). NOT DONE: `code.conflict.record` (its form is not
  published); the queue does not complete the task; a task made by an act that ran again is named by no id.
- The bounded reads (the lead's ruling on M2): every step reads every batch and every proposal the repository
  ever had, and `queue.status`, `queue.land_reviewed` and `queue.check.reuse` read every verdict. It stays: a
  move of ended rows by delete does not travel between machines, and one list row would be rewritten by two
  machines. The needs that would mend it: a read by a field's value (filed by another pack as BCACHE-N6) and a
  delete that travels.
- `contract_oracle.rs` (335 lines) and `plan.rs` (327) are reached by no door yet: the
  step answers "could not run" for the pack's own two fillers until `code-history` can be read.
- `body/step.rs` stands at 837 lines; the lead ordered no restructuring in the third run. `land` and the
  roll-back move to a file of their own at the next change.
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
(sentence 9), MQ-N2 (7), MQ-N4 (4, 5); MQ-N5 is answered (the scan of stored large bytes in the test set-up). Built on what the core has since the brief: declared work with its tries
(G4), a port between packs with one filler named for each call (G1), large bytes in a body's hands (G3).

## The names others lean on

The port `queue.check` (one operation, `queue.check.run`; the request and answer forms `CheckRequest` and
`CheckAnswer` in `forms-code-verification`; an item `<filler>` or `<filler>:<check>` of `queue.checks.fast` and
`queue.checks.slow` names the pack that fills it); the verbs `queue.enter`, `queue.withdraw`, `queue.status` and the
others with their forms; the error words, among them `queue.red` and `queue.width_over_ceiling`. This pack leans on
`code.pointer.advance`, `code.pointer.read` and `code.commit.record` of `code-history`, whose forms are the types of
`forms-code-history` but for the arguments of the last (`src/body/leaned.rs`: the published form takes a whole tree, the
queue asks for changes), and on `tasks.create` and `tasks.get` of the pack `tasks`, whose forms are the types of
`forms-tasks`, the crate it publishes them in (their bytes are kept there, in `kept_bytes.tsv`).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A filler answer claiming more votes than the request asked for is could-not-run and lands nothing under review. Guard: `tests/queue/main.rs::step::a_fillers_answer_with_more_votes_than_the_request_asked_for_is_could_not_run_and_lands_nothing_under_review`. Break: in `src/body/step.rs`, `check`, `&& answer.accepts <= answer.votes && answer.votes <= request.votes => answer,` becomes `=> answer,`.
- **read/write beyond grant**: queue.land_reviewed is a person's own act; a call another body makes inside someone's act lands nothing. Guard: `tests::land_reviewed_by_a_nested_body::a_body_nested_in_a_persons_act_cannot_land_a_reviewed_change`. Break: in `src/body/step.rs`, `land_reviewed`, `if act.cx.actor.kind != HolderKind::Person || act.core.called_by_a_body() {` becomes `if act.cx.actor.kind != HolderKind::Person || false && act.core.called_by_a_body() {`.
