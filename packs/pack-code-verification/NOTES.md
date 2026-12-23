# pack-code-verification: notes (first build, three mend runs after three second readings, a fourth after an outside reading, a fifth against the landed queue, a sixth on two MED lines)

**Three numbers** (on the builders' machine, shared; after the fifth mend run): 2,789 lines of Rust in `src/` apart
from the tests (1,989 lines of tests); the fifth mend run added 107 lines of code and took 48 away, and 520 of tests
(267 away); `cargo check -p pack-code-verification` after a one-line edit: see the hand-in; `cargo test -p
pack-code-verification` about 3 s for 74 tests (58 in the crate, 16 through the base host, the real queue among them)
once built.

The pack has no old code (0 old lines: proposed by a design, no row of the old map). Every rule here is one its
brief or its design states. The design was written by one session and has not been read by a second reader.

## What is built
- `src/direction.rs`: THE REFEREE'S RULE, pure. Two statement lists (green's and a candidate's) give every difference,
  statement by statement, each with a direction. A statement's IDENTITY is its file and its whole path inside the
  file (the modules, then the name: `tests::roundtrip`), never the bare name. Held for a person when
  `verification.person_sees` lists its token: a statement removed, its text changed, a rung lowered, a bound lowered, a
  sample count lowered, an assumption added, a checker's pin moved. Never held, whatever the Setting holds: a
  statement added, a rung raised, a bound raised from one stated number to a larger one, a count raised, an
  assumption removed. A bound and a count are compared on one rung only. A BOUND THAT GOES AWAY IS NOT "RAISED": the
  tool then takes the command's or the package's bound, which the list cannot see, so a bound removed and a bound
  stated where none stood are both held as `bound_lowered` (and both change the statement's text). A count that no
  longer reads is lowered. A list is read strictly: whole bytes, ceilings in code, one identity once.
  Properties over both orders of two lists: every difference has its mirror in the other order; no change is a
  strengthening both ways; a list against itself has no difference and the order of entries does not matter; adding
  is never held; removing always is; only listed weakening tokens are held; any change of the attributes above a
  test is held in both orders; a bound that goes away or appears is held in both orders.
- `src/verdict.rs`, `src/sentence.rs`, `src/audit.rs`: the verdict file, read strictly; a proof with any `sorry`,
  `admit` or `Admitted` is no `holds` at rung 4 (no verdict). A FAILURE IS A FAILURE: a failed property, a fuzz crash
  and a prover's counterexample are `violated` whether or not the failing input's bytes were kept; nothing judges a
  failure down to "no verdict". The plain test that replays it is owed apart from the verdict
  (`verdict::plain_test_owed`; a counterexample with an empty `test_path` names the input by its digest only).
  `next` by the design's table 3.3 (no verdict at rung 1 runs the check again: no rung stands below a test); a `holds`
  printed as one sentence with its six lines; no sentence says "verified" or "bug-free".
- `src/adapters/`: the adapters' `list` over a tree's files, one module per tool: a Rust test (`#[test]`, and an
  attribute whose path ends in `test`: `#[tokio::test]`, `#[rstest]`) at rung 1, proptest (rung 2, the block's case
  count, else 256), cargo-fuzz (rung 2, one per target file), Kani (rung 3, the `#[kani::unwind(N)]` bound,
  `kani::assume` and `kani::stub` as assumptions). A STATEMENT'S TEXT, and so its digest, is everything that changes
  what it proves: the attributes above it (`#[ignore]`, `#[should_panic]`, `#[cfg(..)]`, the prover's own), the `cfg`
  attributes of the modules and of the file it stands in, the inner attributes of its `proptest!` block, and its
  body. A candidate that adds one changes the statement's text and is held. Two functions of one path in one file
  (two `cfg` arms) are one statement: the list never holds an identity twice.
- `src/adapters/rows.rs`: a run's readings joined with the list into the rows of a verdict file, BY THE WHOLE PRINTED
  PATH: a reading is its statement's when the path the tool printed is the file's modules (`src/a/b.rs`: `a::b`; a
  crate's root file: none) and then the statement's path inside the file. A printed path that two statements share
  (two packages of one workspace run into one output) or that the run printed twice is `no_verdict` for every
  statement of that path, never a pass handed to the wrong one; a reading no statement is printed under gives no
  row. LIMIT: the adapter program must run the tools package by package for such statements to get a verdict.
  A harness that states no bound reads `UpToTheCommandsBound`, never "every input".
- `src/body.rs`: `verification.raise`, `.try_faults`, `.campaign` READ THE REPOSITORY first, at the act's own place:
  green's tree (`queue.status`) and that tree's statement list (`queue.contract.output`). The statement must stand in
  that list with the same text; the rung is the list's, never the caller's word (a `from` the list does not bear out
  is refused `verification.not_one_rung_up`; the `rung` of a fault trial's input is not read). Each then starts ONE
  task through `tasks.create` whose brief names the repository and the tree, the skill, the cap or budget and the
  keys' values. `verification.keep_counterexample` opens a change (`code.change.open`, NAMES[code-history]) and
  enters it (`queue.enter`); it runs no test, so it hands `found_on` and the input's digest on in the change's
  intent: the queue's check of that change (the adapter's `run` over the pinned tree, G23) is what checks that the
  test fails where the input was found. AN INNER ACT DONE BEFORE, its answer not at hand
  (`InnerCall::DoneNotAtHand`), IS DONE ONCE: the verb answers done with its receipt word and no id
  (`Started.task`, `Kept.change`, `Kept.proposal` are `Option`), never a refusal; a change opened before is not
  entered under an id the run cannot name. A READ OF THE REPOSITORY THAT IS HELD IS WAITED ON
  (`Answer::waiting_on`): a verb never ends refused over a held read, which would end that read with nobody waiting
  for it. The entry `verification.statement_list` fills `queue.check` (a read; an entry cannot wait: it answers
  `NoVerdict`, done, and the queue asks again): it
  reads both lists with `queue.contract.output` and answers `Pass` with `person_sees` naming the weakening
  differences the Setting lists (held for a person, never a red).
  THE RULE FOR A FIRST LIST: green names no tree (the repository adopts the check with this candidate): the
  candidate's list (and its Cargo files) is the baseline, `Pass`, nothing is held against an absent list, and the log
  says "adopted here" (it comes with the `Pass` that decides, so the queue keeps it). A green tree with no list is
  held `green_has_no_list`. Every `Pass` answers the candidate's list in `outputs` under the same steady name
  (`statements`, or the item's name), so the queue keeps it for that tree and it is green's list of the next
  candidate. `CouldNotRun` is for a run that could not run: a read refused, a list that does not read, a
  candidate's tree with no list.

## The gate (the brief's section 6), sentence by sentence
| # | state | need | what is proved, and where |
|---|---|---|---|
| 1 | NOT PASSED | G23 (the adapter's `list` runs in a checker's image, and the queue runs no command of a plan yet, so no tree gets a list by itself: a test pack stands in the producer's place); `code-history` ("no file is added" needs a real repository). The `merge-queue` half is met (fifth mend run) | THROUGH THE REAL QUEUE (fifth mend run): green's tree is the real pointer and its list the one the queue kept: `installed_and_used_with_no_step_by_hand`, `the_list_shows_rungs_one_two_two_three_and_the_next_step_through_the_gate`. Before, against the published forms: `installed_and_used_with_no_step_by_hand` lists green's test at rung 1, "not checked on this tree"; the reader of Rust (second mend run): `src/tests/scanner.rs` (a header above a `proptest!` block or a `mod name;` line, braces in literals and comments, a function on one line, a file that cannot be read is held); the list's rule: `the_list_finds_tests_at_rung_one_then_a_property_a_fuzz_target_and_a_harness_at_rungs_two_two_and_three` (pure); THROUGH THE GATE (third mend run): `the_list_shows_rungs_one_two_two_three_and_the_next_step_through_the_gate` (rungs 1, 2, 2, 3, each "not checked on this tree", next: run the check); a member at the repository's project lists: `a_member_at_the_repositorys_own_project_lists` |
| 2 | NOT PASSED | waits for the pack `sandbox-runner`; G23, G3 | the rows of a run: `a_runs_readings_and_the_list_make_the_rows_of_the_verdict_file`, `a_reading_is_joined_to_its_statement_by_the_whole_printed_path`, `a_reading_that_matches_no_statement_or_two_is_no_verdict_never_a_pass`; the sentence: `a_holds_prints_one_sentence_with_six_lines_and_never_the_forbidden_words`; the join writes no `promise`, `entry_points` or `bites` (they come from the tool's audit and the fault trial) |
| 3 | NOT PASSED | waits for the packs `sandbox-runner` and `code-history`; G23, G4. The queue's half is met: `a_kept_counterexample_is_entered_as_a_proposal_of_the_real_queue` (fifth mend run) | `a_failure_is_a_failure_whether_or_not_its_input_was_kept`; `a_kept_counterexample_hands_on_the_tree_and_the_digest_of_its_input` (on a bench: `found_on` and the digest are FIELDS of the change, `ChangeOpenArgs::counterexample`); `a_test_path_that_names_no_file_is_refused_before_anything_starts`. OWED: that the path names a file of the tree `found_on` (code-history's read of a tree) and that the test fails there (the queue's check under sandbox-runner) |
| 4 | NOT PASSED | G23 (a candidate's tree has a list only when a plan's command left one: a test pack stands in the producer's place); a raise's real source edit changes the statement's text digest and is held `statement_text_changed` (a digest of the promise apart from the tool's wrapper is not built). The `merge-queue` half is met: THROUGH THE REAL QUEUE (fifth mend run), the pack installed as a filler and named in the fast list, the queue's own step asking it: `the_real_queue_asks_the_filler_named_in_its_fast_list_and_a_change_that_adds_a_statement_lands`, `a_weakening_is_held_for_a_person_by_the_real_queue_and_the_setting_narrows_what_is_held`; a raise to the next rung's tool is not a moved pin (`each_weakening_of_the_brief_is_held_and_each_strengthening_is_not`) | the judge: `each_weakening_of_the_brief_is_held_and_each_strengthening_is_not`, the eight properties, `an_attribute_added_above_a_statement_changes_its_text_and_is_held`, `a_candidate_that_moves_a_checkers_pin_is_held`, `the_entry_holds_a_weakened_list_for_a_person_and_passes_an_added_statement`, `only_a_first_list_is_adopted_with_nothing_held_and_a_green_with_no_list_is_held`, `a_person_sees_value_that_does_not_read_is_all_seven`, `a_proof_with_any_gap_is_no_holds_at_rung_four`. THROUGH THE BASE HOST (second mend run): `the_fillers_entry_judges_through_the_port` (gone in the fifth: the real queue asks the entry now). The reader's holes closed in the third mend run (pure): a `mod name;` line deleted, with or without a header, at any level of the chain (`deleting_a_mod_line_without_a_header_is_held_and_moving_it_is_not`, `a_path_mod_line_deleted_and_a_block_swapped_for_a_line_are_held`); a Cargo file that differs from green's (`a_cargo_file_that_differs_from_greens_is_held_whatever_the_setting`); a brace inside a multi-line signature (`a_brace_inside_a_multi_line_signature_and_a_c_raw_string_do_not_end_a_statement`). FOURTH MEND RUN (pure): a `#[path]` with dot steps or under `cfg_attr`, deleted, is held, and one the reader does not resolve leaves the file not read (`a_path_with_dot_steps_or_under_cfg_attr_is_followed_and_one_unresolved_is_not_read`); a literal `include!` deleted is held, one that is no plain literal is not read (`an_include_line_deleted_is_held_and_one_unresolved_is_not_read`); a list output whose command failed, or of another name, could not run (`a_failed_or_misnamed_list_output_could_not_run`); a FIRST check with no list kept is `CouldNotRun`, never an adoption: the producer of a first list is the queue's, G23. |
| 5 | NOT PASSED | waits for the pack `sandbox-runner`; NEW (a reserved exit status says "no verdict"), G23 | `next_follows_the_ladder`; a bound too small is no verdict, a real failed check beside it is a counterexample: `kanis_output_gives_a_bound_too_small_as_no_verdict_never_a_counterexample`; `a_statement_with_no_run_reads_not_checked_on_this_tree`; a verdict row joins only on the same file, symbol, text digest and rung, one row only: `a_stale_or_doubled_verdict_row_reads_not_checked` |
| 6 | NOT PASSED | an agent's runner that takes the task ("taken again once", "its result says what blocked it"); `code-workspace` (the last clause). The `merge-queue` half is met (the reads are the real queue's) | the raise writes ONE task through the real `tasks.create`, and it is one task after a close, a reopen and three ticks: `installed_and_used_with_no_step_by_hand`, `close_reopen_and_tick_give_the_same_answers_once`; the forms: `the_forms_of_tasks_create_are_the_landed_packs_byte_for_byte`; a finding whose task ended is taken again once as a new task, and one whose task stands is answered as such: `a_raise_whose_task_failed_starts_a_new_task_and_one_whose_task_stands_says_so` |
| 7 | NOT PASSED | G23 (verdict files and corpora have no producer: a run's file and a campaign's corpus are made under `sandbox-runner`). The `merge-queue` half is met (fifth mend run, through the real queue): the erase of the repository takes the queue's verdict of this pack's item and the list kept as its output, `an_erase_of_the_repository_takes_the_verdicts_and_the_large_bytes_of_its_lists`; and the tasks, which are written from the repository's row: `an_erase_reaches_everything_with_the_body_switched_off`, `a_task_holds_no_statement_name_and_no_path_of_the_repository` | `a_second_reader_who_must_not_see_does_not_see`; `a_repository_of_another_project_is_refused_with_no_row_read` (a member with `verification.list` at one project names another project's repository: refused `queue.no_such_row` by the real queue, read as "not this place's repository"); `a_member_at_the_repositorys_own_project_lists` (the reader who may read: a member at the repository's own project, through the real queue's member preset; green itself is not shown to that member, whose sight of the pointer is `code-history`'s preset, none in the stand-in); `an_erase_reaches_everything_with_the_body_switched_off` (the task a raise wrote, erased by the Owner with this pack's body off, every stored row scanned); a task holds no word of the repository: `a_task_holds_no_statement_name_and_no_path_of_the_repository` |
| 8 | NOT PASSED | waits for a model's verb (money) and `sandbox-runner` (network `none`) | no verb of the pack deletes and none writes a row of its own (the owed tests find none); a removed statement is held (pure); no RISKY key |

The four every pack owes, in `tests/code_verification/owed.rs`, against the landed `tasks` pack:
`installed_and_used_with_no_step_by_hand`, `close_reopen_and_tick_give_the_same_answers_once`,
`a_second_reader_who_must_not_see_does_not_see`, `an_erase_reaches_everything_with_the_body_switched_off`.
`tests/code_verification/queue_reads.rs` holds the REAL queue (`pack-merge-queue`, a dev-dependency since the fifth
mend run): every pack installed by the core's verb, no Grant and no hold given by hand (the Owner's row "reversible
work never asks" is written with the core's verb, as the queue's own tests do). Two test packs stand where packs
that are not built would stand: `code`, the queue's own stand-in of `code-history` (its file
`packs/pack-merge-queue/tests/queue/code_stand_in.rs`, read in place by `#[path]`, plus one verb, `code.change.open`,
this pack's reading of the brief's line), and `lister`, IN THE PLACE OF the producer of a tree's list (G23): it fills
`queue.check` and answers `Pass` with the list a test handed it, as the output `statements`. Green's list is the one
the queue kept for the tree green names.

## Old lines
| piece | old lines it stands for |
|---|---|
| all | 0 (no old code is this pack's; the brief's section 3) |

## What stays after an erase
Nothing of this pack's: it declares no kind and writes no row. Its writes leave rows in `tasks`, `code-history` and
`merge-queue`, under their rules. A task (raise, fault trial, campaign) holds NO word of the repository: no path and
no statement's name. It names the list's row by its key (the repository, the tree, the list `statements`) and the
entry by its place and text digest, and says in one fixed sentence (`body::READ_THE_STATEMENT`) that the statement is
read through `verification.list` under the taker's own sight. The caller's own words (a cap, a budget) sit in the
brief. Every task is WRITTEN FROM the repository's row (`tasks.create`, `written_from`): the Owner's erase of the
repository takes it (the fourth owed test erases the repository). The queue's verdicts of this pack's item and the
lists kept as their outputs (large bytes of the queue's `queue.contract` row) are the queue's, written from the same row, and go with it too
(`an_erase_of_the_repository_takes_the_verdicts_and_the_large_bytes_of_its_lists`). `keep_counterexample` opens a change of
`code-history` whose intent names the test path: that is the repository's own row, and goes with it.

## Readings and choices (marked in the code)
- `// CHOICE[FV-direction]`, `[FV-no-kind]`, `[FV-first-adapters]`, `[FV-one-crate]`: as the brief rules.
- `// CHOICE[FV-undo-unstated]`, the undo of each write, against the brief (the lead's answer of 07:4x):
  - `verification.raise`, `.try_faults`, `.campaign`: the brief names ByVerb `tasks.cancel`. It cannot be declared
    while `tasks` is not in the build (FV-N1, and the landing of `tasks`), and it would stay untrue after: a cancel
    moves the task to Cancelled and keeps it (it is itself `OneWay` in `tasks`' names); it does not take back the act
    that made the task. So `Unstated`, for good unless a verb that removes the task is published.
  - `verification.keep_counterexample`: the brief names ByVerb `queue.withdraw`. FV-N1 and the landing of
    `merge-queue` block it, and a withdraw takes back only the proposal: the change opened by `code.change.open`
    stays. So `Unstated` for good, unless one verb undoes both.
  - `Unstated` holds on silence: never looser than the brief's.
- `// CHOICE[FV-raise-money]`: the money of a raise is held at the model's verb the task's agent calls; the raise's own
  act spends nothing and declares no money loss (a declared `MoneyLeaving` needs a money frame of its own).
- `// CHOICE[FV-member-writes]`: "whoever holds `queue.enter` holds the four writes": the member preset holds them,
  as `merge-queue`'s member preset holds `queue.enter`.
- The assumption markers of a harness (`kani::assume`, `kani::stub`; Verus' `assume` and `external_body` wait for its
  module) are the design's list from memory; NOT checked against each tool's documentation in this build (no request
  leaves it). The count of a proof's gap words (`sorry`, `admit`, `Admitted`) in a source is not in this build: no code
  called it. A proof whose row names a gap (`audit::GAP_PREFIX`) is still no `holds`.
- `verification.bites.seeded_faults`: the brief says NotComparable; the core refuses an absent default on a key with no
  order and a strictest value at the loosest end, so it is LargerIsStricter with absent (the tool's own count) at the
  strictest end.
- `verification.person_sees` is NORMAL (the brief's ruling (a)): whoever holds the power to set it (the core's
  `setting.set`) at the vault or at the repository's project may change it, not the Owner alone. The brief's doubt stands for the owner: it guards the referee, and it is the only candidate
  for RISKY.
- The brief's receipt word `verification.raise_blocked` is not declared: no act of this pack ends in it (what blocked
  a raise is its task's result, kept by `tasks`). `verification.no_adapter` refuses a raise, a fault trial or a
  campaign of a statement whose file no adapter of this build reads (Rust only today), before any task starts.
- The Grant it asks for itself holds the entry's power and the five verbs its bodies call (`tasks.create`,
  `code.change.open`, `queue.enter`, `queue.status`, `queue.contract.output`, which the queue's member preset holds
  from its next run). The brief's `buildcache.lookup` and `buildcache.store` are not
  asked: no code of this build calls them (they come with the read of a run's verdict file off the merge path).
- The filler's entry decodes the Gate's frame directly (`ActInput::args`), as `merge-queue`'s names say.
- The verdict file and the statement list are postcard (the core's one encoding), not a format of the pack's own.
- A statement's own name is printed as the repository wrote it: a function named with the word "verified" puts that
  word into its sentence. The pack itself never writes it.

## The second mend run (the second reading of code-verification-2)
- The header above a `proptest! {` block (every attribute and `cfg`) is in the digest of each property in it; the
  header of a `mod name;` line (its attributes, the `cfg` of the modules and of the file around it) is in the digest
  of every statement of the files it may name, handed down until steady (`adapters::MODULE_DEPTH_AT_MOST` rounds;
  both module layouts and `#[path]`, so it covers more files, never fewer).
- The scanner skips strings (raw ones with their hashes), char literals, line comments and nested block comments when
  it counts braces (no grammar crate: the chief's ruling GRAMMARS). A function on one line is a statement; a
  statement whose body never opened is flushed at the end. A file whose count cannot close (it ends inside a
  statement, a string, a comment or an attribute, or a brace closes what never opened) is NOT READ: it lists nothing,
  `StatementList::unread_files` names it, and the judge holds it with `file_not_read` whatever the Setting lists.
- `StatementList` gained `unread_files`, always written: a list in the earlier form does not read, which is
  `CouldNotRun`, never a pass (postcard reads no absent trailing field; no list was ever kept by a real queue).
- Only a first adoption (`request.green` is `None`) holds nothing. A green that exists and holds no list under the
  check's name is held with `green_has_no_list`, last. Both tokens are `tokens::HELD_ALWAYS`, no value of the Setting.
- `verification.person_sees` that does not read as a list of the seven tokens reads as all seven.
- The kept counterexample: `found_on` and the input's digest are fields (`CounterexampleOrigin`), a bad `test_path`
  is refused (`verification.test_path_not_in_tree`).
- The Kani sample (`src/tests.rs`, `KANI_RUN`) stays written by hand from Kani's documented lines: no Kani runs on the
  builders' machine and no request leaves it. A verdict line that starts `VERIFICATION:- FAILED` is a failure
  whatever follows (a `#[kani::should_panic]` harness's parenthesis); a success is read only as the bare line or with
  "(encountered one or more panics as expected)": any other suffix stays `no_verdict`, never `holds`.
- A change a kept counterexample opened before, whose id is not at hand, ends in its own receipt word
  `verification.change_opened_not_entered`: never "kept".
- The core's page 14 (`put_table_row_in_batch`): this pack keeps NO row of its own (CHOICE[FV-no-kind]), so no row
  will be written with it; nothing waits for the Gate's door here. `read_rows_after`: the pack pages over no rows.
- The core's page 15 (landing 31): none of its ids is a need of this pack (FV-N1 is about `Undo::ByVerb`, not in it);
  the pack hears nothing and has no job, so C-9 and TASK-FILL-PLACE ask no line. TAG-N10: no verb calls a model.

## The third mend run (the second reading of code-verification-3)
- EVERY `mod name;` line, with or without a header, hands its own line (with its header and the `cfg` around it, and
  what the file it stands in was handed) to the files it may name; it goes on down their own `mod` lines. A
  candidate that deletes a `mod` line anywhere in the chain from the crate's root changes the digest of every
  statement below it (held `statement_text_changed`); a line moved within its file changes nothing. The twins: a
  `#[path]` line deleted, a `mod name { .. }` block turned into a `mod name;` line (its statements removed, the file's
  changed), a `mod name;` line turned into a block that leaves the file in the tree. A file never names itself.
- A CARGO FILE (each `Cargo.toml`, each file under `.cargo/`) is not read; the list carries its digest by path
  (`StatementList::cargo_files`, always written, as `unread_files` is). A candidate in which one differs from green's
  (changed, added or gone) is held with `cargo_file_changed`, a token of `HELD_ALWAYS`, whatever the Setting lists:
  `[lib] test = false`, `autotests = false`, a `[[test]]` with `test = false` or `required-features`,
  `[env] PROPTEST_CASES`. The pack decides nothing about their content.
- `queue.no_such_row` from the queue's reads is "the repository is not this place's", never "no earlier list" (which
  is an answer of `None`): the list refuses `verification.not_checked_here` and the filler answers `CouldNotRun`. The
  pack hands the queue only the repository the act names (the list's `repository`, the queue's own request's), at
  the act's place; the queue refuses any other.
- The log of a `NoVerdict` answer is no longer kept by the queue: no log a person must read comes with one here (the
  "adopted here" log comes with `Pass`).
- A body opens at the first `{` outside the signature's parentheses (a brace in a parameter of a multi-line property
  signature opened it before); `cr"..."` is a raw string.
- The adapters' tests moved from `src/tests.rs` to `src/tests/adapter_lists.rs` (not `adapters.rs`: `src/tests.rs`
  imports `crate::adapters`).

## The fourth mend run (an outside reading of the third; its HIGH lines the lead named)
- A returned contract output counts only with status 0 AND the name asked for, both read before its bytes
  (`body::list_of_output`): a failed list command with bytes that read is `CouldNotRun`, never a pass.
- The listing joins a verdict row to a statement only on the same file, symbol, text digest and rung, and only when
  one row bears them: a stale row, or one of two, reads "not checked on this tree".
- `#[path]` is resolved to the tree's key as rustc reads it for the simple cases (`./`, `../`; under `cfg_attr` it
  names its file as well as the module's own). An escape in the string, a raw string, a macro, a path from the root,
  and a `mod name;` inside an inline module whose `#[path]` moves its folder leave the naming file NOT READ
  (`file_not_read`, held always). A literal `include!` (read from the including file's folder) is an edge as a `mod`
  line is; one whose argument is no plain literal on its line leaves the file NOT READ. `include_str!` is no edge.
- A task holds no word of the repository (the lead's ruling; above, "What stays after an erase").
- A check with no candidate list kept yet answers `CouldNotRun` (log: the candidate's tree has no contract output of
  the check's name), a first check too: never an adoption. The producer of a first list is the queue's (the
  adapter's `list` as a command of the repository's plan, under `sandbox-runner`, G23): NOT PASSED with it; this
  pack builds none.
- WAITING FOR THE QUEUE'S NEXT RUN: under the queue's own scheduled check, the filler's nested read
  `queue.contract.output` is judged under the queue's Grant (the core keeps the calling pack's Grant on onward
  calls). The queue's next run names the read in its Grant; nothing changes here for it. Until then the fixture's
  Grant asks it (`tests/code_verification/queue_reads.rs`). MET IN THE FIFTH MEND RUN: the real queue's Grant names
  it, and this pack's own Grant names the read and the core's read power (see below).
- The outside reading's MED and LOW lines were not taken up in this run (the lead's order): the fifth took them up.

## The fifth mend run (merge-queue landed; the 18 MED lines of the outside reading)
- AGAINST THE REAL QUEUE: the fixture of the queue's reads is gone; the pack is a filler of the landed queue's port,
  named in its fast list, asked by its own step. The port's request and answer, `ContractOutputArgs`, its
  answer, `EnterArgs` and `Moved` are one type for both packs now (`forms-code-verification`, `forms-merge-queue`):
  when they were spelled twice, `QueueEnterArgs` lacked
  `made_by_task` at its end (the queue's section 0, point 2), so every `queue.enter` of `keep_counterexample` would not
  have read; mended. The filler binds its answer to the request's `inputs` (which name the request's batch since the
  queue's fourth run); its fence is never proved (`Fence::default()`); "no list yet" is the DONE answer `None`, "not
  this place's repository" the refusal `queue.no_such_row`, told apart in `read_list_or_wait`. A check this entry
  answers "no verdict" (a held read) starts nothing, so being asked again at the queue's pace starts nothing twice.
- THE GRANT: names the core's read power and `code.pointer.read` beside `queue.contract.output`: without the read power
  every nested read of the real queue was refused `queue.no_such_row` (inside the queue's own check and inside the
  Owner's own `verification.list`); without `code.pointer.read`, `queue.status` read green as `None` (it reads the
  pointer under every holder on the way).
- THE TASKS: `written_from` = the repository's row; `caller_key` = one digest of the task's fixed line, the repository,
  the statement's file, symbol and text digest, and the rung worked at. A second raise of one statement makes no
  second task (`a_second_run_of_the_same_raise_makes_no_second_task`).
- The reading's MED lines mended: Cargo.lock and rust-toolchain files are build inputs; files over a ceiling are named
  not read; a file is handed one digest of its naming lines, not its ancestors' texts (doubling at each level
  before); a raise's new pin is not a moved pin; a failed property claims the inputs it ran; the receipt of a fault
  trial says it started (`verification.fault_trial_started`). LOW: four keys at a project only; role names in tests;
  what the ban on two words covers.

## The sixth mend run (two MED lines of the second reading of the fifth)

- `start_task` reads what `tasks.create` answers under the finding's caller's key. A task that already stands and has
  not ended ends the act in `verification.finding_already_worked`, and `Started.stood` carries its state; nothing
  starts. A standing task that ENDED (done, failed, cancelled) is followed by the next attempt's key (made from the
  finding's key and the attempt's number; the first attempt keeps the finding's key), taken again ONCE as the brief's
  section 6, sentence 6 says; a finding whose second attempt ended too is refused with
  `verification.taken_again_once` (a changed statement or another rung is another finding). Before, the failed
  task's id came back as "raised" and nothing started. One door with the real `tasks`:
  `a_raise_whose_task_failed_starts_a_new_task_and_one_whose_task_stands_says_so`.
- The erase tests scan the LARGE BYTES the queue keeps a list in (the test set-up's `Vault::large_bytes_holding`):
  first where the list's own bytes sit (the queue's row), then that none hold them after the Owner's erase. Before,
  the needle sat in the filler's log record or in no row, and the check could not fail. The erase was right; the
  tests were blind (`an_erase_of_the_repository_takes_the_verdicts_and_the_large_bytes_of_its_lists`,
  `an_erase_reaches_everything_with_the_body_switched_off`).
- Added 49 lines of code (9 away) and 65 of tests (11 away).

## What is NOT done
- The adapter program `oneiron-verify-adapter` (`list`, `run`, `replay` inside a checker's image): it runs only under
  `sandbox-runner` (G23). Built pure: `list`, the readers of a run's output and the join into rows. The recorded
  output shapes are written from the tools' own printed lines as their documentation gives them (libtest's
  `test <path> ... ok`, proptest's `minimal failing input:`, libFuzzer's `INFO: Seed:`, `Done N runs`, `Test unit
  written to`, Kani's `Checking harness <path>...`, a check's `- Status:` and `- Description:` on two lines, `Failed
  Checks:`, `VERIFICATION:- SUCCESSFUL | FAILED`). NOT RECORDED FROM A REAL RUN: no Kani and no cargo-fuzz run on the
  builders' machine and no request leaves it. If a tool prints a path in another form than the join expects (the
  crate's name before the modules), its statements get no row: never a pass for the wrong statement.
- `replay` (the plain test of a counterexample; it writes a file in the checker's image) and the check that a kept
  test fails on the tree where its input was found: the queue's check of the change, G23.
- The verdict file of the last run is not read by `verification.list` (no check leaves it as a contract output yet):
  every statement reads "not checked on this tree" and `next` is `RunTheCheck` for each; `next` per rung is proved on
  the pure listing only (`next_follows_the_ladder`).
- The listing reads the list kept under `statements` only: an item `verification:<name>` keeps its list under
  `<name>`, which `verification.list` and the three task verbs do not find. Naming the check in `ListArgs` changes a
  published form; asked of the lead (LEAD.md).
- `keep_counterexample` enters its change with no `files` and no `symbols` (the queue orders holds by symbols): they
  are `code-history`'s ids of the change's files and names, read when that pack is built.
- A counterexample's `input_digest` is the digest of the input as the tool PRINTED it (or its artifact's path): the
  bytes that `replay` needs are read in the checker's image (G23). A plain test that fails is its own counterexample:
  its digest is its text's (`adapters/rows.rs`, the plain test's row).
- A raise across tools is held `statement_text_changed` when its source edit changes the statement's text: a digest
  of the promise apart from the tool's wrapper (what makes a property and a Kani harness the same statement) is not
  designed. The pin half is mended (a raise's new pin is not a moved pin).
- `try_faults` names the fixing commits the caller hands; resolving them from the repository's history waits for
  `code-history`.
- Lean, Verus, fast-check, Hypothesis, Bend: one module each later (the brief's section 7).
- The lens file of the statement list (read by `lens`): not written; waits for that pack's landing and G14.
- An attribute whose path only ends in `test` or `test_case` is read as a rung 1 test (`#[proptest]` of another
  crate would be listed at rung 1, not 2).
- The readings' LOW lines not mended: a read found done and not at hand on a second run is refused (asked of
  merge-queue: both reads keep their answers); a reading carries no package (two crates with one test path both read
  `no_verdict`, safe); `ChangeOpenArgs::counterexample` is a field code-history has not published (CV3-CODE-HISTORY:
  swap the form when it publishes); the Kani sample is written by hand.
- The reader does not follow a manifest's `path =` for a library or a test target: a target moved by `path` is a
  changed Cargo file (held), and a file it names is read with the crate-root layouts only.

## Names other packs lean on
None lean on it. Its names: `NAMES.md` in the job folder, and `src/lib.rs`, `src/forms.rs`.
