# pack-affect: notes (the first build, the mend run after a second reading, and the run after landing 22)

## What a next run does first
1. DONE another way: the byte-for-byte test of a copy that stood here as the next step has no copy left to compare.
   `src/tagging_forms.rs` names the crate of the forms `tagging` publishes (`forms-tag`), a changed form stops this
   pack's build, and the bytes are kept there (`kept_bytes.tsv`). `Freshness::Stale` (answered between an edit and
   the next pay) is read as a stale reading.
2. When AFFECT-N4 is built: declare the entry that hears `tag.observation` (`hears`, `JobDecl::hearing`,
   `affect.mark`). Its code was written and run in the run after landing 22: it reads the observed turn from the
   record's field `turn`, asks `rows_written_from` for that ONE turn, and arms `affect.rate.pay` about each live
   `affect.claim_vad` row written from it. The Gate refused the arming (`gate.arm_refused`: the entry is judged at
   the vault, and a row its batch does not put must lie inside that place). When AFFECT-N1 is built: arm a first
   rating at a claim's approval.

## The three numbers (on the builders' machine)
- Lines of Rust: 1,509 of code (tests apart; 1,400 before the run after landing 22, which added 177 and removed 68),
  1,033 of tests (`src/tests.rs` and `tests/affect/`); the budget tool counts 2,542 for the crate. The old code it
  stands for: 3,316 lines (the brief), of which the state's 576 are not built.
- `tools/crate_seconds.sh pack-affect`, three runs: the check after a one-line edit 0.37 to 0.40 s; its tests 2.6 to
  2.8 s (a loaded machine). 39 tests: 17 in `src/tests.rs` (properties, the declaration, the answers of `tag.read`),
  22 through the base host in ONE binary.
- Files opened outside the crate: see the hand-in.

## The gate, sentence by sentence (brief, section 6)
| # | sentence | state | test or need |
|---|---|---|---|
| 1 | approve a claim with two evidence turns: one live rating, mean and count 2, both turns among its sources, no ask | NOT PASSED | AFFECT-N1 (an approval is not heard: nothing arms the first rating). Proved by hand against test packs: `a_claim_is_rated_from_its_evidence_turns_and_the_read_answers_the_rating` (mean of two turns, count 2, both turns its evidence, receipt `affect.rated`) |
| 2 | a new reading makes generation 2, supersedes 1; `affect.read` answers 2 with its age, writes nothing | NOT PASSED | AFFECT-N4 (the entry that hears a new reading cannot arm the rating). Proved by hand against test packs: the same test (a second reading by hand: generation 2, generation 1 superseded, `affect.read` answers 2); the property `a_new_rating_supersedes_and_the_same_one_writes_nothing` |
| 3 | close, reopen, tick: a claim armed before the close is rated once; paid twice, the same generation | NOT PASSED | AFFECT-N1, AFFECT-N4 (nothing arms the job). Paid twice by hand: `Unchanged`, the same generation (the test of sentence 1) |
| 4 | an evidence turn a reader of the claim may not read is not in the mean; a reader who may not read the claim gets nothing | NOT PASSED | AFFECT-N1 (the job's firing). The rule taken: a claim with a source the act is not shown is NOT rated (`SourcesNotShown`, nothing written: the stricter side); no test of this run makes that case. A reader not shown the claim gets nothing: `a_read_answers_nothing_for_an_unrated_or_unshown_claim_and_a_rating_by_hand_clears_only_what_it_is_shown` |
| 5 | erase one evidence turn: rated again from the other; erase both or the claim: no row of `affect.claim_vad` or `affect.processed` names it | NOT PASSED | AFFECT-N4 (the erase heard cannot arm the rating again). The half of `affect.processed` PASSES against test packs: `erase_the_claim_and_no_row_of_affect_processed_names_it` |
| 6 | `affect.coping.record` writes one claim about the person; `.update` supersedes it with the count raised; below `affect.coping.cold_start` the lookup also offers the six general ways | PASSED against test packs in the place of tagging and talk (NOT counted as passed: the section asks for no stand-in) | `coping_record_with_two_turns_writes_one_claim_about_the_person`, `coping_update_supersedes_the_claim_with_the_count_raised`, `with_fewer_outcomes_than_the_cold_start_count_the_lookup_also_offers_the_six_general_ways`; the old guards: `a_coping_outcome_of_one_turn_or_of_a_baseline_read_after_the_later_turn_is_refused`, `a_person_the_caller_is_not_shown_is_refused_at_the_record_and_at_the_lookup`, `an_update_whose_baseline_turn_is_not_the_claims_own_is_refused`, `the_lookup_skips_a_claim_whose_baseline_reading_was_taken_away`, `only_an_approved_claim_that_is_still_believed_is_rated_offered_and_updated` (pure) |
| 7 | `affect.state.derive` writes one state for a person with readings and none without; `affect.state.get` hides it from a reader of not every source | NOT PASSED | NAMES[talk] (who spoke a turn; the days a person spoke) and the tasks' completion; not declared in this build |
| 8 | the four losses: no money, outside request or secret; a batch touching a core row, a Grant or a confidence is refused; it deletes only its own rows | PART | the declared half PASSES: `the_declaration_names_no_money_no_outside_request_and_no_secret`; the only deletes are of keys of its own tables (`affect.annotate.remove`, `affect.rate.pay`'s clearing), and `its_acts_change_only_its_own_rows_and_memorys_rows_through_memorys_moves` reads every receipt; no test yet makes the Gate refuse a batch of this pack |

The four every pack owes, through the base host and AGAINST THE SAME TEST PACKS:
`installed_and_used_with_no_step_by_hand_and_no_ask`, `close_reopen_and_tick_leave_the_same_rows_once`,
`a_second_reader_without_the_power_or_in_another_place_does_not_see` with its reader's half
`a_member_in_the_same_place_who_may_not_read_a_turn_gets_no_reading_and_no_claim_from_it` (a sealed turn in the
member's own place), `with_the_body_switched_off_an_erase_of_the_turn_reaches_every_reading_of_it`.
Also through the host: `a_member_updates_and_withdraws_a_coping_claim_of_his_place` (the member preset holds both
verbs, and a member is not refused), `a_read_answers_nothing_for_an_unrated_or_unshown_claim_and_a_rating_by_hand_clears_only_what_it_is_shown`
(`affect.read`, `affect.rate.pay` by hand, the receipt's word), `a_callers_own_reading_by_hand_comes_before_another_writers`,
`a_second_reading_by_hand_replaces_the_first_and_its_removal_leaves_none`.

Test packs: `tests/affect/stand_ins.rs` holds a pack `talk` (a turn is an ENTITY of Memory's of the kind `talk.turn`,
as tagging's names say a turn is read; a person an entity) and a pack `tag` (one observation per turn, read by the
readers of the turn, answered by `tag.read` in the published form as of tagging's commit f607acda: the place from
the frame, the two maps in the answer, `Observation.messages`, a carried mood read as stale). As the real pack, the
stand-in keeps the observation as a derived RECORD of Memory's (kind `tag.observation`, table `memory.record`,
written from its turn) and the key of a turn's current observation in a table of its own, `tag.current`. Its forms
are the real pack's (`forms-tag`), so the real `tag.read` answer cannot drift from what this pack reads.

## The table of old lines
| piece (brief, section 3) | old lines | new | state |
|---|---|---|---|
| a claim's rating from its evidence (`affect/consolidation.rs`, `consolidation/reappraisal.rs`) | 773 | `sums.rs` mean, rating, plan (~70), `body/rating.rs` read and the job (~110) | PART: the sum, the plan and the job's rating from a claim's sources are done and proved by hand; nothing arms the job (AFFECT-N1, AFFECT-N4) |
| a reading by hand (`consolidation/entity_vad.rs`, `annotation_as.rs`) | 344 | `body/readings.rs` 103 | DONE |
| coping outcomes and the lookup (`affect/coping.rs`, `memory/coping_doors.rs`, `memory/coping_lookup.rs`) | 953 | `body/coping.rs` 140, `sums.rs` (~100) | DONE but two halves that wait on names: the person is the SPEAKER of both turns (NAMES[talk]) and is of the kind PERSON (the people's kind name) |
| the composite state and its inputs (`state_index.rs`, `state_inputs.rs`) | 576 | `sums.rs` affect part and composite (~25) | PART: the join is pure and proved; the inputs (who spoke, on which days; the tasks completed) wait on NAMES[talk] and tasks, so no verb is declared |
| the processed mark (`affect/processed.rs`) | 261 | `body/rating.rs` (~40) | DONE |
| the declaration and its forms (`mod.rs`, `tables.rs`, REWRITE) | 50 | `lib.rs` 145, `declaration.rs` 106, `forms.rs` 290 | DONE |
| the read of a person's state (`memory/wellness_doors.rs`, REWRITE) | 155 | 0 | NOT STARTED (with the state) |
| DROP: `annotation.rs`, `claim_vad.rs`, `trigger.rs`; the worker and the edge's bytes | 103 | 0 | the invariants kept: the scale is a property; the rating is a row of its own |
| tagging's forms (`tagging_forms.rs`) | none | 26 | named from the crate of the forms `tagging` publishes (`forms-tag`): no second form of an observation; and the one reading of a mood |

## Rules kept, by old fix
- 8222: a reading by hand is written as the proved caller (`written_by = cx.actor.id`; the writer is the proved
  writer the Gate filled, `MemoryCalls::writer`, never a class the body chose).
- 10169, 10706: a stale reading is averaged only when no current one is; all stale are kept, marked stale (property).
- 9598: a claim no longer ratable loses its rating rows in the act that finds it (`affect.rate.pay`, Cleared).
- 9553, 11251: a rating and a mark are rows with the reader rule "readers of every source" (the claim, and each
  evidence turn), so they never reach wider than a row they were made from. The rating reads only the sources its act
  is shown, and a claim with one it is not shown is not rated at all (`SourcesNotShown`).
- 9449: marking a claim processed is in no role preset: the Owner or a Grant of his (test: a member is refused).
- The old door took a TURN or a MESSAGE as the target of a reading: refused `affect.not_a_turn` otherwise.
- The old lookup: nearest state by PAD distance, then helped, newer, more confident, by claim; general ways below the
  count of outcomes in all (property). The state an outcome was in is its baseline turn's reading AS IT STANDS at
  the lookup (the claim keeps the turn's key); a claim whose baseline carries no reading is skipped, not counted.
- The old coping guards, each a test: two different turns, the baseline's reading no newer than the later one's and
  none from after now (`affect.turns_not_ordered`); the person read and shown (`affect.no_such_row`); an update's
  baseline is the claim's own (`affect.not_the_baseline`); only approved, believed claims (`sums::ratable`).
- The ledger's running mean of the change and of the confidence; the count is raised by one, overflow refused.
- The six general ways are the enum `forms::Way` (the old closed `CopingStrategy`): one list, no file.

## Where this build differs from the brief, and why
- `affect.coping.update` and `affect.coping.withdraw` declare no undo (the brief: withdraw and record): withdrawing
  the newer claim does not believe the replaced one again, and recording again does not bring a withdrawn claim's
  count back. `affect.coping.record`'s undo is `affect.coping.withdraw` (true).
- `affect.rate.pay` declares no undo and is not one-way: a rating is made again from its sources.
- `affect.annotate` states no undo: a writer holds one reading per target, a second one replaces the first, and
  `affect.annotate.remove` then brings no earlier reading back. `affect.annotate.remove` is undone by annotating again.
- WHOSE READING: `reading_of` takes the caller's own reading by hand first, then the newest by hand of any writer the
  act is shown, then the tagger's (the old code had one annotation slot per turn). PACK.md says so; proved with two
  writers.
- The coping claim's text is plain decimal numbers under their names (PACK.md gives the form); the old code kept a
  structured value, which a claim of Memory's has no field for.
- The lookup takes the current turn (the old door's `current_turn_ref`), not a reading. Dropped with NAMES[talk]: the
  old check that the turn is one the person spoke in, and that the person's entity is of the kind PERSON (the
  entity itself IS read and must be shown, at the record and at the lookup).
- Every key sits at the vault: a job reads the values of its one act (the brief put the window at the person).
- `affect.trigger` and the file of general ways are not declared (above).

## What stays after an erase, and why
- An erase of a turn takes every reading by hand on it (each names the turn as its source) and the tagger's
  observation (proved with the body switched off).
- An erase of a claim takes every `affect.processed` row of it (proved) and, when ratings are written, every
  `affect.claim_vad` row (each names the claim as a source).
- A coping claim keeps its baseline turn's key in its text and names both turns as sources: an erase of either
  turn takes the claim (proved: `an_erase_of_the_baseline_turn_takes_the_coping_claim_that_names_it`).
- No row of this pack stays after an erase. A write answers keys, generations and counts, never words.

## Limits met
- An observation stays on the machine that made it, and ratings are made on the home machine: a home machine with no
  tagger rates nothing (`affect.no_evidence`); a refused `tag.read` (the caller holds no `tag.read`, or no tagger is
  here) reads as no reading. The brief's doubt, held as a limit. A HELD `tag.read` makes the act wait on it (shared
  core page 13, line 7); one done and NOT AT HAND is refused `affect.reading_not_at_hand` and nothing is rated
  (`a_held_tag_read_waits_one_not_at_hand_is_refused_and_a_refused_one_reads_as_none`).
- A coping claim's text over 4,096 bytes, with a change that is NaN or infinite, or a confidence over 1000 is
  refused `affect.coping_text_out_of_range` at an update and a withdraw, and skipped by the lookup.
- An update asked again after it landed answers done with the claim that replaced the one named, read with
  `rows_written_from` and `sources_of` (`an_update_asked_again_after_it_landed_answers_done_with_the_claim_that_stands`).
- `tag.read` is a nested call under the caller's powers: a member who holds no `tag.read` is shown no tagger reading.
  Tagging's names file gives no role preset; the stand-in gives `member` `tag.read`.
- `affect.coping.update` reaches Memory by a nested call of `memory.supersede_claim` (no move of `MemoryCalls`
  supersedes), with its input as a tuple in the core verb's field order; a member's update is proved done.
  `affect.coping.withdraw` is Memory's move `withdraw_claim` from the pack's seat.
- The lookup reads every `affect.coping` claim the view gives and keeps the person's (linear in all persons' claims),
  and asks `tag.read` once for each baseline turn with no reading by hand: it waits for the core's search by a field
  (G11). No cap was added.
- No verb of this build can write a coping claim that waits for approval (Memory approves a person's and an agent's
  ordinary observed claim at birth), so "only approved claims" is proved as a pure rule, not through the host.
- `affect.rate.pay` by hand under a power by name is held for the Owner's yes for a member (a write with no undo
  stated); the Owner's own call is done at once.

## What is NOT done
- NOTHING ARMS `affect.rate.pay`: a rating is made by a person's call. The entry that hears (`affect.mark`) is NOT
  declared: its arming is refused by the Gate (AFFECT-N4), and an entry that acknowledges a stretch without doing its
  work loses that stretch for good. The approval's half needs AFFECT-N1.
- THE STATE IS NOT DECLARED: no kind `affect.state`, no `affect.state.derive` or `.get`, no key `affect.state.window`,
  `.weights`, `.every`, no form of them. Its three parts are the readings of the turns a person spoke, the share of
  days a person spoke (both need `talk`'s names) and the share of tasks completed (the `tasks` pack's rows). The
  pure join stays in `sums.rs` (`affect_part`, `composite`), run by a property test.
- `affect.trigger` is not declared: no verb writes it (declare nothing no code ends in).
- Receipt words: `affect.cleared`, `affect.rated` and `affect.no_evidence` are declared and set (`Answer::ending_in`);
  `affect.cleared` and `affect.rated` are asserted on a receipt, `affect.no_evidence` by no test of the host.

## The names others lean on
- `affect.read` and its forms, for `recall-ranking`: `forms.rs` (unchanged by the mend run).
- The coping claim's text form (`sums::coping_text`, PACK.md) and the two new refusal words: published again.
- `// CHOICE[AFFECT-processed]`: `affect.processed` and `affect.processed.mark` stay here; their reader is an open
  question of the leads.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A caller not shown the person cannot record or look up coping claims about that person. Guard: `tests/affect/main.rs::gate::a_person_the_caller_is_not_shown_is_refused_at_the_record_and_at_the_lookup`. Break: in `src/body/coping.rs`, `person_shown`, `shown.then_some(()).ok_or_else(|| refuse(words::NO_SUCH_ROW, "the person is not shown to this act".into()))` becomes `let _ = shown; Ok(())`.
