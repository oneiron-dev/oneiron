# pack-saved-query: notes of the first build

Three numbers (on the builders' machine, shared, three runs of `tools/crate_seconds.sh pack-saved-query`):
- lines of Rust: 1,441 of code, 531 of tests (1,972 in the crate), for the brief's 6,116 old lines (of which 596 are
  dropped);
- `cargo check -p pack-saved-query` after a one-line edit: 0.34 s, 0.39 s, 0.48 s; its tests: 2.50 s, 2.59 s, 2.66 s;
- outside crate: `serde_json` (the workspace's version; the old filter reader used it to read the filter's JSON).

## The kind others hear: `savedquery.change` (crm hears it; CHOICE[SQ-1])

- Kind `savedquery.change`, `Shape::Table` in table `savedquery.change`, `ReaderRule::ReadersOfSources` (sources: the
  query's entity row and the entity's row), TRAVELS. An erase of the query or of the entity takes it (lineage); an
  archive of the query deletes it.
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

Every other name with its form: `NAMES.md` of the job (published by the lead); the forms are in `src/forms.rs`.

## The verdict's carrier, and why (the lead's line)

A verdict is a row of a plain table of the pack's own, `savedquery.verdict`, read by `ReaderRule::ReadersOfSources`,
written with `put_table_row(.., &[query key, entity key])`. Sentence 7 asks that a reader who may not read the evidence
sees no verdict: the reader rule gives the row only to a reader of every source. Sentence 8 asks that an erase of an
evidence row takes its verdict: an erase takes a row that names the erased row as a source. An Entity or a Claim would
put the verdict among the beliefs of Memory, searchable and indexed, which a derived, remade answer is not.

CHOICE[SQ-2] is built: `KindDecl::stays_on_one_machine(reason)` is in the contract. The verdict stays on the machine
that worked it out; the change travels.

## The gate (the brief's section 6)

| # | sentence | result | test |
|---|---|---|---|
| 1 | hard filter over ten people; a second evaluate writes and judges nothing | PASSED for evidence that is an entity's own field; NOT PASSED for a claim or an edge (SQ-N1, SQ-N2) | `s1_a_hard_filter_over_ten_people_...`; `a_claim_term_fails_closed_until_sq_n1`, `an_edge_exists_term_...`, `a_task_owner_term_...` |
| 2 | `top_k` refused with `savedquery.ranked_operator`, no query written | PASSED | `s2_a_filter_with_top_k_is_refused_...`; property `a_ranked_operator_is_refused_by_name_at_any_depth` |
| 3 | one person's evidence changes: one new verdict, one "entered" with a new epoch; twice to a hearer is one row | NOT PASSED (SQ-N6; the firing: G12). The change's id is asserted in s4's door | none (left out: the core's answer changes from run to run) |
| 4 | a new version works every verdict out again with the cause "definition"; a stale sweep is refused | PASSED by the sweep the owner calls; the firing: G12 | `s4_a_new_version_works_every_verdict_out_again_...` |
| 5 | after a close, a reopen and a tick the sweep goes on from its cursor, no epoch twice | NOT PASSED (G12: the firing evaluates nothing). "No epoch a second time" holds for the owner's sweep | `close_reopen_and_tick_give_the_same_result_once` |
| 6 | narrow the owner's reach between two firings: "left" with the cause "scope" | NOT PASSED (G12, SQ-N5) | none |
| 7 | a second reader who may not see a person's evidence sees no verdict for that person; the owner sees his own | PASSED for field evidence (the person sealed) | `s7_a_second_reader_who_may_not_see_...` |
| 8 | erase one evidence row: its verdict goes; archive the query: verdicts, changes and sweep go | PASSED for field evidence: the erase's ticks take the verdict and the changes | `s8_an_erase_of_one_evidence_row_...` |
| 9 | money: one evaluation holds one judge call on the owner's line; the rest not reached | the money half NOT PASSED (G9); the other half PASSED on the declaration | `s9_a_secret_leaving_data_with_no_copy_...` |

The four every pack owes: `installed_and_used_with_no_step_by_hand_and_the_armed_sweep_fires_as_the_packs_own_act`,
`close_reopen_and_tick_give_the_same_result_once`, `a_second_reader_without_the_power_or_in_another_place_does_not_see_the_query`,
`an_erase_reaches_everything_with_the_body_switched_off`. The watch: `a_watch_on_one_row_says_it_changed_...`. Pause, resume (each the other's undo), read and health:
`a_pause_stops_evaluation_and_a_resume_undoes_it_...`.

## The table of old lines (paths in the old repository, `S/` = `crates/oneiron/src/saved_query/`)

| piece | mark | old lines | new file, lines |
|---|---|---|---|
| the staged evaluation: `S/evaluator.rs`, `S/evidence.rs`, `S/definition.rs` | PORT | 1,260 | `evidence.rs` 111, the stages in `body/evaluate.rs` (about 70) |
| the filter's grammar: `S/filter.rs`, bounds of `oneiron-store/src/query_memo_codec.rs` | PORT | 368 | `filter.rs` 312 |
| the evidence hash: `S/value_fingerprint.rs` | PORT | 114 | `evidence.rs::fingerprint` (the core's fingerprint over the postcard of sorted pairs) |
| the life of a query: `S/lifecycle.rs` | PORT | 269 | `body/query.rs` 140 |
| the epoch rule: `S/membership.rs` | PORT | 475 | `body/evaluate.rs::report` (about 25); the campaign half is `crm`'s |
| the typed decision: `S/decisions.rs` | PORT | 264 | not built (G9): one place marked `NAMES[typed-judgments]` |
| the watch: `S/memory_watch.rs` | PORT | 342 | `body/watch.rs` 47 |
| the declaration and the rows (`S/mod.rs`, `storage.rs`, `tables.rs`, `receipts.rs`, `setting_keys.rs`, `health.rs`, `support.rs`, the campaign surface, the wire and record forms) | REWRITE | 1,168 | `lib.rs` 115, `declaration.rs` 95, `forms.rs` 248, `body/mod.rs` 163 |
| the sweep: `S/sweep.rs`, `oneiron-server/src/saved_query_sweep.rs` | REWRITE | 746 | one armed job and `sweep` in `body/evaluate.rs` (about 30) |
| the repair after a pack moved: `S/pack_drift.rs` | DROP (CHOICE[SQ-3]) | 525 | none |
| the erase of kept verdicts: `S/memo_lifetime.rs`, `store/query_memo_lifetime.rs` | DROP | 71 | none: lineage erases a verdict with its sources (s8) |

Rules kept and where: ranked operators refused by name (old lines 22 to 35) and a claim predicate spelt as one; the
hand-written reader; a term no admitted row witnesses is undecided when a row it reads is hidden; `not_eq` is "no live
value equals" (a property found a double negation in the first port; fixed); the text bound of 512 bytes; the canonical
lower hex of an entity's id, another spelling refused; the dependency set derived from the filter and the matcher; scope
first and never kept; a hidden dependency fails closed before a kept verdict; the judge reached only from the filter's
yes; the epoch read from the change rows; a re-entry is a new epoch; an archived query takes no new version; no count
refuses a watch (FIX 8186). New: ceilings in code on the filter's bytes (64 KiB), depth (32) and terms (1,024).

## What stays after an erase

Of an erased person or query: no row of the pack's (`an_erase_reaches_everything_with_the_body_switched_off` scans every
stored row for the ids and the query's words). The core's own rows keep the ids (receipts, kept calls, marks; proofs-host
NOTES ph-15). A write's kept answer holds ids, counts, versions, states and moments, never words.

## What is NOT done, each with its reason

- The judge (a rubric): G9; `typed-judgments` has published no names. The entity stays undecided. No judge effect is
  declared until its verb can be called.
- Likeness to an example: SQ-N3 (no vector read for a pack). Undecided.
- Claims and edges as evidence: SQ-N1, SQ-N2. The "field" term (CHOICE[SQ-5]) reads the entity's own facts.
- The firing as the owner: G12. A firing is the pack's own act; it evaluates nothing and, since the act may not read
  the query row, it cannot arm its next firing: the sweep fires once after a put or a resume. "Disabled" (a query the
  sweep cannot read as its owner) is never set until G12.
- A heard change making the sweep due at once: G112 (the clock alone).
- "Left" with the cause "scope" for an entity the reader may no longer read: SQ-N5, and an open question: with
  `ReadersOfSources` on a change, a narrowed reader cannot see the earlier "entered" either (LEAD.md, SQ-DESIGN).
- A query that names a kind nobody declares is not paused (CHOICE[SQ-3]'s invariant): the contract answers no "is this
  kind declared"; such a query finds no entity.
- `savedquery.watch.timeline`: G28; not declared.
- The archive DELETES verdicts and changes: on two machines a deleted change comes back at the next exchange (the
  rules page: an erase travels, a plain delete does not yet).
- `PACK.md` (text for models) is not written.
- The old text bound (512) is a constant, not a key: a question for the lead (rule 5's new text).
