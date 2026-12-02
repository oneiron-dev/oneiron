# pack-recall-ranking (`recall`): notes of the first build

Ranked search: `recall.ask` answers a question with the rows of the vault that bear on it, best first, and says what
was left out and why; `recall.step` is one step of an agent's own loop over the same ranking. Both are READS: the
pack keeps no row, holds no state between acts, calls no model and sends nothing.

- Lines of Rust (comments and blank lines apart): 1,028 of code added by this build (body 525, forms 145,
  declaration 102, lib 49, `linear_blend` 136, `claim_decay` 71), on top of the pre-port's 2,923 lines of pure
  modules; 556 lines of tests added.
- `cargo check -p pack-recall-ranking` after a one-line edit: 0.34, 0.35 and 0.41 s (three runs of
  `tools/crate_seconds.sh`, load about 20) on the builders' machine.
- `cargo test -p pack-recall-ranking`: 2.19, 2.33 and 2.80 s for 102 tests (86 unit tests, 16 doors through the
  base host); 6,202 lines of Rust in the crate.
- Outside crates: none. Dev-dependencies: `proofs-host`, `core-gate`, `core-memory`, `core-pack`, `core-vault`,
  `core-secret` (the base host's set-up and the core's own verbs that put the test rows), `proptest`.

## The gate (the brief's section 6)

| # | Sentence (short) | Result | Test |
|---|---|---|---|
| 1 | light effort: rows in order with key, version, sources, place, mark `full`; nothing found is an empty list with its mark | NOT PASSED, G11: every part holds but the mark. With no window the light plan adds the anchor of now on either clock, and a claim's occurred clock is no read of the core, so the reply is `degraded` and names G11. A window on the learned clock is read whole and that reply is `full` | `gate::s1_recall_ask_at_light_effort_returns_the_rows_that_bear_on_a_question_in_order_and_today_names_g11`, `gate::a_window_on_the_learned_clock_serves_the_rows_written_in_it_marked_full` |
| 2 | a row a second reader may not read does not appear; her scores, counts, order equal a vault without it | PASSED (also for a named audience) | `gate::s2_a_row_a_second_reader_may_not_read_does_not_appear_and_her_scores_counts_and_order_equal_a_vault_without_it`, `gate::s2_a_row_a_named_audience_may_not_read_is_not_served_to_the_caller_who_named_her` |
| 3 | a time search narrowed by kind widens until the eligible row is found; a claim that does not decode fails no read | NOT PASSED, G11 (the window on a claim's occurred clock; the widening by `time_rounds` is not built over the learned clock alone) | none |
| 4 | a deadline of 1 ms returns `partial` naming the deadline; `recall.reader_budget` = `none` returns `skipped`, no run row, no run id | first half NOT PASSED, RANK-N2 (a body cannot read the time its act spent); second half PASSED | `gate::s4_recall_reader_budget_set_to_none_returns_skipped_with_no_run_id` |
| 5 | after close, reopen, tick: one run row per ask, no word in it; prune drops only old run rows | NOT PASSED, RANK-N1 (no run row can be written after a read) | none |
| 6 | an erase of a served row seals that reply's run row; `recall.explain` shows it to nobody | NOT PASSED, RANK-N1 | none |
| 7 | at effort high a model stage that would ask or has no line is not started; no held act, no ask, nothing spent; reply `degraded` with the reason | NOT PASSED, G41 and G83: the body has no model stage at all, so no stage that would ask or has no line to pay on is ever put to the test. The test pins the safe side: no stage starts, no nested act, no ask, the reply `degraded` naming G41 | `gate::pin_of_s7_at_effort_high_no_model_stage_starts_at_all_and_the_reply_names_g41` (a pin, not a pass) |
| 8 | a row the route does not admit goes to a model stage as empty text, or the stage is skipped and the reply says so | NOT PASSED, G41 and G109: the stage is skipped for every row, public or private, and the reply names G41, not a row the route does not admit. The test pins the safe side: no row reaches a model, the skipped stage is named, the row is served to its reader | `gate::pin_of_s8_at_effort_max_no_row_goes_to_a_model_stage_and_the_skipped_stage_is_named` (a pin, not a pass) |
| 9 | after `recall.run.drop`, a retract and a prune, no row but `recall.run` and `recall.outcome` changed | NOT PASSED, RANK-N1 (none of those verbs is built) | none |

The four every pack owes (`owed.rs`): installed and used with no step by hand; close, reopen and tick give the same
rows at the same versions (a repeat is a run of its own); a stranger without the power is refused and a member of
another place is served nothing of home and refused at home; an erase with the pack switched off leaves no word of
the row in any table and the row is not served again. Steps and refusals (`step.rs`): Continue, Widen, Drill, Stop,
Expand (degraded, NEW), each refusal's own word, and a malformed question that abstains. The read-side decay of a
claim through the base host: `gate::a_claim_of_an_ephemeral_class_ranks_below_a_durable_one_after_thirty_days`.

## What the body does (the design's 3.8, as far as `MemoryCalls` reads today)
1. Reads the frame (place from the input), the args (ceilings in code: 1 MiB of question, 65,536 dimensions, 1,024
   kinds, 1,024 seeds, 2 MiB of handle), the keys in force (a value it cannot take leaves today's value).
2. `recall.reader_budget` = `none`: `skipped`, no read, no run id. Effort and deadline resolved (`call` is light
   with `recall.deadline_ms.call`; zero refused; no upper bound, CHOICE[RANK-2]).
3. The word read and the vector read through `plain_search`, apart, so each keeps its own raw score; each asked again
   with twice the limit while it came back full and the kinds asked for left too few (#10363: a row of another kind
   never fills the list). The list depth is `recall.fusion.list_depth`.
4. A window on the learned clock: `read_rows` with `Filter::written` and the kinds asked for, each row scored as the
   old read by time scores it (`alpha × proximity + (1 − alpha) × recency`, alpha by the age of the window's end),
   the best at the list's depth kept. Every row in the window is read: a read ordered by time is G11.
   Any other clock, and the anchor of now: named as not made (G11).
5. The floors before the blend, by the old `reply_abstains` whole: a malformed question, or vector scores all under
   their space's and kind's floors with no word hit (or a uniformly mediocre list), abstain (`abstained`, no row). A row found only by the vector
   under its weak floor is withheld and counted in `withheld_by_floor`.
6. The blend: the old linear-log blend (`linear_blend`, ported in this run from `oneiron-retrieval/src/fusion.rs`):
   each read's list z-scored against its own top `recall.fusion.list_depth` rows, a row a list missed at that list's
   lowest z, summed as the channel relevance; recency `2^(-age/half_life)` by the kind's `recall.decay.half_life`
   as one of four modulators; the weights of `recall.blend.w`; `exp`, then the access factor once: a claim's
   read-side decay by the aging class of its predicate's root (`claim_decay`, `recall.decay.access`; zero for a
   claim replaced, withdrawn or held until now; a reaction at its standalone weight). Salience, confidence and
   gravity stay neutral: the old ones read fields of a record's body that the core's rows do not carry.
   Rows the question did not match go below those it did (FIX 22182). Each row once (`check_rows_distinct`).
7. The cut to the rows asked (the rest named in `cut`), each served row with its key, version, kind, place, sources
   (`sources_of`: shown keys and a count of the rest), score, the parts of its score and its words as the view gives
   them (a record's text; a claim's predicate and value; an entity's label and its document by `read_document`).
   Text in `txt` or `md`; the other six forms are refused as not written by this build.
- The mark: `full` when every read of the plan was made; `degraded` when one was not (G11 time, NEW walk) or a model
  stage was not started (G41); `abstained`; `skipped`. A receipt ends in the mark's word (none for `full`).

## Old lines
| Piece | Old lines it stands for | New lines |
|---|---|---|
| Declaration and forms (REWRITE) | `oneiron-verb-wire/src/memory/recall/` 394; `context_pack/builder/` 2,804, `context_pack/mod.rs` 65, `types.rs` 63 (the input and reply forms: the cases) | 247 (forms 145, declaration 102) |
| The body of `recall.ask` (PORT, partial) | the parts it runs of `pipeline/builder/` 1,137, `builder_effort.rs` 98, `execution/pack.rs` 880, the collectors of `pipeline/channels.rs` 1,031 and `scoped_channels.rs` 795, `blend.rs` 416, `budget.rs` 627; `memory/recall/mod.rs` 879, `selection.rs` 311, `call_mode.rs` 75 | 460 (ask 260, render 22, keys and dispatch 178) |
| The linear-log blend (PORT, whole) | `oneiron-retrieval/src/fusion.rs` lines 40 to 175, 226 to 300, 340 to 430 (about 310), the seed weights of `retrieval_telemetry.rs` (19); cases `fusion/tests.rs` 1 to 158 | 136 |
| The read-side decay of a claim (PORT, whole) | `claim/decay.rs` 175, the constants of `oneiron-verb-wire/src/claim/decay.rs` (60) and `aging_profiles.rs` 49 to 61, `predicate_root` (6), the reaction weight (5) | 71 |
| `recall.step` (PORT, partial) | `pipeline/retrieval_loop.rs` 585 | 65 |
| Pure modules (the pre-port, `PORTED.md`) | about 4,250 | 2,923 |
A clean count of the old lines behind the body is not possible: it runs the rules of the pure modules over the core's
reads, and the old files it stands for are only partly carried (the rest is listed below as not done).

## What stays after an erase
Nothing of the pack's: it keeps no row and no state, and a read keeps no answer. The erase test scans every stored
row for the erased row's words, after the pack was switched off. A `recall.step` handle is the caller's own data (it
holds the caller's question and a count); it is never stored by the pack.

## NOT done, each with its reason
- Run rows, `recall.explain`, `recall.run.record`, `recall.run.drop`, `recall.outcome.put` and `.retract`,
  `recall.prune` and its keys (`recall.capture.runs`, `recall.runs.keep_for`, `recall.prune.every`), the hook
  `recall.keep_run`, the kinds `recall.run` and `recall.outcome`: RANK-N1. Not declared, so nothing is untrue.
- The deadline cut and the mark `partial`: RANK-N2. The receipt word `recall.partial` is not declared until then
  (no code could end in it). The keys `recall.deadline_ms.call` and `recall.deadline_ms.default` are NOT DECLARED
  (the mend run of 3 Dec): they wait for RANK-N2; today's values (100 and 5,000 ms) stand in code, and a caller's
  zero is still refused.
- The key `recall.effort.profiles` is NOT DECLARED (the mend run of 3 Dec): none of its numbers changed a read.
  `walk_depth` waits for the walk (NEW), `time_rounds` for the widening of a window on a claim's occurred clock
  (G11), `policy_steps` for the loop of reads (RANK-N1, G141), `rerank_block` for the rerank (G41). Today's table
  (`EffortProfile::today`) stands in code.
- The graph walk (medium and up), the anchor of now, a window on a claim's occurred clock, sounds, the widening of a
  time window by rounds: NEW and G11.
- The rerank in two passes, the model-written second question: G41 (and G113 for pass 2, G83 for the line). No call
  of `model-routing` is made, so it is no dev-dependency yet.
- The affect signal through `affect.read` (`recall.signal.affect.on`): not built. Affect has landed and its names are
  published, but in the old code every affect stage is OFF by default (`affect_scores::AffectPolicy::default`: no
  arousal stretch, no availability floor, no congruence weight), so on by default it would change no rank; turned
  on, availability shaping needs whether a claim is critical (old `criticality.rs` reads the policy manifest, not
  reachable from a pack's seat) and congruence needs the caller's mood as a rating, a field `AskArgs` does not carry
  (a new field would change a frozen form). The community signal, the blend weights learned over the seeds of
  `recall.blend.w` and `recall.fit.*` (G141), the learned choice of the next read (`recall.policy.*`),
  `recall.rows.ask_above` (G9).
- Salience, confidence and gravity, the other three modulators of the blend, stay neutral: the old ones read fields
  of a record's body (`decode_msgpack_float`) that the core's rows do not carry.
- `match_rank` is called with `named_entity` false for every row: harmless today (with no rerank the order is the
  blend's, so every unmatched row moves); it matters once the rerank lands (a person, an organisation or a
  relationship then still moves).
- The reader's budget in tokens: `none` skips and 0 cuts nothing, but a number does not cut yet. The old count is
  `tiktoken-rs` (`oneiron-base/src/tokenizer.rs`); bringing it is a measured first build of its own.
- Six of the eight reply forms (toon, json, yaml, three provider forms): refused as not written by this build.
- Messages folded into their turns (`turn_fold`), critical rows first (`budget_cut`), the world share, the capability
  budget, the document ladder (`Step::Expand`): their rules are ported and wait for rows of those kinds in the core.
- The keys `recall.floor` for the one measured profile (0.15 and 0.25): which space it is was not found in this run.
- `RankingNumbers::shipped()` (the anomalous repeat run 32, the gap ratio 0.1) are read as constants, not keys yet.
- `PACK.md` and the skill "tune ranked search": not written.
- A second reading of the pre-port's modules against the old files: made for `match_rank` and `evidence_floors` (both hold); not made for the other 14.

## Names other packs lean on
`recall.ask` and `recall.step`, with their forms field by field: `src/forms.rs` (written out in the job's NAMES.md).
No kind is published and no port is offered or filled.
