# Notes of the dreamer pack (first build, its mend run, the run after the landings: the measured table, version 0.2.0, the jobs after J4; and version 0.3.0: the measured extraction prompt)

## Version 0.10.0: the Dreamer in the engine (what stands against the older pages below)

- THE AGENT AND TWO JOBS ARE DECLARED. G30 landed, and the sources of a declared call give the firing's agent and its
  occurrence, so DREAM-WAKE-CAUSE is met: the cause of a wake is the `run.work` row of its firing. `dispatch.wake` takes
  `WakeArgs`, which has no wrap time and no share, so DREAM-JOB-WAKE-FORM asks for nothing this pack sends. Where a
  page below says that no job, agent or Grant is declared, it is of before.
- THE RECIPE'S ROW IS AN ENTITY OF MEMORY'S, and its key is written into the call. `ArgSource::FilePinRow` gives a row of
  this pack's own table, and `agent-dispatch` is shown no such row (a pack is given another's table row only of a kind it
  hears): every wake was refused `memory.source_not_shown`. The end-to-end test found it.
- THE SWITCH `dreamer.wakes.on` ships off: a job with a period fires the moment it is armed, and before `dreamer.admit`
  there is nobody to wake.
- THE FENCE (`src/fence.rs`): one proof for the whole pass, on the highest level of all its rows, before its first page;
  and again at each ask, for the rows of that ask. A restricted or sealed row is handed to no model at all.
- A public pass takes the model the Owner bound to the role; a private one the model of the switch `dreamer.model`
  alone. Neither takes an offer paid by use.
- STILL OPEN: `memory.write` in the Dreamer's Grant is narrowed to no kind by the core (CORE-WRITES-PACK-ROWS). Its
  definition holds it to its own kinds in words, and findings are written by the pass.
- WHO SPEAKS IN A NOTE ANOTHER WRITER WROTE (child 2 §8.6, phase 2): claim-extraction asks Memory who wrote the
  note's text as it stands (`MemoryCalls::document_authorship`: every operation the text is made of, each proved by
  its hash and its stamp, all by ONE writer under ONE label, the writer's class as the vault's People hold it). A
  note its Owner wrote as his own words (`UserStated`) is a person's and settles (`NewClaim`); the Dreamer's own
  (`Generated`) is an agent's. A note two writers wrote, one whose label is not the writer's own statement, and one
  Memory cannot prove still wait for a person (`TaintedEvidence`): `tests/native_dreamer_cycle.rs`,
  `phase_3_a_note_that_is_not_proved_to_be_one_persons_own_statement_waits_for_a_person`.
- Tests: `tests/native_dreamer_cycle.rs` (the three phases), `src/fence.rs`, `tests/dreamer/main.rs`.

## The three numbers
- Lines of Rust: 696 of code (`src/lib.rs` 366, `src/declaration.rs` 192, `src/model.rs` 138) and 890 of tests
  (`src/tests.rs` 426, `tests/dreamer/main.rs` 464); version 0.3.0 added 29 of code and 49 of tests. Beside them
  666 lines of text in twelve files (the Dreamer's definition, nine recipes, two programs) and the extraction
  prompt (12,497 bytes, the measured file). They stand for 23,303 old lines marked REWRITE (the table below); none is
  carried as a body.
- `cargo check -p pack-dreamer` after a one-line edit, on the builders' machine under load: 0.32 s and 0.43 s (a
  first run with the crate's other edits: 5.45 s).
- The tests (`python3 -I tools/test_change.py pack-dreamer` after a one-line edit, three runs): 4.4 s, 5.4 s and
  10.0 s (measured at 15 tests). At version 0.3.0: the check after a one-line edit 0.27 s; the loop 3.4 s for its
  26 tests (16 in the crate, 10 through the base host in one binary).

Files opened outside the crate's folder while building: about 85. About 35 in the tree (the guide, two landed
packs with no body, the core's declaration, Setting, schedule, agent, Grant and Memory verb forms, the validation of
a declaration, the test set-up) and about 50 of the old repository (the files named below).

## What the pack is today
A pack with NO BODY. Its declaration brings three kinds of Memory's rows, 22 keys and 13 files pinned by hash. It
declares no verb, no job, no hook, no port, no Grant asked and no agent: the ten jobs with the 11 keys they alone
read are kept ready in `jobs_when_a_job_names_its_verb()` behind need G22, the Dreamer as a brought agent in
`agent_when_a_bodyless_pack_brings_one()` behind TWO needs, G30 and CORE-WRITES-PACK-ROWS (below). No stand-in body
was built (the lead's ruling on the brief's section 9).
SINCE 0.4.0 it has a body with one verb, `dreamer.pass`, and a Grant asked for it; the rest of this page is of before.

## The pass over an imported conversation (`src/session.rs`)

- `dreamer.pass` that names an imported turn (`memory.turn`, or a message of one) is this case; every other pass is as
  it was, with the same instruction, one ask and one note. Its own instruction is the second part of
  `programs/pass.md`.
- WHAT IT READS: the turns named, whole, and the nearest shown turns of the conversation, up to one more page. Every
  part of every message stands in the request in its order, with its kind, its pin, the words of the keeper's record
  of that one part (whole, also of a value behind a binding, and masked where the keeper masked it) and the tagger's
  marks. A link or an outcome the source left out is `unknown`. A part whose record the caller also names (what
  extraction cites as its evidence) is `cited`.
- THE MARKS are found by the number the tagger gave its observation of the turn (this pack is given Memory's records and
  not the tagger's tables): one number for each message and 256 more are looked at, or as many more as
  `dreamer.pass.rows_max` says where that is greater. A turn whose marks lie further reads as `tags: none`.
- WHAT IT WRITES: its note and, for each finding that stands, a claim `dreamer.finding` through Memory's own
  `state_claim`. The caller names the entities a finding can be about; the model names one of them, a word of the
  pack's five and the parts it quotes. A quote counts in the part it names and nowhere else. The claim's source is
  those parts' own (`ToolOutput` where one is a tool's, else `Imported`), it is written from the turn, the message and
  the record of each, and it stands at the turn's place. What the answer says of a source, a kind, a speaker or an
  approval is not read, and nothing here decides or asserts an approval: Memory does, by the rule in force.
- THE QUOTE: the part's record holds the pin and the whole words; the note's line for the claim holds the exact quote
  with the keys of both.
- A RETRY of the same finding from the same evidence is the claim that stands: its origin is made of the two.
- LEFT OUT, and counted in the note: a finding that quotes what is not there, about nobody offered, in no word offered,
  or that Memory refuses. An answer that is no object refuses the pass (`dreamer.answer_unusable`): nothing is written
  and the work stays owed.
- PAGES: a page holds turns of one conversation, each page is an inner pass, and all their findings come back in
  `PassDone.findings`. A subject of another world (a person of the vault is one) is offered by its label alone and is
  named as a source of nothing, since a row of two worlds is read by no one.
- FROM A WIDER PLACE than the conversation's the core gives a pack's scan none of its rows: the turns named are read by
  their keys and their messages by the tagger's marks, with no turn around them and no count of the conversation's.
- THE ORDER is the caller's: marks current (`tag.read`), then the pass over what `extract.owed.page` lists, then
  `extract.owed.done`. The pass wakes nothing by itself and holds no power over either pack.

## The gate, sentence by sentence (the brief's section 6)
| Sentence | State | Test, or the need it waits for |
|---|---|---|
| 6.1 the Dreamer on the roster; `dreamer.continuous` fires once and calls the wake | NOT PASSED: G30, DREAM-WAKE-CAUSE, DREAM-JOB-WAKE-FORM, `agent-dispatch`'s landing. Its install half PASSED | `the_pack_installs_with_no_body_its_kinds_keys_and_files_are_in_force_pinned_by_hash_nothing_is_written_or_armed_and_no_agent_is_there_yet`; marker `todays_build_refuses_the_dreamers_jobs_for_the_agent_the_pack_does_not_bring_need_g30` |
| 6.2 one wake end to end, stamped as the Dreamer, a note that links each line to its receipt | NOT PASSED: CORE-WRITES-PACK-ROWS, G30; findings for each band G49 | none |
| 6.3 the wrap time set to 1 | NOT PASSED: G30, `agent-dispatch`, DREAM-JOB-WAKE-FORM (the wrap is the run's; no half of it is passed) | none |
| 6.4 one occurrence, one act and one run; a late job fires once | NOT PASSED: G30, DREAM-WAKE-CAUSE, DREAM-JOB-WAKE-FORM (no job is declared) | none |
| 6.5 the Steward role taken back | NOT PASSED: G30, DREAM-WAKE-CAUSE, DREAM-JOB-WAKE-FORM | none |
| 6.6 a second reader; a resident's stamp; no diary under the Dreamer's Grant | NOT PASSED for the finding (CORE-WRITES-PACK-ROWS) and for the resident (G30, G34). Its first half PASSED for a note and a suggestion written by the Owner | `a_second_reader_who_is_not_shown_a_source_reads_neither_the_note_nor_the_suggestion_written_from_it`; marker `todays_core_refuses_a_finding_of_the_packs_kind_to_the_owner_too_need_core_writes_pack_rows` |
| 6.7 an erase of a source seals the finding and the note; the suggestion leaves the board | NOT PASSED for the board (`board.section` needs a body or G175). Its seal half PASSED for a note and a suggestion written by the Owner, and for the finding and the note of a pass over an import | `an_erase_of_a_source_takes_the_note_and_the_suggestion_written_from_it_and_leaves_no_word_of_them`; `an_erase_of_a_message_takes_its_finding_and_the_rest_of_the_turn_is_read_again` |
| 6.8 an empty line parks a paid wake | NOT PASSED: the payer (G83), and no job is declared (G30 and the two above). `dispatch.wake` gives nothing and spends nothing, so its job is not `.paid()`; the hold of a paid call is below the wake, in the run | none |
| 6.9 archive only; no recipe calls delete or erase; stewardship only drafts | NOT PASSED for "each archived item comes back" (it needs a wake: G22, G30). Its text halves PASSED | `no_recipe_calls_delete_or_erase_and_the_stewardship_recipe_only_drafts` |

The writer of the two passed halves is the Owner through the core's own Memory verbs, not the Dreamer: they prove
what the declared kinds and Memory's lineage carry, and no more. No agent made by hand was counted as the brought one.

## What the Dreamer's Grant opens today, and the jobs that ship switched off (the lead's rule of 5 Dec)
- WIRING THE AGENT WAITS FOR TWO NEEDS: G30 (a pack with no body may bring an agent) AND the core's narrowing of
  a write power to a kind (CORE-WRITES-PACK-ROWS). `d.agents` stays unset until BOTH stand, whatever lands first:
  the Grant holds `memory.write`, and words alone would narrow it. The marker test of CORE-WRITES-PACK-ROWS
  (`todays_core_refuses_a_finding_of_the_packs_kind_to_the_owner_too_need_core_writes_pack_rows`) fails if
  `declaration()` brings the agent, or asks a Grant, while the core still refuses a pack's claim.
- `tasks.finish` is in the Grant for ONE named step: the definition's rule 18, which finishes a task given to the
  Dreamer itself. No recipe and no program names the verb; a person's task is never finished by the Dreamer (what
  would end it is a draft that waits for the owner). Test:
  `tasks_finish_is_named_only_by_the_rule_that_finishes_a_task_given_to_the_dreamer`.
- The Grant kept ready for the Dreamer is the powers of the 31 verbs its files call (`agent::CALLS`): 24 powers,
  none to delete, erase, send or install. One of them, the core's `memory.write`, opens EIGHTEEN core verbs today
  at every place the Grant reaches: Memory's six writes of a row of any kind, nine moves of a place's people and
  three of a project. The declaration claims no narrowing the core does not give
  (`// NEED[CORE-WRITES-PACK-ROWS]` at the list); the Dreamer's definition holds it to its own three kinds in words.
- Every power of the Grant is one a named step of a file calls or reads under (a test holds each call to a file, and
  each step's verb to its file's own list).
- A step that calls or reads what no verb serves is marked in its file's section "Waits", and its job ships switched
  off: `jobs::WAIT_FOR_A_VERB` lists nine of the ten jobs with what each waits for (the consolidation pack's verbs,
  the notes pack's, a child run and the wake of `agent-dispatch`, the writer of a finding, a read of a thread's
  audience, of a person's routes and minting evidence, a kind for the about lines). A test holds the files and the
  list together. Only the suggestions' job waits for nothing but the wake itself.

## The bound of the wake chain (the mend of the second reading)
- A wake calls `dispatch.wake` for the Dreamer again ONLY when all three hold: it settled at least one span, no
  craft call of it was refused, and it did not stop at its wrap time. In every other case no wake is called, the
  work is left to the job's cadence key, and the note says what is left (the definition's rule 3; `continuous.md`
  step 5 and case 14; `night.md` step 9). So a wrap time of 1, a refused craft call or a span that never settles
  ends the chain at once. Stewardship's case 11 wakes ANOTHER agent: it says "never yourself" and that one cause is
  one wake (agent-dispatch answers a second wake of one agent and cause with the first).
- Test: `no_step_names_dispatch_wake_without_the_three_conditions_beside_it_or_the_once_of_another_agents_wake`
  (every step, case and rule of the twelve files; a file's list of verbs and its section "Waits" call nothing).
- The old admission's pacing (old `dreamer_wake/policy.rs`), rule by rule:
  - the retry wait of a rung (`rung_retry_secs`): CARRIED as text on the key the brief names: a wake that settled
    nothing is tried again no sooner than the next occurrence of `dreamer.continuous.every` (`continuous.md` case 14);
  - "an idle host asks once per slot, never again for a slot whose pass already ran": CARRIED as text on
    `dreamer.curate.every` (`curate.md` case 5); the job's one occurrence is one act (sentence 6.4, G22);
  - `idle_due` and `idle_secs` (no wake before the vault was idle that long since the last inbound turn): NOT
    CARRIED. The brief names no key that holds the number and this run adds none; the design wakes after each turn
    and Run holds one wake at a time. If the owner wants the idle wait back it is one key and one line of rule 1;
  - "silent while a turn runs or background work is live": NOT CARRIED, for the same reason.

The four every pack owes: installed and used with no step by hand (the install test); close, reopen and tick with
the same result once (`the_declarations_keys_hold_across_a_close_and_a_reopen_and_a_tick_owes_nothing`: it proves
that the declaration's keys hold, and is no part of sentence 6.3); a second reader who must not see does not see, in the same place without the
power and in another place with it (the reader test); an erase reaches everything with no body running (the erase
test: the pack has none).

## The Dreamer's model: one switch, one table
- ONE key, `dreamer.model`, selects a position; its default is the first. ONE table, `src/model.rs`, gives each
  position its model's name and every parameter: the effort, the thought budget, the room for the answer, the
  context, the tries after a stop for length, whether the schema is held, and the sampler. No other file of the
  crate names a model: a test greps the crate's folder for each name of the table, and for its family word, and
  finds `src/model.rs` alone. The brief's `dreamer.model.effort` is a field of the table and no key.
- The table travels with the declaration as a fourteenth pinned file, `model/positions.md`, rendered from the table
  (so the name stands in one file of the crate): a pack with no body runs no code, and a run reads the key, then
  the line of the position in force. The Dreamer's definition tells it so and names no model.
- WHERE EACH NUMBER CAME FROM (version 0.2.0, the chief's table of 6 Dec 2026). The effort, the thought budget, the
  sampler and the held schema of BOTH positions: the measuring job's FIRST VERSION, measured on its development set
  of 70 short chats (not its holdout; the swap is not settled, and a final hand-in replaces it). First position:
  effort low, thought budget 4,096, temperature 1.0, top_p 0.95, top_k 20, min_p 0, presence penalty 0, frequency
  penalty 0, repetition penalty 1.0 (the model card's thinking line); schema held through `response_format`
  `json_schema`. Second position: effort medium, thought budget 4,096, temperature 0.7, top_p 0.8, top_k 20, min_p 0,
  presence penalty 1.5, frequency penalty 0, repetition penalty 1.0 (the old `extraction_request_params`,
  `crates/oneiron/src/dreamer_consolidation/executor/extraction.rs`); schema held through the own-server field
  `answer_schema`, on by default (`dreamer_consolidation/setting_keys.rs`). The first position's context (36,864)
  and its one more try on a length stop: the proposal page of the screen that confirmed the model (4 Dec 2026); the
  room for the answer (8,192): the old code's; the second position's context (32,768):
  `deploy/house-model/models.toml`, the role `dreamer_current`. The pair's order is the owner's word (card
  DREAMER-FIRST-POSITION, answered A).
- ONE LIMIT: the second position runs ONE request in flight (`requests_in_flight`), the pack's default for it: its
  server died of out-of-memory at four requests in flight on a 24 GB card. The first position's row names no limit
  (the measure names none). No abliterated build is in the switch: every one measured lost to the stock model.
- AS MEASURED, WITH THE LIMITS OF THE MEASURE (that development set, a first version): with the old prompt the first
  position scores 0.753 to 0.783 and the second 0.866; with the measuring job's prompt v3, 0.877 and 0.903. The
  sampler is no lever (nine settings between 0.756 and 0.800). The schema buys the contract on long packets: 50 of
  50 accepted at the first try with it, against 49 of 50 with retries and 10 dropped claims without.
- STILL UNMEASURED: the holdout; the pair in a real Dreamer run (no recipe runs before G22's call is spelt and G30).
- THE EXTRACTION PROMPT (version 0.3.0; the owner's wish for the switch: the first position WITH the
  prompt v3 and the second WITH THE SAME PROMPT). The measuring job's file `extraction_prompt.v3.json` is the
  pack's file `prompts/extraction_prompt.v3.json`, shipped byte for byte (12,497 bytes), pinned in the declaration
  as every other file. BOTH rows of the table name that one file (`ModelRow::extraction_prompt`, the path named
  once in `files::EXTRACTION_PROMPT`); the rendered table carries it on each line; the Dreamer's definition asks
  every extraction question with the prompt the line of the position in force names, and names no path itself. A
  test holds the shipped bytes' SHA-256 to `model::EXTRACTION_PROMPT_SHA256`, the digest of the file as measured,
  so the pack ships no other prompt without a red test:
  `the_pack_ships_the_measured_extraction_prompt_byte_for_byte_and_both_positions_name_that_one_file`. The pack
  shipped no extraction prompt of its own before: no file went. Read once for the public scan: no private path, no
  name of ours, no key-shaped text; its names and values are placeholders.
- THE PROMPT AS MEASURED, WITH THE LIMITS OF THE MEASURE: on the measuring job's DEVELOPMENT set of 70 short chats
  (47 Japanese, 23 English), NOT the holdout: with prompt v3 the first position scores 0.877 and the second 0.903
  (2 tries). Its revisions v4 and v5 are UNMEASURED here (still being measured), and the job's final hand-in may
  replace v3 (one more short run then). The pair with this prompt is still UNMEASURED in a real Dreamer run: no
  recipe runs before G30.
- NOT REACHED: `extract.candidates` takes `CandidatesAsked { sources }` and builds its own request (claim-extraction's
  published names), so no call of today hands it the pinned prompt; the prompt reaches a reading the day the
  Dreamer runs (G30) and the reading takes the Dreamer's prompt (a line for the lead, DREAM-PROMPT-REACH).
- `model::row_in_force` is the ONE reference of the switch's rule. No run calls it today (a pack with no body runs
  no Rust); the Dreamer reads the same sentence in its definition, and a test ties the two. Test of the values:
  `the_table_holds_the_measured_values_and_the_second_position_runs_one_request_in_flight`.
- NOT REACHED: the core now lets a job's call take a key's value (`ArgSource::Setting`, DREAM-MODEL-FROM-KEY is
  in), but no job is declared (below, "The jobs") and `dispatch.wake`'s `WakeArgs` has no field for a model. So the
  switch selects the row, the row's parameters reach a run through the pinned file, and the row's model is not yet
  bound by it.

## Version 0.3.0: the measured extraction prompt
- The minor number rose: a file that stood changes meaning. The table `model/positions.md` gains a column, so a
  position now means its model WITH its extraction prompt; the Dreamer's definition gains the rule of which prompt
  an extraction uses; the declaration gains the fourteenth file `prompts/extraction_prompt.v3.json`. No file left.
- ROWS OF THE LANDED FORM: none changes. No kind, field, key or default moved; a stored value of `dreamer.model`
  of 0.1.0 or 0.2.0 selects the same position in 0.3.0, now with the one prompt (the test below).
- The install of 0.3.0 over the landed 0.2.0: NOT PASSED, CODEH-N4 (no CORE-NEWS page of the chief's run
  `c-upgrade-1` stood at this run's start). The marker `the_install_over_the_landed_version_is_not_passed_codeh_n4`
  now pins 0.3.0 over 0.2.0: the install is refused `pack.already_installed`, `pack.upgrade` is done, and after the
  ticks the pin in force is still 0.2.0's, the switch's stored value standing.

## A stored value of `dreamer.model` across the version (0.1.0 to 0.2.0)
- The key's two positions keep their names (`dreamer.model.first`, `dreamer.model.second`), so a value stored by
  0.1.0 is read by 0.2.0 as the same position, and selects that position's row as the table now gives it; a value
  that names no position reads as the first, as before. Proved in a fresh vault of 0.2.0:
  `a_stored_value_of_the_switch_of_the_landed_form_selects_the_same_position_in_a_fresh_vault_of_the_new_version`.
- The install of 0.2.0 over the landed 0.1.0: NOT PASSED, CODEH-N4 (no step of the Gate accepts an upgrade yet).
  Marker `the_install_over_the_landed_version_is_not_passed_codeh_n4`: `pack.install` of 0.2.0 is refused
  `pack.already_installed`; `pack.upgrade` is done (a candidate beside the pin), and after the ticks the pin in force
  is still 0.1.0's, the switch's stored value standing.

## The jobs (after J4, landing 128)
- `jobs_when_a_job_names_its_verb()` declares each job's call of `dispatch.wake` (`.calls`), the weave's period from
  its Int key of milliseconds `dreamer.weave.longest_ms` (`When::Setting`), and the resident's job declared and armed
  under `dispatch.wake`, the power its call is judged under (`.under_power(P).armed_under(P)`; the install refuses it
  armed under `dreamer.resident`: tested).
- THE DECLARATION STILL CALLS IT FOR NO JOB. Three needs of the core stand between the job and a call that
  `dispatch.wake` can read, checked in the core at landing 128:
  - G30: the agent of nine jobs is the Dreamer; `ArgSource::Agent` is refused at the install for an agent the pack
    does not bring (`core/core-pack/src/validate.rs`), and `d.agents` stays unset. Test:
    `todays_build_refuses_the_dreamers_jobs_for_the_agent_the_pack_does_not_bring_need_g30`.
  - DREAM-WAKE-CAUSE: `WakeArgs::cause` must be a Memory row the act is shown, of each occurrence's own (the wake's
    id is the agent and the cause, and a second wake for the same pair answers the first). No source gives one.
  - DREAM-JOB-WAKE-FORM: `JobWake { recipe: RowKey, wrap_at: Moment, planned_share: u32 }`: a pin is a
    `ContentHash`, not a `RowKey`; no source gives the firing's moment plus the wrap time; a Setting's Int reaches
    a call as an `i64`, which a `u32` field reads as another number (test:
    `a_settings_int_read_as_the_u32_share_of_a_job_wake_is_another_number_need_dream_job_wake_form`). The key
    `dreamer.wake.spend` is also in units, not thousandths of the line (found-9 of the first run).
- So each call carries its first field (the agent) and stops at a `// NEED` marker; a firing could not reach the
  test pack in `agent-dispatch`'s place, and no such test pack is written in this run.
- The jobs that wait for a verb besides the wake (`jobs::WAIT_FOR_A_VERB`), each with what it waits for:
  continuous (`consolidate.settle`), night (`consolidate.settle`, `notes.review.next`, `notes.review.record`,
  `dispatch.spawn`; a thread's audience; a kind for the about lines), weave (the writer of a finding), curate
  (`consolidate.revert`; the writer of a finding), parked (`consolidate.conflict.page`,
  `consolidate.conflict.settle`), archive (`consolidate.strength.page`, `consolidate.archive`), cleanup (reads of a
  person's minting evidence, an attempt's pending tries, the owner's kept mark), stewardship (a read of a person's
  routes; the writer of a finding; `dispatch.wake`), resident (`notes.create`; the reads of a resident's receipts and
  health cards). Only suggest waits for the wake alone.

## Keys, and where each default came from
- 22 declared today, all NORMAL (the brief's ruling (a)), each read by a file (a test holds that). 11 more are
  declared with the jobs: nine cadences and the two keys of a reader's digest.
- `dreamer.weave.longest_ms` is the brief's name and type: an Int of milliseconds (a day), declared today and read
  by `weave.md`. It is no cadence map. The weave's job has its own trigger behind `// NEED[G22]` (a fixed day, the
  key's default): a job whose period is read from an Int key is G22's to give. UNTIL THEN a value of the key below
  a day changes nothing (the job fires once a day), and a value above it is kept by the recipe's own check.
- AN UNREADABLE ROW reads as the key's `strictest`. For the two keys whose default acts that is the careful value:
  `dreamer.cleanup.mode` reads as `dreamer.cleanup.list_first` (archive nothing) and `dreamer.resident.dreaming`
  as `dreamer.resident.off` (no dream, no paid call); the defaults stay today's. The definition's rule 1 reads a
  value that names none of the key's values the same way. Test:
  `the_strictest_of_the_cleanup_mode_is_list_first_and_of_a_residents_dreaming_is_off_and_the_defaults_stay`
  (it reads the declared values and the three texts; that the core reads an unreadable row as `strictest` is the
  core's promise and is not proved again here).
- `dreamer.wake.wrap_after_ms`, `dreamer.wake.land_ms` and the two reminder bounds are NOT SET by default: no wrap,
  no landing time, a quote and a wording of any length, until the owner sets a number (the old engine's were
  180,000 ms, 15,000 ms, 400 characters and 4,096 bytes).
- From the brief's section 2 ("today's values"): the wrap time 180,000 ms, the landing 15,000 ms, the planned spend
  400,000, a child's reserve 8,000, one turn, 128 spans, 16 partitions, 50 records, one hour quiet, 5 in a hundred.
  NOT READ FROM THE OLD FILES: the old code ships these in three JSON files
  (`wake_policy_defaults.json`, `recipe_policy_defaults.json`, `projector_policy_defaults.json` under
  `crates/oneiron/src/dreamer_wake/`) that the copy of the old repository the builders read does not hold.
- Read from the old code: a finished task ages out after 90 days, 0 switches that off
  (`vault_cleanup/retention.rs`); the three follow-up intervals, 24 hours, 3 days and 7 days, the longer the
  stricter, an unreadable row reads as "never" (`human_task/setting_keys.rs`); a reminder quotes 400 characters and
  holds 4,096 bytes (`commitment/setting_keys.rs`).
- `dreamer.resident.dreaming` defaults to the Dreamer's model in the weave's window: the old code reads a
  definition that names no mode as "inherit" (`agent_def/types.rs`). The brief's two defaults by the sort of agent
  cannot be said in one key's default; a resident's own value at its own place says the other.
- `// CHOICE[R1-KEYS]`: the five numbers of the handed code under `dreamer.stewardship.`, in milliseconds like the
  pack's other waits (the old keys were in seconds). The old code let only the owner raise the two reminder bounds;
  here they are NORMAL by the reconciler's ruling, and a draft waits for the owner's yes whatever they are.
- The core takes no bound on a pack's key, so the files say how an out-of-range value reads: at or below 0 it reads
  as the default (for the two reminder bounds: as not set); a follow-up interval below 1000 ms
  reads as the default (the old keys were whole seconds, one at least).
- TWO OLD RULES OF THE FOLLOW-UP KEYS ARE NOT CARRIED (old `human_task/setting_keys.rs`, its header and `check`):
  the old code REFUSED a value outside 1 to 2^53 - 1 seconds at the write, and an agent's change of a follow-up key
  WAITED FOR THE OWNER. Here the keys are NORMAL, so any holder of the ordinary Settings Grant sets them, and an
  out-of-range value is read as the default by the recipe's text, not refused. The ruling: the brief's ruling (a)
  (every key of the pack is NORMAL; a plan refuses nothing) and the reconciler's R1; a draft still waits for the
  owner's yes whatever the keys hold.
- `// CHOICE[DREAM-4]`, `[DREAM-5]`, `[DREAM-8]`, `[7670]`: as the brief's section 9 rules them.

## The old lines each piece stands for (the brief's section 3; none ported as code)
| Old code (lines) | Where its rules are now |
|---|---|
| the wake's policy, scheduling, types and keys (2,214) | the declaration's keys; the ten jobs kept ready; "a wake with no work is silent" and the due rules in the definition, `continuous.md` and `weave.md` |
| the recipes as files (919) | the definition's rules 6 to 10 and 14; the files' pins |
| the night's plan (1,164) | `night.md`, cases 1 to 6 |
| the surprise check (1,354) | `continuous.md`, cases 1 to 8 |
| a turn program an actor armed (927) | `resident.md`, cases 1 to 6; the job `dreamer.resident` kept ready |
| the cleanup (1,613) | `programs/cleanup.md` |
| the two tending passes (1,137) | `parked.md`, `programs/archive.md` |
| the profile in three lengths (444) | `profile.md` (the old reply checks of `psych_profile_step.rs`, lines 131 to 147, are its cases 1 to 3) |
| findings a wake writes (713) | the kind `dreamer.finding`; `weave.md`, cases 8 to 10 |
| a follow-up and a reminder (2,716) | `stewardship.md`; five keys |
| the review of notes (1,313) | `night.md`, cases 11 to 15 |
| the suggestion of a pack (568) | `suggest.md`; the kind `dreamer.suggestion` |
| the questions about an owed span and the audit (4,405) | `continuous.md`, cases 9 to 12; `weave.md`, cases 1 to 7 |
| links across one night's children (861) | `night.md`, cases 7 to 10 |
| a reader's digest (1,234) | two keys kept ready; no step yet (below) |
| a task given to the Dreamer (588) | the definition's rules 15 to 18 |
| a person's about lines (1,133) | `night.md`, cases 16 to 20 |

## What stays after an erase, and why
Nothing of the pack's. Its three kinds are Memory's own rows and each is written with its sources in
`written_from`: the erase of a source takes the row, its document and its index entries in the same commit (proved
by a scan of every stored row). The pack has no table of its own, no kept answer and no row outside Memory. A
receipt and a wake are linked by their ids in a note's fields, and an id holds no word.

A rule the tests found, and the definition now states: on the core as it stands a row that names sources of TWO
WORLDS is read by no one, the Owner included, wherever it was written; a row of two projects of one world is read.
So the writer owes one note, one finding, one suggestion for each world, each from that world's rows alone.

## What is NOT done, each with its reason
- The ten jobs, their keys and the Grant `dispatch.wake`: G30, DREAM-WAKE-CAUSE, DREAM-JOB-WAKE-FORM,
  `agent-dispatch`'s landing ("The jobs" above). The Dreamer on the roster: G30 AND CORE-WRITES-PACK-ROWS, both.
- A finding is written by the pass over an imported conversation and by nobody else today: the core's own verb still
  refuses a claim of a pack's kind to an agent and to the Owner (CORE-WRITES-PACK-ROWS; a marker test pins it), so no
  recipe writes one.
- No profile is written: the recipe ends at its first step until the core's read for the subject and the Owner
  alone (G82), by the carried line of the care pack.
- A note does not go with the erase of its run, and a suggestion does not go with the erase of the reader it is
  for (the brief's section 2 names both). The wake and the reader are ids in fields: naming the run's row or the
  reader's own row as a source hides the row from every reader when that row stands in another world or at the
  vault's own place (the rule above; the care pack's tests found the same for a person's row). Both go with their
  sources. An id holds no word, so nothing of content outlives an erase. Both are filed with the core as ROOM-N1
  (a bind that only erases, with no read through it); the two kinds are marked `// NEED[ROOM-N1]` in
  `src/declaration.rs`.
- An offer across worlds is not written (the rule above; DREAM-ACROSS-WORLDS asks the lead whether the wall is meant).
- A reader's digest: its two keys are kept ready; the job armed for one reader and the plan's step wait for G22's
  arming and for the report pack's forms. No file drafts a plan today.
- The switch does not yet bind the Dreamer's model: no job is declared, and `WakeArgs` has no model field.
- The pinned extraction prompt reaches no reading yet: `extract.candidates` takes no prompt (DREAM-PROMPT-REACH).
- Old numbers that the brief gives no key, kept as words of a file or not carried: eight conflicts a page and 32
  notes a page (words of `parked.md` and `night.md`); the audit's window size and its share of windows, the spans
  of one continuous rung, the new statements an arc needs, the retry wait of a rung and the child run's window
  numbers (their shipped values are in the JSON files this build could not read); the idle wait before a wake and
  "no wake while a turn runs" (the design wakes after each turn; Run holds one wake at a time).
- `curate.md` follows the design's line for its job: no old file holds that pass, and its rules say so.
- The surprise wake and every "sooner on a change" wait for G2; the cadence keys are the fallback.
- The files are text for an agent. No test runs a recipe: that needs the brought agent and a wake.

## Names other packs lean on
None leans on this pack. Its own names are constants of `src/lib.rs`: the kinds with their fields and predicates,
the keys, the model's switch with its positions, the files' paths, the jobs, the agent, and `agent::CALLS`, every
verb of another pack a file tells the Dreamer to call, with where its owner publishes it. `// NAMES[agent-dispatch]`
and `// NAMES[memory-consolidation]` mark the two spelled from a page that may still move.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **sole-copy data lost**: A dreamer note is written from every row it read, so an erase of a source takes the note and a reader not shown a source cannot read it. Guard: `tests/session_claims.rs::an_erase_of_a_message_takes_its_finding_and_the_rest_of_the_turn_is_read_again`. Break: in `src/body.rs`, `write_note`, `written_from: rows.to_vec(),` becomes `written_from: Vec::new(),`.
