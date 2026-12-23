# pack-standing-questions (`standq`): notes of the first build and its two mends

- The second mend (piece D, the lead's ruling on L1): what a person wrote of a question is content in Memory. Each
  version is an entity of kind `standq.question` (its label the question's words, indexed for the core's search, no
  document); its answer type (`standq.answer_type`), a choice's options (`standq.option`) and its three lists of
  criteria (`standq.yes_if_all`, `standq.no_if_any`, `standq.not_a_reason_to_say_no`) are claims about it, stated in
  the same put (`put_entity_with_claims`). The ids, selectors, numbers and moments of a version (units, joins,
  binding, keeping, writer, moment, and the ids of its claims in the author's order) are a row of `standq.version`,
  written from the entity in the same batch (`put_table_row_in_batch`) and read by the entity's readers; the head
  (`standq.head`) is written from the first version's entity. The first version's entity is the question: its id is
  the question's id. `standq.read` and `standq.list` read the words and claims back; their forms are unchanged. The
  failed refresh's hold stays the pack's (`retry_at`, `last_refresh`: moments, in the head): Schedule's retry is for
  a firing, the old hold (`hold_failed`) is for one question while the others of the same firing go on. 70 tests (57
  in `src/`, 13 through the base host). Lines of Rust in the crate after it: 4,044, 1,597 of them tests
  (`tools/check_budget.py`). Measured with `tools/crate_seconds.sh` (JOBS=4, builders' machine): `cargo check` after a
  one-line edit 0.62 s, the workspace's check after it 1.03 s, `cargo test` 3.49 s.


- The first mend (after a second reading): the refresh job's sweep and the armed close leave every window of a question
  whose asker is no Owner while G12 is open, and a closed window names the facts that labelled it among its sources; a
  window closes at its end and every fact inside it labels the answer whenever recorded (the old rule); `standq.close`
  is the pack's own act on a due window only; a unit named twice is refused; `standq.read` shows no unit out of the
  reader's reach; a unit not evaluated ends in `standq.not_evaluated`; only a failed refresh is held; the sweep pages
  its claim read; the answers are read unit by unit. 66 tests (56 in `src/`, of them 9 over a stand-in of the view and
  of Memory in `src/tests_sweep.rs`, because no window can exist in a real vault while G9 is open; 10 through the base
  host). Lines of Rust in the crate after the mend: 3,803, 1,466 of them tests (`tools/check_budget.py`). Measured
  after the mend with `tools/crate_seconds.sh` (JOBS=4, at a load near 30 on the builders' machine): `cargo check`
  after a one-line edit 0.54 s, the workspace's check after it 0.58 s, `cargo test` 2.70 s.

- `cargo check -p pack-standing-questions` after a one-line edit: 0.34 to 0.38 s at a load near 20, 0.54 to 0.61 s at a
  load near 27; `cargo test -p pack-standing-questions`: 1.96 to 2.59 s, and 2.82 to 3.29 s at the higher load (57 tests: 48 in `src/`, 9 through the base host in ONE binary `tests/standq/`). Measured with
  `tools/crate_seconds.sh`, two sets of three runs on the builders' machine while other builds ran.
- Lines of Rust: 3,297 in the crate (`tools/check_budget.py`). Added by this build, tests apart: 1,332 (`forms.rs`
  316, `lib.rs` 167, `declaration.rs` 126, `body/` 723); tests 465 (`src/tests.rs` 215, `tests/standq/` 250). The pure
  modules (`criteria`, `outcome_binding`, `outcome_label`, `question_definition`, `read_frontier`, `refresh_plan`,
  `unit_context`; 1,489 lines with their tests) are the pre-port's (`PORTED.md`); this build changed one of them: the
  binding's weight is a whole number of thousandths and its source an untagged enum, so both encode with postcard.
  The pieces built stand for 8,400 old lines (the PORT and REWRITE rows of the table below that are DONE or PART);
  2,464 old lines are dropped.
- The design: the pack design "standing-questions"; the brief's sections 2, 3, 6 and 9.

## The gate (the brief, section 6), sentence by sentence

The typed decision a unit is asked by is the core's `checkin.decide` (need G9). It is not in the core: no answer can
land, so no label, no window and no claim of this pack can exist in a real vault yet. What the core lets through is
proved; the rest is NOT PASSED with its id. No sentence has a stand-in and no test is ignored.

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | ten units asked: ten decisions, ten claims naming unit and version; an unreadable unit lands nothing, `standq.not_evaluated` | NOT PASSED, G9. The half that holds: no unit is evaluated, nothing lands, no unit counts as a no, the receipt ends in `standq.not_evaluated`; a unit named twice is refused | `an_ask_of_ten_units_lands_nothing_and_counts_each_unit_as_not_evaluated_while_no_typed_decision_is_offered` |
| 2 | edit makes version 2, answers of version 1 name version 1; paused not refreshed, resumed refreshed | PART. Version 2 and version 1 as it was: PASSED. Paused not asked by the job, resumed asked: PASSED (asked = every unit put to the decision). Answers of version 1: NOT PASSED, G9 | `standq_edit_makes_version_2_and_version_1_still_reads_as_version_1`, `a_paused_question_is_not_refreshed_by_the_job_and_a_resumed_one_is`; `each_version_is_an_entity_of_its_own_and_both_read_whole_as_written` |
| 3 | a fact inside the window writes one label and one window; the same fact again none; a fact before its answer is matched | NOT PASSED, G9 (no answer to label). The rule is built (the refresh's sweep and the armed close, in place of the entry that hears: G112) and proved as values and over a stand-in (`a_window_closes_at_its_end_and_every_fact_inside_it_labels_the_answer`, `a_back_dated_fact_recorded_after_a_close_by_silence_still_labels_the_answer`, `a_window_a_fact_came_in_names_that_fact_among_its_sources`). The window is written once, at its END, naming its facts (the old rule; the brief's "closes the window" at the fact is not kept) | `a_claim_inside_the_window_labels_the_answer_and_an_answer_of_the_same_question_never_does` (unit), `a_label_key_is_one_answer_and_one_fact` (unit) |
| 4 | a window with no fact closes with `standq.closed_no_fact`; with silence mapped, one label "by silence" | NOT PASSED, G9 (no window can exist). Built in `body/labels.rs` (`close`, `close_one`); over a stand-in only the armed close is proved: by hand or before the end refused, at the end by silence | `standq_close_by_hand_or_before_the_windows_end_is_refused_and_writes_nothing` (stand-in), `standq_close_called_by_hand_by_the_owner_is_refused_and_writes_nothing` (base host) |
| 5 | after close, reopen, tick: a changed unit asked again, the old claim superseded; an unchanged unit not; a window closed twice has one row | NOT PASSED, G9. A question across close, reopen and tick: proved (owed 2) | `after_a_close_a_reopen_and_a_tick_the_question_is_as_it_was_and_one_row_stands_for_each` |
| 6 | the asker loses read of half the units: the next refresh asks the other half; a second reader gets no answer, label or window | First half NOT PASSED, G12 (and G9): while a job's act does not run with its asker's view, the job asks, sweeps and closes only an Owner's questions (CHOICE[STANDQ-G3]). Second half NOT PASSED, G9 (no answer, label or window can exist). What can fail today is proved: a second reader at the same place who may not read a unit is shown the question and no id of that unit; a member of another place is shown no question | `a_reader_at_the_same_place_is_shown_no_unit_out_of_reach_and_one_elsewhere_no_question`, `the_jobs_sweep_leaves_the_window_of_a_question_whose_asker_is_no_owner` (stand-in); a version whose entity the reader is not given is shown as not there (the body's door, over the stand-in: no reader of the base host reaches the place and is refused a private entity there): `a_version_whose_entity_the_view_does_not_give_is_shown_as_not_there` |
| 7 | erase one unit: its claim, labels, window gone; erase the fact: its label gone | NOT PASSED, G9. The erase of a question (every version and its head, no stored row holds its words, the body switched off): PASSED (owed 4) | `with_the_body_switched_off_an_erase_of_the_question_takes_every_version_and_its_head`; with every version's entity and claims: `with_the_body_switched_off_an_erase_of_the_question_takes_every_versions_entity_claims_and_rows`; the words found by the core's search and in no table of the pack's: `a_questions_words_are_found_by_the_cores_search_and_no_row_of_the_packs_own_tables_holds_them` |
| 8 | a paid decision refused on the asker's line lands nothing and is paid on no other line; no count of money and no bound on units; no outside request, no secret, no delete | Money: NOT PASSED, G9 (and MW-1 for a paid model). No bound on units (20,000 units are no refusal, fix 9915), no outside request, no port, no secret: PASSED. No delete: the body puts no `Batch::delete` (read the code); a withdraw is Memory's `withdraw_claim` | `a_definition_is_refused_for_empty_words_a_zero_cadence_a_bad_criterion_or_a_join_outside_its_units`, `the_declaration_is_true_and_its_pin_is_stable` |

The four every pack owes: installed and used with no step by hand
(`installed_and_used_with_no_step_by_hand_a_question_is_created_listed_and_read`); close, reopen and tick (sentence 5's
row); a second reader in the same place without the power and in another place with it (sentence 6's row); an erase
with the body switched off (sentence 7's row).

The brief's section 5, checked against the core as it is now:
- G9 (`checkin.decide`): NOT in the core (no verb, no form in `core-pack-api`). Blocks sentences 1 to 8 as above. Nothing
  passes on the rule rung today: the rule rung of `typed-judgments` is reached only through `checkin.decide`.
- G12 (a job's act with the view of the person who armed it): open. CHOICE[STANDQ-G3] applied in `body/asking.rs`.
- G85 (a plain table's `erased_with`): answered. An erase of a question's first version takes its later versions and
  its head (owed 4); label and window rows are written with their sources named, so an erase of a source takes them.
- G95 (who reads a label and a window): answered, `ReaderRule::ReadersOfSources`.
- G45 (claims of the pack's kind): answered, `state_claim` and `withdraw_claim`; the landing that states a claim waits for G9.
- G112 (hear a kind a binding names later): open. `standq.project` is NOT declared; the refresh's sweep reads the claims
  about each answered unit instead (the brief: "can wait").
- G2 (hears wakes nothing): answered in the core; nothing to hear here until G112.
- G81 (arm `standq.close` for one answer): answered (`Answer::arming`); the arming belongs to the landing of an answer
  with a binding, which waits for G9. The refresh's sweep closes windows past their end meanwhile.
- G10 (an act under the pack's own Grant asks each time): answered: the job ran with no ask in the test of sentence 2.
- MARK: answered; every key is NORMAL (the brief's ruling (a)).

## Old lines and what stands for them

Old paths are relative to the old repository; `Q/` is `crates/oneiron/src/llm/decision/questions/`.

| Piece (section 3) | Old files (lines) | New | State |
| --- | --- | --- | --- |
| PORT the record of a question | `Q/records.rs` 273, `Q/criteria.rs` 199, `Q/recipe.rs` 238 (710) | `criteria`, `outcome_binding`, `question_definition` (pre-port), `forms.rs`, `body/question.rs` (105) | DONE but: the decision's own question form and `question_call_budget` are `checkin.decide`'s (G9); the relation check (STANDQ-RELATIONS) |
| PORT asking one unit and landing its answer | `Q/graph_ask.rs` 1065, `Q/graph_ask/fit.rs` 159, `Q/answer_landing.rs` 32 (1256) | `unit_context` (pre-port), `body/asking.rs` `ask` | PART: the ask counts and refuses; the decision, the context read, the landing of a claim with its sources, the media (fix 9903) wait for G9 |
| PORT a standing question over a set | `Q/standing.rs` 1354, `Q/standing/left_facet.rs` 170, `Q/standing/public_admit.rs` 87, `Q/backfill.rs` 97 (1708) | `refresh_plan`'s backfill rule, `read_frontier` (pre-port) | PART: no answer can exist, so the backfill, the frontier and `standq.stale_unit` are not called yet (G9) |
| PORT the refresh of one unit | `Q/refresh.rs` 575, `Q/refresh/execution.rs` 354, `Q/refresh/calls.rs` 86, `Q/refresh/asker.rs` 80, `Q/refresh/manual.rs` 44 (1139) | `refresh_plan` (pre-port), `body/asking.rs` `refresh` | DONE but the landing (G9) and the asker's view (G12): due, paused, ended, the failed refresh's hold (`standq.refresh.retry`, fix 8914), the Owner's questions only |
| PORT labels | `Q/outcomes.rs` 631, `Q/arrival.rs` 895, `Q/windows.rs` 452 (1978) | `outcome_label`, `outcome_binding` (pre-port), `body/labels.rs` (225) | PART: claim and event facts about the unit, the window's close by fact or by silence, the label read; NOT built: a stage or an edge as the fact, `linked_by` (an edge read from the unit), the arming at landing (G9) |
| REWRITE the declaration, the store of versions, the reads | `Q/mod.rs` 116, `Q/store.rs` 501, `Q/answers.rs` 219, `Q/answer_scope.rs` 495 (1331) | `declaration.rs` (124), `body/mod.rs` (192), `body/question.rs` read and list | DONE |
| REWRITE the pump | `Q/refresh/pump.rs` 278 | the job `standq.refresh` on `standq.refresh.every` | DONE |
| REWRITE questions over an artifact's units | `Q/artifact_refresh.rs` 537, `Q/artifact_refresh/` 945 (1482) | none | NOT STARTED: the proposal is `office-documents`' (not on `rebuild`, no names page); `standq.ask.deadline` is declared for it |
| DROP the reach checks and the ladder | `Q/saved_reader.rs` 275, `Q/reader_authority.rs` 338, `Q/role_asks.rs` 251 | the Gate's view; Check-in | the invariant STANDQ-I5 is sentence 6 (G12) |
| DROP the ask log, custody, erase, lifetime | `Q/ask_history.rs` 361, `Q/response_custody.rs` 133, `Q/erase.rs` 337, `Q/lifetime.rs` 204 | the receipts; the core's erase | the invariant is sentence 7 (the question's erase passes) |
| DROP two other askers' adapters | `Q/health_ask.rs` 304, `Q/task_ask.rs` 261 | none | confirmed: `health_ask.rs` is `agent-health`'s (wire health, a one-off question over one crossing; that pack asks the Owners through `tasks.ask`) and `task_ask.rs` is `tasks`' (its landed `tasks.ask`); neither is ported here |

Rules of the old files the body carries: only the asker a question's current version keeps edits, pauses, resumes,
ends, asks or withdraws it, and anyone else is told it is not there (`Q/store.rs` `owned_head`; proved by
`a_question_is_edited_paused_and_asked_by_its_own_asker_alone`; the reads follow the brief's rewrite: whoever reads the
place reads the question, and its answers only as the view gives them); a resume clears a failed refresh's hold
(`Q/store.rs` `pause_question`); a version is fixed once written and an edit writes the next one over the
current version only (`Q/store.rs` `edit_question`, STANDQ-I2); the author's input names no id and no version (fix
1586); the version keeps its asker, the person the act was for (fix 1588; `VersionRow::asker`); a paused question asks nothing and a resumed one
does (`refresh_plan::units_to_ask`); only a FAILED refresh holds its question 300 s (`Q/refresh.rs` line 73 and
`hold_failed` in `Q/refresh/pump.rs`, now `standq.refresh.retry`; a question whose decision cannot be made fails, a
unit not evaluated is left for the next run); a unit that could not be evaluated is no "no" (fix 2383); the count of units, criteria lines
and mapping entries is no refusal (fix 9915); a fact that is an answer of the same question never labels it, a fact
must fall in the window and its value must be mapped (`Q/arrival.rs` `judge_fact`); a fact whose moment lies inside
the window labels the answer whenever it is recorded, also after the close (`Q/arrival.rs`
`project_deferred_outcomes`), and a window closes at its end (`Q/windows.rs` `close_due_outcome_windows`); a fact
that came outranks silence at the close, and a label by silence is shown only while no fact has labelled the answer
since (`silence_label_read`); the principal's read is judged first (`Q/arrival.rs` FIX 7461: the job leaves a
non-Owner's windows while G12 is open). Rules NOT kept: an unknown edge relation in a binding is not refused (no
relation list a pack can read: STANDQ-RELATIONS); "one-off questions only save receipts" (`Q/store.rs` line 197) has no
place: a one-off question is a question kept `Keeping::Once`.

## Choices
- The binding's mapping (a fact's value as text to the label it gives) stays in the version row: it is a selector
  matched against facts, not the question's words; the question, its options and its criteria are Memory's.
- CHOICE[STANDQ-G3]: the job asks only the questions whose version's asker is an Owner (`core.owners()`).
- The refresh's default cadence is one day from the install (`Trigger::Every`). The brief's "at night" names a wall
  time, which names a zone; the base host knows no zone and refuses a `Trigger::Civil` at the install
  (`schedule.never_fires`). The Owner sets a night in his own zone (need STANDQ-NIGHT).
- `standq.close` is declared `Undo::Unstated` where the brief says `OneWay` (the lead's ruling on L2, as the landed
  packs declare a timer's move): nothing takes a closed window, or its label by silence, back. It closes only as the
  pack's own act and only a window that is due (`standq.window_not_due` otherwise).
- The Grant the job runs under (`grant_asked`: `standq.refresh`, `standq.close` and the core's read) is the pack's
  own, vault-wide, where the brief says a refresh runs for its asker: tied to G12; until then the job asks, sweeps
  and closes only the Owners' questions.
- A refresh by hand asks only its caller's own questions (the old refresh ran for one principal); the job asks the
  Owners' questions (CHOICE[STANDQ-G3]).
- The body names its forms in `reads_input`: a frame whose arguments do not read whole is refused before any hold.
- `standq.ask` and `standq.refresh` declare no loss where the brief's rows say "money leaving, only through the
  nested typed decision": a verb that declares `Loss::MoneyLeaving` names its quote and paying line (`MoneyOut`; the
  core refuses it otherwise), and that is the nested decision's form (G9). The declaration test pins the gap.
- The binding's weight is `weight_permille: u16` (0 to 1000) where the old code had a float from 0 to 1: the label
  row carries thousandths, as `typed-judgments` reads them.

## What stays after an erase, and why
- An erase of the question (its first version's entity) takes every version's entity and its claims, every version
  row and the head (proved with the body switched off: no stored row holds a word of the question, of an option or
  of a criterion). An erase of a LATER version's entity takes that entity, its claims and its row; the head still
  names it, so the question's current version reads as not there until the next edit (L3 for the lead).
- A label row names its answer and its fact as sources, a window row its answer: an erase of either takes them. No
  row of the pack's holds content outside a version row: the head holds ids, states and moments; a label and a
  window hold ids, booleans and numbers.

## What is NOT done
- The landing of an answer (a claim with the unit and the rows read as sources, the version's predicate
  `standq.question.<id>.v<n>`, the window armed at its end), the context of a unit, the backfill and the stale
  unit: all wait for G9.
- A stage or an edge's provenance as the labelling fact, and `linked_by`: not built.
- `standq.project` (the entry that hears): not declared (G112).
- Questions over an artifact's units: not started (`office-documents`).

## Names other packs lean on
`NAMES.md` of the job folder holds them whole. The one read another pack makes: `standq.labels` (input
`LabelsAsked`, output `LabelsShown`), whose rows are `LabelRow`, the `LabelledAnswer` of `typed-judgments` (one type
for both packs, in the crate `forms-typed-judgments`, held by its `kept_bytes.tsv`; and served to a
nested call from another pack's act, its answer read as that crate's pairs:
`standq_labels_is_served_to_a_nested_call_and_reads_as_typed_judgments_pairs`). A label is shown
only to the readers of its answer and its fact (`ReaderRule::ReadersOfSources`). `typed-judgments`' fit job calls it
nested, so its Grant names the power `standq.labels`. A task's "done means" is `QuestionCriteria`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only a question's own asker may edit, pause, resume, end, ask or withdraw it. Guard: `tests/standq/main.rs::gate::a_question_is_edited_paused_and_asked_by_its_own_asker_alone`. Break: in `src/body/mod.rs`, `owned`, `if current.asker != cx.for_whom.id {` becomes `if false && current.asker != cx.for_whom.id {`.
