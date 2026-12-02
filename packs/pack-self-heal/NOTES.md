# pack-self-heal (`heal`): notes of the first build

- SMALL CODE: 1,409 lines of Rust for the spine (declaration, forms, the forms of `tasks` spelt again, the body), tests
  apart (454); with the six pure modules ported before it (1,627 code) the crate holds about 3,040 lines of code for
  the old self-heal's 18,253 (14,218 after the dropped and the other packs' files; about 3,900 of them tests).
- GOOD FOR CI: see `HAND-IN.md` of the run for the seconds of `tools/crate_seconds.sh pack-self-heal` on the builders'
  machine; the tests under `tests/` are ONE binary (`tests/heal`).
- UNTANGLED: one normal dependency of the core, `core-pack-api`; `pack-tasks` is a dev-dependency only.

## The gate (the brief's section 6), sentence by sentence

| # | Result | Test (in `tests/heal`) or the need |
|---|---|---|
| 1 | PASSED but the last clause | `gate::an_agent_files_a_diagnostic_saying_tier_1_and_the_stored_row_is_tier_2_with_no_text_and_the_same_content_is_one_row`. "The agent's next act is not held": on the test vault Check-in asks the Owner for every act of an agent, also under his never-ask row; that is Check-in's ladder for agents, not this pack's (a line for the lead, HEAL-AGENT-ASK). |
| 2 | NOT PASSED (the wake) | `gate::a_try_that_ends_failed_opens_after_one_tick_one_case_that_names_the_try_and_the_task_is_unchanged` proves the case and the unchanged task. The wake of the one `heal.case.route` names waits for `agent-dispatch` in the build (a build refuses a power no pack in it declares) and for the coach's agent id (`agentdef` reads). The checkpoint of the try is the record of a run: G15. |
| 3 | NOT PASSED | G15: every fixed rule reads the Gate's receipts, the search records or a run's record. `heal.detect` writes nothing until then, never a finding over sources it did not read. |
| 4 | PART | `gate::after_a_close_and_a_reopen_one_tick_opens_an_owed_case_once_and_the_same_finding_has_the_same_id_and_no_second_row`. The run of `heal.detect` over its window again: G15. |
| 5 | PART | `gate::the_proposer_of_a_repair_is_refused_its_settle_and_another_holder_settles_it`. A run of the proposer's lineage: G76. "Proved" after clean windows: G15 (`heal.prove` writes nothing: quiet is known only from the rule's run). |
| 6 | NOT PASSED | G77 (an act names its ground; a hook selects the acts that do) and G91. No hook is declared; `heal.auto` (RISKY) is read by no code until then. |
| 7 | NOT PASSED | G15 and G164: the acts of a run are in its record. `heal.revert_run` refuses `heal.run_record_unread`. |
| 8 | PART | `gate::a_guest_files_a_report_that_is_kept_and_listed_and_sent_nowhere_and_an_erase_of_a_try_reaches_its_case_and_its_diagnostics` (with the body switched off). "Another Guest does not read it": G82; the test pins today's gap (she reads it) so that it turns round when the core gives the rule. |
| 9 | PASSED | `gate::the_pack_takes_no_money_makes_no_outside_request_erases_nothing_and_touches_no_grant_roster_or_key`. |

The four every pack owes: installed and used with no step by hand (`Heal::open`: install, one tick; every test); close,
reopen and tick with the same result once (sentence 4's test); a second reader in another place or without the power
does not see (`owed::a_reader_in_another_place_or_without_the_power_does_not_see_a_diagnostic_or_a_case`); the erase
reaches everything with the body switched off (`owed::the_owners_erase_of_an_issue_leaves_no_word_of_its_note_in_any_stored_row_with_the_packs_body_switched_off`,
sentence 8's test, `owed::a_diagnostic_about_an_agent_goes_with_the_erase_of_that_agent_and_one_about_nobody_stands`).
Also: `owed::the_moves_of_an_issue_a_diagnostic_and_a_case_keep_their_rules` (a case handed through the real
`tasks.ask`), `owed::the_same_finding_at_two_places_is_two_rows_and_a_close_at_one_leaves_the_other`, `forms_match` (one request and one answer of `tasks` byte for byte, mistake 15), and three properties in
`src/tests.rs` (a heard key cut at the id's length; tier 2 or 3; an act and a proposal are two repairs).

Rules the spine keeps, each proved through the host: a model's finding lands as proposed and that model does not
close it (a person closes a finding of their own); the reporter alone withdraws an issue (`heal.issue.close`) and a
diagnoser dismisses it as no fault with a power of its own (`heal.issue.dismiss`, steward and up: a guest holds the
close of their own reports and not this); the proposer of a repair does not settle it; a case moves open, diagnosed,
handed, closed, and is reopened only from closed; the entry that hears skips a change it cannot read or write, never
refusing the stretch (the guide's mistake 13).

The test vault carries the Owner's own mode row "never ask for reversible work" (`Vault::never_ask_for_reversible_work`,
the core's verb): without it a guest's report waits for his yes. Roles (guest, steward, admin, delegate) are given with
the set-up's own `give`, as `let_in` gives a member's; no power by name.

## The old lines (`H/` = `crates/oneiron/src/self_heal/`, `L/` = `crates/oneiron/src/failure_ladder/`)

| Piece | Old | New (code) |
|---|---|---|
| The declaration: five kinds, the verbs, the keys (REWRITE) | `H/tables.rs`, `L/tables.rs`, `L/mod.rs`, `L/classify.rs`, `L/scope.rs`, `L/setting_keys.rs`: 295 | `lib.rs`, `declaration.rs`, `forms.rs`: 656 (the forms of 23 verbs and 5 rows) |
| A case opened where a try fails (REWRITE) | `L/ladder.rs`, `L/lineage.rs`, `L/healer_case.rs`: 562 | `body/cases.rs`: 164 (with review and residue); `tasks_forms.rs`: 128 |
| The repair as a link (REWRITE) | `H/repair/mod.rs`, `H/repair/validation.rs`: 274 | `body/repairs.rs`: 72 |
| What a diagnoser reads of a failure (REWRITE) | `H/heal_context.rs`, `H/heal_context/records.rs`: 762 | `heal.case.get` in `body/cases.rs` (the refs; the reads of each ref wait for G15) |
| A person's label (REWRITE) | `H/distillation.rs`: 519 | `heal.label` in `body/diagnostics.rs` (no mint of a rule: the design names no verb) |
| The detect job and where it reads (REWRITE) | `H/tier1_source.rs`, `H/scheduled.rs`, `H/sweep.rs`, `H/detector_pass.rs`: 991 | NOT BUILT (G15); the job is declared and writes nothing |
| The diagnostic, issues, the issuer's spine (PORT, the parts that read or write rows) | the write door, the report's store (`feedback/report/store.rs` 379, `feedback/report.rs` 189 in part) | `body/diagnostics.rs` 143, `body/issues.rs` 93, `body/mod.rs` 144 |
| The six pure modules (PORT) | ~3,100 (`PORTED.md`) | 1,627 |

## What stays after an erase, and why
- A diagnostic with no case and no actor (a finding about nobody) stays: it holds ids, typed values and moments, no
  word of the vault; it is closed by a later row. A diagnostic under a case goes with the case; under an actor with
  that person or agent. A blocked report's diagnostic is kept under its reporter.
- A case is made from the task's entity (`written_from`): the erase of the task takes it, and with it every
  diagnostic, repair and label kept under it.
- An issue's note is its document: the erase of the issue leaves no word (proved by a scan). The repair rows kept
  under it go with it. An issue is NOT made from a try's row (a report names its try by id): the erase of a try does
  not take an issue that names it (the brief's "sealed with a row it quotes" waits for a source the report would name).
- The kept answer of every write holds ids, counts and states (`Observed`, `Reported`, `CaseMoved`, `RepairMoved`).

## What is NOT done, and why
- The fixed rules over sources, the typed question and the proof by clean windows (G15, G9): `heal.detect` and
  `heal.prove` write nothing; ten of the thirteen keys (`heal.detect.window`, the four `heal.rule.*`, the three
  `heal.question.*`, `heal.case.after_transient`, `heal.proof.clean_windows`) and `heal.case.route` and `heal.auto`
  are read by no code yet: declared because the brief and the published names hold them (a line for the lead).
- The wake of a diagnoser (`dispatch.wake`): `agent-dispatch` is not in the build.
- The hook `heal.auto_test` (G77, G91). `heal.revert_run` (G15, G164).
- What a case blocks (the tasks that wait on it) and the residue's scores: no read verb of `tasks` gives the tasks
  that wait on one (`residue::walk_dependents` is ready for it); every score reads "nothing proved", oldest first.
- `heal.failures.review` of the caller's OWN agents: whose try it was is the run's record (G15); today it groups every
  case at the place.
- Another pack's class of diagnostic (G215): refused `heal.class_unknown`.
- A diagnostic stays on the machine that observed it; a second machine's list does not reach the first (sentence 3's
  last clause: a read answered by the machine that holds the rows is not in the core).
- `tasks.fail` names no try on its failed result: the case of such an end is keyed by the result's id (the try's end).
- A third report of a fault whose first issue is closed and whose follow-up stands open makes a second follow-up:
  "the same open issue" is looked up at the first issue's origin only (no index of follow-ups).

## The names other packs lean on
`NAMES.md` in the run's job folder: `heal.observe`, `heal.case.get`, `heal.diagnostics.list`, `heal.repair.link` with
their forms (`src/forms.rs`) and refusal words; no port; no kind another pack hears.
