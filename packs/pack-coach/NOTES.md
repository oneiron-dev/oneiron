# pack-coach (`coach`): notes of the first build

- SMALL CODE: 418 lines of Rust, tests apart (`src/lib.rs` 228, `src/declaration.rs` 190; most of them the names
  with their doc lines), against 4,371 old lines this pack stands for (the brief's eight REWRITE rows), and 1,804 old
  lines dropped. The definition and the fifteen recipes are 445 lines of text, not Rust. Tests: 280 lines
  (`src/tests.rs` 75, `tests/coach/main.rs` 205).
- GOOD FOR CI: `tools/crate_seconds.sh pack-coach` on the builders' machine (median of 3, loaded): check after a one-line
  edit 0.16 s, the workspace check after it 0.32 s, the tests 1.30 s; 698 lines of Rust in the crate.
  `python3 -I tools/test_change.py pack-coach`: 11 passed in 1.5 s after a warm build.
- UNTANGLED: the crate names `core-pack-api` alone; its tests name `proofs-host` and the core crates whose forms they
  read.

## What it is
The Coach as data, with NO body (`BodyForm::None`): one kind, `coach.note` (an entity of Memory's whose document is
the plain lines of one wake, in the word index, its lineage and archive mark going with it), 23 keys and 16 files
pinned by hash (the Coach's definition `agents/coach.md` and fifteen recipes). No verb, job, hook, port, outside
request or role preset: a pack with no body declares none today (`pack.nothing_runs_it`).

What waits for the core, ready in code the declaration does not call:
- `declaration::jobs_waiting_for_g22`, behind `// NEED[G22]`: the eight jobs (`When::Setting(coach.<job>.every)`, on
  the home machine, may be taken again, paid, power `dispatch.wake`; `coach.tune` lapses after a day), each cadence
  key's change hook that arms its job again, the Grant the pack asks for itself (`dispatch.wake`) and the receipt
  words `coach.wrapped`, `coach.left_owed`. The test `todays_build_refuses_the_coachs_jobs_for_a_pack_with_no_body`
  proves the build refuses them today; it is the one to turn when G22 lands, and the job then names its verb
  (`dispatch.wake` for the Coach, the recipe by its pin).
- `declaration::agent_waiting_for_g30`, behind `// NEED[G30]`: the agent `coach.coach`, label "The Coach", its
  definition the file `agents/coach.md`, its Grant `declaration::agent_powers()`.

## The keys
Every key sits at the vault. The cadences are a `Trigger::Every` value (`{"every_ms": 86400000}`), as Schedule reads
a cadence key: an Int is refused by Schedule (`schedule.not_a_cadence`).
| key | type | default | mark | rule |
|---|---|---|---|---|
| `coach.<job>.every` (8) | Map (Trigger) | one day | NORMAL | NotComparable |
| `coach.<job>.on` (8) | Bool | true; `coach.distill.on` false | NORMAL | FalseIsStricter |
| `coach.improve.min_outcomes` | Int | 5 | NORMAL | LargerIsStricter |
| `coach.distill.sessions` | Int | 8 | NORMAL | NotComparable |
| `coach.tune.threshold_step` | Int | 50 (thousandths) | NORMAL | NotComparable |
| `coach.tune.threshold_floor` | Int | 500 (thousandths) | NORMAL | NotComparable |
| `coach.tune.batch` | Int | 256 | NORMAL | NotComparable |
| `coach.model.effort` | Name | `medium` | NORMAL | NotComparable |
| `coach.line.when_empty` | Name | `wait` | RISKY | NotComparable (COACH-ORDERED-NAME) |

`coach.distill.on` ships OFF: the two verbs its recipe calls are not built (`skills.from_talk` waits for the pack
`talk`; `attribution.lesson.propose` was withdrawn until G99). Every other recipe's craft is on `rebuild`.

## The Grant asked for the Coach (choice 3, `// CHOICE[coach-3]`)
`memory.read`, `memory.derive`, `heal.observe`, `heal.repair.link`, `skills.save`, `skills.fork`, `skills.from_talk`,
`experiment.open`, `.fork`, `.weave`, `.measure`, `.prune`, `.cases.author`, `attribution.judge`,
`attribution.lesson.propose`, `health.check.complete`, `model.model.put`, `tasks.ask`, and, as the "read" of the
brief's list, the crafts' read verbs the recipes read through (a read verb's power is its own name): `heal.issues.list`,
`heal.diagnostics.list`, `heal.case.get`, `health.card.get`, `health.cards`, `skills.get`, `skills.list`,
`experiment.cases.get`, `experiment.verdict.get`, `attribution.reliability`, `attribution.outcomes`,
`feedback.arrived.list`, `feedback.bundle.read`, `model.offers`, `tasks.get`. NOT: the class `engine.controls` (G142),
any delete, erase or archive, `skills.admit`, `skills.archive`, `dispatch.wake`. A unit test holds the definition's
text to this list.

## The gate (the brief's section 6), sentence by sentence
| sentence | result | test or need |
|---|---|---|
| 6.1 one agent the pack brought, its powers, a delete and `skills.admit` refused | NOT PASSED | G30 (no agent is there: the install brings none, proved by `the_pack_is_installed_with_no_body_...`). The Grant's content: `the_coachs_grant_holds_no_delete_no_admit_and_no_archive` (a unit test of data, not the sentence) |
| the install with no body (the lead's part of 6.1) | PASSED | `the_pack_is_installed_with_no_body_its_kind_keys_and_files_are_in_the_catalogue_pinned_by_hash_and_no_row_is_written_and_nothing_is_armed` |
| 6.2 a job wakes the Coach once; one run; one note | NOT PASSED | G22, G30, G14, CORE-WRITES-PACK-ROWS |
| 6.3 a late job runs once after a reopen; no second run | NOT PASSED (runs) | G22 (and COACH-LAPSE-CADENCE for `tune`) |
| 6.3 the key part: cadences hold across a reopen, a tick owes nothing | PASSED | `the_cadence_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing_of_this_pack` |
| 6.3 the door that turns with G22 | PASSED (today's refusal) | `todays_build_refuses_the_coachs_jobs_for_a_pack_with_no_body` |
| 6.4 `skills.fork` a candidate; no admit by the Coach or its child | NOT PASSED | G30 and `skills`' admission; nothing proved by an agent made by hand |
| 6.5 `skills.archive` with no power becomes one proposal | NOT PASSED | G64 |
| 6.6 the Coach sets an `engine.controls` cadence; a RISKY key goes to the Owner | NOT PASSED (the Coach) | G30, G142 |
| 6.6 and 6.9 the key part: a RISKY key refused to the ordinary Grant, set by the Owner | PASSED | `a_risky_key_of_the_coach_is_refused_to_a_holder_of_the_ordinary_grant_with_setting_risky_needs_owner_and_set_by_the_owner` |
| 6.7 a reader not shown a note's sources reads no note | NOT PASSED | CORE-WRITES-PACK-ROWS (no note can be written by its writer) |
| 6.8 an erase of a source reaches the note | NOT PASSED | CORE-WRITES-PACK-ROWS |
| 6.9 the key part: `coach.line.when_empty` at `wait` holds across a reopen | PASSED | `coach_line_when_empty_at_wait_holds_across_a_reopen` |
| 6.9 a due wake waits on an empty line; no model is called | NOT PASSED | G22 and the payer (G83) |
| the second reader who must not | PASSED (keys) | `a_member_without_the_grant_for_settings_changes_no_key_of_the_coach` |
| the erase with the body off | NOT APPLICABLE YET | the pack writes no row; the note's erase is 6.8 |

## The old lines (REWRITE: the old code is the list of cases; nothing is ported as code)
| piece | old files (lines) | here |
|---|---|---|
| the declaration | `dreamer_runner/maintenance/coach.rs` (804), `federation/system_agent_grant.rs` (rows 196-209) | `src/declaration.rs`, `src/lib.rs` |
| `issues`, `cases`, `card_asked`, the four heal drafts | `oneiron-server/src/ai_host/coach_heal.rs` (265), `coach_health.rs` (219), `dreamer_runner/maintenance/coach_heal.rs` (710) and its folder (105); the drafts of `coach_repair.rs`, `coach_prompt_repair.rs`, `coach_environment.rs`, `coach_diagnostic.rs` as the author's four drafts | `recipes/issues.md`, `cases.md`, `card_asked.md`, `heal/*.md` |
| `audits` | `coach_host/seal_checks.rs` (373), `seal_checks/checker.rs` (174) | `recipes/audits.md` (the judge's instruction kept word for word; FIX 3611) |
| `improve`, `cases_author`, `seats` | `coach_host/archive_axes.rs` (95), `research_oracle.rs` (125), `fork_promote.rs` (107), `type_tree_upkeep.rs` (92), `coach/archive_axes.rs` (76), `coach/eval_measurement.rs` (60), `coach_research.rs` (119); the offer files of `skill_optimize/offer*` and `task_verb/training_offer_ask*` | `recipes/improve.md`, `cases_author.md`, `seats.md` |
| `judgments`, `distill` | `coach_host/attribution_audits.rs` (41), `attribution_labels.rs` (35), `judge_label_rechecks.rs` (351) | `recipes/judgments.md`, `distill.md` |
| `tune` | `weave_digest_settings.rs` (157), `retrieval_skill_review.rs` (221), `topology_audit.rs` (179), `coach/person_threshold.rs` (141), `coach/think_threshold.rs` (249), `weave_digest/changes/draft.rs` (341), `weave_digest/coach.rs` (289) | `recipes/tune.md` (both topology questions word for word; FIX 5495, 5609, 6166, 7105, 7817, 8708, 2437) |
| `triage` | `ai_host/feedback_triage.rs` (542) and folder (882), `maintenance/feedback_triage.rs` (140) and folder (69) | `recipes/triage.md` (the text itself is `maker-feedback`'s `skills/feedback-triage/SKILL.md`) |
| DROP | `weave_digest/changes.rs` (800), `coach_host.rs` (727), `coach_host/wake.rs` (99), `authority/policy.rs` (178) | invariants: in `recipes/tune.md` (cases 3, 10 and the owner's edit wins), the jobs' declaration (once per occurrence, late once), `dispatch.wake` (a replay is the same wake), the core's stamp |

## What stays after an erase
The pack writes no row. A `coach.note`, once its writer exists, is erased with its lineage: the writer cites the run
and every receipt and row its lines speak of in `written_from` (the rule in `src/lib.rs`, `fields`).

## What is NOT done, and why
- The jobs, the agent, the note's writer, the recipe's read: G22, G30, CORE-WRITES-PACK-ROWS, G14 (built by the chief
  in this wave; the lead's ruling: no small body whose entries only wake the agent).
- The recipes that ask a power the brief's Grant does not hold go through `tasks.ask`: the axes of `improve`
  (`experiment.archive.axes.propose` is named and not built), the labels of `judgments` (`attribution.label`), the
  child run of `audits` on another family (no `dispatch.child_run` in the Grant). The lead decides whether the Grant
  widens.
- `triage` reads sealed feedback: `feedback.arrived.list` answers the Owner alone until `maker-feedback`'s MAKER-N5;
  the recipe says an empty list proves nothing and files nothing.
- `agent-health`'s key `health.card.drafter` defaults to the definition name `coach`; the agent here is `coach.coach`.
  G30 decides the brought agent's name; the two must meet.

## Names others lean on
None: no pack leans on this one. The names (kind, keys, files, jobs, the agent) are in `src/lib.rs`.
