# pack-affect: notes of the first build

## The three numbers (on the builders' machine)
- Lines of Rust: 1,411 of code (tests apart), 644 of tests (`src/tests.rs` 150, `tests/affect/` 494); the budget
  tool counts 2,055 for the crate. The old code it stands for: 3,316 lines (the brief), of which the state's 576 are
  not built yet.
- `cargo check -p pack-affect` after a one-line edit: 0.38 to 0.79 s; its tests: 2.9 to 3.8 s (`tools/crate_seconds.sh`,
  three runs on a loaded machine). 20 tests: 10 in `src/tests.rs` (properties), 10 through the base host in ONE binary.
- Files opened outside the crate: see the hand-in.

## The gate, sentence by sentence (brief, section 6)
| # | sentence | state | test or need |
|---|---|---|---|
| 1 | approve a claim with two evidence turns: one live rating, mean and count 2, both turns among its sources, no ask | NOT PASSED | AFFECT-N1 (an approval of a claim of another pack's kind is not heard), AFFECT-N2 (a claim's sources cannot be read) |
| 2 | a new reading makes generation 2, supersedes 1; `affect.read` answers 2 with its age, writes nothing | NOT PASSED | AFFECT-N2, AFFECT-N3 (= G205: the rows written from a source), C-2 (a heard row of another pack's plain table is not told yet, `shared/core/07`). The generations are a property: `a_new_rating_supersedes_and_the_same_one_writes_nothing` |
| 3 | close, reopen, tick: a claim armed before the close is rated once; paid twice, the same generation | NOT PASSED | AFFECT-N1, AFFECT-N2 |
| 4 | an evidence turn a reader of the claim may not read is not in the mean; a reader who may not read the claim gets nothing | NOT PASSED | AFFECT-N2 (and the same need answering only sources every reader of the claim reads, FIX 9553/11251) |
| 5 | erase one evidence turn: rated again from the other; erase both or the claim: no row of `affect.claim_vad` or `affect.processed` names it | NOT PASSED | AFFECT-N2, AFFECT-N3, C-2. The half of `affect.processed` PASSES: `erase_the_claim_and_no_row_of_affect_processed_names_it` |
| 6 | `affect.coping.record` writes one claim about the person; `.update` supersedes it with the count raised; below `affect.coping.cold_start` the lookup also offers the six general ways | PASSED against test packs in the place of tagging and talk | `coping_record_with_two_turns_writes_one_claim_about_the_person`, `coping_update_supersedes_the_claim_with_the_count_raised`, `with_fewer_outcomes_than_the_cold_start_count_the_lookup_also_offers_the_six_general_ways` |
| 7 | `affect.state.derive` writes one state for a person with readings and none without; `affect.state.get` hides it from a reader of not every source | NOT PASSED | NAMES[talk] (who spoke a turn; the days a person spoke) and the tasks' completion; not declared in this build |
| 8 | the four losses: no money, outside request or secret; a batch touching a core row, a Grant or a confidence is refused; it deletes only its own rows | PART | the declared half PASSES: `the_declaration_names_no_money_no_outside_request_and_no_secret`; the only deletes are of keys of its own tables (`affect.annotate.remove`, `affect.rate.pay`'s clearing); no test yet makes the Gate refuse a batch of this pack |

The four every pack owes, through the base host: `installed_and_used_with_no_step_by_hand_and_no_ask`,
`close_reopen_and_tick_leave_the_same_rows_once`, `a_second_reader_without_the_power_or_in_another_place_does_not_see`,
`with_the_body_switched_off_an_erase_of_the_turn_reaches_every_reading_of_it`.

Test packs: `tests/affect/stand_ins.rs` holds a pack `talk` (a turn is a RECORD of Memory's, kind `talk.turn`; a
person an entity) and a pack `tag` (one observation per turn, read by the readers of the turn, answered by `tag.read`
in exactly the published form of `shared/names/tagging.md`, forms as of tagging's commit 76815538: `Mood { whole,
carried, parts }`, a carried mood read as stale). The stand-in keeps the observation as the names file publishes it
today (a plain table of `tag`); affect reads it only through `tag.read`, so tagging's move of the kind to a derived
Record of Memory's changes the stand-in alone. A pack's body is shown Memory's rows and its own tables
only, so a turn another pack reads must be a row of Memory's: one line for `talk`'s builder.

## The table of old lines
| piece (brief, section 3) | old lines | new | state |
|---|---|---|---|
| a claim's rating from its evidence (`affect/consolidation.rs`, `consolidation/reappraisal.rs`) | 773 | `sums.rs` mean, rating, plan (~70), `body/rating.rs` read and the job (~110) | PART: the sum and the plan are done and proved; the job ends refused `affect.evidence_unreadable` until AFFECT-N2 |
| a reading by hand (`consolidation/entity_vad.rs`, `annotation_as.rs`) | 344 | `body/readings.rs` 103 | DONE |
| coping outcomes and the lookup (`affect/coping.rs`, `memory/coping_doors.rs`, `memory/coping_lookup.rs`) | 953 | `body/coping.rs` 127, `sums.rs` (~90) | DONE |
| the composite state and its inputs (`state_index.rs`, `state_inputs.rs`) | 576 | `sums.rs` affect part and composite (~25) | PART: the join is pure and proved; the inputs (who spoke, on which days; the tasks completed) wait on NAMES[talk] and tasks, so no verb is declared |
| the processed mark (`affect/processed.rs`) | 261 | `body/rating.rs` (~40) | DONE |
| the declaration and its forms (`mod.rs`, `tables.rs`, REWRITE) | 50 | `lib.rs` 132, `declaration.rs` 118, `forms.rs` 346 | DONE |
| the read of a person's state (`memory/wellness_doors.rs`, REWRITE) | 155 | 0 | NOT STARTED (with the state) |
| DROP: `annotation.rs`, `claim_vad.rs`, `trigger.rs`; the worker and the edge's bytes | 103 | 0 | the invariants kept: the scale is a property; the rating is a row of its own |
| tagging's forms spelt again (`tagging_forms.rs`) | none | 141 | the published form of `tag.read`, no second form of an observation |

## Rules kept, by old fix
- 8222: a reading by hand is written as the proved caller (`written_by = cx.actor.id`, writer class from the holder).
- 10169, 10706: a stale reading is averaged only when no current one is; all stale are kept, marked stale (property).
- 9598: a claim no longer ratable loses its rating rows in the act that finds it (`affect.rate.pay`, Cleared).
- 9553, 11251: a rating and a mark are rows with the reader rule "readers of every source" (the claim, and each
  evidence turn), so they never reach wider than a row they were made from. The job's own filter of evidence by the
  claim's readers waits on AFFECT-N2.
- 9449: marking a claim processed is in no role preset: the Owner or a Grant of his (test: a member is refused).
- The old door took a TURN or a MESSAGE as the target of a reading: refused `affect.not_a_turn` otherwise.
- The old lookup: nearest state by PAD distance, then helped, newer, more confident, by claim; general ways below the
  count of outcomes in all (property). The state an outcome was in is kept in its value (`before`), so the lookup
  reads no turn again.
- The ledger's running mean of the change and of the confidence; the count is raised by one, overflow refused.
- The six general ways are the enum `forms::Way` (the old closed `CopingStrategy`): one list, no file.

## Where this build differs from the brief, and why
- `affect.coping.update` and `affect.coping.withdraw` declare no undo (the brief: withdraw and record): withdrawing
  the newer claim does not believe the replaced one again, and recording again does not bring a withdrawn claim's
  count back. `affect.coping.record`'s undo is `affect.coping.withdraw` (true).
- `affect.rate.pay` declares no undo and is not one-way: a rating is made again from its sources.
- The entry that hears (`affect.mark`) is standing-Grant work, `Undo::Unstated`, the core's alone (the guide, part 3;
  the brief said reversible work, one-way).
- The lookup takes the current turn (the old door's `current_turn_ref`), not a reading. Dropped with NAMES[talk]: the
  old check that the turn is one the person spoke in, and that the person's entity is a PERSON.
- Every key sits at the vault: a job reads the values of its one act (the brief put the window at the person).
- `affect.trigger` and the file of general ways are not declared (above).

## What stays after an erase, and why
- An erase of a turn takes every reading by hand on it (each names the turn as its source) and the tagger's
  observation (proved with the body switched off).
- An erase of a claim takes every `affect.processed` row of it (proved) and, when ratings are written, every
  `affect.claim_vad` row (each names the claim as a source).
- No row of this pack stays after an erase. A write answers keys, generations and counts, never words.

## Limits met
- An observation stays on the machine that made it, and ratings are made on the home machine: a home machine with no
  tagger rates nothing (`affect.no_evidence`); a refused `tag.read` (the caller holds no `tag.read`, or no tagger is
  here) reads as no reading. The brief's doubt, held as a limit.
- `tag.read` is a nested call under the caller's powers: a member who holds no `tag.read` is shown no tagger reading.
  Tagging's names file gives no role preset; the stand-in gives `member` `tag.read`.
- `affect.coping.update` and `.withdraw` reach Memory by nested calls of `memory.supersede_claim` and
  `memory.withdraw_claim` (G45: no move of `MemoryCalls`), with their inputs as tuples in the core verbs' field order;
  the pack asks `memory.write` for itself as a holder on the way, and the caller needs it too.

## What is NOT done
- `affect.rate.pay` writes no rating: it needs AFFECT-N2. `affect.mark` (the entry that hears `tag.observation`)
  arms nothing: it needs AFFECT-N3 to find the claims a turn is evidence of, and AFFECT-N1 to hear an approval.
- `affect.state.derive`, `affect.state.get`, and the keys `affect.state.window`, `.weights`, `.every`: NOT DECLARED.
  The state's three parts are the readings of the turns a person spoke, the share of days a person spoke (both need
  `talk`'s names: who spoke a turn) and the share of tasks completed (the `tasks` pack's rows). A job that fires and
  refuses every night would be untrue.
- `affect.trigger` is not declared: no verb writes it (the lead: declare nothing no code ends in).
- No receipt word is declared (`affect.rated`, `affect.cleared`, `affect.no_evidence` wait on the receipt's word,
  `shared/core/06`); the job's output carries `RateOutcome` meanwhile.

## The names others lean on
- `affect.read` and its forms, for `recall-ranking`: `NAMES.md` of the job folder (published), and `forms.rs`.
- `// CHOICE[AFFECT-processed]`: `affect.processed` and `affect.processed.mark` stay here; their reader is an open
  question of the leads.
