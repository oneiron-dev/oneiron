# Notes of the dreamer pack (first build, and the mend run after its second reading)

## The three numbers
- Lines of Rust: 655 of code (`src/lib.rs` 361, `src/declaration.rs` 177, `src/model.rs` 117) and 773 of tests
  (`src/tests.rs` 350, `tests/dreamer/main.rs` 423). Beside them 662 lines of text in twelve files (the Dreamer's
  definition, nine recipes, two programs). They stand for 23,303 old lines marked REWRITE (the table below); none is
  carried as a body.
- `cargo check -p pack-dreamer` after a one-line edit, on the builders' machine under load: 0.32 s and 0.43 s (a
  first run with the crate's other edits: 5.45 s).
- The tests (`python3 -I tools/test_change.py pack-dreamer` after a one-line edit, three runs): 4.4 s, 5.4 s and
  10.0 s (measured at 15 tests; 21 now: 13 in the crate, 8 through the base host in one binary).

Files opened outside the crate's folder while building: about 85. About 35 in the tree (the guide, two landed
packs with no body, the core's declaration, Setting, schedule, agent, Grant and Memory verb forms, the validation of
a declaration, the test set-up) and about 50 of the old repository (the files named below).

## What the pack is today
A pack with NO BODY. Its declaration brings three kinds of Memory's rows, 22 keys and 13 files pinned by hash. It
declares no verb, no job, no hook, no port, no Grant asked and no agent: the ten jobs with the 11 keys they alone
read are kept ready in `jobs_when_a_job_names_its_verb()` behind need G22, the Dreamer as a brought agent in
`agent_when_a_bodyless_pack_brings_one()` behind TWO needs, G30 and CORE-WRITES-PACK-ROWS (below). No stand-in body
was built (the lead's ruling on the brief's section 9).

## The gate, sentence by sentence (the brief's section 6)
| Sentence | State | Test, or the need it waits for |
|---|---|---|
| 6.1 the Dreamer on the roster; `dreamer.continuous` fires once and calls the wake | NOT PASSED: G30, G22, the verb `dispatch.wake` of `agent-dispatch`. Its install half PASSED | `the_pack_installs_with_no_body_its_kinds_keys_and_files_are_in_force_pinned_by_hash_nothing_is_written_or_armed_and_no_agent_is_there_yet`; marker `todays_build_refuses_the_ten_jobs_of_a_bodyless_pack_need_g22` |
| 6.2 one wake end to end, stamped as the Dreamer, a note that links each line to its receipt | NOT PASSED: CORE-WRITES-PACK-ROWS, G30; findings for each band G49 | none |
| 6.3 the wrap time set to 1 | NOT PASSED: G22, G30, `dispatch.wake` (no half of it is passed: the sentence needs a wake) | none |
| 6.4 one occurrence, one act and one run; a late job fires once | NOT PASSED: G22 | none |
| 6.5 the Steward role taken back | NOT PASSED: G22, G30 | none |
| 6.6 a second reader; a resident's stamp; no diary under the Dreamer's Grant | NOT PASSED for the finding (CORE-WRITES-PACK-ROWS) and for the resident (G30, G34). Its first half PASSED for a note and a suggestion written by the Owner | `a_second_reader_who_is_not_shown_a_source_reads_neither_the_note_nor_the_suggestion_written_from_it`; marker `todays_core_refuses_a_finding_of_the_packs_kind_to_the_owner_too_need_core_writes_pack_rows` |
| 6.7 an erase of a source seals the finding and the note; the suggestion leaves the board | NOT PASSED for the finding (CORE-WRITES-PACK-ROWS) and the board (`board.section` needs a body or G175). Its seal half PASSED for a note and a suggestion written by the Owner | `an_erase_of_a_source_takes_the_note_and_the_suggestion_written_from_it_and_leaves_no_word_of_them` |
| 6.8 an empty line parks a paid wake | NOT PASSED: G22 and the payer (G83) | none |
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
- The table travels with the declaration as a thirteenth pinned file, `model/positions.md`, rendered from the table
  (so the name stands in one file of the crate): a pack with no body runs no code, and a run reads the key, then
  the line of the position in force. The Dreamer's definition tells it so and names no model.
- WHERE EACH NUMBER CAME FROM. First position: the model, the effort (low), the thought budget kept (4,096), the
  context of the tested server (36,864) and one more try on a stop for length: the proposal page of the screen that
  confirmed the model (4 Dec 2026). The room for the answer (8,192): the old code's, as the page says ("the budget
  plus the answer cap"). The held schema: the owner's word of 5 Dec 2026. The sampler (temperature 1.0, top_p 0.95,
  top_k 20, min_p 0, presence penalty 0, repetition penalty 1.0, no frequency penalty named): the thinking-mode
  line of the model's own card. Second position, all from the old repository: the model and the context (32,768)
  from `deploy/house-model/models.toml`, the role `dreamer_current`; the effort (medium) and the thought budget
  (4,096) from `crates/oneiron/src/dreamer_consolidation/roles.rs`; the room for the answer (8,192) and the sampler
  (temperature 0.7, top_p 0.8, top_k 20, min_p 0, presence penalty 1.5, frequency penalty 0, repetition penalty 1.0)
  from `crates/oneiron/src/dreamer_consolidation/executor/extraction.rs`; no held schema from the first rung's
  `response_format = "none"` in `models.toml`.
- `model::row_in_force` is the ONE reference of the switch's rule. No run calls it today (a pack with no body runs
  no Rust); the Dreamer reads the same sentence in its definition, and a test ties the two.
- OPEN, WITH THE OWNER AS A CARD (the table is unchanged until he rules): the proposal page names NO sampler number. The first position's
  sampler is the card's thinking-mode line, as the owner's word asks ("its own thinking sampler"). The screen that
  confirmed the model did NOT run with it: its recorded runs used the cards' non-thinking line (0.7, 0.8, 20, 0,
  1.5, 1.0) and no schema on its two main sets, and a greedy sampler with a strict schema on the third. So the
  first position as declared (the thinking sampler with the schema held) is not the measured configuration. One
  edit of the table's first row changes it either way.
- NOT REACHED (need DREAM-MODEL-FROM-KEY): no published form lets a brought agent's calls take their model from a
  key. A model call may name no model (the hub refuses a parameter of that name), a brought agent's definition is a
  fixed text, and the binding of a role to a model is a Setting of the model pack. So the switch selects the row,
  the row's parameters reach a run through the pinned file, and the row's model is not yet bound by it.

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
- The core takes no bound on a pack's key, so the files say how an out-of-range value reads: at or below 0, or
  outside 1 to 65,536 for the two reminder bounds, it reads as the default; a follow-up interval below 1000 ms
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
- The ten jobs, their keys and the Grant `dispatch.wake`: G22, `agent-dispatch`. The Dreamer on the roster: G30
  AND CORE-WRITES-PACK-ROWS, both.
- A finding cannot be written by anyone today: CORE-WRITES-PACK-ROWS (a marker test pins the refusal).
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
- The switch does not yet bind the Dreamer's model (DREAM-MODEL-FROM-KEY).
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
