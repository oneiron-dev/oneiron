# core-gate, module G5 (the commit door): notes of the builder

Files: `src/commit.rs` and `src/commit/{receipt,call_key,check,hook,tests}.rs`. Nothing else in the copy was changed.

## Built

- **`Writer`** holds the Store's one `WriteHandle` (field `handle`) and the proof of the last commit (`Writer::new`,
  `Writer::last_proof()`; SE-7: Secret's `hand_over` takes it). Only this module names `WriteHandle`.
- **The one door that applies rows**, `land`, behind four thin entries: `commit(gate, plan)` (the stamp's moment from the
  clock port, read inside the write; `gate.no_clock` without one), `commit_at(gate, plan, times)`, and `commit_call` /
  `commit_call_at` (the same, plus the key of the call from a request digest). In order:
  1. the folded state must be current with the store (`gate.stale` otherwise), and a refusal's or a drop's plan may carry no
     signed act, no arriving row and no answer to keep (`gate.refusal_with_effect`; GA-1);
  2. the stamp: who = the header's actor, when = the recording clock, basis = the receipt's id, machine = the Gate's;
  3. each signed act through `fold::fold_one` on the read state as it will be after the acts before it; its batch joins;
  4. GA-2, the part the door can carry: every Grant in `header.under` that the folded state (after this plan's acts) knows
     must not be ended (`gate.power_ended`), for the ends "applied" and "intent written";
  5. the writer of each row of Memory's shapes against the stamp (memory-1, below);
  6. what a changed Setting key's hook owes (Schedule's `arm_again_from_changed_key` for the jobs the hook names), over the
     batch, the fold's views and the arriving rows (SG-4);
  7. the key of the call (GA-3, below);
  8. the change: the clears of the taken markers first (ST-3; the Store checks clears against the moment being built), the
     arriving ops as they are (their own stamps), then everything stamped with this act, then the receipt (expected absent);
  9. ONE `apply_proved`. On success the live folded state moves (with `store_seq`) and the proof is kept; on `store.stale`
     nothing moves and the answer is `gate.stale` (GA-6); `store.marker_not_yours` and the others pass through unchanged.
- **The receipt** (`gate.receipt`, keyed by receipt id, at the act's place, under the act's stamp): the fixed `Receipt` with
  `changed` = the keys put or deleted (each once, in key order; a delete of a missing row is not named; Memory's index
  entries are left out) and `acts` = the acts appended (an act already in the log is not listed). Never a row's content
  (tested: the row's text is not in the receipt's bytes). `read_receipt`, `receipt_key`.
- **GA-6 and its receipt**: a stale plan lands nothing, not the receipt of "applied" either. `receipt_only(plan, word)` gives
  the plan of the second, small commit: the same header, end "refused" with the word, nothing else. Its markers are not
  cleared (their work is not done, ST-3), so `tick` takes them again. It passes `GATE_LIFE.go(Stale, RefuseStale, Refused)`;
  the stale branch of the door passes `go(Go, ApplyBatch, Stale)`.
- **The key of the call (GA-3)**: `KeptCall { call, request, end, receipt, answer, seq }` in `gate.call`, keyed by call id.
  `request_digest(req, actor)` covers the verb, the input bytes, the proved actor, who the act is for and the place; not
  the proof bytes, not the moment. `find_call(view, call)`, `same_request(kept, req, actor)`. At the commit: the ends
  "applied", "held", "intent written", "outcome recorded" put the row (expecting the row as found); "held" and "intent
  written" are open and may be written again; a closed row of the same request refuses (`gate.already_applied`); another
  request under the id refuses (`gate.call_id_reused`). A refusal or a drop keeps nothing, and removes an open row of the
  same request, so the same request may run again. A verb whose answer is not kept: the plan's `keep_answer` is `None`,
  the row holds the digest and no answer.
- **`check_batch(owner, verb, batch, tables)`** for `call.rs`, before the plan (a read's batch is empty, `gate.read_wrote`;
  every put names a declared kind, `gate.kind_not_declared`, and sits in that kind's table; no body writes `gate.*` or
  `store.*`; a pack writes only its own; details below, `gate.not_your_table`).
- **The Store's other writes through the one handle**: `set_kinds` (moves `store_seq` with its commit, as it changes no
  row), `prune_feed`, `compact_when_larger`, `stage_blob`.
- **Words** (`commit::words::words()`, for the lead to join): `gate.no_clock`, `gate.refusal_with_effect`,
  `gate.kind_not_declared`, `gate.writer_mismatch`, `gate.already_applied`. Purposes (`commit::purposes()`): `gate.request`,
  `gate.receipt`.
- **Tests (15, all pass)**: `ga_1_a_landed_act_has_its_receipt_in_the_same_commit` (row and receipt read at the commit's
  seq; stamp fields; fold and proof moved), `ga_1_a_refused_act_has_a_receipt_and_none_of_its_rows`,
  `a_plan_with_a_signed_act_is_refused_whole_while_the_fold_is_not_built`, `ga_3_the_key_of_a_call_and_its_three_cases`
  (same request; another request; a refusal not kept; a held act dropped; answer not kept),
  `ga_6_a_stale_batch_lands_nothing_not_even_the_receipt_of_applied` (then the second commit),
  `st_3_a_wrong_marker_token_refuses_the_whole_commit`, `a_pack_writing_another_packs_table_is_refused`,
  `a_pack_writing_grant_grant_is_refused`, `a_read_that_writes_is_refused`,
  `a_pack_writes_its_own_kinds_in_memorys_tables_through_memorys_moves`,
  `memory_1_a_row_naming_another_writer_than_the_actor_is_refused`, `the_stamp_is_read_from_the_clock_port_inside_the_commit`,
  `sg_4_a_changed_key_with_a_hook_arms_its_job_again_in_the_same_commit`, `set_kinds_keeps_the_folded_state_current`,
  `the_stores_other_writes_go_through_the_one_handle`. The helper makes a `Gate` by hand over `Store::open_in_memory()`,
  with tables from `core_pack::put_together` (a small `core` declaration with the kinds of Gate, Grant, Memory, Setting and
  Schedule, one cadence key with a hook and its job; packs `notes` and `other`).

## The trial points asked for

- **GA-2, "the power is looked up again inside it"** (TRIAL[gate-g5-8]). The door has no judgement of its own and the Store's
  door takes a finished `Change` whose only checks are row expectations and marker tokens. So "inside the same transaction"
  can hold for three things only: (1) what the door itself checks against the folded state after this plan's own acts: the
  Grants in `header.under` are not ended (built; it catches a take-back folded since the call, by `receive` or in the same
  plan); (2) row pins: whatever `call.rs`'s judgement read (the Grant view rows, the Setting rows in force, a settled
  answer's row) joined to the plan's batch as `Expected::Version`, which the Store checks under its lock; (3) the order:
  every entry holds `&mut Gate` and this door is the only writer, so nothing can land between `call.rs`'s judgement again on
  the newest snapshot and the apply. G3/G6 must therefore call their judgement again (`judge_again`, or the judgement run a
  second time) in `call.rs`, on `gate.store.snapshot()` and `gate.folded` (the door refuses when the fold is behind the
  store), immediately before `commit_call*`, and pin what it read. A Grant's lifetime on the authority clock, the role table
  and the Settings are not re-checked by the door. A threaded host would break (3) at once; (2) would then still hold.
- **A refusal's receipt "in one commit" with nothing.** It can: a commit of only the receipt row (plus the Gate's own rows
  a drop needs, such as the held act removed). After a stale apply the receipt cannot be in the same commit, because that
  commit did not land: it is a second commit, `receipt_only`. GA-1's "in one commit" is then about the change, and a
  stale refusal changes nothing. But the door cannot tell the body's rows from the Gate's own inside one `Batch`
  (TRIAL[gate-g5-11]): that a refusal carries nothing of the act rests on its maker; the door checks only that it carries no
  signed act, no arriving row and no answer to keep. A mend: a second batch field in `CommitPlan` (`gate_rows`).
- **Can the receipt list changed keys without leaking?** Not fully (TRIAL[gate-g5-4]). A receipt travels; the rows it names
  may sit at narrower places than the act's, or stay on one machine; and some keys are made from content (a word index
  posting is keyed by a word's hash, a Setting row by its key's name and place, a due row by its job). Built: index entries
  are left out; the rest is listed. The fixed `Receipt.changed` is `Vec<RowKey>` with no place per key, so a reader of
  receipts cannot be narrowed by what it may see. Mends: keep `(key, place)` per entry and narrow a receipt like a row when
  it is read; or list only keys at the act's place and count the others.
- **"Its own tables" for a pack whose kinds live in Memory's tables** (pack-6, memory-2). Built: a row of a kind the pack
  declared, in that kind's table (under the pack's name, or Memory's table for the kind's shape, with the shape matching:
  record, claim, entity), plus, beside such a row in the same batch, its lineage row (only under `lineage_key` of that row)
  and index entries, puts and deletes, and the vector work `memory.index.vector`. Refused for a pack: any other kind
  (Memory's marks, edges, document edits, contacts, another pack's), any delete outside its own tables (a row of Memory's is
  destroyed only through the core's archive, delete and erase: DESIGN.md 4.4), any work not under its name, and every table
  of the other 18 notions (the Gate's and the Store's for every body, the core's own too). Two holes stay (below: gate-g5-5, gate-g5-13).

## Not built as designed

- **gate-g5-1** (`fold_one` and two acts in one plan). The brief: fold each act "on the read state as it will be". `ReadState`
  holds a concrete `core_store::Snapshot`, which cannot carry the rows of an earlier act of the same plan. Built: each act
  is folded on the snapshot before the commit, with the folded state after the acts before it. A fold that reads the log's
  rows (the first act's own row as the second's parent) needs `ReadState` to take a view over a batch.
- **gate-g5-2** (large bytes). A body's batch cannot say a row uses a blob (store-10), and `CommitPlan` has no field for
  `Op::UseBlob`/`DropBlob`. Built: they go in `plan.arrived` (ops applied as they are). The receipt does not name them.
- **gate-g5-3** (the receipt's id). The brief makes it from the call id and the end. A refused call may be called again and
  refused again, and "send again" writes a second "intent written" for one call: the second receipt would overwrite the
  first. Built: the call, the end and the number of the commit it lands in (known before the commit, because the Gate is
  the one writer behind `&mut Gate`); the receipt is expected absent.
- **gate-g5-4** the receipt's keys (above).
- **gate-g5-5** (Memory's index entries). A posting or a shared word count cannot be told, from a batch, to be what Memory's
  moves made. They are let through beside a row of the pack's own. A pack could write a false count. A mend: the Gate makes
  the index entries itself (calls `index::entries_for` for every put of an indexed kind) and refuses any the body brings.
- **gate-g5-6** (the hook's waits). Setting's `ChangeHook::waits_cleared` names "Run's kinds of wait"; Run's `WaitFor` is a row
  key, a kind of row, a due time or a person, and `wake` needs the executor's fence and lease (`Here`, `lease_ms`). Nothing
  to clear can be found from the names, and a wake is not plain data. Built: nothing for waits; a wait on the key's own row
  (`WaitFor::Row` of the value row) or on its kind wakes at `tick` from this change's feed entry, which needs no hook.
- **gate-g5-7** (the value the hook arms from). Schedule's move takes one value for every due row of a job. Built: the
  slot's new value (an unreadable row: the strictest; a cleared slot: the accepted default, else the declared one), at
  whatever place the slot is. The value in force for each due row's place would need a `ReadAt` per row.
- **gate-g5-8** GA-2 (above).
- **gate-g5-9** (`hook_rows`). The brief's `hook_rows(view, tables, &batch) -> Batch`: Schedule's move needs the moment and
  refuses a value that is not a cadence, so it is `hook_rows(view, tables, &batch, now) -> Result<Batch, Refusal>`. The door
  joins it itself for every change it applies (so a projection and an arriving act cannot miss it); a maker must not join
  it again (it would arm twice: harmless rows, but the receipt would not change). It arms only the jobs the hook names; a
  job whose cadence is a key whose hook does not name it is never armed again (Pack's validation could refuse that).
- **gate-g5-10** (the request of GA-3). `CommitPlan` holds no input, so the door cannot make the request's digest. Built:
  `commit_call(gate, plan, request)` takes it beside the plan; `commit`/`commit_at` write no key of the call.
- **gate-g5-11** refusals carry the Gate's rows and the body's alike (above).
- **gate-g5-12** (what a pack may write of Memory). An edge, a document edit and a mark are kinds Memory declares, not the
  pack: a pack cannot add an edge between its entities or edit its entity's document, even through Memory's moves. If it
  should, the rule needs "a kind of Memory's whose row hangs from the pack's own entity", which a batch does not show.
- **gate-g5-13** (lineage, not marked in code). "A derived row without its sources" cannot be seen: a pack that writes its
  record with its own `Draft` and no lineage row passes. Only Memory's move knows that a row was derived.
- **gate-g5-14** `Writer` keeps the last proof in a private field: `Writer { handle }` as a literal no longer builds.
- **gate-g5-15** (`commit` with no clock). "Else the plan's moment": `CommitPlan` has no moment. Built: `gate.no_clock`.
- **memory-1 in the door.** A new row of Memory's must name the act's actor as its writer; a row written again in place may
  keep the writer it had (a claim closed by another person stays its first writer's). An entity has no writer field and is
  not checked. A body of a Memory table that does not decode as Memory's shape is refused (`gate.writer_mismatch`).
- **Not checked** (silent in the brief, noted): an expectation on a row the body may not see (a stale refusal tells it the
  row exists); a put's place against the act's place (the judgement's, not this door's).

## Open questions and choices marked

`CHOICE[C33]` (a repeat gets the first answer; refusals are not kept; a stale batch is refused with a receipt), `CHOICE[C74]`
(answer not kept). No OPEN id is touched by this module.

## Invariants not tested here

- **GA-2**: the refusal branch of `power_still_stands` needs an ended Grant in `GrantPart`, which only Grant's fold makes
  (`fold_one` is a placeholder here). Tested only that a plan with no Grants known lands.
- **GA-4, GA-5, GA-9, GA-10**: the held act, the intent and the send are `call.rs`, `tick.rs`, `effect.rs` (next wave).
- **GA-8**: tested as `check_batch`'s empty read; that a read never waits is `call.rs`'s.
- **ST-2** under a crash: the Store's crash points; the door makes one `Change`.

## Lifted

Nothing. The engine clone's receipt writer (`src/receipt/`) stamps per surface; the design's one door replaces it.

## For the lead

- Join `commit::words::words()` into `crate::words::words()` and `commit::purposes()` into the core's purposes.
- G6 (`open`): build the `Writer` with `Writer::new(handle)`; fold before the first ordinary commit (`folded.store_seq` must
  equal the snapshot's seq, else the door refuses); call `commit::set_kinds` (not the handle) at open and after an install.
- G6 (`call`): `find_call` first, then `same_request`; `check_batch` on the body's batch; judge again on the newest snapshot
  just before `commit_call*` and pin what it read into the plan's batch (GA-2); on `gate.stale` commit `receipt_only(plan,
  STALE)`; never join `hook_rows` (the door does); a refusal's plan holds only the Gate's own rows.
- G7 (`tick`, `receive`, `effect`): markers in `plan.clear`; arriving ops in `plan.arrived` (`Taken::carried`, with
  Replica's own batch in `plan.batch`); `prune_feed`, `compact_when_larger` through this module; `Writer::last_proof()`
  right after the commit that put a lend row, for `hand_over`.
- The skeleton's `lib.rs` warns that `Gate.keystore` is never read (not this module's file).
- The fixed types: `CommitPlan` lacks a moment, the request digest, a field for blob ops, and a split of the Gate's rows from
  the body's (g5-2, g5-10, g5-11, g5-15); `Receipt.changed` lacks a place per key (g5-4); `ReadState` holds a concrete
  `Snapshot` (g5-1).
- No outside crate added.

## Size

Code 805 lines (`commit.rs` 328, `receipt.rs` 73, `call_key.rs` 114, `check.rs` 195, `hook.rs` 95); tests 565 lines
(`commit/tests.rs`, 15 tests). Last `nice -n 10 cargo check -p core-gate` 0.2 s and `nice -n 10 cargo test -p core-gate` 0.7 s
after a touch of `commit.rs` (the first check with the lower crates about 20 s); 17 tests in the crate pass.
