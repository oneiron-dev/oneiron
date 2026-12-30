# pack-memory-consolidation: notes of the first build and its first mend run (pack `consolidate`)

## Five-Loss Guard List (break-to-prove)

- **read/write beyond grant**: Health does not count a claim's strength once a source is no longer shown, even if the claim remains visible. Guard: `tests/memory_consolidation/main.rs::health::consolidate_health_matches_archived_sealed_and_cross_place_visibility_after_optimization`. Break: in `src/body.rs`, `health_rows`, `self.every_source_shown(view, core, claim)` becomes `true`.

## Five-Loss Guard List

- **read/write beyond grant**: A tainted round sends no more derivations to Memory than the Owner's fanout limit allows. Guard: `tests/memory_consolidation/main.rs::settle::settlement_enforces_fanout_tainted_width_cap_per_round`. Break: in `src/settlement.rs`, `execute`, `request.items.len() >= plan.width as usize` becomes `request.items.len() > plan.width as usize`.
- **read/write beyond grant**: An observed preference about a live Owner cannot land below the Owner's minimum counts of turns and sessions. Guard: `tests/memory_consolidation/main.rs::settle::settlement_holds_observed_preference_below_bar_and_lands_above_bar`. Break: in `src/settlement.rs`, `below_bar`, `owners.contains(&subject.0)` becomes `false`.

## F36 update

The entries below record the earlier build. Settlement now calls `memory.derive_batch` under
`memory.write`; the round and its source lineage are part of that same commit. `memory.revert_claim`
undoes a replacement's close without restating the first author's words. `memory.archive_claim_checked`
checks the whole claim table and pending replacement calls, not just the local view. Predicate lists
(single-valued, normalized text, access restricting) default to empty. A conflict needs an explicit
answer; no model verdict is invented. See `tests/memory_consolidation/settle.rs`.

## The three numbers (on the builders' machine, shared with other builders)
- Lines of Rust: 3,216 of code (`src/` without its test modules) and 2,355 of tests (1,266 in the test modules of
  `src/`, 1,089 in the one test binary `tests/memory_consolidation/`: `main.rs`, `settle.rs`, `markers.rs`). The first mend run of Sun 6 Dec added 4 lines of
  code (net) and 595 of tests; the second added 62 of code (net: `heads` went, 103 lines; `paging` came, 38) and 190
  of tests; the third added 39 of code (net) and 121 of tests. The old lines this build stands for: the table below.
- `cargo check -p pack-memory-consolidation` after a one-line edit: see "Seconds" at the end of this page.
- `python3 -I tools/test_change.py pack-memory-consolidation` after a one-line edit: 19.7 to 22.3 s at a load of 12
  to 46 (88 tests then). After the third mend run: 92 tests (69 of the pure parts and the declaration, 23 doors
  through the base host), the doors' binary in 31.7 s two at a time at a load of 29 to 63 (the door of a pass over
  4,097 claims takes about 7 s of it); that run's build, the first after a merge of the core, 236 s.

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
| 6.1 support, single-valued replacement, one source counted once | NOT PASSED: G49 (and MC-2 for "single-valued") | plan: `a_candidate_equal_to_the_head_adds_one_evidence_edge_and_the_head_keeps_its_author_and_value`, `a_single_valued_head_is_replaced_only_by_a_source_trusted_at_least_as_much`, property `the_same_source_handed_in_twice_counts_once`; the old rules ported back: `a_candidate_equal_to_one_of_two_competing_heads_adds_no_evidence_and_both_heads_stand_under_one_marker`, `only_a_predicate_whose_rule_folds_its_text_compares_folded_values`, `a_candidate_that_restates_an_unvetted_head_is_already_said_and_writes_nothing`, `evidence_from_a_tool_or_an_import_is_held_and_never_makes_a_new_claim_or_supports_a_head` |
| 6.2 quote not at its span or source not shown is refused and named; a person's head is not closed | NOT PASSED: G49 | plan: `the_quote_is_at_its_span_only_inside_the_passage_and_exactly_once`, `a_head_a_person_stated_is_not_closed_and_the_replacement_waits_as_proposed`, properties `no_round_closes_a_persons_head_or_lifts_a_restriction`, `a_refused_candidate_is_named_and_changes_nothing_for_the_others`; the door `installed_and_used_with_no_step_by_hand` shows the round read and planned (one item for one candidate) and refused whole with `consolidate.not_one_place` for a candidate of another place; doors of settle's intake through the real reader: `a_candidate_whose_text_row_or_place_is_not_the_rounds_one_place_is_refused_by_name_and_the_other_is_planned`, `a_candidate_whose_text_row_is_unpinned_or_whose_cited_span_or_witness_does_not_hold_is_refused_by_name_alone` |
| 6.3 revert of one item of three | NOT PASSED: G130 (and G49: no round is written) | none |
| 6.4 a conflict with no answer keeps its members and an open marker; a settlement appends; a revert reopens | NOT PASSED: G49 (the append), G130 (the revert), G9 (a verdict) | plan: `a_conflict_no_rule_decides_keeps_every_member_under_one_open_marker`; the open-marker read (not this sentence): `a_marker_one_of_whose_two_members_is_replaced_is_no_longer_open_on_the_page_or_in_the_count` |
| 6.5 after a close, a reopen and a tick the upkeep has counted since its cursor, opened a marker over two live replacements; a repeat answers its first answer | PART. PASSED: the count since the job's cursor and the repeat, `after_a_close_a_reopen_and_a_tick_the_upkeep_has_counted_the_claims_and_sources_since_its_cursor_and_a_repeated_act_answers_its_first_answer` (the entry that hears, `consolidate.upkeep.heard`, and the cadence share the job's one cursor: the door asserts that the entry ran and applied, the strength rows of both claims and their sources, the next run counting nothing, and the counts by a manual full pass, two claims and three sources; a manual act reads and moves no cursor: the job's row stands as its run left it); a pass's fixed, exclusive cutoff, unit `the_window_of_a_pass_ends_at_its_fixed_cutoff_and_the_next_passes_window_begins_there` (the window only); a pass of more than one run's claims, the claim its cursor goes on after still proposed, keeps its place and ends at the next run, `a_full_run_whose_last_claim_is_still_proposed_keeps_its_place_and_the_next_run_reaches_the_later_claims` (4,097 claims of a pack of the test's own). PASSED for the marker BY THE JOB: `the_scheduled_job_opens_the_marker_over_two_live_replacements_of_one_claim_at_one_place_and_owes_none` (a pack of the test's own makes two live replacements of one claim by Memory's `supersede_own_claim` and `accept_claim`; the job writes the marker as an agent's inference under the id the Gate proves for it, since the door keeps a body's class unless it claims a person; the page shows one marker over both members; neither the Owner's upkeep nor the next run opens a second; nothing is owed); one open marker per replaced claim and place, `a_third_live_replacement_at_the_place_of_an_open_marker_joins_it_and_opens_no_second_marker_beside_it` (a third live replacement at the place of an open marker joins it: Memory's replace of the pack's own claim puts the marker over all three in the same batch, so the page shows one marker; a marker whose members the act is not shown whole is neither widened nor doubled) | unit: `a_marker_is_due_for_two_live_replacements_at_one_place_and_never_across_two` (grouped by place first) |
| 6.6 no strength row for a reader who may not read every edge; no cohort across two worlds, relationships or projects | PART. PASSED: the strength row and the counts, `a_reader_who_may_not_read_every_source_behind_a_strength_row_gets_no_such_row_and_no_cohort_joins_claims_of_two_places` (a sealed source) and `a_live_claim_whose_source_is_archived_now_has_no_strength_row_on_the_page_and_none_in_the_count` (the claim still shown, a source archived since the row was written: no row on the page, none in `consolidate.health`) and `a_member_who_does_not_reach_the_place_of_a_claims_source_is_given_neither_the_claim_nor_its_strength_row` (a source at a sibling project: the core withholds the claim itself); worlds and projects, the same first door (a world and a project inside it), `equal_claims_at_two_sibling_projects_under_one_read_are_two_cohorts_each_of_one_project` (two sibling projects, the memberships asserted), `claims_of_one_root_at_one_place_with_two_values_are_one_cohort_whose_id_is_bound_to_its_members` (the old partition) and `a_second_reader_who_must_not_see_is_given_no_strength_row_and_no_cohort` (another world). NOT PASSED: two relationship places, for want of a helper of the proofs' host that starts a relationship place (a line for the lead); the place is part of the cohort's key, the same rule | |
| 6.7 an erase during a round | NOT PASSED: G49 | none |
| 6.8, first half: a weak, quiet, generated claim of the caller archived and restored, left alone after; a stated claim with the same score untouched; no row deleted | NOT PASSED: MC-3. The body reads through its caller's view and cannot prove that no replacement or conflict waits where the caller is not shown it (the old fence asked the store), so past every fence of the pack `consolidate.archive` answers `consolidate.not_built` and archives nothing, for every caller. What stands, under the policy a vault ships with (the agent a steward by role, no power by name, no row of Check-in by hand): `under_the_policy_a_vault_ships_with_the_stewards_archive_is_refused_past_every_fence_until_mc3_and_as_pending_with_a_replacement_it_is_shown` (exact asks, receipts' ends, the archive mark), `a_replacement_proposed_while_the_archives_ask_is_open_refuses_the_archive_and_no_nested_archive_is_started_until_mc3`, `a_restored_claim_is_quiet_again_at_restore_plus_quiet_not_twice_that_and_an_archive_past_every_fence_is_refused_until_mc3` (one deadline; unit `the_one_deadline_of_quiet_is_the_later_of_activity_plus_quiet_and_a_restores_window`), `a_weak_quiet_generated_claim_of_the_caller_passes_every_fence_and_is_restored_and_the_next_pass_leaves_it_alone_and_no_row_is_deleted` (the data example: offered, the stated claim with the same score not offered and refused, the restore, the next pass, no row deleted; Memory's own archive takes the claim away), `a_manual_upkeep_that_is_not_shown_a_restored_claim_leaves_the_mark_of_its_restore` | |
| 6.8, second half: a verdict by a bought model held on the caller's line before the call | NOT PASSED: G9 | no verb of this build calls a model; `typed-judgments` offers `judge.rungs`, `judge.fit.read`, `judge.fit.run` and no typed decision (its own need G1): no verb of it was called |
| 6.9, the key: false by default, changed by the Owner only, the change in the list of changes | PASSED | `the_key_that_lets_a_settlement_lift_a_restriction_is_false_and_is_changed_by_the_owner_only_and_the_change_stands_in_the_list_of_changes` (a member who may set a normal key of the pack is refused `setting.risky_needs_owner` on this one) |
| 6.9, no settlement lifts a restriction while the key is false | NOT PASSED: G49 (and G99: no claim is known to restrict access) | plan: `no_plan_lifts_a_restriction_while_the_key_is_false`, property `no_round_closes_a_persons_head_or_lifts_a_restriction` |

The four every pack owes:
- Installed and used with no step by hand: `installed_and_used_with_no_step_by_hand` (the install and one tick; the
  job fires once, applied, with no ask and no Grant by hand).
- Close, reopen and tick with the same result once: the door of 6.5 (one firing of the cadence and the entry that
  hears after the reopen, the strength rows of the claims and sources written before the close; the next run counts
  nothing new).
- A second reader who must not see: `a_second_reader_who_must_not_see_is_given_no_strength_row_and_no_cohort` (with the
  power at another world she is given nothing; at the same place without the power she is refused
  `grant.missing_power`), and the sealed source of 6.6.
- An erase with the body switched off: `an_erase_of_a_source_takes_the_strength_row_and_the_mark_of_a_restore_with_the_body_switched_off`.

One more door: `a_restore_names_no_undo_until_mc3_and_the_restored_claim_stands_shown` (the declaration names no
undo for a restore; the restored claim is shown and the pack's own archive refuses it).

A departure from the brief (line 28 of the second reading, line 3 of the third): the brief names `consolidate.archive`
as the undo of a restore; until MC-3 a restore names NO undo (`Undo::Unstated`, which holds on silence). The pack's
archive refuses every caller until MC-3, and Memory's `memory.archive` checks no pending replacement, so naming it would
let a restore be taken back while a replacement waits and hide the head. When MC-3 lands, the undo is the pack's
archive.

The restore commits Memory's restore as an inner act of its own and then writes its mark in the outer batch (line 27
of the second reading): when the outer batch is refused after the inner act is applied, the outer act runs again,
finds its inner act done and writes the mark then; a refusal of the outer act that does not run it again leaves the
claim restored with no fresh quiet window. One commit needs Memory's restore of a claim of the core's kind as a move
the body joins to its own batch (need MC-4).

## The old rules: ported back, and the departures kept (port lines 19 to 26 of the second reading)
Ported back as they were (old file and lines in `PORTED.md`, "Ported back by the second mend run"): an exact
restatement only beside ONE head and folding only for a predicate whose rule says so (19); an unvetted generated head
restated is already said, FIX 12043, and a tool's or an import's evidence waits for a person at every lane (21); a
marker open only while two members stand, FIX 3079 (23); the cohort is the old partition, its id bound to its
members (26). The departures kept, one line each (why it is better, what the old rule cost):
- 19, the topic: the candidate's value is text until `claim-extraction` and this pack freeze the value form, so no map
  field names a topic; with no topic two values of one identity conflict where the old split them by topic. It is the
  stricter side (a marker, never a replacement across topics; no predicate is single-valued until MC-2); the old cost
  of a topic read from a caller-made map: a caller chose the identity a candidate conflicts in.
- 20, the passage: an evidence edge of Memory names a source ROW, so the plan counts and dedups by row; two passages of
  one row are one source (the old counted each (source, content) pair as independent: one turn quoted twice met a
  floor of two). The trust of the duplicates is met over every candidate of the group, as the old meet. What it costs:
  a derived item does not say which passage carried it until G49's item form can hold it.
- 22, the verdict: NEEDS THE CORE (G9). No verdict is read, so no missing or partial answer is ever taken for one: the
  set stays one open marker, which is the old reducer's own answer to an abstention; arbitration waits with G9.
- 24, the strength signals: the variety counts distinct proved writers of the sources and the activity is the latest
  stamp of the claim or a source; a turn's sitting and speaker are `talk`'s fields (NAMES[talk]) and no read gives
  the moment an evidence edge arrived. It costs a variety that may count one agent for many speakers (lower strength:
  the archive, shut until MC-3, is the side it errs to) and an activity an update may move (a claim stays live longer).
- 25, parallel children: no child runs (a child is an agent's run: G9), so the plan's width is the Settings' value for
  the round and FIX 7019 (serial width from the actual slices, the full read set pinned) is ported when children run;
  nothing today fans out on it.

Pure modules that no verb reaches yet (line 39 of the second reading): `retry_close` (the close of a retried answer,
G9), `preference` (an observed preference's bar and FIX 3079's pair rule; the open-marker read keeps FIX 3079's
standing rule live), `selection` (a round's choice of candidates, G49), `strength::record_verified_sources` and
`cohort::group_claims_into_cohorts` (likeness, G201), `demotion` (G130). Their tests prove the ported rules on values;
none is counted as a sentence of the gate. `heads` is removed: its live rules stand in the plan.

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
| `retry_close` | 84 | `dreamer_promotion/resolved_outputs.rs` 155-285 | 131 |
| `selection` | 72 | `dreamer_consolidation/selection.rs` | 197 |
| `trust` | 78 | parts of `provenance.rs`, `claim_lineage.rs`, `conflict.rs`, `dreamer_promotion.rs` | about 60 |
| `plan` | 287 | `dreamer_consolidation/assembly.rs` (the order of the lanes in one round); since the second mend run also `resources/prior.rs` 178-201, `resources/restated.rs` 1-101 (FIX 12043), `routing.rs` 43-65, `dreamer_promotion/admission.rs` 27-53 | 303 + 211 |
| `paging` | 38 | none: the windowed read of both pages and the count (line 15 of the second reading) | 0 |
| `body`, `declaration`, `forms`, `lib` | 1,359 | REWRITE `dreamer_consolidation/mod.rs` and `setting_keys.rs` (344); the spine of `strength.rs` (the archive and restore, 185); the DROPPED wake (`partition.rs`, `redirty.rs`, `wake_plan.rs` and its folder, `running_buckets.rs`: 3,737), whose invariant is the job's cursor | 4,266 |
| total | 3,111 | | about 7,300 |
`PORTED.md` names every rule each pure module keeps and what it does not keep. The old settle, revert, verdict,
parallel and writer rows (the brief's section 3) wait with G49, G130 and G9: no line of this build stands for them.

## What stays after an erase, and why
- `consolidate.strength`: written from its claim and every source it counted (Memory's `put_table_row` with that
  lineage): an erase of the claim or of any source takes it, and only a reader of all of them is given it.
- `consolidate.restored`: keyed under its claim's key and declared to go with `memory.claim`: it goes with the claim.
- `consolidate.conflict.open` (and `.resolved` once answered): claims in Memory's claim table, written from their
  members: an erase of a member takes the marker.
- `consolidate.cursor` STAYS: the job's one row (a manual act writes none): a moment, two totals, the count and the word
  of the writes Memory refused in its last run, the count of markers owed. While a pass is under way (more than 4,096
  claims, or a refused write) it also holds the pass's cutoff moment and the stored key of the last claim the run took
  in (an id: a subject's id and a claim's id, no word) until the pass ends at a later run.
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
- The upkeep hears claims by a second, core-only entry, `consolidate.upkeep.heard` (G2's hearing job takes no cadence
  on the same entry): both entries run the one pass on the job's one cursor, which reads by written time.
- A candidate's trust: the class of the speaker the caller names, never above the label of ANY record it cites: the
  pinned source, the text row and each cited row (property
  `a_candidates_trust_is_never_above_the_label_of_any_record_it_cites_or_its_speakers_class`). A cited row that is a
  document (no record, no label) bounds nothing until the core's read of a row's trust (G131).
- A round is at ONE place, the call's: a candidate that names another, or whose text row or a cited row stands at
  another place than the one it names, is refused by name (`NotOnePlace`) and changes nothing for the others
  (`a_candidate_whose_text_row_or_place_is_not_the_rounds_one_place_is_refused_by_name_and_the_other_is_planned`).
- The archive (MC-3), the restore and its mark in one commit (MC-4): see the gate above. A write Memory refuses in the
  upkeep stops the job's cursor before the subject of the first such claim and is told (`refused`, `refused_word`) in
  the run's answer, the cursor row and `consolidate.health`; a subject with more claims than one read takes (65,536) is
  told the same way and stops the cursor before its first claim (unit
  `a_run_stops_before_the_first_claim_of_the_subject_it_could_not_finish`; a door would need 65,537 claims). A strength
  row is written only for a head (believed and approved): Memory builds nothing on a proposed claim. A cursor whose
  claim Memory will not name as a source keeps its place, written plain, while the claim stands, and is cleared only
  when the claim is gone; the refusal is counted. `markers_owed` stays in the stored and answered forms and is zero
  since the job opens its markers.
- Declared for the verbs that wait and read by no code of this build (published names others build against):
  the keys `consolidate.cohort.floor` (cohorts by likeness), `consolidate.stance.oppose`,
  `consolidate.observed.min_observations` and `consolidate.observed.min_sessions` (the verdict and the preference lane
  of a round); the five receipt words (a round's items); the refusal words `consolidate.source_moved` and
  `consolidate.quote_not_found` (a round names them per item) and `consolidate.changed_since` (the demotion).

## Names other packs lean on
The whole list is the `NAMES.md` the lead published (names commit a23c8ce6d), with two changes of this build: one kind
more, `consolidate.restored` (the pack's own), and `consolidate.restore` names no undo until MC-3. Above all:
`consolidate.settle` takes `SettleAsked { candidates: Vec<Candidate> }`, the `Candidate` of `extract.candidates`
(written once, in `forms-claim-extraction`), all inside the
call's place, and answers `Settled { round, items }`, each candidate alone; today it answers `consolidate.not_built` and
changes nothing, so a caller may call again later. The kind another pack hears for a conflict: `consolidate.conflict.open`.
Changed by the mend run of Sun 6 Dec: every candidate of a round names the call's place itself (one place, not a place
inside it), `RefusedWhy::NotOnePlace` is appended, `UpkeepRun` and `Health` gain three trailing fields (`refused`,
`refused_word`, `markers_owed`; `upkeep_refused`, `upkeep_refused_word`, `markers_owed`), and `consolidate.archive`
answers `consolidate.not_built` past every fence until MC-3.

## Seconds
The second mend run, Sun 6 Dec 10:15 at a load of 14 to 38: `cargo check -p pack-memory-consolidation` after a touch
of `plan.rs`, `body.rs`, `paging.rs`: 4.6, 0.4, 0.4 s. `test_change.py`: build 5.8 to 8.0 s, run 13.9 to 14.2 s.
The mend run, Sun 6 Dec 09:29 at a load of 7 to 13: `cargo check -p pack-memory-consolidation` after a touch of
`src/lib.rs`, three times: 4.9, 0.5, 0.5 s. `test_change.py`: build 1.7 to 4.3 s, run 9 to 11 s.
The first build, measured Sun 6 Dec on the builders' machine at a load average of 90 to 98 on 32 threads (other builders at work):
`cargo check -p pack-memory-consolidation` after a touch of `src/lib.rs`, three times: 3.1, 9.0 and 9.1 s (median 9.0 s;
the pure modules alone measured 0.33 s on a quieter machine, `PORTED.md`). `test_change.py` after a one-line edit: 7.5
to 8.3 s at a load of 13 to 22 (build 5.5 s, run 2.5 s). The first `test_change.py` after the merge of `rebuild`, which
built the core again, took 129.9 s. `tools/crate_seconds.sh` was not run: it checks the whole workspace once, which the
load of the machine made too slow for this run's minutes.
