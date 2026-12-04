# pack-coach (`coach`): notes of the first build and of its mend run

- SMALL CODE: 437 lines of Rust, tests apart (`src/lib.rs` 238, `src/declaration.rs` 199; most of them the names
  with their doc lines), against 4,371 old lines this pack stands for (the brief's eight REWRITE rows), and 1,804 old
  lines dropped. The definition and the fifteen recipes are 487 lines of text, not Rust. Tests: 497 lines
  (`src/tests.rs` 120, `tests/coach/main.rs` 377).
- GOOD FOR CI: `tools/crate_seconds.sh pack-coach` on the builders' machine (median of 3, loaded): check after a one-line
  edit 0.16 s, the workspace check after it 0.32 s, the tests 1.30 s; 698 lines of Rust in the crate.
  `python3 -I tools/test_change.py pack-coach` after the mend run: 14 passed, 24 s on the loaded machine (the host
  tests 20 s: the two note doors each write, read and erase through the base host).
- UNTANGLED: the crate names `core-pack-api` alone; its tests name `proofs-host` and the core crates whose forms they
  read.

## What it is
The Coach as data, with NO body (`BodyForm::None`): one kind, `coach.note` (an entity of Memory's whose document is
the plain lines of one wake, in the word index, its lineage and archive mark going with it), 15 keys (a cadence for
each of the eight jobs and seven numbers) and 16 files pinned by hash (the Coach's definition `agents/coach.md` and fifteen recipes). No verb, job, hook, port, outside
request or role preset: a pack with no body declares none today (`pack.nothing_runs_it`).

What waits for the core, ready in code the declaration does not call:
- `declaration::jobs_waiting_for_g22`, behind `// NEED[G22]`: the eight jobs (`When::Setting(coach.<job>.every)`, on
  the home machine, may be taken again, paid, power `dispatch.wake`; `coach.tune` lapses after ONE FIXED DAY,
  COACH-LAPSE-CADENCE), each cadence key's change hook that arms its job again, THE EIGHT SWITCHES `coach.<job>.on`
  (`// NEED[COACH-JOB-SWITCH]`: a job armed only while its switch is on; a bodyless pack cannot read a switch, and a
  recipe that read it would pay for a wake to learn it is off, so no switch is declared before its job), the Grant
  the pack asks for itself (`dispatch.wake`) and the receipt words `coach.wrapped`, `coach.left_owed`. The test
  `todays_build_refuses_the_coachs_jobs_for_a_pack_with_no_body` proves the build refuses them today and pins the
  switches' defaults and tune's fixed day; it is the one to turn when G22 lands, and the job then names its verb
  (`dispatch.wake` for the Coach, the recipe by its pin).
- `declaration::agent_waiting_for_g30`, behind `// NEED[G30]`: the agent `coach.coach`, label "The Coach", its
  definition the file `agents/coach.md`, its Grant `declaration::agent_powers()`.

## The keys
Every key sits at the vault. The cadences are a `Trigger::Every` value (`{"every_ms": 86400000}`), as Schedule reads
a cadence key: an Int is refused by Schedule (`schedule.not_a_cadence`).
| key | type | default | mark | rule |
|---|---|---|---|---|
| `coach.<job>.every` (8) | Map (Trigger) | one day | NORMAL | NotComparable |
| `coach.improve.min_outcomes` | Int | 5 | NORMAL | LargerIsStricter |
| `coach.distill.sessions` | Int | 8 | NORMAL | NotComparable |
| `coach.tune.threshold_step` | Int | 50 (thousandths) | NORMAL | NotComparable |
| `coach.tune.threshold_floor` | Int | 500 (thousandths) | NORMAL | NotComparable |
| `coach.tune.batch` | Int | 256 | NORMAL | NotComparable |
| `coach.model.effort` | Name | `medium` | NORMAL | NotComparable |
| `coach.line.when_empty` | Name | `wait` | RISKY | NotComparable (COACH-ORDERED-NAME) |

DECLARED WITH G22 (not today): `coach.<job>.on` (8), Bool, NORMAL, FalseIsStricter. Default on, but OFF for four
jobs whose recipe reads or calls what is not there: `coach.distill` (the ended sessions and `skills.from_talk` wait
for the pack `talk`; `attribution.lesson.propose` was withdrawn until G99), `coach.judgments` and `coach.tune` (their
steps on the typed path's picks and records are `// NAMES[typed-judgments]`: that pack publishes no verb for them),
`coach.audits` (a check files only on the model read on a receipt after its calls, and no verb reads a receipt for an
agent: G15; `health.check.complete` refuses an agent until G76). Until COACH-JOB-SWITCH lands, a switch would turn
nothing off. WHAT WOULD RUN TODAY of the two switched off by the lead's ruling: `judgments` steps 1 and 2
(`attribution.outcomes`, `attribution.judge`, `tasks.ask`) and `tune` steps 2 to 4 as proposals by `tasks.ask`; their
whole jobs stay off as ruled.

## The Grant asked for the Coach (choice 3, `// CHOICE[coach-3]`)
EVERY POWER IS THE POWER OF A VERB A STEP CALLS (the lead's ruling; the unit test
`every_power_of_the_coachs_grant_is_the_power_of_a_verb_a_step_calls` holds the list against the steps' texts, and
the core's power against the core's own declaration of its verbs) AND THE OTHER WAY (the unit test
`every_step_that_reads_names_a_verb_the_grant_serves_or_carries_its_mark`: a step that reads names a served verb, or
carries `// NAMES[<pack>]` or `// NEED[<id>]`; it checks by step, not by clause): `memory.read` (the job's last note
by `memory.read_by_kind` and `memory.read_document`, a seal's record by `memory.read_row`), `memory.write` (for
`memory.put_entity` and `memory.edit_document`, which write the wake's `coach.note`; `// NEED[CORE-WRITES-PACK-ROWS]`.
TODAY IT OPENS EIGHTEEN VERBS at every place the Grant reaches, not this pack's note alone: Memory's
`memory.put_record`, `memory.put_entity` of any kind, `memory.edit_document`, `memory.state_claim`,
`memory.supersede_claim`, `memory.withdraw_claim`; Scope's nine roster moves on rooms and threads; Project's
`project.propose`, `project.dismiss`, `project.revise`. The core's writer admission for a kind will narrow it; until
then only the definition holds the Coach to its note, and the unit test
`the_definition_names_every_verb_memory_write_opens_today` holds the definition to the core's list), `tasks.get`, `heal.observe`, `heal.repair.link`, `skills.fork`, `skills.from_talk`,
`experiment.open`, `.fork`, `.weave`, `.measure`, `.prune`, `.cases.author`, `attribution.judge`,
`attribution.lesson.propose`, `health.check.complete`, `model.model.put`, `tasks.ask`, and the crafts' read verbs a
step reads through (a read verb's power is its own name): `heal.issues.list`, `heal.diagnostics.list`,
`heal.case.get`, `health.card.get`, `health.cards`, `skills.get`, `experiment.cases.get`, `experiment.verdict.get`,
`attribution.reliability`, `attribution.outcomes`, `feedback.arrived.list`, `model.offers`. GONE in the mend run (no
step calls a verb under them): `memory.read`, `memory.derive`, `skills.save`, `skills.list`, `tasks.get`, and
`feedback.bundle.read` (it reads an OUTGOING report bundle, not arrived feedback). NOT: the class `engine.controls`
(G142), any delete, erase or archive, `skills.admit`, `skills.archive`, `dispatch.wake`. A unit test holds the
definition's text to this list.

## The gate (the brief's section 6), sentence by sentence
| sentence | result | test or need |
|---|---|---|
| 6.1 one agent the pack brought, its powers, a delete and `skills.admit` refused | NOT PASSED | G30 (no agent is there: the install brings none, proved by `the_pack_is_installed_with_no_body_...`). The Grant's content: `the_coachs_grant_holds_no_delete_no_admit_and_no_archive` and `every_power_of_the_coachs_grant_is_the_power_of_a_verb_a_step_calls` (unit tests of data, not the sentence) |
| the install with no body (the lead's part of 6.1) | PASSED | `the_pack_is_installed_with_no_body_its_kind_keys_and_files_are_in_the_catalogue_pinned_by_hash_and_no_row_is_written_and_nothing_is_armed` |
| 6.2 a job wakes the Coach once; one run; one note | NOT PASSED | G22, G30, G14, CORE-WRITES-PACK-ROWS |
| 6.3 a late job runs once after a reopen; no second run | NOT PASSED (runs) | G22 (and COACH-LAPSE-CADENCE for `tune`) |
| 6.3 core rule, shown for this pack's keys: a cadence holds across a reopen, a tick owes nothing | NOT COUNTED | `the_cadence_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing_of_this_pack` (the core's general Setting rule; proves no promise of this pack's sentences) |
| 6.3 the door that turns with G22 | NOT COUNTED (a refusal of today's build) | `todays_build_refuses_the_coachs_jobs_for_a_pack_with_no_body` |
| 6.4 `skills.fork` a candidate; no admit by the Coach or its child | NOT PASSED | G30 and `skills`' admission; nothing proved by an agent made by hand |
| 6.5 `skills.archive` with no power becomes one proposal | NOT PASSED | G64 |
| 6.6 the Coach sets an `engine.controls` cadence; a RISKY key goes to the Owner | NOT PASSED (the Coach) | G30, G142 |
| 6.6 and 6.9 core rule, shown for this pack's keys: a RISKY key refused to the ordinary Grant, set by the Owner | NOT COUNTED | `a_risky_key_of_the_coach_is_refused_to_a_holder_of_the_ordinary_grant_with_setting_risky_needs_owner_and_set_by_the_owner` (the core's `setting.risky_needs_owner` for any RISKY key) |
| 6.7 a reader not shown a note's sources reads no note | PART | PASSED with the Owner as the writer: `a_reader_who_is_not_shown_one_of_a_notes_sources_reads_no_note`, with its positive control `a_reader_who_may_read_every_source_reads_the_note_and_one_who_may_not_read_one_does_not` (a reach over both places reads the note; a reach over the room alone reads a room-only note and not the one citing the world's row). NOT PASSED: "the Coach is the writer" (CORE-WRITES-PACK-ROWS, G30) and "the Coach reads nothing in a member's private vault" (G30) |
| 6.8 an erase of a source reaches the note | PART | PASSED with the Owner as the writer: `an_erase_of_a_row_a_note_cites_reaches_the_note_and_no_stored_row_holds_a_word_of_it`. NOT PASSED: "the Coach is the writer" (CORE-WRITES-PACK-ROWS, G30) |
| 6.9 core rule, shown for this pack's key: `coach.line.when_empty` at `wait` holds across a reopen | NOT COUNTED | `coach_line_when_empty_at_wait_holds_across_a_reopen` |
| 6.9 a due wake waits on an empty line; no model is called | NOT PASSED | G22 and the payer (G83) |
| the second reader who must not | PASSED (keys; notes in 6.7) | `a_member_without_the_grant_for_settings_changes_no_key_of_the_coach` |
| the erase with the body off | NOT APPLICABLE YET | the pack writes no row; the note's erase is 6.8 |

## The old lines (REWRITE: the old code is the list of cases; nothing is ported as code)
| piece | old files (lines) | here |
|---|---|---|
| the declaration | `dreamer_runner/maintenance/coach.rs` (804), `federation/system_agent_grant.rs` (rows 196-209) | `src/declaration.rs`, `src/lib.rs` |
| `issues`, `cases`, `card_asked`, the four heal drafts | `oneiron-server/src/ai_host/coach_heal.rs` (265), `coach_health.rs` (219), `dreamer_runner/maintenance/coach_heal.rs` (710) and its folder (105); the drafts of `coach_repair.rs`, `coach_prompt_repair.rs`, `coach_environment.rs`, `coach_diagnostic.rs` as the author's four drafts | `recipes/issues.md`, `cases.md`, `card_asked.md`, `heal/*.md` |
| `audits` | `coach_host/seal_checks.rs` (373), `seal_checks/checker.rs` (174) | `recipes/audits.md` (the judge's instruction kept word for word; FIX 3611; the one-rung rule and independence on the model that served, read on the receipt after the call, cases 9 and 10; one rule of independence, the model id before `@`) |
| `improve`, `cases_author`, `seats` | `coach_host/archive_axes.rs` (95), `research_oracle.rs` (125), `fork_promote.rs` (107), `type_tree_upkeep.rs` (92), `coach/archive_axes.rs` (76), `coach/eval_measurement.rs` (60), `coach_research.rs` (119); the offer files of `skill_optimize/offer*` and `task_verb/training_offer_ask*` | `recipes/improve.md`, `cases_author.md`, `seats.md` |
| `judgments`, `distill` | `coach_host/attribution_audits.rs` (41), `attribution_labels.rs` (35), `judge_label_rechecks.rs` (351) | `recipes/judgments.md`, `distill.md` |
| `tune` | `weave_digest_settings.rs` (157), `retrieval_skill_review.rs` (221), `topology_audit.rs` (179), `coach/person_threshold.rs` (141), `coach/think_threshold.rs` (249), `weave_digest/changes/draft.rs` (341), `weave_digest/coach.rs` (289) | `recipes/tune.md` (both topology questions word for word; FIX 5495, 5609, 6166, 7105, 7817, 8708, 2437) |
| `triage` | `ai_host/feedback_triage.rs` (542) and folder (882), `maintenance/feedback_triage.rs` (140) and folder (69) | `recipes/triage.md` (the text itself is `maker-feedback`'s `skills/feedback-triage/SKILL.md`) |
| DROP | `weave_digest/changes.rs` (800), `coach_host.rs` (727), `coach_host/wake.rs` (99), `authority/policy.rs` (178) | invariants: in `recipes/tune.md` (cases 3, 10 and the owner's edit wins), the jobs' declaration (once per occurrence, late once), `dispatch.wake` (a replay is the same wake), the core's stamp |

## What stays after an erase
The pack writes no row. A `coach.note` is erased with its lineage: the writer cites the run and every receipt and row
its lines speak of in `written_from` (the rule in `src/lib.rs`, `fields`). Proved for a note the Owner writes: an
erase of a cited row leaves no word of the note's fields or lines in any stored row (6.8, PART).

## What is NOT done, and why
- The jobs, the agent, the note's writer, the recipe's read: G22, G30, CORE-WRITES-PACK-ROWS, G14 (built by the chief
  in this wave; the lead's ruling: no small body whose entries only wake the agent).
- The recipes that ask a power the brief's Grant does not hold go through `tasks.ask`: the axes of `improve`
  (`experiment.archive.axes.propose` is named and not built), the labels of `judgments` (`attribution.label`), the
  child run of `audits` (no `dispatch.child_run` in the Grant). The lead decides whether the Grant widens.
- `judgments` (steps 3 and 4) and `tune` (step 1) read and settle the typed path's fixtures, picks and records by
  verbs `typed-judgments` does not publish (`// NAMES[typed-judgments]`): both jobs ship switched off. Their asks are
  keyed (`tasks.ask` `caller_key`), so a repeat answers the standing ask; the order of the ask and the craft's mark is
  written in each recipe (never "in the same act").
- `audits` reads, once after a check's calls, the model that last answered in the check's child try (`made_with`;
  G15 for the agent's read); a check is one call in its own try, and two calls in one try are inconclusive. Its place
  and route wait for COACH-RUNG-ON-RECEIPT. The job ships off (G15, G76, `// NAMES[tasks]` for the result's body).
- The reads no verb serves today, each marked in its step: a try's ancestry, its receipts and requests (`issues`,
  `cases`), a seat's receipts (`seats`): G15; the ended sessions (`distill`): `// NAMES[talk]`; another holder's
  Grants (`heal/draft_environment`): COACH-GRANTS-OF-AGENT (filed). Until then each step says what it does without.
- A wake that stops goes on from its job's last note (the definition's start): a tune batch is the note's list, a
  judgments pick with a standing ask settles as a conflict unchecked, a `cases` repair left unlinked is linked.
- `triage` reads sealed feedback: `feedback.arrived.list` answers the Owner alone until `maker-feedback`'s MAKER-N5;
  the recipe says an empty list proves nothing and files nothing.
- `agent-health`'s key `health.card.drafter` defaults to the definition name `coach`; the agent here is `coach.coach`.
  G30 decides the brought agent's name; the two must meet.

## Names others lean on
None: no pack leans on this one. The names (kind, keys, files, jobs, the agent) are in `src/lib.rs`.
