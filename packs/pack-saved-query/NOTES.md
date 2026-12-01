# pack-saved-query: notes (the first build, and the two mend runs after the second readings)

Three numbers (on the builders' machine, shared; `tools/crate_seconds.sh pack-saved-query` and `tools/check_budget.py`):
- lines of Rust: 1,689 of code, 1,069 of tests (2,758 in the crate), for the brief's 6,116 old lines (of which 596
  are dropped);
- `cargo check -p pack-saved-query` after a one-line edit: 0.36 s (at a load of about 59; three runs before this
  mend run: 0.34 s, 0.38 s, 0.41 s); its tests: 3.23 s (build and run; before: 5.68 s, 3.27 s, 5.71 s);
- outside crate: `serde_json` (the workspace's version; the old filter reader used it to read the filter's JSON).

## The kind others hear: `savedquery.change` (crm hears it; CHOICE[SQ-1])

- Kind `savedquery.change`, `Shape::Table` in table `savedquery.change`, `ReaderRule::ReadersOfSources` (sources: the
  query's entity row, the entity's row and the claim and edge rows that decided it; "left" with the cause "scope"
  names the query and the entity), TRAVELS. An erase of the query, of the entity or of one of those evidence rows
  takes it (lineage); an archive of the query deletes it.
- A standing "entered" may be written AGAIN IN PLACE (same key, same id, the same form) when the pair's evidence rows
  were replaced and it stays a member: a hearer hears the same id again and keeps its one row.
- Key bytes: `<query id, 33 stored bytes><entity id, 33 stored bytes>/<epoch, u64 big-endian>`.
- Stored by name (`Draft::in_form`, read with `Row::read_in_form`):
  `Change { id: Id, query: Id, entity: Id, epoch: u64, transition: Transition, cause: Cause, version: u64, detected_at: u64 }`
  - `id = Id::of(Purpose "savedquery.change", [query.to_stored(), entity.to_stored(), epoch.to_be_bytes()])`: the same
    change delivered twice is ONE row by this id. Key your own row by it.
  - `epoch`: 1, 2, ... for each (query, entity); a re-entry after `Left` is a NEW epoch. The next epoch is read from the
    change rows (which travel), so a machine that takes the sweep over goes on from the sequence the others hold.
  - `transition`: `Transition { Entered, Left }`; `cause`: `Cause { Data, Scope, Definition }` (the entity's evidence
    moved; the reader's reach moved; the query's definition moved).
  - `version`: the query's version it was worked out at; `detected_at`: the act's moment in milliseconds.
- The membership of (query, entity) is the transition of its change with the highest epoch.
- FOR A HEARER (`crm`): A DELETED PERSON'S "ENTERED" STANDS TODAY. A person who is deleted (not erased) gets no
  "left" yet (need SQ-N8: no row can carry the readers of the "entered" on). A hearer can tell such a pair: its last
  change is "entered" and NO verdict stands for it (`savedquery.verdicts` holds none for the entity after a sweep),
  and each sweep of the owner's counts it in `undecided`. An erase of the person takes the "entered" itself.

Every other name with its form: `NAMES.md` of the job (published by the lead); the forms are in `src/forms.rs`.

## The verdict's carrier, and why (the lead's line)

A verdict is a row of a plain table of the pack's own, `savedquery.verdict`, read by `ReaderRule::ReadersOfSources`,
written with `put_table_row(.., &[query key, entity key, the claim and edge rows of its evidence])`. Verdict, change and watch are rows of plain tables with a
reader rule, not `Shape::Record` as the brief's section 2 writes: the lead let the builder choose, and the choice
stands (they go through Memory's move and carry lineage, so the reader rule and an erase reach them).

The key of a verdict is `<query id><entity id>/<evidence fingerprint>`: the three the brief names. The fingerprint
holds the definition's version and owner, the query's place, the entity with its place and level, the evidence the
definition reads, and the key and level of every claim and edge row it was read from. The verdict in
force for a pair is the one at the key of the evidence as it stands now. Found: it is kept, nothing is written,
nothing is judged. Not found: it is worked out and written as a NEW row, and the pair's older verdicts are deleted in
the same batch (they are remade from evidence). No clock, no count and no order of arrival decides which is current,
and no derived row is written again in place. A verdict also carries `settled_version` (see the cause, below). Sentence 7 asks that a reader who may not read the evidence
sees no verdict: the reader rule gives the row only to a reader of every source. Sentence 8 asks that an erase of an
evidence row takes its verdict: an erase takes a row that names the erased row as a source. An Entity or a Claim would
put the verdict among the beliefs of Memory, searchable and indexed, which a derived, remade answer is not.

CHOICE[SQ-2] is built: `KindDecl::stays_on_one_machine(reason)` is in the contract. The verdict stays on the machine
that worked it out; the change travels.

## The gate (the brief's section 6)

| # | sentence | result | test |
|---|---|---|---|
| 1 | hard filter over ten people; a second evaluate writes and judges nothing | PASSED for evidence that is an entity's own field and for a claim. An edge: the term reads the edges the view gives, proved only for "no edge" (nothing puts an edge through the Gate: SQ-N2) | `s1_a_hard_filter_over_ten_people_...`; `s1_for_a_claim_the_people_whose_claim_matches_have_a_yes_...`; `an_edge_term_and_a_task_owner_term_are_decided_from_the_edges_the_view_gives` |
| 2 | `top_k` refused with `savedquery.ranked_operator`, no query written | PASSED | `s2_a_filter_with_top_k_is_refused_...`; property `a_ranked_operator_is_refused_by_name_at_any_depth` |
| 3 | one person's evidence changes: one new verdict, one "entered" with a new epoch; twice to a hearer is one row | PASSED for field evidence, by the sweep the owner calls (the evidence changes twice: left, then entered at epoch 3), and for a claim (the claim is replaced with the core's verb: one new verdict, one "entered", once). The same change twice is one row by its id: no hearer exists yet; proved by the second sweep that writes nothing. The firing: G12 | `s3_one_persons_evidence_changes_and_the_next_sweep_writes_one_new_verdict_...`; `s3_for_a_claim_a_replaced_claim_is_one_new_verdict_and_one_entered_once_by_its_id` |
| 4 | a new version works every verdict out again with the cause "definition"; a stale sweep is refused | PASSED by the sweep the owner calls, also with an evaluate between the put and the sweep; the firing: G12 | `s4_a_new_version_works_every_verdict_out_again_...` |
| 5 | after a close, a reopen and a tick the sweep goes on from its cursor, no epoch twice | NOT PASSED (G12: the firing evaluates nothing). "No epoch a second time" holds for the owner's sweep | `close_reopen_and_tick_give_the_same_result_once` |
| 6 | narrow the owner's reach between two firings: "left" with the cause "scope" | NOT PASSED (G12, SQ-N5). The part that needs neither is PASSED: a person who entered, is moved out of the query's place and is still shown is reported "left" with the cause "scope" by the sweep the owner calls, and the kept verdict goes. A deleted person leaves: NOT PASSED, SQ-N8 (the kept verdict goes and the pair is counted undecided; the "entered" stands) | `s6_part_a_person_who_entered_and_is_moved_out_of_the_querys_place_leaves_with_the_cause_scope`; `s6_part_the_outside_scope_check_follows_the_sweeps_cursor_over_pages_and_reports_one_left_once` (a page of two rows); `a_deleted_person_loses_the_kept_verdict_at_the_next_sweep_and_the_pair_is_counted_undecided` |
| 6 | (the old rule beside it) a query the sweep cannot read as its owner is disabled | NOT PASSED (G12): `QueryState::Disabled` is declared and never written; a firing reads nothing as the owner | none |
| 7 | a second reader who may not see a person's evidence sees no verdict for that person; the owner sees his own | PASSED for field evidence (the person sealed) and for a claim (the claim sealed, the person not) WITH A SWEEP: the second reader's verdicts, changes and health counts hold nothing of the hidden person. PASSED also for evidence sealed AFTER the verdict was kept: a claim replaced by a sealed one of the same value, and a person sealed later with the fact unchanged (a new verdict; the standing "entered" follows) | `s7_a_second_reader_who_may_not_see_...`; `s7_for_a_claim_a_second_reader_who_may_not_see_a_persons_claim_sees_no_verdict_for_that_person`; `s7_a_claim_replaced_by_a_sealed_one_of_the_same_value_leaves_a_reader_of_the_old_claim_no_verdict`; `s7_a_person_sealed_after_the_verdict_was_kept_leaves_a_second_reader_no_verdict_and_no_change` |
| 8 | erase one evidence row: its verdict goes; archive the query: verdicts, changes and sweep go | The erase: PASSED for field evidence and for a claim, AT THE TICK THAT LANDS THE ERASE: the door confirms the erase, ticks one at a time, and at the first tick after which the erased row is gone no stored verdict (for a person: no stored row of the pack) names it. (One tick is not shown to be one commit: the door reads stored rows between ticks.) For a person whose evidence changed once before the erase, no row of the pack and no lineage row holds the person's id afterwards. An erased claim takes the change it decided with the verdict. A claim REPLACED by one of the same value is a new verdict that names the new row: an erase of the new claim takes it and the standing "entered". The archive: PASSED (stored rows counted, no sweep receipt at a later tick) | `s8_an_erase_of_one_evidence_row_takes_its_verdict_at_the_tick_that_lands_the_erase`; `s8_for_a_claim_an_erased_claim_takes_the_verdict_worked_out_from_it_...`; `s8_a_claim_replaced_by_one_of_the_same_value_is_a_new_verdict_and_an_erase_of_the_new_claim_takes_it`; `s8_an_archive_takes_the_querys_verdicts_changes_and_sweep` |
| 9 | money: one evaluation holds one judge call on the owner's line; the rest not reached | the money half NOT PASSED (G9); the other half PASSED ON THE DECLARATION ONLY (a unit test on the declaration's data: no risky key, no guarded effect, one one-way verb; nothing goes through the host) | `s9_a_secret_leaving_data_with_no_copy_...` |

The four every pack owes: `installed_and_used_with_no_step_by_hand_and_the_armed_sweep_fires_as_the_packs_own_act`,
`close_reopen_and_tick_give_the_same_result_once`, `a_second_reader_without_the_power_or_in_another_place_does_not_see_the_query`,
`an_erase_reaches_everything_with_the_body_switched_off`. The watch (its list cut to the call's place): `a_watch_on_one_row_says_it_changed_...`. Pause, resume (each the other's undo), read and health:
`a_pause_stops_evaluation_and_a_resume_undoes_it_...`.

Doors of the mend run: `a_pause_and_a_new_version_sent_from_a_wider_place_leave_the_stored_querys_place_as_it_was`;
`a_pause_a_resume_and_an_archive_that_saw_another_version_are_refused_as_stale_and_an_archive_is_a_new_version`;
`verdicts_and_changes_are_read_in_pages_from_a_cursor_and_a_limit_over_the_ceiling_is_refused`;
`a_filter_text_over_its_setting_is_refused_and_the_setting_lets_it_through`; the properties
`a_comparison_without_a_value_is_refused_and_exists_needs_none` and `a_name_out_of_bounds_is_refused`.

## Rules the mend run settled

- THE PLACE OF A QUERY. Only the first put takes the call's place. A new version, a pause, a resume and an archive
  write the row at its own place, also when the call is sent from a wider one: a rewrite never widens a query's
  reach. A watch that is written again keeps its place the same way. Verdicts and changes sit at the query's place.
- THE VERSION THE OWNER SAW. Pause, resume and archive take `StateArgs { query, seen_version }` and refuse another
  version with `savedquery.stale_version`, as a put does (old `require_expected_version`). A pause and a resume leave
  the version as it is; an archive is a new version (old `archive_saved_query`).
- "LEFT / SCOPE". The sweep's page holds the entities of the query's kind inside its place, of one page of Memory's
  entity table. The outside-scope check is made from the query's OWN verdict and change rows between the page's
  cursors (read a page of the ceiling at a time; no entity outside the query's kind is visited): a pair the page did
  not give is outside. Its kept verdicts go. If its last change is "entered" and its entity is still shown, the sweep
  writes "left" with the cause "scope", sources the query and the entity. If the entity is DELETED or no longer
  shown, the pair is counted undecided and the "entered" stands: Memory takes only a source the act is shown, so no
  row can name the gone entity, and a "left" that names the query alone would be shown to readers the "entered" was
  hidden from (need SQ-N8; the reach narrowed by a Grant is G12 and SQ-N5).
- THE SOURCES OF A CHANGE (the lead's ruling). A change says that its evidence matched, so it names the query, the
  entity and the claim and edge rows that decided it, as its verdict does: a reader who is not shown one of them is
  shown no change by `savedquery.changes` and is not counted by `savedquery.health`, and an erase of one takes the
  change with the verdict (the brief's "erased with: the query or the entity" is widened). After such an erase took
  a pair's LAST change, the pair's next change takes the epoch after the highest one still stored: an erased epoch's
  number and id can be used again (the row a hearer made from the erased change went with the same erase).
- EVIDENCE AS IT STANDS. A kept verdict and a written change are read by the readers their sources had when they
  were written. So the fingerprint holds the key and level of every evidence row and the entity's level: a claim
  replaced by one of the same value, and a row whose level moved, are new evidence, a new verdict that names the rows
  as they stand, and the old verdict goes. When that new verdict keeps the pair a member, the pair's last change, if
  it is "entered", is written again in place with the present sources (a lineage only grows): it is then read only
  by a reader of the earlier and the present evidence. Earlier changes of the pair are history and keep the readers
  they had. If Memory refuses the rewrite (an earlier source the act is no longer shown), the change stays as it is.
- THE CAUSE OF A CHANGE. "scope" as above. Else "definition" when the pair's membership was last settled at another
  version than the query's, "data" when at the same. Settled: the later of the last change's version and the
  `settled_version` of the verdict that stood (a sweep writes the query's version there; an evaluate, which reports
  nothing, carries the older verdict's on). One case is still told as "definition" where "data" is the truth: an
  evaluate writes the verdicts of a new version, a sweep finds no turn for a person and keeps the verdict (a kept
  verdict is not written again), and the person's evidence moves afterwards.
- EVIDENCE THAT IS A CLAIM OR AN EDGE. The claims about the entity that are believed and hold at the act's moment,
  and the edges from it, are read as the act's view gives them, inside the query's place, sorted, and only those
  the definition reads. Every claim and edge row that entered the evidence is a SOURCE of the verdict beside the
  query and the entity: a reader who is not shown one sees no verdict, and an erase of one takes the verdict. A row
  that is withheld looks absent to a body (SQ-N5): a negation over it would pass. A row that is shown and does not
  read counts as hidden, and the term fails closed. `task_owner` is an edge whose relation is `task_owner`.
- A COMPARISON WITH NO VALUE is refused (`savedquery.input_unreadable`); only `exists` goes without one. The old
  reader kept the absent operand as JSON null, which matched no text; read as the empty text it admitted everyone.
- BOUNDS. The old text bound of 512 bytes is the Setting `savedquery.filter.text_max_bytes` (NORMAL, default 512),
  checked at a put; its refusal names the Setting. Above it stand ceilings in code that no Setting lifts, each named
  in its refusal: `TEXT_BYTES_CEILING` (16 KiB for one text), the filter's bytes, depth and terms, and
  `PAGE_ROWS_CEILING` (4,096 rows: a `limit` of 0 asks for it, a larger limit is refused, and the sweep's page
  Setting is cut to it). `savedquery.verdicts` and `savedquery.changes` read a range from their cursor.
  Not cut by a ceiling, because the answer must be whole: the counts of `savedquery.health`, the deletes of an
  archive, the changes of one pair in the epoch rule, and the list of one watcher's watches.
- THE WATCH LIST takes an empty form and leaves out a watch whose row the view no longer gives: a delete keeps what
  was derived, so the watch of a deleted row is still stored (it goes with an erase of the row).
- THE WATCH compares the row's version (`Row::version`), not a clock: a rewrite in the same millisecond is seen. A
  set over a watch that is on keeps what it saw. A clear keeps it too, but a set after a clear watches from the row
  as it stands then: a clear undone by a set does not give the earlier "it changed" back.
- NO RECEIPT WORD is declared. The brief's four (`savedquery.evaluated`, `.entered`, `.left`, `.paused`) left the
  declaration: no body can name the word a done act's receipt ends in. They come back with the contract's
  `Answer::ending_in` (announced, not landed), one line in each body that ends in one.
- THE GRANT THE PACK ASKS (`savedquery.sweep`, against the brief's "none") stands: an armed job's power is in the
  Grant its pack asks. It names no read. The effect `savedquery.judge_call` and the loss "money leaving" are
  declared in the commit that calls the judge (G9).
- THE ARCHIVE deletes the verdicts and changes that the caller's view gives at that moment. A row the caller is not
  shown then, and a change that arrives later from another machine, stay under the archived query until the query
  or the entity is erased. An archived query is never evaluated and takes no new version.

## The table of old lines (paths in the old repository, `S/` = `crates/oneiron/src/saved_query/`)

| piece | mark | old lines | new file, lines |
|---|---|---|---|
| the staged evaluation: `S/evaluator.rs`, `S/evidence.rs`, `S/definition.rs` | PORT | 1,260 | `evidence.rs` 118, the stages and the evidence read in `body/evaluate.rs` (about 120) |
| the filter's grammar: `S/filter.rs`, bounds of `oneiron-store/src/query_memo_codec.rs` | PORT | 368 | `filter.rs` 328 |
| the evidence hash: `S/value_fingerprint.rs` | PORT | 114 | `evidence.rs::fingerprint` (the core's fingerprint over the postcard of sorted pairs). Widened against old `S/evidence.rs::compute_evidence_hash`, which took values only: the keys and levels of the evidence rows and the entity's level are in it, because a kept verdict is read and erased by its lineage, not by a memo table swept by hand |
| the life of a query: `S/lifecycle.rs` | PORT | 269 | `body/query.rs` 149 |
| the epoch rule: `S/membership.rs` | PORT | 475 | `body/evaluate.rs::report` and `follow_evidence` (about 45); the campaign half is `crm`'s |
| the typed decision: `S/decisions.rs` | PORT | 264 | not built (G9): one place marked `NAMES[typed-judgments]` |
| the watch: `S/memory_watch.rs` | PORT | 342 | `body/watch.rs` 55 |
| the declaration and the rows (`S/mod.rs`, `storage.rs`, `tables.rs`, `receipts.rs`, `setting_keys.rs`, `health.rs`, `support.rs`, the campaign surface, the wire and record forms) | REWRITE | 1,168 | `lib.rs` 111, `declaration.rs` 109, `forms.rs` 277, `body/mod.rs` 202 |
| the sweep: `S/sweep.rs`, `oneiron-server/src/saved_query_sweep.rs` | REWRITE | 746 | one armed job, `sweep`, the page and the outside-scope walk in `body/evaluate.rs` (about 80) |
| the repair after a pack moved: `S/pack_drift.rs` | DROP (CHOICE[SQ-3]) | 525 | none |
| the erase of kept verdicts: `S/memo_lifetime.rs`, `store/query_memo_lifetime.rs` | DROP | 71 | none: lineage erases a verdict with its sources (s8) |

Rules kept and where: ranked operators refused by name (old lines 22 to 35) and a claim predicate spelt as one; the
hand-written reader; a term no admitted row witnesses is undecided when a row it reads is hidden; `not_eq` is "no live
value equals" (a property found a double negation in the first port; fixed); the text bound of 512 bytes; the canonical
lower hex of an entity's id, another spelling refused; the version the owner saw on every change of a query; the dependency set derived from the filter and the matcher; scope
first and never kept; a hidden dependency fails closed before a kept verdict; the judge reached only from the filter's
yes; the epoch read from the change rows; a re-entry is a new epoch; an archived query takes no new version; no count
refuses a watch (FIX 8186). New: ceilings in code on the filter's bytes (64 KiB), depth (32) and terms (1,024).

## What stays after an erase

Of an erased person or query: no row of the pack's (`an_erase_reaches_everything_with_the_body_switched_off` scans every
stored row for the ids and the query's words), and no lineage row, also not the one a replaced verdict left behind
(`s8_an_erase_of_one_evidence_row_...` changes the evidence once before the erase). Of an erased claim: no verdict and no
change that it decided. The core's own rows keep the ids (receipts, kept calls, measurements, marks; proofs-host
NOTES ph-15). A write's kept answer holds ids, counts, versions, states and moments, never words.

What stays WITHOUT an erase: every verdict that is replaced (changed evidence, a new version) is taken out with a bare
`Batch::delete`, and its lineage row stays: the ids of the query, the entity and the evidence rows, no words. One row
for each replaced verdict, until an erase of one of its sources takes it. The contract has no move that deletes a row
of a pack's table with its lineage (need SQ-DELETE); the core's delete verb is a person's act and is not called.

## What is NOT done, each with its reason

- The judge (a rubric): G9; `typed-judgments` has published no names. The entity stays undecided. No judge effect is
  declared until its verb can be called.
- Likeness to an example: SQ-N3 (no vector read for a pack). Undecided.
- A door with an edge: nothing puts an edge through the Gate (SQ-N2, the part still open). The "field" term
  (CHOICE[SQ-5]) reads the entity's own facts beside claims and edges.
- The firing as the owner: G12. A firing is the pack's own act; it evaluates nothing and, since the act may not read
  the query row, it cannot arm its next firing: the sweep fires once after a put or a resume. "Disabled" (a query the
  sweep cannot read as its owner) is never set until G12.
- A heard change making the sweep due at once: G112 (the clock alone).
- "Left" with the cause "scope" for an entity the reader may no longer READ: G12, SQ-N5, and an open question: with
  `ReadersOfSources` on a change, a narrowed reader cannot see the earlier "entered" either (LEAD.md, SQ-DESIGN). For
  an entity that is still shown and outside the query's place it is built (above).
- A query that names a kind nobody declares is not paused (CHOICE[SQ-3]'s invariant): the contract answers no "is this
  kind declared"; such a query finds no entity.
- `savedquery.watch.timeline`: G28; not declared.
- The archive DELETES verdicts and changes: on two machines a deleted change comes back at the next exchange (the
  rules page: an erase travels, a plain delete does not yet).
- A delete of a verdict or a change is `Batch::delete` of the pack's own row: the contract has no move of Memory's
  that deletes a table row with its lineage, so the lineage row of a deleted verdict stays (ids, no words): SQ-DELETE.
- "Left" for a DELETED person: SQ-N8. The sweep finds the pair, takes the verdict and counts it undecided; the
  "entered" stands and `crm` keeps the membership until the person or the query is erased.
- A change that is NOT the pair's last one keeps the readers it had when it was written, also after its evidence was
  sealed: it is history. Only the standing "entered" follows the evidence.
