# pack-self-heal (`heal`): notes of the first build and its first mend run

- SMALL CODE: the first build's spine was 1,409 lines of Rust; the first mend run added 435 and removed 205 lines of
  code (net 230: the records and later rows, a finding about an actor kept under that actor, the recurrence walk, the
  live-try check; twelve keys out), and the ported `rules.rs` was split in two (no line added). By `wc -l` (comments
  in) the spine stands at about 2,110 lines and the tests at about 830; with the six pure modules ported before it the
  crate holds about 3,300 lines of code for the old self-heal's 18,253 (14,218 after the dropped and the other packs'
  files; about 3,900 of them tests).
- The second mend run (a short one, after the landing) changed 14 lines of code in `body/repairs.rs` (net 4) and
  added about 70 lines of tests: one door, one pin and the close of an agent's finding.
- GOOD FOR CI: see `HAND-IN.md` of the run for the seconds of `tools/crate_seconds.sh pack-self-heal` on the builders'
  machine; the tests under `tests/` are ONE binary (`tests/heal`).
- UNTANGLED: one normal dependency of the core, `core-pack-api`; `pack-tasks` is a dev-dependency only.

## The gate (the brief's section 6), sentence by sentence

| # | Result | Test (in `tests/heal`) or the need |
|---|---|---|
| 1 | PASSED IN PART | `gate::an_agent_files_a_diagnostic_saying_tier_1_and_the_stored_row_is_tier_2_with_no_text_and_the_same_content_is_one_row`: tier 2, no text field, the agent's second filing ends done and writes no row (its receipt), the same content answers `already_stood` with one row. NOT PASSED: "the agent's next act is not held": on the test vault Check-in asks the Owner for every act of an agent, also under his never-ask row (HEAL-AGENT-ASK, with the chief). |
| 2 | PART | `gate::a_try_that_ends_failed_opens_after_one_tick_one_case_that_names_the_failed_result_and_the_task_is_unchanged`: after ONE tick one case of the failed end, its task named; the task's answer, every row under its id and every receipt stored before the tick unchanged. NOT PASSED: "names the try": `tasks.fail` names no try on its result and no verb of `tasks` ends a try as failed with the try named, so the case names the failed result (HEAL-TRY-OF-FAIL; the test pins it); "and its checkpoint" (G15); the wake of the one `heal.case.route` names (`agent-dispatch` is not in the build). |
| 3 | NOT PASSED | G15: every fixed rule reads the Gate's receipts, the search records or a run's record. `heal.detect` writes nothing until then, never a finding over sources it did not read. |
| 4 | PART | `gate::after_a_close_and_a_reopen_one_tick_opens_an_owed_case_once_and_the_same_finding_has_the_same_id_and_no_second_row`. The run of `heal.detect` over its window again: G15. |
| 5 | PART | `gate::the_proposer_of_a_repair_is_refused_its_settle_and_another_holder_settles_it`. A run of the proposer's lineage: G76. "Proved" after clean windows: G15 (`heal.prove` writes nothing: quiet is known only from the rule's run). |
| 6 | NOT PASSED | G77 (an act names its ground; a hook selects the acts that do) and G91. No hook is declared, and `heal.auto` (RISKY) is not declared until its reader lands (HEAL-UNREAD-KEYS). |
| 7 | NOT PASSED | G15 and G164: the acts of a run are in its record. `heal.revert_run` refuses `heal.run_record_unread`. |
| 8 | PART | `gate::a_guest_files_a_report_that_is_kept_and_listed_and_sent_nowhere_and_an_erase_of_a_try_reaches_its_case_and_its_diagnostics` (with the body switched off; the erase of the task takes the case, the finding under it, its close, its label and the case's repair); `owed::a_repair_of_a_finding_about_an_actor_is_written_from_that_finding_and_goes_with_the_erase_of_its_case_or_its_actor` (the same for a finding about an agent kept under the case, its label, its close and its repair). NOT PASSED: "an erase of a try reaches ... the diagnostics that name it" for a row that names the try only in what it holds (G135: a receipt or a try as the source of a derived row): a blocked report's issue (it holds the task and the try) and its finding (kept under the reporter, the try in its evidence) are written from neither and are LEFT by the task's erase; the first test pins this as today's, so that it turns round with G135. The same holds for any `heal.observe` finding that names a try only in its evidence. "Another Guest does not read it": G82; the test pins today's gap (she reads it) so that it turns round when the core gives the rule. |
| 9 | PART | RUN: `gate::a_diagnostic_is_labelled_closed_and_its_repair_settled_by_later_rows_and_no_row_of_the_pack_is_written_again` (label twice, link, settle, close: every row of the pack stored before each verb is stored after with the same bytes, one later row beside); the declaration: `gate::the_pack_takes_no_money_makes_no_outside_request_erases_nothing_and_touches_no_grant_roster_or_key`. NOT PASSED: "money: the typed question takes its hold below the typed path" (the question is not called: G9, G15); a case's and an issue's moves (note, hand, close, reopen, withdraw, dismiss) write their Entity's small facts again in place, as Memory's Entity does (the brief's shape for both): a later note stands over the earlier one. |

The four every pack owes: installed and used with no step by hand (`Heal::open`: install, one tick; every test); close,
reopen and tick with the same result once (sentence 4's test); a second reader in another place or without the power
does not see (`owed::a_reader_in_another_place_or_without_the_power_does_not_see_a_diagnostic_or_a_case`); the erase
reaches everything with the body switched off (`owed::the_owners_erase_of_an_issue_leaves_no_word_of_its_note_in_any_stored_row_with_the_packs_body_switched_off`,
sentence 8's test, `owed::a_diagnostic_about_an_agent_is_listed_at_its_place_and_goes_with_the_erase_of_that_agent_and_one_about_nobody_stands`). A reader at the place who is not shown a case is shown nothing kept under it: each such row is a
Memory row written from the case (or from a finding written from it), so Memory's reader of sources gives it to the
case's readers only (a finding about an actor: a row of a table read by the readers of its sources); `owed::a_repair_of_a_finding_about_an_actor_is_written_from_that_finding_and_goes_with_the_erase_of_its_case_or_its_actor`
reads Memory's stored lineage of each row about an agent kept under a case (the finding, its label, its close) and of
the repair, which names the finding (and so the case). NOT PASSED as a door of a READER: no door shows a reader at the place who is not
shown a case being refused these rows, because the test vault gives no such reader (a case sits at its task's place
at the level every reader there is given, and a Grant reaches a whole place: HEAL-READER-OF-CASE, a line for the lead).
Also: `owed::the_moves_of_an_issue_a_diagnostic_and_a_case_keep_their_rules` (a case handed through the real
`tasks.ask`), `owed::the_same_finding_at_two_places_is_two_rows_and_a_close_at_one_leaves_the_other`,
`owed::a_report_repeated_after_its_issue_is_closed_lands_on_one_open_follow_up` (the old recurrence index),
`owed::a_finding_without_its_moment_is_refused_and_the_same_content_at_another_moment_is_another_row`,
`owed::a_blocked_report_names_the_callers_own_live_try_or_is_refused_with_one_word`,
`owed::the_ids_the_pack_spells_for_a_case_and_a_finding_are_the_ids_memory_answers_from_its_put` (the tripwire of
HEAL-ENTITY-ID), `owed::a_diagnostic_about_an_agent_is_listed_at_its_place_and_goes_with_the_erase_of_that_agent_and_one_about_nobody_stands`
(the finding and its label go with the agent's erase; a guest at the place reads it), and in
`src/tests.rs` three properties (a heard key cut at the id's length; tier 2 or 3; an act and a proposal are two
repairs) and three declaration and rule tests (the one key declared; the link names no undo; a finding's state by its
writer's class). The forms of `tasks` this pack sends and reads are the types of `forms-tasks`, the crate `tasks` publishes
them in; their bytes (mistake 15) are kept there, in `kept_bytes.tsv`.

Rules the spine keeps, each proved through the host: a model's finding lands as proposed and that model does not
close it (a person closes a finding of their own), the same rule for the finding beside a blocked report; a blocked
report names the caller's own live try, shown through `tasks.get` at the call's place, or is refused `heal.no_such_try`;
a report lands on the open issue of its key, and a closed one has ONE follow-up keyed by the first and the closed
issue; a finding names the moment it is valid from; the reporter alone withdraws an issue (`heal.issue.close`) and a
diagnoser dismisses it as no fault with a power of its own (`heal.issue.dismiss`, steward and up); the proposer of a
repair does not settle it; nothing of a diagnostic, a label or a repair is written again (a close, a later label and a
settle are later rows); a case moves open, diagnosed, handed, closed, and is reopened only from closed; the entry that
hears skips a change it cannot read or whose task `tasks.get` refuses, and refuses the stretch when `tasks.get` is held
or its answer is not at hand (so the change is handed again).

The test vault carries the Owner's own mode row "never ask for reversible work" (`Vault::never_ask_for_reversible_work`,
the core's verb): without it a guest's report waits for his yes. Roles (guest, steward, admin, delegate) are given with
the set-up's own `give`, as `let_in` gives a member's; no power by name.

## The old lines (`H/` = `crates/oneiron/src/self_heal/`, `L/` = `crates/oneiron/src/failure_ladder/`)

| Piece | Old | New (code) |
|---|---|---|
| The declaration: five kinds, the verbs, the keys (REWRITE) | `H/tables.rs`, `L/tables.rs`, `L/mod.rs`, `L/classify.rs`, `L/scope.rs`, `L/setting_keys.rs`: 295 | `lib.rs`, `declaration.rs`, `forms.rs`: 656 (the forms of 23 verbs and 5 rows) |
| A case opened where a try fails (REWRITE) | `L/ladder.rs`, `L/lineage.rs`, `L/healer_case.rs`: 562 | `body/cases.rs`: 164 (with review and residue); the forms of `tasks` are the types of `forms-tasks` |
| The repair as a link (REWRITE) | `H/repair/mod.rs`, `H/repair/validation.rs`: 274 | `body/repairs.rs`: 72 |
| What a diagnoser reads of a failure (REWRITE) | `H/heal_context.rs`, `H/heal_context/records.rs`: 762 | `heal.case.get` in `body/cases.rs` (the refs; the reads of each ref wait for G15) |
| A person's label (REWRITE) | `H/distillation.rs`: 519 | `heal.label` in `body/diagnostics.rs` (no mint of a rule: the design names no verb) |
| The detect job and where it reads (REWRITE) | `H/tier1_source.rs`, `H/scheduled.rs`, `H/sweep.rs`, `H/detector_pass.rs`: 991 | NOT BUILT (G15); the job is declared and writes nothing |
| The diagnostic, issues, the issuer's spine (PORT, the parts that read or write rows) | the write door, the report's store (`feedback/report/store.rs` 379, `feedback/report.rs` 189 in part) | `body/diagnostics.rs` 143, `body/issues.rs` 93, `body/mod.rs` 144 |
| The six pure modules (PORT) | ~3,100 (`PORTED.md`) | 1,627 |

## What stays after an erase, and why
- A finding about NO actor is a Record of `heal.diagnostic`: under a case it is written from the case, and the erase
  of the case takes it, its close and its labels (written from the finding). With no case it stays: ids, typed
  values and moments, no word of the vault.
- A finding about a person or an agent is a row of `heal.diagnostic_of_actor` under that one's id: it goes with their
  erase (`goes_with people.person`), its close and its labels with it (later rows under its key); it is written from
  its case (the case's erase takes it) or, under no case, from its place's anchor (`heal.place`, a row that holds
  nothing and stays: read by anyone in the place, it makes the finding the place's).
- A repair of a finding about an actor is written from that finding's own row (an Entity from the pack's own plain
  row, since the landing of the seven moves): Memory shows it to a reader of the finding alone, and the erase that
  takes the finding (its case's, its actor's) takes the repair. HEAL-RECORD-OF-ACTOR is met; no repair names no source.
- A case is made from the task's entity (`written_from`): the erase of the task takes it, and with it every finding,
  repair and label written from it.
- A repair (an Entity) is written from what it mends, a settle from the repair: the erase of the mended case, issue or
  finding takes them.
- An issue's note is its document: the erase of the issue leaves no word (proved by a scan). An issue is NOT made from
  a try's row (a report names its try by id): the erase of a try does not take an issue that names it (the brief's
  "sealed with a row it quotes" waits for a source the report would name). A blocked report's finding is about its reporter: a row
  under the reporter's id, the place's.
- The kept answer of every write holds ids, counts and states (`Observed`, `Reported`, `CaseMoved`, `RepairMoved`).

## What is NOT done, and why
- The fixed rules over sources, the typed question and the proof by clean windows (G15, G9): `heal.detect` and
  `heal.prove` write nothing; `rules`, `question` and `proof` are ported and not called (PORTED.md).
- Twelve of the brief's keys are published and NOT declared until the code that reads them lands (HEAL-UNREAD-KEYS,
  the lead's word): the names page lists each with its need. `heal.detect.every` is declared: Schedule reads it.
- The wake of a diagnoser (`dispatch.wake`): `agent-dispatch` is not in the build.
- The hook `heal.auto_test` (G77, G91). `heal.revert_run` (G15, G164).
- What a case blocks (the tasks that wait on it) and the residue's scores: no read verb of `tasks` gives the tasks
  that wait on one (`residue::walk_dependents` is ready for it); every score reads "nothing proved", oldest first.
- `heal.failures.review` of the caller's OWN agents: whose try it was is the run's record (G15); today it groups every
  case at the place.
- Another pack's class of diagnostic (G215): refused `heal.class_unknown`.
- A diagnostic stays on the machine that observed it; a second machine's list does not reach the first (sentence 3's
  last clause: a read answered by the machine that holds the rows is not in the core).
- `tasks.fail` names no try on its failed result: the case of such an end is keyed by the result's id (HEAL-TRY-OF-FAIL).
- A door for the entry that hears with `tasks.get` held (the stretch refused): `tasks.get` is not held on the test
  vault; a stand-in core that holds it is left to a next run.
- An agent's `heal.report_blocked` through the base host: it is held with no ask open to the Owner (HEAL-AGENT-ASK).

## The names other packs lean on
`NAMES.md` in the run's job folder (the mend run's page, whole): `heal.observe`, `heal.case.get`,
`heal.diagnostics.list`, `heal.repair.link` with their forms (`src/forms.rs`) and refusal words (new:
`heal.no_such_try`); the kinds' shapes (the diagnostic and the label are Records, the repair an Entity); the one key
declared, and the twelve published and not declared yet; `diagnostic_record_of` and `case_of_try`; no port; no kind
another pack hears.
