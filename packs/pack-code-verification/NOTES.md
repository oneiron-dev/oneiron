# pack-code-verification: notes of the first build

**Three numbers** (on the builders' machine, shared, load about 27 to 31): 1,881 lines of Rust in `src/` apart from
the tests (607 lines of tests; 2,488 in all, `tools/check_budget.py`); `cargo check -p pack-code-verification` after
a one-line edit 0.48, 0.54 and 0.91 s (`tools/crate_seconds.sh`, three runs); `cargo test -p pack-code-verification`
4.2, 3.4 and 2.7 s for 29 tests.

The pack has no old code (0 old lines: proposed by a design, no row of the old map). Every rule here is one its
brief or its design states. The design was written by one session and has not been read by a second reader.

## What is built
- `src/direction.rs`: THE REFEREE'S RULE, pure. Two statement lists (green's and a candidate's) give every difference,
  statement by statement (identity: file and symbol), each with a direction. Held for a person when
  `verification.person_sees` lists its token: a statement removed, its text changed, a rung lowered, a bound lowered, a
  sample count lowered, an assumption added, a checker's pin moved. Never held, whatever the Setting holds: a
  statement added, a rung raised, a bound or count raised, an assumption removed. A bound and a count are compared on
  one rung only (a raised rung drops the count and states a bound). A bound that appears where none stood (none: every
  input) is lowered; a count that no longer reads is lowered. A list is read strictly: whole bytes, ceilings in code,
  one identity once (a candidate cannot hand the judge two entries for one statement to pick from).
  Properties over both orders of two lists: every difference has its mirror in the other order; no change is a
  strengthening both ways; a list against itself has no difference and the order of entries does not matter; adding
  is never held; removing always is; only listed weakening tokens are held.
- `src/verdict.rs`, `src/sentence.rs`, `src/audit.rs`: the verdict file (every field of the brief's section 2), read
  strictly; two rules no adapter can talk past (a proof with any `sorry`, `admit` or `Admitted` is no `holds` at rung
  4: it is no verdict; a `violated` with no plain test is no red: no verdict until one comes back); `next` by the
  design's table 3.3; a `holds` printed as one sentence with its six lines; no sentence says "verified" or "bug-free".
- `src/adapters/`: the adapters' `list` over a tree's files, one module per tool: plain Rust `#[test]` (rung 1),
  proptest (rung 2, the block's case count, else 256), cargo-fuzz (rung 2, one per target file), Kani (rung 3, the
  `#[kani::unwind(N)]` bound, `kani::assume` and `kani::stub` as assumptions). Run once over the engine's own files
  named in the brief's section 3 (not a committed test: they are another repository's): both fuzz targets of the
  crypto crate and the three properties of `parser_props.rs` at rung 2 with 4,096 and 2,048 cases, both harnesses of
  `tombstone_kani.rs` at rung 3 with bound 17. Found by the first test and mended: a proptest block's own `#[test]`
  attribute had listed a property at rung 1.
- `src/body.rs`: `verification.raise`, `.try_faults`, `.campaign` each start ONE task through `tasks.create` (nested,
  at the call's place) whose brief carries the skill, the caller's cap or budget and the keys' values; they answer the
  task's id only. `verification.keep_counterexample` opens a change (`code.change.open`, NAMES[code-history]) and
  enters it (`queue.enter`); it answers two ids. `verification.list` reads green through `queue.status` and the
  tree's statement list through a read verb of `merge-queue` that does not exist yet (READ-VERB). The entry
  `verification.statement_list` fills `queue.check` (a read: it counts, reserves, runs and sends nothing; it keeps no
  answer): it reads both lists, answers `Pass` with `person_sees` naming the weakening differences the Setting lists
  (held for a person, never a red), `Pass` when green names no tree, `CouldNotRun` when a list cannot be read.

## The gate (the brief's section 6), sentence by sentence
| # | state | need | what is proved, and where |
|---|---|---|---|
| 1 | NOT PASSED | READ-VERB merge-queue; G23 (the adapter's `list` runs in a checker image) | the list's rule: `the_list_finds_tests_at_rung_one_then_a_property_a_fuzz_target_and_a_harness_at_rungs_two_two_and_three` (pure); the pack adds no file to a repository |
| 2 | NOT PASSED | waits for the pack `sandbox-runner`; G23, G3 | every field of a verdict file from a run: `a_runs_readings_and_the_list_make_the_verdict_file_with_every_field`; the sentence: `a_holds_prints_one_sentence_with_six_lines_and_never_the_forbidden_words`, `a_verdict_file_reads_back_strictly`; the readers: `the_runners_output_gives_each_test_its_verdict_and_proptests_minimal_input`, `libfuzzers_output_gives_a_crash_as_violated_and_a_finished_run_as_its_sample` (pure) |
| 3 | NOT PASSED | waits for the packs `sandbox-runner`, `code-history`, `merge-queue`; G23, G4 | `keep_counterexample` built; `a_violation_counts_only_with_its_plain_test` (pure) |
| 4 | NOT PASSED | READ-VERB merge-queue; waits for `merge-queue` to land (the port) | a moved pin from the adapters' list to the judge: `a_candidate_that_moves_a_checkers_pin_is_held`; the judge: `each_weakening_of_the_brief_is_held_and_each_strengthening_is_not`, the properties of `direction`, `the_entry_holds_a_weakened_list_for_a_person_and_passes_an_added_statement`, `a_proof_with_any_gap_is_no_holds_at_rung_four` (pure) |
| 5 | NOT PASSED | waits for the pack `sandbox-runner`; NEW (a reserved exit status says "no verdict"), G23 | this side: no verdict and error are neither pass nor red (`next_follows_the_ladder`, the sentence test); a bound too small is no verdict, never a counterexample (`kanis_output_gives_a_bound_too_small_as_no_verdict_never_a_counterexample`); a read that waits is `NoVerdict`, asked again (in the entry's test); a statement with no run reads "not checked on this tree" (`a_statement_with_no_run_reads_not_checked_on_this_tree`) |
| 6 | NOT PASSED | waits for the pack `tasks`; the last clause waits for the pack `code-workspace`; G4 | the raise's nested `tasks.create` is reached through the Gate: `installed_and_used_with_no_step_by_hand` (refused `gate.no_such_verb` with no `tasks` in the build) |
| 7 | NOT PASSED | READ-VERB merge-queue (the reader who may read cannot be shown a list yet) | the reader who may not read is refused: `a_second_reader_who_must_not_see_does_not_see`; the pack keeps no row: `an_erase_reaches_everything_with_the_body_switched_off` |
| 8 | NOT PASSED | waits for `tasks` and a model's verb (money), `sandbox-runner` (network `none`) | no verb of the pack deletes (every write is reversible work and writes no row: the owed tests find no row of the pack); a removed statement is held (pure); no RISKY key |

The four every pack owes, in `tests/code_verification/owed.rs`: `installed_and_used_with_no_step_by_hand`,
`close_reopen_and_tick_give_the_same_answers_once`, `a_second_reader_who_must_not_see_does_not_see`,
`an_erase_reaches_everything_with_the_body_switched_off`.

## Old lines
| piece | old lines it stands for |
|---|---|
| all | 0 (no old code is this pack's; the brief's section 3) |

## What stays after an erase
Nothing of this pack's: it declares no kind and writes no row. Its writes leave rows in `tasks`, `code-history` and
`merge-queue`, under their rules.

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
- `// CHOICE[FV-audit-from-memory]`: the assumption markers (`sorry`, `admit`, `Admitted`, `kani::assume`,
  `kani::stub`; Verus' `assume` and `external_body` wait for its module) are the design's list from memory; NOT checked against each tool's documentation in
  this build (no request leaves it). A word inside a comment counts (the stricter side).
- `verification.bites.seeded_faults`: the brief says NotComparable; the core refuses an absent default on a key with no
  order and a strictest value at the loosest end, so it is LargerIsStricter with absent (the tool's own count) at the
  strictest end.
- `verification.person_sees` is NORMAL (the brief's ruling (a)): whoever holds the power to set it (the core's
  `setting.set`) at the vault or at the repository's project may change it, not the Owner alone. The brief's doubt stands for the owner: it guards the referee, and it is the only candidate
  for RISKY.
- The brief's receipt word `verification.raise_blocked` is not declared: no act of this pack ends in it (what blocked
  a raise is its task's result, kept by `tasks`). `verification.no_adapter` refuses a raise, a fault trial or a
  campaign of a statement whose file no adapter of this build reads (Rust only today), before any task starts.
- The Grant it asks for itself holds the entry's power and the four verbs its bodies call (`tasks.create`,
  `code.change.open`, `queue.enter`, `queue.status`). The brief's `buildcache.lookup` and `buildcache.store` are not
  asked: no code of this build calls them (they come with the read of a run's verdict file off the merge path).
- The filler's entry decodes the Gate's frame directly (`ActInput::args`), as `merge-queue`'s names say.
- The verdict file and the statement list are postcard (the core's one encoding), not a format of the pack's own.
- A statement's own name is printed as the repository wrote it: a function named with the word "verified" puts that
  word into its sentence. The pack itself never writes it.

## What is NOT done
- The adapter program `oneiron-verify-adapter` (`list`, `run`, `replay` inside a checker's image): it runs only under
  `sandbox-runner` (G23). Built pure: `list`, and the readers of a run's output (`adapters::libtest`,
  `cargo_fuzz::read`, `kani::read`), tried on recorded output shapes written from the tools' own printed lines as this
  builder knows them (libtest's `test <name> ... ok`, proptest's `minimal failing input:`, libFuzzer's `INFO: Seed:`,
  `Done N runs`, `Test unit written to`, Kani's `Checking harness`, `VERIFICATION:- SUCCESSFUL | FAILED` and its
  unwinding assertion): NOT checked against a real run or the tools' documentation in this build. The step that
  joins a run's readings with the list into the rows of a verdict file is built (`adapters::rows`): a failing plain
  test is its own counterexample; a failing property reads no verdict until `replay` writes its plain test. Not
  built: `replay` (it writes a file in the checker's image).
- Lean, Verus, fast-check, Hypothesis, Bend: one module each later (the brief's section 7).
- The byte-for-byte comparison of one request and one answer with `merge-queue`'s own crate: it has not landed; the
  field order is checked against the published names (`the_port_forms_encode_in_the_published_field_order`).
- The lens file of the statement list (read by `lens`): not written. Its `tree` is the JSON of `lens`' GeneratedLens
  atoms, which its names do not publish as text; a tree written from memory would be a stand-in. Waits for that pack's
  landing (a dev-dependency to check the file against `lens.check`) and G14.
- `replay` (the plain test of a counterexample) and Lean, Verus, fast-check, Hypothesis and Bend.
- The verdict file of the last run is not read by `verification.list` (no read verb gives it): every statement reads
  "not checked on this tree" until one does.

## Names other packs lean on
None lean on it. Its names: `NAMES.md` in the job folder, and `src/lib.rs`, `src/forms.rs`.
