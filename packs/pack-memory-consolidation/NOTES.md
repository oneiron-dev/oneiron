# pack-memory-consolidation: notes of the first build (pack `consolidate`)

## The three numbers (on the builders' machine, shared with other builders)
- Lines of Rust: 3,093 of code (`src/` without its test modules) and 1,413 of tests (947 in the test modules of `src/`,
  466 in `tests/memory_consolidation/main.rs`, one binary). The old lines this build stands for: the table below.
- `cargo check -p pack-memory-consolidation` after a one-line edit: see "Seconds" at the end of this page.
- `python3 -I tools/test_change.py pack-memory-consolidation` after a one-line edit: 7.5 to 8.3 s (69 tests: 61 of the
  pure parts and the declaration, 8 doors through the base host; the doors' binary runs in about 2.5 s).

## The gate, sentence by sentence (the brief's section 6)
What stands today: the reads (`consolidate.cohorts`, `consolidate.strength.page`, `consolidate.conflict.page`,
`consolidate.health`), the archive pass (`consolidate.archive`, `consolidate.restore`) and the job `consolidate.upkeep`.
`consolidate.settle` reads every pinned source through the caller's view, finds each quote at its span and plans the
round on values up to the list of derived items it would hand to Memory; it then answers `consolidate.not_built` at
`// NEED[G49]` and writes nothing. `consolidate.revert`, `consolidate.conflict.settle` and `consolidate.demote` are
declared and answer `consolidate.not_built`. A rule of a sentence that waits is held by a test of the plan, named
below; such a test is never counted as the sentence passed.

| Sentence | State | Test (through the base host unless marked "plan" or "unit") |
|---|---|---|
| 6.1 support, single-valued replacement, one source counted once | NOT PASSED: G49 (and MC-2 for "single-valued") | plan: `a_candidate_equal_to_the_head_adds_one_evidence_edge_and_the_head_keeps_its_author_and_value`, `a_single_valued_head_is_replaced_only_by_a_source_trusted_at_least_as_much`, property `the_same_source_handed_in_twice_counts_once` |
| 6.2 quote not at its span or source not shown is refused and named; a person's head is not closed | NOT PASSED: G49 | plan: `the_quote_is_at_its_span_only_inside_the_passage_and_exactly_once`, `a_head_a_person_stated_is_not_closed_and_the_replacement_waits_as_proposed`, properties `no_round_closes_a_persons_head_or_lifts_a_restriction`, `a_refused_candidate_is_named_and_changes_nothing_for_the_others`; the door `installed_and_used_with_no_step_by_hand` shows the round read and planned (one item for one candidate) and refused whole with `consolidate.not_one_place` for a candidate of another place |
| 6.3 revert of one item of three | NOT PASSED: G130 (and G49: no round is written) | none |
| 6.4 a conflict with no answer keeps its members and an open marker; a settlement appends; a revert reopens | NOT PASSED: G49 (the append), G130 (the revert), G9 (a verdict) | plan: `a_conflict_no_rule_decides_keeps_every_member_under_one_open_marker` |
| 6.5 after a close, a reopen and a tick the upkeep has counted since its cursor, opened a marker over two live replacements; a repeat answers its first answer | PART. PASSED: the count since the cursor and the repeat, `after_a_close_a_reopen_and_a_tick_the_upkeep_has_counted_the_claims_and_sources_since_its_cursor_and_a_repeated_act_answers_its_first_answer`. NOT PASSED: the marker, MC-1 | unit: `a_marker_is_due_for_two_live_replacements_at_one_place_and_never_across_two` |
| 6.6 no strength row for a reader who may not read every edge; no cohort across two worlds, relationships or projects | PASSED | `a_reader_who_may_not_read_every_source_behind_a_strength_row_gets_no_such_row_and_no_cohort_joins_claims_of_two_places` (a sealed source takes the row from a member; a world and a project inside it give two cohorts; a claim of another world is outside the call's place and is not read. Two relationships: the same key rule, the place, shown by no door) |
| 6.7 an erase during a round | NOT PASSED: G49 | none |
| 6.8, first half: a weak, quiet, generated claim of the caller archived and restored, left alone after; a stated claim with the same score untouched; no row deleted | PASSED | `a_weak_quiet_generated_claim_of_the_caller_is_archived_and_restored_and_the_next_pass_leaves_it_alone_and_no_row_is_deleted` |
| 6.8, second half: a verdict by a bought model held on the caller's line before the call | NOT PASSED: G9 | no verb of this build calls a model; `typed-judgments` offers `judge.rungs`, `judge.fit.read`, `judge.fit.run` and no typed decision (its own need G1): no verb of it was called |
| 6.9, the key: false by default, changed by the Owner only, the change in the list of changes | PASSED | `the_key_that_lets_a_settlement_lift_a_restriction_is_false_and_is_changed_by_the_owner_only_and_the_change_stands_in_the_list_of_changes` (a member who may set a normal key of the pack is refused `setting.risky_needs_owner` on this one) |
| 6.9, no settlement lifts a restriction while the key is false | NOT PASSED: G49 (and G99: no claim is known to restrict access) | plan: `no_plan_lifts_a_restriction_while_the_key_is_false`, property `no_round_closes_a_persons_head_or_lifts_a_restriction` |

The four every pack owes:
- Installed and used with no step by hand: `installed_and_used_with_no_step_by_hand` (the install and one tick; the
  job fires once, applied, with no ask and no Grant by hand).
- Close, reopen and tick with the same result once: the door of 6.5 (one firing after the reopen, the counts of the
  claims and sources written before the close; the next run counts nothing new).
- A second reader who must not see: `a_second_reader_who_must_not_see_is_given_no_strength_row_and_no_cohort` (with the
  power at another world she is given nothing; at the same place without the power she is refused
  `grant.missing_power`), and the sealed source of 6.6.
- An erase with the body switched off: `an_erase_of_a_source_takes_the_strength_row_and_the_mark_of_a_restore_with_the_body_switched_off`.

One more door: `the_declared_undo_of_a_restore_takes_the_restored_claim_back_to_the_archive` (the undo the declaration
names for a restore is Memory's archive; the pack's own archive refuses a claim in its fresh quiet window).

## The old lines (old paths relative to the old repository at commit fc850abbb26)
| New | Lines | Old it stands for | Old lines |
|---|---|---|---|
| `lanes` | 292 | `dreamer_consolidation/routing.rs`, `conflict.rs` 345-439 and 570-589, `judge_context.rs` | 416 |
| `strength` | 259 | `dreamer_consolidation/strength.rs` (pure parts), `oneiron-dreamer/src/strength_scoring.rs` | 524 |
| `cohort` | 191 | `memory/claim_cluster.rs` | 325 |
| `evidence` | 105 | `dreamer_consolidation/conflict.rs` 26-300 | 275 |
| `demotion` | 84 | `claim/demotion.rs` 43-248 | 206 |
| `quote` | 116 | `dreamer_consolidation/executor/extraction/quote_binding.rs` | 152 |
| `preference` | 112 | `settle/preference_pair.rs`, `claim/observed_preference.rs` 15-112 and 213-251 | 232 |
| `heads` | 103 | `resources/prior.rs` 151-260, `resources/restated.rs` 1-101 | 211 |
| `retry_close` | 84 | `dreamer_promotion/resolved_outputs.rs` 155-285 | 131 |
| `selection` | 72 | `dreamer_consolidation/selection.rs` | 197 |
| `trust` | 78 | parts of `provenance.rs`, `claim_lineage.rs`, `conflict.rs`, `dreamer_promotion.rs` | about 60 |
| `plan` | 256 | `dreamer_consolidation/assembly.rs` (the order of the lanes in one round) | 303 |
| `body`, `declaration`, `forms`, `lib` | 1,341 | REWRITE `dreamer_consolidation/mod.rs` and `setting_keys.rs` (344); the spine of `strength.rs` (the archive and restore, 185); the DROPPED wake (`partition.rs`, `redirty.rs`, `wake_plan.rs` and its folder, `running_buckets.rs`: 3,737), whose invariant is the job's cursor | 4,266 |
| total | 3,093 | | about 7,300 |
`PORTED.md` names every rule each pure module keeps and what it does not keep. The old settle, revert, verdict,
parallel and writer rows (the brief's section 3) wait with G49, G130 and G9: no line of this build stands for them.

## What stays after an erase, and why
- `consolidate.strength`: written from its claim and every source it counted (Memory's `put_table_row` with that
  lineage): an erase of the claim or of any source takes it, and only a reader of all of them is given it.
- `consolidate.restored`: keyed under its claim's key and declared to go with `memory.claim`: it goes with the claim.
- `consolidate.conflict.open` (and `.resolved` once answered): claims in Memory's claim table, written from their
  members: an erase of a member takes the marker.
- `consolidate.cursor` STAYS: a moment and two totals of the place it counted. While one pass covers more than 4,096
  claims it also holds the stored key of the last claim the run counted (an id: a subject's id and a claim's id, no
  word) until the pass ends at a later run; see `OWN READING` in the hand-in.
- `consolidate.round`: no row is written before G49.
The door of the erase asserts first that the claim's key stands in the two tables, then switches the body off, erases
the source and finds the key in no table of the pack.

## What is NOT done, and why
- The write of a round (`consolidate.settle`), the settlement of a marker, the demotion: G49. The revert: G130. A
  verdict by a model and the hold of its money on the caller's line: G9 (`typed-judgments` is not it: lead line L1).
- Cohorts by likeness: no read of the contract gives a claim's vector (G201 is the nearest-rows need); every cohort is
  by exact key, `CohortBy::Likeness` is never answered.
- The single-valued predicates (MC-2), the claims that restrict access (G99, `CHOICE[CONS-RESTRICTS]`), the scales of
  the strength score (`CHOICE[CONS-SCALES]`: the old shipped file was not in the old tree as read), sittings and speakers
  (counted as distinct proved writers of the sources until `talk` names a turn's sitting and speaker: `NAMES[talk]`).
- The fill of `experiment.target` (the brief's section 2, "a claim's value written by tournament"): not in this build's
  list; its run writes a claim's value, a derived item of Memory's (G49).
- The upkeep hears nothing yet (G2): it runs at its cadence and reads by written time.
- A candidate's trust: the class of the speaker the caller names, never above the label of the record it was read
  from (property `a_candidates_trust_is_never_above_its_records_label_or_its_speakers_class`). A candidate read from a
  document (no record, no label) is bounded by its speaker's class alone until the core's read of a row's trust (G131).
- Declared for the verbs that wait and read by no code of this build (published names others build against):
  the keys `consolidate.cohort.floor` (cohorts by likeness), `consolidate.stance.oppose`,
  `consolidate.observed.min_observations` and `consolidate.observed.min_sessions` (the verdict and the preference lane
  of a round); the five receipt words (a round's items); the refusal words `consolidate.source_moved` and
  `consolidate.quote_not_found` (a round names them per item) and `consolidate.changed_since` (the demotion).

## Names other packs lean on
The whole list is the `NAMES.md` the lead published (names commit a23c8ce6d), with two changes of this build: one kind
more, `consolidate.restored` (the pack's own), and the undo of `consolidate.restore` is `memory.archive`. Above all:
`consolidate.settle` takes `SettleAsked { candidates: Vec<Candidate> }`, the `Candidate` of `extract.candidates` field
for field (the unit test `the_candidate_reads_the_bytes_of_the_extractors_candidate` compares the bytes), all inside the
call's place, and answers `Settled { round, items }`, each candidate alone; today it answers `consolidate.not_built` and
changes nothing, so a caller may call again later. The kind another pack hears for a conflict: `consolidate.conflict.open`.

## Seconds
Measured Sun 6 Dec on the builders' machine at a load average of 90 to 98 on 32 threads (other builders at work):
`cargo check -p pack-memory-consolidation` after a touch of `src/lib.rs`, three times: 3.1, 9.0 and 9.1 s (median 9.0 s;
the pure modules alone measured 0.33 s on a quieter machine, `PORTED.md`). `test_change.py` after a one-line edit: 7.5
to 8.3 s at a load of 13 to 22 (build 5.5 s, run 2.5 s). The first `test_change.py` after the merge of `rebuild`, which
built the core again, took 129.9 s. `tools/crate_seconds.sh` was not run: it checks the whole workspace once, which the
load of the machine made too slow for this run's minutes.
