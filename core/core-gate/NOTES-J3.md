# core-gate, join J3: `open`, the commit door, `receive`, the tables

Builder: Claude Opus 5.5, Sun 29 Nov 2026, wave 5. Copy: `build/w5/j3-open-receive/core`. Files changed: `open.rs`,
`open/first_commit.rs`, `open/rooting.rs`, `open/tests.rs`, `commit.rs`, `commit/check.rs`, `commit/tests.rs`, `receive.rs`,
`receive/handed.rs`, `receive/pending.rs`, `receive/send.rs`, `receive/tests.rs`, `tables.rs`. Nothing else in the copy.

## Built

1. **Two real machines through the Gate's own entries** (`receive/tests.rs`). A: `OpenArgs::new(..).start(Start::OwnersKey).open()`.
   B and C: `Start::Joining`. Pairing: the Owner calls `machine.show_link` and `machine.redeem` through `Gate::call` on A
   (proved by the owner's key against `challenge_for`); B answers with the new `Gate::answer_pairing`. The one step with no
   verb (the new machine's level as a signed act, gate-j3-4) is signed with A's key in the test and landed through the door.
   Then `exchange_until_quiet`. B holds the whole log with A's verdicts, A's catalogue row, the rows its Grant admits; its copy
   has joined; its folded state equals A's part by part (vault, people, grant, machine, setting, order). The eight failing tests
   are rewritten on this setup and pass, with four new ones (the setup itself; a foreign first act refused by the pin; shared
   index counts; and `a_grant_given_on_a...` now compares every part).
2. **The commit door folds a plan's acts as ONE run** (`commit.rs`, `fold::fold_run`), each act on the log and state the ones
   before it leave. An act made here that does not count refuses the whole plan with the rule's own word (from its verdict
   row; `gate.act_not_counted` when there is none): nothing lands, not even a receipt. Acts that ARRIVED (end `Received`) land
   with whatever verdict the fold gives (RP-5). VA-3 (`check_ways_remain`) runs in the door for local acts (C25). The receipt
   lists the acts appended. `commit_acts_at` gives the outcomes back; `verdict_word` is shared. The rooting now goes through
   the door (its receipt lists its 7 acts); `receive::fold_and_commit` too. Tests: a chain of three dependent acts (admit,
   give to the admitted, take back that give) counts whole in one commit; a plan whose second act Grant refuses
   (`gate.holder_not_in`) lands nothing, not its first act, not a row beside it.
3. **Memory's erase through the door** (`commit/check.rs`): an emptied body passes the writer check when the erase's mark for
   that row is in the batch or the store and the row held a body. Tests: `memory.erase`'s batch (`erase_begin`) and the purge
   land through `commit_at`; an emptied body with no erase mark is still refused `gate.writer_mismatch`. The receive tests'
   erase goes through the door now (the test-stamped bypass is gone).
4. **The core's declaration** (`tables.rs`): words and purposes of `call`, `tick`, `effect`, `receive`, each through a small
   private function (`call_words`, `call_purposes`, ...) to switch at the merge; Replica's lists from `core_replica::notion::*`
   (kinds, words, purposes, jobs, `ACT_KINDS`); three jobs the Gate declares for notions below Schedule, in their notions'
   parts (`people.way_back_landing`, `people.invitation_end`, `memory.erase_sweep`, all `When::Deadline`); four Settings the
   Gate builders hard-coded: `run.try_lease_ms` (60 s), `store.compaction_threshold_bytes` (64 MiB), `people.recovery_wait_ms`
   (24 h, strictest 72 h, the name part B already reads), `people.invitation_lasts_ms` (14 days, today's engine; refuses work
   past it, carrier named). Counts now (test `the_cores_declaration_holds_every_gate_module...`): kinds 84, verbs 104, keys 12,
   jobs 7, words 505, purposes 90, effects 42 (9 guarded), ports 5, kinds of signed act 45, hash `9f634d9c02e1`. Gate words per
   module: lead 13, commit 6, fold 6, judge 8, part A 9, part B 11, open 5, call 6, tick 4, effect 15, receive 0.
5. **`open`**: Run's `after_restart` at every later open, one commit per try, made again on the store each time (RN-9; test
   on a folder: a try claimed by the boot before is lapsed, with a receipt `gate.after_restart`). What `OpenArgs` lacked
   (g6-1, g6-7, g6-9, g6-10) through `OpenArgs::new(store, keystore, times)` and builder methods: `.compiled`, `.bodies`,
   `.ports`, `.start`, `.first_person` on `OpenArgs`; `.fresh(source)`, `.first_person_kind(kind)`, `.host_key(key)`,
   `.recovery_root(RecoveryRoot::Held(key))` give an `OpenRequest`, opened with `Gate::open_request`. A `FreshSource` trait is
   the host's source of fresh bytes (default `SecretFresh`, the old draw). The struct literal of `OpenArgs` still builds (the
   walk's bench uses one; tested).
6. **Decided**: a joining copy's first commit holds `store.copy` alone, no receipt (g6-6; gate-j3-3); views of the fold
   (`grant.grant`) are neither sent nor taken in a rooted vault (gate-j3-6). The rooting gives the first machine its Grant to
   hold the vault and the level of a full copy, and deletes the first commit's Grant rows the fold does not hold (gate-j3-7).
7. **Beside the brief**: `Gate::answer_pairing` (the joining machine's key, Vault's `pin`, the Gate's local row with the
   machine id and the challenge-bound pin, one commit); `receive` checks the arriving first act against that pin
   (`check_first_act`) and the act that pairs this machine against its answer (`check_own_pairing`); `receive` calls
   `effect::hold_move_for_act` for intents that arrive (built, not tested: no intent crosses machines in a test here); a joining
   copy skips Setting's and Schedule's upkeep at open until its log has arrived.

### The two-machine setup, in ten lines (what a second machine needs before it is sent a single row)

1. Its own store, first commit = its store row only (`Start::Joining`), and the table of kinds handed to it (`open`).
2. On A, a rooting that gave A itself a Grant of `machine.hold` on the vault and a level (else A carries nothing, gate-j3-2).
3. The Owner's key on A, to prove the Owner to `call` and to sign the pairing's acts.
4. `machine.show_link` through `call`: the challenge-bound pin, handed to the new machine outside the vault.
5. On the new machine: its own key, its machine id = that key's id (so A's `units_for(B)` and B's `receive(from A)` agree).
6. On the new machine: the vault's id pinned (Vault's `pin`), else VA-12 refuses every act; the pin kept for the checks.
7. `machine.redeem` through `call`: `machine.paired` and the give of `machine.hold`, two dependent acts folded as one run.
8. Its level as a signed Setting act at its machine's slot (the default "shallow" sends no content; no verb does it).
9. One round: the log first (B folds it and learns its own Grant, A's Grant and both levels), the catalogue, the rows.
10. B checks the first act and its own pairing against the pin; only then is it a machine that can send.

## Not built as designed (join faults: two builders, one seam, two readings)

- **TRIAL[gate-j3-1]** One power for holding a place. Replica's `Carriage::of` reads `replica.carry` (replica-9); Machine's
  pairing gives `machine.hold` and its residence ceiling judges it; G7-receive read both. Step 2 4.5: "Pairing ... gives the
  new machine ... a Grant (Machine)", so the design supports Machine's power. Built: the Gate reads `machine.hold` only
  (`receive::handed::POWER_HOLD`); Replica must read it and `POWER_CARRY` go.
- **TRIAL[gate-j3-2]** The first machine's own Grant and level. G6's rooting gave neither (step 2's rooting lists the
  profile, the default Grants, the Settings that travel); G7-receive needed both by hand. Reading built: holding the vault is
  "on by default" (ARCH-0093 1.5: "whatever is 'on by default' is a line of the vault-creation batch"), so it is a default line
  of `FirstGrants`, and the level a write in the rooting's Setting batch act (so the batch act is never empty: g6-15 gone). A
  separate give signed by the root is refused by Grant in start B (`grant.signer_unknown`). The build table's digest covers the
  build's lines only, not the machine's line.
- **TRIAL[gate-j3-3]** A joining copy's first commit. G5: every commit writes a receipt; Replica's restore into an empty place
  needs `store.copy` rows only; G6 wrote the receipt (g6-6). Step 2 4.5 ("the first commit only as far as its own Store row")
  and GA-1 ("no change to the VAULT without its receipt"; the copy holds no vault yet) support Replica. Built: the door writes
  no receipt for exactly that plan (origin and end `FirstCommit`, only `store.copy` puts); the receipt value is given back.
- **TRIAL[gate-j3-4]** No verb gives a paired machine its level as a signed act. `machine.set_residence` (part B) writes a
  `setting.value` row, which stays on one machine, for a `sync: vault` key that Setting changes only by a signed act in a rooted
  vault; `setting.set` (part A) refuses a slot of another machine (`slot_fits`). With the row, a third machine never learns the
  level and sends the new machine nothing. Setting's reading (a signed act) is the design's. The test signs the act.
- **TRIAL[gate-j3-5]** The door's writer check and Memory's erase (g7r-15). G5 read every body of Memory's writer-carrying
  tables as a statement; Memory's erase writes the row with an empty body in its first commit. ME-5 (the erase's words are no
  one's) supports Memory. Built: an emptied body under the erase's mark passes; any other emptied body is still refused.
- **TRIAL[gate-j3-6]** Views of the fold. Grant declares `grant.grant` as travelling; each machine's fold writes the same rows,
  so a peer's copy wins by its later stamp and costs one round and one commit after every act (G7-receive measured it). The
  second design (C.4 step 5: "the fold view wins") supports not taking them. Built: a rooted vault neither sends nor takes in
  `grant.grant` (`send::FOLD_VIEW_TABLES`); a Grant row that arrives before its act is dropped (it was inert anyway). Passes and
  guests still travel: a pass row may run ahead of the part (`rewrite_rows` keeps the higher state). Grant must declare
  `grant.grant` as staying on one machine.
- **TRIAL[gate-j3-7]** The first commit's Grant rows after the rooting. G4/G6: `rewrite_rows` never deletes, so the first
  commit's Owner Grant (seeded by the first commit's call id) stayed beside the fold's views and was sent to every peer as a
  Grant no fold holds. VA-12 ("from the rooting on every part is the log's") supports removing it. Built: the rooting deletes
  every `grant.grant` row of a Grant the fold does not hold. The Gate writes Grant's table here; Grant should give the move.
- **TRIAL[gate-j3-8]** `OpenArgs` cannot grow: the walk's bench builds it as a struct literal. Built: `OpenExtra` (fresh
  source, first person's kind, host key, recovery root) beside it in `OpenRequest`; `Gate::root` (start C rooted later) uses
  the defaults. A recovery root held elsewhere cannot be handed in: People's possession message names the vault, which exists
  only after the first act, so the key must be in the keystore handed in (`RecoveryRoot::Held`).
- **TRIAL[gate-j3-9]** The recovery wait has no `refuses_work`: Setting's `WorkBound` knows a cap, a count, an expiry, not a
  wait. Its carrier (identity `#way-back-recovery-wait`, the loss of the owner locked out) is in the comment only.
- **gate-j3-10 (not marked in code)** The order of a commit's ops. G5 joined the plan's batch before the acts' rows; the
  rooting needs its seals of projects after the fold's views of them (G6 folded outside the door for it). The design is
  silent. Built: the acts' rows first, then the plan's batch. Expectations are checked against the store before the commit,
  so only the final value of a key written twice can change.
- **gate-j3-11 (not marked)** "Refuse the whole plan" applies to acts made on this machine only. G5 landed every act
  "applied" whatever the fold said; `call` folded ahead and refused. GA-1 and "nothing takes effect without its proof" support
  `call` for local acts; RP-5 (an arrival is judged by the fold, kept in the log with its verdict) supports G5 for arrivals.
- **gate-j3-12 (not marked)** One commit per arriving unit or per run. Replica's second pass asks "commit each `Taken` alone"
  (two takens joined count a partition twice); G7-receive shared one commit per run, each unit judged on the run's overlay.
  Tested: two records of one partition taken in one receive leave B's index entries and shared counts equal to A's, and RP-2's
  two orders end equal. Replica's worry holds for takens made on the same view, not on the run's overlay. Kept: shared commits.
- **gate-j3-13 (not marked, not tested through `redeem`)** Who signs a pairing's give on a hosted vault. Machine (machine-3):
  our host signs the owner's yes when the owner holds no key. Grant: a give whose signer speaks for no person is
  `grant.signer_unknown` (seen at the rooting of start B). So a hosted vault cannot pair a second machine until the owner's
  key exists, and the door now refuses that redeem whole with Grant's word.
- **gate-j3-14 (not marked)** The stamp of what this machine's own moves write on arrival (Replica's marks of this machine's
  reach, its confirmation, the index entries) is the receive's stamp, whose `who` is the sending machine. The arrival is the
  sender's; the reach is this machine's move. Not mended (one header per receive commit).
- Carried over, still open: gate-g7r-2 (`Origin` has no arrival), g7r-4 (`Then::RetireKeys` has no carrier; Replica now asks
  one per row of the reach), g7r-6, g7r-7, g7r-9, g7r-10, g7r-11 (the dial's other inputs), g7r-13 (receipts of arrivals).

## The trial points, plainly

- **Signed acts and rounds before a second machine holds a first row** (printed by
  `a_second_machine_set_up_through_the_gates_entries...`): 7 acts at the rooting (first act, admission, first Grants with the
  machine's line, owner key, recovery root, profile, Setting batch with the level) and 3 for the pairing (`machine.paired`,
  the give of `machine.hold`, the level): 10 signed acts. Commits: A 3 at open (first commit, kinds, rooting) and 3 for the
  pairing (link, redeem, level); B 2 at open (store row, kinds) and 1 to answer. Rounds: B holds A's row after round 1 (36
  units: the log, the catalogue, the rows); rest after 3 rounds (round 2 carries B's one receipt of its answer to A; B could
  not send before it folded A's log). Before J3 the views of the fold travelled back in round 2 as well.
- **The erase proof (step 3, rank 1) through the Gate's `receive`, two machines not alike, after Replica's second pass**: it
  holds. With and without the kind on B, with and without an index on B: the erased row and every index entry gone on B, the
  mark kept; the row B derived while away goes with the erase (Replica's local reach, through the Gate: gate-g7r-14 closed);
  C's old copy refused `memory.row_erased` on B and on A; both erase commits through the door. What it cannot show yet: `tick`'s
  half (`carry_erase`, `sweep_done`, the purge retried, Memory's confirmations folded: ME-6 "complete in the vault", ME-12);
  RP-14 (nothing marks a peer's copy "behind an erase", so `fresh_state_for` is never taken); the keys retired (no carrier);
  the erase through `call` (`memory.erase` is a guarded effect held for an ask; the test lands its batch at the door); a path
  with loss and delay; the other reading of `DERIVED_ON_ERASE`.
- **Where the door's checks and a lower notion's own moves disagree about who may write what**: (1) Memory's erase empties a
  body the writer check refused (mended, j3-5); (2) Grant refuses a give signed by our host that Machine lets our host sign
  (j3-13, and the rooting's give, j3-2); (3) Setting writes a vault key only by a signed act, Machine's verb writes it as a row,
  Setting's verb lets no one write another machine's slot (j3-4); (4) Grant's rows: Grant's move never deletes, so the Gate
  deletes the first commit's rows at the rooting (j3-7); (5) Memory's confirmation of an erase needs a `WriterClass`, and a
  machine of the vault is none (g7r-5, the sender writes as `Outside`); (6) rows this machine's own reach writes on arrival are
  stamped as the sender's (j3-14).

## Open questions and choices marked

`CHOICE[C25]` (VA-3 in the door, for local acts), `CHOICE[C49]` (kept), `OPEN[C-06]` (kept). The CHOICE marks of G7-receive
(C39, C50, C57, C58) are unchanged.

## Invariants not tested here

- GA-1 for `answer_pairing` and `after_restart`: each lands with its receipt (tested for `after_restart`'s receipt).
- VA-3 in the door: no plan of a test leaves no way to own.
- RP-11, RP-13, RP-14, ME-6, ME-12: need `tick` and a home machine (as G7-receive said).
- The hold of an act settled on the line's issuer when its intents arrive: built, needs an intent with an outcome across two
  machines (`effect` and `call` paths with a port).

## Lifted

Nothing from the engine clone. The invitation's default (14 days) is today's engine value
(`crates/oneiron/src/federation/shared_act/membership/invitation.rs:35`), not code.

## For the lead, and what the other owners must do

- **`tick.rs`**: `CORE_JOBS` must gain rows for `people.way_back_landing`, `people.invitation_end`, `memory.erase_sweep`
  (`tick::tests::every_job_the_core_declares_has_a_move_in_the_table` fails in this copy because the core now declares them;
  the other three tick failures were there before). Read `run.try_lease_ms` and `store.compaction_threshold_bytes` instead of
  `LEASE_MS` and `COMPACT_ABOVE_BYTES`. Give `tick::purposes()` and switch `tables::tick_purposes` to it.
- **`call.rs`**: `fold_ahead` now repeats the door's check (same word); it may stay or go. Give `call::purposes()` if call
  makes ids of its own and switch `tables::call_purposes`. `machine.redeem` runs through `call` now (the door folds its two acts).
- **`effect.rs`**: read `run.try_lease_ms` instead of `SEND_LEASE_MS`. `hold_move_for_act` is called by `receive`.
- **`types.rs`**: `Origin::Arrival { from }` (g7r-2). **`kinds.rs`**: a kind of its own for a receipt of an arrival, staying on
  one machine (g7r-13).
- **`core_body` part B**: `machine.set_residence` in a rooted vault answers an `ActDraft` of `setting.set` (j3-4); the people
  verbs read `people.recovery_wait_ms` and `people.invitation_lasts_ms` (now declared). **Part A**: `setting.set` lets an Owner
  set another machine's slot of a machine key, or Machine gets the verb (j3-4).
- **Replica**: `Carriage::of` reads `machine.hold`; `POWER_CARRY` goes (j3-1).
- **Grant**: `grant.grant` declared as staying on one machine ("a view of the fold", j3-6); a rewrite that deletes rows of
  Grants the part does not hold (j3-7); a give on a hosted vault signed by our host, or Machine drops machine-3 (j3-13).
- **Machine**: `MachineRecord.residence` still holds the default (machine-10); the level lives in Setting.
- **Setting**: a `WorkBound` for a wait (j3-9).
- **Secret**: a public draw of fresh bytes, or the host's `FreshSource` is the one source (g6-1).
- Outside crates added: none.

## Size

Code of the owned files (`open.rs`, `open/{first_commit,rooting,overlay}.rs`, `commit.rs`, `commit/{check,call_key,hook,receipt}.rs`,
`receive.rs`, `receive/{handed,pending,send}.rs`, `tables.rs`, `verbs.rs`, `fold.rs`, `folded.rs`): 6,331 lines with their
inline tests (`tables.rs`, `fold.rs`, `folded.rs`, `verbs.rs` hold theirs inside); test files: `open/tests.rs` 725,
`commit/tests.rs` 709, `receive/tests.rs` 638. About 1,370 lines added and 330 removed against the merge. Last
`nice -n 10 cargo check -p core-gate` after a touch: 8.2 s; last `nice -n 10 cargo test -p core-gate` after a touch: 14.8 s,
227 tests (221 pass, 2 ignored, 4 fail in `tick::`, see above); the tests of `open::`, `commit::`, `receive::`, `tables::`,
`verbs::`, `fold::`, `folded::`: 83 pass, 0 fail.
