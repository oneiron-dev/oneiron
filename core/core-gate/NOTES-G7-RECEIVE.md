# core-gate, module G7-receive: `Gate::receive` and `Gate::units_for`

Builder: Claude Opus 5.5, Sun 29 Nov 2026, wave 4. Copy: `build/w4/g7-receive/core`. Files: `crates/gate/src/receive.rs`,
`crates/gate/src/receive/{handed,pending,send,tests}.rs`. Nothing else in the copy was changed.

## Built

- **`Gate::receive(from, units, times) -> ReceiveReport`** (the seam kept). Each unit is decoded with Replica's `decode`
  (an unknown form or unreadable bytes: refused with `replica.unit_format` / `replica.unit_unreadable`, counted). A signed
  act sent as a plain row of `vault.act` is turned into an act unit first. Then the units are taken in order:
  - **a run of signed acts**: Replica's `receive` for each (VA-12 and the frame, on the store as it is), then the fold step for
    all of them with `fold::fold_run` in ONE commit (`fold_and_commit`), the live folded state moved to the last step's. An act
    already in the log, or still held for what it waited for, is "known" and makes no commit. If one act's frame refuses the
    run, each act is folded alone. Then `retry_held_now`: the acts held aside whose wait has landed (`vault.retry_held`), one
    commit per wave, markers cleared in it, until none is left (second design C.4 step 11). An act whose parent arrives later
    counts in the receive where the parent arrives. A late or concurrent act is folded again by G4's own step (the refold
    trigger lives in `fold::step`), so `refold` is not called from here.
  - **every other unit** (rows, delete and erase marks, catalogue rows): Replica's `receive` on a `RowRun`, the raw snapshot
    with the units taken so far laid over it (`pending.rs`). The arriving rows go into `plan.arrived` with their own stamps,
    Replica's batch into `plan.batch`. Replica's index marker `replica.index_arrival` is replaced by the work itself:
    `core_memory::index_arrived` on the run's view, in the same commit. A `run.work` row that meets a local copy is settled by
    `core_run::settle` in the place of Replica's merge (`settle_work`). Then, after the commit: `open::rebuild_tables` for a
    catalogue row (`gate.not_built` tolerated), `next_memory_confirmation` one commit at a time for a confirmation of an erase.
  - Every commit has a receipt, end `Received`, actor and for-whom the sending machine, verb `gate.receive`, at the log's place.
  - A unit whose answer changes nothing here (every put already there with the same content, every delete already gone, no work
    owed) is "known": no commit, no receipt (C.4 step 9). This is what lets an exchange come to rest.
- **How units share commits (the choice asked for).** One commit per run of acts (plus one per wave of held acts); one commit
  per run of other units. A row run is committed early in two cases only: (1) a unit would carry a row onto a key that an
  earlier unit's BATCH writes (the door applies `arrived` before the stamped batch, so the earlier write would land last;
  `RowRun::conflicts`), then the unit is judged again on the committed state; (2) after a catalogue row, so the tables are built
  before the rest is judged. Expectations of a unit on keys an earlier unit of the run writes are dropped (they were read from
  the overlay; the Store checks expectations against the state before the commit). A run refused whole is taken unit by unit.
  Measured: a machine joining a small vault (30 units: 14 acts, 9 receipts, 4 Grant views, the person, a record, a note) takes
  it in 2 commits.
- **`Gate::units_for(peer, times)`** (the seam kept): Replica's `units_for_peer` over the raw snapshot with the peer's wants
  (`handed::peer_wants`: its carriage from its standing Grants, its residence level from the Setting `machine.residence` at the
  machine capped by its Grant with Machine's `residence_in_force`), the catalogue's table named (`pack.catalogue`); for a peer
  whose copy is "behind an erase", Replica's `fresh_state_for` (the home only; anyone else sends nothing). Order: signed acts
  in the fold's own order (parents first, by `Ancestry::order`), then catalogue rows, then the rest in key order. Never sent: a
  receipt of an arrival (see the loop below). A copy that has not joined sends nothing.
- **`exchange(a, b, times)`**: one round both ways through a `MemoryPort` (both sides' units taken first, then each receives).
  **`exchange_until_quiet(a, b, times, most_rounds) -> Exchanged { rounds, quiet, reports }`**: rounds until neither side takes
  anything in. A fresh pair comes to rest in 3 rounds (round 2 carries the fold's views back, see "views" below).
- **For the other builders** (`pub(crate)`): `fold_and_commit` (a chain of acts with a batch in one commit; the door's
  `CommitPlan::acts` folds each act on the snapshot before the commit, gate-g5-1, so a chain such as a pairing must come
  through here), `retry_held_now`, `handed::carriage_of`, `handed::HandedValues`, `Receiving`. Purposes: `purposes()`
  (`gate.receive`). No new words.
- **Tests: 9, all pass** (147 in the crate, 1 ignored as before). Two or three Gates in one process, each over its own
  `Store::open_in_memory()`, one rooted vault:
  `a_row_written_on_a_arrives_on_b_with_as_stamp` (the whole row equal, stamp included; B's receipt is `Received` with actor A;
  that receipt is not sent back; acts first, the first act first);
  `rp_2_the_same_units_in_two_orders_leave_both_stores_with_equal_rows` (early and late units of A, one with a newer version
  and a Replica delete mark; B all at once in shared commits, B2 reversed one per receive; equal travelling rows);
  `a_signed_act_that_arrives_before_its_parent_is_held_aside_and_counts_when_the_parent_arrives` (held, not in the log,
  counts for nothing; sent again: known, no commit; the parent: both in the log, the child `Counted`, the Grant stands);
  `a_grant_given_on_a_is_in_bs_folded_state_after_one_exchange` (B empty, one round; Grant's and Machine's parts equal on both,
  VA-9; the Grant's view row there);
  `rank_1_late_arrivals_against_delete_and_erase_on_two_machines_not_alike` and
  `rank_1_late_arrivals_against_erase_when_b_does_not_know_the_kind_and_holds_no_index` (step 3, 1.19 rank 1; below);
  `rp_6_b_is_sent_only_what_its_grant_admits` (B paired with a reach of one world; A does not send the other world's row; sent
  by hand anyway, B refuses it `replica.not_carried_here`);
  `st_7_pk_1_a_row_of_a_kind_b_does_not_know_is_carried_untouched_shown_to_nobody_and_travels_on` (B lacks the pack: the row
  is held untouched and hidden from `shown()`; C, which never met A, gets it from B equal to A's and shows it);
  `an_unknown_form_is_refused_with_replicas_word_and_counted`.

### Step 2's table of what arrives (4.4, item 6), line by line

| What arrives | The function that carries it here | Did it fit |
|---|---|---|
| an ordinary row: stored; markers for the indexes. Check: form and signature; what this machine may carry now | `take_unit` -> Replica `receive` (digest, declared table, local authority, both carriages, marks, merge, lineage sealed on arrival) -> `lay_with_index` (the arriving row in `plan.arrived` with its stamp; `index_arrived` in the same commit instead of the marker) | Yes, with three changes: "its signature" is a digest only (replica-10); the carriage needs two powers read (gate-g7r-8); the index work is done at once and chained over the run (gate-g7r-3) |
| a signed act: the fold step; views rewritten in the same commit. Check: the frame; standing as at the act's parents | `take_acts` -> Replica `receive` (VA-12, frame) -> `fold_and_commit` (`fold_run`: append, standing, the notion's rule, verdict, views) -> `retry_held_now` | Yes. Replica's own append batch is not joined: it is the fold step's step a, and joining both writes the log twice. Standing at the parents is G4's (gate-g4-6, gate-g4-13). "A Grant row may arrive before its act; it is inert until the act counts": such a row is stored by Replica's merge; Grant's standing is read from the fold, not from the row, so it gives nothing; but the row is a view that shows, which the design does not mean (not tested) |
| a signed Setting whose key has a hook: armed again, waits cleared, as data | the same as a signed act; the door joins `hook::owed` over the fold's projection rows in the same commit | As far as G5's hook goes (waits are not cleared, gate-g5-6). Not tested here |
| a delete or an erase: bytes destroyed, index entries removed, keys retired, file bodies freed. Check: form; a hold of the engine; local authority; custody | Replica `receive` (`take_mark`: the mark merged by strength, the row, its lineage, its archive mark, every index entry deleted in the run's commit; refusals `replica.local_authority`, `replica.custody_needs_act`, `replica.purge_under_hold`; a protected row's mark kept as evidence) -> after the commit `fold_confirmations` | In part. Keys retired: no carrier (gate-g7r-4). File bodies: not freed (no row says which blob it uses; Replica's "Left to build"). Holds: none are kept anywhere (gate-g7r-6). Rows derived HERE from the erased row are not in the sender's reach and survive (gate-g7r-14) |
| the revocation of a key, the removal of a machine: standing ends; nothing destroyed | signed acts (line 2) | Yes for the arrival; "work held under it is not started" is `tick`'s and `call`'s judgement |
| a catalogue row: kept; the tables built again; a body runs only if it matches the pin. Check: its digest | Replica `receive` (`take_catalogue`: digest against the pin) -> the run committed -> `open::rebuild_tables` (a stub in this copy: `gate.not_built` tolerated) | In part: the fold pins nothing, so the digest is the row's own (gate-g7r-7). Not tested here (the rebuild is a stub) |
| (not in the table) a `run.work` row: Run's notes, run-9 | `settle_work` -> `core_run::settle` in the place of Replica's merge | Yes; when the settled row is neither machine's, each writes it and the later stamp then picks one of two equal bodies. Not tested here |

## Not built as designed

- **gate-g7r-1** (place of an arrival's receipt). A receipt sits at its act's place; an arrival has none and Scope has no place
  for the whole vault (vault-7). Built: the log's place (`log::log_place()`), so every machine of the vault could read it.
- **gate-g7r-2** (`Origin`). The fixed `Origin` has no variant for an arrival. Built: `Origin::Host` (it decides only
  `Receipt::outer`). A variant `Arrival { from }` would say it.
- **gate-g7r-3** (one Upkeep per batch). Memory's notes ask one `index::Upkeep` for a whole batch; `index_arrived` makes one
  per row. Built: each arriving row's `index_arrived` runs on the run's view, which holds the counts the rows before it wrote,
  so the chained upkeeps give the same counts in one commit. A multi-row `index_arrived` would make one upkeep and fewer writes.
- **gate-g7r-4** (keys of what was erased). Step 2: "the keys of what was erased retired"; Replica asks `Then::RetireKeys`. No
  row of Memory's has keys of its own in Secret, and Secret's only retire is private (`Keystore::retire`). Nothing carries it.
- **gate-g7r-5** (who writes Memory's confirmation fold). `WriteContext` needs a `Writer` with a class; a machine of the vault
  is none of Human, Agent, Outside. Built: the sending machine as `Outside`.
- **gate-g7r-6** (`under_hold`). Step 2 and ARCH-0038 refuse a replayed purge under the engine's own hold; no notion keeps such
  holds (replica-15). Handed: the empty set, so no purge is refused for a hold.
- **gate-g7r-7** (catalogue pins). Replica checks a catalogue row against "the content hash the fold pinned"; the fold pins none
  (`pack.install` has no rule). Handed: no pins, so a catalogue row is proved only by its own digest: any machine of the vault
  can send a declaration and this machine keeps it and builds its tables again. The fold must pin each install.
- **gate-g7r-8** (two names for one power). Replica's `Carriage::of` reads `replica.carry` (replica-9: "Grant's table of powers
  has no power for 'a machine may hold this place'"); Machine's pairing gives `machine.hold` (`PAIRING_GIVES`) and Machine's
  residence ceiling judges `machine.hold`. A paired machine carries nothing by Replica's rule, and every row it sends is refused
  `replica.sender_may_not_carry`. Built: `carriage_of` reads both, and a Grant whose narrowing takes the power away is left out
  whole (stricter than the narrowing, because `Carriage` cannot be built with exceptions from outside Replica). One power
  should go.
- **gate-g7r-9** (protected tables). No declaration says which rows the engine protects (`KindDecl` has no flag). Handed:
  `gate.receipt` and `project.revision` (the authority log is Replica's own case).
- **gate-g7r-10** (`removed_through`). RP-13's "point the remover saw" is a point of the log (replica-7). Handed: the moment of
  the act that removed the machine (`MachinePart::standing_acts`), moment 0 (believe nothing) when that act is not here. The
  moment is the signer's clock, so a skewed clock moves the cut.
- **gate-g7r-11** (the peer's dial). `PeerWants` needs the worlds it follows, its window's start and what is predicted for it;
  no notion keeps them (replica-6, machine-9). Handed: none, none, nothing (the strictest). So "shallow" (the default level of
  every paired machine) sends structure and no content at all, "follow worlds" nothing, "predicted" structure only.
- **gate-g7r-12** (a copy that has not joined). Seam 11 says what waits on it (claims, sends that leave, holds); a send to a
  peer is not named. Built (with C58): such a copy sends nothing, so rows of an old image do not spread before it joins.
- **gate-g7r-13** (the loop of receipts). Receipts travel (`kinds.rs`). The receipt of a receive is a receipt: sent back, it
  arrives, is taken in with a receipt of its own, which is sent back: two machines write receipts of each other's receipts for
  ever (and `exchange_until_quiet` never rests). Built: a receipt whose end is `Received` is not sent. The design should give
  it a kind of its own that stays on one machine (`kinds.rs` is the lead's).
- **gate-g7r-14** (rows derived here from an erased row; a test mark). Found by the first proof: B derived a row from the memo
  while away; A's erase names only A's reach, so after the exchange the derived row is still on B, readable by the marks it
  copied. Sent to A it arrives after the erase and is sealed there (ME-7 holds for arrivals). Memory's `erase_arrived` (its
  notes: "left to build") is what is missing; the Gate would call it on every arriving erase mark of an asked row.
- **gate-g7r-15** (the door refuses Memory's erase; a test mark). G5's writer check (memory-1) refuses the FIRST commit of
  Memory's own erase on the machine that asks it: the erase empties the record's body, which then does not read as a
  `RecordBody` (`gate.writer_mismatch`, "a row of memory.record does not read as Memory's"). The test lands that commit with the
  batch stamped by the test and handed to the door as `arrived` ops (with its expectations). `call` will meet this on the first
  erase: the check should let an emptied body through when the row's mark says the erase has begun.
- **Views of the fold travel back.** Not a mark: Replica's later-stamp merge decides between A's view rows and the same rows
  B's fold wrote on arrival. B's are later, so in the next round A takes B's copies of rows its own fold wrote (measured on the
  join: the four `grant.grant` rows, beside B's own first-commit receipt): one more round and one more commit, after every act. The bodies are equal when the folds agree (VA-9),
  so nothing is wrong but the cost and the stamp. The second design (C.4 step 5) says "the fold view wins for a key both name";
  that needs the declaration to say a kind is a view of the fold (made again on each machine), and then it should stay on one
  machine. (`machine.machine` and `setting.value` rows were not sent at all on the join; only Grant's views travel.)
- **What a two-machine test needed from `open` and from pairing** (`Gate::open` is a stub; the Gates are made with
  `from_parts`). On A: `commit::set_kinds` with the tables (without it the Store knows no kind, and `units_for_peer` sends the
  rows of kinds that stay on one machine too); the first commit's rows (the first person); `Folded::from_rows`; the rooting
  commit as one `fold_and_commit` (through `CommitPlan::acts` the chain would be held aside, gate-g5-1); then TWO things the
  rooting does not give and a vault with a second machine needs: a Grant of `machine.hold` on the vault to the first machine
  (without it the first machine carries nothing, its level is thin, and every row it sends is refused) and its residence
  Setting. On a joining machine: `set_kinds`; a first commit of only its storage id row and `log::pin(vault)` (VA-12 refuses
  every act otherwise); `Gate.machine` = `MachineId::of_key` of its own key before any profile exists; `CopyState.joined`.
  Pairing, on A: `show_link` (its row committed), `answer_pin` with the new machine's key, `redeem`, and its drafts
  (`machine.paired`, the give of `machine.hold`) signed by the Owner in one commit with `redeem`'s batch, plus a residence
  Setting `machine.residence` = full copy at the machine (the default "shallow" sends no content, gate-g7r-11). One test
  keystore holds every key; each Gate's own keystore is empty (nothing is signed on arrival).

## The trial points, plainly

- **Every value `receive` needs that nothing hands it.** The engine's holds (empty, gate-g7r-6); the catalogue pins (none,
  gate-g7r-7); the protected tables (named by the Gate, gate-g7r-9); the removal cut (the removing act's moment, gate-g7r-10);
  the sender's carriage (built, but only by reading two powers, gate-g7r-8). For `units_for`: the peer's worlds, window and
  prediction (gate-g7r-11), and what the peer already holds (there is no cursor per peer: every round sends the whole admitted
  state; 30 units for the smallest vault, all of it again in every round). For a replacement (RP-14): the outbox of unsent
  writes; for the statement before an erase: which peers are reachable and how many saved copies exist. The raw view, the
  arriving stamps and the proved sender are handed and fit.
- **What "the signer's standing as the fold stood at the act's parents" costs when acts arrive out of order.** An act whose
  parent is missing is held by the frame and costs nothing until the parent arrives; the retry then folds at the tip when
  nothing concurrent was folded meanwhile. Concurrency is what costs: G4's step folds the WHOLE log again whenever an act
  already folded is not among the new act's ancestors, and within one `fold_run` every such act refolds again (k concurrent
  arrivals in one run: k whole refolds, each checking every signature again; G4 measured 1.75 s at 109 acts and 6.9 s at 409
  in a debug build). Between two machines that both write, nearly every arrival is concurrent. The outcome does not depend on
  the arrival order (VA-9: the refold gives `from_log`'s state, tested here for Grant's and Machine's parts), but gate-g4-13
  stands: a key's removal concurrent with an act signed by that key stops the act only when the removal sorts first by id, on
  every machine alike. Receive adds nothing to fix it; a fix needs every end of the whole log before the fold.
- **Can a row be told from "a row of local authority that a peer must never replace"?** Only by its kind's travel class in
  THIS machine's table of kinds. The sender filters by its table (`units_for_peer`), the receiver by its own (Replica's
  `local_authority`), so two machines whose tables differ disagree. A row of a kind this machine does not know passes unless
  some known kind of the same table stays on one machine (OPEN[B2-02], Replica's). And the fold's views are local authority in
  fact (each machine writes them from its own fold) but are declared as travelling, so a peer's copy replaces this machine's
  own (above).
- **Is the receipt of a `receive` a row that travels and arrives back?** As declared, yes, and it loops (gate-g7r-13). Cut here
  by not sending receipts of arrivals; the sender's receipts of its own acts (`Applied`, `FirstCommit`) do travel and land as
  rows, which is the design's "proof is the vault's".
- **What the first proof of step 4 (rank 1) would still need.** Built and shown here, on two and three machines not alike:
  after the exchange the erased row and its index entries are gone on B (with and without the kind, with and without an index
  on B), the erase mark is kept, and an old copy from a third machine is refused `memory.row_erased` on B and on A and brings
  nothing back. Still missing: (1) Memory's local reach on the receiving machine (gate-g7r-14: a row derived there survives);
  (2) `tick`'s half of the erase: `carry_erase` (the carrier's record that `erase_progress` and so `next_memory_confirmation`
  read: without it a confirmation that arrives folds nothing), `sweep_done`, the purge retried (ME-12), and so ME-6's
  "complete in the vault" through the Gate; (3) RP-14: nothing writes a peer's copy as "behind an erase", so the fresh-state
  branch of `units_for` is never taken; (4) the door's writer check for the erase itself (gate-g7r-15); (5) RP-11's digest
  compare for "caught up" (no cursor, no digest exchange); (6) loss and delay on the path (`MemoryPort::cut` is not exercised);
  (7) a catalogue row arriving on a machine that lacks the pack, then its tables built again (`rebuild_tables` is a stub).

## Open questions and choices marked

`CHOICE[C39]` (the round through the driver in memory), `CHOICE[C50]` (Run's settle for `run.work`), `CHOICE[C57]` (held acts
tried again in the same receive), `CHOICE[C58]` (a copy that has not joined sends nothing). Replica's `OPEN[B2-02]` (a kind not
known here is carried as travelling) governs what `units_for` sends; not marked again here.

## Invariants not tested here

- RP-11, RP-13 (approximated cut), RP-14: need `tick` (the exchange of digests, the per-peer state) and a home machine.
- ME-6 complete in the vault and ME-12 through the Gate: need `tick`'s carry, sweep and retry of the purge.
- A signed Setting with a hook arriving (SG-4 on arrival), a catalogue row arriving, a `run.work` row settled: built, not tested
  (the hook rows are G5's tested path; `rebuild_tables` is a stub; making a work row needs Run's moves).
- GA-1 for `receive`: every commit built here has a receipt (tested for the row's commit); GA-6 for a run: a stale run is taken
  unit by unit (not tested: nothing else writes between the snapshot and the commit in one process).

## Lifted

Nothing. The overlay (`pending.rs`) follows G4's private `Work` in `fold.rs` (rows laid over a view, expectations on rows laid
before dropped), written again for stamped ops beside a batch.

## For the lead

- `kinds.rs`: a kind of its own for the receipt of an arrival, staying on one machine (gate-g7r-13). Grant: its view rows
  (`grant.grant`) declared as staying on one machine, or as a view of the fold, so they do not travel back.
- `types.rs`: `Origin` has no variant for an arrival (gate-g7r-2).
- G5 (`commit/check.rs`): the writer check refuses the first commit of Memory's own erase (gate-g7r-15).
- G6 (`open`): the rooting commit gives the first machine no Grant to hold the vault and no residence; with peers it needs
  both (see "What a two-machine test needed"). Build the rooting and every chain of acts with `fold_and_commit` (or fix
  gate-g5-1). `rebuild_tables` is called from here after a catalogue row.
- G7 (`tick`): drain `memory.erase.carry` with `carry_erase` (it writes the record `fold_confirmations` needs), `sweep_done`,
  then `next_memory_confirmation`; the markers `replica.index_arrival` are no longer written by `receive` (done at once), but
  `replica.index_owed` and `memory.index.owed` still are by others. `retry_held_now` is there to call for `vault.retry_held`.
- Replica and Machine: one power for "a machine may hold this place" (gate-g7r-8). Replica: `Carriage` buildable with
  exceptions (or a union), so the Gate need not drop a narrowed Grant whole.
- Pack and the fold: a pin per install, for catalogue rows (gate-g7r-7). Memory: `erase_arrived` (gate-g7r-14), a multi-row
  `index_arrived` (gate-g7r-3). Secret: a public retire for what an erase reaches, if any key is per row (gate-g7r-4).
- Words: none added. Purposes: `receive::purposes()` (`gate.receive`) to join the core's list; `pending.rs` makes one id under
  `gate.receive_pending` (the stamp of no one laid on the overlay, never stored), to be listed too.
- Outside crates added: none.

## Size

`wc -l`: code 889 lines (`receive.rs` 545, `receive/handed.rs` 145, `receive/pending.rs` 132, `receive/send.rs` 67); tests 543
lines (`receive/tests.rs`, 9 tests). Last `nice -n 10 cargo check -p core-gate` after a touch of `receive.rs`: 2.2 s (the
first check of the copy with every lower crate: 37 s); last `nice -n 10 cargo test -p core-gate` after a touch: 6.9 s, 147
tests in 2.6 s.
